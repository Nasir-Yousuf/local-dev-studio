use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use localdev_core::{MetadataDb, StoragePaths};
use localdev_runtime::{RuntimeKind, list_registered_runtimes};
use localdev_win::CREATE_NO_WINDOW;

use crate::detect::probe_php_binary;
use crate::error::PhpError;
use crate::model::PhpCliSelection;

/// Selects the active LocalDev-managed PHP version in SQLite metadata.
///
/// Safety guarantees:
/// - Never modifies global or user Windows `PATH`.
/// - Never overwrites existing PHP installations.
/// - Fully reversible by choosing another runtime ID or `None`.
/// - Verifies the chosen binary by executing `<php_exe> --version`.
pub fn set_default_cli_php(
    paths: &StoragePaths,
    db: &MetadataDb,
    runtime_id: Option<&str>,
) -> Result<Option<PhpCliSelection>, PhpError> {
    let selection = match runtime_id {
        Some(id) => Some(resolve_and_verify_cli_php(paths, db, id)?),
        None => None,
    };

    let mut settings = db.get_settings()?;
    settings.default_php_runtime_id = runtime_id.map(ToString::to_string);
    db.save_settings(&settings)?;

    tracing::info!(
        default_php_runtime_id = ?settings.default_php_runtime_id,
        "Updated LocalDev-scoped default PHP selection (Windows PATH untouched)"
    );
    Ok(selection)
}

/// Resolves and verifies the currently selected LocalDev-scoped PHP CLI context.
/// Designed to be consumed directly by Phase 3C (Composer) without relying on ambient PATH.
pub fn get_composer_php_context(
    paths: &StoragePaths,
    db: &MetadataDb,
) -> Result<Option<PhpCliSelection>, PhpError> {
    let settings = db.get_settings()?;
    let Some(runtime_id) = settings.default_php_runtime_id else {
        return Ok(None);
    };
    Ok(Some(resolve_and_verify_cli_php(paths, db, &runtime_id)?))
}

/// Verifies a specific registered managed PHP runtime by running `<php_exe> --version`.
pub fn resolve_and_verify_cli_php(
    paths: &StoragePaths,
    db: &MetadataDb,
    runtime_id: &str,
) -> Result<PhpCliSelection, PhpError> {
    let runtimes =
        list_registered_runtimes(db).map_err(|e| PhpError::InvalidInstallation(e.to_string()))?;
    let rt = runtimes
        .into_iter()
        .find(|r| r.id == runtime_id && r.kind == RuntimeKind::Php)
        .ok_or_else(|| PhpError::NotFound(runtime_id.to_string()))?;

    let php_exe = PathBuf::from(&rt.install_dir).join("php.exe");
    if !php_exe.is_file() {
        return Err(PhpError::InvalidInstallation(format!(
            "php.exe missing for runtime '{runtime_id}': {}",
            php_exe.display()
        )));
    }

    let managed_ini = paths.config_php_dir().join(&rt.id).join("php.ini");
    let managed_ini_str = managed_ini
        .is_file()
        .then(|| managed_ini.display().to_string());

    let info = probe_php_binary(
        &php_exe,
        true,
        Some(rt.id.clone()),
        "managed",
        managed_ini_str.clone(),
    )?;

    // Explicit `--version` execution verification with isolated ini loading.
    let mut ver_cmd = Command::new(&php_exe);
    ver_cmd.arg("-n");
    if let Some(ref ini) = managed_ini_str {
        ver_cmd.arg("-c").arg(ini);
    }
    let output = ver_cmd
        .arg("--version")
        .env_remove("PHPRC")
        .env_remove("PHP_INI_SCAN_DIR")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|source| PhpError::Io {
            path: php_exe.display().to_string(),
            source,
        })?;

    if !output.status.success() {
        return Err(PhpError::ValidationFailed(format!(
            "php.exe --version failed for '{runtime_id}'."
        )));
    }

    let verified_banner = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();

    Ok(PhpCliSelection {
        runtime_id: Some(rt.id),
        php_exe: info.executable_path,
        php_cgi_exe: info.cgi_executable_path,
        php_ini: managed_ini_str.or(info.loaded_ini),
        version: info.version,
        is_nts: info.is_nts,
        arch: info.arch,
        verified: true,
        verified_banner,
    })
}
