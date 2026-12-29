use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{Duration as ChronoDuration, Utc};
use localdev_core::StoragePaths;
use localdev_win::ensure_not_reparse_point;
use uuid::Uuid;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessId, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};

use crate::apply::MAX_HELPER_RESPONSE_BYTES;
use crate::error::DomainError;
use crate::hosts_parser::compute_bytes_sha256;
use crate::model::{
    HELPER_REQUEST_SCHEMA_VERSION, HELPER_REQUEST_TTL_SECS, HelperOperation, HelperRequest,
    HelperResponse, HostsEntry, MAX_HELPER_REQUEST_BYTES,
};
use crate::pipe::{PipeServer, generate_pipe_name};
use crate::validate::validate_helper_request;

pub const HELPER_EXE_NAME: &str = "localdev-helper.exe";
const HELPER_CONNECT_TIMEOUT: Duration = Duration::from_secs(60);
const HELPER_WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const HELPER_RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
const HELPER_EXIT_WAIT_MS: u32 = 10_000;
const SW_HIDE: i32 = 0;

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Strictly resolves `localdev-helper.exe` from the exact directory containing the running
/// `localdev-studio.exe` binary (never searches ambient `PATH`!) and refuses reparse points.
pub fn resolve_helper_executable() -> Result<PathBuf, DomainError> {
    let current = std::env::current_exe().map_err(|source| DomainError::Io {
        path: "current_exe".into(),
        source,
    })?;
    let dir = current.parent().ok_or_else(|| {
        DomainError::InvalidRequest("Cannot resolve parent directory of current executable.".into())
    })?;
    let candidate = dir.join(HELPER_EXE_NAME);
    if !candidate.is_file() {
        return Err(DomainError::InvalidRequest(format!(
            "{HELPER_EXE_NAME} was not found beside the application executable ({}).",
            candidate.display()
        )));
    }
    ensure_not_reparse_point(&candidate).map_err(|e| DomainError::ReparsePoint(e.to_string()))?;
    Ok(candidate)
}

pub fn build_helper_request(
    operation: HelperOperation,
    expected_hosts_sha256: String,
    entries: Vec<HostsEntry>,
) -> HelperRequest {
    let now = Utc::now();
    HelperRequest {
        schema: HELPER_REQUEST_SCHEMA_VERSION,
        nonce: Uuid::new_v4().to_string(),
        created_at: now.to_rfc3339(),
        expires_at: (now + ChronoDuration::seconds(HELPER_REQUEST_TTL_SECS)).to_rfc3339(),
        operation,
        expected_hosts_sha256,
        entries,
    }
}

/// Launches `localdev-helper.exe` via Windows UAC `ShellExecuteExW("runas")` using **Option B:
/// Authenticated Local Named Pipe IPC** — zero request files, zero response files, zero
/// filesystem paths or domain names on command-line arguments!
pub fn invoke_elevated_helper(
    _paths: &StoragePaths,
    request: &HelperRequest,
    helper_exe: &Path,
) -> Result<HelperResponse, DomainError> {
    validate_helper_request(request, Utc::now())?;
    if !helper_exe.is_file() {
        return Err(DomainError::InvalidRequest(format!(
            "Helper executable not found: {}",
            helper_exe.display()
        )));
    }
    ensure_not_reparse_point(helper_exe).map_err(|e| DomainError::ReparsePoint(e.to_string()))?;

    let req_bytes = serde_json::to_vec(request)
        .map_err(|e| DomainError::InvalidRequest(format!("Failed to serialize request: {e}")))?;
    if req_bytes.len() > MAX_HELPER_REQUEST_BYTES {
        return Err(DomainError::InvalidRequest(format!(
            "Request payload exceeds maximum size ({MAX_HELPER_REQUEST_BYTES} bytes)."
        )));
    }
    let req_sha = compute_bytes_sha256(&req_bytes);

    let pipe_name = generate_pipe_name();
    let mut server = PipeServer::create(&pipe_name)?;

    let verb = to_wide_null("runas");
    let file = to_wide_null(&helper_exe.to_string_lossy());
    let params = format!(
        "--pipe {} --nonce {} --sha256 {}",
        pipe_name, request.nonce, req_sha
    );
    let wide_params = to_wide_null(&params);

    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = wide_params.as_ptr();
    sei.nShow = SW_HIDE;

    let ok = unsafe { ShellExecuteExW(&mut sei) };
    if ok == 0 {
        let err = std::io::Error::last_os_error();
        let code = err.raw_os_error().unwrap_or_default() as u32;
        if code == ERROR_CANCELLED {
            return Err(DomainError::ElevationCancelled);
        }
        return Err(DomainError::PermissionDenied(format!(
            "Windows declined to launch elevated helper: {err}"
        )));
    }

    let h_proc = sei.hProcess;
    let launched_pid = if !h_proc.is_null() {
        unsafe { GetProcessId(h_proc) }
    } else {
        0
    };

    let io_result = (|| -> Result<HelperResponse, DomainError> {
        // Wait for the elevated helper to connect, aborting immediately if it exits/crashes first.
        server.accept_client_with_abort(HELPER_CONNECT_TIMEOUT, || {
            if h_proc.is_null() {
                return None;
            }
            let wait = unsafe { WaitForSingleObject(h_proc, 0) };
            if wait == WAIT_OBJECT_0 {
                let mut code: u32 = 0;
                unsafe { GetExitCodeProcess(h_proc, &mut code) };
                return Some(format!(
                    "Elevated helper exited before connecting to named pipe (exit code {code})."
                ));
            }
            None
        })?;

        // Defense-in-depth: confirm connected client PID matches the helper launched by UAC.
        if launched_pid != 0 {
            let client_pid = server.client_process_id()?;
            if client_pid != launched_pid {
                return Err(DomainError::PermissionDenied(format!(
                    "Refused unexpected named pipe client PID {client_pid} (expected launched helper PID {launched_pid})."
                )));
            }
        }

        server.write_frame(&req_bytes, MAX_HELPER_REQUEST_BYTES, HELPER_WRITE_TIMEOUT)?;
        let resp_bytes = server.read_frame(MAX_HELPER_RESPONSE_BYTES, HELPER_RESPONSE_TIMEOUT)?;
        let resp: HelperResponse = serde_json::from_slice(&resp_bytes).map_err(|e| {
            DomainError::InvalidRequest(format!("Malformed response from elevated helper: {e}"))
        })?;
        Ok(resp)
    })();

    // Always close the pipe before waiting for final helper exit.
    drop(server);

    if !h_proc.is_null() {
        let wait = unsafe { WaitForSingleObject(h_proc, HELPER_EXIT_WAIT_MS) };
        unsafe { CloseHandle(h_proc) };
        if wait == WAIT_TIMEOUT && io_result.is_ok() {
            return Err(DomainError::Io {
                path: helper_exe.display().to_string(),
                source: std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "Elevated helper responded but did not exit within timeout.",
                ),
            });
        }
    }

    io_result
}
