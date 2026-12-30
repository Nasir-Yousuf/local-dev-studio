use std::path::PathBuf;

use localdev_composer::*;
use localdev_core::*;
use localdev_php::*;
use tauri::State;
use tokio_util::sync::CancellationToken;

use crate::tasks::TaskSnapshot;
use crate::{AppState, ComposerOverview, current_paths};

#[tauri::command]
pub async fn composer_list_installations(
    state: State<'_, AppState>,
) -> Result<ComposerOverview, ApiError> {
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
        let settings = db.get_settings().map_err(ApiError::from)?;
        let active_php = get_composer_php_context(&paths, &db).ok().flatten();
        let probe_owned = active_php.as_ref().map(|p| {
            (
                PathBuf::from(&p.php_exe),
                p.php_ini.as_deref().map(PathBuf::from),
            )
        });
        let probe_ref = probe_owned
            .as_ref()
            .map(|(exe, ini)| (exe.as_path(), ini.as_deref()));

        let managed = discover_managed_composers(&paths, &db, probe_ref).map_err(ApiError::from)?;
        let external = detect_external_composers(probe_ref);
        let config_path = managed_composer_config_path(&paths).display().to_string();

        Ok(ComposerOverview {
            managed,
            external,
            active_composer_id: settings.default_composer_runtime_id,
            active_php,
            config_path,
        })
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Composer discovery task failed: {e}"),
        )
    })?
}

#[tauri::command]
pub async fn composer_install_phar(
    state: State<'_, AppState>,
    request: InstallComposerRequest,
) -> Result<ComposerInstallation, ApiError> {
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
        let php_ctx = get_composer_php_context(&paths, &db)
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::from(ComposerError::NoPhpSelected))?;
        let cancel = CancellationToken::new();
        install_composer_from_phar(&paths, &db, &php_ctx, &request, &cancel).map_err(ApiError::from)
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Composer install task failed: {e}"),
        )
    })?
}

#[tauri::command]
pub async fn composer_set_default(
    state: State<'_, AppState>,
    composer_id: Option<String>,
) -> Result<Option<String>, ApiError> {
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
        set_default_composer(&paths, &db, composer_id.as_deref()).map_err(ApiError::from)
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Composer selection task failed: {e}"),
        )
    })?
}

#[tauri::command]
pub fn composer_read_config(
    state: State<'_, AppState>,
) -> Result<ComposerConfigSettings, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    read_managed_composer_config(&paths).map_err(ApiError::from)
}

#[tauri::command]
pub fn composer_update_config(
    state: State<'_, AppState>,
    config: ComposerConfigSettings,
) -> Result<ComposerConfigUpdateResult, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    write_managed_composer_config(&paths, &config).map_err(ApiError::from)
}

#[tauri::command]
pub async fn composer_run_action(
    state: State<'_, AppState>,
    action: ComposerAction,
    working_dir: Option<String>,
    explicit_composer_id: Option<String>,
    explicit_php_runtime_id: Option<String>,
    task_id: Option<String>,
) -> Result<ComposerExecutionResult, ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };

    let data_root_for_action = paths.data_root().to_path_buf();
    let (ctx, cfg) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let ctx = build_execution_context(
            &paths,
            &db,
            explicit_php_runtime_id.as_deref(),
            explicit_composer_id.as_deref(),
        )
        .map_err(ApiError::from)?;
        let cfg = read_managed_composer_config(&paths).map_err(ApiError::from)?;
        Ok::<_, ApiError>((ctx, cfg))
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Composer context setup failed: {e}"),
        )
    })??;

    let wd = working_dir
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let timeout = std::time::Duration::from_secs(cfg.process_timeout_secs.clamp(10, 1800));

    let (snap, cancel, mut guard) = state
        .task_registry
        .start_task(
            task_id.as_deref(),
            "composer",
            None,
            &format!("Composer action: {:?}", action),
            None,
        )
        .await?;

    let result = run_composer_action_with_root(
        &ctx,
        &cfg,
        &action,
        wd.as_deref(),
        Some(&data_root_for_action),
        timeout,
        &redactor,
        &cancel,
    )
    .await;

    match result {
        Ok(res) => {
            let status = if res.succeeded {
                TaskStatus::Succeeded
            } else {
                TaskStatus::Failed
            };
            let err_msg = (!res.succeeded).then(|| {
                res.stderr_lines
                    .last()
                    .cloned()
                    .unwrap_or_else(|| format!("Composer exited with code {:?}", res.exit_code))
            });
            state
                .task_registry
                .finish_task(&snap.id, status, err_msg.as_deref(), Some(&mut guard))
                .await;
            Ok(res)
        }
        Err(err) => {
            let status = if matches!(err, ComposerError::Cancelled) {
                TaskStatus::Cancelled
            } else {
                TaskStatus::Failed
            };
            let api_err = ApiError::from(err);
            state
                .task_registry
                .finish_task(&snap.id, status, Some(&api_err.message), Some(&mut guard))
                .await;
            Err(api_err)
        }
    }
}

#[tauri::command]
pub async fn composer_cancel_action(
    state: State<'_, AppState>,
    task_id: String,
) -> Result<bool, ApiError> {
    state.task_registry.cancel_task(&task_id).await
}

#[tauri::command]
pub async fn task_list(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<TaskSnapshot>, ApiError> {
    Ok(state.task_registry.list_tasks(limit).await)
}

#[tauri::command]
pub async fn task_cancel(state: State<'_, AppState>, task_id: String) -> Result<bool, ApiError> {
    state.task_registry.cancel_task(&task_id).await
}
