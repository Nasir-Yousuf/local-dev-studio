use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use chrono::{DateTime, Utc};
use localdev_win::{ensure_not_reparse_point, windows_system32_dir};
use uuid::Uuid;
use windows_sys::Win32::Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_TEMPORARY, FILE_FLAG_OPEN_REPARSE_POINT,
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

use crate::error::DomainError;
use crate::hosts_diff::detect_external_conflicts;
use crate::hosts_parser::{compute_bytes_sha256, parse_hosts_bytes, render_hosts_bytes};
use crate::model::{HelperOperation, HelperRequest, HelperResponse, MAX_HELPER_REQUEST_BYTES};
use crate::pipe::validate_nonce_uuid_v4;
use crate::validate::{validate_helper_request, validate_sha256_hex};

/// Deterministic exit codes returned by `localdev-helper.exe`.
pub const EXIT_OK: i32 = 0;
pub const EXIT_VALIDATION: i32 = 10;
pub const EXIT_REQUEST_HASH: i32 = 11;
pub const EXIT_CONCURRENT_MOD: i32 = 12;
pub const EXIT_MALFORMED_MARKERS: i32 = 13;
pub const EXIT_REPARSE_POINT: i32 = 14;
pub const EXIT_IO_ERROR: i32 = 15;
pub const EXIT_DNS_FLUSH_WARN: i32 = 16;
pub const EXIT_CONFLICT: i32 = 17;
pub const EXIT_UNAUTHORIZED_SERVER: i32 = 18;

pub const SIBLING_BACKUP_NAME: &str = "hosts.localdev.last.bak";
pub const MAX_HELPER_RESPONSE_BYTES: usize = 16 * 1024;

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Resolves the authoritative Windows `hosts` path via `GetSystemDirectoryW`
/// (`<System32>\drivers\etc\hosts`), eliminating `%SystemRoot%` / `%WINDIR%` env-var trust.
pub fn system_hosts_path() -> Result<PathBuf, DomainError> {
    let sys32 = windows_system32_dir().map_err(|e| {
        DomainError::InvalidRequest(format!("Failed to resolve Windows System32 directory: {e}"))
    })?;
    Ok(sys32.join("drivers").join("etc").join("hosts"))
}

fn check_no_reparse(path: &Path) -> Result<(), DomainError> {
    ensure_not_reparse_point(path).map_err(|e| DomainError::ReparsePoint(e.to_string()))
}

fn write_temp_no_reparse(path: &Path, bytes: &[u8]) -> Result<(), DomainError> {
    let wide = to_wide_null(&path.to_string_lossy());
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_WRITE,
            0,
            std::ptr::null(),
            CREATE_NEW,
            FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(DomainError::Io {
            path: path.display().to_string(),
            source: std::io::Error::last_os_error(),
        });
    }
    let mut f = unsafe { fs::File::from_raw_handle(handle.cast()) };
    if let Err(source) = f.write_all(bytes).and_then(|()| f.sync_all()) {
        drop(f);
        let _ = fs::remove_file(path);
        return Err(DomainError::Io {
            path: path.display().to_string(),
            source,
        });
    }
    Ok(())
}

fn move_replace_with_retry(src: &Path, dst: &Path) -> Result<(), DomainError> {
    let w_src = to_wide_null(&src.to_string_lossy());
    let w_dst = to_wide_null(&dst.to_string_lossy());
    let mut last_err = None;
    for attempt in 0..5 {
        let ok = unsafe {
            MoveFileExW(
                w_src.as_ptr(),
                w_dst.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok != 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        let code = err.raw_os_error().unwrap_or_default();
        last_err = Some(err);
        if matches!(code, 5 | 32) && attempt < 4 {
            thread::sleep(Duration::from_millis(150));
            continue;
        }
        break;
    }
    Err(DomainError::Io {
        path: dst.display().to_string(),
        source: last_err.unwrap_or_else(|| std::io::Error::other("MoveFileExW failed")),
    })
}

pub fn error_to_exit_code(err: &DomainError) -> i32 {
    match err {
        DomainError::InvalidDomain(_)
        | DomainError::InvalidIp(_)
        | DomainError::InvalidRequest(_)
        | DomainError::TooManyEntries { .. } => EXIT_VALIDATION,
        DomainError::ConcurrentModification(_) => EXIT_CONCURRENT_MOD,
        DomainError::MalformedMarkers(_) => EXIT_MALFORMED_MARKERS,
        DomainError::ReparsePoint(_) => EXIT_REPARSE_POINT,
        DomainError::HostsConflict { .. } => EXIT_CONFLICT,
        DomainError::PermissionDenied(_) => EXIT_UNAUTHORIZED_SERVER,
        DomainError::Io { .. } => EXIT_IO_ERROR,
        DomainError::ElevationCancelled => EXIT_VALIDATION,
    }
}

/// Independently verifies raw `HelperRequest` bytes received over Named Pipe IPC:
/// size bound, SHA-256 integrity, strict JSON parse (`deny_unknown_fields`), nonce match,
/// schema version, expiry, `*.test`-only domains, and loopback-only IPs.
pub fn verify_helper_request_bytes(
    raw_req: &[u8],
    expected_req_sha256: &str,
    expected_nonce: &str,
    now: DateTime<Utc>,
) -> Result<(HelperRequest, Vec<crate::model::HostsEntry>), (i32, String)> {
    if raw_req.is_empty() || raw_req.len() > MAX_HELPER_REQUEST_BYTES {
        return Err((
            EXIT_VALIDATION,
            format!(
                "Request payload length {} out of bounds (1..={MAX_HELPER_REQUEST_BYTES}).",
                raw_req.len()
            ),
        ));
    }
    let norm_expected_req = validate_sha256_hex(expected_req_sha256, "request sha256")
        .map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
    validate_nonce_uuid_v4(expected_nonce).map_err(|e| (EXIT_VALIDATION, e.to_string()))?;

    let actual_req_sha = compute_bytes_sha256(raw_req);
    if actual_req_sha != norm_expected_req {
        return Err((
            EXIT_REQUEST_HASH,
            "Request payload SHA-256 mismatch (payload changed after approval).".into(),
        ));
    }

    let req: HelperRequest = serde_json::from_slice(raw_req)
        .map_err(|e| (EXIT_VALIDATION, format!("Invalid helper request JSON: {e}")))?;
    if req.nonce != expected_nonce {
        return Err((
            EXIT_VALIDATION,
            "Request nonce mismatch (possible replay or mismatched session).".into(),
        ));
    }
    let normalized_entries =
        validate_helper_request(&req, now).map_err(|e| (error_to_exit_code(&e), e.to_string()))?;
    Ok((req, normalized_entries))
}

/// Core validated atomic hosts-update pipeline executed from in-memory Named Pipe bytes
/// (zero disk request/response files!).
///
/// Guarantees:
/// - Validates size, SHA-256, strict JSON, nonce, schema, expiry, `*.test`-only, loopback-only
/// - Verifies target `hosts` & parent dir are not reparse points and not read-only
/// - Enforces TOCTOU hash match against `expected_hosts_sha256`
/// - Preserves prefix/suffix bytes outside marker block verbatim
/// - Saves sibling `hosts.localdev.last.bak`, writes same-dir `.tmp` + `sync_all()` + `MoveFileExW`
/// - Re-reads target and verifies post-write SHA-256 (rolls back from sibling backup on mismatch)
pub fn apply_hosts_bytes_to_target<F>(
    raw_req: &[u8],
    expected_req_sha256: &str,
    expected_nonce: &str,
    hosts_path: &Path,
    now: DateTime<Utc>,
    flush_dns: F,
) -> HelperResponse
where
    F: FnOnce() -> Result<(), String>,
{
    let inner = || -> Result<HelperResponse, (i32, String)> {
        let (req, normalized_entries) =
            verify_helper_request_bytes(raw_req, expected_req_sha256, expected_nonce, now)?;

        let etc_dir = hosts_path.parent().ok_or_else(|| {
            (
                EXIT_VALIDATION,
                "Target hosts path has no parent directory.".into(),
            )
        })?;
        check_no_reparse(etc_dir).map_err(|e| (EXIT_REPARSE_POINT, e.to_string()))?;
        check_no_reparse(hosts_path).map_err(|e| (EXIT_REPARSE_POINT, e.to_string()))?;

        let meta = fs::symlink_metadata(hosts_path).map_err(|e| {
            (
                EXIT_IO_ERROR,
                format!("Failed to stat {}: {e}", hosts_path.display()),
            )
        })?;
        if meta.permissions().readonly() {
            return Err((
                EXIT_IO_ERROR,
                "Target hosts file is marked read-only. Refusing to strip attributes automatically."
                    .into(),
            ));
        }

        let live_bytes = fs::read(hosts_path).map_err(|e| {
            (
                EXIT_IO_ERROR,
                format!("Failed to read {}: {e}", hosts_path.display()),
            )
        })?;
        let live_sha = compute_bytes_sha256(&live_bytes);
        if live_sha != req.expected_hosts_sha256.to_ascii_lowercase() {
            return Err((
                EXIT_CONCURRENT_MOD,
                "hosts file was modified externally since diff preview (SHA-256 mismatch). Aborting."
                    .into(),
            ));
        }

        let parsed =
            parse_hosts_bytes(&live_bytes).map_err(|e| (error_to_exit_code(&e), e.to_string()))?;

        let desired = match req.operation {
            HelperOperation::ApplyManagedHosts => normalized_entries,
            HelperOperation::RemoveManagedHosts => Vec::new(),
        };

        if !desired.is_empty() {
            let conflicts = detect_external_conflicts(&live_bytes, &desired)
                .map_err(|e| (error_to_exit_code(&e), e.to_string()))?;
            if let Some(first) = conflicts.first() {
                return Err((EXIT_CONFLICT, first.detail.clone()));
            }
        }

        let candidate_bytes = render_hosts_bytes(&parsed, &desired)
            .map_err(|e| (error_to_exit_code(&e), e.to_string()))?;
        let candidate_sha = compute_bytes_sha256(&candidate_bytes);

        let reparsed = parse_hosts_bytes(&candidate_bytes)
            .map_err(|e| (EXIT_MALFORMED_MARKERS, e.to_string()))?;
        let prefix_ok = if parsed.has_managed_block {
            reparsed.prefix_bytes == parsed.prefix_bytes
        } else {
            let mut expected_prefix = parsed.prefix_bytes.clone();
            if !expected_prefix.is_empty() && !expected_prefix.ends_with(b"\n") {
                expected_prefix.extend_from_slice(parsed.eol.as_bytes());
            }
            if !expected_prefix.is_empty() {
                expected_prefix.extend_from_slice(parsed.eol.as_bytes());
            }
            reparsed.prefix_bytes == expected_prefix
        };
        if !desired.is_empty()
            && (!prefix_ok
                || (parsed.has_managed_block && reparsed.suffix_bytes != parsed.suffix_bytes))
        {
            return Err((
                EXIT_MALFORMED_MARKERS,
                "Internal safety assertion failed: unrelated hosts bytes would change.".into(),
            ));
        }

        let sibling_bak = etc_dir.join(SIBLING_BACKUP_NAME);
        if sibling_bak.exists() {
            check_no_reparse(&sibling_bak).map_err(|e| (EXIT_REPARSE_POINT, e.to_string()))?;
        }
        fs::write(&sibling_bak, &live_bytes).map_err(|e| {
            (
                EXIT_IO_ERROR,
                format!(
                    "Failed to write sibling backup {}: {e}",
                    sibling_bak.display()
                ),
            )
        })?;

        let tmp_path = etc_dir.join(format!("hosts.localdev.{}.tmp", Uuid::new_v4()));
        write_temp_no_reparse(&tmp_path, &candidate_bytes)
            .map_err(|e| (EXIT_IO_ERROR, e.to_string()))?;
        if let Err(e) = move_replace_with_retry(&tmp_path, hosts_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err((EXIT_IO_ERROR, e.to_string()));
        }

        let verify_bytes = fs::read(hosts_path).unwrap_or_default();
        if compute_bytes_sha256(&verify_bytes) != candidate_sha {
            let _ = fs::copy(&sibling_bak, hosts_path);
            return Err((
                EXIT_IO_ERROR,
                "Post-write hosts SHA-256 verification failed; restored from sibling backup."
                    .into(),
            ));
        }

        let (dns_flushed, exit_code, message) = match flush_dns() {
            Ok(()) => (
                true,
                EXIT_OK,
                format!(
                    "Updated managed hosts block ({} entries) and flushed DNS cache.",
                    desired.len()
                ),
            ),
            Err(dns_err) => (
                false,
                EXIT_DNS_FLUSH_WARN,
                format!(
                    "Updated managed hosts block ({} entries), but DNS flush warned: {dns_err}",
                    desired.len()
                ),
            ),
        };

        Ok(HelperResponse {
            ok: true,
            exit_code,
            previous_hosts_sha256: Some(live_sha),
            new_hosts_sha256: Some(candidate_sha),
            entry_count: desired.len(),
            dns_flushed,
            message,
        })
    };

    match inner() {
        Ok(resp) => resp,
        Err((code, msg)) => HelperResponse {
            ok: false,
            exit_code: code,
            previous_hosts_sha256: None,
            new_hosts_sha256: None,
            entry_count: 0,
            dns_flushed: false,
            message: msg,
        },
    }
}
