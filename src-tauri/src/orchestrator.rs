use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use localdev_apache::{
    APACHE_PROCESS_ID, managed_httpd_conf_path, map_process_state as map_apache_state,
    start_managed_apache,
};
use localdev_core::{MetadataDb, SecretRedactor, ServiceDbRow, StoragePaths};
use localdev_mysql::{
    DEFAULT_MYSQL_GRACEFUL_TIMEOUT_SECS, MysqlStartParams, MysqlStopParams, connect_instance,
    managed_my_ini_path, map_process_state as map_mysql_state, mysql_process_id,
    start_managed_mysql, stop_managed_mysql, verify_instance_identity,
};
use localdev_process::{
    PersistedProcessRecord, ProcessManager, ProcessState, RecoveryOutcome, RecoveryStatus,
    verify_mysql_recovery_server, verify_persisted_identity,
};
use localdev_win::{capture_process_identity, is_pid_alive, list_listening_tcp_ports};

fn is_port_in_use(port: u16) -> bool {
    list_listening_tcp_ports().iter().any(|p| p.port == port)
}
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackStepResult {
    pub step: String,
    pub succeeded: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackOperationReport {
    pub operation: String,
    pub succeeded: bool,
    pub partial_failure: bool,
    pub steps: Vec<StackStepResult>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackStatus {
    pub mysql_instance_id: Option<String>,
    pub mysql_port: Option<u16>,
    pub mysql_state: String,
    pub mysql_pid: Option<u32>,
    pub apache_port: Option<u16>,
    pub apache_state: String,
    pub apache_pid: Option<u32>,
    pub any_running: bool,
    pub active_services: Vec<String>,
    pub recovery_outcomes: Vec<RecoveryOutcome>,
}

/// Pure ordered stack startup workflow (MySQL -> verify readiness -> Apache -> verify HTTP).
/// Guarantees Apache is never launched if MySQL fails, and never marks the stack healthy early.
pub async fn run_ordered_start<F1, Fut1, F2, Fut2, F3, Fut3, F4, Fut4>(
    mysql_start: F1,
    mysql_verify: F2,
    apache_start: F3,
    apache_verify: F4,
) -> StackOperationReport
where
    F1: FnOnce() -> Fut1,
    Fut1: Future<Output = Result<String, String>>,
    F2: FnOnce() -> Fut2,
    Fut2: Future<Output = Result<String, String>>,
    F3: FnOnce() -> Fut3,
    Fut3: Future<Output = Result<String, String>>,
    F4: FnOnce() -> Fut4,
    Fut4: Future<Output = Result<String, String>>,
{
    let mut steps = Vec::new();

    match mysql_start().await {
        Ok(detail) => steps.push(StackStepResult {
            step: "mysql_start".into(),
            succeeded: true,
            detail,
        }),
        Err(err) => {
            steps.push(StackStepResult {
                step: "mysql_start".into(),
                succeeded: false,
                detail: err.clone(),
            });
            return StackOperationReport {
                operation: "start_all".into(),
                succeeded: false,
                partial_failure: false,
                steps,
                message: format!("Stack startup aborted: MySQL failed to start ({err})."),
            };
        }
    }

    match mysql_verify().await {
        Ok(detail) => steps.push(StackStepResult {
            step: "mysql_verify".into(),
            succeeded: true,
            detail,
        }),
        Err(err) => {
            steps.push(StackStepResult {
                step: "mysql_verify".into(),
                succeeded: false,
                detail: err.clone(),
            });
            return StackOperationReport {
                operation: "start_all".into(),
                succeeded: false,
                partial_failure: true,
                steps,
                message: format!(
                    "MySQL started but readiness verification failed ({err}); Apache was not started."
                ),
            };
        }
    }

    match apache_start().await {
        Ok(detail) => steps.push(StackStepResult {
            step: "apache_start".into(),
            succeeded: true,
            detail,
        }),
        Err(err) => {
            steps.push(StackStepResult {
                step: "apache_start".into(),
                succeeded: false,
                detail: err.clone(),
            });
            return StackOperationReport {
                operation: "start_all".into(),
                succeeded: false,
                partial_failure: true,
                steps,
                message: format!(
                    "MySQL is Healthy, but Apache failed to start ({err}). MySQL was left running safely."
                ),
            };
        }
    }

    match apache_verify().await {
        Ok(detail) => steps.push(StackStepResult {
            step: "apache_verify".into(),
            succeeded: true,
            detail,
        }),
        Err(err) => {
            steps.push(StackStepResult {
                step: "apache_verify".into(),
                succeeded: false,
                detail: err.clone(),
            });
            return StackOperationReport {
                operation: "start_all".into(),
                succeeded: false,
                partial_failure: true,
                steps,
                message: format!(
                    "MySQL is Healthy, but Apache HTTP readiness failed ({err}). Inspect Apache logs."
                ),
            };
        }
    }

    StackOperationReport {
        operation: "start_all".into(),
        succeeded: true,
        partial_failure: false,
        steps,
        message: "Stack is Healthy (MySQL verified -> Apache HTTP verified).".into(),
    }
}

/// Pure ordered stack shutdown workflow (Apache graceful -> verify -> MySQL graceful -> verify).
/// Never force-kills MySQL.
pub async fn run_ordered_stop<F1, Fut1, F2, Fut2, F3, Fut3, F4, Fut4>(
    apache_stop: F1,
    apache_verify_stopped: F2,
    mysql_stop: F3,
    mysql_verify_stopped: F4,
) -> StackOperationReport
where
    F1: FnOnce() -> Fut1,
    Fut1: Future<Output = Result<String, String>>,
    F2: FnOnce() -> Fut2,
    Fut2: Future<Output = Result<String, String>>,
    F3: FnOnce() -> Fut3,
    Fut3: Future<Output = Result<String, String>>,
    F4: FnOnce() -> Fut4,
    Fut4: Future<Output = Result<String, String>>,
{
    let mut steps = Vec::new();

    match apache_stop().await {
        Ok(detail) => steps.push(StackStepResult {
            step: "apache_stop".into(),
            succeeded: true,
            detail,
        }),
        Err(err) => {
            steps.push(StackStepResult {
                step: "apache_stop".into(),
                succeeded: false,
                detail: err.clone(),
            });
            return StackOperationReport {
                operation: "stop_all".into(),
                succeeded: false,
                partial_failure: false,
                steps,
                message: format!(
                    "Apache graceful stop failed ({err}); MySQL was not stopped abruptly."
                ),
            };
        }
    }

    match apache_verify_stopped().await {
        Ok(detail) => steps.push(StackStepResult {
            step: "apache_verify_stopped".into(),
            succeeded: true,
            detail,
        }),
        Err(err) => {
            steps.push(StackStepResult {
                step: "apache_verify_stopped".into(),
                succeeded: false,
                detail: err.clone(),
            });
            return StackOperationReport {
                operation: "stop_all".into(),
                succeeded: false,
                partial_failure: true,
                steps,
                message: format!("Apache stop verification failed ({err})."),
            };
        }
    }

    match mysql_stop().await {
        Ok(detail) => steps.push(StackStepResult {
            step: "mysql_stop".into(),
            succeeded: true,
            detail,
        }),
        Err(err) => {
            steps.push(StackStepResult {
                step: "mysql_stop".into(),
                succeeded: false,
                detail: err.clone(),
            });
            return StackOperationReport {
                operation: "stop_all".into(),
                succeeded: false,
                partial_failure: true,
                steps,
                message: format!(
                    "Apache stopped cleanly, but MySQL graceful shutdown failed ({err}). Data directory preserved; MySQL was NOT force-killed."
                ),
            };
        }
    }

    match mysql_verify_stopped().await {
        Ok(detail) => steps.push(StackStepResult {
            step: "mysql_verify_stopped".into(),
            succeeded: true,
            detail,
        }),
        Err(err) => {
            steps.push(StackStepResult {
                step: "mysql_verify_stopped".into(),
                succeeded: false,
                detail: err.clone(),
            });
            return StackOperationReport {
                operation: "stop_all".into(),
                succeeded: false,
                partial_failure: true,
                steps,
                message: format!(
                    "MySQL stop returned, but port/exit verification failed ({err}). Data directory preserved."
                ),
            };
        }
    }

    StackOperationReport {
        operation: "stop_all".into(),
        succeeded: true,
        partial_failure: false,
        steps,
        message: "Stack stopped gracefully (Apache -> MySQL, ports released).".into(),
    }
}

pub async fn active_managed_services(manager: &ProcessManager) -> Vec<String> {
    let mut active = Vec::new();
    for s in manager.list_summaries().await {
        if s.state.is_active() {
            active.push(s.id);
        }
    }
    active
}

/// Returns `true` for both per-instance (`mysql:<id>`) and legacy singleton (`mysql`) rows.
pub fn is_mysql_service_name(service_name: &str) -> bool {
    service_name == "mysql" || service_name.starts_with("mysql:")
}

/// Clears recovery identity for a single MySQL instance **without** erasing another running
/// instance's entry. Legacy singleton `services["mysql"]` is cleared only if its `runtime_id`
/// matches `instance_id` (M1-R1).
pub fn clear_mysql_service_identity(
    db: &MetadataDb,
    instance_id: &str,
    clean_stop: bool,
) -> Result<(), String> {
    if let Ok(Some(legacy)) = db.get_service("mysql")
        && legacy.runtime_id.as_deref() == Some(instance_id)
    {
        db.clear_service_process_identity("mysql", clean_stop)
            .map_err(|e| format!("Failed to clear legacy mysql service identity: {e}"))?;
    }
    db.clear_mysql_process_identity(instance_id, clean_stop)
        .map_err(|e| format!("Failed to clear mysql instance identity '{instance_id}': {e}"))?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn persist_service_identity(
    db: &MetadataDb,
    service_name: &str,
    runtime_id: &str,
    bind_address: &str,
    port: u16,
    pid: u32,
    exe_path: &Path,
    config_path: &Path,
    data_dir: Option<&Path>,
) -> Result<(), String> {
    let identity = capture_process_identity(pid).map_err(|e| {
        let msg = format!(
            "Failed to capture process identity for {service_name} ({runtime_id}, PID {pid}): {e}"
        );
        tracing::warn!(%msg);
        msg
    })?;
    let start_time = identity.creation_time_100ns.to_string();

    if service_name == "mysql" {
        // Canonical per-instance identity lives in `mysql_instances` (no CHECK constraint conflict
        // and zero collisions across concurrent MySQL instances).
        db.update_mysql_process_identity(
            runtime_id,
            pid,
            &start_time,
            &exe_path.display().to_string(),
            &config_path.display().to_string(),
        )
        .map_err(|e| {
            let msg = format!("Failed to persist mysql instance identity '{runtime_id}': {e}");
            tracing::warn!(%msg);
            msg
        })?;

        // Update legacy singleton `services["mysql"]` only when unoccupied, already owned by
        // `runtime_id`, or its recorded PID is no longer alive (M1-R1 / M1-R3).
        let can_update_singleton = match db.get_service("mysql").ok().flatten() {
            None => true,
            Some(existing) => {
                existing.runtime_id.as_deref() == Some(runtime_id)
                    || existing
                        .last_pid
                        .is_none_or(|old_pid| !is_pid_alive(old_pid))
            }
        };
        if can_update_singleton {
            let row = ServiceDbRow {
                name: "mysql".into(),
                desired_port: port,
                bind_address: bind_address.into(),
                auto_start: false,
                last_clean_stop_at: None,
                last_pid: Some(pid),
                last_pid_start_time: Some(start_time),
                exe_path: Some(exe_path.display().to_string()),
                runtime_id: Some(runtime_id.into()),
                config_path: Some(config_path.display().to_string()),
                data_dir: data_dir.map(|p| p.display().to_string()),
            };
            db.upsert_service(&row).map_err(|e| {
                let msg = format!("Failed to persist legacy mysql service identity: {e}");
                tracing::warn!(%msg);
                msg
            })?;
        }
        return Ok(());
    }

    let row = ServiceDbRow {
        name: service_name.to_string(),
        desired_port: port,
        bind_address: bind_address.into(),
        auto_start: false,
        last_clean_stop_at: None,
        last_pid: Some(pid),
        last_pid_start_time: Some(start_time),
        exe_path: Some(exe_path.display().to_string()),
        runtime_id: Some(runtime_id.into()),
        config_path: Some(config_path.display().to_string()),
        data_dir: data_dir.map(|p| p.display().to_string()),
    };
    db.upsert_service(&row).map_err(|e| {
        let msg = format!("Failed to persist service identity '{service_name}': {e}");
        tracing::warn!(%msg);
        msg
    })?;
    Ok(())
}

pub async fn recover_persisted_services(
    paths: &StoragePaths,
    db_path: &Path,
    redactor: &SecretRedactor,
) -> Vec<RecoveryOutcome> {
    let db_path_buf = db_path.to_path_buf();
    let services = tokio::task::spawn_blocking(move || {
        let Ok(db) = MetadataDb::open(&db_path_buf) else {
            return Vec::new();
        };
        let mut out = db.list_services().unwrap_or_default();
        // Include every per-instance MySQL identity not already covered by `services["mysql"]`.
        let covered_mysql_id = out
            .iter()
            .find(|s| s.name == "mysql" && s.last_pid.is_some())
            .and_then(|s| s.runtime_id.clone());
        for m in db.list_mysql_process_identities().unwrap_or_default() {
            if m.runtime_id != covered_mysql_id {
                out.push(m);
            }
        }
        out
    })
    .await
    .unwrap_or_default();

    let mut outcomes = Vec::new();
    for svc in services {
        let record = PersistedProcessRecord {
            service_name: svc.name.clone(),
            runtime_id: svc.runtime_id.clone(),
            pid: svc.last_pid,
            creation_time_100ns: svc
                .last_pid_start_time
                .as_deref()
                .and_then(|s| s.parse::<u64>().ok()),
            exe_path: svc.exe_path.clone(),
            config_path: svc.config_path.clone(),
            data_dir: svc.data_dir.clone(),
        };
        let mut outcome = verify_persisted_identity(&record);

        if outcome.status == RecoveryStatus::StalePid {
            let db_p = db_path.to_path_buf();
            let svc_name = svc.name.clone();
            let mysql_id = svc.runtime_id.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Ok(db) = MetadataDb::open(&db_p) {
                    if !svc_name.starts_with("mysql:")
                        && let Err(e) = db.clear_service_process_identity(&svc_name, false)
                    {
                        tracing::warn!(service = %svc_name, error = %e, "Failed to clear stale service identity");
                    }
                    if is_mysql_service_name(&svc_name)
                        && let Some(id) = mysql_id
                        && let Err(e) = clear_mysql_service_identity(&db, &id, false)
                    {
                        tracing::warn!(instance_id = %id, error = %e, "Failed to clear stale mysql identity");
                    }
                }
            })
            .await;
        } else if outcome.status == RecoveryStatus::Reattached
            && is_mysql_service_name(&svc.name)
            && let (Some(inst_id), Some(expected_dd)) =
                (svc.runtime_id.as_deref(), svc.data_dir.as_deref())
        {
            match connect_instance(
                inst_id,
                &svc.bind_address,
                svc.desired_port,
                Path::new(expected_dd),
                redactor,
                None,
            )
            .await
            {
                Ok(mut conn) => {
                    match verify_instance_identity(&mut conn, Path::new(expected_dd)).await {
                        Ok(probe) => {
                            if let Err(msg) = verify_mysql_recovery_server(
                                expected_dd,
                                &probe.server_datadir,
                                &probe.server_version,
                            ) {
                                outcome.status = RecoveryStatus::IdentityMismatch;
                                outcome.detail = msg;
                            } else {
                                outcome.detail = format!(
                                    "Reattached to verified MySQL {} (datadir matched).",
                                    probe.server_version
                                );
                            }
                        }
                        Err(e) => {
                            outcome.status = RecoveryStatus::OrphanedUnknown;
                            outcome.detail = format!(
                                "PID matched, but MySQL identity probe failed: {e}. Refusing to assume healthy."
                            );
                        }
                    }
                    let _ = conn.disconnect().await;
                }
                Err(e) => {
                    outcome.status = RecoveryStatus::OrphanedUnknown;
                    outcome.detail = format!(
                        "PID matched, but MySQL connection probe failed: {e}. Refusing to assume healthy."
                    );
                }
            }
        }
        let _ = paths;
        outcomes.push(outcome);
    }
    outcomes
}

#[allow(clippy::too_many_arguments)]
pub async fn execute_stack_start_all(
    manager: &ProcessManager,
    paths: &StoragePaths,
    db_path: &Path,
    redactor: &SecretRedactor,
    mysql_instance: Option<(
        String,
        localdev_mysql::MysqlBuildInfo,
        PathBuf,
        String,
        u16,
        u64,
    )>,
    apache: Option<(localdev_apache::ApacheBuildInfo, String, u16)>,
) -> StackOperationReport {
    let Some((inst_id, mysql_info, data_dir, mysql_bind, mysql_port, mysql_timeout)) =
        mysql_instance
    else {
        return StackOperationReport {
            operation: "start_all".into(),
            succeeded: false,
            partial_failure: false,
            steps: vec![],
            message: "No initialized managed MySQL instance configured.".into(),
        };
    };
    let Some((apache_info, apache_bind, apache_port)) = apache else {
        return StackOperationReport {
            operation: "start_all".into(),
            succeeded: false,
            partial_failure: false,
            steps: vec![],
            message: "No active managed Apache runtime configured.".into(),
        };
    };
    let httpd_conf = managed_httpd_conf_path(paths);
    if !httpd_conf.is_file() {
        return StackOperationReport {
            operation: "start_all".into(),
            succeeded: false,
            partial_failure: false,
            steps: vec![],
            message: "Managed Apache httpd.conf not found. Apply Apache configuration first."
                .into(),
        };
    }

    let mysql_proc_id = mysql_process_id(&inst_id);
    let my_ini = managed_my_ini_path(paths, &inst_id);
    let db_p1 = db_path.to_path_buf();
    let db_p2 = db_path.to_path_buf();
    let mysql_exe = PathBuf::from(&mysql_info.mysqld_exe);
    let apache_exe = PathBuf::from(&apache_info.httpd_exe);

    run_ordered_start(
        || async {
            let summary = start_managed_mysql(
                manager,
                paths,
                MysqlStartParams {
                    info: &mysql_info,
                    instance_id: &inst_id,
                    data_dir: &data_dir,
                    bind_address: &mysql_bind,
                    port: mysql_port,
                    graceful_timeout_secs: mysql_timeout.max(DEFAULT_MYSQL_GRACEFUL_TIMEOUT_SECS),
                },
            )
            .await
            .map_err(|e| e.to_string())?;
            let pid = summary.identity.as_ref().map(|i| i.pid);
            if let Some(pid) = pid {
                let id_c = inst_id.clone();
                let bind_c = mysql_bind.clone();
                let dd_c = data_dir.clone();
                let exe_c = mysql_exe.clone();
                let ini_c = my_ini.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    if let Ok(db) = MetadataDb::open(&db_p1) {
                        if let Err(e) = persist_service_identity(
                            &db,
                            "mysql",
                            &id_c,
                            &bind_c,
                            mysql_port,
                            pid,
                            &exe_c,
                            &ini_c,
                            Some(&dd_c),
                        ) {
                            tracing::warn!(instance_id = %id_c, error = %e, "MySQL started but identity persistence failed");
                        }
                    } else {
                        tracing::warn!(instance_id = %id_c, "MySQL started but metadata DB could not be opened for identity persistence");
                    }
                })
                .await;
            }
            Ok(format!("Started MySQL '{inst_id}' (PID {pid:?})."))
        },
        || async {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                if let Ok(d) = manager.diagnostics(&mysql_proc_id).await
                    && d.summary.state == ProcessState::Healthy
                {
                    break;
                }
                if Instant::now() >= deadline {
                    return Err("Timed out waiting for MySQL TCP health check.".into());
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            let mut conn =
                connect_instance(&inst_id, &mysql_bind, mysql_port, &data_dir, redactor, None)
                    .await
                    .map_err(|e| e.to_string())?;
            let probe = verify_instance_identity(&mut conn, &data_dir)
                .await
                .map_err(|e| e.to_string())?;
            let _ = conn.disconnect().await;
            if !probe.ping_ok || !probe.datadir_matches_expected {
                return Err("MySQL identity probe failed (datadir mismatch).".into());
            }
            Ok(format!(
                "MySQL {} verified (datadir matched).",
                probe.server_version
            ))
        },
        || async {
            let summary = start_managed_apache(
                manager,
                &apache_info,
                &httpd_conf,
                &apache_bind,
                apache_port,
            )
            .await
            .map_err(|e| e.to_string())?;
            let pid = summary.identity.as_ref().map(|i| i.pid);
            if let Some(pid) = pid {
                let rt_c = apache_info
                    .runtime_id
                    .clone()
                    .unwrap_or_else(|| "apache".into());
                let bind_c = apache_bind.clone();
                let exe_c = apache_exe.clone();
                let conf_c = httpd_conf.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    if let Ok(db) = MetadataDb::open(&db_p2) {
                        if let Err(e) = persist_service_identity(
                            &db,
                            "apache",
                            &rt_c,
                            &bind_c,
                            apache_port,
                            pid,
                            &exe_c,
                            &conf_c,
                            None,
                        ) {
                            tracing::warn!(runtime_id = %rt_c, error = %e, "Apache started but identity persistence failed");
                        }
                    } else {
                        tracing::warn!(runtime_id = %rt_c, "Apache started but metadata DB could not be opened for identity persistence");
                    }
                })
                .await;
            }
            Ok(format!("Started Apache (PID {pid:?})."))
        },
        || async {
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                if let Ok(d) = manager.diagnostics(APACHE_PROCESS_ID).await
                    && d.summary.state == ProcessState::Healthy
                {
                    return Ok(format!(
                        "Apache HTTP health verified on {apache_bind}:{apache_port}."
                    ));
                }
                if Instant::now() >= deadline {
                    return Err(
                        "Timed out waiting for Apache HTTP /__localdev_health 200 OK.".into(),
                    );
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn execute_stack_stop_all(
    manager: &ProcessManager,
    paths: &StoragePaths,
    db_path: &Path,
    redactor: &SecretRedactor,
    mysql_instance: Option<(String, localdev_mysql::MysqlBuildInfo, String, u16, u64)>,
    apache_port: Option<u16>,
) -> StackOperationReport {
    let mysql_for_stop = mysql_instance.clone();
    let mysql_for_verify = mysql_instance;
    let db_p1 = db_path.to_path_buf();
    let db_p2 = db_path.to_path_buf();

    run_ordered_stop(
        || async {
            match manager.diagnostics(APACHE_PROCESS_ID).await {
                Ok(d) if d.summary.state.is_active() => {
                    let s = manager
                        .stop(APACHE_PROCESS_ID)
                        .await
                        .map_err(|e| e.to_string())?;
                    Ok(format!("Apache stopped gracefully ({:?}).", s.state))
                }
                _ => Ok("Apache was already stopped.".into()),
            }
        },
        || async {
            if let Ok(d) = manager.diagnostics(APACHE_PROCESS_ID).await
                && let Some(ref ident) = d.summary.identity
                && is_pid_alive(ident.pid)
            {
                return Err(format!("Apache PID {} is still alive.", ident.pid));
            }
            if let Some(port) = apache_port
                && is_port_in_use(port)
            {
                return Err(format!("Apache port {port} is still occupied."));
            }
            let _ = tokio::task::spawn_blocking(move || {
                if let Ok(db) = MetadataDb::open(&db_p1) {
                    let _ = db.clear_service_process_identity("apache", true);
                }
            })
            .await;
            Ok("Apache exit verified.".into())
        },
        || async {
            let Some((inst_id, mysql_info, bind, port, timeout_secs)) = mysql_for_stop else {
                return Ok("No managed MySQL instance configured.".into());
            };
            let proc_id = mysql_process_id(&inst_id);
            match manager.diagnostics(&proc_id).await {
                Ok(d) if d.summary.state.is_active() => {
                    let s = stop_managed_mysql(
                        manager,
                        paths,
                        redactor,
                        MysqlStopParams {
                            info: &mysql_info,
                            instance_id: &inst_id,
                            bind_address: &bind,
                            port,
                            graceful_timeout: Duration::from_secs(timeout_secs.clamp(15, 300)),
                            explicit_password: None,
                        },
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                    Ok(format!(
                        "MySQL '{inst_id}' stopped gracefully ({:?}).",
                        s.state
                    ))
                }
                _ => Ok(format!("MySQL '{inst_id}' was already stopped.")),
            }
        },
        || async {
            if let Some((inst_id, _, _, port, _)) = mysql_for_verify {
                let proc_id = mysql_process_id(&inst_id);
                if let Ok(d) = manager.diagnostics(&proc_id).await
                    && let Some(ref ident) = d.summary.identity
                    && is_pid_alive(ident.pid)
                {
                    return Err(format!("MySQL PID {} is still alive.", ident.pid));
                }
                if is_port_in_use(port) {
                    return Err(format!("MySQL port {port} is still occupied."));
                }
                let _ = tokio::task::spawn_blocking(move || {
                    if let Ok(db) = MetadataDb::open(&db_p2) {
                        if let Err(e) = clear_mysql_service_identity(&db, &inst_id, true) {
                            tracing::warn!(instance_id = %inst_id, error = %e, "Failed to clear mysql service identity after stop");
                        }
                    } else {
                        tracing::warn!(instance_id = %inst_id, "Metadata DB unavailable when clearing mysql identity");
                    }
                })
                .await;
                Ok(format!("MySQL port {port} released."))
            } else {
                Ok("No MySQL port to verify.".into())
            }
        },
    )
    .await
}

pub async fn build_stack_status(
    manager: &ProcessManager,
    mysql_instance: Option<(String, u16)>,
    apache_port: Option<u16>,
    recovery_outcomes: Vec<RecoveryOutcome>,
) -> StackStatus {
    let mut mysql_state = "NotStarted".to_string();
    let mut mysql_pid = None;
    let mut active_services = Vec::new();

    if let Some((ref id, _)) = mysql_instance {
        let proc_id = mysql_process_id(id);
        if let Ok(d) = manager.diagnostics(&proc_id).await {
            mysql_state = format!("{:?}", map_mysql_state(d.summary.state));
            mysql_pid = d.summary.identity.as_ref().map(|i| i.pid);
            if d.summary.state.is_active() {
                active_services.push(format!("MySQL ({id})"));
            }
        }
    }

    let mut apache_state = "NotStarted".to_string();
    let mut apache_pid = None;
    if let Ok(d) = manager.diagnostics(APACHE_PROCESS_ID).await {
        apache_state = format!("{:?}", map_apache_state(d.summary.state));
        apache_pid = d.summary.identity.as_ref().map(|i| i.pid);
        if d.summary.state.is_active() {
            active_services.push("Apache HTTP Server".into());
        }
    }

    let any_running = !active_services.is_empty();
    StackStatus {
        mysql_instance_id: mysql_instance.as_ref().map(|(id, _)| id.clone()),
        mysql_port: mysql_instance.map(|(_, p)| p),
        mysql_state,
        mysql_pid,
        apache_port,
        apache_state,
        apache_pid,
        any_running,
        active_services,
        recovery_outcomes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn start_all_enforces_mysql_then_apache_order() {
        let log = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let (l1, l2, l3, l4) = (log.clone(), log.clone(), log.clone(), log.clone());
        let report = run_ordered_start(
            || async move {
                l1.lock().unwrap().push("mysql_start");
                Ok("ok".into())
            },
            || async move {
                l2.lock().unwrap().push("mysql_verify");
                Ok("ok".into())
            },
            || async move {
                l3.lock().unwrap().push("apache_start");
                Ok("ok".into())
            },
            || async move {
                l4.lock().unwrap().push("apache_verify");
                Ok("ok".into())
            },
        )
        .await;
        assert!(report.succeeded);
        assert!(!report.partial_failure);
        assert_eq!(
            *log.lock().unwrap(),
            vec![
                "mysql_start",
                "mysql_verify",
                "apache_start",
                "apache_verify"
            ]
        );
    }

    #[tokio::test]
    async fn start_all_stops_before_apache_when_mysql_fails() {
        let log = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let (l1, l3) = (log.clone(), log.clone());
        let report = run_ordered_start(
            || async move {
                l1.lock().unwrap().push("mysql_start");
                Err("port conflict".into())
            },
            || async move { Ok("unreachable".into()) },
            || async move {
                l3.lock().unwrap().push("apache_start");
                Ok("unreachable".into())
            },
            || async move { Ok("unreachable".into()) },
        )
        .await;
        assert!(!report.succeeded);
        assert!(!report.partial_failure);
        assert_eq!(*log.lock().unwrap(), vec!["mysql_start"]);
    }

    #[tokio::test]
    async fn start_all_reports_partial_failure_when_apache_fails() {
        let report = run_ordered_start(
            || async { Ok("ok".into()) },
            || async { Ok("ok".into()) },
            || async { Err("bad httpd.conf".into()) },
            || async { Ok("unreachable".into()) },
        )
        .await;
        assert!(!report.succeeded);
        assert!(report.partial_failure);
        assert!(report.message.contains("left running safely"));
    }

    #[tokio::test]
    async fn stop_all_enforces_apache_then_mysql_and_preserves_on_failure() {
        let log = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let (l1, l2, l3, l4) = (log.clone(), log.clone(), log.clone(), log.clone());
        let ok = run_ordered_stop(
            || async move {
                l1.lock().unwrap().push("apache_stop");
                Ok("ok".into())
            },
            || async move {
                l2.lock().unwrap().push("apache_verify_stopped");
                Ok("ok".into())
            },
            || async move {
                l3.lock().unwrap().push("mysql_stop");
                Ok("ok".into())
            },
            || async move {
                l4.lock().unwrap().push("mysql_verify_stopped");
                Ok("ok".into())
            },
        )
        .await;
        assert!(ok.succeeded);
        assert_eq!(
            *log.lock().unwrap(),
            vec![
                "apache_stop",
                "apache_verify_stopped",
                "mysql_stop",
                "mysql_verify_stopped"
            ]
        );

        let mysql_fail = run_ordered_stop(
            || async { Ok("ok".into()) },
            || async { Ok("ok".into()) },
            || async { Err("shutdown timeout".into()) },
            || async { Ok("unreachable".into()) },
        )
        .await;
        assert!(!mysql_fail.succeeded);
        assert!(mysql_fail.partial_failure);
        assert!(mysql_fail.message.contains("NOT force-killed"));

        let apache_fail = run_ordered_stop(
            || async { Err("event missing".into()) },
            || async { Ok("unreachable".into()) },
            || async { Err("must not run".into()) },
            || async { Ok("unreachable".into()) },
        )
        .await;
        assert!(!apache_fail.succeeded);
        assert!(!apache_fail.partial_failure);
        assert!(apache_fail.steps.len() == 1);
    }
}
