use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use localdev_core::{MetadataDb, RuntimeDbRow, StoragePaths};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::error::RuntimeError;
use crate::extract::{
    ExtractionLimits, cleanup_staging_dir, extract_zip_securely, stage_single_file,
};
use crate::model::{
    ChecksumAlgorithm, DetectedArchive, DistributionSource, InstallStatus, RUNTIME_MARKER_FILENAME,
    RuntimeArch, RuntimeKind, RuntimeMetadata, VerificationStatus, validate_runtime_id,
    validate_version_string,
};
use crate::verify::{
    ArchiveFormat, inspect_signature_file, validate_archive_magic, verify_archive_checksum,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportRuntimeRequest {
    pub id: String,
    pub kind: RuntimeKind,
    pub version: String,
    pub arch: RuntimeArch,
    pub archive_path: String,
    pub signature_path: Option<String>,
    pub checksum_algorithm: ChecksumAlgorithm,
    pub expected_checksum: Option<String>,
    /// Must be explicitly `true` if the user acknowledges importing without a checksum match.
    /// Does NOT bypass a mismatched checksum!
    pub allow_unverified: bool,
    #[serde(default)]
    pub required_relative_files: Vec<String>,
    pub notes: Option<String>,
    #[serde(default = "default_source")]
    pub source: DistributionSource,
}

fn default_source() -> DistributionSource {
    DistributionSource::OfficialGuide
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecoveryReport {
    pub staging_dirs_cleaned: usize,
    pub interrupted_rows_marked: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ValidationReport {
    pub runtime_id: String,
    pub valid: bool,
    pub status: InstallStatus,
    pub issues: Vec<String>,
}

/// Returns the isolated base directory for a runtime kind inside `<DataRoot>\runtimes\`.
pub fn kind_base_dir(paths: &StoragePaths, kind: RuntimeKind) -> PathBuf {
    match kind {
        RuntimeKind::Php => paths.runtime_php_dir(),
        RuntimeKind::Apache => paths.runtime_apache_dir(),
        RuntimeKind::Nginx => paths.runtime_nginx_dir(),
        RuntimeKind::Mysql => paths.runtime_mysql_dir(),
        RuntimeKind::Composer => paths.runtime_composer_dir(),
    }
}

fn metadata_to_db_row(meta: &RuntimeMetadata) -> Result<RuntimeDbRow, RuntimeError> {
    let json = serde_json::to_string(meta)
        .map_err(|e| RuntimeError::Validation(format!("Failed to serialize metadata: {e}")))?;
    Ok(RuntimeDbRow {
        id: meta.id.clone(),
        kind: meta.kind.as_str().to_string(),
        version: meta.version.clone(),
        source: meta.source.as_db_source().to_string(),
        install_path: meta.install_dir.clone(),
        sha256: if meta.checksum.algorithm == ChecksumAlgorithm::Sha256 {
            Some(meta.checksum.actual.clone())
        } else {
            None
        },
        verified_at: meta.verified_at.clone(),
        is_default: false,
        created_at: meta.created_at.clone(),
        metadata_json: Some(json),
        install_status: meta.install_status.as_str().to_string(),
        verification_status: meta.verification_status.as_str().to_string(),
        arch: meta.arch.as_str().to_string(),
    })
}

fn db_row_to_metadata(row: RuntimeDbRow) -> Option<RuntimeMetadata> {
    if let Some(json) = row.metadata_json
        && let Ok(meta) = serde_json::from_str::<RuntimeMetadata>(&json)
    {
        return Some(meta);
    }
    None
}

/// Lists all runtimes registered in SQLite with full metadata.
pub fn list_registered_runtimes(db: &MetadataDb) -> Result<Vec<RuntimeMetadata>, RuntimeError> {
    let rows = db.list_runtimes()?;
    let mut out = Vec::new();
    for row in rows {
        if let Some(meta) = db_row_to_metadata(row) {
            out.push(meta);
        }
    }
    Ok(out)
}

/// Imports a user-provided runtime archive through the full security & staging pipeline:
/// 1. Validates ID, version, path, and destination non-existence (never overwrites!)
/// 2. Checks real archive magic bytes (ZIP / PHAR)
/// 3. Streams SHA-256 / SHA-384 and verifies optional expected digest (never ignores mismatch!)
/// 4. Refuses `Unverified` archives unless `allow_unverified == true`
/// 5. Inspects optional detached signature honestly (`SignatureUnavailable` until keyring wired)
/// 6. Extracts securely into `<DataRoot>\cache\staging\<uuid>\` (Zip Slip / bomb protected)
/// 7. Validates extracted layout without executing any binary
/// 8. Writes `.localdev-runtime.json` marker and atomically promotes to `<DataRoot>\runtimes\<kind>\<id>\`
/// 9. Persists metadata into SQLite
pub fn import_runtime_archive(
    paths: &StoragePaths,
    db: &MetadataDb,
    req: &ImportRuntimeRequest,
    limits: &ExtractionLimits,
    cancel: &CancellationToken,
) -> Result<RuntimeMetadata, RuntimeError> {
    validate_runtime_id(&req.id)?;
    validate_version_string(&req.version)?;
    paths.ensure_layout()?;

    let archive_path = PathBuf::from(&req.archive_path);
    if !archive_path.is_file() {
        return Err(RuntimeError::InvalidArchive(format!(
            "Archive file does not exist: {}",
            archive_path.display()
        )));
    }

    let kind_dir = kind_base_dir(paths, req.kind);
    let final_dir = StoragePaths::ensure_within(&kind_dir, Path::new(&req.id))?;

    // Never overwrite an existing installation (check both filesystem and SQLite).
    if final_dir.exists() || db.get_runtime(&req.id)?.is_some() {
        return Err(RuntimeError::AlreadyExists(req.id.clone()));
    }

    if cancel.is_cancelled() {
        return Err(RuntimeError::Cancelled);
    }

    let format = validate_archive_magic(&archive_path)?;

    let (checksum, mut verification_status) = verify_archive_checksum(
        &archive_path,
        req.checksum_algorithm,
        req.expected_checksum.as_deref(),
        cancel,
    )?;

    if verification_status == VerificationStatus::ChecksumMismatch {
        let expected = checksum.expected.clone().unwrap_or_default();
        return Err(RuntimeError::ChecksumMismatch {
            archive: archive_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| archive_path.display().to_string()),
            expected,
            actual: checksum.actual,
        });
    }

    let sig_path = req.signature_path.as_deref().map(Path::new);
    let signature = inspect_signature_file(&archive_path, sig_path);

    if verification_status == VerificationStatus::Unverified && !req.allow_unverified {
        return Err(RuntimeError::UnverifiedRefused(format!(
            "No expected {} checksum provided for {}.",
            req.checksum_algorithm.as_str(),
            archive_path.display()
        )));
    }

    // If a signature file was provided without a checksum, keep honest `SignatureUnavailable`.
    if verification_status == VerificationStatus::Unverified && signature.signature_path.is_some() {
        verification_status = VerificationStatus::SignatureUnavailable;
    }

    let staging_dir = paths.cache_staging_dir().join(Uuid::new_v4().to_string());
    let now = Utc::now().to_rfc3339();
    let import_source_filename = archive_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned());

    // Record Staging intent in SQLite so interrupted runs are visible to recovery.
    let mut meta = RuntimeMetadata {
        schema: 1,
        id: req.id.clone(),
        kind: req.kind,
        version: req.version.clone(),
        arch: req.arch,
        os: "windows".into(),
        source: req.source,
        install_dir: final_dir.display().to_string(),
        import_source_filename,
        checksum,
        signature,
        install_status: InstallStatus::Staging,
        verification_status,
        created_at: now.clone(),
        verified_at: (verification_status == VerificationStatus::Verified).then_some(now),
        notes: req.notes.clone(),
    };
    db.upsert_runtime(&metadata_to_db_row(&meta)?)?;

    let stage_result = match format {
        ArchiveFormat::Zip => extract_zip_securely(&archive_path, &staging_dir, limits, cancel),
        ArchiveFormat::Phar => {
            let target_name = req
                .required_relative_files
                .first()
                .map(String::as_str)
                .unwrap_or("composer.phar");
            stage_single_file(
                &archive_path,
                &staging_dir,
                target_name,
                limits.max_single_file_bytes,
                cancel,
            )
        }
    };

    if let Err(err) = stage_result {
        cleanup_staging_dir(&staging_dir);
        let _ = db.delete_runtime(&req.id);
        return Err(err);
    }

    // Official Oracle MySQL Win64 ZIPs wrap contents in a single top-level directory
    // (`mysql-8.4.x-winx64/bin/mysqld.exe`). Unwrap safely inside staging so callers always
    // find `<install_dir>\bin\mysqld.exe` directly.
    if format == ArchiveFormat::Zip
        && req.kind == RuntimeKind::Mysql
        && let Err(err) = unwrap_single_mysql_wrapper_dir(&staging_dir)
    {
        cleanup_staging_dir(&staging_dir);
        let _ = db.delete_runtime(&req.id);
        return Err(err);
    }

    // Official Nginx for Windows ZIPs wrap contents in a single top-level directory
    // (`nginx-1.30.9/nginx.exe`). Unwrap safely inside staging so callers always find
    // `<install_dir>\nginx.exe` directly.
    if format == ArchiveFormat::Zip
        && req.kind == RuntimeKind::Nginx
        && let Err(err) = unwrap_single_wrapper_dir(&staging_dir, Path::new("nginx.exe"), "Nginx")
    {
        cleanup_staging_dir(&staging_dir);
        let _ = db.delete_runtime(&req.id);
        return Err(err);
    }

    // Validate required relative marker files inside staging (without executing anything!).
    for rel in &req.required_relative_files {
        let checked = StoragePaths::ensure_within(&staging_dir, Path::new(rel));
        if !matches!(checked, Ok(p) if p.is_file()) {
            cleanup_staging_dir(&staging_dir);
            let _ = db.delete_runtime(&req.id);
            return Err(RuntimeError::InvalidArchive(format!(
                "Extracted runtime archive is missing required file '{rel}'."
            )));
        }
    }

    if cancel.is_cancelled() {
        cleanup_staging_dir(&staging_dir);
        let _ = db.delete_runtime(&req.id);
        return Err(RuntimeError::Cancelled);
    }

    // Write ownership marker before atomic rename.
    meta.install_status = InstallStatus::Installed;
    let marker_path = staging_dir.join(RUNTIME_MARKER_FILENAME);
    let marker_json = serde_json::to_string_pretty(&meta)
        .map_err(|e| RuntimeError::Validation(format!("Failed to serialize marker: {e}")))?;
    if let Err(source) = fs::write(&marker_path, marker_json) {
        cleanup_staging_dir(&staging_dir);
        let _ = db.delete_runtime(&req.id);
        return Err(RuntimeError::Io {
            path: marker_path.display().to_string(),
            source,
        });
    }

    // Atomic same-volume promotion from staging -> final isolated runtime directory.
    if let Err(source) = fs::rename(&staging_dir, &final_dir) {
        cleanup_staging_dir(&staging_dir);
        let _ = db.delete_runtime(&req.id);
        return Err(RuntimeError::Io {
            path: final_dir.display().to_string(),
            source,
        });
    }

    db.upsert_runtime(&metadata_to_db_row(&meta)?)?;
    tracing::info!(
        runtime_id = %meta.id,
        kind = meta.kind.as_str(),
        version = %meta.version,
        verification = meta.verification_status.as_str(),
        "Imported managed runtime archive"
    );
    Ok(meta)
}

/// If `staging_dir` does not directly contain `bin\mysqld.exe`, and holds exactly one child
/// directory that does (standard Oracle `mysql-8.4.x-winx64.zip` layout), safely moves that
/// directory's entries up into `staging_dir` without escaping or overwriting anything.
pub fn unwrap_single_mysql_wrapper_dir(staging_dir: &Path) -> Result<(), RuntimeError> {
    unwrap_single_wrapper_dir(
        staging_dir,
        &PathBuf::from("bin").join("mysqld.exe"),
        "MySQL",
    )
}

/// If `staging_dir` does not directly contain `marker_rel`, and holds exactly one child
/// directory that does (standard Oracle MySQL or nginx.org ZIP layout), safely moves that
/// directory's entries up into `staging_dir` without escaping or overwriting anything.
pub fn unwrap_single_wrapper_dir(
    staging_dir: &Path,
    marker_rel: &Path,
    label: &str,
) -> Result<(), RuntimeError> {
    if staging_dir.join(marker_rel).is_file() {
        return Ok(());
    }
    let entries: Vec<PathBuf> = fs::read_dir(staging_dir)
        .map_err(|source| RuntimeError::Io {
            path: staging_dir.display().to_string(),
            source,
        })?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();
    if entries.len() != 1 || !entries[0].is_dir() {
        return Ok(());
    }
    let wrapper = &entries[0];
    if localdev_core::paths::is_reparse_point(wrapper).unwrap_or(true) {
        return Err(RuntimeError::SecurityViolation(format!(
            "Refused symlink or reparse-point wrapper directory inside {label} archive."
        )));
    }
    if !wrapper.join(marker_rel).is_file() {
        return Ok(());
    }

    let inner_entries: Vec<PathBuf> = fs::read_dir(wrapper)
        .map_err(|source| RuntimeError::Io {
            path: wrapper.display().to_string(),
            source,
        })?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();

    for src in inner_entries {
        let Some(name) = src.file_name() else {
            continue;
        };
        let dest = StoragePaths::ensure_within(staging_dir, Path::new(name))?;
        if dest == *wrapper {
            let tmp_wrap = staging_dir.join(format!(".wrap-{}", Uuid::new_v4().simple()));
            fs::rename(wrapper, &tmp_wrap).map_err(|source| RuntimeError::Io {
                path: wrapper.display().to_string(),
                source,
            })?;
            return unwrap_single_wrapper_dir(staging_dir, marker_rel, label);
        }
        if dest.exists() {
            return Err(RuntimeError::InvalidArchive(format!(
                "Collision while flattening {label} archive entry '{}'.",
                dest.display()
            )));
        }
        fs::rename(&src, &dest).map_err(|source| RuntimeError::Io {
            path: dest.display().to_string(),
            source,
        })?;
    }
    fs::remove_dir(wrapper).map_err(|source| RuntimeError::Io {
        path: wrapper.display().to_string(),
        source,
    })?;
    Ok(())
}

/// Cleans orphaned staging directories and marks incomplete SQLite rows as `Interrupted`.
/// Never touches installed runtimes, projects, databases, configs, or backups.
pub fn recover_interrupted_imports(
    paths: &StoragePaths,
    db: &MetadataDb,
) -> Result<RecoveryReport, RuntimeError> {
    let mut staging_dirs_cleaned = 0;
    let staging_root = paths.cache_staging_dir();
    if staging_root.is_dir() {
        let entries = fs::read_dir(&staging_root).map_err(|source| RuntimeError::Io {
            path: staging_root.display().to_string(),
            source,
        })?;
        for entry in entries.flatten() {
            let p = entry.path();
            if (p.is_dir() && fs::remove_dir_all(&p).is_ok())
                || (p.is_file() && fs::remove_file(&p).is_ok())
            {
                staging_dirs_cleaned += 1;
            }
        }
    }

    let mut interrupted_rows_marked = 0;
    for mut meta in list_registered_runtimes(db)? {
        if meta.install_status == InstallStatus::Staging {
            meta.install_status = InstallStatus::Interrupted;
            db.upsert_runtime(&metadata_to_db_row(&meta)?)?;
            interrupted_rows_marked += 1;
        }
    }

    Ok(RecoveryReport {
        staging_dirs_cleaned,
        interrupted_rows_marked,
    })
}

/// Scans `<DataRoot>\runtimes\{php,apache,mysql,composer}\*` for `.localdev-runtime.json`
/// markers so runtime metadata can be recovered even if `metadata.sqlite` is recreated.
pub fn discover_runtimes_from_disk(
    paths: &StoragePaths,
    db: &MetadataDb,
) -> Result<Vec<RuntimeMetadata>, RuntimeError> {
    let mut discovered = Vec::new();
    for kind in [
        RuntimeKind::Php,
        RuntimeKind::Apache,
        RuntimeKind::Nginx,
        RuntimeKind::Mysql,
        RuntimeKind::Composer,
    ] {
        let base = kind_base_dir(paths, kind);
        if !base.is_dir() {
            continue;
        }
        let entries = match fs::read_dir(&base) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let marker = dir.join(RUNTIME_MARKER_FILENAME);
            if !marker.is_file() {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&marker) else {
                continue;
            };
            let Ok(mut meta) = serde_json::from_str::<RuntimeMetadata>(&raw) else {
                continue;
            };
            meta.install_dir = dir.display().to_string();
            db.upsert_runtime(&metadata_to_db_row(&meta)?)?;
            discovered.push(meta);
        }
    }
    Ok(discovered)
}

/// Validates a registered runtime installation on disk without executing any binary.
pub fn validate_runtime_installation(
    paths: &StoragePaths,
    db: &MetadataDb,
    id: &str,
) -> Result<ValidationReport, RuntimeError> {
    let row = db
        .get_runtime(id)?
        .ok_or_else(|| RuntimeError::NotFound(id.to_string()))?;
    let meta = db_row_to_metadata(row)
        .ok_or_else(|| RuntimeError::Validation(format!("Corrupt metadata for runtime '{id}'.")))?;

    let mut issues = Vec::new();
    let base = kind_base_dir(paths, meta.kind);
    let install_path = PathBuf::from(&meta.install_dir);

    if meta.source != DistributionSource::ExternalDetected {
        if let Err(e) = StoragePaths::ensure_within(&base, &install_path) {
            issues.push(format!("Install path outside managed boundary: {e}"));
        }
        let marker = install_path.join(RUNTIME_MARKER_FILENAME);
        if !marker.is_file() {
            issues.push("Missing .localdev-runtime.json ownership marker.".into());
        }
    }

    if !install_path.is_dir() {
        issues.push(format!(
            "Install directory does not exist: {}",
            install_path.display()
        ));
    }

    let valid = issues.is_empty();
    let status = if valid {
        InstallStatus::Installed
    } else {
        InstallStatus::Invalid
    };

    Ok(ValidationReport {
        runtime_id: id.to_string(),
        valid,
        status,
        issues,
    })
}

/// Safely removes a **managed** runtime installation.
///
/// Strictly refuses to remove:
/// - External detected runtimes (e.g. XAMPP/Laragon/system)
/// - Any path outside `<DataRoot>\runtimes\<kind>\`
/// - Any directory lacking `.localdev-runtime.json`
/// - Any runtime still referenced by `mysql_instances`, `projects`, or `virtual_hosts`
pub fn remove_managed_runtime(
    paths: &StoragePaths,
    db: &MetadataDb,
    id: &str,
) -> Result<(), RuntimeError> {
    let row = db
        .get_runtime(id)?
        .ok_or_else(|| RuntimeError::NotFound(id.to_string()))?;
    let meta = db_row_to_metadata(row)
        .ok_or_else(|| RuntimeError::Validation(format!("Corrupt metadata for runtime '{id}'.")))?;

    if meta.source == DistributionSource::ExternalDetected {
        return Err(RuntimeError::RemovalRefused {
            id: id.to_string(),
            reason: "External runtimes are never deleted by LocalDev Studio.".into(),
        });
    }

    if db.is_runtime_referenced(id)? {
        return Err(RuntimeError::RemovalRefused {
            id: id.to_string(),
            reason: "Runtime is still referenced by a project, virtual host, or MySQL instance."
                .into(),
        });
    }

    let base = kind_base_dir(paths, meta.kind);
    let target = StoragePaths::ensure_within(&base, Path::new(&meta.id))?;

    if target.exists() {
        let marker = target.join(RUNTIME_MARKER_FILENAME);
        if !marker.is_file() {
            return Err(RuntimeError::RemovalRefused {
                id: id.to_string(),
                reason: "Directory lacks .localdev-runtime.json ownership marker.".into(),
            });
        }
        fs::remove_dir_all(&target).map_err(|source| RuntimeError::Io {
            path: target.display().to_string(),
            source,
        })?;
    }

    db.delete_runtime(id)?;
    tracing::info!(runtime_id = %id, "Removed managed runtime installation");
    Ok(())
}

/// Read-only scan for eligible downloaded runtime archives inside `downloads_dir`.
pub fn detect_downloaded_archives(downloads_dir: &Path) -> Vec<DetectedArchive> {
    detect_downloaded_archives_in_dirs(&[(downloads_dir, "cache")])
}

/// Read-only scan across multiple download directories (e.g. `<DataRoot>\cache\downloads\`
/// and `%USERPROFILE%\Downloads\`). Deduplicates by canonical/lowercased path.
pub fn detect_downloaded_archives_in_dirs(dirs: &[(&Path, &str)]) -> Vec<DetectedArchive> {
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for &(dir, label) in dirs {
        if !dir.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let key = path.to_string_lossy().to_ascii_lowercase();
            if !seen.insert(key) {
                continue;
            }
            let Some(filename) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(parsed) = crate::model::parse_runtime_filename(filename) else {
                continue;
            };

            let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let has_asc = PathBuf::from(format!("{}.asc", path.display())).is_file();
            let has_sig = PathBuf::from(format!("{}.sig", path.display())).is_file();

            found.push(DetectedArchive {
                path: path.display().to_string(),
                filename: filename.to_string(),
                size_bytes,
                guessed_kind: Some(parsed.kind),
                guessed_version: parsed.version,
                guessed_arch: Some(parsed.arch),
                suggested_id: Some(parsed.suggested_id),
                source_label: label.to_string(),
                has_adjacent_signature: has_asc || has_sig,
            });
        }
    }

    found.sort_by(|a, b| a.filename.cmp(&b.filename));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwraps_single_mysql_wrapper_directory_safely() {
        let tmp = tempfile::tempdir().unwrap();
        let staging = tmp.path().join("staging");
        let wrapper = staging.join("mysql-8.4.13.1-winx64");
        fs::create_dir_all(wrapper.join("bin")).unwrap();
        fs::create_dir_all(wrapper.join("share").join("english")).unwrap();
        fs::write(wrapper.join("bin").join("mysqld.exe"), b"MZ").unwrap();
        fs::write(
            wrapper.join("share").join("english").join("errmsg.sys"),
            b"err",
        )
        .unwrap();
        fs::write(wrapper.join("LICENSE"), b"GPLv2").unwrap();

        unwrap_single_mysql_wrapper_dir(&staging).unwrap();
        assert!(staging.join("bin").join("mysqld.exe").is_file());
        assert!(
            staging
                .join("share")
                .join("english")
                .join("errmsg.sys")
                .is_file()
        );
        assert!(staging.join("LICENSE").is_file());
        assert!(!wrapper.exists());

        // Calling again on an already-flat staging directory is a safe no-op.
        unwrap_single_mysql_wrapper_dir(&staging).unwrap();
        assert!(staging.join("bin").join("mysqld.exe").is_file());
    }

    #[test]
    fn leaves_non_mysql_wrapper_directory_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let staging = tmp.path().join("staging");
        let wrapper = staging.join("other-pkg");
        fs::create_dir_all(&wrapper).unwrap();
        fs::write(wrapper.join("readme.txt"), b"hi").unwrap();
        unwrap_single_mysql_wrapper_dir(&staging).unwrap();
        assert!(wrapper.join("readme.txt").is_file());
    }
}
