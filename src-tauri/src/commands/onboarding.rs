use std::path::{Path, PathBuf};

use localdev_core::*;
use tauri::{Emitter, Manager, State};

use crate::commands::runtime::try_wire_ca_into_php;
use crate::onboarding::*;
use crate::orchestrator::*;
use crate::{AppState, current_paths};

#[tauri::command]
pub async fn onboarding_get_status(
    state: State<'_, AppState>,
) -> Result<OnboardingStatus, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        build_onboarding_status(&paths, &db)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub fn onboarding_inspect_data_root(path: String) -> Result<DataRootInspection, ApiError> {
    Ok(inspect_data_root(Path::new(path.trim())))
}

#[tauri::command]
pub async fn onboarding_complete(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    data_root: String,
    use_existing: bool,
) -> Result<OnboardingCompleteResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let active = active_managed_services(&state.process_manager).await;
    let (prev_root, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        (settings.data_root, paths.metadata_db_path())
    };
    let changing_root = !localdev_core::paths::normalize_path_key(Path::new(data_root.trim())).eq(
        &localdev_core::paths::normalize_path_key(Path::new(&prev_root)),
    );
    if changing_root && !active.is_empty() {
        return Err(ApiError::new(
            ErrorCode::Conflict,
            format!(
                "Cannot change Data Root while managed services are running ({}).",
                active.join(", ")
            ),
        )
        .with_remediation("Stop all managed services first, then retry Data Root setup."));
    }

    let result = tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        complete_onboarding_impl(&mut db, data_root, use_existing)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    // Auto-provision bundled PHP + Composer + CA bundle + MySQL 8.4 LTS + phpMyAdmin.
    let res_dir = app.path().resource_dir().ok();
    if let Some(bundle_dir) = crate::bundled::resolve_bundled_runtimes_dir(res_dir.as_deref())
        && let Ok(paths) =
            StoragePaths::from_env_with_data_root(PathBuf::from(&result.settings.data_root))
    {
        let app_handle = app.clone();
        let redactor = state.redactor.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if let Ok(db) = MetadataDb::open(&paths.metadata_db_path()) {
                let progress_handle = app_handle.clone();
                let rep = crate::bundled::provision_bundled_runtimes_with_redactor(
                    &bundle_dir,
                    &paths,
                    &db,
                    &redactor,
                    try_wire_ca_into_php,
                    |ev| {
                        let _ = progress_handle.emit("localdev://bundled-progress", ev);
                    },
                );
                if !rep.provisioned.is_empty() {
                    tracing::info!(provisioned = ?rep.provisioned, "Provisioned bundled runtimes after onboarding");
                    let _ = app_handle.emit("localdev://bundled-ready", rep.provisioned);
                }
                if !rep.errors.is_empty() {
                    tracing::warn!(errors = ?rep.errors, "Bundled runtime provisioning reported errors");
                    let _ = app_handle.emit(
                        "localdev://bundled-error",
                        crate::bundled::BundledErrorEvent {
                            errors: rep.errors,
                            remediation: "Click Retry Setup to re-run bundled PHP, Composer, CA certificate, MySQL 8.4 LTS, and phpMyAdmin provisioning, or verify disk space and antivirus exclusions for your Data Root."
                                .into(),
                        },
                    );
                }
            }
        });
    }
    Ok(result)
}

#[tauri::command]
pub async fn bundled_retry_provision(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<crate::bundled::BundledProvisionReport, ApiError> {
    let paths = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths
    };
    let res_dir = app.path().resource_dir().ok();
    let Some(bundle_dir) = crate::bundled::resolve_bundled_runtimes_dir(res_dir.as_deref()) else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            "Bundled runtimes directory was not found in this installation.",
        )
        .with_remediation(
            "Use Runtimes → Quick Setup to download official verified archives instead.",
        ));
    };
    let app_handle = app.clone();
    let redactor = state.redactor.clone();
    tokio::task::spawn_blocking(move || -> Result<crate::bundled::BundledProvisionReport, ApiError> {
        let db = MetadataDb::open(&paths.metadata_db_path()).map_err(ApiError::from)?;
        let progress_handle = app_handle.clone();
        let rep = crate::bundled::provision_bundled_runtimes_with_redactor(
            &bundle_dir,
            &paths,
            &db,
            &redactor,
            try_wire_ca_into_php,
            |ev| {
                let _ = progress_handle.emit("localdev://bundled-progress", ev);
            },
        );
        if !rep.provisioned.is_empty() {
            let _ = app_handle.emit("localdev://bundled-ready", rep.provisioned.clone());
        }
        if !rep.errors.is_empty() {
            let _ = app_handle.emit(
                "localdev://bundled-error",
                crate::bundled::BundledErrorEvent {
                    errors: rep.errors.clone(),
                    remediation: "Check available disk space and Data Root permissions, or install runtimes from Runtimes → Quick Setup."
                        .into(),
                },
            );
        }
        Ok(rep)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}
