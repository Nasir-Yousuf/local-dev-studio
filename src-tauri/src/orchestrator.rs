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
use localdev_nginx::{NGINX_PROCESS_ID, map_process_state as map_nginx_state};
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
    #[serde(default)]
    pub mysql_auto_port_from: Option<u16>,
    pub mysql_state: String,
    pub mysql_pid: Option<u32>,
    pub apache_port: Option<u16>,
    #[serde(default)]
    pub apache_auto_port_from: Option<u16>,
    pub apache_state: String,
    pub apache_pid: Option<u32>,
    #[serde(default)]
    pub nginx_port: Option<u16>,
    #[serde(default)]
    pub nginx_auto_port_from: Option<u16>,
    #[serde(default)]
    pub nginx_state: String,
    #[serde(default)]
    pub nginx_pid: Option<u32>,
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

/// Decides whether the legacy singleton `services["mysql"]` slot may be updated by `runtime_id`.
/// Uses full persisted-identity verification (`verify_persisted_identity`) rather than PID alone
/// (M1.1-R5): reclaims the slot when empty, owned by `runtime_id`, stopped, stale, or mismatched
/// (e.g. PID reused by an unrelated process), while remaining fail-safe on `Reattached` or
/// `OrphanedUnknown`.
pub fn should_update_mysql_singleton(existing: Option<&ServiceDbRow>, runtime_id: &str) -> bool {
    let Some(existing) = existing else {
        return true;
    };
    if existing.runtime_id.as_deref() == Some(runtime_id) {
        return true;
    }
    let rec = PersistedProcessRecord {
        service_name: existing.name.clone(),
        runtime_id: existing.runtime_id.clone(),
        pid: existing.last_pid,
        creation_time_100ns: existing
            .last_pid_start_time
            .as_deref()
            .and_then(|s| s.parse::<u64>().ok()),
        exe_path: existing.exe_path.clone(),
        config_path: existing.config_path.clone(),
        data_dir: existing.data_dir.clone(),
    };
    matches!(
        verify_persisted_identity(&rec).status,
        RecoveryStatus::Stopped | RecoveryStatus::StalePid | RecoveryStatus::IdentityMismatch
    )
}

/// Atomically clears recovery identity for a single MySQL instance **without** erasing another
/// running instance's entry. Legacy singleton `services["mysql"]` is cleared only if its
/// `runtime_id` matches `instance_id` (M1-R1 / M1.1-R2).
pub fn clear_mysql_service_identity(
    db: &mut MetadataDb,
    instance_id: &str,
    clean_stop: bool,
) -> Result<(), String> {
    db.clear_mysql_process_identity_tx(instance_id, clean_stop)
        .map(|_| ())
        .map_err(|e| format!("Failed to clear mysql instance identity '{instance_id}': {e}"))
}

#[allow(clippy::too_many_arguments)]
pub fn persist_service_identity(
    db: &mut MetadataDb,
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
    let exe_str = exe_path.display().to_string();
    let conf_str = config_path.display().to_string();

    let row = ServiceDbRow {
        name: service_name.to_string(),
        desired_port: port,
        bind_address: bind_address.into(),
        auto_start: false,
        last_clean_stop_at: None,
        last_pid: Some(pid),
        last_pid_start_time: Some(start_time.clone()),
        exe_path: Some(exe_str.clone()),
        runtime_id: Some(runtime_id.into()),
        config_path: Some(conf_str.clone()),
        data_dir: data_dir.map(|p| p.display().to_string()),
    };

    if service_name == "mysql" {
        // Atomically update canonical `mysql_instances` row and conditionally claim legacy
        // singleton `services["mysql"]` within one SQLite transaction (M1.1-R1 / M1.1-R5).
        db.persist_mysql_process_identity_tx(
            &row,
            runtime_id,
            pid,
            &start_time,
            &exe_str,
            &conf_str,
            |existing| should_update_mysql_singleton(existing, runtime_id),
        )
        .map_err(|e| {
            let msg = format!("Failed to persist mysql instance identity '{runtime_id}': {e}");
            tracing::warn!(%msg);
            msg
        })?;
        return Ok(());
    }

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
) -> Result<Vec<RecoveryOutcome>, String> {
    let db_path_buf = db_path.to_path_buf();
    let services = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path_buf)
            .map_err(|e| format!("Failed to open metadata DB for crash recovery: {e}"))?;
        let mut out = db
            .list_services()
            .map_err(|e| format!("Failed to query persisted service identities: {e}"))?;
        // Include every per-instance MySQL identity not already covered by `services["mysql"]`.
        let covered_mysql_id = out
            .iter()
            .find(|s| s.name == "mysql" && s.last_pid.is_some())
            .and_then(|s| s.runtime_id.clone());
        let mysql_rows = db
            .list_mysql_process_identities()
            .map_err(|e| format!("Failed to query persisted MySQL instance identities: {e}"))?;
        for m in mysql_rows {
            if m.runtime_id != covered_mysql_id {
                out.push(m);
            }
        }
        Ok::<_, String>(out)
    })
    .await
    .map_err(|e| format!("Crash recovery metadata task failed: {e}"))??;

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
            let cleanup_res = tokio::task::spawn_blocking(move || {
                let mut db = MetadataDb::open(&db_p)
                    .map_err(|e| format!("Failed to open metadata DB to clear stale PID: {e}"))?;
                if !svc_name.starts_with("mysql:") {
                    db.clear_service_process_identity(&svc_name, false)
                        .map_err(|e| format!("Failed to clear stale service '{svc_name}': {e}"))?;
                }
                if is_mysql_service_name(&svc_name)
                    && let Some(id) = mysql_id
                {
                    clear_mysql_service_identity(&mut db, &id, false)?;
                }
                Ok::<_, String>(())
            })
            .await;
            match cleanup_res {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    tracing::warn!(service = %svc.name, error = %e, "Failed to clear stale recovery identity");
                    outcome
                        .detail
                        .push_str(&format!(" (Warning: stale metadata cleanup failed: {e})"));
                }
                Err(e) => {
                    tracing::warn!(service = %svc.name, error = %e, "Stale recovery cleanup task failed");
                    outcome.detail.push_str(&format!(
                        " (Warning: stale metadata cleanup task failed: {e})"
                    ));
                }
            }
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
    Ok(outcomes)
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
    run_mysql_spawn_and_persist_flow(
        &inst_id,
        &mysql_bind,
        mysql_port,
        &data_dir,
        &mysql_exe,
        &my_ini,
        &db_p1,
        || async {
            start_managed_mysql(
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
            .map_err(|e| e.to_string())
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
            if let Err(e) = crate::commands::mysql::ensure_mysql_root_password_rotated_if_needed(
                manager,
                paths,
                &mysql_info,
                &inst_id,
                &mysql_bind,
                mysql_port,
                &data_dir,
                redactor,
            )
            .await
            {
                return Err(e.message);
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
                let persist_res = tokio::task::spawn_blocking(move || {
                    let mut db = MetadataDb::open(&db_p2).map_err(|e| {
                        format!("Metadata DB could not be opened: {e}")
                    })?;
                    persist_service_identity(
                        &mut db,
                        "apache",
                        &rt_c,
                        &bind_c,
                        apache_port,
                        pid,
                        &exe_c,
                        &conf_c,
                        None,
                    )
                })
                .await
                .map_err(|e| format!("Identity persistence task failed: {e}"))?;
                if let Err(e) = persist_res {
                    tracing::warn!(error = %e, "Apache started but identity persistence failed");
                    return Err(format!(
                        "Apache started (PID {pid}) and remains running, but persisting crash-recovery identity failed: {e}"
                    ));
                }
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

/// Core spawn-and-persist orchestration for `execute_stack_start_all`, parameterized only over
/// the service-step futures so MySQL post-spawn identity persistence failure can be tested
/// end-to-end with a real benign child process and isolated metadata DB path (M2-SEC-6 C3).
#[allow(clippy::too_many_arguments)]
async fn run_mysql_spawn_and_persist_flow<SM, SMFut, VM, VMFut, SA, SAFut, VA, VAFut>(
    inst_id: &str,
    mysql_bind: &str,
    mysql_port: u16,
    data_dir: &Path,
    mysql_exe: &Path,
    my_ini: &Path,
    db_path: &Path,
    mysql_spawn: SM,
    mysql_verify: VM,
    apache_start: SA,
    apache_verify: VA,
) -> StackOperationReport
where
    SM: FnOnce() -> SMFut,
    SMFut: std::future::Future<Output = Result<localdev_process::ProcessSummary, String>>,
    VM: FnOnce() -> VMFut,
    VMFut: std::future::Future<Output = Result<String, String>>,
    SA: FnOnce() -> SAFut,
    SAFut: std::future::Future<Output = Result<String, String>>,
    VA: FnOnce() -> VAFut,
    VAFut: std::future::Future<Output = Result<String, String>>,
{
    // Tracks whether MySQL was spawned before a subsequent persistence failure so
    // `partial_failure` accurately reflects a live running MySQL process (M1.2-R2).
    let mysql_spawned = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mysql_spawned_c = mysql_spawned.clone();
    let db_p1 = db_path.to_path_buf();
    let exe_c = mysql_exe.to_path_buf();
    let ini_c = my_ini.to_path_buf();
    let dd_c = data_dir.to_path_buf();
    let id_c = inst_id.to_string();
    let bind_c = mysql_bind.to_string();

    let mut report = run_ordered_start(
        || async move {
            let summary = mysql_spawn().await?;
            mysql_spawned_c.store(true, std::sync::atomic::Ordering::SeqCst);
            let pid = summary.identity.as_ref().map(|i| i.pid);
            if let Some(pid) = pid {
                let persist_res = tokio::task::spawn_blocking(move || {
                    let mut db = MetadataDb::open(&db_p1)
                        .map_err(|e| format!("Metadata DB could not be opened: {e}"))?;
                    persist_service_identity(
                        &mut db,
                        "mysql",
                        &id_c,
                        &bind_c,
                        mysql_port,
                        pid,
                        &exe_c,
                        &ini_c,
                        Some(&dd_c),
                    )
                })
                .await
                .map_err(|e| format!("Identity persistence task failed: {e}"))?;
                if let Err(e) = persist_res {
                    tracing::warn!(instance_id = %inst_id, error = %e, "MySQL started but identity persistence failed");
                    return Err(format!(
                        "MySQL '{inst_id}' started (PID {pid}) and remains running, but persisting crash-recovery identity failed: {e}"
                    ));
                }
            }
            Ok(format!("Started MySQL '{inst_id}' (PID {pid:?})."))
        },
        mysql_verify,
        apache_start,
        apache_verify,
    )
    .await;
    finalize_start_all_report(
        &mut report,
        mysql_spawned.load(std::sync::atomic::Ordering::SeqCst),
    );
    report
}

/// Ensures `report.partial_failure` accurately reflects a live running MySQL process if
/// `mysql_start` spawned MySQL before a subsequent step (e.g. identity persistence) failed.
pub fn finalize_start_all_report(report: &mut StackOperationReport, mysql_spawned: bool) {
    if !report.succeeded && mysql_spawned {
        report.partial_failure = true;
    }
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
            let clear_res = tokio::task::spawn_blocking(move || {
                let db = MetadataDb::open(&db_p1)
                    .map_err(|e| format!("Metadata DB could not be opened: {e}"))?;
                db.clear_service_process_identity("apache", true)
                    .map_err(|e| format!("{e}"))
            })
            .await
            .map_err(|e| format!("Apache exited, but identity clear task failed: {e}"))?;
            if let Err(e) = clear_res {
                tracing::warn!(error = %e, "Apache exited, but clearing recovery identity failed");
                return Err(format!(
                    "Apache exited and port released, but clearing crash-recovery identity failed: {e}"
                ));
            }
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
                let clear_res = tokio::task::spawn_blocking(move || {
                    let mut db = MetadataDb::open(&db_p2)
                        .map_err(|e| format!("Metadata DB could not be opened: {e}"))?;
                    clear_mysql_service_identity(&mut db, &inst_id, true)
                })
                .await
                .map_err(|e| format!("MySQL exited, but identity clear task failed: {e}"))?;
                if let Err(e) = clear_res {
                    tracing::warn!(error = %e, "MySQL exited, but clearing recovery identity failed");
                    return Err(format!(
                        "MySQL exited and port released, but clearing crash-recovery identity failed: {e}"
                    ));
                }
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

    let mut nginx_state = "NotStarted".to_string();
    let mut nginx_pid = None;
    if let Ok(d) = manager.diagnostics(NGINX_PROCESS_ID).await {
        nginx_state = format!("{:?}", map_nginx_state(d.summary.state));
        nginx_pid = d.summary.identity.as_ref().map(|i| i.pid);
        if d.summary.state.is_active() {
            active_services.push("Nginx Web Server".into());
        }
    }

    let any_running = !active_services.is_empty();
    StackStatus {
        mysql_instance_id: mysql_instance.as_ref().map(|(id, _)| id.clone()),
        mysql_port: mysql_instance.map(|(_, p)| p),
        mysql_auto_port_from: None,
        mysql_state,
        mysql_pid,
        apache_port,
        apache_auto_port_from: None,
        apache_state,
        apache_pid,
        nginx_port: None,
        nginx_auto_port_from: None,
        nginx_state,
        nginx_pid,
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

    #[test]
    fn finalize_start_all_report_sets_partial_failure_only_when_mysql_spawned() {
        let mut pre_spawn = StackOperationReport {
            operation: "start_all".into(),
            succeeded: false,
            partial_failure: false,
            steps: vec![],
            message: "port conflict before spawn".into(),
        };
        finalize_start_all_report(&mut pre_spawn, false);
        assert!(!pre_spawn.partial_failure);

        let mut post_spawn_persist_err = StackOperationReport {
            operation: "start_all".into(),
            succeeded: false,
            partial_failure: false,
            steps: vec![],
            message: "MySQL started (PID 123) and remains running, persistence failed".into(),
        };
        finalize_start_all_report(&mut post_spawn_persist_err, true);
        assert!(post_spawn_persist_err.partial_failure);
    }

    #[tokio::test]
    async fn c3_mysql_post_spawn_identity_persistence_failure_reports_partial_and_preserves_process()
     {
        use localdev_process::{ProcessSpec, RestartPolicy, ShutdownStrategy};
        use localdev_win::windows_system32_dir;

        let tmp = tempfile::tempdir().unwrap();
        // Existing directory passed as `db_path` forces real `MetadataDb::open` failure post-spawn!
        let bad_db_path = tmp.path().join("db_is_a_directory");
        std::fs::create_dir_all(&bad_db_path).unwrap();
        let fake_data_dir = tmp.path().join("isolated_mysql_data");
        std::fs::create_dir_all(&fake_data_dir).unwrap();
        let fake_ini = tmp.path().join("my.ini");
        std::fs::write(&fake_ini, "[mysqld]\n").unwrap();

        let sys32 = windows_system32_dir().unwrap();
        let ping_exe = sys32.join("PING.EXE");
        let proc_id = "mysql-c3-test".to_string();
        let mgr = ProcessManager::new(SecretRedactor::new());

        let mut spec = ProcessSpec::new(&proc_id, "C3 Benign Test Process", ping_exe.clone());
        spec.args = vec!["-n".into(), "15".into(), "127.0.0.1".into()];
        spec.restart_policy = RestartPolicy::Never;
        spec.shutdown_strategy = ShutdownStrategy::StandardClose;
        // Mirror MySQL's exact safety flags: never force-kill or kill on job close!
        spec.kill_on_job_close = false;
        spec.allow_force_kill_on_timeout = false;
        mgr.register(spec, None).await.unwrap();

        let apache_called = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let apache_called_c = apache_called.clone();
        let spawned_pid = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let spawned_pid_c = spawned_pid.clone();

        let report = run_mysql_spawn_and_persist_flow(
            "c3-test",
            "127.0.0.1",
            3399,
            &fake_data_dir,
            &ping_exe,
            &fake_ini,
            &bad_db_path,
            || async {
                let summary = mgr.start(&proc_id).await.map_err(|e| e.to_string())?;
                if let Some(ref ident) = summary.identity {
                    spawned_pid_c.store(ident.pid, std::sync::atomic::Ordering::SeqCst);
                }
                Ok(summary)
            },
            || async { Err("mysql_verify must not run".into()) },
            || async move {
                apache_called_c.store(true, std::sync::atomic::Ordering::SeqCst);
                Err("apache_start must not run".into())
            },
            || async { Err("apache_verify must not run".into()) },
        )
        .await;

        let pid = spawned_pid.load(std::sync::atomic::Ordering::SeqCst);
        assert!(
            pid > 0,
            "controlled test process must have spawned with real PID"
        );
        assert!(
            !report.succeeded,
            "must not report full success on persistence failure"
        );
        assert!(
            report.partial_failure,
            "partial_failure MUST be true when process spawned before persistence failed"
        );
        assert!(
            report.message.contains(&pid.to_string())
                && report.message.contains("remains running")
                && report
                    .message
                    .contains("persisting crash-recovery identity failed"),
            "unexpected report message: {}",
            report.message
        );
        assert!(
            !apache_called.load(std::sync::atomic::Ordering::SeqCst),
            "Apache must NOT start after MySQL persistence failure"
        );
        assert_eq!(report.steps.len(), 1);
        assert_eq!(report.steps[0].step, "mysql_start");
        assert!(!report.steps[0].succeeded);

        // Process MUST remain tracked & alive in ProcessManager (never silently force-killed).
        let diag = mgr.diagnostics(&proc_id).await.unwrap();
        assert!(
            diag.summary.state.is_active(),
            "spawned process must remain active (not force-killed), got {:?}",
            diag.summary.state
        );
        assert!(
            bad_db_path.is_dir() && std::fs::read_dir(&bad_db_path).unwrap().count() == 0,
            "no database file or identity may be falsely persisted in bad_db_path"
        );

        // Safe test-only cleanup of the benign PING.EXE child process (never touches MySQL).
        let _ = std::process::Command::new(sys32.join("taskkill.exe"))
            .args(["/PID", &pid.to_string(), "/F"])
            .status();
        let _ = mgr.unregister(&proc_id).await;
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
