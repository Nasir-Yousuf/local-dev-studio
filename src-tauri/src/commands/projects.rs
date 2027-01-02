use std::path::{Path, PathBuf};

use localdev_apache::*;
use localdev_core::*;
use localdev_domains::*;
use localdev_laravel::*;
use tauri::{Emitter, State};
use tauri_plugin_opener::OpenerExt;
use tokio_util::sync::CancellationToken;

use crate::commands::apache::resolve_active_apache_info;
use crate::commands::runtime::try_wire_ca_into_php;
use crate::commands::settings::ensure_not_shutting_down;
use crate::dev_server::{
    ProjectServerStatus, get_project_dev_server_status, list_all_project_dev_servers,
    start_project_dev_server, stop_project_dev_server, validate_local_browser_url,
};
use crate::domains_ipc::*;
use crate::projects_ipc::*;
use crate::{AppState, current_paths};

#[tauri::command]
pub async fn project_list(state: State<'_, AppState>) -> Result<Vec<ProjectSummaryView>, ApiError> {
    let (db_path, effective_web_port) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let port = if settings.default_apache_runtime_id.is_none()
            && settings.default_nginx_runtime_id.is_some()
        {
            settings.nginx_port
        } else {
            settings.apache_port
        };
        (paths.metadata_db_path(), port)
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let raw_hosts = system_hosts_path()
            .ok()
            .and_then(|p| read_live_hosts_bytes(&p).ok());
        list_project_summaries_impl(&db, effective_web_port, raw_hosts.as_deref())
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub async fn project_discover(
    state: State<'_, AppState>,
    path: String,
) -> Result<ProjectDiscoveryReport, ApiError> {
    let paths = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths
    };
    tokio::task::spawn_blocking(move || discover_project_impl(&paths, &path))
        .await
        .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub async fn project_register(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    request: ProjectRegisterRequest,
) -> Result<ProjectDbRow, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    let row = tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        register_project_impl(&paths, &mut db, request)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    crate::commands::nginx::sync_nginx_if_running(&state).await;
    crate::tray::refresh_system_tray(app);
    Ok(row)
}

#[tauri::command]
pub async fn project_get_detail(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectDetailView, ApiError> {
    let (paths, db_path, effective_web_port) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let port = if settings.default_apache_runtime_id.is_none()
            && settings.default_nginx_runtime_id.is_some()
        {
            settings.nginx_port
        } else {
            settings.apache_port
        };
        (paths.clone(), paths.metadata_db_path(), port)
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let apache_info = resolve_active_apache_info(&paths, &db)
            .ok()
            .map(|(_, info)| info);
        let raw_hosts = system_hosts_path()
            .ok()
            .and_then(|p| read_live_hosts_bytes(&p).ok());
        project_detail_impl(
            &paths,
            &db,
            &project_id,
            apache_info.as_ref(),
            effective_web_port,
            raw_hosts.as_deref(),
        )
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

pub const PROJECT_CREATE_PROGRESS_EVENT: &str = "localdev://project-create-progress";

#[derive(Debug, Clone, serde::Serialize)]
pub struct ProjectCreateProgressEvent {
    pub project_name: String,
    pub step: usize,
    pub total: usize,
    /// `"running"` | `"done"` | `"failed"`
    pub stage: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

fn emit_project_create_progress(
    app: &tauri::AppHandle,
    project_name: &str,
    step: usize,
    stage: &str,
    message: &str,
    detail: Option<String>,
) {
    let _ = app.emit(
        PROJECT_CREATE_PROGRESS_EVENT,
        ProjectCreateProgressEvent {
            project_name: project_name.to_string(),
            step,
            total: 4,
            stage: stage.to_string(),
            message: message.to_string(),
            detail,
        },
    );
}

fn resolve_project_php_and_composer_paths(
    paths: &StoragePaths,
    db: &MetadataDb,
    php_runtime_id: Option<&str>,
    composer_runtime_id: Option<&str>,
) -> (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>) {
    let resolved_php_id = match php_runtime_id {
        Some(id) if !id.trim().is_empty() => Some(id.to_string()),
        _ => db
            .get_settings()
            .ok()
            .and_then(|s| s.default_php_runtime_id),
    };
    let php = resolved_php_id
        .as_deref()
        .and_then(|id| localdev_php::resolve_and_verify_cli_php(paths, db, id).ok());
    let php_exe = php.as_ref().map(|p| PathBuf::from(&p.php_exe));
    let php_ini = php
        .as_ref()
        .and_then(|p| p.php_ini.as_deref())
        .map(PathBuf::from);
    let comp_id = match composer_runtime_id {
        Some(id) if !id.trim().is_empty() => Some(id.to_string()),
        _ => db
            .get_settings()
            .ok()
            .and_then(|s| s.default_composer_runtime_id),
    };
    let composer_dir = comp_id
        .as_deref()
        .and_then(|cid| db.get_runtime(cid).ok().flatten())
        .map(|r| PathBuf::from(r.install_path));
    (php_exe, php_ini, composer_dir)
}

#[tauri::command]
pub async fn project_create(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    request: CreateLaravelProjectRequest,
    task_id: Option<String>,
) -> Result<CreateLaravelProjectResult, ApiError> {
    let project_name = request.name.clone();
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
    let (snap, cancel, mut guard) = state
        .task_registry
        .start_task(
            task_id.as_deref(),
            "project-create",
            None,
            &format!("Create Laravel project '{}'", request.name),
            None,
        )
        .await?;

    emit_project_create_progress(
        &app,
        &project_name,
        1,
        "running",
        "Preparing PHP & Composer environment",
        None,
    );
    // Ensure required PHP extensions & CA bundle are enabled before Composer runs.
    let pre_paths = paths.clone();
    let pre_db = db_path.clone();
    let pre_php = request.php_runtime_id.clone();
    let _ = tokio::task::spawn_blocking(move || {
        if let Ok(db) = MetadataDb::open(&pre_db) {
            let _ = crate::bundled::ensure_default_laravel_extensions(&pre_paths, &db, &pre_php);
            let _ = try_wire_ca_into_php(&pre_paths, &db, &pre_php);
        }
    })
    .await;

    emit_project_create_progress(
        &app,
        &project_name,
        2,
        "running",
        "Creating Laravel project via Composer",
        Some("Downloading packages — may take 30–60s".into()),
    );
    let timeout = std::time::Duration::from_secs(600);
    let res = create_laravel_project(&paths, &db_path, &request, timeout, &redactor, &cancel).await;
    match res {
        Ok(ok) => {
            emit_project_create_progress(
                &app,
                &project_name,
                3,
                "running",
                "Configuring VS Code PHP isolation, .env, & database",
                None,
            );
            // Sync DB_PORT automatically when active managed MySQL runs on an auto-shifted port,
            // and write isolated .vscode/settings.json for VS Code / Cursor / Antigravity.
            let sync_paths = paths.clone();
            let sync_db = db_path.clone();
            let proj_id_sync = ok.project.id.clone();
            let proj_root_sync = PathBuf::from(&ok.project.root_path);
            let php_rt_sync = ok.project.php_runtime_id.clone();
            let comp_rt_sync = ok.project.composer_runtime_id.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let Ok(db) = MetadataDb::open(&sync_db) else {
                    return;
                };
                let Ok(settings) = db.get_settings() else {
                    return;
                };
                let mysql_port = settings
                    .active_mysql_instance_id
                    .as_deref()
                    .and_then(|id| db.get_mysql_instance(id).ok().flatten())
                    .map(|r| r.port)
                    .unwrap_or(settings.mysql_port);
                if mysql_port != 3306 && proj_root_sync.join(".env").is_file() {
                    let edits = vec![EnvEdit {
                        key: "DB_PORT".into(),
                        value: mysql_port.to_string(),
                        remove: false,
                    }];
                    if let Ok(prev) = preview_env_updates(&proj_root_sync, &edits) {
                        let _ = apply_env_updates(
                            &sync_paths,
                            &proj_id_sync,
                            &proj_root_sync,
                            &prev.current_sha256,
                            &edits,
                            true,
                        );
                    }
                }
                let (php_exe, php_ini, comp_dir) = resolve_project_php_and_composer_paths(
                    &sync_paths,
                    &db,
                    php_rt_sync.as_deref(),
                    comp_rt_sync.as_deref(),
                );
                if let Some(ref exe) = php_exe
                    && let Err(err) = crate::editors::ensure_vscode_project_php_settings(
                        &proj_root_sync,
                        exe,
                        php_ini.as_deref(),
                        comp_dir.as_deref(),
                    )
                {
                    tracing::warn!(
                        project = %proj_id_sync,
                        error = %err.message,
                        "Failed to configure .vscode/settings.json for new project"
                    );
                }
            })
            .await;

            emit_project_create_progress(
                &app,
                &project_name,
                4,
                "running",
                "Registering Nginx .test site & starting local server",
                None,
            );
            crate::commands::nginx::sync_nginx_if_running(&state).await;
            state
                .task_registry
                .finish_task(&snap.id, TaskStatus::Succeeded, None, Some(&mut guard))
                .await;
            emit_project_create_progress(&app, &project_name, 4, "done", "Project ready", None);
            crate::tray::refresh_system_tray(app);
            Ok(ok)
        }
        Err(err) => {
            let status = if cancel.is_cancelled() {
                TaskStatus::Cancelled
            } else {
                TaskStatus::Failed
            };
            let api_err = ApiError::from(err);
            emit_project_create_progress(
                &app,
                &project_name,
                2,
                "failed",
                &api_err.message,
                api_err.detail.clone(),
            );
            state
                .task_registry
                .finish_task(&snap.id, status, Some(&api_err.message), Some(&mut guard))
                .await;
            Err(api_err)
        }
    }
}

#[tauri::command]
pub async fn project_rename(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    name: String,
) -> Result<ProjectDbRow, ApiError> {
    let proj_lock = state.task_registry.project_lock(&project_id).await;
    let _proj_guard = proj_lock.lock().await;
    let db_path = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths.metadata_db_path()
    };
    let row = tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        db.update_project(
            &project_id,
            &ProjectUpdate {
                name: Some(name),
                ..Default::default()
            },
        )
        .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    crate::tray::refresh_system_tray(app);
    Ok(row)
}

#[tauri::command]
pub async fn project_update_runtimes(
    state: State<'_, AppState>,
    project_id: String,
    php_runtime_id: Option<String>,
    composer_runtime_id: Option<String>,
) -> Result<ProjectDbRow, ApiError> {
    let proj_lock = state.task_registry.project_lock(&project_id).await;
    let _proj_guard = proj_lock.lock().await;
    let db_path = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths.metadata_db_path()
    };
    tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        db.update_project(
            &project_id,
            &ProjectUpdate {
                php_runtime_id: Some(php_runtime_id.filter(|s| !s.trim().is_empty())),
                composer_runtime_id: Some(composer_runtime_id.filter(|s| !s.trim().is_empty())),
                ..Default::default()
            },
        )
        .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub async fn project_sync_vhost(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    request: ProjectSyncVhostRequest,
) -> Result<VirtualHostApplyResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let proj_lock = state.task_registry.project_lock(&request.project_id).await;
    let _proj_guard = proj_lock.lock().await;
    let (paths, db_path, apache_port) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        (
            paths.clone(),
            paths.metadata_db_path(),
            settings.apache_port,
        )
    };
    let res = tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let (_, apache_info) = resolve_active_apache_info(&paths, &db)?;
        sync_project_vhost_impl(&paths, &mut db, &apache_info, apache_port, request)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    crate::tray::refresh_system_tray(app);
    Ok(res)
}

#[tauri::command]
pub async fn project_set_enabled(
    state: State<'_, AppState>,
    project_id: String,
    enabled: bool,
) -> Result<VirtualHostApplyResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let proj_lock = state.task_registry.project_lock(&project_id).await;
    let _proj_guard = proj_lock.lock().await;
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
        let (_, apache_info) = resolve_active_apache_info(&paths, &db)?;
        set_project_vhost_enabled_impl(&paths, &db, &apache_info, &project_id, enabled)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub async fn project_check_health(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectHealthCheckResult, ApiError> {
    let (paths, db_path, apache_port) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        (
            paths.clone(),
            paths.metadata_db_path(),
            settings.apache_port,
        )
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let apache_info = resolve_active_apache_info(&paths, &db)
            .ok()
            .map(|(_, info)| info);
        check_project_health_impl(&paths, &db, &project_id, apache_info.as_ref(), apache_port)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub async fn project_unregister(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    request: ProjectUnregisterRequest,
) -> Result<ProjectUnregisterResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let proj_lock = state.task_registry.project_lock(&request.project_id).await;
    let _proj_guard = proj_lock.lock().await;
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    let res = tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let apache_info = resolve_active_apache_info(&paths, &db)
            .ok()
            .map(|(_, info)| info);
        unregister_project_impl(&paths, &mut db, apache_info.as_ref(), request)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    crate::tray::refresh_system_tray(app);
    Ok(res)
}

#[tauri::command]
pub async fn project_artisan_preview_key_generate(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<EnvDiffPreview, ApiError> {
    let root = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        resolve_validated_project_folder(&db, &project_id)?
    };
    preview_key_generate_env_diff(&root).map_err(ApiError::from)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseSnapshotResult {
    pub kind: String, // "sqlite" | "mysql"
    pub backup_path: String,
    pub size_bytes: u64,
    pub backup_id: Option<String>,
}

async fn create_project_database_snapshot(
    paths: &StoragePaths,
    db_path: &Path,
    redactor: &localdev_core::SecretRedactor,
    project_id: &str,
) -> Result<DatabaseSnapshotResult, ApiError> {
    let db_p = db_path.to_path_buf();
    let paths_c = paths.clone();
    let pid = project_id.to_string();
    let (row, mysql_info) = tokio::task::spawn_blocking(move || -> Result<_, ApiError> {
        let db = MetadataDb::open(&db_p).map_err(ApiError::from)?;
        let row = db
            .get_project(&pid)
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::new(ErrorCode::NotFound, format!("Project '{pid}' not found."))
            })?;
        let mysql_info = if let Some(ref inst_id) = row.mysql_instance_id {
            crate::commands::mysql::resolve_mysql_instance_and_info(&paths_c, &db, inst_id).ok()
        } else {
            None
        };
        Ok((row, mysql_info))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let project_root = PathBuf::from(&row.root_path);
    let sqlite_file = project_root.join(localdev_laravel::SQLITE_RELATIVE_PATH);
    let env_raw = std::fs::read_to_string(project_root.join(".env")).unwrap_or_default();
    let is_sqlite = env_raw
        .lines()
        .any(|l| l.trim().eq_ignore_ascii_case("DB_CONNECTION=sqlite"))
        || (mysql_info.is_none() && sqlite_file.is_file());

    if is_sqlite {
        if !sqlite_file.is_file() {
            return Err(ApiError::new(
                ErrorCode::NotFound,
                "SQLite database file not found for pre-migration snapshot.",
            ));
        }
        let backup_dir = paths.backups_dir().join("sqlite");
        std::fs::create_dir_all(&backup_dir).map_err(|e| {
            ApiError::new(
                ErrorCode::IoError,
                "Failed to create SQLite backups folder.",
            )
            .with_detail(e.to_string())
        })?;
        let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S");
        let dest = backup_dir.join(format!("{}-{ts}.sqlite", row.id));
        let bytes = std::fs::read(&sqlite_file).map_err(|e| {
            ApiError::new(
                ErrorCode::IoError,
                "Failed to read SQLite database for snapshot.",
            )
            .with_detail(e.to_string())
        })?;
        let tmp = backup_dir.join(format!(".{}-{ts}.tmp", row.id));
        let res = (|| -> std::io::Result<u64> {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, &dest)?;
            Ok(bytes.len() as u64)
        })();
        let size_bytes = res.map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            ApiError::new(ErrorCode::IoError, "Failed to write SQLite snapshot.")
                .with_detail(e.to_string())
        })?;
        return Ok(DatabaseSnapshotResult {
            kind: "sqlite".into(),
            backup_path: dest.display().to_string(),
            size_bytes,
            backup_id: None,
        });
    }

    if let (Some((inst, info)), Some(db_name)) = (mysql_info, row.db_name.as_deref()) {
        let cancel = CancellationToken::new();
        let rec = localdev_mysql::create_mysql_backup(
            paths,
            db_path,
            redactor,
            localdev_mysql::MysqlBackupParams {
                info: &info,
                instance_id: &inst.id,
                bind_address: &inst.bind_address,
                port: inst.port,
                database_name: Some(db_name),
                notes: Some("Pre-migration auto-snapshot"),
                explicit_password: None,
            },
            &cancel,
        )
        .await
        .map_err(ApiError::from)?;
        return Ok(DatabaseSnapshotResult {
            kind: "mysql".into(),
            backup_path: rec.file_path,
            size_bytes: rec.size_bytes,
            backup_id: Some(rec.id),
        });
    }

    Err(ApiError::new(
        ErrorCode::PrerequisiteMissing,
        "No linked SQLite file or MySQL database found to snapshot.",
    ))
}

#[tauri::command]
pub async fn project_artisan_run(
    state: State<'_, AppState>,
    project_id: String,
    action: ArtisanAction,
    task_id: Option<String>,
    snapshot_before_run: Option<bool>,
) -> Result<ArtisanExecutionResult, ApiError> {
    let proj_lock = state.task_registry.project_lock(&project_id).await;
    let _held = proj_lock.lock().await;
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
    let should_snapshot = snapshot_before_run.unwrap_or_else(|| action.is_destructive_db_action());
    let mut snapshot_note: Option<String> = None;
    if should_snapshot && action.is_destructive_db_action() {
        let snap =
            create_project_database_snapshot(&paths, &db_path, &redactor, &project_id).await?;
        snapshot_note = Some(format!(
            "[snapshot] Saved pre-migration {} backup ({} bytes): {}",
            snap.kind, snap.size_bytes, snap.backup_path
        ));
    }
    let project_id_for_lookup = project_id.clone();
    let paths_for_lookup = paths.clone();
    let (root_path, php_exe, php_ini) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let row = db
            .get_project(&project_id_for_lookup)
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("Project '{project_id_for_lookup}' not found."),
                )
            })?;
        let php_id = row.php_runtime_id.as_deref().ok_or_else(|| {
            ApiError::new(
                ErrorCode::PrerequisiteMissing,
                "Assign a managed PHP runtime to this project before running Artisan.",
            )
        })?;
        let php = localdev_php::resolve_and_verify_cli_php(&paths_for_lookup, &db, php_id)
            .map_err(ApiError::from)?;
        Ok::<_, ApiError>((row.root_path, php.php_exe, php.php_ini))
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
    let (snap, cancel, mut guard) = state
        .task_registry
        .start_task(
            task_id.as_deref(),
            "artisan",
            None,
            &format!("Artisan {}", action.label()),
            None,
        )
        .await?;
    let timeout = std::time::Duration::from_secs(120);
    let res = run_artisan_action(
        &PathBuf::from(php_exe),
        php_ini.as_deref().map(std::path::Path::new),
        std::path::Path::new(&root_path),
        Some(paths.data_root()),
        &action,
        timeout,
        &redactor,
        &cancel,
    )
    .await;
    match res {
        Ok(mut ok) => {
            if let Some(note) = snapshot_note {
                ok.stdout_lines.insert(0, note);
            }
            let status = if ok.succeeded {
                TaskStatus::Succeeded
            } else {
                TaskStatus::Failed
            };
            let err_msg = (!ok.succeeded).then(|| {
                ok.stderr_lines
                    .last()
                    .cloned()
                    .unwrap_or_else(|| format!("Artisan exited with {:?}", ok.exit_code))
            });
            state
                .task_registry
                .finish_task(&snap.id, status, err_msg.as_deref(), Some(&mut guard))
                .await;
            Ok(ok)
        }
        Err(err) => {
            let status = if cancel.is_cancelled() {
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
pub fn project_list_logs(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Vec<LaravelLogFile>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    list_laravel_logs(&root).map_err(ApiError::from)
}

#[tauri::command]
pub fn project_read_logs(
    state: State<'_, AppState>,
    project_id: String,
    filename: String,
    max_lines: Option<usize>,
    offset_from_end: Option<usize>,
) -> Result<LaravelLogTailResult, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    read_laravel_log_tail(
        &root,
        &filename,
        max_lines.unwrap_or(200),
        offset_from_end.unwrap_or(0),
        &state.redactor,
    )
    .map_err(ApiError::from)
}

#[tauri::command]
pub fn project_env_read(
    state: State<'_, AppState>,
    project_id: String,
    reveal_keys: Option<Vec<String>>,
) -> Result<EnvView, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    read_env_view(&root, &reveal_keys.unwrap_or_default()).map_err(ApiError::from)
}

#[tauri::command]
pub fn project_env_preview_update(
    state: State<'_, AppState>,
    project_id: String,
    edits: Vec<EnvEdit>,
) -> Result<EnvDiffPreview, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    preview_env_updates(&root, &edits).map_err(ApiError::from)
}

#[tauri::command]
pub async fn project_env_apply_update(
    state: State<'_, AppState>,
    request: ProjectEnvApplyRequest,
) -> Result<EnvApplyResult, ApiError> {
    let proj_lock = state.task_registry.project_lock(&request.project_id).await;
    let _proj_guard = proj_lock.lock().await;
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
        let root = resolve_validated_project_folder(&db, &request.project_id)?;
        apply_env_updates(
            &paths,
            &request.project_id,
            &root,
            &request.expected_sha256,
            &request.edits,
            request.confirmed,
        )
        .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub fn project_provision_db_preview(
    state: State<'_, AppState>,
    project_id: String,
    mysql_instance_id: String,
    db_name: String,
    db_user: String,
    db_host: String,
) -> Result<DbProvisionPreview, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    let inst = db
        .get_mysql_instance(&mysql_instance_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("MySQL instance '{mysql_instance_id}' not found."),
            )
        })?;
    preview_project_db_provisioning(
        &project_id,
        &root,
        &mysql_instance_id,
        &db_name,
        &db_user,
        &db_host,
        inst.port,
    )
    .map_err(ApiError::from)
}

#[tauri::command]
pub async fn project_provision_db_apply(
    state: State<'_, AppState>,
    request: ProjectDbProvisionRequest,
) -> Result<DbProvisionResult, ApiError> {
    // Acquire `stack_op_lock` BEFORE `project_lock` to preserve strict lock order:
    // stack_op_lock -> project_lock -> brief db.lock() (M1.1-R4).
    let _op_guard = state.stack_op_lock.lock().await;
    let proj_lock = state.task_registry.project_lock(&request.project_id).await;
    let _held = proj_lock.lock().await;
    let (paths, db_path, root, inst, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let root = resolve_validated_project_folder(&db, &request.project_id)?;
        let inst = db
            .get_mysql_instance(&request.mysql_instance_id)
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("MySQL instance '{}' not found.", request.mysql_instance_id),
                )
            })?;
        (
            paths.clone(),
            paths.metadata_db_path(),
            root,
            inst,
            state.redactor.clone(),
        )
    };
    provision_project_mysql_db(
        ProvisionMysqlParams {
            paths: &paths,
            db_path: &db_path,
            project_id: &request.project_id,
            project_root: &root,
            mysql_instance_id: &inst.id,
            mysql_bind: &inst.bind_address,
            mysql_port: inst.port,
            mysql_data_dir: std::path::Path::new(&inst.data_dir),
            mysql_root_password_override: None,
            db_name: &request.db_name,
            db_user: &request.db_user,
            db_host: &request.db_host,
            update_env: request.update_env,
            expected_env_sha256: request.expected_env_sha256.as_deref(),
            confirmed: request.confirmed,
            store_in_credential_manager: true,
        },
        &redactor,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
pub fn project_open_in_browser(app: tauri::AppHandle, url: String) -> Result<(), ApiError> {
    let safe_url = validate_local_browser_url(&url)?;
    app.opener().open_url(safe_url, None::<&str>).map_err(|e| {
        ApiError::new(
            ErrorCode::IoError,
            format!("Failed to open browser for local project URL: {e}"),
        )
    })
}

#[tauri::command]
pub async fn project_server_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectServerStatus, ApiError> {
    ensure_not_shutting_down(&state.allow_exit, "start project dev server")?;
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    let res = start_project_dev_server(
        &state.process_manager,
        &state.dev_server_registry,
        &paths,
        &db_path,
        &project_id,
    )
    .await;
    crate::tray::refresh_system_tray(app);
    res
}

#[tauri::command]
pub async fn project_server_stop(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectServerStatus, ApiError> {
    let res = stop_project_dev_server(
        &state.process_manager,
        &state.dev_server_registry,
        &project_id,
    )
    .await;
    crate::tray::refresh_system_tray(app);
    res
}

#[tauri::command]
pub async fn project_server_restart(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectServerStatus, ApiError> {
    let _ = stop_project_dev_server(
        &state.process_manager,
        &state.dev_server_registry,
        &project_id,
    )
    .await;
    project_server_start(app, state, project_id).await
}

#[tauri::command]
pub async fn project_server_status(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectServerStatus, ApiError> {
    Ok(get_project_dev_server_status(
        &state.process_manager,
        &state.dev_server_registry,
        &project_id,
    )
    .await)
}

#[tauri::command]
pub async fn project_list_servers(
    state: State<'_, AppState>,
) -> Result<Vec<ProjectServerStatus>, ApiError> {
    Ok(list_all_project_dev_servers(&state.process_manager, &state.dev_server_registry).await)
}

#[tauri::command]
pub async fn project_configure_sqlite(
    state: State<'_, AppState>,
    project_id: String,
    run_migrations: bool,
) -> Result<SqliteConfigureResult, ApiError> {
    let proj_lock = state.task_registry.project_lock(&project_id).await;
    let _held = proj_lock.lock().await;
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
    let (cfg_res, project_root, php_opt) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let row = db
            .get_project(&project_id)
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("Project '{project_id}' not found."),
                )
            })?;
        let root = PathBuf::from(&row.root_path);
        let cfg = configure_project_sqlite(&paths, &project_id, &root).map_err(ApiError::from)?;
        let php_ctx = if run_migrations {
            if let Some(ref pid) = row.php_runtime_id {
                let _ = crate::bundled::ensure_default_laravel_extensions(&paths, &db, pid);
                localdev_php::resolve_and_verify_cli_php(&paths, &db, pid).ok()
            } else {
                None
            }
        } else {
            None
        };
        Ok::<_, ApiError>((cfg, root, php_ctx))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    if run_migrations && let Some(php) = php_opt {
        let (_, paths_m) = {
            let db = state
                .db
                .lock()
                .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
            current_paths(&db)?
        };
        let _ = run_artisan_action(
            &PathBuf::from(php.php_exe),
            php.php_ini.as_deref().map(Path::new),
            &project_root,
            Some(paths_m.data_root()),
            &ArtisanAction::Migrate { confirmed: true },
            std::time::Duration::from_secs(90),
            &redactor,
            &CancellationToken::new(),
        )
        .await;
    }

    Ok(cfg_res)
}

#[tauri::command]
pub fn project_open_folder(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: String,
) -> Result<(), ApiError> {
    let root = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        resolve_validated_project_folder(&db, &project_id)?
    };
    app.opener()
        .open_path(root.display().to_string(), None::<&str>)
        .map_err(|e| {
            ApiError::new(ErrorCode::IoError, "Failed to open project folder.")
                .with_detail(e.to_string())
        })
}

#[tauri::command]
pub fn project_open_terminal(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<(), ApiError> {
    let (paths, db_path, root) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let root = resolve_validated_project_folder(&db, &project_id)?;
        (paths.clone(), paths.metadata_db_path(), root)
    };
    let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
    let row = db
        .get_project(&project_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Project '{project_id}' not found."),
            )
        })?;
    let php = row
        .php_runtime_id
        .as_deref()
        .and_then(|id| localdev_php::resolve_and_verify_cli_php(&paths, &db, id).ok());
    let composer_dir = row
        .composer_runtime_id
        .as_deref()
        .and_then(|cid| db.get_runtime(cid).ok().flatten())
        .map(|r| PathBuf::from(r.install_path));
    let plan = build_terminal_launch_plan(
        &root,
        php.as_ref().map(|p| std::path::Path::new(&p.php_exe)),
        php.as_ref()
            .and_then(|p| p.php_ini.as_deref())
            .map(std::path::Path::new),
        composer_dir.as_deref(),
    )?;
    spawn_project_terminal(&plan)
}

#[tauri::command]
pub async fn project_run_php_info(
    state: State<'_, AppState>,
    project_id: String,
    flag: crate::terminal_ipc::PhpInfoFlag,
) -> Result<ArtisanExecutionResult, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    let (root, php) = tokio::task::spawn_blocking(move || -> Result<_, ApiError> {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let root = resolve_validated_project_folder(&db, &project_id)?;
        let row = db
            .get_project(&project_id)
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("Project '{project_id}' not found."),
                )
            })?;
        let php_id = row
            .php_runtime_id
            .or_else(|| {
                db.get_settings()
                    .ok()
                    .and_then(|s| s.default_php_runtime_id)
            })
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::PrerequisiteMissing,
                    "No managed PHP runtime is assigned or set as default.",
                )
            })?;
        let php = localdev_php::resolve_and_verify_cli_php(&paths, &db, &php_id)
            .map_err(ApiError::from)?;
        Ok((root, php))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    crate::terminal_ipc::run_project_php_info(
        Path::new(&php.php_exe),
        php.php_ini.as_deref().map(Path::new),
        &root,
        flag,
        &state.redactor,
    )
    .await
}

#[tauri::command]
pub async fn project_terminal_artisan(
    state: State<'_, AppState>,
    project_id: String,
    args: Vec<String>,
) -> Result<ArtisanExecutionResult, ApiError> {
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
    let (php_exe, php_ini, project_root) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let row = db
            .get_project(&project_id)
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("Project '{project_id}' not found."),
                )
            })?;
        let php_id = row.php_runtime_id.as_deref().ok_or_else(|| {
            ApiError::new(
                ErrorCode::PrerequisiteMissing,
                "Assign a managed PHP runtime to this project first.",
            )
        })?;
        let php = localdev_php::resolve_and_verify_cli_php(&paths, &db, php_id)
            .map_err(ApiError::from)?;
        Ok::<_, ApiError>((
            PathBuf::from(php.php_exe),
            php.php_ini.map(PathBuf::from),
            PathBuf::from(row.root_path),
        ))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    crate::terminal_ipc::run_project_terminal_artisan(
        &php_exe,
        php_ini.as_deref(),
        &project_root,
        &args,
        &redactor,
    )
    .await
}

#[tauri::command]
pub async fn project_terminal_composer(
    state: State<'_, AppState>,
    project_id: String,
    args: Vec<String>,
) -> Result<ArtisanExecutionResult, ApiError> {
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
    let (ctx, cfg, project_root) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let row = db
            .get_project(&project_id)
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("Project '{project_id}' not found."),
                )
            })?;
        let ctx = localdev_composer::build_execution_context(
            &paths,
            &db,
            row.php_runtime_id.as_deref(),
            row.composer_runtime_id.as_deref(),
        )
        .map_err(ApiError::from)?;
        let cfg =
            localdev_composer::read_managed_composer_config(&paths).map_err(ApiError::from)?;
        Ok::<_, ApiError>((ctx, cfg, PathBuf::from(row.root_path)))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    crate::terminal_ipc::run_project_terminal_composer(&ctx, &cfg, &project_root, &args, &redactor)
        .await
}

#[tauri::command]
pub async fn project_get_server_logs(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<crate::terminal_ipc::ProjectServerLogsResult, ApiError> {
    Ok(crate::terminal_ipc::get_project_server_logs(&state.process_manager, &project_id).await)
}

pub(crate) fn resolve_active_mysql_port_and_php(
    state: &State<'_, AppState>,
) -> Result<(StoragePaths, PathBuf, u16), ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (settings, paths) = current_paths(&db)?;
    let mysql_port = settings
        .active_mysql_instance_id
        .as_deref()
        .and_then(|id| db.get_mysql_instance(id).ok().flatten())
        .map(|row| row.port)
        .unwrap_or(settings.mysql_port);
    Ok((paths.clone(), paths.metadata_db_path(), mysql_port))
}

#[tauri::command]
pub async fn phpmyadmin_get_status(
    state: State<'_, AppState>,
) -> Result<crate::phpmyadmin::PhpMyAdminStatus, ApiError> {
    let (paths, _db_path, mysql_port) = resolve_active_mysql_port_and_php(&state)?;
    Ok(
        crate::phpmyadmin::build_phpmyadmin_status(
            &paths,
            &state.process_manager,
            mysql_port,
            None,
        )
        .await,
    )
}

#[tauri::command]
pub async fn phpmyadmin_install(
    state: State<'_, AppState>,
    confirmed: bool,
) -> Result<crate::phpmyadmin::PhpMyAdminStatus, ApiError> {
    if !confirmed {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Explicit confirmation is required before downloading phpMyAdmin.",
        ));
    }
    let (paths, _db_path, mysql_port) = resolve_active_mysql_port_and_php(&state)?;
    let _ = crate::phpmyadmin::install_official_phpmyadmin(&paths, mysql_port).await?;
    Ok(
        crate::phpmyadmin::build_phpmyadmin_status(
            &paths,
            &state.process_manager,
            mysql_port,
            None,
        )
        .await,
    )
}

#[tauri::command]
pub async fn phpmyadmin_start(
    state: State<'_, AppState>,
) -> Result<crate::phpmyadmin::PhpMyAdminStatus, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "start phpMyAdmin")?;
    let (paths, db_path, mysql_port) = resolve_active_mysql_port_and_php(&state)?;
    let paths_c = paths.clone();
    let php = tokio::task::spawn_blocking(move || -> Result<_, ApiError> {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let php_id = db
            .get_settings()
            .map_err(ApiError::from)?
            .default_php_runtime_id
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::PrerequisiteMissing,
                    "Install and select a managed PHP runtime before starting phpMyAdmin.",
                )
            })?;
        let _ = crate::bundled::ensure_default_laravel_extensions(&paths_c, &db, &php_id);
        localdev_php::resolve_and_verify_cli_php(&paths_c, &db, &php_id).map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let port = crate::phpmyadmin::start_phpmyadmin_server(
        &state.process_manager,
        &paths,
        Path::new(&php.php_exe),
        php.php_ini.as_deref().map(Path::new),
        mysql_port,
        Some(crate::phpmyadmin::PHPMYADMIN_DEFAULT_PORT),
    )
    .await?;
    Ok(crate::phpmyadmin::build_phpmyadmin_status(
        &paths,
        &state.process_manager,
        mysql_port,
        Some(port),
    )
    .await)
}

#[tauri::command]
pub async fn phpmyadmin_stop(
    state: State<'_, AppState>,
) -> Result<crate::phpmyadmin::PhpMyAdminStatus, ApiError> {
    let (paths, _db_path, mysql_port) = resolve_active_mysql_port_and_php(&state)?;
    crate::phpmyadmin::stop_phpmyadmin_server(&state.process_manager).await?;
    Ok(
        crate::phpmyadmin::build_phpmyadmin_status(
            &paths,
            &state.process_manager,
            mysql_port,
            None,
        )
        .await,
    )
}

#[tauri::command]
pub async fn phpmyadmin_open_in_chrome(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<crate::phpmyadmin::PhpMyAdminStatus, ApiError> {
    let status = phpmyadmin_start(state).await?;
    if let Some(ref url) = status.url {
        let opened_chrome = crate::phpmyadmin::launch_url_in_chrome(url)?;
        if !opened_chrome {
            let safe_url = validate_local_browser_url(url)?;
            app.opener()
                .open_url(&safe_url, None::<&str>)
                .map_err(|e| {
                    ApiError::new(ErrorCode::IoError, "Failed to open phpMyAdmin in browser.")
                        .with_detail(e.to_string())
                })?;
        }
    }
    Ok(status)
}

#[tauri::command]
pub fn editor_list_installed() -> Vec<crate::editors::DetectedEditor> {
    crate::editors::detect_installed_editors()
}

#[tauri::command]
pub fn project_open_in_editor(
    state: State<'_, AppState>,
    project_id: String,
    editor_id: String,
) -> Result<(), ApiError> {
    let valid_id = crate::editors::validate_editor_id(&editor_id)?;
    let editors = crate::editors::detect_installed_editors();
    let editor = editors
        .into_iter()
        .find(|e| e.id == valid_id)
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::PrerequisiteMissing,
                format!("Editor '{valid_id}' is not installed on this machine."),
            )
        })?;
    let (root, php_exe, php_ini, comp_dir) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let root = resolve_validated_project_folder(&db, &project_id)?;
        let row = db.get_project(&project_id).ok().flatten();
        let (php_exe, php_ini, comp_dir) = resolve_project_php_and_composer_paths(
            &paths,
            &db,
            row.as_ref().and_then(|r| r.php_runtime_id.as_deref()),
            row.as_ref().and_then(|r| r.composer_runtime_id.as_deref()),
        );
        (root, php_exe, php_ini, comp_dir)
    };
    if matches!(valid_id, "vscode" | "cursor" | "antigravity") {
        if let Some(ref exe) = php_exe
            && let Err(err) = crate::editors::ensure_vscode_project_php_settings(
                &root,
                exe,
                php_ini.as_deref(),
                comp_dir.as_deref(),
            )
        {
            tracing::warn!(
                project = %project_id,
                editor = valid_id,
                error = %err.message,
                "Failed to update .vscode/settings.json before opening editor"
            );
        }
        return crate::editors::open_project_dir_with_editor_env(
            Path::new(&editor.executable_path),
            &root,
            php_exe.as_deref(),
            php_ini.as_deref(),
            comp_dir.as_deref(),
        );
    }
    crate::editors::open_project_dir_with_editor(Path::new(&editor.executable_path), &root)
}

#[tauri::command]
pub fn diagnostics_explain_error(text: String) -> crate::error_explainer::ErrorExplanation {
    crate::error_explainer::explain_error_text(&text)
}

#[tauri::command]
pub async fn project_snapshot_database(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<DatabaseSnapshotResult, ApiError> {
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
    create_project_database_snapshot(&paths, &db_path, &redactor, &project_id).await
}

#[tauri::command]
pub fn project_env_db_sync_status(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<crate::env_sync::EnvDbSyncStatus, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    crate::env_sync::get_project_env_db_sync_status(&db, &project_id)
}

#[tauri::command]
pub fn project_env_sync_preview(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<EnvDiffPreview, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    crate::env_sync::preview_project_env_sync(&db, &project_id)
}

#[tauri::command]
pub fn project_env_sync_apply(
    state: State<'_, AppState>,
    project_id: String,
    expected_sha256: String,
    confirmed: bool,
) -> Result<EnvApplyResult, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    crate::env_sync::apply_project_env_sync(&paths, &db, &project_id, &expected_sha256, confirmed)
}
