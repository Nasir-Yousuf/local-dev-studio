use std::path::{Path, PathBuf};

use localdev_apache::*;
use localdev_core::*;
use localdev_php::*;
use localdev_process::ProcessSummary;
use tauri::State;

use crate::commands::settings::ensure_not_shutting_down;
use crate::orchestrator::*;
use crate::{ApacheOverview, AppState, current_paths};
use localdev_apache::map_process_state;

pub(crate) fn default_apache_settings(
    settings: &AppSettings,
    paths: &StoragePaths,
) -> ApacheConfigSettings {
    let doc_root = settings
        .apache_document_root
        .clone()
        .unwrap_or_else(|| paths.apache_htdocs_dir().display().to_string());
    let mut cfg = ApacheConfigSettings::default_for_root(doc_root);
    cfg.bind_address = settings.bind_address.clone();
    cfg.port = settings.apache_port;
    cfg.fastcgi_enabled = settings.apache_fastcgi_enabled;
    cfg.php_runtime_id = settings.apache_php_runtime_id.clone();
    cfg
}

pub(crate) fn resolve_active_apache_info(
    paths: &StoragePaths,
    db: &MetadataDb,
) -> Result<(AppSettings, ApacheBuildInfo), ApiError> {
    let settings = db.get_settings().map_err(ApiError::from)?;
    let Some(ref active_id) = settings.default_apache_runtime_id else {
        return Err(ApiError::new(
            ErrorCode::PrerequisiteMissing,
            "No active managed Apache runtime is selected.",
        )
        .with_remediation("Import an Apache 2.4 Win64 archive and select it as active first."));
    };
    let managed = discover_managed_apache_installations(paths, db).map_err(ApiError::from)?;
    let inst = managed
        .into_iter()
        .find(|m| m.id == *active_id)
        .ok_or_else(|| ApiError::from(ApacheError::NotFound(active_id.clone())))?;
    Ok((settings, inst.info))
}

pub(crate) async fn build_apache_status(
    state: &AppState,
    paths: &StoragePaths,
    settings: &AppSettings,
    active_info: Option<&ApacheBuildInfo>,
) -> ApacheStatusSnapshot {
    let proc_summary = state
        .process_manager
        .diagnostics(APACHE_PROCESS_ID)
        .await
        .ok()
        .map(|d| d.summary);
    let conf_path = managed_httpd_conf_path(paths);
    let doc_root = settings
        .apache_document_root
        .clone()
        .unwrap_or_else(|| paths.apache_htdocs_dir().display().to_string());

    let (apache_state, pid, http_healthy, last_health_message) = match &proc_summary {
        Some(s) => (
            map_process_state(s.state),
            s.identity.as_ref().map(|i| i.pid),
            s.state == localdev_process::ProcessState::Healthy,
            s.last_health.as_ref().map(|h| h.message.clone()),
        ),
        None => {
            let st = if active_info.is_none() {
                ApacheState::NotInstalled
            } else if conf_path.is_file() {
                ApacheState::Configured
            } else {
                ApacheState::Installed
            };
            (st, None, false, None)
        }
    };

    ApacheStatusSnapshot {
        state: apache_state,
        active_runtime_id: settings.default_apache_runtime_id.clone(),
        version: active_info.map(|i| i.version.clone()),
        httpd_exe: active_info.map(|i| i.httpd_exe.clone()),
        server_root: active_info.map(|i| i.server_root.clone()),
        config_path: conf_path.display().to_string(),
        bind_address: settings.bind_address.clone(),
        port: settings.apache_port,
        document_root: doc_root,
        fastcgi_enabled: settings.apache_fastcgi_enabled,
        selected_php_runtime_id: settings.apache_php_runtime_id.clone(),
        selected_php_cgi: None,
        pid,
        http_healthy,
        last_health_message,
        process: proc_summary,
    }
}

#[tauri::command]
pub async fn apache_list_installations(
    state: State<'_, AppState>,
) -> Result<ApacheOverview, ApiError> {
    let (settings, paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, paths, db_path)
    };

    let settings_for_task = settings.clone();
    let (managed, external, fastcgi_report) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let managed = discover_managed_apache_installations(&paths, &db).map_err(ApiError::from)?;
        let external = detect_external_apache_installations();
        let active_info = settings_for_task
            .default_apache_runtime_id
            .as_deref()
            .and_then(|id| managed.iter().find(|m| m.id == id))
            .map(|m| &m.info);

        let fcgid_report = if let (Some(ap), Some(php_id)) = (
            active_info,
            settings_for_task.apache_php_runtime_id.as_deref(),
        ) {
            let phps = discover_managed_php_installations(&paths, &db).unwrap_or_default();
            phps.iter()
                .find(|p| p.runtime_id.as_deref() == Some(php_id))
                .map(|php| validate_fastcgi_integration(ap, None, php))
        } else {
            None
        };
        Ok::<_, ApiError>((managed, external, fcgid_report))
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Apache discovery task failed: {e}"),
        )
    })??;

    let (_, paths_for_status) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let active_info = settings
        .default_apache_runtime_id
        .as_deref()
        .and_then(|id| managed.iter().find(|m| m.id == id))
        .map(|m| &m.info);
    let mut status = build_apache_status(&state, &paths_for_status, &settings, active_info).await;
    if let Some(ref fc) = fastcgi_report {
        status.selected_php_cgi = fc.php_cgi_exe.clone();
    }
    let config_settings = default_apache_settings(&settings, &paths_for_status);

    Ok(ApacheOverview {
        managed,
        external,
        status,
        config_settings,
        fastcgi_report,
    })
}

#[tauri::command]
pub async fn apache_get_diagnostics(
    state: State<'_, AppState>,
) -> Result<ApacheDiagnostics, ApiError> {
    let (settings, paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, paths, db_path)
    };

    let settings_for_task = settings.clone();
    let (active_info, loaded_modules, vhost_dump, syntax_ok, syntax_output, fastcgi) =
        tokio::task::spawn_blocking(move || {
            let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
            let managed = discover_managed_apache_installations(&paths, &db).unwrap_or_default();
            let active_info = settings_for_task
                .default_apache_runtime_id
                .as_deref()
                .and_then(|id| managed.iter().find(|m| m.id == id))
                .map(|m| m.info.clone());
            let conf_path = managed_httpd_conf_path(&paths);

            let (loaded_modules, vhost_dump, syntax_ok, syntax_output) = if let Some(ref ap) =
                active_info
                && conf_path.is_file()
            {
                let (ok_t, out_t) =
                    run_httpd_check(&PathBuf::from(&ap.httpd_exe), &conf_path, "-t")
                        .unwrap_or((false, "Failed to invoke httpd.exe -t".into()));
                let (_, out_m) = run_httpd_check(&PathBuf::from(&ap.httpd_exe), &conf_path, "-M")
                    .unwrap_or((false, String::new()));
                let (_, out_s) = run_httpd_check(&PathBuf::from(&ap.httpd_exe), &conf_path, "-S")
                    .unwrap_or((false, String::new()));
                (parse_loaded_modules(&out_m), out_s, ok_t, out_t)
            } else {
                (
                    Vec::new(),
                    String::new(),
                    false,
                    "No active managed Apache configuration yet.".into(),
                )
            };

            let fastcgi = if let (Some(ap), Some(php_id)) = (
                active_info.as_ref(),
                settings_for_task.apache_php_runtime_id.as_deref(),
            ) {
                let phps = discover_managed_php_installations(&paths, &db).unwrap_or_default();
                phps.iter()
                    .find(|p| p.runtime_id.as_deref() == Some(php_id))
                    .map(|php| validate_fastcgi_integration(ap, None, php))
            } else {
                None
            };

            Ok::<_, ApiError>((
                active_info,
                loaded_modules,
                vhost_dump,
                syntax_ok,
                syntax_output,
                fastcgi,
            ))
        })
        .await
        .map_err(|e| {
            ApiError::new(
                ErrorCode::InternalError,
                format!("Apache diagnostics failed: {e}"),
            )
        })??;

    let (_, paths_for_status) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let status =
        build_apache_status(&state, &paths_for_status, &settings, active_info.as_ref()).await;

    Ok(ApacheDiagnostics {
        status,
        loaded_modules,
        vhost_dump,
        syntax_ok,
        syntax_output,
        orphan_php_cgi_pids: Vec::new(),
        fastcgi,
    })
}

#[tauri::command]
pub async fn apache_set_active_version(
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
        set_default_apache(&db, runtime_id.as_deref()).map_err(ApiError::from)
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Apache selection failed: {e}"),
        )
    })?
}

#[tauri::command]
pub async fn apache_validate_config(
    state: State<'_, AppState>,
) -> Result<ApacheConfigUpdateResult, ApiError> {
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
        let (_, info) = resolve_active_apache_info(&paths, &db)?;
        let conf_path = managed_httpd_conf_path(&paths);
        if !conf_path.is_file() {
            return Err(ApiError::new(
                ErrorCode::NotFound,
                "Managed Apache httpd.conf has not been generated yet.",
            ));
        }
        let (ok, out) = run_httpd_check(&PathBuf::from(&info.httpd_exe), &conf_path, "-t")
            .map_err(ApiError::from)?;
        if !ok {
            return Err(ApiError::from(ApacheError::ConfigValidationFailed(out)));
        }
        Ok(ApacheConfigUpdateResult {
            config_path: conf_path.display().to_string(),
            fcgid_config_path: None,
            backup_path: None,
            validation_output: out,
        })
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Apache validation failed: {e}"),
        )
    })?
}

#[tauri::command]
pub async fn apache_update_config(
    state: State<'_, AppState>,
    config: ApacheConfigSettings,
) -> Result<ApacheConfigUpdateResult, ApiError> {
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
        let (mut settings, info) = resolve_active_apache_info(&paths, &db)?;
        let _ = ensure_default_web_assets(&paths).map_err(ApiError::from)?;

        let php_info = if config.fastcgi_enabled {
            let php_id = config.php_runtime_id.as_deref().ok_or_else(|| {
                ApiError::from(ApacheError::FastCgiIncompatible(
                    "Select a managed PHP NTS runtime before enabling FastCGI.".into(),
                ))
            })?;
            let phps = discover_managed_php_installations(&paths, &db).map_err(ApiError::from)?;
            let found = phps
                .into_iter()
                .find(|p| p.runtime_id.as_deref() == Some(php_id))
                .ok_or_else(|| {
                    ApiError::from(ApacheError::FastCgiIncompatible(format!(
                        "Managed PHP runtime '{php_id}' not found."
                    )))
                })?;
            Some(found)
        } else {
            None
        };

        let result = apply_managed_apache_config(&paths, &info, &config, php_info.as_ref())
            .map_err(ApiError::from)?;

        settings.bind_address = config.bind_address;
        settings.apache_port = config.port;
        settings.apache_auto_port_from = None;
        settings.apache_fastcgi_enabled = config.fastcgi_enabled;
        settings.apache_php_runtime_id = config.php_runtime_id;
        settings.apache_document_root = Some(config.document_root);
        db.save_settings(&settings).map_err(ApiError::from)?;
        Ok(result)
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Apache config update failed: {e}"),
        )
    })?
}

#[tauri::command]
pub async fn apache_validate_fastcgi(
    state: State<'_, AppState>,
    php_runtime_id: String,
    fcgid_module_path: Option<String>,
) -> Result<FastCgiValidationReport, ApiError> {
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
        let (_, info) = resolve_active_apache_info(&paths, &db)?;
        let phps = discover_managed_php_installations(&paths, &db).map_err(ApiError::from)?;
        let php = phps
            .into_iter()
            .find(|p| p.runtime_id.as_deref() == Some(php_runtime_id.as_str()))
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("Managed PHP runtime '{php_runtime_id}' not found."),
                )
            })?;
        let fcgid_buf = fcgid_module_path
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);
        Ok(validate_fastcgi_integration(
            &info,
            fcgid_buf.as_deref(),
            &php,
        ))
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("FastCGI validation failed: {e}"),
        )
    })?
}

/// If Apache's configured port is occupied by an external process (e.g., Laragon or XAMPP Apache),
/// automatically shifts managed Apache to `8080` (or next free loopback port), regenerates and
/// validates `httpd.conf`, and persists `apache_auto_port_from`.
pub(crate) fn ensure_apache_port_conflict_free(
    paths: &StoragePaths,
    db: &MetadataDb,
    info: &ApacheBuildInfo,
) -> Result<(AppSettings, Option<u16>), ApiError> {
    let mut settings = db.get_settings().map_err(ApiError::from)?;
    let conf_path = managed_httpd_conf_path(paths);
    if !conf_path.is_file() || localdev_win::is_loopback_port_available(settings.apache_port) {
        return Ok((settings, None));
    }

    let old_port = settings.apache_port;
    let fallback_start = if old_port == 80 {
        localdev_core::config::SUGGESTED_ALT_APACHE_PORT
    } else {
        old_port.saturating_add(1)
    };
    let Some((new_port, _)) = localdev_win::allocate_loopback_port(old_port, fallback_start, 50)
    else {
        return Ok((settings, None));
    };
    if new_port == old_port {
        return Ok((settings, None));
    }

    let mut cfg = default_apache_settings(&settings, paths);
    cfg.port = new_port;
    let php_info = if cfg.fastcgi_enabled
        && let Some(ref php_id) = cfg.php_runtime_id
    {
        discover_managed_php_installations(paths, db)
            .ok()
            .and_then(|list| {
                list.into_iter()
                    .find(|p| p.runtime_id.as_deref() == Some(php_id))
            })
    } else {
        None
    };
    apply_managed_apache_config(paths, info, &cfg, php_info.as_ref()).map_err(ApiError::from)?;

    settings.apache_port = new_port;
    settings.apache_auto_port_from = Some(old_port);
    db.save_settings(&settings).map_err(ApiError::from)?;
    tracing::info!(
        old_port,
        new_port,
        "Auto-shifted managed Apache port to avoid external conflict"
    );
    Ok((settings, Some(old_port)))
}

pub(crate) async fn apache_start_inner(state: &AppState) -> Result<ProcessSummary, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };
    let already_active = state
        .process_manager
        .diagnostics(APACHE_PROCESS_ID)
        .await
        .is_ok_and(|d| d.summary.state.is_active());
    let db_path_persist = db_path.clone();
    let (settings, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let (s, info) = resolve_active_apache_info(&paths, &db)?;
        if already_active {
            Ok::<_, ApiError>((s, info))
        } else {
            let (updated_settings, _) = ensure_apache_port_conflict_free(&paths, &db, &info)?;
            Ok::<_, ApiError>((updated_settings, info))
        }
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let (_, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let conf_path = managed_httpd_conf_path(&paths);
    if !conf_path.is_file() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            "Configure Apache before starting it (managed httpd.conf missing).",
        ));
    }
    let summary = start_managed_apache(
        &state.process_manager,
        &info,
        &conf_path,
        &settings.bind_address,
        settings.apache_port,
    )
    .await
    .map_err(ApiError::from)?;

    // Persist PID/creation-time/exe/config identity for crash recovery (HIGH-22 / M1-R3).
    if let Some(ref ident) = summary.identity {
        let pid = ident.pid;
        let rt_id = info.runtime_id.clone().unwrap_or_else(|| "apache".into());
        let bind_c = settings.bind_address.clone();
        let port = settings.apache_port;
        let exe_c = PathBuf::from(&info.httpd_exe);
        let conf_c = conf_path.clone();
        let persist_res = tokio::task::spawn_blocking(move || {
            let mut db = MetadataDb::open(&db_path_persist).map_err(|e| e.to_string())?;
            persist_service_identity(
                &mut db, "apache", &rt_id, &bind_c, port, pid, &exe_c, &conf_c, None,
            )
        })
        .await;
        match persist_res {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "Apache started but identity persistence failed");
                return Err(ApiError::new(
                    ErrorCode::InternalError,
                    format!(
                        "Apache started (PID {pid}) and remains running, but persisting crash-recovery identity failed: {e}"
                    ),
                ));
            }
            Err(e) => {
                tracing::warn!(error = %e, "Apache identity persistence task failed");
                return Err(ApiError::new(
                    ErrorCode::InternalError,
                    format!(
                        "Apache started (PID {pid}) and remains running, but the crash-recovery persistence task failed: {e}"
                    ),
                ));
            }
        }
    }
    Ok(summary)
}

/// Validates managed `httpd.conf` exists and passes `httpd.exe -t` BEFORE stopping a healthy
/// Apache instance during restart (M1-R10).
pub(crate) fn preflight_apache_restart(httpd_exe: &Path, conf_path: &Path) -> Result<(), ApiError> {
    if !conf_path.is_file() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            "Configure Apache before restarting it (managed httpd.conf missing).",
        ));
    }
    let (ok, out) = run_httpd_check(httpd_exe, conf_path, "-t").map_err(ApiError::from)?;
    if !ok {
        return Err(ApiError::from(ApacheError::ConfigValidationFailed(out)));
    }
    Ok(())
}

#[tauri::command]
pub async fn apache_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "start Apache")?;
    let res = apache_start_inner(&state).await;
    crate::tray::refresh_system_tray(app);
    res
}

#[tauri::command]
pub async fn apache_stop(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let db_path = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths.metadata_db_path()
    };
    let summary = state
        .process_manager
        .stop(APACHE_PROCESS_ID)
        .await
        .map_err(ApiError::from)?;
    let clear_res = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(|e| e.to_string())?;
        db.clear_service_process_identity("apache", true)
            .map_err(|e| e.to_string())
    })
    .await;
    match clear_res {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "Failed to clear Apache identity after stop");
            return Err(ApiError::new(
                ErrorCode::InternalError,
                format!("Apache stopped cleanly, but clearing crash-recovery identity failed: {e}"),
            ));
        }
        Err(e) => {
            tracing::warn!(error = %e, "Apache identity clear task failed");
            return Err(ApiError::new(
                ErrorCode::InternalError,
                format!("Apache stopped cleanly, but the crash-recovery cleanup task failed: {e}"),
            ));
        }
    }
    crate::tray::refresh_system_tray(app);
    Ok(summary)
}

#[tauri::command]
pub async fn apache_restart(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "restart Apache")?;
    // Validate Apache config BEFORE stopping an otherwise healthy instance (M1-R10).
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };
    let conf_path = managed_httpd_conf_path(&paths);
    let conf_c = conf_path.clone();
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let (_, info) = resolve_active_apache_info(&paths, &db)?;
        preflight_apache_restart(Path::new(&info.httpd_exe), &conf_c)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    match state.process_manager.stop(APACHE_PROCESS_ID).await {
        Ok(_) | Err(localdev_process::ProcessError::NotRegistered(_)) => {}
        Err(e) => return Err(ApiError::from(e)),
    }
    let res = apache_start_inner(&state).await;
    crate::tray::refresh_system_tray(app);
    res
}

#[tauri::command]
pub async fn apache_reload(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "reload Apache")?;
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };
    let db_path_persist = db_path.clone();
    let (settings, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_active_apache_info(&paths, &db)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let (_, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let conf_path = managed_httpd_conf_path(&paths);
    let summary = reload_managed_apache(
        &state.process_manager,
        &info,
        &conf_path,
        &settings.bind_address,
        settings.apache_port,
    )
    .await
    .map_err(ApiError::from)?;
    if let Some(ref ident) = summary.identity {
        let pid = ident.pid;
        let rt_id = info.runtime_id.clone().unwrap_or_else(|| "apache".into());
        let bind_c = settings.bind_address.clone();
        let port = settings.apache_port;
        let exe_c = PathBuf::from(&info.httpd_exe);
        let conf_c = conf_path.clone();
        let persist_res = tokio::task::spawn_blocking(move || {
            let mut db = MetadataDb::open(&db_path_persist).map_err(|e| e.to_string())?;
            persist_service_identity(
                &mut db, "apache", &rt_id, &bind_c, port, pid, &exe_c, &conf_c, None,
            )
        })
        .await;
        match persist_res {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "Apache reloaded but identity persistence failed");
                return Err(ApiError::new(
                    ErrorCode::InternalError,
                    format!(
                        "Apache reloaded (PID {pid}) and remains running, but persisting crash-recovery identity failed: {e}"
                    ),
                ));
            }
            Err(e) => {
                tracing::warn!(error = %e, "Apache reload identity persistence task failed");
                return Err(ApiError::new(
                    ErrorCode::InternalError,
                    format!(
                        "Apache reloaded (PID {pid}) and remains running, but the crash-recovery persistence task failed: {e}"
                    ),
                ));
            }
        }
    }
    crate::tray::refresh_system_tray(app);
    Ok(summary)
}

#[tauri::command]
pub fn apache_get_logs(
    state: State<'_, AppState>,
    log_kind: String,
    max_lines: Option<usize>,
) -> Result<ApacheLogResult, ApiError> {
    let (_, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    read_apache_log_tail(&paths, &log_kind, max_lines.unwrap_or(200), &state.redactor)
        .map_err(ApiError::from)
}

#[tauri::command]
pub fn apache_list_vhosts(state: State<'_, AppState>) -> Result<Vec<VirtualHostDbRow>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    list_virtual_hosts(&db).map_err(ApiError::from)
}

#[tauri::command]
pub async fn apache_upsert_vhost(
    state: State<'_, AppState>,
    spec: VirtualHostSpec,
) -> Result<VirtualHostApplyResult, ApiError> {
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
        let (_, apache_info) = resolve_active_apache_info(&paths, &db)?;
        let php_info = if let Some(ref pid) = spec.php_runtime_id {
            let phps = discover_managed_php_installations(&paths, &db).map_err(ApiError::from)?;
            Some(
                phps.into_iter()
                    .find(|p| p.runtime_id.as_deref() == Some(pid.as_str()))
                    .ok_or_else(|| {
                        ApiError::new(
                            ErrorCode::NotFound,
                            format!("Managed PHP runtime '{pid}' not found."),
                        )
                    })?,
            )
        } else {
            None
        };
        upsert_virtual_host(&paths, &db, &apache_info, &spec, php_info.as_ref(), None)
            .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub async fn apache_set_vhost_enabled(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<VirtualHostApplyResult, ApiError> {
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
        let (_, apache_info) = resolve_active_apache_info(&paths, &db)?;
        set_virtual_host_enabled(&paths, &db, &apache_info, &id, enabled).map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub async fn apache_remove_vhost(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<String>, ApiError> {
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
        let (_, apache_info) = resolve_active_apache_info(&paths, &db)?;
        remove_virtual_host(&paths, &db, &apache_info, &id).map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}
