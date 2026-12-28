use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use localdev_core::StoragePaths;
use localdev_runtime::{
    ChecksumAlgorithm, VerificationStatus, cleanup_staging_dir, compute_file_hash,
    verify_archive_checksum,
};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::error::PhpError;
use crate::ini::{IniUpdateResult, update_managed_php_ini};

pub const CA_BUNDLE_FILENAME: &str = "cacert.pem";
pub const MAX_CA_BUNDLE_BYTES: u64 = 10 * 1024 * 1024; // 10 MiB
const MAX_CA_BACKUPS: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaBundleInfo {
    pub path: String,
    pub exists: bool,
    pub size_bytes: u64,
    pub certificate_count: usize,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaBundleImportResult {
    pub bundle_path: String,
    pub backup_path: Option<String>,
    pub certificate_count: usize,
    pub sha256: String,
    pub verification_status: VerificationStatus,
}

fn strip_verbatim(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

pub fn managed_ca_bundle_path(paths: &StoragePaths) -> PathBuf {
    paths.runtime_ca_dir().join(CA_BUNDLE_FILENAME)
}

/// Validates PEM certificate bundle structure strictly.
/// Requires at least one well-formed `CERTIFICATE` block and refuses private keys or null bytes.
pub fn validate_pem_bundle(content: &str) -> Result<usize, PhpError> {
    if content.is_empty() || content.contains('\0') {
        return Err(PhpError::ValidationFailed(
            "CA bundle file is empty or contains null bytes.".into(),
        ));
    }
    if content.contains("PRIVATE KEY-----") {
        return Err(PhpError::ValidationFailed(
            "Refused PEM file containing a PRIVATE KEY block. A public CA certificate bundle only is allowed."
                .into(),
        ));
    }

    let mut in_cert = false;
    let mut cert_body_len = 0usize;
    let mut cert_count = 0usize;

    for raw in content.lines() {
        let line = raw.trim();
        if line == "-----BEGIN CERTIFICATE-----" {
            if in_cert {
                return Err(PhpError::ValidationFailed(
                    "Malformed PEM: nested BEGIN CERTIFICATE header.".into(),
                ));
            }
            in_cert = true;
            cert_body_len = 0;
        } else if line == "-----END CERTIFICATE-----" {
            if !in_cert || cert_body_len < 16 {
                return Err(PhpError::ValidationFailed(
                    "Malformed PEM: empty or unmatched END CERTIFICATE marker.".into(),
                ));
            }
            in_cert = false;
            cert_count += 1;
        } else if in_cert {
            if line.is_empty()
                || !line
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
            {
                return Err(PhpError::ValidationFailed(
                    "Malformed PEM: invalid base64 character inside CERTIFICATE block.".into(),
                ));
            }
            cert_body_len += line.len();
        }
    }

    if in_cert {
        return Err(PhpError::ValidationFailed(
            "Malformed PEM: unterminated BEGIN CERTIFICATE block.".into(),
        ));
    }
    if cert_count == 0 {
        return Err(PhpError::ValidationFailed(
            "No valid X.509 PEM certificate blocks found in file.".into(),
        ));
    }

    Ok(cert_count)
}

/// Inspects the managed `<DataRoot>\runtimes\ca\cacert.pem` bundle (read-only).
pub fn inspect_managed_ca_bundle(paths: &StoragePaths) -> CaBundleInfo {
    let target = managed_ca_bundle_path(paths);
    if !target.is_file() {
        return CaBundleInfo {
            path: strip_verbatim(&target).display().to_string(),
            exists: false,
            size_bytes: 0,
            certificate_count: 0,
            sha256: None,
        };
    }
    let size_bytes = fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
    let certificate_count = fs::read_to_string(&target)
        .ok()
        .and_then(|c| validate_pem_bundle(&c).ok())
        .unwrap_or(0);
    let sha256 = compute_file_hash(
        &target,
        ChecksumAlgorithm::Sha256,
        &CancellationToken::new(),
    )
    .ok();
    CaBundleInfo {
        path: strip_verbatim(&target).display().to_string(),
        exists: true,
        size_bytes,
        certificate_count,
        sha256,
    }
}

fn backup_existing_bundle(
    paths: &StoragePaths,
    target: &Path,
) -> Result<Option<PathBuf>, PhpError> {
    if !target.is_file() {
        return Ok(None);
    }
    let backup_dir = paths.backups_config_dir().join("ca");
    fs::create_dir_all(&backup_dir).map_err(|source| PhpError::Io {
        path: backup_dir.display().to_string(),
        source,
    })?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let dest = backup_dir.join(format!("cacert.pem.{stamp}.bak"));
    fs::copy(target, &dest).map_err(|source| PhpError::Io {
        path: dest.display().to_string(),
        source,
    })?;

    if let Ok(entries) = fs::read_dir(&backup_dir) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("cacert.pem.") && n.ends_with(".bak"))
            })
            .collect();
        files.sort();
        if files.len() > MAX_CA_BACKUPS {
            let remove_count = files.len() - MAX_CA_BACKUPS;
            for old in files.into_iter().take(remove_count) {
                let _ = fs::remove_file(old);
            }
        }
    }
    Ok(Some(dest))
}

/// Safely imports a local `cacert.pem` into `<DataRoot>\runtimes\ca\cacert.pem`:
/// - Never modifies Windows system certificate store
/// - Validates size limit (10 MiB), PEM certificate blocks, and optional SHA-256
/// - Stages into `<DataRoot>\cache\staging\<uuid>\`, backs up existing bundle, replaces atomically
/// - Preserves existing valid bundle on any error or cancellation
pub fn import_ca_bundle(
    paths: &StoragePaths,
    source_path: &Path,
    expected_sha256: Option<&str>,
    cancel: &CancellationToken,
) -> Result<CaBundleImportResult, PhpError> {
    if cancel.is_cancelled() {
        return Err(PhpError::ValidationFailed(
            "CA bundle import cancelled.".into(),
        ));
    }
    paths.ensure_layout()?;

    if !source_path.is_file() {
        return Err(PhpError::ValidationFailed(format!(
            "CA bundle file does not exist: {}",
            source_path.display()
        )));
    }
    let len = fs::metadata(source_path)
        .map_err(|source| PhpError::Io {
            path: source_path.display().to_string(),
            source,
        })?
        .len();
    if len == 0 || len > MAX_CA_BUNDLE_BYTES {
        return Err(PhpError::ValidationFailed(format!(
            "CA bundle size must be between 1 byte and {MAX_CA_BUNDLE_BYTES} bytes."
        )));
    }

    let content = fs::read_to_string(source_path).map_err(|source| PhpError::Io {
        path: source_path.display().to_string(),
        source,
    })?;
    let cert_count = validate_pem_bundle(&content)?;

    let (checksum, status) = verify_archive_checksum(
        source_path,
        ChecksumAlgorithm::Sha256,
        expected_sha256,
        cancel,
    )
    .map_err(|e| PhpError::ValidationFailed(e.to_string()))?;

    if status == VerificationStatus::ChecksumMismatch {
        return Err(PhpError::ValidationFailed(format!(
            "CA bundle SHA-256 mismatch: expected {}, got {}.",
            checksum.expected.unwrap_or_default(),
            checksum.actual
        )));
    }

    // Write staged copy inside DataRoot\cache\staging\<uuid>\ before promoting.
    let staging_dir = paths.cache_staging_dir().join(Uuid::new_v4().to_string());
    fs::create_dir_all(&staging_dir).map_err(|source| PhpError::Io {
        path: staging_dir.display().to_string(),
        source,
    })?;
    let staged_file = staging_dir.join(CA_BUNDLE_FILENAME);
    let write_res = (|| -> Result<(), PhpError> {
        let mut f = File::create(&staged_file).map_err(|source| PhpError::Io {
            path: staged_file.display().to_string(),
            source,
        })?;
        f.write_all(content.as_bytes())
            .map_err(|source| PhpError::Io {
                path: staged_file.display().to_string(),
                source,
            })?;
        f.sync_all().map_err(|source| PhpError::Io {
            path: staged_file.display().to_string(),
            source,
        })?;
        Ok(())
    })();
    if let Err(e) = write_res {
        cleanup_staging_dir(&staging_dir);
        return Err(e);
    }

    if cancel.is_cancelled() {
        cleanup_staging_dir(&staging_dir);
        return Err(PhpError::ValidationFailed(
            "CA bundle import cancelled.".into(),
        ));
    }

    let target = managed_ca_bundle_path(paths);
    let backup_path = backup_existing_bundle(paths, &target).inspect_err(|_| {
        cleanup_staging_dir(&staging_dir);
    })?;

    if let Err(source) = fs::rename(&staged_file, &target) {
        cleanup_staging_dir(&staging_dir);
        if let Some(ref bak) = backup_path {
            let _ = fs::copy(bak, &target);
        }
        return Err(PhpError::Io {
            path: target.display().to_string(),
            source,
        });
    }
    cleanup_staging_dir(&staging_dir);

    tracing::info!(
        bundle_path = %target.display(),
        certificates = cert_count,
        verification = status.as_str(),
        "Imported managed CA certificate bundle"
    );

    Ok(CaBundleImportResult {
        bundle_path: strip_verbatim(&target).display().to_string(),
        backup_path: backup_path.map(|p| p.display().to_string()),
        certificate_count: cert_count,
        sha256: checksum.actual,
        verification_status: status,
    })
}

/// Safely configures `curl.cainfo` and `openssl.cafile` inside a managed `php.ini`
/// using the existing backup/real-`php.exe`-validate/rollback engine.
pub fn wire_ca_bundle_into_php_ini(
    paths: &StoragePaths,
    runtime_id: &str,
    php_exe: &Path,
    ini_path: &Path,
    ca_bundle_path: &Path,
) -> Result<IniUpdateResult, PhpError> {
    if !ca_bundle_path.is_file() {
        return Err(PhpError::ValidationFailed(format!(
            "CA bundle not found: {}",
            ca_bundle_path.display()
        )));
    }
    let content = fs::read_to_string(ca_bundle_path).map_err(|source| PhpError::Io {
        path: ca_bundle_path.display().to_string(),
        source,
    })?;
    validate_pem_bundle(&content)?;

    let clean = strip_verbatim(ca_bundle_path)
        .display()
        .to_string()
        .replace('\\', "/");
    if clean.contains('\r') || clean.contains('\n') || clean.contains('"') {
        return Err(PhpError::ValidationFailed(
            "CA bundle path contains characters disallowed in php.ini.".into(),
        ));
    }
    let quoted = format!("\"{clean}\"");
    let mut directives = BTreeMap::new();
    directives.insert("curl.cainfo".into(), quoted.clone());
    directives.insert("openssl.cafile".into(), quoted);

    update_managed_php_ini(paths, runtime_id, php_exe, ini_path, &directives, &[])
}
