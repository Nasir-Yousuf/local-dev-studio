use std::path::PathBuf;

use localdev_core::*;
use localdev_mysql::*;
use localdev_process::ProcessSummary;
use localdev_win::*;
use tauri::State;
use tokio_util::sync::CancellationToken;

use crate::commands::settings::ensure_not_shutting_down;
use crate::orchestrator::*;
use crate::{AppState, MysqlOverview, current_paths};
use localdev_mysql::map_process_state as map_mysql_process_state;

pub(crate) fn resolve_mysql_instance_and_info(
    paths: &StoragePaths,
    db: &MetadataDb,
    instance_id: &str,
) -> Result<(MysqlInstanceDbRow, MysqlBuildInfo), ApiError> {
    let row = db
        .get_mysql_instance(instance_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(MysqlError::InstanceNotFound(instance_id.to_string())))?;
    let managed = discover_managed_mysql_installations(paths, db).map_err(ApiError::from)?;
    let inst = managed
        .into_iter()
        .find(|m| m.id == row.runtime_id)
        .ok_or_else(|| ApiError::from(MysqlError::RuntimeNotFound(row.runtime_id.clone())))?;
    Ok((row, inst.info))
}

pub(crate) async fn summarize_mysql_instance(
    state: &AppState,
    paths: &StoragePaths,
    row: &MysqlInstanceDbRow,
    version: Option<String>,
) -> MysqlInstanceSummary {
    let proc_id = mysql_process_id(&row.id);
    let proc_summary = state
        .process_manager
        .diagnostics(&proc_id)
        .await
        .ok()
        .map(|d| d.summary);
    let data_path = PathBuf::from(&row.data_dir);
    let initialized = is_instance_initialized(&data_path);
    let interrupted = is_init_interrupted(&data_path);
    let has_root_cred = row.credential_ref.is_some();

    let (mysql_state, pid, db_healthy, last_health_message) = match &proc_summary {
        Some(s) => (
            map_mysql_process_state(s.state),
            s.identity.as_ref().map(|i| i.pid),
            s.state == localdev_process::ProcessState::Healthy,
            s.last_health.as_ref().map(|h| h.message.clone()),
        ),
        None if interrupted => (
            MysqlState::Failed,
            None,
            false,
            Some("Interrupted init".into()),
        ),
        None if !initialized => (MysqlState::Uninitialized, None, false, None),
        None if managed_my_ini_path(paths, &row.id).is_file() => {
            (MysqlState::Configured, None, false, None)
        }
        None => (MysqlState::Installed, None, false, None),
    };

    MysqlInstanceSummary {
        id: row.id.clone(),
        runtime_id: row.runtime_id.clone(),
        version,
        data_dir: row.data_dir.clone(),
        config_path: managed_my_ini_path(paths, &row.id).display().to_string(),
        error_log_path: managed_error_log_path(paths, &row.id).display().to_string(),
        bind_address: row.bind_address.clone(),
        port: row.port,
        initialized,
        initialization_interrupted: interrupted,
        has_root_credential: has_root_cred,
        state: mysql_state,
        pid,
        db_healthy,
        last_health_message,
        process: proc_summary,
    }
}

#[tauri::command]
pub async fn mysql_list_installations(
    state: State<'_, AppState>,
) -> Result<MysqlOverview, ApiError> {
    let (settings, paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, paths, db_path)
    };

    let (managed, external, rows) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let managed = discover_managed_mysql_installations(&paths, &db).map_err(ApiError::from)?;
        let external = detect_external_mysql_installations();
        let rows = db.list_mysql_instances().map_err(ApiError::from)?;
        Ok::<_, ApiError>((managed, external, rows))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let (_, paths_for_status) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let mut instances = Vec::with_capacity(rows.len());
    for row in &rows {
        let ver = managed
            .iter()
            .find(|m| m.id == row.runtime_id)
            .map(|m| m.info.version.raw.clone());
        instances.push(summarize_mysql_instance(&state, &paths_for_status, row, ver).await);
    }

    Ok(MysqlOverview {
        managed,
        external,
        instances,
        active_runtime_id: settings.default_mysql_runtime_id,
        active_instance_id: settings.active_mysql_instance_id,
    })
}

#[tauri::command]
pub async fn mysql_set_active_runtime(
    state: State<'_, AppState>,
    runtime_id: Option<String>,
) -> Result<Option<String>, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let db_path = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths.metadata_db_path()
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        set_default_mysql_runtime(&db, runtime_id.as_deref()).map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub async fn mysql_quick_setup(
    state: State<'_, AppState>,
    runtime_id: String,
    port: Option<u16>,
) -> Result<MysqlInstanceSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (settings, paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, paths, db_path, state.redactor.clone())
    };
    let chosen_port = match port {
        Some(p) => p,
        None => {
            let fallback_start = if settings.mysql_port == 3306 {
                3307
            } else {
                settings.mysql_port.saturating_add(1)
            };
            allocate_loopback_port(settings.mysql_port, fallback_start, 50)
                .map(|(p, _)| p)
                .unwrap_or(localdev_core::config::SUGGESTED_ALT_MYSQL_PORT)
        }
    };
    let paths_clone = paths.clone();
    let row = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let existing_rows = db.list_mysql_instances().map_err(ApiError::from)?;
        let row = match existing_rows.into_iter().next() {
            Some(r) => r,
            None => create_mysql_instance(
                &paths_clone,
                &db,
                &runtime_id,
                "mysql-default",
                "127.0.0.1",
                chosen_port,
            )
            .map_err(ApiError::from)?,
        };
        let mut s = db.get_settings().map_err(ApiError::from)?;
        if s.default_mysql_runtime_id.is_none() {
            s.default_mysql_runtime_id = Some(row.runtime_id.clone());
        }
        if s.active_mysql_instance_id.is_none() {
            s.active_mysql_instance_id = Some(row.id.clone());
        }
        db.save_settings(&s).map_err(ApiError::from)?;

        let (_, info) = resolve_mysql_instance_and_info(&paths_clone, &db, &row.id)?;
        if !is_instance_initialized(&PathBuf::from(&row.data_dir)) {
            initialize_mysql_instance(&paths_clone, &db, &info, &row.id, &redactor)
                .map_err(ApiError::from)?;
        }
        let refreshed = db
            .get_mysql_instance(&row.id)
            .map_err(ApiError::from)?
            .unwrap_or(row);
        Ok::<_, ApiError>(refreshed)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    Ok(summarize_mysql_instance(&state, &paths, &row, None).await)
}

#[tauri::command]
pub async fn mysql_create_instance(
    state: State<'_, AppState>,
    runtime_id: String,
    instance_id: String,
    bind_address: String,
    port: u16,
) -> Result<MysqlInstanceSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };
    let paths_clone = paths.clone();
    let row = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        create_mysql_instance(
            &paths_clone,
            &db,
            &runtime_id,
            &instance_id,
            &bind_address,
            port,
        )
        .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    Ok(summarize_mysql_instance(&state, &paths, &row, None).await)
}

#[tauri::command]
pub async fn mysql_initialize_instance(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<MysqlInitResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let (_, info) = resolve_mysql_instance_and_info(&paths, &db, &instance_id)?;
        initialize_mysql_instance(&paths, &db, &info, &instance_id, &redactor)
            .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub async fn mysql_update_config(
    state: State<'_, AppState>,
    instance_id: String,
    config: MysqlConfigSettings,
) -> Result<MysqlConfigUpdateResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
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
        let (mut row, info) = resolve_mysql_instance_and_info(&paths, &db, &instance_id)?;
        let res = apply_managed_my_ini(
            &paths,
            &instance_id,
            &info,
            &PathBuf::from(&row.data_dir),
            &config,
        )
        .map_err(ApiError::from)?;
        row.bind_address = config.bind_address;
        row.port = config.port;
        db.upsert_mysql_instance(&row).map_err(ApiError::from)?;
        if let Ok(mut s) = db.get_settings()
            && (s.active_mysql_instance_id.as_deref() == Some(instance_id.as_str())
                || s.active_mysql_instance_id.is_none())
        {
            s.mysql_port = config.port;
            s.mysql_auto_port_from = None;
            let _ = db.save_settings(&s);
        }
        if let Some(pma_dir) = crate::phpmyadmin::find_phpmyadmin_web_dir(&paths) {
            let _ = crate::phpmyadmin::ensure_phpmyadmin_config(&pma_dir, config.port);
        }
        Ok(res)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

/// If a stopped managed MySQL instance's configured port is occupied by an external process
/// (e.g., Laragon or XAMPP MySQL), automatically shifts it to the next free loopback port,
/// updates `my.ini` (`[mysqld]` + `[client]`), persists metadata, and syncs phpMyAdmin config.
pub(crate) fn ensure_mysql_port_conflict_free(
    paths: &StoragePaths,
    db: &MetadataDb,
    instance_id: &str,
) -> Result<(MysqlInstanceDbRow, MysqlBuildInfo, Option<u16>), ApiError> {
    let (mut row, info) = resolve_mysql_instance_and_info(paths, db, instance_id)?;
    let data_dir = PathBuf::from(&row.data_dir);
    if !is_instance_initialized(&data_dir) {
        return Ok((row, info, None));
    }

    let mut shifted_from = None;
    if !is_loopback_port_available(row.port) {
        let old_port = row.port;
        let fallback_start = if old_port == 3306 {
            3307
        } else {
            old_port.saturating_add(1)
        };
        if let Some((new_port, _)) = allocate_loopback_port(old_port, fallback_start, 50)
            && new_port != old_port
        {
            sync_managed_my_ini_port(
                paths,
                &row.id,
                &info,
                &data_dir,
                &row.bind_address,
                new_port,
            )
            .map_err(ApiError::from)?;
            row.port = new_port;
            db.upsert_mysql_instance(&row).map_err(ApiError::from)?;
            if let Ok(mut settings) = db.get_settings()
                && (settings.active_mysql_instance_id.as_deref() == Some(row.id.as_str())
                    || settings.active_mysql_instance_id.is_none())
            {
                settings.mysql_port = new_port;
                settings.mysql_auto_port_from = Some(old_port);
                let _ = db.save_settings(&settings);
            }
            if let Some(pma_dir) = crate::phpmyadmin::find_phpmyadmin_web_dir(paths) {
                let _ = crate::phpmyadmin::ensure_phpmyadmin_config(&pma_dir, new_port);
            }
            shifted_from = Some(old_port);
            tracing::info!(
                instance_id = %row.id,
                old_port,
                new_port,
                "Auto-shifted managed MySQL port to avoid external conflict"
            );
        }
    }
    Ok((row, info, shifted_from))
}

/// Rotates a newly initialized instance's expired temporary root password to a non-expired
/// CSPRNG password (and creates `'root'@'127.0.0.1'`) on first startup. No-op for legacy
/// instances whose `password_rotation_pending` flag is false.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn ensure_mysql_root_password_rotated_if_needed(
    manager: &localdev_process::ProcessManager,
    paths: &StoragePaths,
    info: &MysqlBuildInfo,
    instance_id: &str,
    bind_address: &str,
    port: u16,
    data_dir: &std::path::Path,
    redactor: &SecretRedactor,
) -> Result<(), ApiError> {
    let Some(marker) = read_instance_marker(data_dir) else {
        return Ok(());
    };
    if !marker.password_rotation_pending {
        return Ok(());
    }

    let proc_id = mysql_process_id(instance_id);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(25);
    loop {
        if let Ok(d) = manager.diagnostics(&proc_id).await
            && d.summary.state == localdev_process::ProcessState::Healthy
        {
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(ApiError::new(
                ErrorCode::DatabaseError,
                "Timed out waiting for MySQL to accept connections before finalizing root account.",
            ));
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }

    let mut new_pw = generate_strong_password();
    let res = rotate_expired_root_password(
        &paths.cache_ipc_dir(),
        info,
        instance_id,
        bind_address,
        port,
        &new_pw,
        redactor,
    )
    .await;
    unsafe {
        new_pw.as_bytes_mut().fill(0);
    }
    res.map_err(ApiError::from)?;
    mark_instance_password_rotated(data_dir).map_err(ApiError::from)?;
    tracing::info!(
        instance_id = %instance_id,
        "Rotated initial expired MySQL root password to CSPRNG credential in Windows Credential Manager"
    );
    Ok(())
}

/// Reads the managed MySQL root password strictly from Windows Credential Manager on explicit
/// user request (e.g. clicking "Copy root password" in the phpMyAdmin toast). Never logs it.
#[tauri::command]
pub fn mysql_get_root_password(
    state: State<'_, AppState>,
    instance_id: Option<String>,
) -> Result<String, ApiError> {
    let (resolved_id, cred_ref) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let settings = db.get_settings().map_err(ApiError::from)?;
        let target_id = instance_id
            .filter(|s| !s.trim().is_empty())
            .or(settings.active_mysql_instance_id);
        let row = match target_id {
            Some(id) => db.get_mysql_instance(&id).map_err(ApiError::from)?,
            None => crate::commands::settings::select_active_mysql_row(
                db.list_mysql_instances().map_err(ApiError::from)?,
                None,
            ),
        }
        .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "No managed MySQL instance found."))?;
        let cred_ref = row
            .credential_ref
            .unwrap_or_else(|| root_credential_target(&row.id));
        (row.id, cred_ref)
    };
    let expected_ref = root_credential_target(&resolved_id);
    if cred_ref != expected_ref {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Refused unexpected credential target.",
        ));
    }
    let pw = localdev_win::read_secret(&expected_ref)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!(
                    "No root password stored in Windows Credential Manager for '{resolved_id}'."
                ),
            )
        })?;
    state.redactor.register_secret(&pw);
    Ok(pw)
}

#[tauri::command]
pub async fn mysql_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "start MySQL")?;
    let (settings, paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, paths, db_path, state.redactor.clone())
    };
    let proc_id_check = mysql_process_id(&instance_id);
    let already_active = state
        .process_manager
        .diagnostics(&proc_id_check)
        .await
        .is_ok_and(|d| d.summary.state.is_active());
    let db_path_persist = db_path.clone();
    let paths_clone = paths.clone();
    let (row, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        if already_active {
            resolve_mysql_instance_and_info(&paths_clone, &db, &instance_id)
        } else {
            let (r, i, _) = ensure_mysql_port_conflict_free(&paths_clone, &db, &instance_id)?;
            Ok((r, i))
        }
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let data_dir = PathBuf::from(&row.data_dir);
    let summary = start_managed_mysql(
        &state.process_manager,
        &paths,
        MysqlStartParams {
            info: &info,
            instance_id: &row.id,
            data_dir: &data_dir,
            bind_address: &row.bind_address,
            port: row.port,
            graceful_timeout_secs: settings
                .graceful_mysql_timeout_secs
                .max(DEFAULT_MYSQL_GRACEFUL_TIMEOUT_SECS),
        },
    )
    .await
    .map_err(ApiError::from)?;

    // Finalize initial expired temporary root password rotation transparently on first boot.
    if let Err(err) = ensure_mysql_root_password_rotated_if_needed(
        &state.process_manager,
        &paths,
        &info,
        &row.id,
        &row.bind_address,
        row.port,
        &data_dir,
        &redactor,
    )
    .await
    {
        tracing::warn!(instance_id = %row.id, error = %err.message, "Initial MySQL root password rotation failed");
        return Err(err);
    }

    // Persist PID/creation-time/exe/config/datadir identity for crash recovery (HIGH-22).
    if let Some(ref ident) = summary.identity {
        let pid = ident.pid;
        let id_c = row.id.clone();
        let bind_c = row.bind_address.clone();
        let port = row.port;
        let exe_c = PathBuf::from(&info.mysqld_exe);
        let ini_c = localdev_mysql::managed_my_ini_path(&paths, &row.id);
        let dd_c = data_dir.clone();
        let persist_res = tokio::task::spawn_blocking(move || {
            let mut db = MetadataDb::open(&db_path_persist).map_err(|e| e.to_string())?;
            persist_service_identity(
                &mut db,
                "mysql",
                &id_c,
                &bind_c,
                port,
                pid,
                &exe_c,
                &ini_c,
                Some(&dd_c),
            )
        })
        .await;
        match persist_res {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::warn!(instance_id = %row.id, error = %e, "MySQL started but identity persistence failed");
                return Err(ApiError::new(
                    ErrorCode::InternalError,
                    format!(
                        "MySQL '{}' started (PID {pid}) and remains running, but persisting crash-recovery identity failed: {e}",
                        row.id
                    ),
                ));
            }
            Err(e) => {
                tracing::warn!(instance_id = %row.id, error = %e, "MySQL identity persistence task failed");
                return Err(ApiError::new(
                    ErrorCode::InternalError,
                    format!(
                        "MySQL '{}' started (PID {pid}) and remains running, but the crash-recovery persistence task failed: {e}",
                        row.id
                    ),
                ));
            }
        }
    }
    crate::tray::refresh_system_tray(app);
    Ok(summary)
}

#[tauri::command]
pub async fn mysql_stop(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (settings, paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, paths, db_path, state.redactor.clone())
    };
    let paths_clone = paths.clone();
    let (row, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths_clone, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let db_path_clear = paths.metadata_db_path();
    let summary = stop_managed_mysql(
        &state.process_manager,
        &paths,
        &redactor,
        MysqlStopParams {
            info: &info,
            instance_id: &row.id,
            bind_address: &row.bind_address,
            port: row.port,
            graceful_timeout: std::time::Duration::from_secs(
                settings.graceful_mysql_timeout_secs.clamp(15, 300),
            ),
            explicit_password: None,
        },
    )
    .await
    .map_err(ApiError::from)?;
    let id_clear = row.id.clone();
    let clear_res = tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path_clear).map_err(|e| e.to_string())?;
        clear_mysql_service_identity(&mut db, &id_clear, true)
    })
    .await;
    match clear_res {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            tracing::warn!(instance_id = %row.id, error = %e, "Failed to clear MySQL identity after stop");
            return Err(ApiError::new(
                ErrorCode::InternalError,
                format!(
                    "MySQL '{}' stopped cleanly, but clearing crash-recovery identity failed: {e}",
                    row.id
                ),
            ));
        }
        Err(e) => {
            tracing::warn!(instance_id = %row.id, error = %e, "MySQL identity clear task failed");
            return Err(ApiError::new(
                ErrorCode::InternalError,
                format!(
                    "MySQL '{}' stopped cleanly, but the crash-recovery cleanup task failed: {e}",
                    row.id
                ),
            ));
        }
    }
    crate::tray::refresh_system_tray(app);
    Ok(summary)
}

#[tauri::command]
pub async fn mysql_test_connection(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<MysqlIdentityProbe, ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let data_dir = PathBuf::from(&row.data_dir);
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &data_dir,
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let probe = verify_instance_identity(&mut conn, &data_dir)
        .await
        .map_err(ApiError::from)?;
    let _ = conn.disconnect().await;
    Ok(probe)
}

#[tauri::command]
pub async fn mysql_list_databases(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Vec<DatabaseInfo>, ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let res = list_databases(&mut conn).await.map_err(ApiError::from)?;
    let _ = conn.disconnect().await;
    Ok(res)
}

#[tauri::command]
pub async fn mysql_create_database(
    state: State<'_, AppState>,
    instance_id: String,
    db_name: String,
) -> Result<(), ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    create_database(&mut conn, &db_name)
        .await
        .map_err(ApiError::from)?;
    let _ = conn.disconnect().await;
    Ok(())
}

#[tauri::command]
pub async fn mysql_drop_database(
    state: State<'_, AppState>,
    instance_id: String,
    db_name: String,
    confirm_name: String,
) -> Result<(), ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    drop_database(&mut conn, &db_name, &confirm_name)
        .await
        .map_err(ApiError::from)?;
    let _ = conn.disconnect().await;
    Ok(())
}

#[tauri::command]
pub async fn mysql_list_users(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Vec<MysqlUserInfo>, ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let users = list_users(&mut conn).await.map_err(ApiError::from)?;
    let _ = conn.disconnect().await;
    Ok(users)
}

#[tauri::command]
pub async fn mysql_create_user(
    state: State<'_, AppState>,
    instance_id: String,
    username: String,
    host: String,
    password: String,
) -> Result<(), ApiError> {
    // Register secret immediately so passwords can never appear in logs or error diagnostics.
    state.redactor.register_secret(&password);
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let res = create_user(&mut conn, &username, &host, &password)
        .await
        .map_err(ApiError::from);
    let _ = conn.disconnect().await;
    res.map_err(|e| ApiError::new(e.code, redactor.redact(&e.message)))
}

#[tauri::command]
pub async fn mysql_grant_database(
    state: State<'_, AppState>,
    instance_id: String,
    username: String,
    host: String,
    db_name: String,
) -> Result<(), ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let res = grant_database_privileges(&mut conn, &username, &host, &db_name)
        .await
        .map_err(ApiError::from);
    let _ = conn.disconnect().await;
    res
}

#[tauri::command]
pub async fn mysql_update_user_password(
    state: State<'_, AppState>,
    instance_id: String,
    username: String,
    host: String,
    new_password: String,
) -> Result<(), ApiError> {
    state.redactor.register_secret(&new_password);
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let res = update_user_password(&mut conn, &username, &host, &new_password)
        .await
        .map_err(ApiError::from);
    let _ = conn.disconnect().await;
    res.map_err(|e| ApiError::new(e.code, redactor.redact(&e.message)))
}

#[tauri::command]
pub async fn mysql_delete_user(
    state: State<'_, AppState>,
    instance_id: String,
    username: String,
    host: String,
) -> Result<(), ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let res = delete_user(&mut conn, &username, &host)
        .await
        .map_err(ApiError::from);
    let _ = conn.disconnect().await;
    res
}

#[tauri::command]
pub fn mysql_list_backups(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Vec<BackupRecord>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    list_mysql_backups(&db, &instance_id).map_err(ApiError::from)
}

#[tauri::command]
pub async fn mysql_create_backup(
    state: State<'_, AppState>,
    instance_id: String,
    database_name: Option<String>,
    notes: Option<String>,
) -> Result<BackupRecord, ApiError> {
    // Serialize backups against MySQL stop, restore, and config updates (M1.2-R4).
    let _op_guard = state.stack_op_lock.lock().await;
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let paths_clone = paths.clone();
    let db_path_clone = db_path.clone();
    let (row, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path_clone).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths_clone, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let cancel = CancellationToken::new();
    create_mysql_backup(
        &paths,
        &db_path,
        &redactor,
        MysqlBackupParams {
            info: &info,
            instance_id: &row.id,
            database_name: database_name.as_deref(),
            bind_address: &row.bind_address,
            port: row.port,
            notes: notes.as_deref(),
            explicit_password: None,
        },
        &cancel,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
pub async fn mysql_restore_backup(
    state: State<'_, AppState>,
    instance_id: String,
    backup_id: String,
    pre_restore_database: Option<String>,
) -> Result<Option<BackupRecord>, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let paths_clone = paths.clone();
    let db_path_clone = db_path.clone();
    let (row, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path_clone).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths_clone, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let cancel = CancellationToken::new();
    restore_mysql_backup(
        &paths,
        &db_path,
        &redactor,
        MysqlRestoreParams {
            info: &info,
            instance_id: &row.id,
            backup_id: &backup_id,
            bind_address: &row.bind_address,
            port: row.port,
            pre_restore_database: pre_restore_database.as_deref(),
            explicit_password: None,
        },
        &cancel,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
pub fn mysql_get_logs(
    state: State<'_, AppState>,
    instance_id: String,
    max_lines: Option<usize>,
) -> Result<MysqlLogResult, ApiError> {
    let (_, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    read_mysql_error_log_tail(
        &paths,
        &instance_id,
        max_lines.unwrap_or(200),
        &state.redactor,
    )
    .map_err(ApiError::from)
}

/// Imports a user-selected `.sql` file into a managed MySQL database via `mysql.exe` stdin.
/// Passes credentials strictly via an owner-only temporary option file (never on CLI argv!).
#[tauri::command]
pub async fn mysql_import_sql_file(
    state: State<'_, AppState>,
    instance_id: String,
    database_name: String,
    sql_file_path: String,
) -> Result<String, ApiError> {
    let clean_db = validate_sql_identifier(&database_name, "database").map_err(ApiError::from)?;
    if is_system_database(&clean_db) {
        return Err(ApiError::from(MysqlError::ProtectedSystemDatabase(
            clean_db,
        )));
    }
    let sql_path = PathBuf::from(sql_file_path.trim());
    if !sql_path.is_file() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("SQL file not found: {}", sql_path.display()),
        ));
    }
    if localdev_core::paths::is_reparse_point(&sql_path).map_err(ApiError::from)? {
        return Err(ApiError::new(
            ErrorCode::PathOutsideBoundary,
            "Refused to import a symlink or reparse-point SQL file.",
        ));
    }
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (
            paths.clone(),
            paths.metadata_db_path(),
            state.redactor.clone(),
        )
    };
    let (inst, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let mysql_exe = info.mysql_exe.as_deref().ok_or_else(|| {
        ApiError::new(
            ErrorCode::PrerequisiteMissing,
            "mysql.exe CLI client was not found in the active MySQL runtime.",
        )
    })?;
    let cred_ref = inst.credential_ref.as_deref().ok_or_else(|| {
        ApiError::new(
            ErrorCode::PrerequisiteMissing,
            "MySQL root credential is not stored in Windows Credential Manager.",
        )
    })?;
    let password = localdev_win::read_secret(cred_ref)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::PrerequisiteMissing,
                "MySQL root credential was not found in Windows Credential Manager.",
            )
        })?;
    redactor.register_secret(&password);

    let cnf_content = build_client_cnf_content("root", &password, &inst.bind_address, inst.port)
        .map_err(ApiError::from)?;
    let tmp_dir = localdev_core::StoragePaths::from_env_with_data_root(PathBuf::from(
        &state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?
            .get_settings()
            .map_err(ApiError::from)?
            .data_root,
    ))
    .map_err(ApiError::from)?
    .cache_ipc_dir();
    std::fs::create_dir_all(&tmp_dir).map_err(|e| {
        ApiError::new(
            ErrorCode::IoError,
            "Failed to prepare secure temp directory.",
        )
        .with_detail(e.to_string())
    })?;
    let cnf_file =
        localdev_win::SecureTempFile::create(&tmp_dir, "import", "cnf", cnf_content.as_bytes())
            .map_err(ApiError::from)?;

    let sql_file = std::fs::File::open(&sql_path).map_err(|e| {
        ApiError::new(ErrorCode::IoError, "Failed to open SQL file.").with_detail(e.to_string())
    })?;
    let defaults_arg = format!("--defaults-extra-file={}", cnf_file.path().display());

    let mut cmd = tokio::process::Command::new(mysql_exe);
    cmd.arg(&defaults_arg)
        .arg(&clean_db)
        .stdin(std::process::Stdio::from(sql_file))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .creation_flags(localdev_win::CREATE_NO_WINDOW);

    let output = tokio::time::timeout(std::time::Duration::from_secs(300), cmd.output())
        .await
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "SQL import timed out after 300s."))?
        .map_err(|e| {
            ApiError::new(
                ErrorCode::IoError,
                "Failed to execute mysql.exe for import.",
            )
            .with_detail(e.to_string())
        })?;
    drop(cnf_file);

    if !output.status.success() {
        let stderr = redactor.redact(&String::from_utf8_lossy(&output.stderr));
        return Err(ApiError::new(
            ErrorCode::DatabaseError,
            format!("SQL import failed (exit {:?}).", output.status.code()),
        )
        .with_detail(stderr.trim().to_string()));
    }
    Ok(format!(
        "Imported '{}' into database '{}' successfully.",
        sql_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file.sql"),
        clean_db
    ))
}
