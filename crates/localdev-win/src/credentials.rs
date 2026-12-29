use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use localdev_core::CoreError;
use windows_sys::Win32::Security::Credentials::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
    CredDeleteW, CredFree, CredReadW, CredWriteW,
};

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Stores a secret in Windows Credential Manager (DPAPI-protected per user).
/// Targets should be namespaced, e.g. `LocalDevStudio/mysql/<instance-id>/root`.
pub fn store_secret(target: &str, username: &str, secret: &str) -> Result<(), CoreError> {
    let mut wide_target = to_wide_null(target);
    let mut wide_user = to_wide_null(username);
    let mut secret_bytes = secret.as_bytes().to_vec();
    if secret_bytes.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
        secret_bytes.fill(0);
        return Err(CoreError::Validation(format!(
            "Credential secret exceeds Windows Credential Manager maximum size ({} bytes).",
            CRED_MAX_CREDENTIAL_BLOB_SIZE
        )));
    }

    let cred = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: wide_target.as_mut_ptr(),
        Comment: std::ptr::null_mut(),
        LastWritten: unsafe { std::mem::zeroed() },
        CredentialBlobSize: secret_bytes.len() as u32,
        CredentialBlob: secret_bytes.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: std::ptr::null_mut(),
        TargetAlias: std::ptr::null_mut(),
        UserName: wide_user.as_mut_ptr(),
    };

    // SAFETY: All pointers remain valid for the duration of `CredWriteW`.
    let ok = unsafe { CredWriteW(&cred, 0) };
    // Best-effort clear of secret buffer in memory.
    secret_bytes.fill(0);

    if ok == 0 {
        return Err(CoreError::Io {
            path: target.to_string(),
            source: std::io::Error::last_os_error(),
        });
    }
    Ok(())
}

/// Reads a stored secret from Windows Credential Manager.
pub fn read_secret(target: &str) -> Result<Option<String>, CoreError> {
    let wide_target = to_wide_null(target);
    let mut pcred: *mut CREDENTIALW = std::ptr::null_mut();

    let ok = unsafe { CredReadW(wide_target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut pcred) };
    if ok == 0 {
        let err = std::io::Error::last_os_error();
        // ERROR_NOT_FOUND (1168) -> None
        if err.raw_os_error() == Some(1168) {
            return Ok(None);
        }
        return Err(CoreError::Io {
            path: target.to_string(),
            source: err,
        });
    }

    if pcred.is_null() {
        return Err(CoreError::Io {
            path: target.to_string(),
            source: std::io::Error::other("CredReadW returned a null credential pointer."),
        });
    }

    let result = unsafe {
        let cred = &*pcred;
        let len = cred.CredentialBlobSize as usize;
        if len == 0 {
            Ok(String::new())
        } else if cred.CredentialBlob.is_null() {
            Err(CoreError::Io {
                path: target.to_string(),
                source: std::io::Error::other(
                    "CredReadW returned a null CredentialBlob pointer with non-zero length.",
                ),
            })
        } else {
            let bytes = std::slice::from_raw_parts(cred.CredentialBlob, len);
            String::from_utf8(bytes.to_vec())
                .map_err(|_| CoreError::Validation("Stored credential is not valid UTF-8.".into()))
        }
    };

    unsafe { CredFree(pcred.cast()) };
    result.map(Some)
}

/// Deletes a secret from Windows Credential Manager (idempotent if missing).
pub fn delete_secret(target: &str) -> Result<(), CoreError> {
    let wide_target = to_wide_null(target);
    let ok = unsafe { CredDeleteW(wide_target.as_ptr(), CRED_TYPE_GENERIC, 0) };
    if ok == 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(1168) {
            return Ok(());
        }
        return Err(CoreError::Io {
            path: target.to_string(),
            source: err,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_deletes_windows_credential() {
        let target = format!("LocalDevStudio/test/{}", uuid::Uuid::new_v4());
        store_secret(&target, "localdev_test", "canary_cred_value_123").unwrap();
        assert_eq!(
            read_secret(&target).unwrap().as_deref(),
            Some("canary_cred_value_123")
        );
        delete_secret(&target).unwrap();
        assert_eq!(read_secret(&target).unwrap(), None);
        // Deleting again must be idempotent.
        delete_secret(&target).unwrap();
    }

    #[test]
    fn handles_empty_secret_and_rejects_oversized_secret() {
        let target = format!("LocalDevStudio/test/{}", uuid::Uuid::new_v4());
        store_secret(&target, "localdev_test", "").unwrap();
        assert_eq!(read_secret(&target).unwrap().as_deref(), Some(""));
        delete_secret(&target).unwrap();

        let oversized = "x".repeat(CRED_MAX_CREDENTIAL_BLOB_SIZE as usize + 1);
        assert!(matches!(
            store_secret(&target, "localdev_test", &oversized),
            Err(CoreError::Validation(_))
        ));
    }
}
