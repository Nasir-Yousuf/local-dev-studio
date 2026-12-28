use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use localdev_core::StoragePaths;
use serde::{Deserialize, Serialize};

use crate::error::ComposerError;
use crate::model::ComposerConfigSettings;

const MAX_CONFIG_BACKUPS: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerConfigUpdateResult {
    pub config_path: String,
    pub backup_path: Option<String>,
}

fn validate_url_without_credentials(url: &str, require_https: bool) -> Result<(), ComposerError> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.contains('\r')
        || trimmed.contains('\n')
        || trimmed.contains('\0')
    {
        return Err(ComposerError::Validation(
            "URL cannot be empty or contain control characters.".into(),
        ));
    }
    let after_scheme = if let Some(r) = trimmed.strip_prefix("https://") {
        r
    } else if !require_https && let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else {
        return Err(ComposerError::Validation(format!(
            "Invalid URL scheme in '{trimmed}' ({}).",
            if require_https {
                "https:// required"
            } else {
                "http:// or https:// required"
            }
        )));
    };
    let authority = after_scheme.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err(ComposerError::Validation(format!(
            "URL is missing a hostname: '{trimmed}'."
        )));
    }
    // Never allow plaintext credentials embedded in proxy/repository URLs!
    if authority.contains('@') {
        return Err(ComposerError::Validation(
            "Embedded credentials in proxy or repository URLs are not allowed for security reasons."
                .into(),
        ));
    }
    Ok(())
}

pub fn validate_composer_config(cfg: &ComposerConfigSettings) -> Result<(), ComposerError> {
    if !(10..=1800).contains(&cfg.process_timeout_secs) {
        return Err(ComposerError::Validation(
            "Composer process timeout must be between 10 and 1800 seconds.".into(),
        ));
    }
    if !matches!(cfg.preferred_install.as_str(), "dist" | "source" | "auto") {
        return Err(ComposerError::Validation(
            "preferred_install must be 'dist', 'source', or 'auto'.".into(),
        ));
    }
    if let Some(ref p) = cfg.http_proxy
        && !p.trim().is_empty()
    {
        validate_url_without_credentials(p, false)?;
    }
    if let Some(ref p) = cfg.https_proxy
        && !p.trim().is_empty()
    {
        validate_url_without_credentials(p, false)?;
    }
    for repo in &cfg.extra_repositories {
        validate_url_without_credentials(repo, true)?;
    }
    Ok(())
}

pub fn managed_composer_config_path(paths: &StoragePaths) -> PathBuf {
    paths.config_composer_dir().join("config.json")
}

/// Reads LocalDev's isolated Composer config (`<DataRoot>\config\composer\config.json`).
/// Never reads or mutates `%APPDATA%\Composer\`.
pub fn read_managed_composer_config(
    paths: &StoragePaths,
) -> Result<ComposerConfigSettings, ComposerError> {
    let path = managed_composer_config_path(paths);
    if !path.is_file() {
        return Ok(ComposerConfigSettings::default());
    }
    let raw = fs::read_to_string(&path).map_err(|source| ComposerError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let parsed: ComposerConfigSettings = serde_json::from_str(&raw).map_err(|e| {
        ComposerError::Validation(format!("Invalid managed composer config.json: {e}"))
    })?;
    Ok(parsed)
}

fn backup_config_file(paths: &StoragePaths, path: &Path) -> Result<Option<PathBuf>, ComposerError> {
    if !path.is_file() {
        return Ok(None);
    }
    let backup_dir = paths.backups_config_dir().join("composer");
    fs::create_dir_all(&backup_dir).map_err(|source| ComposerError::Io {
        path: backup_dir.display().to_string(),
        source,
    })?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let dest = backup_dir.join(format!("config.json.{stamp}.bak"));
    fs::copy(path, &dest).map_err(|source| ComposerError::Io {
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
                    .is_some_and(|n| n.starts_with("config.json.") && n.ends_with(".bak"))
            })
            .collect();
        files.sort();
        if files.len() > MAX_CONFIG_BACKUPS {
            let remove_count = files.len() - MAX_CONFIG_BACKUPS;
            for old in files.into_iter().take(remove_count) {
                let _ = fs::remove_file(old);
            }
        }
    }
    Ok(Some(dest))
}

/// Atomically writes validated managed Composer configuration with backup & rollback.
pub fn write_managed_composer_config(
    paths: &StoragePaths,
    cfg: &ComposerConfigSettings,
) -> Result<ComposerConfigUpdateResult, ComposerError> {
    validate_composer_config(cfg)?;
    paths.ensure_layout()?;

    let target = managed_composer_config_path(paths);
    StoragePaths::ensure_within(&paths.config_composer_dir(), &target)?;
    let backup_path = backup_config_file(paths, &target)?;

    let payload = serde_json::to_string_pretty(cfg)
        .map_err(|e| ComposerError::Validation(format!("Failed to serialize config: {e}")))?;
    let tmp = target.with_extension("json.localdev.tmp");
    {
        let mut f = File::create(&tmp).map_err(|source| ComposerError::Io {
            path: tmp.display().to_string(),
            source,
        })?;
        f.write_all(payload.as_bytes())
            .map_err(|source| ComposerError::Io {
                path: tmp.display().to_string(),
                source,
            })?;
        f.sync_all().map_err(|source| ComposerError::Io {
            path: tmp.display().to_string(),
            source,
        })?;
    }

    if let Err(source) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        if let Some(ref bak) = backup_path {
            let _ = fs::copy(bak, &target);
        }
        return Err(ComposerError::Io {
            path: target.display().to_string(),
            source,
        });
    }

    Ok(ComposerConfigUpdateResult {
        config_path: target.display().to_string(),
        backup_path: backup_path.map(|p| p.display().to_string()),
    })
}
