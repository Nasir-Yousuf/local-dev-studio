use std::net::IpAddr;
use std::path::{Path, PathBuf};

use localdev_core::MetadataDb;
use localdev_process::{
    HealthCheckConfig, HealthCheckKind, ProcessManager, ProcessSpec, ProcessState, ProcessSummary,
    RestartPolicy, ShutdownStrategy,
};
use localdev_runtime::{RuntimeKind, list_registered_runtimes};

use crate::config::{find_enabled_php_vhosts_in_dir, httpd_conf_includes_fcgid, run_httpd_check};
use crate::detect::strip_verbatim_path;
use crate::error::ApacheError;
use crate::model::{ApacheBuildInfo, ApacheState};

/// Canonical process supervisor registration ID for the active managed Apache instance.
pub const APACHE_PROCESS_ID: &str = "apache-httpd";

/// Maps `localdev-process`'s 9-state machine onto `ApacheState`.
pub fn map_process_state(state: ProcessState) -> ApacheState {
    match state {
        ProcessState::NotStarted => ApacheState::Configured,
        ProcessState::Starting => ApacheState::Starting,
        ProcessState::Running => ApacheState::Running,
        ProcessState::Healthy => ApacheState::Healthy,
        ProcessState::Degraded => ApacheState::Degraded,
        ProcessState::Stopping => ApacheState::Stopping,
        ProcessState::Stopped => ApacheState::Stopped,
        ProcessState::Crashed => ApacheState::Crashed,
        ProcessState::Failed => ApacheState::Failed,
    }
}

/// Builds a validated `ProcessSpec` + HTTP readiness `HealthCheckConfig` for Apache 2.4.
///
/// Key Windows safety choices:
/// - `ShutdownStrategy::NamedEvent { name_template: "ap{pid}_shutdown" }` triggers Apache
///   `mpm_winnt`'s native graceful shutdown event.
/// - `kill_on_job_close: true` keeps Apache and any `mod_fcgid`-spawned `php-cgi.exe` workers
///   contained in an owned Win32 Job Object so unexpected supervisor exit never orphans workers.
/// - Health check hits `GET /__localdev_health` on loopback expecting HTTP `200`.
pub fn build_apache_process_spec(
    apache_info: &ApacheBuildInfo,
    conf_path: &Path,
    bind_address: &str,
    port: u16,
) -> (ProcessSpec, HealthCheckConfig) {
    let httpd_exe = strip_verbatim_path(Path::new(&apache_info.httpd_exe));
    let server_root = strip_verbatim_path(Path::new(&apache_info.server_root));
    let clean_conf = strip_verbatim_path(conf_path);

    let mut spec = ProcessSpec::new(APACHE_PROCESS_ID, "Apache HTTP Server", httpd_exe);
    spec.args = vec![
        "-f".into(),
        clean_conf.display().to_string(),
        "-d".into(),
        server_root.display().to_string(),
    ];
    spec.working_dir = Some(server_root);
    spec.expected_port = Some(port);
    spec.startup_timeout_ms = 15_000;
    spec.shutdown_timeout_ms = 15_000;
    spec.restart_policy = RestartPolicy::Never;
    spec.shutdown_strategy = ShutdownStrategy::NamedEvent {
        name_template: "ap{pid}_shutdown".into(),
    };
    spec.kill_on_job_close = true;
    spec.allow_force_kill_on_timeout = true;

    // Probe loopback even when user intentionally bound to 0.0.0.0.
    let probe_host = match bind_address.parse::<IpAddr>() {
        Ok(IpAddr::V6(v6)) if !v6.is_unspecified() => v6.to_string(),
        Ok(IpAddr::V6(_)) => "::1".into(),
        Ok(IpAddr::V4(v4)) if !v4.is_unspecified() => v4.to_string(),
        _ => "127.0.0.1".into(),
    };
    let health_cfg = HealthCheckConfig {
        kind: HealthCheckKind::HttpGet {
            host: probe_host,
            port,
            path: "/__localdev_health".into(),
            expected_status: 200,
        },
        startup_grace_ms: 300,
        interval_ms: 1000,
        timeout_ms: 2000,
        failure_threshold: 3,
        success_threshold: 1,
    };

    (spec, health_cfg)
}

/// Selects the active LocalDev-managed Apache version in SQLite metadata.
/// Reversible anytime; previous versions stay intact; Windows `PATH` is untouched.
pub fn set_default_apache(
    db: &MetadataDb,
    runtime_id: Option<&str>,
) -> Result<Option<String>, ApacheError> {
    if let Some(id) = runtime_id {
        let runtimes = list_registered_runtimes(db)?;
        let rt = runtimes
            .into_iter()
            .find(|r| r.id == id && r.kind == RuntimeKind::Apache)
            .ok_or_else(|| ApacheError::NotFound(id.to_string()))?;
        let httpd = PathBuf::from(&rt.install_dir).join("bin").join("httpd.exe");
        if !httpd.is_file() {
            return Err(ApacheError::InvalidInstallation(format!(
                "bin\\httpd.exe missing for '{id}': {}",
                httpd.display()
            )));
        }
    }

    let mut settings = db.get_settings()?;
    settings.default_apache_runtime_id = runtime_id.map(ToString::to_string);
    db.save_settings(&settings)?;

    tracing::info!(
        default_apache_runtime_id = ?settings.default_apache_runtime_id,
        "Updated active Apache runtime selection (Windows PATH untouched)"
    );
    Ok(settings.default_apache_runtime_id)
}

/// Validates FastCGI fail-closed consistency and config syntax with `httpd.exe -t`,
/// (re-)registers Apache with `ProcessManager`, and starts it. Never kills external processes
/// holding the port.
pub async fn start_managed_apache(
    manager: &ProcessManager,
    apache_info: &ApacheBuildInfo,
    conf_path: &Path,
    bind_address: &str,
    port: u16,
) -> Result<ProcessSummary, ApacheError> {
    if let Some(vhosts_dir) = conf_path.parent().map(|p| p.join("vhosts")) {
        let php_vhosts = find_enabled_php_vhosts_in_dir(&vhosts_dir);
        if !php_vhosts.is_empty() && !httpd_conf_includes_fcgid(conf_path) {
            return Err(ApacheError::FastCgiIncompatible(format!(
                "Refused to start Apache: PHP-enabled VirtualHost(s) ({}) are active, \
                 but httpd.conf does not include fcgid.conf.",
                php_vhosts.join(", ")
            )));
        }
    }

    // Preflight config check before starting.
    let (ok, output) = run_httpd_check(Path::new(&apache_info.httpd_exe), conf_path, "-t")?;
    if !ok {
        return Err(ApacheError::ConfigValidationFailed(output));
    }

    let (spec, health_cfg) = build_apache_process_spec(apache_info, conf_path, bind_address, port);

    // Replace existing stopped registration if reconfigured; refuse if still active.
    let _ = manager.unregister(APACHE_PROCESS_ID).await;
    manager.register(spec, Some(health_cfg)).await?;

    let summary = manager.start(APACHE_PROCESS_ID).await?;
    Ok(summary)
}

/// Safe Windows reload: runs `httpd.exe -t` preflight first, then performs graceful stop + start
/// to avoid `mpm_winnt` + `mod_fcgid` named-pipe deadlock during `ap<pid>_restart`.
pub async fn reload_managed_apache(
    manager: &ProcessManager,
    apache_info: &ApacheBuildInfo,
    conf_path: &Path,
    bind_address: &str,
    port: u16,
) -> Result<ProcessSummary, ApacheError> {
    // Validate BEFORE touching the currently healthy running server!
    let (ok, output) = run_httpd_check(Path::new(&apache_info.httpd_exe), conf_path, "-t")?;
    if !ok {
        return Err(ApacheError::ConfigValidationFailed(output));
    }

    match manager.stop(APACHE_PROCESS_ID).await {
        Ok(_) | Err(localdev_process::ProcessError::NotRegistered(_)) => {}
        Err(e) => return Err(e.into()),
    }
    start_managed_apache(manager, apache_info, conf_path, bind_address, port).await
}
