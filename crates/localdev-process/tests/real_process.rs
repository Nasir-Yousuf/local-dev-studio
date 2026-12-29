use std::net::TcpListener;
use std::path::PathBuf;
use std::time::Duration;

use localdev_core::SecretRedactor;
use localdev_process::{
    HealthCheckConfig, ProcessError, ProcessManager, ProcessSpec, ProcessState, RestartPolicy,
    ShutdownStrategy,
};
use localdev_win::{capture_process_identity, is_pid_alive, terminate_verified_process};

fn fixture_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_proc-fixture"))
}

fn free_ephemeral_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral");
    l.local_addr().unwrap().port()
}

async fn wait_for_state(
    mgr: &ProcessManager,
    id: &str,
    expected: ProcessState,
    timeout: Duration,
) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    while tokio::time::Instant::now() < deadline {
        if let Ok(diag) = mgr.diagnostics(id).await
            && diag.summary.state == expected
        {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    false
}

#[tokio::test]
async fn starts_captures_redacted_output_and_stops_gracefully() {
    let redactor = SecretRedactor::new();
    let mgr = ProcessManager::new(redactor);

    let mut spec = ProcessSpec::new("echo-test", "Echo Fixture", fixture_exe());
    spec.args = vec!["echo-quit".into()];
    spec.env
        .insert("DB_PASSWORD".into(), "CANARY_PROC_SECRET_99".into());
    spec.shutdown_strategy = ShutdownStrategy::StdinLine {
        line: "quit".into(),
    };
    spec.shutdown_timeout_ms = 3_000;

    mgr.register(spec, None).await.unwrap();
    let started = mgr.start("echo-test").await.unwrap();
    // Freshly spawned process MUST be Running, never automatically Healthy.
    assert_eq!(started.state, ProcessState::Running);
    assert!(started.identity.is_some());
    assert!(started.startup_duration_ms.is_some());

    tokio::time::sleep(Duration::from_millis(120)).await;
    let stopped = mgr.stop("echo-test").await.unwrap();
    assert_eq!(stopped.state, ProcessState::Stopped);
    assert_eq!(stopped.exit_code, Some(0));
    assert!(stopped.shutdown_duration_ms.is_some());

    let diag = mgr.diagnostics("echo-test").await.unwrap();
    assert!(
        diag.stdout_lines
            .iter()
            .any(|l| l.contains("fixture-ready"))
    );
    assert!(
        diag.stderr_lines
            .iter()
            .any(|l| l.contains("fixture-stderr-ok"))
    );
    assert!(
        !diag
            .stdout_lines
            .iter()
            .any(|l| l.contains("CANARY_PROC_SECRET_99")),
        "sensitive env var leaked into stdout buffer: {:?}",
        diag.stdout_lines
    );
    assert!(diag.transitions.len() >= 3);
}

#[tokio::test]
async fn rejects_invalid_executable_and_arguments() {
    let mgr = ProcessManager::new(SecretRedactor::new());

    let bad_exe = ProcessSpec::new(
        "bad-exe",
        "Bad Exe",
        PathBuf::from(r"C:\definitely\missing\binary.exe"),
    );
    assert!(matches!(
        mgr.register(bad_exe, None).await,
        Err(ProcessError::InvalidConfig(_))
    ));

    let mut bad_arg = ProcessSpec::new("bad-arg", "Bad Arg", fixture_exe());
    bad_arg.args = vec!["evil\0arg".into()];
    assert!(matches!(
        mgr.register(bad_arg, None).await,
        Err(ProcessError::InvalidConfig(_))
    ));
}

#[tokio::test]
async fn shutdown_timeout_force_kills_owned_process_when_allowed() {
    let mgr = ProcessManager::new(SecretRedactor::new());
    let mut spec = ProcessSpec::new("hang-kill", "Hang Killable", fixture_exe());
    spec.args = vec!["hang".into()];
    spec.shutdown_timeout_ms = 250;
    spec.allow_force_kill_on_timeout = true;

    mgr.register(spec, None).await.unwrap();
    let started = mgr.start("hang-kill").await.unwrap();
    let pid = started.identity.unwrap().pid;

    let stopped = mgr.stop("hang-kill").await.unwrap();
    assert_eq!(stopped.state, ProcessState::Stopped);
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(!is_pid_alive(pid));
}

#[tokio::test]
async fn shutdown_timeout_preserves_process_when_force_kill_disabled() {
    let mgr = ProcessManager::new(SecretRedactor::new());
    let mut spec = ProcessSpec::new("hang-safe", "Hang Protected", fixture_exe());
    spec.args = vec!["hang".into()];
    spec.shutdown_timeout_ms = 250;
    spec.kill_on_job_close = false;
    spec.allow_force_kill_on_timeout = false;

    mgr.register(spec, None).await.unwrap();
    let started = mgr.start("hang-safe").await.unwrap();
    let identity = started.identity.unwrap();

    let err = mgr.stop("hang-safe").await.unwrap_err();
    assert!(matches!(err, ProcessError::ShutdownTimeout { .. }));

    // Process MUST still be alive AND stay active (`Degraded`), blocking duplicate `start()` and
    // `unregister()` because force-kill is explicitly disabled (MySQL safety mode — HIGH-6).
    assert!(is_pid_alive(identity.pid));
    let diag = mgr.diagnostics("hang-safe").await.unwrap();
    assert_eq!(diag.summary.state, ProcessState::Degraded);
    assert!(diag.summary.state.is_active());
    assert!(diag.summary.last_failure_reason.is_some());
    assert!(matches!(
        mgr.start("hang-safe").await,
        Err(ProcessError::InvalidTransition { .. })
    ));
    assert!(matches!(
        mgr.unregister("hang-safe").await,
        Err(ProcessError::StillActive(_))
    ));

    // Explicit test cleanup using verified identity — respawned monitor_loop must detect exit.
    terminate_verified_process(&identity, 0).unwrap();
    assert!(
        wait_for_state(
            &mgr,
            "hang-safe",
            ProcessState::Stopped,
            Duration::from_millis(3000),
        )
        .await,
        "respawned monitor_loop should detect exit after timeout"
    );
}

#[tokio::test]
async fn detects_unexpected_crash_and_applies_bounded_restart_policy() {
    let mgr = ProcessManager::new(SecretRedactor::new());
    let mut spec = ProcessSpec::new("crash-retry", "Crash Retry", fixture_exe());
    spec.args = vec!["crash".into(), "42".into()];
    spec.restart_policy = RestartPolicy::OnFailure {
        max_retries: 2,
        backoff_ms: 80,
    };

    mgr.register(spec, None).await.unwrap();
    mgr.start("crash-retry").await.unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let diag = mgr.diagnostics("crash-retry").await.unwrap();
        if diag.summary.restart_count == 2 && diag.summary.state == ProcessState::Crashed {
            assert_eq!(diag.summary.exit_code, Some(42));
            assert!(diag.summary.last_failure_reason.is_some());
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for bounded restarts; last={:?}",
            diag.summary
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }

    // Confirm it does not keep restarting past max_retries.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let final_diag = mgr.diagnostics("crash-retry").await.unwrap();
    assert_eq!(final_diag.summary.restart_count, 2);
}

#[tokio::test]
async fn tcp_health_check_transitions_healthy_on_live_port_and_restarts() {
    let port = free_ephemeral_port();
    let mgr = ProcessManager::new(SecretRedactor::new());

    let mut spec = ProcessSpec::new("tcp-health", "TCP Health", fixture_exe());
    spec.args = vec!["tcp-listen".into(), port.to_string()];
    spec.shutdown_strategy = ShutdownStrategy::StdinLine {
        line: "quit".into(),
    };
    spec.expected_port = Some(port);

    let mut hc = HealthCheckConfig::tcp_port("127.0.0.1", port);
    hc.startup_grace_ms = 0;
    hc.interval_ms = 80;
    hc.failure_threshold = 2;
    hc.success_threshold = 1;

    mgr.register(spec, Some(hc)).await.unwrap();
    mgr.start("tcp-health").await.unwrap();

    assert!(
        wait_for_state(
            &mgr,
            "tcp-health",
            ProcessState::Healthy,
            Duration::from_secs(4)
        )
        .await,
        "expected TCP worker to become Healthy"
    );

    let restarted = mgr.restart("tcp-health").await.unwrap();
    assert_eq!(restarted.state, ProcessState::Running);
    assert!(
        wait_for_state(
            &mgr,
            "tcp-health",
            ProcessState::Healthy,
            Duration::from_secs(4)
        )
        .await,
        "expected restarted TCP worker to become Healthy again"
    );

    let stopped = mgr.stop("tcp-health").await.unwrap();
    assert_eq!(stopped.state, ProcessState::Stopped);
}

#[tokio::test]
async fn failing_tcp_health_check_transitions_running_to_degraded() {
    let closed_port = free_ephemeral_port();
    let mgr = ProcessManager::new(SecretRedactor::new());

    let mut spec = ProcessSpec::new("tcp-degraded", "TCP Degraded", fixture_exe());
    spec.args = vec!["echo-quit".into()];
    spec.shutdown_strategy = ShutdownStrategy::StdinLine {
        line: "quit".into(),
    };

    let mut hc = HealthCheckConfig::tcp_port("127.0.0.1", closed_port);
    hc.startup_grace_ms = 0;
    hc.interval_ms = 60;
    hc.timeout_ms = 200;
    hc.failure_threshold = 2;

    mgr.register(spec, Some(hc)).await.unwrap();
    mgr.start("tcp-degraded").await.unwrap();

    assert!(
        wait_for_state(
            &mgr,
            "tcp-degraded",
            ProcessState::Degraded,
            Duration::from_secs(5)
        )
        .await,
        "expected process with unreachable TCP probe to become Degraded"
    );
    assert_eq!(
        mgr.stop("tcp-degraded").await.unwrap().state,
        ProcessState::Stopped
    );
}

#[tokio::test]
async fn http_health_check_transitions_running_to_healthy() {
    let port = free_ephemeral_port();
    let mgr = ProcessManager::new(SecretRedactor::new());

    let mut spec = ProcessSpec::new("http-health", "HTTP Health", fixture_exe());
    spec.args = vec!["http-serve".into(), port.to_string()];
    spec.shutdown_strategy = ShutdownStrategy::StdinLine {
        line: "quit".into(),
    };

    let mut hc = HealthCheckConfig::http_get("127.0.0.1", port, "/health", 200);
    hc.startup_grace_ms = 0;
    hc.interval_ms = 80;
    hc.failure_threshold = 2;
    hc.success_threshold = 1;

    mgr.register(spec, Some(hc)).await.unwrap();
    mgr.start("http-health").await.unwrap();

    assert!(
        wait_for_state(
            &mgr,
            "http-health",
            ProcessState::Healthy,
            Duration::from_secs(4)
        )
        .await,
        "expected HTTP worker to become Healthy"
    );
    assert_eq!(
        mgr.stop("http-health").await.unwrap().state,
        ProcessState::Stopped
    );
}

#[tokio::test]
async fn port_conflict_fails_without_killing_external_listener() {
    let external = TcpListener::bind("127.0.0.1:0").expect("bind external");
    let port = external.local_addr().unwrap().port();

    let mgr = ProcessManager::new(SecretRedactor::new());
    let mut spec = ProcessSpec::new("conflict-proc", "Conflict", fixture_exe());
    spec.args = vec!["echo-quit".into()];
    spec.expected_port = Some(port);

    mgr.register(spec, None).await.unwrap();
    let err = mgr.start("conflict-proc").await.unwrap_err();
    assert!(matches!(err, ProcessError::PortConflict { port: p, .. } if p == port));

    // External listener must remain alive and untouched.
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
    drop(external);
}

#[tokio::test]
async fn job_object_cleans_up_grandchild_process_on_stop() {
    let mgr = ProcessManager::new(SecretRedactor::new());
    let mut spec = ProcessSpec::new("grandchild", "Grandchild Tree", fixture_exe());
    spec.args = vec!["spawn-grandchild".into()];
    spec.shutdown_timeout_ms = 250;
    spec.kill_on_job_close = true;
    spec.allow_force_kill_on_timeout = true;

    mgr.register(spec, None).await.unwrap();
    mgr.start("grandchild").await.unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    let grandchild_pid = loop {
        let diag = mgr.diagnostics("grandchild").await.unwrap();
        if let Some(pid) = diag
            .stdout_lines
            .iter()
            .find_map(|l| l.strip_prefix("grandchild-pid:"))
            .and_then(|s| s.trim().parse::<u32>().ok())
        {
            break pid;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "grandchild pid not emitted"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    };

    let grandchild_id = capture_process_identity(grandchild_pid).expect("capture grandchild");
    let diag = mgr.diagnostics("grandchild").await.unwrap();
    assert!(
        diag.summary.job_active_processes.unwrap_or(0) >= 2,
        "expected parent + grandchild inside Job Object, got {:?}",
        diag.summary.job_active_processes
    );

    let stopped = mgr.stop("grandchild").await.unwrap();
    assert_eq!(stopped.state, ProcessState::Stopped);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(
        !is_pid_alive(grandchild_id.pid),
        "grandchild process should be terminated by job"
    );
}

#[tokio::test]
async fn cancel_interrupts_graceful_shutdown_wait() {
    let mgr = ProcessManager::new(SecretRedactor::new());
    let mut spec = ProcessSpec::new("cancel-stop", "Cancel Stop", fixture_exe());
    spec.args = vec!["hang".into()];
    spec.shutdown_timeout_ms = 10_000;
    spec.kill_on_job_close = true;
    spec.allow_force_kill_on_timeout = true;

    mgr.register(spec, None).await.unwrap();
    let started = mgr.start("cancel-stop").await.unwrap();
    let identity = started.identity.unwrap();

    let mgr_cancel = mgr.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(120)).await;
        let _ = mgr_cancel.cancel("cancel-stop").await;
    });

    let err = mgr.stop("cancel-stop").await.unwrap_err();
    assert!(matches!(err, ProcessError::Cancelled(_)));
    let diag = mgr.diagnostics("cancel-stop").await.unwrap();
    assert_eq!(diag.summary.state, ProcessState::Degraded);
    assert!(diag.summary.state.is_active());
    assert!(matches!(
        mgr.unregister("cancel-stop").await,
        Err(ProcessError::StillActive(_))
    ));

    // Clean up test child safely using verified identity; respawned monitor observes exit.
    terminate_verified_process(&identity, 0).unwrap();
    assert!(
        wait_for_state(
            &mgr,
            "cancel-stop",
            ProcessState::Stopped,
            Duration::from_millis(3000),
        )
        .await,
        "respawned monitor_loop should detect exit after cancelled stop"
    );
}

#[tokio::test]
async fn graceful_command_spawn_failure_surfaces_reason_and_keeps_process_degraded() {
    let tmp = tempfile::tempdir().unwrap();
    let gone_exe = tmp.path().join("vanished-shutdown.exe");
    std::fs::write(&gone_exe, b"placeholder").unwrap();

    let mgr = ProcessManager::new(SecretRedactor::new());
    let mut spec = ProcessSpec::new("graceful-cmd-fail", "Graceful Cmd Fail", fixture_exe());
    spec.args = vec!["hang".into()];
    spec.shutdown_timeout_ms = 200;
    spec.kill_on_job_close = false;
    spec.allow_force_kill_on_timeout = false;
    spec.shutdown_strategy = localdev_process::ShutdownStrategy::GracefulCommand {
        executable: gone_exe.clone(),
        args: vec![],
    };

    mgr.register(spec, None).await.unwrap();
    let started = mgr.start("graceful-cmd-fail").await.unwrap();
    let identity = started.identity.unwrap();

    // Remove the helper executable after registration so spawn fails at stop time.
    std::fs::remove_file(&gone_exe).unwrap();

    let err = mgr.stop("graceful-cmd-fail").await.unwrap_err();
    assert!(matches!(err, ProcessError::ShutdownTimeout { .. }));
    let diag = mgr.diagnostics("graceful-cmd-fail").await.unwrap();
    assert_eq!(diag.summary.state, ProcessState::Degraded);
    assert!(
        diag.summary
            .last_failure_reason
            .as_deref()
            .is_some_and(|m| m.contains("Graceful command failed to start"))
    );

    terminate_verified_process(&identity, 0).unwrap();
    assert!(
        wait_for_state(
            &mgr,
            "graceful-cmd-fail",
            ProcessState::Stopped,
            Duration::from_millis(3000),
        )
        .await,
        "monitor should transition to Stopped after exit"
    );
}

#[tokio::test]
async fn passing_health_probe_cannot_overwrite_stop_timeout_degraded_state() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    let mgr = ProcessManager::new(SecretRedactor::new());
    let mut spec = ProcessSpec::new("mysql-m1r2", "MySQL M1-R2", fixture_exe());
    spec.args = vec!["hang".into()];
    spec.shutdown_timeout_ms = 200;
    spec.kill_on_job_close = false;
    spec.allow_force_kill_on_timeout = false;

    let health = HealthCheckConfig {
        kind: localdev_process::HealthCheckKind::TcpPort {
            host: "127.0.0.1".into(),
            port,
        },
        interval_ms: 50,
        timeout_ms: 200,
        startup_grace_ms: 0,
        success_threshold: 1,
        failure_threshold: 1,
    };

    mgr.register(spec, Some(health)).await.unwrap();
    let started = mgr.start("mysql-m1r2").await.unwrap();
    let identity = started.identity.unwrap();
    assert!(
        wait_for_state(
            &mgr,
            "mysql-m1r2",
            ProcessState::Healthy,
            Duration::from_millis(3000),
        )
        .await,
        "process should become Healthy before stop timeout"
    );

    let err = mgr.stop("mysql-m1r2").await.unwrap_err();
    assert!(matches!(err, ProcessError::ShutdownTimeout { .. }));
    assert_eq!(
        mgr.diagnostics("mysql-m1r2").await.unwrap().summary.state,
        ProcessState::Degraded
    );

    // Wait across multiple passing TCP probe ticks — state MUST stay Degraded (M1-R2)!
    tokio::time::sleep(Duration::from_millis(350)).await;
    assert_eq!(
        mgr.diagnostics("mysql-m1r2").await.unwrap().summary.state,
        ProcessState::Degraded,
        "health probe must NOT flip stop-timed-out Degraded back to Healthy"
    );

    drop(listener);
    terminate_verified_process(&identity, 0).unwrap();
    assert!(
        wait_for_state(
            &mgr,
            "mysql-m1r2",
            ProcessState::Stopped,
            Duration::from_millis(3000),
        )
        .await,
        "monitor should still detect clean exit"
    );
}
