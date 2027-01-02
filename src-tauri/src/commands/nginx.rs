use std::path::Path;

use localdev_core::{ApiError, AppSettings, ErrorCode, MetadataDb, StoragePaths};
use localdev_nginx::{
    NGINX_PROCESS_ID, NginxBuildInfo, NginxInstallation, NginxLogResult, NginxSiteSpec,
    NginxValidationReport, discover_managed_nginx_installations, ensure_php_cgi_pool_running,
    managed_nginx_conf_path, nginx_fastcgi_params_path, read_nginx_log_tail, reload_managed_nginx,
    run_nginx_check, start_managed_nginx, stop_managed_nginx, stop_php_cgi_pools,
    write_managed_nginx_conf, write_nginx_site,
};
use localdev_php::discover_managed_php_installations;
use localdev_process::{ProcessState, ProcessSummary};
use tauri::State;

use crate::commands::settings::ensure_not_shutting_down;
use crate::{AppState, current_paths};

pub(crate) fn resolve_active_nginx_info(
    paths: &StoragePaths,
    db: &MetadataDb,
) -> Result<(AppSettings, NginxBuildInfo), ApiError> {
    let settings = db.get_settings().map_err(ApiError::from)?;
    let managed = discover_managed_nginx_installations(paths, db).map_err(ApiError::from)?;
    let chosen = settings
        .default_nginx_runtime_id
        .as_deref()
        .and_then(|id| managed.iter().find(|m| m.id == id))
        .or_else(|| managed.first())
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::PrerequisiteMissing,
                "No managed Nginx runtime is installed.",
            )
            .with_remediation(
                "Restart LocalDev Studio or click Retry Setup to unpack bundled Nginx.",
            )
        })?;
    Ok((settings, chosen.info.clone()))
}

fn project_slug(name: &str, fallback_id: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        fallback_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(48)
            .collect()
    } else {
        trimmed.chars().take(48).collect()
    }
}

/// Regenerates Nginx `sites/*.conf` for all registered projects, ensuring each project's
/// assigned PHP runtime has a running `php-cgi.exe` FastCGI pool.
pub(crate) async fn sync_all_nginx_sites(
    state: &AppState,
    paths: &StoragePaths,
    db_path: &Path,
    nginx_info: &NginxBuildInfo,
    nginx_port: u16,
) -> Result<usize, ApiError> {
    let db_p = db_path.to_path_buf();
    let paths_c = paths.clone();
    let (projects, phps, default_php_id) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_p).map_err(ApiError::from)?;
        let settings = db.get_settings().map_err(ApiError::from)?;
        let projects = db.list_projects().map_err(ApiError::from)?;
        let phps = discover_managed_php_installations(&paths_c, &db).unwrap_or_default();
        Ok::<_, ApiError>((projects, phps, settings.default_php_runtime_id))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    if phps.is_empty() {
        return Ok(0);
    }

    let fastcgi_params_path = nginx_fastcgi_params_path(nginx_info).display().to_string();
    let ssl_dir = crate::local_https::ssl_root_dir(paths);
    let mut written = 0usize;

    for proj in projects {
        let Some(ref raw_domain) = proj.domain else {
            continue;
        };
        let domain = raw_domain.trim().to_ascii_lowercase();
        if domain.is_empty() {
            continue;
        }
        let target_php_id = proj.php_runtime_id.as_deref().or(default_php_id.as_deref());
        let php = target_php_id
            .and_then(|id| phps.iter().find(|p| p.runtime_id.as_deref() == Some(id)))
            .or_else(|| phps.first());
        let Some(php) = php else {
            continue;
        };
        let php_id = php.runtime_id.as_deref().unwrap_or("default");
        let php_cgi_port = ensure_php_cgi_pool_running(&state.process_manager, php_id, php)
            .await
            .map_err(ApiError::from)?;

        let root_path = Path::new(&proj.root_path);
        let public_dir = root_path.join("public");
        let doc_root = if public_dir.is_dir() {
            public_dir
        } else {
            root_path.to_path_buf()
        };
        let cert = ssl_dir.join(format!("{domain}.crt"));
        let key = ssl_dir.join(format!("{domain}.key"));
        let (tls_cert_path, tls_key_path) = if cert.is_file() && key.is_file() {
            (
                Some(cert.display().to_string()),
                Some(key.display().to_string()),
            )
        } else {
            (None, None)
        };

        let spec = NginxSiteSpec {
            slug: project_slug(&proj.name, &proj.id),
            domain,
            project_root: root_path.display().to_string(),
            document_root: doc_root.display().to_string(),
            port: nginx_port,
            php_cgi_port,
            fastcgi_params_path: fastcgi_params_path.clone(),
            tls_cert_path,
            tls_key_path,
            https_port: Some(443),
        };
        if write_nginx_site(paths, &spec).is_ok() {
            written += 1;
        }
    }

    Ok(written)
}

/// Checks if Nginx is currently active, and if so regenerates site configs and reloads cleanly.
pub(crate) async fn sync_nginx_if_running(state: &AppState) {
    let is_running = state
        .process_manager
        .diagnostics(NGINX_PROCESS_ID)
        .await
        .ok()
        .is_some_and(|d| {
            matches!(
                d.summary.state,
                ProcessState::Running | ProcessState::Healthy | ProcessState::Starting
            )
        });
    if !is_running {
        return;
    }
    let Ok((paths, db_path, settings, info)) = ({
        let db = state.db.lock();
        match db {
            Ok(db) => current_paths(&db).and_then(|(s, p)| {
                let db_path = p.metadata_db_path();
                resolve_active_nginx_info(&p, &db).map(|(_, info)| (p, db_path, s, info))
            }),
            Err(_) => return,
        }
    }) else {
        return;
    };
    let _ = sync_all_nginx_sites(state, &paths, &db_path, &info, settings.nginx_port).await;
    if let Ok(conf_path) = write_managed_nginx_conf(&paths, &info, settings.nginx_port) {
        let _ = reload_managed_nginx(&paths, &info, &conf_path).await;
    }
}

#[tauri::command]
pub async fn nginx_list_installations(
    state: State<'_, AppState>,
) -> Result<Vec<NginxInstallation>, ApiError> {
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
        discover_managed_nginx_installations(&paths, &db).map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub async fn nginx_start(state: State<'_, AppState>) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (paths, db_path, mut settings, info) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        ensure_not_shutting_down(&state.allow_exit, "start Nginx")?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        let (_, info) = resolve_active_nginx_info(&paths, &db)?;
        (paths, db_path, settings, info)
    };

    // Auto-shift to next free loopback port if configured port is occupied by another service
    // (e.g. Laragon/XAMPP Apache on 80), unless our own Nginx already holds it.
    let nginx_active = state
        .process_manager
        .diagnostics(NGINX_PROCESS_ID)
        .await
        .ok()
        .is_some_and(|d| d.summary.state.is_active());
    if !nginx_active {
        let preferred = settings.nginx_port;
        let fallback_start = if preferred == 80 {
            8080
        } else {
            preferred.saturating_add(1)
        };
        if let Some((chosen, shifted_from)) =
            localdev_win::allocate_loopback_port(preferred, fallback_start, 50)
            && (chosen != settings.nginx_port || shifted_from != settings.nginx_auto_port_from)
        {
            settings.nginx_port = chosen;
            settings.nginx_auto_port_from = shifted_from;
            if let Ok(db) = state.db.lock() {
                let _ = db.save_settings(&settings);
            }
        }
    }

    let port = settings.nginx_port;
    if let Err(err) = sync_all_nginx_sites(&state, &paths, &db_path, &info, port).await {
        tracing::warn!(
            error = %err.message,
            detail = ?err.detail,
            "Failed to sync Nginx site configs before starting Nginx"
        );
    }
    let conf_path = write_managed_nginx_conf(&paths, &info, port).map_err(ApiError::from)?;
    let summary = start_managed_nginx(&state.process_manager, &paths, &info, &conf_path, port)
        .await
        .map_err(ApiError::from)?;
    Ok(summary)
}

#[tauri::command]
pub async fn nginx_stop(state: State<'_, AppState>) -> Result<(), ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    stop_managed_nginx(&state.process_manager)
        .await
        .map_err(ApiError::from)?;
    let _ = stop_php_cgi_pools(&state.process_manager).await;
    Ok(())
}

#[tauri::command]
pub async fn nginx_reload(state: State<'_, AppState>) -> Result<String, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (paths, db_path, settings, info) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        let (_, info) = resolve_active_nginx_info(&paths, &db)?;
        (paths, db_path, settings, info)
    };
    if let Err(err) =
        sync_all_nginx_sites(&state, &paths, &db_path, &info, settings.nginx_port).await
    {
        tracing::warn!(
            error = %err.message,
            detail = ?err.detail,
            "Failed to sync Nginx site configs before reloading Nginx"
        );
    }
    let conf_path =
        write_managed_nginx_conf(&paths, &info, settings.nginx_port).map_err(ApiError::from)?;
    reload_managed_nginx(&paths, &info, &conf_path)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
pub async fn nginx_validate_config(
    state: State<'_, AppState>,
) -> Result<NginxValidationReport, ApiError> {
    let (paths, settings, info) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let (_, info) = resolve_active_nginx_info(&paths, &db)?;
        (paths, settings, info)
    };
    tokio::task::spawn_blocking(move || {
        let conf_path = managed_nginx_conf_path(&paths);
        let conf_path = if conf_path.is_file() {
            conf_path
        } else {
            write_managed_nginx_conf(&paths, &info, settings.nginx_port).map_err(ApiError::from)?
        };
        let (valid, output) = run_nginx_check(
            Path::new(&info.nginx_exe),
            &paths.nginx_cache_dir(),
            &conf_path,
        )
        .map_err(ApiError::from)?;
        Ok(NginxValidationReport {
            valid,
            conf_path: conf_path.display().to_string(),
            output,
        })
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
pub async fn nginx_get_logs(
    state: State<'_, AppState>,
    log_kind: String,
    max_lines: Option<usize>,
) -> Result<NginxLogResult, ApiError> {
    let (paths, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths, state.redactor.clone())
    };
    tokio::task::spawn_blocking(move || {
        read_nginx_log_tail(&paths, &log_kind, max_lines.unwrap_or(200), &redactor)
            .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}
