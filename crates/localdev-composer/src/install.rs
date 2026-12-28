use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use localdev_core::{MetadataDb, RuntimeDbRow, StoragePaths};
use localdev_php::PhpCliSelection;
use localdev_runtime::{
    DistributionSource, InstallStatus, RUNTIME_MARKER_FILENAME, RuntimeArch, RuntimeKind,
    RuntimeMetadata, VerificationStatus, cleanup_staging_dir, stage_single_file,
};
use serde::Deserialize;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::detect::{probe_composer_with_php, strip_verbatim_path, validate_phar_file};
use crate::error::ComposerError;
use crate::model::{ComposerInstallation, ComposerState, MAX_COMPOSER_PHAR_BYTES};
use crate::verify::{verify_composer_sha384, verify_composer_signature};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallComposerRequest {
    pub id: String,
    pub phar_path: String,
    pub expected_sha384: Option<String>,
    pub signature_path: Option<String>,
    pub public_key_path: Option<String>,
    /// Explicit opt-in only when no official SHA-384 digest is provided.
    /// Does NOT bypass a mismatched checksum or an invalid signature!
    pub allow_unverified: bool,
    pub notes: Option<String>,
}

fn validate_composer_id(id: &str) -> Result<(), ComposerError> {
    if id.is_empty()
        || id.len() > 80
        || id.contains("..")
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
    {
        return Err(ComposerError::Validation(
            "Composer ID must be 1–80 ASCII characters containing only letters, digits, '.', '-', or '_'."
                .into(),
        ));
    }
    Ok(())
}

/// Securely imports a `composer.phar` into an isolated `<DataRoot>\runtimes\composer\<id>\` directory:
/// 1. Validates ID, size limit (50 MiB), and non-existence (never overwrites!)
/// 2. Validates PHAR magic stub
/// 3. Verifies SHA-384 digest (refuses unverified unless opted in; always refuses mismatch)
/// 4. Runs optional OpenSSL `.sig` verification using selected PHP + supplied official public key
/// 5. Copies into isolated staging dir (cancellable)
/// 6. Verifies execution via the explicitly selected PHP binary (`--version`)
/// 7. Writes `.localdev-runtime.json`, promotes atomically, and persists SQLite metadata
pub fn install_composer_from_phar(
    paths: &StoragePaths,
    db: &MetadataDb,
    php_ctx: &PhpCliSelection,
    req: &InstallComposerRequest,
    cancel: &CancellationToken,
) -> Result<ComposerInstallation, ComposerError> {
    validate_composer_id(&req.id)?;
    paths.ensure_layout()?;

    let source_phar = PathBuf::from(&req.phar_path);
    validate_phar_file(&source_phar)?;

    let size_bytes = fs::metadata(&source_phar)
        .map_err(|source| ComposerError::Io {
            path: source_phar.display().to_string(),
            source,
        })?
        .len();
    if size_bytes > MAX_COMPOSER_PHAR_BYTES {
        return Err(ComposerError::Validation(format!(
            "composer.phar exceeds maximum allowed size ({MAX_COMPOSER_PHAR_BYTES} bytes)."
        )));
    }

    let final_dir = StoragePaths::ensure_within(&paths.runtime_composer_dir(), Path::new(&req.id))?;
    if final_dir.exists() || db.get_runtime(&req.id)?.is_some() {
        return Err(ComposerError::AlreadyExists(req.id.clone()));
    }

    if cancel.is_cancelled() {
        return Err(ComposerError::Cancelled);
    }

    let (checksum, mut verification_status) =
        verify_composer_sha384(&source_phar, req.expected_sha384.as_deref(), cancel)?;

    let php_exe = Path::new(&php_ctx.php_exe);
    let php_ini = php_ctx.php_ini.as_deref().map(Path::new);
    let signature = verify_composer_signature(
        Some(php_exe),
        php_ini,
        &source_phar,
        req.signature_path.as_deref().map(Path::new),
        req.public_key_path.as_deref().map(Path::new),
    )?;

    if signature.verified {
        verification_status = VerificationStatus::Verified;
    } else if verification_status == VerificationStatus::Unverified && !req.allow_unverified {
        return Err(ComposerError::UnverifiedRefused(format!(
            "No expected SHA-384 digest or verified signature provided for {}.",
            source_phar.display()
        )));
    }

    let staging_dir = paths.cache_staging_dir().join(Uuid::new_v4().to_string());
    if let Err(e) = stage_single_file(
        &source_phar,
        &staging_dir,
        "composer.phar",
        MAX_COMPOSER_PHAR_BYTES,
        cancel,
    ) {
        cleanup_staging_dir(&staging_dir);
        return Err(ComposerError::from(e));
    }

    let staged_phar = staging_dir.join("composer.phar");
    let detected_version = match probe_composer_with_php(php_exe, php_ini, &staged_phar) {
        Ok(ver) => ver,
        Err(e) => {
            cleanup_staging_dir(&staging_dir);
            return Err(e);
        }
    };

    if cancel.is_cancelled() {
        cleanup_staging_dir(&staging_dir);
        return Err(ComposerError::Cancelled);
    }

    let now = Utc::now().to_rfc3339();
    let meta = RuntimeMetadata {
        schema: 1,
        id: req.id.clone(),
        kind: RuntimeKind::Composer,
        version: detected_version.clone(),
        arch: RuntimeArch::X64,
        os: "windows".into(),
        source: DistributionSource::OfficialGuide,
        install_dir: final_dir.display().to_string(),
        import_source_filename: source_phar
            .file_name()
            .map(|n| n.to_string_lossy().into_owned()),
        checksum: checksum.clone(),
        signature: signature.clone(),
        install_status: InstallStatus::Installed,
        verification_status,
        created_at: now.clone(),
        verified_at: (verification_status == VerificationStatus::Verified).then_some(now.clone()),
        notes: req.notes.clone(),
    };

    let marker_json = serde_json::to_string_pretty(&meta)
        .map_err(|e| ComposerError::Validation(format!("Failed to serialize marker: {e}")))?;
    if let Err(source) = fs::write(staging_dir.join(RUNTIME_MARKER_FILENAME), marker_json) {
        cleanup_staging_dir(&staging_dir);
        return Err(ComposerError::Io {
            path: staging_dir.display().to_string(),
            source,
        });
    }

    if let Err(source) = fs::rename(&staging_dir, &final_dir) {
        cleanup_staging_dir(&staging_dir);
        return Err(ComposerError::Io {
            path: final_dir.display().to_string(),
            source,
        });
    }

    let metadata_json = serde_json::to_string(&meta)
        .map_err(|e| ComposerError::Validation(format!("Failed to serialize metadata: {e}")))?;
    db.upsert_runtime(&RuntimeDbRow {
        id: meta.id.clone(),
        kind: "composer".into(),
        version: meta.version.clone(),
        source: "managed".into(),
        install_path: meta.install_dir.clone(),
        sha256: None,
        verified_at: meta.verified_at.clone(),
        is_default: false,
        created_at: now,
        metadata_json: Some(metadata_json),
        install_status: "installed".into(),
        verification_status: meta.verification_status.as_str().to_string(),
        arch: "x64".into(),
    })?;

    tracing::info!(
        composer_id = %meta.id,
        version = %meta.version,
        php_version = %php_ctx.version,
        verification = meta.verification_status.as_str(),
        "Installed isolated Composer PHAR"
    );

    Ok(ComposerInstallation {
        id: meta.id,
        state: ComposerState::Installed,
        version: Some(detected_version),
        phar_path: strip_verbatim_path(&final_dir.join("composer.phar"))
            .display()
            .to_string(),
        size_bytes,
        is_managed: true,
        source_label: "managed".into(),
        verified_with_php: Some(php_ctx.php_exe.clone()),
        checksum: Some(checksum),
        signature: Some(signature),
        verification_status,
        warnings: Vec::new(),
    })
}
