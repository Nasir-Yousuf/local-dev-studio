use std::ffi::OsStr;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use chrono::{Duration as ChronoDuration, Utc};
use localdev_core::StoragePaths;
use localdev_win::{CREATE_NO_WINDOW, ensure_not_reparse_point};
use serde::{Deserialize, Serialize};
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
pub const HELPER_VERSION_PREFIX: &str = "localdev-helper";
const HELPER_VERSION_TIMEOUT: Duration = Duration::from_secs(3);
const HELPER_VERSION_POLL_INTERVAL: Duration = Duration::from_millis(25);
const MAX_HELPER_VERSION_OUTPUT_BYTES: u64 = 256;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperStatusState {
    Ready,
    Missing,
    IncompatibleVersion,
    InvalidBinary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelperStatus {
    pub state: HelperStatusState,
    pub path: Option<String>,
    pub expected_version: String,
    pub detected_version: Option<String>,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remediation: Option<String>,
}

/// Strictly parses stdout from `localdev-helper.exe --version`.
/// Expects exactly `"localdev-helper <version>"` where `<version>` is a safe ASCII semver-like token.
pub fn parse_helper_version_output(stdout: &str) -> Option<String> {
    let trimmed = stdout.trim();
    if trimmed.contains('\n') || trimmed.contains('\r') {
        return None;
    }
    let rest = trimmed
        .strip_prefix(HELPER_VERSION_PREFIX)?
        .strip_prefix(' ')?;
    if rest.is_empty() || rest.len() > 64 {
        return None;
    }
    let mut chars = rest.chars();
    let first = chars.next()?;
    if !first.is_ascii_digit() {
        return None;
    }
    if !rest
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
    {
        return None;
    }
    if !rest.contains('.') {
        return None;
    }
    Some(rest.to_string())
}

fn read_bounded_utf8<R: Read>(mut reader: R, max_bytes: u64) -> String {
    let mut buf = Vec::new();
    let _ = reader.by_ref().take(max_bytes).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Verifies a specific helper binary path safely without triggering UAC or blocking indefinitely.
pub fn verify_helper_executable(helper_exe: &Path, expected_version: &str) -> HelperStatus {
    let path_str = helper_exe.display().to_string();
    let sym_meta = match std::fs::symlink_metadata(helper_exe) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return HelperStatus {
                state: HelperStatusState::Missing,
                path: Some(path_str),
                expected_version: expected_version.to_string(),
                detected_version: None,
                message: format!(
                    "{HELPER_EXE_NAME} was not found beside the application executable."
                ),
                remediation: Some(
                    "Reinstall LocalDev Studio so localdev-helper.exe is placed alongside localdev-studio.exe. LocalDev Studio remains usable for non-privileged features."
                        .into(),
                ),
            };
        }
        Err(e) => {
            return HelperStatus {
                state: HelperStatusState::InvalidBinary,
                path: Some(path_str),
                expected_version: expected_version.to_string(),
                detected_version: None,
                message: format!("Failed to inspect {HELPER_EXE_NAME}: {e}"),
                remediation: Some(
                    "Reinstall LocalDev Studio or verify folder permissions on the installation directory."
                        .into(),
                ),
            };
        }
    };

    if let Err(e) = ensure_not_reparse_point(helper_exe) {
        return HelperStatus {
            state: HelperStatusState::InvalidBinary,
            path: Some(path_str),
            expected_version: expected_version.to_string(),
            detected_version: None,
            message: format!("Refused {HELPER_EXE_NAME} because it is a reparse point or symlink: {e}"),
            remediation: Some(
                "Remove any symbolic link or junction and reinstall LocalDev Studio from the official installer."
                    .into(),
            ),
        };
    }

    if !sym_meta.is_file() {
        return HelperStatus {
            state: HelperStatusState::InvalidBinary,
            path: Some(path_str),
            expected_version: expected_version.to_string(),
            detected_version: None,
            message: format!("{HELPER_EXE_NAME} exists but is not a regular file."),
            remediation: Some("Reinstall LocalDev Studio to restore the helper binary.".into()),
        };
    }

    let mut child = match Command::new(helper_exe)
        .arg("--version")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return HelperStatus {
                state: HelperStatusState::InvalidBinary,
                path: Some(path_str),
                expected_version: expected_version.to_string(),
                detected_version: None,
                message: format!("Failed to launch {HELPER_EXE_NAME} for version check: {e}"),
                remediation: Some(
                    "Reinstall LocalDev Studio. The helper binary may be corrupted or blocked by antivirus software."
                        .into(),
                ),
            };
        }
    };

    let deadline = Instant::now() + HELPER_VERSION_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return HelperStatus {
                        state: HelperStatusState::InvalidBinary,
                        path: Some(path_str),
                        expected_version: expected_version.to_string(),
                        detected_version: None,
                        message: format!(
                            "{HELPER_EXE_NAME} --version timed out after {} seconds.",
                            HELPER_VERSION_TIMEOUT.as_secs()
                        ),
                        remediation: Some(
                            "Reinstall LocalDev Studio. Do not use an unresponsive helper binary."
                                .into(),
                        ),
                    };
                }
                std::thread::sleep(HELPER_VERSION_POLL_INTERVAL);
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return HelperStatus {
                    state: HelperStatusState::InvalidBinary,
                    path: Some(path_str),
                    expected_version: expected_version.to_string(),
                    detected_version: None,
                    message: format!("Failed waiting for {HELPER_EXE_NAME} --version: {e}"),
                    remediation: Some(
                        "Reinstall LocalDev Studio to restore the helper binary.".into(),
                    ),
                };
            }
        }
    };

    let stdout = child
        .stdout
        .take()
        .map(|s| read_bounded_utf8(s, MAX_HELPER_VERSION_OUTPUT_BYTES))
        .unwrap_or_default();

    if !status.success() {
        return HelperStatus {
            state: HelperStatusState::InvalidBinary,
            path: Some(path_str),
            expected_version: expected_version.to_string(),
            detected_version: None,
            message: format!(
                "{HELPER_EXE_NAME} --version exited unexpectedly ({}).",
                status
                    .code()
                    .map(|c| format!("code {c}"))
                    .unwrap_or_else(|| "terminated".into())
            ),
            remediation: Some(
                "Reinstall LocalDev Studio or verify the Visual C++ Redistributable (x64) is installed if using an older helper build."
                    .into(),
            ),
        };
    }

    let Some(detected) = parse_helper_version_output(&stdout) else {
        return HelperStatus {
            state: HelperStatusState::InvalidBinary,
            path: Some(path_str),
            expected_version: expected_version.to_string(),
            detected_version: None,
            message: format!(
                "{HELPER_EXE_NAME} returned unrecognized version output."
            ),
            remediation: Some(
                "Reinstall LocalDev Studio so the matching helper binary is restored. Elevated hosts updates are disabled until verified."
                    .into(),
            ),
        };
    };

    if detected != expected_version {
        return HelperStatus {
            state: HelperStatusState::IncompatibleVersion,
            path: Some(path_str),
            expected_version: expected_version.to_string(),
            detected_version: Some(detected.clone()),
            message: format!(
                "{HELPER_EXE_NAME} version {detected} does not match LocalDev Studio {expected_version}."
            ),
            remediation: Some(
                "Reinstall or update LocalDev Studio so both executables match. Elevated hosts updates are disabled until versions match."
                    .into(),
            ),
        };
    }

    HelperStatus {
        state: HelperStatusState::Ready,
        path: Some(path_str),
        expected_version: expected_version.to_string(),
        detected_version: Some(detected.clone()),
        message: format!(
            "{HELPER_EXE_NAME} {detected} matches LocalDev Studio {expected_version}."
        ),
        remediation: None,
    }
}

/// Checks the bundled sibling `localdev-helper.exe` next to the running `localdev-studio.exe`.
/// Never searches ambient `PATH` and never triggers UAC.
pub fn check_bundled_helper(expected_version: &str) -> HelperStatus {
    let helper_exe = match resolve_helper_executable() {
        Ok(p) => p,
        Err(DomainError::ReparsePoint(msg)) => {
            return HelperStatus {
                state: HelperStatusState::InvalidBinary,
                path: None,
                expected_version: expected_version.to_string(),
                detected_version: None,
                message: msg,
                remediation: Some(
                    "Remove any symbolic link or junction and reinstall LocalDev Studio.".into(),
                ),
            };
        }
        Err(e) => {
            return HelperStatus {
                state: HelperStatusState::Missing,
                path: None,
                expected_version: expected_version.to_string(),
                detected_version: None,
                message: e.to_string(),
                remediation: Some(
                    "Reinstall LocalDev Studio so localdev-helper.exe sits beside localdev-studio.exe. Non-privileged features remain available."
                        .into(),
                ),
            };
        }
    };
    verify_helper_executable(&helper_exe, expected_version)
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

#[cfg(test)]
mod version_tests {
    use super::*;

    #[test]
    fn parse_helper_version_output_accepts_valid_and_rejects_malformed() {
        assert_eq!(
            parse_helper_version_output("localdev-helper 0.1.0\r\n"),
            Some("0.1.0".into())
        );
        assert_eq!(
            parse_helper_version_output("localdev-helper 0.1.0-beta.1"),
            Some("0.1.0-beta.1".into())
        );
        for bad in [
            "",
            "localdev-helper",
            "localdev-helper ",
            "other-tool 0.1.0",
            "localdev-helper 0.1.0\nextra line",
            "localdev-helper abc",
            "localdev-helper 1",
            "localdev-helper 0.1.0 extra",
        ] {
            assert_eq!(
                parse_helper_version_output(bad),
                None,
                "expected rejection for '{bad}'"
            );
        }
    }

    #[test]
    fn verify_helper_executable_reports_missing_and_invalid_binary() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("localdev-helper.exe");
        let st = verify_helper_executable(&missing, "0.1.0");
        assert_eq!(st.state, HelperStatusState::Missing);
        assert!(st.remediation.is_some());

        // Invalid non-PE file must fail safely as InvalidBinary.
        let bad_bin = tmp.path().join("bad-helper.exe");
        std::fs::write(&bad_bin, b"not a valid windows executable").unwrap();
        let st2 = verify_helper_executable(&bad_bin, "0.1.0");
        assert_eq!(st2.state, HelperStatusState::InvalidBinary);
        assert!(st2.remediation.is_some());
    }

    #[test]
    fn verify_helper_executable_detects_version_mismatch_using_cmd() {
        let tmp = tempfile::tempdir().unwrap();
        let fake_ok = tmp.path().join("fake-helper-match.cmd");
        std::fs::write(&fake_ok, "@echo localdev-helper 0.1.0\r\n").unwrap();
        let st_ok = verify_helper_executable(&fake_ok, "0.1.0");
        assert_eq!(st_ok.state, HelperStatusState::Ready);
        assert_eq!(st_ok.detected_version.as_deref(), Some("0.1.0"));

        let st_mismatch = verify_helper_executable(&fake_ok, "0.2.0");
        assert_eq!(st_mismatch.state, HelperStatusState::IncompatibleVersion);
        assert_eq!(st_mismatch.detected_version.as_deref(), Some("0.1.0"));
        assert_eq!(st_mismatch.expected_version, "0.2.0");

        let fake_garbage = tmp.path().join("fake-helper-garbage.cmd");
        std::fs::write(&fake_garbage, "@echo surprise output\r\n").unwrap();
        let st_bad = verify_helper_executable(&fake_garbage, "0.1.0");
        assert_eq!(st_bad.state, HelperStatusState::InvalidBinary);
    }
}
