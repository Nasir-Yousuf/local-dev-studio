use std::path::{Path, PathBuf};

use localdev_core::{MetadataDb, StoragePaths};
use localdev_php::{get_composer_php_context, resolve_and_verify_cli_php};
use localdev_runtime::{RuntimeKind, list_registered_runtimes};

use crate::detect::{probe_composer_with_php, strip_verbatim_path};
use crate::error::ComposerError;
use crate::model::ComposerExecutionContext;

/// Selects the active LocalDev-managed Composer version in SQLite metadata.
/// Reversible anytime; previous versions remain intact on disk; Windows `PATH` is untouched.
pub fn set_default_composer(
    paths: &StoragePaths,
    db: &MetadataDb,
    composer_id: Option<&str>,
) -> Result<Option<String>, ComposerError> {
    if let Some(id) = composer_id {
        let runtimes = list_registered_runtimes(db)?;
        let rt = runtimes
            .into_iter()
            .find(|r| r.id == id && r.kind == RuntimeKind::Composer)
            .ok_or_else(|| ComposerError::NotFound(id.to_string()))?;
        let phar = PathBuf::from(&rt.install_dir).join("composer.phar");
        if !phar.is_file() {
            return Err(ComposerError::InvalidPhar(format!(
                "composer.phar missing for '{id}': {}",
                phar.display()
            )));
        }
        // If a PHP runtime is currently active, verify compatibility immediately.
        if let Ok(Some(php)) = get_composer_php_context(paths, db) {
            let _ = probe_composer_with_php(
                Path::new(&php.php_exe),
                php.php_ini.as_deref().map(Path::new),
                &phar,
            )?;
        }
    }

    let mut settings = db.get_settings()?;
    settings.default_composer_runtime_id = composer_id.map(ToString::to_string);
    db.save_settings(&settings)?;

    tracing::info!(
        default_composer_runtime_id = ?settings.default_composer_runtime_id,
        "Updated active Composer version (Windows PATH untouched)"
    );
    Ok(settings.default_composer_runtime_id)
}

/// Builds a fully verified `ComposerExecutionContext` reusing Phase 3B's PHP Manager
/// (`get_composer_php_context` / `resolve_and_verify_cli_php`).
///
/// Refuses execution with `ComposerError::NoPhpSelected` when no PHP runtime is chosen.
/// Never silently switches PHP versions or falls back to ambient Windows `PATH`.
pub fn build_execution_context(
    paths: &StoragePaths,
    db: &MetadataDb,
    explicit_php_runtime_id: Option<&str>,
    explicit_composer_id: Option<&str>,
) -> Result<ComposerExecutionContext, ComposerError> {
    let php_ctx = match explicit_php_runtime_id {
        Some(php_id) => resolve_and_verify_cli_php(paths, db, php_id)?,
        None => get_composer_php_context(paths, db)?.ok_or(ComposerError::NoPhpSelected)?,
    };

    let settings = db.get_settings()?;
    let composer_id = explicit_composer_id
        .map(ToString::to_string)
        .or(settings.default_composer_runtime_id)
        .ok_or_else(|| ComposerError::NotFound("no default Composer selected".into()))?;

    let runtimes = list_registered_runtimes(db)?;
    let rt = runtimes
        .into_iter()
        .find(|r| r.id == composer_id && r.kind == RuntimeKind::Composer)
        .ok_or_else(|| ComposerError::NotFound(composer_id.clone()))?;

    let phar = PathBuf::from(&rt.install_dir).join("composer.phar");
    let composer_version = probe_composer_with_php(
        Path::new(&php_ctx.php_exe),
        php_ctx.php_ini.as_deref().map(Path::new),
        &phar,
    )?;

    paths.ensure_layout()?;

    Ok(ComposerExecutionContext {
        php_runtime_id: php_ctx.runtime_id.unwrap_or_default(),
        php_exe: strip_verbatim_path(Path::new(&php_ctx.php_exe))
            .display()
            .to_string(),
        php_ini: php_ctx
            .php_ini
            .map(|p| strip_verbatim_path(Path::new(&p)).display().to_string()),
        php_version: php_ctx.version,
        composer_id: rt.id,
        composer_phar: strip_verbatim_path(&phar).display().to_string(),
        composer_version,
        composer_home: strip_verbatim_path(&paths.config_composer_dir())
            .display()
            .to_string(),
        composer_cache_dir: strip_verbatim_path(&paths.cache_composer_dir())
            .display()
            .to_string(),
    })
}
