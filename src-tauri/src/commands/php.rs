use std::collections::BTreeMap;
use std::path::PathBuf;

use localdev_core::*;
use localdev_php::*;
use localdev_runtime::*;
use tauri::State;
use tokio_util::sync::CancellationToken;

use crate::{AppState, PhpInspection, PhpOverview, current_paths};

#[tauri::command]
pub async fn php_list_installations(state: State<'_, AppState>) -> Result<PhpOverview, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };

    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let managed_raw =
            discover_managed_php_installations(&paths, &db).map_err(ApiError::from)?;
        let managed = managed_raw
            .into_iter()
            .map(|info| {
                let validation = validate_php_installation(&info);
                PhpInspection { info, validation }
            })
            .collect();

        let external = detect_external_php_installations()
            .into_iter()
            .map(|info| {
                let validation = validate_php_installation(&info);
                PhpInspection { info, validation }
            })
            .collect();

        let active_selection = get_composer_php_context(&paths, &db).ok().flatten();
        Ok(PhpOverview {
            managed,
            external,
            active_selection,
        })
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("PHP probe task failed: {e}"),
        )
    })?
}

#[tauri::command]
pub async fn php_set_default_cli(
    state: State<'_, AppState>,
    runtime_id: Option<String>,
) -> Result<Option<PhpCliSelection>, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };

    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        set_default_cli_php(&paths, &db, runtime_id.as_deref()).map_err(ApiError::from)
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("PHP selection failed: {e}"),
        )
    })?
}

#[tauri::command]
pub fn php_read_managed_ini(
    state: State<'_, AppState>,
    runtime_id: String,
) -> Result<BTreeMap<String, String>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    let ini_path = StoragePaths::ensure_within(
        &paths.config_php_dir(),
        &PathBuf::from(&runtime_id).join("php.ini"),
    )
    .map_err(ApiError::from)?;
    if !ini_path.is_file() {
        let runtimes = list_registered_runtimes(&db).map_err(ApiError::from)?;
        let rt = runtimes
            .into_iter()
            .find(|r| r.id == runtime_id && r.kind == localdev_runtime::RuntimeKind::Php)
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("PHP runtime '{runtime_id}' not found."),
                )
            })?;
        ensure_managed_ini_from_template(&paths, &runtime_id, &PathBuf::from(&rt.install_dir))
            .map_err(ApiError::from)?;
    }
    let content = std::fs::read_to_string(&ini_path).map_err(|e| {
        ApiError::new(ErrorCode::IoError, "Failed to read managed php.ini.")
            .with_detail(e.to_string())
    })?;
    Ok(parse_ini_directives(&content, EDITABLE_INI_KEYS))
}

#[tauri::command]
pub async fn php_update_managed_ini(
    state: State<'_, AppState>,
    runtime_id: String,
    directives: BTreeMap<String, String>,
    ext_toggles: Vec<ExtensionToggle>,
) -> Result<IniUpdateResult, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };

    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let runtimes = list_registered_runtimes(&db).map_err(ApiError::from)?;
        let rt = runtimes
            .into_iter()
            .find(|r| r.id == runtime_id && r.kind == localdev_runtime::RuntimeKind::Php)
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("PHP runtime '{runtime_id}' not found."),
                )
            })?;
        let install_dir = PathBuf::from(&rt.install_dir);
        let php_exe = install_dir.join("php.exe");
        let ini_path = ensure_managed_ini_from_template(&paths, &runtime_id, &install_dir)
            .map_err(ApiError::from)?;
        update_managed_php_ini(
            &paths,
            &runtime_id,
            &php_exe,
            &ini_path,
            &directives,
            &ext_toggles,
        )
        .map_err(ApiError::from)
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("php.ini update failed: {e}"),
        )
    })?
}

#[tauri::command]
pub fn php_inspect_ca_bundle(state: State<'_, AppState>) -> Result<CaBundleInfo, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    Ok(inspect_managed_ca_bundle(&paths))
}

#[tauri::command]
pub fn php_import_ca_bundle(
    state: State<'_, AppState>,
    source_path: String,
    expected_sha256: Option<String>,
) -> Result<CaBundleImportResult, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    let expected = expected_sha256
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    import_ca_bundle(
        &paths,
        PathBuf::from(source_path).as_path(),
        expected.as_deref(),
        &CancellationToken::new(),
    )
    .map_err(ApiError::from)
}

#[tauri::command]
pub fn php_wire_ca_bundle(
    state: State<'_, AppState>,
    runtime_id: String,
) -> Result<IniUpdateResult, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    let php = discover_managed_php_installations(&paths, &db)
        .map_err(ApiError::from)?
        .into_iter()
        .find(|p| p.runtime_id.as_deref() == Some(runtime_id.as_str()))
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Managed PHP runtime '{runtime_id}' not found."),
            )
        })?;
    let install_dir = PathBuf::from(&php.executable_path)
        .parent()
        .map(PathBuf::from)
        .ok_or_else(|| ApiError::new(ErrorCode::ValidationFailed, "Invalid PHP path."))?;
    let ini_path = ensure_managed_ini_from_template(&paths, &runtime_id, &install_dir)
        .map_err(ApiError::from)?;
    let bundle = inspect_managed_ca_bundle(&paths);
    if !bundle.exists {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            "No managed CA bundle imported yet. Import cacert.pem first.",
        ));
    }
    wire_ca_bundle_into_php_ini(
        &paths,
        &runtime_id,
        PathBuf::from(&php.executable_path).as_path(),
        &ini_path,
        PathBuf::from(&bundle.path).as_path(),
    )
    .map_err(ApiError::from)
}

#[tauri::command]
pub async fn php_fix_laravel_extensions(
    state: State<'_, AppState>,
    runtime_id: String,
    extra_extensions: Option<Vec<String>>,
) -> Result<PhpInspection, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };
    let extras = extra_extensions.unwrap_or_default();

    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        crate::bundled::try_ensure_default_laravel_extensions(&paths, &db, &runtime_id, &extras)
            .map_err(|e| ApiError::new(ErrorCode::ConfigError, e))?;
        let _ = crate::commands::runtime::try_wire_ca_into_php(&paths, &db, &runtime_id);
        let info = discover_managed_php_installations(&paths, &db)
            .map_err(ApiError::from)?
            .into_iter()
            .find(|p| p.runtime_id.as_deref() == Some(runtime_id.as_str()))
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("Managed PHP runtime '{runtime_id}' not found."),
                )
            })?;
        let validation = validate_php_installation(&info);
        Ok(PhpInspection { info, validation })
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}
