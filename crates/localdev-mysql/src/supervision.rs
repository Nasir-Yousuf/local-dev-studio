use std::net::IpAddr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use localdev_core::{MetadataDb, SecretRedactor, StoragePaths};
use localdev_process::{
    HealthCheckConfig, ProcessManager, ProcessSpec, ProcessState, ProcessSummary, RestartPolicy,
    ShutdownStrategy,
};
use localdev_runtime::{RuntimeKind, list_registered_runtimes};
use localdev_win::{CREATE_NO_WINDOW, SecureTempFile, read_secret};

use crate::config::{managed_my_ini_path, validate_config_with_mysqld};
use crate::detect::strip_verbatim_path;
use crate::error::MysqlError;
use crate::instance::{
    is_init_interrupted, is_instance_initialized, read_instance_marker, root_credential_target,
};
use crate::model::{
    DEFAULT_MYSQL_GRACEFUL_TIMEOUT_SECS, DatabaseEngine, MysqlBuildInfo, MysqlState,
};

pub fn mysql_process_id(instance_id: &str) -> String {
    format!("mysql-{instance_id}")
}

/// Maps `localdev-process`'s state machine onto `MysqlState`.
pub fn map_process_state(state: ProcessState) -> MysqlState {
    match state {
        ProcessState::NotStarted => MysqlState::Configured,
        ProcessState::Starting => MysqlState::Starting,
        ProcessState::Running => MysqlState::Running,
        ProcessState::Healthy => MysqlState::Healthy,
        ProcessState::Degraded => MysqlState::Degraded,
        ProcessState::Stopping => MysqlState::Stopping,
        ProcessState::Stopped => MysqlState::Stopped,
        ProcessState::Crashed => MysqlState::Crashed,
        ProcessState::Failed => MysqlState::Failed,
    }
}

/// Formats an INI-safe `[client]` credential block for `--defaults-extra-file`.
/// Escapes backslashes and quotes so passwords with special characters never break parsing.
pub fn build_client_cnf_content(
    user: &str,
    password: &str,
    host: &str,
    port: u16,
) -> Result<String, MysqlError> {
    if user.contains('\n') || user.contains('\r') || user.contains('\0') {
        return Err(MysqlError::Validation(
            "Invalid username characters.".into(),
        ));
    }
    if password.contains('\n') || password.contains('\r') || password.contains('\0') {
        return Err(MysqlError::Validation(
            "Password cannot contain newline or null characters for option-file authentication."
                .into(),
        ));
    }
    let escaped_pw = password.replace('\\', "\\\\").replace('"', "\\\"");
    let escaped_user = user.replace('\\', "\\\\").replace('"', "\\\"");
    Ok(format!(
        "[client]\r\n\
         protocol=TCP\r\n\
         host=\"{host}\"\r\n\
         port={port}\r\n\
         user=\"{escaped_user}\"\r\n\
         password=\"{escaped_pw}\"\r\n"
    ))
}

/// Builds a strictly database-safe `ProcessSpec` for MySQL:
/// - `kill_on_job_close: false` — supervisor crash never hard-kills `mysqld.exe`!
/// - `allow_force_kill_on_timeout: false` — normal stop timeout never calls `TerminateProcess`!
/// - `ShutdownStrategy::StandardClose` fallback on `ProcessManager` while explicit graceful stop
///   uses `stop_managed_mysql()` with an owner-only `--defaults-extra-file` (`mysqladmin shutdown`).
pub fn build_mysql_process_spec(
    info: &MysqlBuildInfo,
    instance_id: &str,
    my_ini_path: &Path,
    bind_address: &str,
    port: u16,
    graceful_timeout_secs: u64,
) -> (ProcessSpec, HealthCheckConfig) {
    let mysqld_exe = strip_verbatim_path(Path::new(&info.mysqld_exe));
    let clean_ini = strip_verbatim_path(my_ini_path);
    let base_dir = strip_verbatim_path(Path::new(&info.base_dir));

    let mut spec = ProcessSpec::new(
        mysql_process_id(instance_id),
        format!("MySQL Server ({instance_id})"),
        mysqld_exe,
    );
    // `--defaults-file` MUST be the very first argument!
    spec.args = vec![format!("--defaults-file={}", clean_ini.display())];
    spec.working_dir = Some(base_dir);
    spec.expected_port = Some(port);
    spec.startup_timeout_ms = 30_000;
    spec.shutdown_timeout_ms = graceful_timeout_secs.clamp(15, 300).saturating_mul(1000);
    spec.restart_policy = RestartPolicy::Never;
    spec.shutdown_strategy = ShutdownStrategy::StandardClose;
    // CRITICAL DATA SAFETY: never kill MySQL abruptly on job close or normal shutdown timeout!
    spec.kill_on_job_close = false;
    spec.allow_force_kill_on_timeout = false;

    let probe_host = match bind_address.parse::<IpAddr>() {
        Ok(IpAddr::V6(v6)) if !v6.is_unspecified() => v6.to_string(),
        Ok(IpAddr::V6(_)) => "::1".into(),
        Ok(IpAddr::V4(v4)) if !v4.is_unspecified() => v4.to_string(),
        _ => "127.0.0.1".into(),
    };
    let mut health_cfg = HealthCheckConfig::tcp_port(probe_host, port);
    health_cfg.startup_grace_ms = 500;
    health_cfg.interval_ms = 1000;
    health_cfg.timeout_ms = 2000;
    health_cfg.failure_threshold = 3;
    health_cfg.success_threshold = 1;

    (spec, health_cfg)
}

/// Validates and selects the active managed MySQL runtime in SQLite (reversible, `PATH` untouched).
pub fn set_default_mysql_runtime(
    db: &MetadataDb,
    runtime_id: Option<&str>,
) -> Result<Option<String>, MysqlError> {
    if let Some(id) = runtime_id {
        let runtimes = list_registered_runtimes(db)?;
        let rt = runtimes
            .into_iter()
            .find(|r| r.id == id && r.kind == RuntimeKind::Mysql)
            .ok_or_else(|| MysqlError::RuntimeNotFound(id.to_string()))?;
        let mysqld = PathBuf::from(&rt.install_dir)
            .join("bin")
            .join("mysqld.exe");
        if !mysqld.is_file() {
            return Err(MysqlError::InvalidInstallation(format!(
                "bin\\mysqld.exe missing for '{id}'."
            )));
        }
    }

    let mut settings = db.get_settings()?;
    settings.default_mysql_runtime_id = runtime_id.map(ToString::to_string);
    db.save_settings(&settings)?;
    Ok(settings.default_mysql_runtime_id)
}

/// Parameters for starting an isolated managed MySQL instance.
pub struct MysqlStartParams<'a> {
    pub info: &'a MysqlBuildInfo,
    pub instance_id: &'a str,
    pub data_dir: &'a Path,
    pub bind_address: &'a str,
    pub port: u16,
    pub graceful_timeout_secs: u64,
}

/// Parameters for gracefully shutting down an isolated managed MySQL instance.
pub struct MysqlStopParams<'a> {
    pub info: &'a MysqlBuildInfo,
    pub instance_id: &'a str,
    pub bind_address: &'a str,
    pub port: u16,
    pub graceful_timeout: Duration,
    pub explicit_password: Option<&'a str>,
}

/// Safely starts a managed, initialized MySQL instance after enforcing all data-safety checks:
/// 1. Refuses MariaDB.
/// 2. Refuses uninitialized or interrupted-init data dirs.
/// 3. Refuses LTS series mismatches (never silently upgrades a `datadir` in place!).
/// 4. Validates `my.ini` via `mysqld.exe --defaults-file=... --validate-config`.
pub async fn start_managed_mysql(
    manager: &ProcessManager,
    paths: &StoragePaths,
    params: MysqlStartParams<'_>,
) -> Result<ProcessSummary, MysqlError> {
    let MysqlStartParams {
        info,
        instance_id,
        data_dir,
        bind_address,
        port,
        graceful_timeout_secs,
    } = params;
    if info.engine != DatabaseEngine::MySql {
        return Err(MysqlError::UnsupportedEngine(
            "Only MySQL Community Server is supported.".into(),
        ));
    }
    if is_init_interrupted(data_dir) {
        return Err(MysqlError::InterruptedInitialization(
            data_dir.display().to_string(),
        ));
    }
    if !is_instance_initialized(data_dir) {
        return Err(MysqlError::UnsafeDataDir(format!(
            "Instance '{instance_id}' data directory is not initialized yet. Initialize explicitly before starting."
        )));
    }
    if let Some(marker) = read_instance_marker(data_dir)
        && marker.mysql_series != info.version.series
    {
        return Err(MysqlError::UnsafeDataDir(format!(
            "Version series mismatch: data directory was initialized for MySQL {}, selected binary is {}. Refusing automatic in-place upgrade.",
            marker.mysql_series, info.version.series
        )));
    }

    let my_ini = managed_my_ini_path(paths, instance_id);
    if !my_ini.is_file() {
        return Err(MysqlError::ConfigValidationFailed(format!(
            "Managed my.ini not found at {}.",
            my_ini.display()
        )));
    }

    if info.capabilities.supports_validate_config {
        let (ok, out) = validate_config_with_mysqld(Path::new(&info.mysqld_exe), &my_ini)?;
        if !ok {
            return Err(MysqlError::ConfigValidationFailed(out));
        }
    }

    let (spec, health_cfg) = build_mysql_process_spec(
        info,
        instance_id,
        &my_ini,
        bind_address,
        port,
        graceful_timeout_secs.max(DEFAULT_MYSQL_GRACEFUL_TIMEOUT_SECS.min(graceful_timeout_secs)),
    );
    let proc_id = mysql_process_id(instance_id);
    let _ = manager.unregister(&proc_id).await;
    manager.register(spec, Some(health_cfg)).await?;

    Ok(manager.start(&proc_id).await?)
}

/// Gracefully shuts down a managed MySQL instance via `mysqladmin.exe --defaults-extra-file=<owner-only-cnf> shutdown`.
/// Never passes passwords on argv and NEVER force-kills `mysqld.exe`.
pub async fn stop_managed_mysql(
    manager: &ProcessManager,
    paths: &StoragePaths,
    redactor: &SecretRedactor,
    params: MysqlStopParams<'_>,
) -> Result<ProcessSummary, MysqlError> {
    let MysqlStopParams {
        info,
        instance_id,
        bind_address,
        port,
        graceful_timeout,
        explicit_password,
    } = params;
    let mysqladmin = info
        .mysqladmin_exe
        .as_deref()
        .ok_or_else(|| MysqlError::InvalidInstallation("mysqladmin.exe not found.".into()))?;

    let mut pw_owned = match explicit_password {
        Some(p) => p.to_string(),
        None => read_secret(&root_credential_target(instance_id))?.ok_or_else(|| {
            MysqlError::AuthError("Root credential missing from Credential Manager.".into())
        })?,
    };
    redactor.register_secret(&pw_owned);

    let host = match bind_address.parse::<IpAddr>() {
        Ok(IpAddr::V6(v6)) if !v6.is_unspecified() => v6.to_string(),
        Ok(IpAddr::V6(_)) => "::1".into(),
        Ok(IpAddr::V4(v4)) if !v4.is_unspecified() => v4.to_string(),
        _ => "127.0.0.1".into(),
    };

    let mut cnf = build_client_cnf_content("root", &pw_owned, &host, port)?;
    unsafe {
        pw_owned.as_bytes_mut().fill(0);
    }

    let secure_cnf = SecureTempFile::create(
        &paths.cache_ipc_dir(),
        "localdev-mysql-stop",
        "cnf",
        cnf.as_bytes(),
    )?;
    unsafe {
        cnf.as_bytes_mut().fill(0);
    }

    let admin_exe = strip_verbatim_path(Path::new(mysqladmin));
    let cnf_path = strip_verbatim_path(secure_cnf.path());
    let output = tokio::task::spawn_blocking(move || {
        Command::new(&admin_exe)
            .arg(format!("--defaults-extra-file={}", cnf_path.display()))
            .arg("shutdown")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
    })
    .await
    .map_err(|e| MysqlError::OperationFailed(format!("mysqladmin task failed: {e}")))?
    .map_err(|source| MysqlError::Io {
        path: mysqladmin.to_string(),
        source,
    })?;

    // Drop owner-only credential file immediately after `mysqladmin` exits.
    drop(secure_cnf);

    if !output.status.success() {
        let stderr = redactor.redact(&String::from_utf8_lossy(&output.stderr));
        return Err(MysqlError::OperationFailed(format!(
            "mysqladmin shutdown failed (exit {:?}): {}",
            output.status.code(),
            stderr.trim()
        )));
    }

    // Wait for `ProcessManager` exit detection + clean state transition (NO force-kill!).
    let proc_id = mysql_process_id(instance_id);
    let deadline = tokio::time::Instant::now() + graceful_timeout;
    loop {
        let diag = manager.diagnostics(&proc_id).await?;
        if !diag.summary.state.is_active() {
            return Ok(diag.summary);
        }
        if tokio::time::Instant::now() >= deadline {
            let pid_info = diag
                .summary
                .identity
                .as_ref()
                .map(|i| format!("pid={} alive={}", i.pid, localdev_win::is_pid_alive(i.pid)))
                .unwrap_or_else(|| "pid=none".into());
            let port_free = std::net::TcpListener::bind((host.as_str(), port)).is_ok();
            return Err(MysqlError::OperationFailed(format!(
                "MySQL graceful shutdown timed out after {}s (state={:?}, {pid_info}, port_free={port_free}). Data directory preserved; do NOT force-kill unless recovery is required.",
                graceful_timeout.as_secs(),
                diag.summary.state,
            )));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}
