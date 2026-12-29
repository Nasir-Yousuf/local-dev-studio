use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};

use localdev_core::CoreError;
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_ATTRIBUTE_TEMPORARY, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Resolves the current Windows user SID string (e.g. `S-1-5-21-...`) for strict protected DACLs.
pub fn current_user_sid_string() -> Result<String, CoreError> {
    let mut token = std::ptr::null_mut();
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    if ok == 0 {
        return Err(CoreError::Io {
            path: "OpenProcessToken".into(),
            source: std::io::Error::last_os_error(),
        });
    }

    let mut needed: u32 = 0;
    unsafe { GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed) };
    if needed == 0 {
        let source = std::io::Error::last_os_error();
        unsafe { CloseHandle(token) };
        return Err(CoreError::Io {
            path: "GetTokenInformation(size)".into(),
            source,
        });
    }

    let mut buf = vec![0u8; needed as usize];
    let ok_info = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr().cast(),
            needed,
            &mut needed,
        )
    };
    unsafe { CloseHandle(token) };
    if ok_info == 0 {
        return Err(CoreError::Io {
            path: "GetTokenInformation(TokenUser)".into(),
            source: std::io::Error::last_os_error(),
        });
    }

    let token_user = unsafe { &*(buf.as_ptr() as *const TOKEN_USER) };
    let mut sid_str_ptr: *mut u16 = std::ptr::null_mut();
    let ok_sid = unsafe { ConvertSidToStringSidW(token_user.User.Sid, &mut sid_str_ptr) };
    if ok_sid == 0 || sid_str_ptr.is_null() {
        return Err(CoreError::Io {
            path: "ConvertSidToStringSidW".into(),
            source: std::io::Error::last_os_error(),
        });
    }

    let mut len = 0usize;
    unsafe {
        while *sid_str_ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(sid_str_ptr, len);
        let result = String::from_utf16_lossy(slice);
        LocalFree(sid_str_ptr.cast());
        Ok(result)
    }
}

/// Resolves the authoritative Windows `System32` directory via `GetSystemDirectoryW`
/// instead of trusting mutable `%SystemRoot%` / `%WINDIR%` environment variables.
pub fn windows_system32_dir() -> Result<PathBuf, CoreError> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buf = vec![0u16; 260];
    let needed = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) };
    if needed == 0 {
        return Err(CoreError::Io {
            path: "GetSystemDirectoryW".into(),
            source: std::io::Error::last_os_error(),
        });
    }
    let len = if (needed as usize) >= buf.len() {
        buf.resize((needed as usize) + 1, 0);
        let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) };
        if n == 0 || (n as usize) >= buf.len() {
            return Err(CoreError::Io {
                path: "GetSystemDirectoryW(resize)".into(),
                source: std::io::Error::last_os_error(),
            });
        }
        n as usize
    } else {
        needed as usize
    };
    Ok(PathBuf::from(OsString::from_wide(&buf[..len])))
}

/// Checks that `path` is NOT a Windows reparse point (symlink or junction).
pub fn ensure_not_reparse_point(path: &Path) -> Result<(), CoreError> {
    let meta = fs::symlink_metadata(path).map_err(|source| CoreError::Io {
        path: path.display().to_string(),
        source,
    })?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(CoreError::PathBoundary(format!(
            "Refused to traverse Windows reparse point/symlink: {}",
            path.display()
        )));
    }
    Ok(())
}

/// Short-lived secret file created with:
/// - Protected owner-only NTFS DACL (`D:P(A;;FA;;;<current-user-SID>)`, inheritance stripped)
/// - `CREATE_NEW` + `FILE_FLAG_OPEN_REPARSE_POINT` (never overwrites or follows symlinks)
/// - Zero-overwrite + deletion in `Drop`
///
/// Used primarily for ephemeral MySQL `--defaults-extra-file` credential files so
/// database passwords never appear in process arguments or logs.
pub struct SecureTempFile {
    path: PathBuf,
    content_len: u64,
}

impl SecureTempFile {
    /// Creates a brand-new owner-only temp file inside `dir` containing `secret_bytes`.
    pub fn create(
        dir: &Path,
        prefix: &str,
        extension: &str,
        secret_bytes: &[u8],
    ) -> Result<Self, CoreError> {
        if !dir.is_absolute() {
            return Err(CoreError::Validation(
                "SecureTempFile directory must be absolute.".into(),
            ));
        }
        fs::create_dir_all(dir).map_err(|source| CoreError::Io {
            path: dir.display().to_string(),
            source,
        })?;
        ensure_not_reparse_point(dir)?;

        let sid = current_user_sid_string()?;
        // Protected DACL granting Full Access exclusively to the current user SID (no inheritance).
        let sddl = format!("D:P(A;;FA;;;{sid})");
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
            return Err(CoreError::Io {
                path: "ConvertStringSecurityDescriptorToSecurityDescriptorW".into(),
                source: std::io::Error::last_os_error(),
            });
        }

        let filename = format!("{prefix}-{}.{extension}", uuid::Uuid::new_v4());
        let path = dir.join(filename);
        let wide_path = to_wide_null(&path.to_string_lossy());

        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };

        // Allow FILE_SHARE_READ so `mysql.exe` / `mysqldump.exe` / `mysqladmin.exe` child
        // processes running under the exact same user SID can open `--defaults-extra-file`.
        let handle = unsafe {
            CreateFileW(
                wide_path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ,
                &sa,
                CREATE_NEW,
                FILE_ATTRIBUTE_TEMPORARY | FILE_ATTRIBUTE_HIDDEN | FILE_FLAG_OPEN_REPARSE_POINT,
                std::ptr::null_mut(),
            )
        };
        let create_err = if handle == INVALID_HANDLE_VALUE {
            Some(std::io::Error::last_os_error())
        } else {
            None
        };
        unsafe { LocalFree(sd) };

        if let Some(source) = create_err {
            return Err(CoreError::Io {
                path: path.display().to_string(),
                source,
            });
        }

        // SAFETY: `handle` is valid, uniquely owned, and non-invalid.
        let mut file = unsafe { fs::File::from_raw_handle(handle.cast()) };
        if let Err(source) = file.write_all(secret_bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(CoreError::Io {
                path: path.display().to_string(),
                source,
            });
        }

        // Verify the newly created file is not a reparse point.
        if let Err(e) = ensure_not_reparse_point(&path) {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(e);
        }

        Ok(Self {
            path,
            content_len: secret_bytes.len() as u64,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for SecureTempFile {
    fn drop(&mut self) {
        if !self.path.exists() {
            return;
        }
        // Best-effort zero-overwrite without following reparse points before unlinking.
        if ensure_not_reparse_point(&self.path).is_ok()
            && let Ok(mut f) = OpenOptions::new().write(true).open(&self.path)
        {
            let zeros = vec![0u8; self.content_len.min(64 * 1024) as usize];
            if !zeros.is_empty() {
                let _ = f.seek(SeekFrom::Start(0));
                let _ = f.write_all(&zeros);
                let _ = f.sync_all();
            }
        }
        let _ = fs::remove_file(&self.path);
    }
}

/// Cleans up stale ephemeral credential files left behind inside `dir` after a crash.
/// Never touches directories or non-matching files, and never follows reparse points.
pub fn cleanup_stale_secure_files(dir: &Path, prefix: &str) -> usize {
    if !dir.is_dir() || ensure_not_reparse_point(dir).is_err() {
        return 0;
    }
    let mut cleaned = 0usize;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".cnf"))
                && ensure_not_reparse_point(&p).is_ok()
                && p.is_file()
                && fs::remove_file(&p).is_ok()
            {
                cleaned += 1;
            }
        }
    }
    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_owner_only_temp_file_and_cleans_up_on_drop() {
        let tmp = tempfile::tempdir().unwrap();
        let secret = b"[client]\npassword=canary_dacl_secret_42\n";
        let path_copy;
        {
            let secure = SecureTempFile::create(tmp.path(), "mysql-auth", "cnf", secret).unwrap();
            path_copy = secure.path().to_path_buf();
            assert!(path_copy.is_file());
            assert_eq!(fs::read(&path_copy).unwrap(), secret);
            ensure_not_reparse_point(&path_copy).unwrap();
        }
        assert!(
            !path_copy.exists(),
            "SecureTempFile must be deleted on Drop"
        );
    }

    #[test]
    fn cleanup_stale_secure_files_removes_only_matching_cnf_files() {
        let tmp = tempfile::tempdir().unwrap();
        let stale = tmp.path().join("localdev-mysql-stale.cnf");
        let keep = tmp.path().join("keep-me.txt");
        fs::write(&stale, b"stale").unwrap();
        fs::write(&keep, b"keep").unwrap();

        let removed = cleanup_stale_secure_files(tmp.path(), "localdev-mysql-");
        assert_eq!(removed, 1);
        assert!(!stale.exists());
        assert!(keep.exists());
    }

    #[test]
    fn current_user_sid_is_valid_sddl_sid() {
        let sid = current_user_sid_string().unwrap();
        assert!(sid.starts_with("S-1-"), "Unexpected SID format: {sid}");
    }
}
