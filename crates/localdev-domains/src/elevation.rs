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

use crate::apply::{EXIT_DNS_FLUSH_WARN, EXIT_OK, MAX_HELPER_RESPONSE_BYTES};
use crate::error::DomainError;
use crate::hosts_parser::compute_bytes_sha256;
use crate::model::{
    HELPER_REQUEST_SCHEMA_VERSION, HELPER_REQUEST_TTL_SECS, HelperOperation, HelperRequest,
    HelperResponse, HostsEntry, MAX_HELPER_REQUEST_BYTES,
};
use crate::pipe::{PipeServer, generate_pipe_name};
use crate::validate::{validate_helper_request, validate_sha256_hex};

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

/// Fails closed if `ShellExecuteExW("runas")` succeeded without returning a valid process handle
/// and non-zero PID (M2-SEC-1). Never proceeds to Named Pipe I/O without client PID verification.
pub fn validate_launched_helper_handle(
    handle_is_null: bool,
    launched_pid: u32,
) -> Result<u32, DomainError> {
    if handle_is_null {
        return Err(DomainError::PermissionDenied(
            "Windows did not return a process handle for the elevated helper; refusing to communicate over named pipe."
                .into(),
        ));
    }
    if launched_pid == 0 {
        return Err(DomainError::PermissionDenied(
            "Failed to resolve a valid PID for the elevated helper process; refusing to communicate over named pipe."
                .into(),
        ));
    }
    Ok(launched_pid)
}

/// Validates that a `HelperResponse` returned over Named Pipe IPC is internally consistent with
/// the approved `HelperRequest` before reporting success to callers (M2-SEC-4).
pub fn validate_helper_response_consistency(
    req: &HelperRequest,
    expected_entry_count: usize,
    resp: &HelperResponse,
) -> Result<(), DomainError> {
    if resp.ok {
        if !matches!(resp.exit_code, EXIT_OK | EXIT_DNS_FLUSH_WARN) {
            return Err(DomainError::InvalidRequest(format!(
                "Inconsistent helper response: ok=true with unexpected exit code {}.",
                resp.exit_code
            )));
        }
        if resp.exit_code == EXIT_OK && !resp.dns_flushed {
            return Err(DomainError::InvalidRequest(
                "Inconsistent helper response: EXIT_OK reported without dns_flushed=true.".into(),
            ));
        }
        if resp.exit_code == EXIT_DNS_FLUSH_WARN && resp.dns_flushed {
            return Err(DomainError::InvalidRequest(
                "Inconsistent helper response: EXIT_DNS_FLUSH_WARN reported with dns_flushed=true."
                    .into(),
            ));
        }
        let prev = resp.previous_hosts_sha256.as_deref().ok_or_else(|| {
            DomainError::InvalidRequest(
                "Inconsistent helper response: ok=true missing previous_hosts_sha256.".into(),
            )
        })?;
        if !prev.eq_ignore_ascii_case(&req.expected_hosts_sha256) {
            return Err(DomainError::InvalidRequest(
                "Inconsistent helper response: previous_hosts_sha256 does not match approved request."
                    .into(),
            ));
        }
        let new_sha = resp.new_hosts_sha256.as_deref().ok_or_else(|| {
            DomainError::InvalidRequest(
                "Inconsistent helper response: ok=true missing new_hosts_sha256.".into(),
            )
        })?;
        validate_sha256_hex(new_sha, "new_hosts_sha256")?;
        if resp.entry_count != expected_entry_count {
            return Err(DomainError::InvalidRequest(format!(
                "Inconsistent helper response: entry_count {} does not match expected {expected_entry_count}.",
                resp.entry_count
            )));
        }
    } else if matches!(resp.exit_code, EXIT_OK | EXIT_DNS_FLUSH_WARN) {
        return Err(DomainError::InvalidRequest(format!(
            "Inconsistent helper response: ok=false with success exit code {}.",
            resp.exit_code
        )));
    }
    Ok(())
}

/// Launches `localdev-helper.exe` via Windows UAC `ShellExecuteExW("runas")` using **Option B:
/// Authenticated Local Named Pipe IPC** — zero request files, zero response files, zero
/// filesystem paths or domain names on command-line arguments!
pub fn invoke_elevated_helper(
    _paths: &StoragePaths,
    request: &HelperRequest,
    helper_exe: &Path,
) -> Result<HelperResponse, DomainError> {
    let normalized_entries = validate_helper_request(request, Utc::now())?;
    let expected_entry_count = match request.operation {
        HelperOperation::ApplyManagedHosts => normalized_entries.len(),
        HelperOperation::RemoveManagedHosts => 0,
    };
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
    let raw_pid = if !h_proc.is_null() {
        unsafe { GetProcessId(h_proc) }
    } else {
        0
    };

    // Fail closed if Windows did not provide a valid helper process handle/PID (M2-SEC-1).
    let launched_pid = match validate_launched_helper_handle(h_proc.is_null(), raw_pid) {
        Ok(pid) => pid,
        Err(e) => {
            drop(server);
            if !h_proc.is_null() {
                unsafe { CloseHandle(h_proc) };
            }
            return Err(e);
        }
    };

    let io_result = (|| -> Result<HelperResponse, DomainError> {
        // Wait for the elevated helper to connect, aborting immediately if it exits/crashes first.
        server.accept_client_with_abort(HELPER_CONNECT_TIMEOUT, || {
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
        let client_pid = server.client_process_id()?;
        if client_pid != launched_pid {
            return Err(DomainError::PermissionDenied(format!(
                "Refused unexpected named pipe client PID {client_pid} (expected launched helper PID {launched_pid})."
            )));
        }

        server.write_frame(&req_bytes, MAX_HELPER_REQUEST_BYTES, HELPER_WRITE_TIMEOUT)?;
        let resp_bytes = server.read_frame(MAX_HELPER_RESPONSE_BYTES, HELPER_RESPONSE_TIMEOUT)?;
        let resp: HelperResponse = serde_json::from_slice(&resp_bytes).map_err(|e| {
            DomainError::InvalidRequest(format!("Malformed response from elevated helper: {e}"))
        })?;
        validate_helper_response_consistency(request, expected_entry_count, &resp)?;
        Ok(resp)
    })();

    // Always close the pipe before waiting for final helper exit.
    drop(server);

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

    io_result
}
