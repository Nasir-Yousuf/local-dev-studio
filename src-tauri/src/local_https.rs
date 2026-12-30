use std::path::{Path, PathBuf};
use std::process::Command;

use localdev_core::{ApiError, ErrorCode, StoragePaths};
use localdev_domains::validate_local_domain;
use serde::{Deserialize, Serialize};

use sha2::{Digest, Sha256};

pub const LOCAL_CA_SUBJECT: &str = "CN=LocalDev Studio Local CA";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalHttpsStatus {
    pub openssl_available: bool,
    pub openssl_path: Option<String>,
    pub ca_cert_exists: bool,
    pub ca_cert_path: String,
    pub ca_subject: String,
    pub ca_sha256_fingerprint: Option<String>,
    pub certs_dir: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpsTrustPreview {
    pub domain: String,
    pub ca_cert_path: String,
    pub ca_cert_exists: bool,
    pub ca_subject: String,
    pub ca_sha256_fingerprint: Option<String>,
    pub leaf_cert_path: String,
    pub leaf_key_path: String,
    pub trust_store_impact: String,
    pub manual_trust_command: String,
    pub manual_remove_command: String,
}

pub fn ssl_root_dir(paths: &StoragePaths) -> PathBuf {
    paths.config_dir().join("ssl")
}

pub fn ca_cert_path(paths: &StoragePaths) -> PathBuf {
    ssl_root_dir(paths).join("localdev-root-ca.pem")
}

pub fn ca_key_path(paths: &StoragePaths) -> PathBuf {
    ssl_root_dir(paths).join("localdev-root-ca.key")
}

/// Read-only search for `openssl.exe` in managed Apache/PHP runtime directories or Git for Windows.
pub fn detect_openssl_executable(paths: &StoragePaths) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for parent in [paths.runtime_apache_dir(), paths.runtime_php_dir()] {
        if let Ok(entries) = std::fs::read_dir(&parent) {
            for e in entries.flatten() {
                let p = e.path();
                candidates.push(p.join("bin").join("openssl.exe"));
                candidates.push(p.join("openssl.exe"));
            }
        }
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        candidates.push(
            PathBuf::from(pf)
                .join("Git")
                .join("usr")
                .join("bin")
                .join("openssl.exe"),
        );
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn compute_file_sha256_fingerprint(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let digest = Sha256::digest(&bytes);
    Some(
        digest
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":"),
    )
}

pub fn get_local_https_status(paths: &StoragePaths) -> LocalHttpsStatus {
    let openssl = detect_openssl_executable(paths);
    let ca = ca_cert_path(paths);
    let exists = ca.is_file();
    LocalHttpsStatus {
        openssl_available: openssl.is_some(),
        openssl_path: openssl.map(|p| p.display().to_string()),
        ca_cert_exists: exists,
        ca_cert_path: ca.display().to_string(),
        ca_subject: LOCAL_CA_SUBJECT.into(),
        ca_sha256_fingerprint: if exists {
            compute_file_sha256_fingerprint(&ca)
        } else {
            None
        },
        certs_dir: ssl_root_dir(paths).display().to_string(),
    }
}

/// Returns an honest, read-only preview of what trusting a local `.test` CA/cert involves.
/// Never modifies the Windows Certificate Store silently.
pub fn preview_local_https_cert(
    paths: &StoragePaths,
    raw_domain: &str,
) -> Result<HttpsTrustPreview, ApiError> {
    let domain = validate_local_domain(raw_domain).map_err(ApiError::from)?;
    let ssl = ssl_root_dir(paths);
    let ca = ca_cert_path(paths);
    let exists = ca.is_file();
    let leaf_cert = ssl.join(format!("{domain}.crt"));
    let leaf_key = ssl.join(format!("{domain}.key"));
    Ok(HttpsTrustPreview {
        domain,
        ca_cert_path: ca.display().to_string(),
        ca_cert_exists: exists,
        ca_subject: LOCAL_CA_SUBJECT.into(),
        ca_sha256_fingerprint: if exists {
            compute_file_sha256_fingerprint(&ca)
        } else {
            None
        },
        leaf_cert_path: leaf_cert.display().to_string(),
        leaf_key_path: leaf_key.display().to_string(),
        trust_store_impact: "Adds 'LocalDev Studio Local CA' to your Windows Current User Trusted Root Certification Authorities store ONLY when you explicitly click Trust CA. Local HTTPS is strictly optional; HTTP-only remains the default.".into(),
        manual_trust_command: format!("certutil -user -addstore Root \"{}\"", ca.display()),
        manual_remove_command: "certutil -user -delstore Root \"LocalDev Studio Local CA\"".into(),
    })
}

/// Generates a local CA (if missing) and a `.test` leaf cert using direct argv `openssl.exe`.
/// Never modifies the Windows Certificate Store!
pub fn generate_local_test_cert(
    paths: &StoragePaths,
    raw_domain: &str,
) -> Result<HttpsTrustPreview, ApiError> {
    let domain = validate_local_domain(raw_domain).map_err(ApiError::from)?;
    let openssl = detect_openssl_executable(paths).ok_or_else(|| {
        ApiError::new(
            ErrorCode::PrerequisiteMissing,
            "openssl.exe was not found in managed Apache/PHP runtimes or Git for Windows.",
        )
        .with_remediation(
            "Continue using HTTP-only (default), or import Apache/PHP containing openssl.exe.",
        )
    })?;
    let ssl = ssl_root_dir(paths);
    std::fs::create_dir_all(&ssl).map_err(|e| {
        ApiError::new(ErrorCode::IoError, "Failed to create SSL directory.")
            .with_detail(e.to_string())
    })?;

    let ca_cert = ca_cert_path(paths);
    let ca_key = ca_key_path(paths);
    if !ca_cert.is_file() || !ca_key.is_file() {
        run_openssl(
            &openssl,
            &[
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-keyout",
                &ca_key.display().to_string(),
                "-out",
                &ca_cert.display().to_string(),
                "-days",
                "825",
                "-subj",
                "/CN=LocalDev Studio Local CA",
            ],
        )?;
    }

    let leaf_key = ssl.join(format!("{domain}.key"));
    let leaf_csr = ssl.join(format!("{domain}.csr"));
    let leaf_crt = ssl.join(format!("{domain}.crt"));
    let ext_file = ssl.join(format!("{domain}.ext"));
    std::fs::write(
        &ext_file,
        format!("subjectAltName=DNS:{domain}\nbasicConstraints=CA:FALSE\nkeyUsage=digitalSignature,keyEncipherment\n"),
    )
    .map_err(|e| ApiError::new(ErrorCode::IoError, e.to_string()))?;

    run_openssl(
        &openssl,
        &[
            "req",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            &leaf_key.display().to_string(),
            "-out",
            &leaf_csr.display().to_string(),
            "-subj",
            &format!("/CN={domain}"),
        ],
    )?;
    run_openssl(
        &openssl,
        &[
            "x509",
            "-req",
            "-in",
            &leaf_csr.display().to_string(),
            "-CA",
            &ca_cert.display().to_string(),
            "-CAkey",
            &ca_key.display().to_string(),
            "-CAcreateserial",
            "-out",
            &leaf_crt.display().to_string(),
            "-days",
            "365",
            "-extfile",
            &ext_file.display().to_string(),
        ],
    )?;
    let _ = std::fs::remove_file(&leaf_csr);
    let _ = std::fs::remove_file(&ext_file);
    preview_local_https_cert(paths, &domain)
}

/// Explicitly trusts or removes the generated local CA in the **Current User** Root store.
/// Requires `confirmed: true`; resolves `certutil.exe` directly from System32 (`zero shell`).
pub fn manage_windows_user_root_ca(
    paths: &StoragePaths,
    trust: bool,
    confirmed: bool,
) -> Result<String, ApiError> {
    if !confirmed {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Explicit user confirmation is required before changing the Windows certificate store.",
        ));
    }
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let certutil = PathBuf::from(sys_root)
        .join("System32")
        .join("certutil.exe");
    let ca = ca_cert_path(paths);
    if trust && !ca.is_file() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            "Generate a local CA certificate before requesting trust.",
        ));
    }
    let mut cmd = Command::new(&certutil);
    if trust {
        cmd.args(["-user", "-addstore", "Root"]).arg(&ca);
    } else {
        cmd.args(["-user", "-delstore", "Root", "LocalDev Studio Local CA"]);
    }
    let out = cmd.output().map_err(|e| {
        ApiError::new(ErrorCode::IoError, "Failed to invoke certutil.exe.")
            .with_detail(e.to_string())
    })?;
    if !out.status.success() {
        return Err(ApiError::new(
            ErrorCode::InternalError,
            format!(
                "certutil exited with {:?}: {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ));
    }
    Ok(if trust {
        "Trusted LocalDev Studio Local CA in Current User Root store.".into()
    } else {
        "Removed LocalDev Studio Local CA from Current User Root store.".into()
    })
}

fn run_openssl(exe: &Path, args: &[&str]) -> Result<(), ApiError> {
    let out = Command::new(exe).args(args).output().map_err(|e| {
        ApiError::new(ErrorCode::IoError, "Failed to run openssl.exe.").with_detail(e.to_string())
    })?;
    if !out.status.success() {
        return Err(ApiError::new(
            ErrorCode::InternalError,
            format!(
                "openssl failed ({:?}): {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_https_cert_only_for_valid_test_domains() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
        let prev = preview_local_https_cert(&paths, "demo-shop.test").unwrap();
        assert_eq!(prev.domain, "demo-shop.test");
        assert_eq!(prev.ca_subject, LOCAL_CA_SUBJECT);
        assert!(!prev.ca_cert_exists);
        assert!(prev.ca_sha256_fingerprint.is_none());
        assert!(
            prev.manual_trust_command
                .contains("certutil -user -addstore Root")
        );
        assert!(prev.trust_store_impact.contains("ONLY when you explicitly"));

        let ca = ca_cert_path(&paths);
        std::fs::create_dir_all(ca.parent().unwrap()).unwrap();
        std::fs::write(&ca, b"dummy-ca-pem").unwrap();
        let prev_with_ca = preview_local_https_cert(&paths, "demo-shop.test").unwrap();
        assert!(prev_with_ca.ca_cert_exists);
        assert!(prev_with_ca.ca_sha256_fingerprint.is_some());

        assert!(preview_local_https_cert(&paths, "evil.com").is_err());
        assert!(preview_local_https_cert(&paths, "localhost").is_err());
        assert!(manage_windows_user_root_ca(&paths, true, false).is_err());
    }
}
