use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use chrono::{Duration as ChronoDuration, Utc};
use localdev_core::StoragePaths;
use localdev_win::{SecureTempFile, ensure_not_reparse_point};
use uuid::Uuid;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};

use crate::apply::{EXIT_OK, secure_unlink_file};
use crate::error::DomainError;
use crate::hosts_parser::compute_bytes_sha256;
use crate::model::{
    HELPER_REQUEST_SCHEMA_VERSION, HELPER_REQUEST_TTL_SECS, HelperOperation, HelperRequest,
    HelperResponse, HostsEntry,
};
use crate::validate::validate_helper_request;

pub const HELPER_EXE_NAME: &str = "localdev-helper.exe";
pub const HELPER_IPC_PREFIX: &str = "localdev-hosts-";
const HELPER_WAIT_TIMEOUT_MS: u32 = 60_000;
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

/// Sweeps stale `localdev-hosts-*.json` / `.resp` IPC files left behind in `<DataRoot>\cache\ipc\`.
pub fn cleanup_stale_helper_ipc(ipc_dir: &Path) -> usize {
    if !ipc_dir.is_dir() || ensure_not_reparse_point(ipc_dir).is_err() {
        return 0;
    }
    let mut cleaned = 0usize;
    if let Ok(entries) = fs::read_dir(ipc_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n.starts_with(HELPER_IPC_PREFIX) && (n.ends_with(".json") || n.ends_with(".resp"))
            }) && ensure_not_reparse_point(&p).is_ok()
                && p.is_file()
                && fs::remove_file(&p).is_ok()
            {
                cleaned += 1;
            }
        }
    }
    cleaned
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

/// Launches `localdev-helper.exe` via Windows UAC `ShellExecuteExW("runas")` **only** after
/// explicit user confirmation. Zero automatic elevation; never passes domains on argv.
pub fn invoke_elevated_helper(
    paths: &StoragePaths,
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
    let req_sha = compute_bytes_sha256(&req_bytes);

    let secure_req = SecureTempFile::create(
        &paths.cache_ipc_dir(),
        HELPER_IPC_PREFIX,
        "json",
        &req_bytes,
    )
    .map_err(|e| DomainError::Io {
        path: paths.cache_ipc_dir().display().to_string(),
        source: std::io::Error::other(e.to_string()),
    })?;

    let req_path = secure_req.path().to_path_buf();
    let mut resp_os = req_path.as_os_str().to_os_string();
    resp_os.push(".resp");
    let resp_path = PathBuf::from(resp_os);

    let verb = to_wide_null("runas");
    let file = to_wide_null(&helper_exe.to_string_lossy());
    let params = format!("--request \"{}\" --sha256 {}", req_path.display(), req_sha);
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

    let mut os_exit_code: Option<i32> = None;
    if !sei.hProcess.is_null() {
        let wait = unsafe { WaitForSingleObject(sei.hProcess, HELPER_WAIT_TIMEOUT_MS) };
        if wait != WAIT_TIMEOUT {
            let mut code: u32 = 0;
            if unsafe { GetExitCodeProcess(sei.hProcess, &mut code) } != 0 {
                os_exit_code = Some(code as i32);
            }
        }
        unsafe { CloseHandle(sei.hProcess) };
        if wait == WAIT_TIMEOUT {
            return Err(DomainError::Io {
                path: helper_exe.display().to_string(),
                source: std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "Timed out waiting for elevated helper to finish (do not kill mid-write).",
                ),
            });
        }
    }

    let response = fs::read(&resp_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<HelperResponse>(&bytes).ok());
    secure_unlink_file(&resp_path);

    match response {
        Some(r) => Ok(r),
        None => {
            let code = os_exit_code.unwrap_or(EXIT_OK.max(15));
            Ok(HelperResponse {
                ok: false,
                exit_code: if code == EXIT_OK { 15 } else { code },
                previous_hosts_sha256: None,
                new_hosts_sha256: None,
                entry_count: 0,
                dns_flushed: false,
                message: format!(
                    "Elevated helper exited without writing a response file (exit code {code})."
                ),
            })
        }
    }
}
