use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use localdev_apache::*;
use localdev_core::logging::{LogTailResult, read_latest_app_log_tail};
use localdev_core::*;
use localdev_mysql::*;
use localdev_process::{ProcessDiagnostics, ProcessManager, ProcessSummary, RecoveryOutcome};
use localdev_win::*;
use tauri::State;
use tauri_plugin_opener::OpenerExt;

use crate::commands::apache::resolve_active_apache_info;
use crate::commands::mysql::resolve_mysql_instance_and_info;
use crate::orchestrator::*;
use crate::{ALLOWED_EXTERNAL_URLS, AppState, DoctorSnapshot, current_paths};

#[tauri::command]
pub fn settings_get(state: State<'_, AppState>) -> Result<AppSettings, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    db.get_settings().map_err(ApiError::from)
}

#[tauri::command]
pub fn settings_update(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, ApiError> {
    // Validate BEFORE touching the filesystem so rejected data_root values never create directories.
    settings.validate().map_err(ApiError::from)?;
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let paths = StoragePaths::from_env_with_data_root(PathBuf::from(&settings.data_root))
        .map_err(ApiError::from)?;
    let existing = inspect_data_root(paths.data_root());
    if let Some(marker_err) = existing.marker_error {
        return Err(
            ApiError::new(ErrorCode::ConfigError, marker_err).with_remediation(
                "Inspect or back up .localdev-root.json before changing Data Root.",
            ),
        );
    }
    paths.ensure_layout().map_err(ApiError::from)?;
    let root_id = uuid::Uuid::new_v4().to_string();
    write_data_root_marker(paths.data_root(), env!("CARGO_PKG_VERSION"), &root_id)
        .map_err(ApiError::from)?;
    let mut settings = settings;
    if let Ok(prev) = db.get_settings() {
        if settings.apache_port != prev.apache_port {
            settings.apache_auto_port_from = None;
        }
        if settings.mysql_port != prev.mysql_port {
            settings.mysql_auto_port_from = None;
        }
    }
    db.save_settings(&settings).map_err(ApiError::from)?;
    tracing::info!(
        apache_port = settings.apache_port,
        mysql_port = settings.mysql_port,
        bind_address = %settings.bind_address,
        "Settings updated by user"
    );
    Ok(settings)
}

fn clean_display_path(raw: String) -> String {
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw
    }
}

#[tauri::command]
pub fn system_open_data_root(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), ApiError> {
    let paths = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths
    };
    let root = paths.data_root();
    if !root.is_dir() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!(
                "Data Root folder does not exist: {}",
                clean_display_path(root.display().to_string())
            ),
        ));
    }
    app.opener()
        .open_path(clean_display_path(root.display().to_string()), None::<&str>)
        .map_err(|e| {
            ApiError::new(ErrorCode::IoError, "Failed to open Data Root folder.")
                .with_detail(e.to_string())
        })
}

/// Opens the selected active project folder (when `project_id` is supplied and valid) or
/// `<DataRoot>\projects` directly in Windows File Explorer (Laragon "Root" button).
#[tauri::command]
pub fn system_open_projects_root(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<(), ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    let selected_dir = project_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .and_then(|pid| {
            let db = MetadataDb::open(&db_path).ok()?;
            crate::projects_ipc::resolve_validated_project_folder(&db, pid).ok()
        })
        .filter(|p| p.is_dir());
    let target = if let Some(proj_dir) = selected_dir {
        proj_dir
    } else {
        let projects_dir = paths.default_projects_dir();
        if projects_dir.is_dir() {
            projects_dir
        } else if paths.data_root().is_dir() {
            let _ = std::fs::create_dir_all(&projects_dir);
            if projects_dir.is_dir() {
                projects_dir
            } else {
                paths.data_root().to_path_buf()
            }
        } else {
            return Err(ApiError::new(
                ErrorCode::NotFound,
                format!(
                    "Projects folder does not exist: {}",
                    clean_display_path(projects_dir.display().to_string())
                ),
            ));
        }
    };
    app.opener()
        .open_path(
            clean_display_path(target.display().to_string()),
            None::<&str>,
        )
        .map_err(|e| {
            ApiError::new(ErrorCode::IoError, "Failed to open Projects folder.")
                .with_detail(e.to_string())
        })
}

/// Launches PowerShell pre-wired with active managed PHP + Composer in child-only `PATH`
/// (zero global `PATH` mutation) inside the active/first project folder or `<DataRoot>\projects`.
#[tauri::command]
pub fn system_open_terminal(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<(), ApiError> {
    let (settings, paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        (settings, paths.clone(), paths.metadata_db_path())
    };
    let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
    let chosen_project = project_id
        .as_deref()
        .and_then(|id| db.get_project(id).ok().flatten())
        .or_else(|| {
            db.list_projects()
                .ok()
                .and_then(|list| list.into_iter().next())
        });

    let working_dir = if let Some(ref proj) = chosen_project
        && PathBuf::from(&proj.root_path).is_dir()
    {
        PathBuf::from(&proj.root_path)
    } else {
        let projects_dir = paths.default_projects_dir();
        if projects_dir.is_dir() {
            projects_dir
        } else if paths.data_root().is_dir() {
            let _ = std::fs::create_dir_all(&projects_dir);
            if projects_dir.is_dir() {
                projects_dir
            } else {
                paths.data_root().to_path_buf()
            }
        } else {
            return Err(ApiError::new(
                ErrorCode::NotFound,
                format!(
                    "Data Root folder does not exist: {}",
                    clean_display_path(paths.data_root().display().to_string())
                ),
            ));
        }
    };

    let php_id = chosen_project
        .as_ref()
        .and_then(|p| p.php_runtime_id.as_deref())
        .or(settings.default_php_runtime_id.as_deref());
    let php = php_id.and_then(|id| localdev_php::resolve_and_verify_cli_php(&paths, &db, id).ok());

    let composer_id = chosen_project
        .as_ref()
        .and_then(|p| p.composer_runtime_id.as_deref())
        .or(settings.default_composer_runtime_id.as_deref());
    let composer_dir = composer_id
        .and_then(|cid| db.get_runtime(cid).ok().flatten())
        .map(|r| PathBuf::from(r.install_path));

    let plan = crate::projects_ipc::build_terminal_launch_plan(
        &working_dir,
        php.as_ref().map(|p| std::path::Path::new(&p.php_exe)),
        php.as_ref()
            .and_then(|p| p.php_ini.as_deref())
            .map(std::path::Path::new),
        composer_dir.as_deref(),
    )?;
    crate::projects_ipc::spawn_project_terminal(&plan)
}

#[tauri::command]
pub fn system_get_doctor(state: State<'_, AppState>) -> Result<DoctorSnapshot, ApiError> {
    let (settings, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };

    let data_root_path = paths.data_root();
    let mut prerequisites = run_prerequisite_checks(data_root_path);
    let nginx_ready = std::fs::read_dir(paths.runtime_nginx_dir())
        .ok()
        .is_some_and(|entries| {
            entries
                .flatten()
                .any(|e| e.path().join("nginx.exe").is_file())
        });
    prerequisites.push(localdev_win::PrerequisiteCheck {
        id: "nginx_bundled".into(),
        label: "Nginx for Windows (Bundled)".into(),
        state: if nginx_ready {
            localdev_win::PrerequisiteState::Ready
        } else {
            localdev_win::PrerequisiteState::Missing
        },
        detected_version: nginx_ready.then(|| "bundled".into()),
        detail: if nginx_ready {
            format!(
                "Managed Nginx installed (127.0.0.1:{}{}).",
                settings.nginx_port,
                settings
                    .nginx_auto_port_from
                    .filter(|f| *f != settings.nginx_port)
                    .map(|f| format!(" auto-shifted from {f}"))
                    .unwrap_or_default()
            )
        } else {
            "Bundled Nginx is not unpacked yet. Restart LocalDev Studio or click Retry Setup."
                .into()
        },
        instructions: None,
        official_url: Some(localdev_nginx::OFFICIAL_NGINX_DOWNLOAD_URL.into()),
    });
    let (web_service, web_port) = if settings.default_nginx_runtime_id.is_some() {
        ("nginx", settings.nginx_port)
    } else if settings.default_apache_runtime_id.is_some() {
        ("apache", settings.apache_port)
    } else {
        ("web", settings.nginx_port)
    };
    let port_conflicts = inspect_service_ports_for_web(web_service, web_port, settings.mysql_port);

    Ok(DoctorSnapshot {
        data_root: clean_display_path(settings.data_root.clone()),
        metadata_dir: clean_display_path(paths.metadata_dir().display().to_string()),
        app_logs_dir: clean_display_path(paths.app_logs_dir().display().to_string()),
        path_warnings: StoragePaths::inspect_path_warnings(data_root_path),
        prerequisites,
        port_conflicts,
        is_loopback_bind: settings.is_loopback_bind(),
    })
}

#[tauri::command]
pub fn system_get_port_conflicts(
    state: State<'_, AppState>,
) -> Result<Vec<PortConflictReport>, ApiError> {
    let settings = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        db.get_settings().map_err(ApiError::from)?
    };
    let (web_service, web_port) = if settings.default_nginx_runtime_id.is_some() {
        ("nginx", settings.nginx_port)
    } else if settings.default_apache_runtime_id.is_some() {
        ("apache", settings.apache_port)
    } else {
        ("web", settings.nginx_port)
    };
    Ok(inspect_service_ports_for_web(
        web_service,
        web_port,
        settings.mysql_port,
    ))
}

#[tauri::command]
pub fn logs_read_app_tail(
    state: State<'_, AppState>,
    max_lines: Option<usize>,
) -> Result<LogTailResult, ApiError> {
    let (_, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let capped = max_lines.unwrap_or(200).clamp(1, 2000);
    read_latest_app_log_tail(&paths.app_logs_dir(), capped, &state.redactor).map_err(ApiError::from)
}

#[tauri::command]
pub async fn process_list(state: State<'_, AppState>) -> Result<Vec<ProcessSummary>, ApiError> {
    Ok(state.process_manager.list_summaries().await)
}

#[tauri::command]
pub async fn process_get_diagnostics(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<ProcessDiagnostics, ApiError> {
    state
        .process_manager
        .diagnostics(&process_id)
        .await
        .map_err(ApiError::from)
}

/// Rejects new service start/restart/reload operations once shutdown has been authorized
/// (`allow_exit == true`), closing the narrow window between releasing `stack_op_lock` and
/// process teardown (M1.2-R1). Must be called while holding `stack_op_lock`.
pub(crate) fn ensure_not_shutting_down(
    allow_exit: &AtomicBool,
    action: &str,
) -> Result<(), ApiError> {
    if allow_exit.load(Ordering::SeqCst) {
        return Err(ApiError::new(
            ErrorCode::Cancelled,
            format!("Cannot {action}: LocalDev Studio shutdown has already been authorized."),
        ));
    }
    Ok(())
}

#[tauri::command]
pub async fn process_start(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "start process")?;
    state
        .process_manager
        .start(&process_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn process_stop(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    state
        .process_manager
        .stop(&process_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn process_restart(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "restart process")?;
    state
        .process_manager
        .restart(&process_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn process_clear_output(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<(), ApiError> {
    state
        .process_manager
        .clear_output(&process_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub fn system_open_official_url(app: tauri::AppHandle, url: String) -> Result<(), ApiError> {
    if !ALLOWED_EXTERNAL_URLS.contains(&url.as_str()) {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Blocked attempt to open a non-allowlisted external URL.",
        ));
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| {
        ApiError::new(ErrorCode::IoError, "Failed to open external browser.")
            .with_detail(e.to_string())
    })
}

pub(crate) type MysqlStackTarget = (
    String,
    localdev_mysql::MysqlBuildInfo,
    PathBuf,
    String,
    u16,
    u64,
);
pub(crate) type ApacheStackTarget = (ApacheBuildInfo, String, u16);

/// Shared MySQL instance selector used by both `resolve_stack_targets` and `stack_get_status`
/// so status and start/stop always agree (HIGH-21).
pub(crate) fn select_active_mysql_row(
    rows: Vec<localdev_core::MysqlInstanceDbRow>,
    preferred_id: Option<&str>,
) -> Option<localdev_core::MysqlInstanceDbRow> {
    let is_init = |r: &localdev_core::MysqlInstanceDbRow| {
        r.initialized_at.is_some() || is_instance_initialized(PathBuf::from(&r.data_dir).as_path())
    };
    if let Some(pref) = preferred_id.filter(|s| !s.trim().is_empty())
        && let Some(matched) = rows.iter().find(|r| r.id == pref && is_init(r))
    {
        return Some(matched.clone());
    }
    rows.into_iter().find(is_init)
}

pub(crate) fn resolve_stack_targets(
    paths: &StoragePaths,
    db: &MetadataDb,
) -> (Option<MysqlStackTarget>, Option<ApacheStackTarget>) {
    let settings = db.get_settings().unwrap_or_default();
    let mysql_target = db.list_mysql_instances().ok().and_then(|rows| {
        let chosen = select_active_mysql_row(rows, settings.active_mysql_instance_id.as_deref())?;
        let (_, info) = resolve_mysql_instance_and_info(paths, db, &chosen.id).ok()?;
        Some((
            chosen.id,
            info,
            PathBuf::from(chosen.data_dir),
            chosen.bind_address,
            chosen.port,
            settings.graceful_mysql_timeout_secs,
        ))
    });
    let apache_target = resolve_active_apache_info(paths, db)
        .ok()
        .map(|(s, info)| (info, s.bind_address, s.apache_port));
    (mysql_target, apache_target)
}

#[tauri::command]
pub async fn stack_get_status(state: State<'_, AppState>) -> Result<StackStatus, ApiError> {
    // Strictly read-only (HIGH-20): do NOT run active MySQL TCP/TLS recovery probes or SQLite writes
    // on UI refreshes. Explicit crash recovery runs only via `stack_recover_processes`.
    let (settings, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, db_path)
    };
    let preferred_mysql = settings.active_mysql_instance_id.clone();
    let mysql_pair = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).ok()?;
        let rows = db.list_mysql_instances().ok()?;
        let row = select_active_mysql_row(rows, preferred_mysql.as_deref())?;
        Some((row.id, row.port))
    })
    .await
    .unwrap_or(None);

    let mut status = build_stack_status(
        &state.process_manager,
        mysql_pair,
        Some(settings.apache_port),
        Vec::new(),
    )
    .await;
    status.mysql_auto_port_from = settings.mysql_auto_port_from;
    status.apache_auto_port_from = settings.apache_auto_port_from;
    status.nginx_port = Some(settings.nginx_port);
    status.nginx_auto_port_from = settings.nginx_auto_port_from;
    Ok(status)
}

#[tauri::command]
pub async fn stack_recover_processes(
    state: State<'_, AppState>,
) -> Result<Vec<RecoveryOutcome>, ApiError> {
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
    recover_persisted_services(&paths, &db_path, &redactor)
        .await
        .map_err(|e| ApiError::new(ErrorCode::InternalError, e))
}

#[tauri::command]
pub async fn stack_start_all(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<StackOperationReport, ApiError> {
    let _guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "start stack")?;
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let paths_c = paths.clone();
    let db_p = db_path.clone();
    let (mysql_target, apache_target) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_p).map_err(ApiError::from)?;
        let (mut mysql_t, mut apache_t) = resolve_stack_targets(&paths_c, &db);
        if let Some((ref id, _, _, _, _, _)) = mysql_t
            && let Ok((row, info, _)) =
                crate::commands::mysql::ensure_mysql_port_conflict_free(&paths_c, &db, id)
        {
            mysql_t = Some((
                row.id,
                info,
                PathBuf::from(row.data_dir),
                row.bind_address,
                row.port,
                db.get_settings()
                    .map(|s| s.graceful_mysql_timeout_secs)
                    .unwrap_or(60),
            ));
        }
        if let Some((ref info, _, _)) = apache_t
            && let Ok((updated_settings, _)) =
                crate::commands::apache::ensure_apache_port_conflict_free(&paths_c, &db, info)
        {
            apache_t = Some((
                info.clone(),
                updated_settings.bind_address,
                updated_settings.apache_port,
            ));
        }
        Ok::<_, ApiError>((mysql_t, apache_t))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let report = execute_stack_start_all(
        &state.process_manager,
        &paths,
        &db_path,
        &redactor,
        mysql_target,
        apache_target,
    )
    .await;
    crate::tray::refresh_system_tray(app);
    Ok(report)
}

pub(crate) async fn stack_stop_all_locked(
    state: &AppState,
) -> Result<StackOperationReport, ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let paths_c = paths.clone();
    let db_p = db_path.clone();
    let (mysql_target, apache_target) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_p).map_err(ApiError::from)?;
        Ok::<_, ApiError>(resolve_stack_targets(&paths_c, &db))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let mysql_stop_target =
        mysql_target.map(|(id, info, _, bind, port, timeout)| (id, info, bind, port, timeout));
    let apache_port = apache_target.map(|(_, _, p)| p);
    Ok(execute_stack_stop_all(
        &state.process_manager,
        &paths,
        &db_path,
        &redactor,
        mysql_stop_target,
        apache_port,
    )
    .await)
}

#[tauri::command]
pub async fn stack_stop_all(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<StackOperationReport, ApiError> {
    let _guard = state.stack_op_lock.lock().await;
    let res = stack_stop_all_locked(&state).await;
    crate::tray::refresh_system_tray(app);
    res
}

/// Evaluates stop-all quit eligibility while holding `stack_op_lock` continuously from stop
/// execution through `allow_exit` authorization so no service can start in between (M1.1-R3).
/// Returns `(report, should_exit)` and always drops `_guard` before the caller invokes `app.exit`.
pub(crate) async fn execute_quit_stop_all_with_guard<F, Fut>(
    stack_op_lock: &tokio::sync::Mutex<()>,
    process_manager: &ProcessManager,
    allow_exit: &AtomicBool,
    stop_all_fn: F,
) -> Result<(StackOperationReport, bool), ApiError>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<StackOperationReport, ApiError>>,
{
    let _guard = stack_op_lock.lock().await;
    let report = stop_all_fn().await?;
    if !report.succeeded {
        return Ok((report, false));
    }
    // Refuse to exit silently if any other managed service (e.g. a second MySQL instance)
    // is still active (HIGH-21 / M1.1-R3).
    let still_active = active_managed_services(process_manager).await;
    if !still_active.is_empty() {
        return Ok((
            StackOperationReport {
                operation: "stop_all".into(),
                succeeded: false,
                partial_failure: true,
                steps: report.steps,
                message: format!(
                    "Primary stack stopped, but other managed service(s) are still running: {}. Stop them before quitting.",
                    still_active.join(", ")
                ),
            },
            false,
        ));
    }
    allow_exit.store(true, Ordering::SeqCst);
    Ok((report, true))
}

#[tauri::command]
pub async fn app_quit_with_mode(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    mode: String,
) -> Result<Option<StackOperationReport>, ApiError> {
    match mode.as_str() {
        "stop_all" => {
            let (report, should_exit) = execute_quit_stop_all_with_guard(
                &state.stack_op_lock,
                &state.process_manager,
                &state.allow_exit,
                || stack_stop_all_locked(&state),
            )
            .await?;
            // `stack_op_lock` is already dropped before invoking `app.exit(0)`.
            if should_exit {
                app.exit(0);
            }
            Ok(Some(report))
        }
        "leave_running" => {
            // Persisted identities remain in SQLite for safe verification on next launch.
            state.allow_exit.store(true, Ordering::SeqCst);
            app.exit(0);
            Ok(None)
        }
        _ => Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Invalid quit mode. Expected 'stop_all' or 'leave_running'.",
        )),
    }
}
