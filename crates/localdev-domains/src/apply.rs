use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use chrono::{DateTime, Utc};
use localdev_win::{ensure_not_reparse_point, windows_system32_dir};
use uuid::Uuid;
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL,
    FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, GetFileInformationByHandle, MOVEFILE_REPLACE_EXISTING,
    MOVEFILE_WRITE_THROUGH, MoveFileExW, OPEN_EXISTING,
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
const MAX_HOSTS_FILE_BYTES: u64 = 16 * 1024 * 1024;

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

/// Opens an existing file with `FILE_FLAG_OPEN_REPARSE_POINT` and validates on the **open handle**
/// that it is not a reparse point, is a regular file, and has link count `== 1` (rejects hardlinks).
fn open_regular_no_reparse_handle(
    path: &Path,
    desired_access: u32,
) -> Result<(fs::File, BY_HANDLE_FILE_INFORMATION), DomainError> {
    let wide = to_wide_null(&path.to_string_lossy());
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            desired_access,
            FILE_SHARE_READ,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return Err(DomainError::Io {
            path: path.display().to_string(),
            source: std::io::Error::last_os_error(),
        });
    }
    let file = unsafe { fs::File::from_raw_handle(handle.cast()) };
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) };
    if ok == 0 {
        return Err(DomainError::Io {
            path: path.display().to_string(),
            source: std::io::Error::last_os_error(),
        });
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(DomainError::ReparsePoint(format!(
            "Refused symlink/junction/reparse point: {}",
            path.display()
        )));
    }
    if info.dwFileAttributes & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY
        != 0
    {
        return Err(DomainError::ReparsePoint(format!(
            "Refused directory where regular file was expected: {}",
            path.display()
        )));
    }
    if info.nNumberOfLinks != 1 {
        return Err(DomainError::ReparsePoint(format!(
            "Refused hardlinked file (link count {}): {}",
            info.nNumberOfLinks,
            path.display()
        )));
    }
    Ok((file, info))
}

/// Safely inspects `path` without calling `Path::exists()` (which follows dangling symlinks!).
///
/// Returns:
/// - `Ok(false)` ONLY when `symlink_metadata` reports `ErrorKind::NotFound`.
/// - `Ok(true)` when `path` is a verified regular, non-reparse, single-link file (checked on
///   an open `FILE_FLAG_OPEN_REPARSE_POINT` handle).
/// - `Err(ReparsePoint)` for dangling symlinks, symlinks, junctions, directories, or hardlinks.
pub fn validate_regular_no_reparse_entry(path: &Path) -> Result<bool, DomainError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(source) => {
            return Err(DomainError::Io {
                path: path.display().to_string(),
                source,
            });
        }
    };
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(DomainError::ReparsePoint(format!(
            "Refused symlink/junction/reparse point (including dangling symlink): {}",
            path.display()
        )));
    }
    if !meta.is_file() {
        return Err(DomainError::ReparsePoint(format!(
            "Refused non-regular filesystem entry: {}",
            path.display()
        )));
    }
    let _handle = open_regular_no_reparse_handle(path, FILE_READ_ATTRIBUTES)?;
    Ok(true)
}

/// Reads a regular, non-reparse, single-link file via a single open handle with a hard size cap.
pub fn read_regular_no_reparse_file(path: &Path) -> Result<Vec<u8>, DomainError> {
    read_regular_no_reparse_with_info(path, false)
}

fn read_regular_no_reparse_with_info(
    path: &Path,
    reject_readonly: bool,
) -> Result<Vec<u8>, DomainError> {
    let (mut file, info) = open_regular_no_reparse_handle(path, GENERIC_READ)?;
    if reject_readonly && info.dwFileAttributes & FILE_ATTRIBUTE_READONLY != 0 {
        return Err(DomainError::Io {
            path: path.display().to_string(),
            source: std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "Target hosts file is marked read-only. Refusing to strip attributes automatically.",
            ),
        });
    }
    let meta = file.metadata().map_err(|source| DomainError::Io {
        path: path.display().to_string(),
        source,
    })?;
    if meta.len() > MAX_HOSTS_FILE_BYTES {
        return Err(DomainError::Io {
            path: path.display().to_string(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("File exceeds maximum allowed size ({MAX_HOSTS_FILE_BYTES} bytes)."),
            ),
        });
    }
    let mut buf = Vec::with_capacity(meta.len() as usize);
    (&mut file)
        .take(MAX_HOSTS_FILE_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|source| DomainError::Io {
            path: path.display().to_string(),
            source,
        })?;
    if buf.len() as u64 > MAX_HOSTS_FILE_BYTES {
        return Err(DomainError::Io {
            path: path.display().to_string(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("File exceeds maximum allowed size ({MAX_HOSTS_FILE_BYTES} bytes)."),
            ),
        });
    }
    Ok(buf)
}

fn write_temp_no_reparse_with_attrs(
    path: &Path,
    bytes: &[u8],
    attrs: u32,
) -> Result<(), DomainError> {
    let wide = to_wide_null(&path.to_string_lossy());
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_WRITE,
            0,
            std::ptr::null(),
            CREATE_NEW,
            attrs | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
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

fn write_temp_no_reparse(path: &Path, bytes: &[u8]) -> Result<(), DomainError> {
    write_temp_no_reparse_with_attrs(path, bytes, FILE_ATTRIBUTE_NORMAL)
}

fn move_no_replace(src: &Path, dst: &Path) -> Result<(), DomainError> {
    let w_src = to_wide_null(&src.to_string_lossy());
    let w_dst = to_wide_null(&dst.to_string_lossy());
    let ok = unsafe { MoveFileExW(w_src.as_ptr(), w_dst.as_ptr(), MOVEFILE_WRITE_THROUGH) };
    if ok != 0 {
        return Ok(());
    }
    Err(DomainError::Io {
        path: dst.display().to_string(),
        source: std::io::Error::last_os_error(),
    })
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

/// Publishes a staged temp file to `dst_path`, re-validating `dst_path` immediately before
/// replacement and guaranteeing `tmp_path` is removed on **every** failure path (including
/// re-validation errors — `HIGH4-R1` / `HIGH4-R2`).
fn publish_staged_file_atomic(
    tmp_path: &Path,
    dst_path: &Path,
    existed: bool,
    allow_create_if_absent: bool,
) -> Result<(), DomainError> {
    let publish_res = (|| -> Result<(), DomainError> {
        if existed {
            // Re-verify immediately before atomic replace to narrow any concurrent swap window.
            let still_valid = validate_regular_no_reparse_entry(dst_path)?;
            if still_valid {
                move_replace_with_retry(tmp_path, dst_path)
            } else if allow_create_if_absent {
                move_no_replace(tmp_path, dst_path)
            } else {
                Err(DomainError::Io {
                    path: dst_path.display().to_string(),
                    source: std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "Target file disappeared before atomic replace; refusing to recreate blindly.",
                    ),
                })
            }
        } else if allow_create_if_absent {
            // Fail closed if anything appeared at `dst_path` while writing the temp file!
            move_no_replace(tmp_path, dst_path)
        } else {
            Err(DomainError::Io {
                path: dst_path.display().to_string(),
                source: std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "Target file does not exist; refusing to create.",
                ),
            })
        }
    })();

    if let Err(e) = publish_res {
        let _ = fs::remove_file(tmp_path);
        return Err(e);
    }
    Ok(())
}

/// Securely and atomically publishes `live_bytes` into `sibling_bak` (Phase 6 `HIGH-4`).
///
/// Guarantees:
/// - Never calls `Path::exists()` (catches dangling symlinks, symlinks, junctions, directories,
///   and hardlinks via `symlink_metadata` + open `FILE_FLAG_OPEN_REPARSE_POINT` handle).
/// - Writes full bytes to a uniquely named same-dir temp file using
///   `CREATE_NEW | FILE_FLAG_OPEN_REPARSE_POINT`, calls `sync_all()`, and closes before moving.
/// - If `sibling_bak` did not exist initially, publishes with `MOVEFILE_WRITE_THROUGH` (NO
///   `MOVEFILE_REPLACE_EXISTING`), failing closed if an unexpected entry appeared concurrently.
/// - If `sibling_bak` was a verified regular single-link file, re-validates immediately before
///   atomic replacement (`MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`).
/// - Always removes its own temp file on any write, re-validation, or publish failure.
pub fn write_sibling_backup_atomic(
    etc_dir: &Path,
    sibling_bak: &Path,
    live_bytes: &[u8],
) -> Result<(), DomainError> {
    check_no_reparse(etc_dir)?;
    let existed = validate_regular_no_reparse_entry(sibling_bak)?;

    let bak_tmp = etc_dir.join(format!("hosts.localdev.bak.{}.tmp", Uuid::new_v4()));
    write_temp_no_reparse_with_attrs(&bak_tmp, live_bytes, FILE_ATTRIBUTE_NORMAL)?;
    publish_staged_file_atomic(&bak_tmp, sibling_bak, existed, true)
}

/// Explicitly rolls back `hosts_path` from a verified `backup_path` without deleting or
/// overwriting any unexpected reparse point, directory, or hardlink (Phase 6 `HIGH-4`).
///
/// Verifies both pre-restore backup SHA-256 and post-restore target SHA-256 against
/// `expected_sha256`. Never claims rollback succeeded unless exact restoration is confirmed.
pub fn restore_hosts_from_backup(
    backup_path: &Path,
    hosts_path: &Path,
    expected_sha256: &str,
) -> Result<(), DomainError> {
    let etc_dir = hosts_path.parent().ok_or_else(|| {
        DomainError::InvalidRequest("Target hosts path has no parent directory.".into())
    })?;
    check_no_reparse(etc_dir)?;

    let backup_bytes = read_regular_no_reparse_file(backup_path)?;
    let backup_sha = compute_bytes_sha256(&backup_bytes);
    if !backup_sha.eq_ignore_ascii_case(expected_sha256) {
        return Err(DomainError::Io {
            path: backup_path.display().to_string(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "Backup SHA-256 mismatch during rollback (expected {expected_sha256}, got {backup_sha})."
                ),
            ),
        });
    }

    // Refuse to overwrite a reparse point, directory, or hardlink at `hosts_path`.
    let target_exists = validate_regular_no_reparse_entry(hosts_path)?;
    if !target_exists {
        return Err(DomainError::Io {
            path: hosts_path.display().to_string(),
            source: std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "Target hosts file missing during rollback; refusing to recreate blindly.",
            ),
        });
    }

    let restore_tmp = etc_dir.join(format!("hosts.localdev.restore.{}.tmp", Uuid::new_v4()));
    write_temp_no_reparse_with_attrs(&restore_tmp, &backup_bytes, FILE_ATTRIBUTE_NORMAL)?;
    publish_staged_file_atomic(&restore_tmp, hosts_path, true, false)?;

    let restored_bytes = read_regular_no_reparse_file(hosts_path)?;
    let restored_sha = compute_bytes_sha256(&restored_bytes);
    if !restored_sha.eq_ignore_ascii_case(expected_sha256) {
        return Err(DomainError::Io {
            path: hosts_path.display().to_string(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "Post-rollback SHA-256 mismatch (expected {expected_sha256}, got {restored_sha})."
                ),
            ),
        });
    }
    Ok(())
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
/// - Verifies target `hosts` & parent dir are not reparse points, hardlinks, or read-only
/// - Enforces TOCTOU hash match against `expected_hosts_sha256`
/// - Preserves prefix/suffix bytes outside marker block verbatim
/// - Atomically writes & publishes sibling `hosts.localdev.last.bak` (no `Path::exists()` or `fs::write`)
/// - Writes same-dir `.tmp` + `sync_all()` + `MoveFileExW`
/// - Re-reads target via handle and verifies post-write SHA-256; on mismatch runs explicit
///   `restore_hosts_from_backup` and reports rollback failure explicitly (never silently)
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
        let target_exists = validate_regular_no_reparse_entry(hosts_path)
            .map_err(|e| (error_to_exit_code(&e), e.to_string()))?;
        if !target_exists {
            return Err((
                EXIT_IO_ERROR,
                format!("Target hosts file does not exist: {}", hosts_path.display()),
            ));
        }

        let live_bytes = read_regular_no_reparse_with_info(hosts_path, true)
            .map_err(|e| (error_to_exit_code(&e), e.to_string()))?;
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
        write_sibling_backup_atomic(etc_dir, &sibling_bak, &live_bytes).map_err(|e| {
            (
                error_to_exit_code(&e),
                format!(
                    "Failed to write atomic sibling backup {}: {e}",
                    sibling_bak.display()
                ),
            )
        })?;

        let tmp_path = etc_dir.join(format!("hosts.localdev.{}.tmp", Uuid::new_v4()));
        write_temp_no_reparse(&tmp_path, &candidate_bytes)
            .map_err(|e| (EXIT_IO_ERROR, e.to_string()))?;
        publish_staged_file_atomic(&tmp_path, hosts_path, true, false)
            .map_err(|e| (error_to_exit_code(&e), e.to_string()))?;

        let verify_res = read_regular_no_reparse_file(hosts_path);
        let verified_ok = verify_res
            .as_ref()
            .is_ok_and(|bytes| compute_bytes_sha256(bytes) == candidate_sha);
        if !verified_ok {
            let verify_err = match verify_res {
                Ok(_) => "post-write SHA-256 mismatch".to_string(),
                Err(e) => format!("post-write read failed: {e}"),
            };
            return match restore_hosts_from_backup(&sibling_bak, hosts_path, &live_sha) {
                Ok(()) => Err((
                    EXIT_IO_ERROR,
                    format!(
                        "Post-write hosts verification failed ({verify_err}); restored original hosts bytes from sibling backup (SHA-256 verified)."
                    ),
                )),
                Err(rb_err) => Err((
                    EXIT_IO_ERROR,
                    format!(
                        "Post-write hosts verification failed ({verify_err}) AND rollback from sibling backup failed ({rb_err}). Manual inspection required."
                    ),
                )),
            };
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

#[cfg(test)]
mod high4_followup_tests {
    use super::*;

    #[test]
    fn publish_staged_cleans_up_tmp_on_revalidation_failure_and_vanished_target() {
        let tmp = tempfile::tempdir().unwrap();

        // 1. Re-validation fails (directory replaced target) -> ReparsePoint error AND tmp deleted!
        let dir_dst = tmp.path().join("dir_target");
        fs::create_dir_all(&dir_dst).unwrap();
        let stage1 = tmp.path().join("stage1.tmp");
        write_temp_no_reparse(&stage1, b"new").unwrap();
        let err1 = publish_staged_file_atomic(&stage1, &dir_dst, true, true);
        assert!(matches!(err1, Err(DomainError::ReparsePoint(_))));
        assert!(
            !stage1.exists(),
            "stage1.tmp must be cleaned up on re-validation error (HIGH4-R1)"
        );

        // 2. Re-validation fails (hardlink replaced target) -> ReparsePoint error AND tmp deleted!
        let real = tmp.path().join("real.txt");
        fs::write(&real, b"keep").unwrap();
        let link_dst = tmp.path().join("hardlink_target");
        fs::hard_link(&real, &link_dst).unwrap();
        let stage2 = tmp.path().join("stage2.tmp");
        write_temp_no_reparse(&stage2, b"new").unwrap();
        let err2 = publish_staged_file_atomic(&stage2, &link_dst, true, false);
        assert!(matches!(err2, Err(DomainError::ReparsePoint(_))));
        assert!(!stage2.exists(), "stage2.tmp must be cleaned up");
        assert_eq!(fs::read(&real).unwrap(), b"keep");

        // 3. Target vanished with allow_create_if_absent=false -> NotFound AND tmp deleted!
        let missing_dst = tmp.path().join("vanished_hosts");
        let stage3 = tmp.path().join("stage3.tmp");
        write_temp_no_reparse(&stage3, b"new").unwrap();
        let err3 = publish_staged_file_atomic(&stage3, &missing_dst, true, false);
        assert!(matches!(
            err3,
            Err(DomainError::Io { ref source, .. }) if source.kind() == std::io::ErrorKind::NotFound
        ));
        assert!(!missing_dst.exists());
        assert!(!stage3.exists(), "stage3.tmp must be cleaned up (HIGH4-R2)");

        // 4. existed=false, allow_create_if_absent=true, entry appeared concurrently -> no clobber!
        let appeared = tmp.path().join("appeared.bak");
        fs::write(&appeared, b"ORIGINAL").unwrap();
        let stage4 = tmp.path().join("stage4.tmp");
        write_temp_no_reparse(&stage4, b"NEW").unwrap();
        let err4 = publish_staged_file_atomic(&stage4, &appeared, false, true);
        assert!(err4.is_err());
        assert_eq!(fs::read(&appeared).unwrap(), b"ORIGINAL");
        assert!(!stage4.exists(), "stage4.tmp must be cleaned up");
    }

    #[test]
    fn write_temp_uses_normal_attrs_and_open_handle_rejects_readonly() {
        let tmp = tempfile::tempdir().unwrap();
        let stage = tmp.path().join("hosts.tmp");
        write_temp_no_reparse(&stage, b"127.0.0.1 localhost\r\n").unwrap();
        let attrs = fs::symlink_metadata(&stage).unwrap().file_attributes();
        assert_eq!(
            attrs & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_TEMPORARY,
            0,
            "staged hosts temp file must not carry FILE_ATTRIBUTE_TEMPORARY (HIGH4-I1)"
        );

        let mut perms = fs::symlink_metadata(&stage).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&stage, perms).unwrap();
        let err = read_regular_no_reparse_with_info(&stage, true);
        assert!(matches!(
            err,
            Err(DomainError::Io { ref source, .. }) if source.kind() == std::io::ErrorKind::PermissionDenied
        ));
        // Clear readonly on Windows so TempDir cleans up smoothly.
        #[allow(clippy::permissions_set_readonly_false)]
        {
            let mut perms2 = fs::symlink_metadata(&stage).unwrap().permissions();
            perms2.set_readonly(false);
            fs::set_permissions(&stage, perms2).unwrap();
        }
    }
}
