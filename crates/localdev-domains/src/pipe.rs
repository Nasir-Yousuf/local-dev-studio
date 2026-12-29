//! Authenticated local Windows Named Pipe IPC for `localdev-studio.exe` <-> `localdev-helper.exe`.
//!
//! Implements the approved Option B architecture from `PHASE-6-M0-HELPER-IPC-ADR.md`:
//! - Pipe name: `\\.\pipe\localdev-hosts-<32-lowercase-hex>` (128-bit CSPRNG via UUID v4)
//! - Server: `PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED`,
//!   `PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS`, `nMaxInstances = 1`
//! - Protected DACL: `D:P(A;;GA;;;<creator-sid>)(A;;GRGW;;;BA)` (creator + `BUILTIN\Administrators`
//!   for both same-user and Over-The-Shoulder UAC; non-admin other users and remote clients denied)
//! - Client: `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION` (prevents elevated token impersonation)
//! - Server auth: `GetNamedPipeServerProcessId` + `capture_process_identity` + normalized sibling
//!   executable path verification (ready for Phase 7 M6 Authenticode publisher verification)
//! - Bounded 4-byte little-endian length-prefixed framing with overlapped I/O timeouts + `CancelIoEx`.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use localdev_win::{
    ProcessIdentity, capture_process_identity, current_user_sid_string, ensure_not_reparse_point,
};
use uuid::Uuid;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_READ,
    GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    DACL_SECURITY_INFORMATION, GetKernelObjectSecurity, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};

use crate::error::DomainError;

pub const PIPE_NAME_PREFIX: &str = r"\\.\pipe\localdev-hosts-";
pub const PIPE_ID_HEX_LEN: usize = 32;
pub const PIPE_BUFFER_BYTES: u32 = 64 * 1024;
pub const DEFAULT_STUDIO_EXE_NAME: &str = "localdev-studio.exe";
const FRAME_HEADER_BYTES: usize = 4;

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Generates an unpredictable 128-bit CSPRNG pipe name (`\\.\pipe\localdev-hosts-<32-hex>`).
pub fn generate_pipe_name() -> String {
    format!("{PIPE_NAME_PREFIX}{}", Uuid::new_v4().simple())
}

/// Strictly validates a pipe name matches `\\.\pipe\localdev-hosts-<32-lowercase-hex>`.
pub fn validate_pipe_name(pipe_name: &str) -> Result<(), DomainError> {
    let id = pipe_name.strip_prefix(PIPE_NAME_PREFIX).ok_or_else(|| {
        DomainError::InvalidRequest(format!(
            "Invalid pipe name: must start with '{PIPE_NAME_PREFIX}'."
        ))
    })?;
    if id.len() != PIPE_ID_HEX_LEN
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(DomainError::InvalidRequest(
            "Invalid pipe identifier: must be exactly 32 lowercase hexadecimal characters.".into(),
        ));
    }
    Ok(())
}

/// Strictly validates a nonce is a canonical lowercase hyphenated UUID v4 string.
pub fn validate_nonce_uuid_v4(nonce: &str) -> Result<(), DomainError> {
    let parsed = Uuid::parse_str(nonce).map_err(|_| {
        DomainError::InvalidRequest("Request nonce must be a valid UUID v4.".into())
    })?;
    if parsed.get_version_num() != 4 || nonce != parsed.hyphenated().to_string() {
        return Err(DomainError::InvalidRequest(
            "Request nonce must be a lowercase hyphenated UUID v4.".into(),
        ));
    }
    Ok(())
}

/// Builds the protected SDDL DACL granting:
/// - Full access (`GA`) to the unelevated creator SID (server owner)
/// - Generic Read/Write (`GRGW`) to `BUILTIN\Administrators` (`BA`) for same-user AND OTS UAC
/// - Zero access to unrelated standard local users; inheritance stripped (`D:P`).
pub fn build_pipe_sddl(creator_sid: &str) -> Result<String, DomainError> {
    let rest = creator_sid.strip_prefix("S-1-").ok_or_else(|| {
        DomainError::InvalidRequest("Invalid Windows SID format for pipe DACL.".into())
    })?;
    if rest.is_empty()
        || creator_sid.len() > 128
        || !rest.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    {
        return Err(DomainError::InvalidRequest(
            "Invalid Windows SID format for pipe DACL.".into(),
        ));
    }
    Ok(format!("D:P(A;;GA;;;{creator_sid})(A;;GRGW;;;BA)"))
}

/// Normalizes a Windows executable path for exact sibling-binary matching.
pub fn normalize_exe_path(path: &Path) -> String {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let raw = resolved.to_string_lossy();
    let stripped = raw
        .strip_prefix(r"\\?\UNC\")
        .map(|r| format!(r"\\{r}"))
        .unwrap_or_else(|| raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string());
    stripped.replace('/', "\\").to_ascii_lowercase()
}

/// Validates the expected sibling server executable path **before** any `canonicalize()` call
/// (M2-SEC-2): rejects missing files, non-files, and symlink/reparse-point executables or parents.
pub fn validate_expected_server_executable(candidate: &Path) -> Result<PathBuf, DomainError> {
    if let Some(parent) = candidate.parent()
        && parent.symlink_metadata().is_ok()
    {
        ensure_not_reparse_point(parent).map_err(|e| {
            DomainError::PermissionDenied(format!(
                "Refused symlink/reparse point in expected server directory: {e}"
            ))
        })?;
    }
    let meta = std::fs::symlink_metadata(candidate).map_err(|e| {
        DomainError::PermissionDenied(format!(
            "Expected server executable '{}' is missing or inaccessible: {e}",
            candidate.display()
        ))
    })?;
    ensure_not_reparse_point(candidate).map_err(|e| {
        DomainError::PermissionDenied(format!(
            "Refused symlink/reparse-point expected server executable: {e}"
        ))
    })?;
    if !meta.is_file() {
        return Err(DomainError::PermissionDenied(format!(
            "Expected server executable '{}' is not a regular file.",
            candidate.display()
        )));
    }
    Ok(candidate.to_path_buf())
}

/// Resolves and validates the expected sibling `localdev-studio.exe` beside `localdev-helper.exe`.
pub fn expected_studio_executable() -> Result<PathBuf, DomainError> {
    let current = std::env::current_exe().map_err(|source| DomainError::Io {
        path: "current_exe".into(),
        source,
    })?;
    let dir = current.parent().ok_or_else(|| {
        DomainError::InvalidRequest("Cannot resolve helper executable directory.".into())
    })?;
    validate_expected_server_executable(&dir.join(DEFAULT_STUDIO_EXE_NAME))
}

fn create_manual_event() -> Result<HANDLE, DomainError> {
    let evt = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    if evt.is_null() {
        return Err(DomainError::Io {
            path: "CreateEventW".into(),
            source: std::io::Error::last_os_error(),
        });
    }
    Ok(evt)
}

fn wait_overlapped(
    handle: HANDLE,
    ov: &mut OVERLAPPED,
    timeout: Duration,
    op_label: &str,
) -> Result<u32, DomainError> {
    let ms = timeout.as_millis().min(u32::MAX as u128 - 1) as u32;
    let wait = unsafe { WaitForSingleObject(ov.hEvent, ms) };
    if wait == WAIT_TIMEOUT {
        unsafe { CancelIoEx(handle, ov) };
        let mut transferred = 0u32;
        // Wait synchronously for cancellation to finish so stack OVERLAPPED is never freed in-flight!
        unsafe { GetOverlappedResult(handle, ov, &mut transferred, 1) };
        return Err(DomainError::Io {
            path: op_label.into(),
            source: std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("Named pipe operation '{op_label}' timed out."),
            ),
        });
    }
    if wait != WAIT_OBJECT_0 {
        unsafe { CancelIoEx(handle, ov) };
        let mut transferred = 0u32;
        unsafe { GetOverlappedResult(handle, ov, &mut transferred, 1) };
        return Err(DomainError::Io {
            path: op_label.into(),
            source: std::io::Error::last_os_error(),
        });
    }
    let mut transferred = 0u32;
    let ok = unsafe { GetOverlappedResult(handle, ov, &mut transferred, 0) };
    if ok == 0 {
        return Err(DomainError::Io {
            path: op_label.into(),
            source: std::io::Error::last_os_error(),
        });
    }
    Ok(transferred)
}

fn read_exact_overlapped(
    handle: HANDLE,
    event: HANDLE,
    buf: &mut [u8],
    deadline: Instant,
) -> Result<(), DomainError> {
    let mut offset = 0usize;
    while offset < buf.len() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(DomainError::Io {
                path: "pipe read".into(),
                source: std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "Timed out reading frame from named pipe.",
                ),
            });
        }
        unsafe { ResetEvent(event) };
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = event;
        let mut read = 0u32;
        let to_read = (buf.len() - offset).min(u32::MAX as usize) as u32;
        let ok = unsafe {
            ReadFile(
                handle,
                buf[offset..].as_mut_ptr(),
                to_read,
                &mut read,
                &mut ov,
            )
        };
        let transferred = if ok != 0 {
            read
        } else {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_IO_PENDING as i32) {
                wait_overlapped(handle, &mut ov, remaining, "pipe read")?
            } else {
                return Err(DomainError::Io {
                    path: "pipe read".into(),
                    source: err,
                });
            }
        };
        if transferred == 0 {
            return Err(DomainError::Io {
                path: "pipe read".into(),
                source: std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "Named pipe closed before complete frame was received.",
                ),
            });
        }
        offset += transferred as usize;
    }
    Ok(())
}

fn write_all_overlapped(
    handle: HANDLE,
    event: HANDLE,
    buf: &[u8],
    deadline: Instant,
) -> Result<(), DomainError> {
    let mut offset = 0usize;
    while offset < buf.len() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(DomainError::Io {
                path: "pipe write".into(),
                source: std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "Timed out writing frame to named pipe.",
                ),
            });
        }
        unsafe { ResetEvent(event) };
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = event;
        let mut written = 0u32;
        let to_write = (buf.len() - offset).min(u32::MAX as usize) as u32;
        let ok = unsafe {
            WriteFile(
                handle,
                buf[offset..].as_ptr(),
                to_write,
                &mut written,
                &mut ov,
            )
        };
        let transferred = if ok != 0 {
            written
        } else {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_IO_PENDING as i32) {
                wait_overlapped(handle, &mut ov, remaining, "pipe write")?
            } else {
                return Err(DomainError::Io {
                    path: "pipe write".into(),
                    source: err,
                });
            }
        };
        if transferred == 0 {
            return Err(DomainError::Io {
                path: "pipe write".into(),
                source: std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "Named pipe accepted zero bytes during frame write.",
                ),
            });
        }
        offset += transferred as usize;
    }
    Ok(())
}

fn read_frame_raw(
    handle: HANDLE,
    event: HANDLE,
    max_bytes: usize,
    timeout: Duration,
) -> Result<Vec<u8>, DomainError> {
    let deadline = Instant::now() + timeout;
    let mut header = [0u8; FRAME_HEADER_BYTES];
    read_exact_overlapped(handle, event, &mut header, deadline)?;
    let len = u32::from_le_bytes(header) as usize;
    if len == 0 || len > max_bytes {
        return Err(DomainError::InvalidRequest(format!(
            "Rejected named pipe frame of length {len} bytes (allowed: 1..={max_bytes})."
        )));
    }
    let mut payload = vec![0u8; len];
    read_exact_overlapped(handle, event, &mut payload, deadline)?;
    Ok(payload)
}

fn write_frame_raw(
    handle: HANDLE,
    event: HANDLE,
    payload: &[u8],
    max_bytes: usize,
    timeout: Duration,
) -> Result<(), DomainError> {
    if payload.is_empty() || payload.len() > max_bytes {
        return Err(DomainError::InvalidRequest(format!(
            "Refused to send named pipe frame of length {} bytes (allowed: 1..={max_bytes}).",
            payload.len()
        )));
    }
    let deadline = Instant::now() + timeout;
    let header = (payload.len() as u32).to_le_bytes();
    write_all_overlapped(handle, event, &header, deadline)?;
    write_all_overlapped(handle, event, payload, deadline)
}

/// Queries the actual DACL SDDL string applied to an open pipe handle (used by security tests).
///
/// # Safety
/// `handle` must be a valid open Windows kernel object handle owned by the caller.
pub unsafe fn query_pipe_dacl_sddl(handle: HANDLE) -> Result<String, DomainError> {
    let mut needed = 0u32;
    unsafe {
        GetKernelObjectSecurity(
            handle,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            0,
            &mut needed,
        )
    };
    if needed == 0 {
        return Err(DomainError::Io {
            path: "GetKernelObjectSecurity(size)".into(),
            source: std::io::Error::last_os_error(),
        });
    }
    let mut sd_buf = vec![0u8; needed as usize];
    let ok = unsafe {
        GetKernelObjectSecurity(
            handle,
            DACL_SECURITY_INFORMATION,
            sd_buf.as_mut_ptr().cast(),
            needed,
            &mut needed,
        )
    };
    if ok == 0 {
        return Err(DomainError::Io {
            path: "GetKernelObjectSecurity(dacl)".into(),
            source: std::io::Error::last_os_error(),
        });
    }
    let mut sddl_ptr: *mut u16 = std::ptr::null_mut();
    let ok_str = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            sd_buf.as_mut_ptr().cast(),
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut sddl_ptr,
            std::ptr::null_mut(),
        )
    };
    if ok_str == 0 || sddl_ptr.is_null() {
        return Err(DomainError::Io {
            path: "ConvertSecurityDescriptorToStringSecurityDescriptorW".into(),
            source: std::io::Error::last_os_error(),
        });
    }
    unsafe {
        let mut len = 0usize;
        while *sddl_ptr.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(sddl_ptr, len));
        LocalFree(sddl_ptr.cast());
        Ok(s)
    }
}

/// One-shot Named Pipe server owned by the unelevated `localdev-studio.exe`.
pub struct PipeServer {
    pipe_name: String,
    handle: HANDLE,
    event: HANDLE,
    pipe_mode: u32,
    connected: bool,
}

unsafe impl Send for PipeServer {}

impl PipeServer {
    /// Creates a brand-new single-instance local Named Pipe with protected creator+`BA` DACL.
    pub fn create(pipe_name: &str) -> Result<Self, DomainError> {
        validate_pipe_name(pipe_name)?;
        let creator_sid = current_user_sid_string()
            .map_err(|e| DomainError::PermissionDenied(format!("SID lookup failed: {e}")))?;
        let sddl = build_pipe_sddl(&creator_sid)?;
        let wide_sddl = to_wide_null(&sddl);

        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let ok_sd = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide_sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut(),
            )
        };
        if ok_sd == 0 || sd.is_null() {
            return Err(DomainError::PermissionDenied(format!(
                "Failed to build pipe security descriptor: {}",
                std::io::Error::last_os_error()
            )));
        }

        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let wide_name = to_wide_null(pipe_name);
        let pipe_mode =
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        let handle = unsafe {
            CreateNamedPipeW(
                wide_name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                pipe_mode,
                1,
                PIPE_BUFFER_BYTES,
                PIPE_BUFFER_BYTES,
                5_000,
                &sa,
            )
        };
        let last_err = std::io::Error::last_os_error();
        unsafe { LocalFree(sd) };

        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            return Err(DomainError::PermissionDenied(format!(
                "Failed to create single-instance named pipe: {last_err}"
            )));
        }

        let event = match create_manual_event() {
            Ok(e) => e,
            Err(e) => {
                unsafe { CloseHandle(handle) };
                return Err(e);
            }
        };

        Ok(Self {
            pipe_name: pipe_name.to_string(),
            handle,
            event,
            pipe_mode,
            connected: false,
        })
    }

    pub fn pipe_name(&self) -> &str {
        &self.pipe_name
    }

    /// Returns the exact `dwPipeMode` flags passed to `CreateNamedPipeW`.
    pub fn pipe_mode(&self) -> u32 {
        self.pipe_mode
    }

    pub fn dacl_sddl(&self) -> Result<String, DomainError> {
        // SAFETY: `self.handle` is a live open Named Pipe handle owned by `PipeServer`.
        unsafe { query_pipe_dacl_sddl(self.handle) }
    }

    pub fn raw_handle(&self) -> HANDLE {
        self.handle
    }

    /// Waits for a single client connection, periodically invoking `abort_check` so Studio can
    /// bail immediately if the elevated helper exits early or crashes before connecting.
    pub fn accept_client_with_abort<F>(
        &mut self,
        timeout: Duration,
        mut abort_check: F,
    ) -> Result<(), DomainError>
    where
        F: FnMut() -> Option<String>,
    {
        let deadline = Instant::now() + timeout;
        unsafe { ResetEvent(self.event) };
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = self.event;

        let ok = unsafe { ConnectNamedPipe(self.handle, &mut ov) };
        if ok != 0 {
            self.connected = true;
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        match err.raw_os_error().map(|c| c as u32) {
            Some(ERROR_PIPE_CONNECTED) => {
                self.connected = true;
                return Ok(());
            }
            Some(ERROR_IO_PENDING) => {}
            _ => {
                return Err(DomainError::Io {
                    path: self.pipe_name.clone(),
                    source: err,
                });
            }
        }

        loop {
            if let Some(reason) = abort_check() {
                unsafe { CancelIoEx(self.handle, &ov) };
                let mut transferred = 0u32;
                unsafe { GetOverlappedResult(self.handle, &ov, &mut transferred, 1) };
                return Err(DomainError::PermissionDenied(reason));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                unsafe { CancelIoEx(self.handle, &ov) };
                let mut transferred = 0u32;
                unsafe { GetOverlappedResult(self.handle, &ov, &mut transferred, 1) };
                return Err(DomainError::Io {
                    path: self.pipe_name.clone(),
                    source: std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "Timed out waiting for elevated helper to connect to named pipe.",
                    ),
                });
            }
            let step = remaining.min(Duration::from_millis(200));
            let wait = unsafe { WaitForSingleObject(self.event, step.as_millis() as u32) };
            if wait == WAIT_OBJECT_0 {
                let mut transferred = 0u32;
                let ok_res = unsafe { GetOverlappedResult(self.handle, &ov, &mut transferred, 0) };
                if ok_res == 0 {
                    return Err(DomainError::Io {
                        path: self.pipe_name.clone(),
                        source: std::io::Error::last_os_error(),
                    });
                }
                self.connected = true;
                return Ok(());
            }
            if wait != WAIT_TIMEOUT {
                unsafe { CancelIoEx(self.handle, &ov) };
                let mut transferred = 0u32;
                unsafe { GetOverlappedResult(self.handle, &ov, &mut transferred, 1) };
                return Err(DomainError::Io {
                    path: self.pipe_name.clone(),
                    source: std::io::Error::last_os_error(),
                });
            }
        }
    }

    pub fn client_process_id(&self) -> Result<u32, DomainError> {
        let mut pid = 0u32;
        let ok = unsafe { GetNamedPipeClientProcessId(self.handle, &mut pid) };
        if ok == 0 || pid == 0 {
            return Err(DomainError::PermissionDenied(format!(
                "Failed to query named pipe client PID: {}",
                std::io::Error::last_os_error()
            )));
        }
        Ok(pid)
    }

    pub fn write_frame(
        &self,
        payload: &[u8],
        max_bytes: usize,
        timeout: Duration,
    ) -> Result<(), DomainError> {
        write_frame_raw(self.handle, self.event, payload, max_bytes, timeout)
    }

    pub fn read_frame(&self, max_bytes: usize, timeout: Duration) -> Result<Vec<u8>, DomainError> {
        read_frame_raw(self.handle, self.event, max_bytes, timeout)
    }
}

impl Drop for PipeServer {
    fn drop(&mut self) {
        if self.connected {
            unsafe { DisconnectNamedPipe(self.handle) };
        }
        unsafe {
            CloseHandle(self.event);
            CloseHandle(self.handle);
        }
    }
}

/// Authenticated Named Pipe client used by the elevated `localdev-helper.exe`.
pub struct PipeClient {
    handle: HANDLE,
    event: HANDLE,
}

unsafe impl Send for PipeClient {}

impl PipeClient {
    /// Connects with `SECURITY_IDENTIFICATION` (blocking impersonation of the elevated helper
    /// token) and authenticates the server process via `GetNamedPipeServerProcessId` +
    /// `capture_process_identity` + exact normalized executable path check before any I/O.
    pub fn connect_and_verify(
        pipe_name: &str,
        expected_server_exe: &Path,
        timeout: Duration,
    ) -> Result<(Self, ProcessIdentity), DomainError> {
        validate_pipe_name(pipe_name)?;
        let wide_name = to_wide_null(pipe_name);
        let deadline = Instant::now() + timeout;

        let handle = loop {
            let h = unsafe {
                CreateFileW(
                    wide_name.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    std::ptr::null_mut(),
                )
            };
            if h != INVALID_HANDLE_VALUE && !h.is_null() {
                break h;
            }
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(25));
                continue;
            }
            return Err(DomainError::PermissionDenied(format!(
                "Failed to connect to LocalDev Studio named pipe: {err}"
            )));
        };

        let event = match create_manual_event() {
            Ok(e) => e,
            Err(e) => {
                unsafe { CloseHandle(handle) };
                return Err(e);
            }
        };

        let client = Self { handle, event };
        let identity = unsafe { verify_pipe_server_identity(client.handle, expected_server_exe)? };
        Ok((client, identity))
    }

    pub fn read_frame(&self, max_bytes: usize, timeout: Duration) -> Result<Vec<u8>, DomainError> {
        read_frame_raw(self.handle, self.event, max_bytes, timeout)
    }

    pub fn write_frame(
        &self,
        payload: &[u8],
        max_bytes: usize,
        timeout: Duration,
    ) -> Result<(), DomainError> {
        write_frame_raw(self.handle, self.event, payload, max_bytes, timeout)
    }
}

impl Drop for PipeClient {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.event);
            CloseHandle(self.handle);
        }
    }
}

/// Verifies the live Named Pipe server process matches `expected_server_exe` using OS-resolved
/// PID -> `ProcessIdentity` (`creation_time_100ns` + dynamic-buffer `QueryFullProcessImageNameW`).
///
/// NOTE (Phase 7 M6): Authenticode publisher thumbprint verification will be added right after
/// the executable-path check once release binaries are signed. It is NOT implemented yet.
///
/// # Safety
/// `pipe_handle` must be a valid open Named Pipe client handle.
pub unsafe fn verify_pipe_server_identity(
    pipe_handle: HANDLE,
    expected_server_exe: &Path,
) -> Result<ProcessIdentity, DomainError> {
    let mut server_pid = 0u32;
    let ok = unsafe { GetNamedPipeServerProcessId(pipe_handle, &mut server_pid) };
    if ok == 0 || server_pid == 0 {
        return Err(DomainError::PermissionDenied(format!(
            "Failed to query named pipe server PID: {}",
            std::io::Error::last_os_error()
        )));
    }
    let identity = capture_process_identity(server_pid).map_err(|e| {
        DomainError::PermissionDenied(format!(
            "Failed to capture pipe server process identity (PID {server_pid}): {e}"
        ))
    })?;
    let validated_expected = validate_expected_server_executable(expected_server_exe)?;
    let expected_norm = normalize_exe_path(&validated_expected);
    let actual_norm = normalize_exe_path(Path::new(&identity.executable_path));
    if actual_norm != expected_norm {
        return Err(DomainError::PermissionDenied(format!(
            "Refused unauthorized named pipe server (PID {server_pid}, exe '{}', expected '{}').",
            identity.executable_path,
            expected_server_exe.display()
        )));
    }
    Ok(identity)
}
