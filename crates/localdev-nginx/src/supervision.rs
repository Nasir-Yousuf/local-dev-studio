use std::path::{Path, PathBuf};

use localdev_core::{MetadataDb, StoragePaths};
use localdev_php::PhpBuildInfo;
use localdev_process::{
    HealthCheckConfig, HealthCheckKind, ProcessManager, ProcessSpec, ProcessState, ProcessSummary,
    RestartPolicy, ShutdownStrategy,
};
use localdev_runtime::{RuntimeKind, list_registered_runtimes};

use crate::config::{
    ensure_nginx_runtime_dirs, format_nginx_path, format_nginx_prefix, run_nginx_check,
    run_nginx_signal, strip_verbatim_path,
};
use crate::error::NginxError;
use crate::model::{NginxBuildInfo, NginxState, PHP_FCGI_PORT_END, PHP_FCGI_PORT_START};

/// Canonical process supervisor registration ID for the active managed Nginx instance.
pub const NGINX_PROCESS_ID: &str = "nginx-server";

/// Sanitizes a runtime ID for safe use in process IDs.
pub fn sanitize_runtime_id(runtime_id: &str) -> String {
    let mut out: String = runtime_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    if out.is_empty() {
        out = "default".into();
    }
    out
}

pub fn php_cgi_process_id(runtime_id: &str) -> String {
    format!("php-cgi-{}", sanitize_runtime_id(runtime_id))
}

/// Maps `localdev-process`'s 9-state machine onto `NginxState`.
pub fn map_process_state(state: ProcessState) -> NginxState {
    match state {
        ProcessState::NotStarted => NginxState::Configured,
        ProcessState::Starting => NginxState::Starting,
        ProcessState::Running => NginxState::Running,
        ProcessState::Healthy => NginxState::Healthy,
        ProcessState::Degraded => NginxState::Degraded,
        ProcessState::Stopping => NginxState::Stopping,
        ProcessState::Stopped => NginxState::Stopped,
        ProcessState::Crashed => NginxState::Crashed,
        ProcessState::Failed => NginxState::Failed,
    }
}

/// Builds a validated `ProcessSpec` + HTTP health check for Windows Nginx.
///
/// On Windows, `nginx.exe -p <prefix> -c <conf>` runs directly under the Win32 Job Object
/// (`kill_on_job_close: true`) without Linux-only `-g "daemon off;"`.
pub fn build_nginx_process_spec(
    info: &NginxBuildInfo,
    prefix_dir: &Path,
    conf_path: &Path,
    port: u16,
) -> Result<(ProcessSpec, HealthCheckConfig), NginxError> {
    let nginx_exe = strip_verbatim_path(Path::new(&info.nginx_exe));
    let clean_prefix = format_nginx_prefix(prefix_dir)?;
    let clean_conf = format_nginx_path(conf_path)?;

    let mut spec = ProcessSpec::new(NGINX_PROCESS_ID, "Nginx Web Server", nginx_exe.clone());
    spec.args = vec![
        "-p".into(),
        clean_prefix.clone(),
        "-c".into(),
        clean_conf.clone(),
    ];
    spec.working_dir = Some(strip_verbatim_path(prefix_dir));
    spec.expected_port = Some(port);
    spec.startup_timeout_ms = 10_000;
    spec.shutdown_timeout_ms = 8_000;
    spec.restart_policy = RestartPolicy::Never;
    spec.shutdown_strategy = ShutdownStrategy::GracefulCommand {
        executable: nginx_exe,
        args: vec![
            "-p".into(),
            clean_prefix,
            "-c".into(),
            clean_conf,
            "-s".into(),
            "quit".into(),
        ],
    };
    spec.kill_on_job_close = true;
    spec.allow_force_kill_on_timeout = true;

    let health_cfg = HealthCheckConfig {
        kind: HealthCheckKind::HttpGet {
            host: "127.0.0.1".into(),
            port,
            path: "/__localdev_health".into(),
            expected_status: 200,
        },
        startup_grace_ms: 200,
        interval_ms: 1500,
        timeout_ms: 2000,
        failure_threshold: 3,
        success_threshold: 1,
    };

    Ok((spec, health_cfg))
}

/// Builds a loopback-only `ProcessSpec` + TCP health check for an isolated `php-cgi.exe` pool.
pub fn build_php_cgi_process_spec(
    runtime_id: &str,
    php: &PhpBuildInfo,
    port: u16,
) -> Result<(ProcessSpec, HealthCheckConfig), NginxError> {
    let cgi_str = php.cgi_executable_path.as_deref().ok_or_else(|| {
        NginxError::FastCgiError(format!(
            "php-cgi.exe was not found for PHP runtime '{runtime_id}'."
        ))
    })?;
    let cgi_exe = strip_verbatim_path(Path::new(cgi_str));
    if !cgi_exe.is_file() {
        return Err(NginxError::FastCgiError(format!(
            "php-cgi.exe does not exist at {}",
            cgi_exe.display()
        )));
    }
    let php_dir = cgi_exe
        .parent()
        .map(strip_verbatim_path)
        .ok_or_else(|| NginxError::FastCgiError("Invalid php-cgi.exe parent directory.".into()))?;
    let ini_path = php
        .managed_ini
        .as_deref()
        .or(php.loaded_ini.as_deref())
        .map(|p| strip_verbatim_path(Path::new(p)));

    let proc_id = php_cgi_process_id(runtime_id);
    let mut spec = ProcessSpec::new(&proc_id, format!("PHP FastCGI ({runtime_id})"), cgi_exe);
    let mut args = vec!["-b".into(), format!("127.0.0.1:{port}")];
    if let Some(ref ini) = ini_path
        && ini.is_file()
    {
        args.push("-n".into());
        args.push("-c".into());
        args.push(ini.display().to_string());
        if let Some(parent) = ini.parent() {
            spec.env.insert(
                "PHPRC".into(),
                strip_verbatim_path(parent).display().to_string(),
            );
            spec.env.insert("PHP_INI_SCAN_DIR".into(), String::new());
        }
    }
    spec.args = args;
    spec.working_dir = Some(php_dir);
    spec.env.insert("PHP_FCGI_MAX_REQUESTS".into(), "0".into());
    spec.expected_port = Some(port);
    spec.startup_timeout_ms = 8_000;
    spec.shutdown_timeout_ms = 5_000;
    spec.restart_policy = RestartPolicy::Never;
    spec.shutdown_strategy = ShutdownStrategy::StandardClose;
    spec.kill_on_job_close = true;
    spec.allow_force_kill_on_timeout = true;

    let health_cfg = HealthCheckConfig {
        kind: HealthCheckKind::TcpPort {
            host: "127.0.0.1".into(),
            port,
        },
        startup_grace_ms: 150,
        interval_ms: 2000,
        timeout_ms: 1000,
        failure_threshold: 3,
        success_threshold: 1,
    };

    Ok((spec, health_cfg))
}

/// Ensures an isolated `php-cgi.exe` FastCGI pool is running for `runtime_id` and returns its
/// loopback port (`9000..=9099`). Reuses the running pool if already active.
pub async fn ensure_php_cgi_pool_running(
    manager: &ProcessManager,
    runtime_id: &str,
    php: &PhpBuildInfo,
) -> Result<u16, NginxError> {
    let proc_id = php_cgi_process_id(runtime_id);
    let existing = manager.list_summaries().await;
    if let Some(summary) = existing.iter().find(|s| s.id == proc_id)
        && matches!(
            summary.state,
            ProcessState::Running | ProcessState::Healthy | ProcessState::Starting
        )
        && let Some(port) = summary.expected_port
    {
        return Ok(port);
    }

    // Reserve distinct free loopback port in 9000..=9099, skipping ports already assigned by other pools.
    let used_ports: Vec<u16> = existing
        .iter()
        .filter(|s| s.id.starts_with("php-cgi-") && s.id != proc_id)
        .filter_map(|s| s.expected_port)
        .collect();

    let mut chosen_port = None;
    for candidate in PHP_FCGI_PORT_START..=PHP_FCGI_PORT_END {
        if used_ports.contains(&candidate) {
            continue;
        }
        if localdev_win::is_loopback_port_available(candidate) {
            chosen_port = Some(candidate);
            break;
        }
    }
    let port = chosen_port.ok_or_else(|| {
        NginxError::FastCgiError(format!(
            "No free loopback port available in {PHP_FCGI_PORT_START}..={PHP_FCGI_PORT_END} for php-cgi.exe."
        ))
    })?;

    let (spec, health_cfg) = build_php_cgi_process_spec(runtime_id, php, port)?;
    let _ = manager.unregister(&proc_id).await;
    manager.register(spec, Some(health_cfg)).await?;
    manager.start(&proc_id).await?;
    Ok(port)
}

/// Gracefully stops all managed `php-cgi-*` pools.
pub async fn stop_php_cgi_pools(manager: &ProcessManager) -> Result<(), NginxError> {
    let ids: Vec<String> = manager
        .list_summaries()
        .await
        .into_iter()
        .filter(|s| s.id.starts_with("php-cgi-"))
        .map(|s| s.id)
        .collect();
    for id in ids {
        match manager.stop(&id).await {
            Ok(_) | Err(localdev_process::ProcessError::NotRegistered(_)) => {}
            Err(e) => {
                tracing::warn!(process_id = %id, error = %e, "Failed stopping php-cgi pool");
            }
        }
    }
    Ok(())
}

/// Selects the active LocalDev-managed Nginx runtime in SQLite metadata.
pub fn set_default_nginx(
    db: &MetadataDb,
    runtime_id: Option<&str>,
) -> Result<Option<String>, NginxError> {
    if let Some(id) = runtime_id {
        let runtimes = list_registered_runtimes(db)?;
        let rt = runtimes
            .into_iter()
            .find(|r| r.id == id && r.kind == RuntimeKind::Nginx)
            .ok_or_else(|| NginxError::NotFound(id.to_string()))?;
        let exe = PathBuf::from(&rt.install_dir).join("nginx.exe");
        if !exe.is_file() {
            return Err(NginxError::InvalidInstallation(format!(
                "nginx.exe missing for '{id}': {}",
                exe.display()
            )));
        }
    }

    let mut settings = db.get_settings()?;
    settings.default_nginx_runtime_id = runtime_id.map(ToString::to_string);
    db.save_settings(&settings)?;
    Ok(settings.default_nginx_runtime_id)
}

/// Validates config with `nginx.exe -t`, registers Nginx with `ProcessManager`, and starts it.
pub async fn start_managed_nginx(
    manager: &ProcessManager,
    paths: &StoragePaths,
    info: &NginxBuildInfo,
    conf_path: &Path,
    port: u16,
) -> Result<ProcessSummary, NginxError> {
    ensure_nginx_runtime_dirs(paths)?;
    let prefix = paths.nginx_cache_dir();
    let (ok, output) = run_nginx_check(Path::new(&info.nginx_exe), &prefix, conf_path)?;
    if !ok {
        return Err(NginxError::ConfigValidationFailed(output));
    }

    let (spec, health_cfg) = build_nginx_process_spec(info, &prefix, conf_path, port)?;
    let _ = manager.unregister(NGINX_PROCESS_ID).await;
    manager.register(spec, Some(health_cfg)).await?;
    Ok(manager.start(NGINX_PROCESS_ID).await?)
}

/// Gracefully stops managed Nginx (and ignores NotRegistered).
pub async fn stop_managed_nginx(manager: &ProcessManager) -> Result<(), NginxError> {
    match manager.stop(NGINX_PROCESS_ID).await {
        Ok(_) | Err(localdev_process::ProcessError::NotRegistered(_)) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Validates `nginx.conf` with `nginx.exe -t`, then runs `nginx.exe -s reload`.
pub async fn reload_managed_nginx(
    paths: &StoragePaths,
    info: &NginxBuildInfo,
    conf_path: &Path,
) -> Result<String, NginxError> {
    ensure_nginx_runtime_dirs(paths)?;
    let prefix = paths.nginx_cache_dir();
    let (ok, output) = run_nginx_check(Path::new(&info.nginx_exe), &prefix, conf_path)?;
    if !ok {
        return Err(NginxError::ConfigValidationFailed(output));
    }
    let (reload_ok, reload_out) =
        run_nginx_signal(Path::new(&info.nginx_exe), &prefix, conf_path, "reload")?;
    if !reload_ok {
        return Err(NginxError::OperationFailed(format!(
            "nginx -s reload failed: {reload_out}"
        )));
    }
    Ok(reload_out)
}
