use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use chrono::{DateTime, Utc};
use localdev_win::ensure_not_reparse_point;
use uuid::Uuid;
use windows_sys::Win32::Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TEMPORARY,
    FILE_FLAG_OPEN_REPARSE_POINT, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

use crate::error::DomainError;
use crate::hosts_diff::detect_external_conflicts;
use crate::hosts_parser::{compute_bytes_sha256, parse_hosts_bytes, render_hosts_bytes};
use crate::model::{HelperOperation, HelperRequest, HelperResponse, MAX_HELPER_REQUEST_BYTES};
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

pub const SIBLING_BACKUP_NAME: &str = "hosts.localdev.last.bak";

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Resolves the canonical Windows `hosts` path (`%SystemRoot%\System32\drivers\etc\hosts`).
pub fn system_hosts_path() -> Result<PathBuf, DomainError> {
    let win_dir = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
        .ok_or_else(|| {
            DomainError::InvalidRequest("SystemRoot/WINDIR environment variable is not set.".into())
        })?;
    Ok(win_dir
        .join("System32")
        .join("drivers")
        .join("etc")
        .join("hosts"))
}

fn check_no_reparse(path: &Path) -> Result<(), DomainError> {
    ensure_not_reparse_point(path).map_err(|e| DomainError::ReparsePoint(e.to_string()))
}

fn read_capped_no_reparse(path: &Path, max_bytes: usize) -> Result<Vec<u8>, DomainError> {
    if !path.is_absolute() {
        return Err(DomainError::InvalidRequest(
            "Request path must be absolute.".into(),
        ));
    }
    let meta = fs::symlink_metadata(path).map_err(|source| DomainError::Io {
        path: path.display().to_string(),
        source,
    })?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(DomainError::ReparsePoint(format!(
            "Refused symlink/reparse point: {}",
            path.display()
        )));
    }
    if !meta.is_file() {
        return Err(DomainError::InvalidRequest(format!(
            "Request path is not a regular file: {}",
            path.display()
        )));
    }
    if meta.len() > max_bytes as u64 {
        return Err(DomainError::InvalidRequest(format!(
            "Request file exceeds maximum size ({max_bytes} bytes)."
        )));
    }

    let mut file = File::open(path).map_err(|source| DomainError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut buf = Vec::with_capacity(meta.len() as usize);
    (&mut file)
        .take((max_bytes as u64) + 1)
        .read_to_end(&mut buf)
        .map_err(|source| DomainError::Io {
            path: path.display().to_string(),
            source,
        })?;
    if buf.len() > max_bytes {
        return Err(DomainError::InvalidRequest(format!(
            "Request file exceeds maximum size ({max_bytes} bytes)."
        )));
    }
    Ok(buf)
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
        // Retry briefly on sharing violation (32) or transient lock (5).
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
        DomainError::PermissionDenied(_) | DomainError::Io { .. } => EXIT_IO_ERROR,
        DomainError::ElevationCancelled => EXIT_VALIDATION,
    }
}

/// Core validated atomic hosts-update pipeline shared by `localdev-helper.exe` (targeting
/// `%SystemRoot%\System32\drivers\etc\hosts`) and temp-file automated tests.
///
/// Guarantees:
/// - Verifies request file has no reparse point, size <= 64 KiB, and exact SHA-256 match
/// - Independently validates schema, expiry, `*.test`-only, and loopback-only IPs
/// - Verifies target `hosts` & parent dir are not reparse points and not read-only
/// - Enforces TOCTOU hash match against `expected_hosts_sha256`
/// - Preserves prefix/suffix bytes outside marker block verbatim
/// - Saves sibling `hosts.localdev.last.bak`, writes same-dir `.tmp` + `sync_all()` + `MoveFileExW`
/// - Re-reads target and verifies post-write SHA-256 (rolls back from sibling backup on mismatch)
pub fn apply_hosts_request_to_target<F>(
    req_path: &Path,
    expected_req_sha256: &str,
    hosts_path: &Path,
    now: DateTime<Utc>,
    flush_dns: F,
) -> HelperResponse
where
    F: FnOnce() -> Result<(), String>,
{
    let inner = || -> Result<HelperResponse, (i32, String)> {
        let norm_expected_req = validate_sha256_hex(expected_req_sha256, "request sha256")
            .map_err(|e| (EXIT_VALIDATION, e.to_string()))?;

        let raw_req = read_capped_no_reparse(req_path, MAX_HELPER_REQUEST_BYTES)
            .map_err(|e| (error_to_exit_code(&e), e.to_string()))?;
        let actual_req_sha = compute_bytes_sha256(&raw_req);
        if actual_req_sha != norm_expected_req {
            return Err((
                EXIT_REQUEST_HASH,
                "Request file SHA-256 mismatch (file changed after approval).".into(),
            ));
        }

        let req: HelperRequest = serde_json::from_slice(&raw_req)
            .map_err(|e| (EXIT_VALIDATION, format!("Invalid helper request JSON: {e}")))?;
        let normalized_entries = validate_helper_request(&req, now)
            .map_err(|e| (error_to_exit_code(&e), e.to_string()))?;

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

        // Self-check: re-parse candidate and assert bytes outside the marker block are untouched
        // (allowing only the single blank separator line added before a brand-new marker block).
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

        // Write sibling backup (fixed name inside target dir — never caller-supplied!).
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

        // Write same-directory temp file and replace atomically.
        let tmp_path = etc_dir.join(format!("hosts.localdev.{}.tmp", Uuid::new_v4()));
        write_temp_no_reparse(&tmp_path, &candidate_bytes)
            .map_err(|e| (EXIT_IO_ERROR, e.to_string()))?;
        if let Err(e) = move_replace_with_retry(&tmp_path, hosts_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err((EXIT_IO_ERROR, e.to_string()));
        }

        // Post-write integrity verification with automatic rollback from sibling backup.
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

/// Best-effort zero-overwrite and removal of a helper IPC request file.
pub fn secure_unlink_file(path: &Path) {
    if !path.is_file() || check_no_reparse(path).is_err() {
        return;
    }
    if let Ok(len) = fs::metadata(path).map(|m| m.len())
        && let Ok(mut f) = OpenOptions::new().write(true).open(path)
    {
        let zeros = vec![0u8; len.min(MAX_HELPER_REQUEST_BYTES as u64) as usize];
        let _ = f.write_all(&zeros);
        let _ = f.sync_all();
    }
    let _ = fs::remove_file(path);
}
