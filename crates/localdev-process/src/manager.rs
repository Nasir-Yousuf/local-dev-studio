use std::collections::{BTreeMap, VecDeque};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use localdev_core::SecretRedactor;
use localdev_win::{
    CREATE_NO_WINDOW, JobObject, ProcessIdentity, capture_process_identity,
    list_listening_tcp_ports, signal_named_event, terminate_verified_process,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, RwLock};
use tokio_util::sync::CancellationToken;

use crate::config::{ProcessSpec, RestartPolicy, ShutdownStrategy, is_sensitive_env_key};
use crate::diagnostics::{
    HealthSnapshot, ProcessDiagnostics, ProcessSummary, SequencedLogLine, StateTransition,
};
use crate::error::ProcessError;
use crate::health::{HealthCheckConfig, HealthEvaluator, HealthOutcome, run_health_probe};
use crate::state::ProcessState;

const MAX_TRANSITIONS: usize = 100;

struct ManagedEntry {
    spec: ProcessSpec,
    health_config: Option<HealthCheckConfig>,
    state: ProcessState,
    identity: Option<ProcessIdentity>,
    job: Option<Arc<JobObject>>,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    exit_code: Option<i32>,
    restart_count: u32,
    startup_duration_ms: Option<u64>,
    shutdown_duration_ms: Option<u64>,
    last_failure_reason: Option<String>,
    last_health: Option<HealthSnapshot>,
    stdout: VecDeque<String>,
    stderr: VecDeque<String>,
    log_entries: VecDeque<SequencedLogLine>,
    next_log_seq: u64,
    transitions: VecDeque<StateTransition>,
    stop_requested: bool,
    /// Set when a stop timed out, was cancelled, or failed force-kill while the process
    /// remained alive. Prevents background health probes from flipping `Degraded` back to
    /// `Healthy` until the process exits or is explicitly restarted/stopped (M1-R2).
    stop_timeout_degraded: bool,
    /// Original process start instant — preserved across `monitor_loop` respawns so
    /// `HealthEvaluator`'s startup grace period is never reset (M1-R9).
    started_at: Option<Instant>,
    /// Monotonically incremented whenever a new `monitor_loop` owns supervision so any
    /// obsolete monitor finishing an in-flight probe cannot mutate state (M1-R2).
    monitor_gen: u64,
    run_cancel: Option<CancellationToken>,
    op_lock: Arc<Mutex<()>>,
}

impl ManagedEntry {
    fn new(spec: ProcessSpec, health_config: Option<HealthCheckConfig>) -> Self {
        Self {
            spec,
            health_config,
            state: ProcessState::NotStarted,
            identity: None,
            job: None,
            child: None,
            stdin: None,
            exit_code: None,
            restart_count: 0,
            startup_duration_ms: None,
            shutdown_duration_ms: None,
            last_failure_reason: None,
            last_health: None,
            stdout: VecDeque::new(),
            stderr: VecDeque::new(),
            log_entries: VecDeque::new(),
            next_log_seq: 1,
            transitions: VecDeque::new(),
            stop_requested: false,
            stop_timeout_degraded: false,
            started_at: None,
            monitor_gen: 0,
            run_cancel: None,
            op_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Restores a still-live child handle into `Degraded` state with a fresh monitor
    /// generation and preserved `started_at` instant (shared by all non-exit `stop_locked` arms).
    fn prepare_monitor_respawn(
        &mut self,
        child: Option<tokio::process::Child>,
        job: Option<Arc<JobObject>>,
        reason: String,
        fallback_started_at: Instant,
    ) -> Option<(
        Option<HealthCheckConfig>,
        ProcessIdentity,
        Instant,
        u64,
        CancellationToken,
    )> {
        self.child = child;
        if job.is_some() {
            self.job = job;
        }
        self.stop_requested = false;
        self.stop_timeout_degraded = true;
        let fresh_cancel = CancellationToken::new();
        self.monitor_gen = self.monitor_gen.wrapping_add(1);
        let monitor_gen = self.monitor_gen;
        let started = self.started_at.unwrap_or(fallback_started_at);
        self.run_cancel = Some(fresh_cancel.clone());
        self.last_failure_reason = Some(reason.clone());
        let _ = self.set_state(ProcessState::Degraded, reason);
        self.identity.clone().map(|id| {
            (
                self.health_config.clone(),
                id,
                started,
                monitor_gen,
                fresh_cancel,
            )
        })
    }

    fn set_state(
        &mut self,
        next: ProcessState,
        reason: impl Into<String>,
    ) -> Result<(), ProcessError> {
        let from = self.state;
        if from == next {
            return Ok(());
        }
        if !from.can_transition_to(next) {
            return Err(ProcessError::InvalidTransition {
                id: self.spec.id.clone(),
                from,
                to: next,
            });
        }
        let reason_str = reason.into();
        self.state = next;
        if self.transitions.len() >= MAX_TRANSITIONS {
            self.transitions.pop_front();
        }
        self.transitions.push_back(StateTransition {
            from,
            to: next,
            reason: reason_str.clone(),
            timestamp: Utc::now().to_rfc3339(),
        });
        tracing::info!(
            process_id = %self.spec.id,
            from = ?from,
            to = ?next,
            reason = %reason_str,
            "Process state changed"
        );
        Ok(())
    }

    fn push_output_stream(
        &mut self,
        stream: &'static str,
        line: String,
        redactor: &SecretRedactor,
    ) {
        let mut scrubbed = redactor.redact(&line);
        if scrubbed.len() > self.spec.output.max_line_bytes {
            // Keep UTF-8 boundary safe when truncating long lines.
            let mut end = self.spec.output.max_line_bytes;
            while !scrubbed.is_char_boundary(end) && end > 0 {
                end -= 1;
            }
            scrubbed.truncate(end);
            scrubbed.push_str("…[truncated]");
        }
        let max_lines = self.spec.output.max_retained_lines;
        let target_buf = if stream == "stderr" {
            &mut self.stderr
        } else {
            &mut self.stdout
        };
        if target_buf.len() >= max_lines {
            target_buf.pop_front();
        }
        target_buf.push_back(scrubbed.clone());

        let seq = self.next_log_seq;
        self.next_log_seq = self.next_log_seq.saturating_add(1);
        let max_combined = max_lines.saturating_mul(2).max(max_lines);
        if self.log_entries.len() >= max_combined {
            self.log_entries.pop_front();
        }
        self.log_entries.push_back(SequencedLogLine {
            seq,
            stream: stream.to_string(),
            text: scrubbed,
        });
    }

    fn summary(&self) -> ProcessSummary {
        let job_active_processes = self
            .job
            .as_ref()
            .and_then(|j| j.active_process_count().ok());
        ProcessSummary {
            id: self.spec.id.clone(),
            display_name: self.spec.display_name.clone(),
            state: self.state,
            identity: self.identity.clone(),
            exit_code: self.exit_code,
            restart_count: self.restart_count,
            startup_duration_ms: self.startup_duration_ms,
            shutdown_duration_ms: self.shutdown_duration_ms,
            last_failure_reason: self.last_failure_reason.clone(),
            last_health: self.last_health.clone(),
            job_active_processes,
            kill_on_job_close: self.spec.kill_on_job_close,
            allow_force_kill_on_timeout: self.spec.allow_force_kill_on_timeout,
            expected_port: self.spec.expected_port,
        }
    }

    fn diagnostics(&self) -> ProcessDiagnostics {
        let last_log_seq = self.log_entries.back().map(|e| e.seq).unwrap_or(0);
        ProcessDiagnostics {
            summary: self.summary(),
            stdout_lines: self.stdout.iter().cloned().collect(),
            stderr_lines: self.stderr.iter().cloned().collect(),
            log_entries: self.log_entries.iter().cloned().collect(),
            last_log_seq,
            transitions: self.transitions.iter().cloned().collect(),
        }
    }
}

/// Reusable, thread-safe process supervisor backed by Win32 Job Objects,
/// strong PID identity verification, bounded secret-redacted output capture,
/// decoupled health checks, and graceful shutdown enforcement.
#[derive(Clone)]
pub struct ProcessManager {
    entries: Arc<RwLock<BTreeMap<String, Arc<RwLock<ManagedEntry>>>>>,
    redactor: SecretRedactor,
}

impl ProcessManager {
    pub fn new(redactor: SecretRedactor) -> Self {
        Self {
            entries: Arc::new(RwLock::new(BTreeMap::new())),
            redactor,
        }
    }

    /// Registers a validated process definition without starting it.
    pub async fn register(
        &self,
        spec: ProcessSpec,
        health_config: Option<HealthCheckConfig>,
    ) -> Result<(), ProcessError> {
        spec.validate()?;
        // Automatically register sensitive env values into the redactor so they can never leak.
        for (key, value) in &spec.env {
            if is_sensitive_env_key(key) {
                self.redactor.register_secret(value);
            }
        }

        let id = spec.id.clone();
        let mut map = self.entries.write().await;
        if map.contains_key(&id) {
            return Err(ProcessError::AlreadyRegistered(id));
        }
        map.insert(
            id,
            Arc::new(RwLock::new(ManagedEntry::new(spec, health_config))),
        );
        Ok(())
    }

    /// Unregisters a stopped process definition. Refuses to remove an active process.
    /// Acquires `op_lock` so unregister cannot race with concurrent `start`/`stop`/`restart`.
    pub async fn unregister(&self, id: &str) -> Result<(), ProcessError> {
        let entry_arc = self.get_entry(id).await?;
        let op_lock = entry_arc.read().await.op_lock.clone();
        let _op_guard = op_lock.lock().await;

        let state = entry_arc.read().await.state;
        if state.is_active() {
            return Err(ProcessError::StillActive(id.to_string()));
        }
        let mut map = self.entries.write().await;
        if let Some(existing) = map.get(id)
            && Arc::ptr_eq(existing, &entry_arc)
        {
            map.remove(id);
        }
        Ok(())
    }

    pub async fn list_summaries(&self) -> Vec<ProcessSummary> {
        let arcs: Vec<Arc<RwLock<ManagedEntry>>> = {
            let map = self.entries.read().await;
            map.values().cloned().collect()
        };
        let mut out = Vec::with_capacity(arcs.len());
        for arc in arcs {
            out.push(arc.read().await.summary());
        }
        out
    }

    pub async fn diagnostics(&self, id: &str) -> Result<ProcessDiagnostics, ProcessError> {
        let arc = self.get_entry(id).await?;
        let guard = arc.read().await;
        Ok(guard.diagnostics())
    }

    pub async fn clear_output(&self, id: &str) -> Result<(), ProcessError> {
        let arc = self.get_entry(id).await?;
        let mut guard = arc.write().await;
        guard.stdout.clear();
        guard.stderr.clear();
        guard.log_entries.clear();
        Ok(())
    }

    /// Cancels any active monitor/wait operation for the process.
    pub async fn cancel(&self, id: &str) -> Result<(), ProcessError> {
        let arc = self.get_entry(id).await?;
        let guard = arc.read().await;
        if let Some(ref token) = guard.run_cancel {
            token.cancel();
        }
        Ok(())
    }

    /// Starts a registered process. Checks port conflicts first without touching external processes.
    pub async fn start(&self, id: &str) -> Result<ProcessSummary, ProcessError> {
        let arc = self.get_entry(id).await?;
        let op_lock = arc.read().await.op_lock.clone();
        let _op_guard = op_lock.lock().await;

        self.start_locked(arc, false).await
    }

    async fn start_locked(
        &self,
        arc: Arc<RwLock<ManagedEntry>>,
        is_auto_restart: bool,
    ) -> Result<ProcessSummary, ProcessError> {
        let (spec, health_cfg) = {
            let mut guard = arc.write().await;
            if guard.state.is_active() {
                return Err(ProcessError::InvalidTransition {
                    id: guard.spec.id.clone(),
                    from: guard.state,
                    to: ProcessState::Starting,
                });
            }
            if !is_auto_restart {
                guard.restart_count = 0;
            }
            guard.stop_requested = false;
            guard.stop_timeout_degraded = false;
            guard.started_at = None;
            guard.exit_code = None;
            guard.last_failure_reason = None;
            guard.last_health = None;
            guard.startup_duration_ms = None;
            guard.shutdown_duration_ms = None;
            guard.set_state(
                ProcessState::Starting,
                if is_auto_restart {
                    "Automatic restart policy triggered"
                } else {
                    "Start requested"
                },
            )?;
            (guard.spec.clone(), guard.health_config.clone())
        };

        // Pre-flight port conflict check — strictly read-only, never kills external processes.
        if let Some(port) = spec.expected_port {
            let listeners = list_listening_tcp_ports();
            if let Some(conflict) = listeners.iter().find(|l| l.port == port) {
                let reason = format!(
                    "Port {port} is already bound by PID {} ({}).",
                    conflict.pid, conflict.local_address
                );
                let mut guard = arc.write().await;
                guard.last_failure_reason = Some(reason.clone());
                let _ = guard.set_state(ProcessState::Failed, reason);
                return Err(ProcessError::PortConflict {
                    port,
                    owner_summary: format!("PID {}", conflict.pid),
                    suggested_port: match port {
                        80 => Some(8080),
                        3306 => Some(3307),
                        _ => None,
                    },
                });
            }
        }

        let start_instant = Instant::now();
        let job = match JobObject::new(spec.kill_on_job_close) {
            Ok(j) => Arc::new(j),
            Err(e) => {
                let reason = e.to_string();
                let mut guard = arc.write().await;
                guard.last_failure_reason = Some(reason.clone());
                let _ = guard.set_state(ProcessState::Failed, reason.clone());
                return Err(ProcessError::SpawnFailed {
                    id: spec.id,
                    reason,
                });
            }
        };

        // Direct executable spawn with structured argv — zero shell execution.
        let mut cmd = Command::new(&spec.executable);
        cmd.args(&spec.args);
        if let Some(ref wd) = spec.working_dir {
            cmd.current_dir(wd);
        }
        cmd.envs(&spec.env);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.stdin(Stdio::piped());
        cmd.stdout(if spec.output.capture_stdout {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        cmd.stderr(if spec.output.capture_stderr {
            Stdio::piped()
        } else {
            Stdio::null()
        });

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let reason = format!("OS spawn error: {e}");
                let mut guard = arc.write().await;
                guard.last_failure_reason = Some(reason.clone());
                let _ = guard.set_state(ProcessState::Failed, reason.clone());
                return Err(ProcessError::SpawnFailed {
                    id: spec.id,
                    reason,
                });
            }
        };

        let pid = child.id().unwrap_or(0);
        let identity = match capture_process_identity(pid) {
            Ok(id) => id,
            Err(e) => {
                let _ = child.start_kill();
                let reason = format!("Failed to capture process identity: {e}");
                let mut guard = arc.write().await;
                guard.last_failure_reason = Some(reason.clone());
                let _ = guard.set_state(ProcessState::Failed, reason.clone());
                return Err(ProcessError::SpawnFailed {
                    id: spec.id,
                    reason,
                });
            }
        };

        if let Err(e) = job.assign_process(&identity) {
            tracing::warn!(
                process_id = %spec.id,
                pid = identity.pid,
                error = %e,
                "Could not assign child process to Job Object (proceeding without job containment)"
            );
        }

        let stdin = child.stdin.take();
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let cancel_token = CancellationToken::new();
        let startup_ms = start_instant.elapsed().as_millis() as u64;

        let monitor_gen = {
            let mut guard = arc.write().await;
            guard.identity = Some(identity.clone());
            guard.job = Some(job);
            guard.child = Some(child);
            guard.stdin = stdin;
            guard.startup_duration_ms = Some(startup_ms);
            guard.started_at = Some(start_instant);
            guard.stop_timeout_degraded = false;
            guard.monitor_gen = guard.monitor_gen.wrapping_add(1);
            guard.run_cancel = Some(cancel_token.clone());
            // Key invariant: spawned process transitions to `Running`, NEVER directly to `Healthy`!
            guard.set_state(
                ProcessState::Running,
                format!("Spawned PID {} in {startup_ms} ms", identity.pid),
            )?;
            guard.monitor_gen
        };

        // Spawn bounded, secret-redacting stdout/stderr reader tasks.
        if let Some(stdout) = stdout_pipe {
            let entry_clone = arc.clone();
            let redactor = self.redactor.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut guard = entry_clone.write().await;
                    guard.push_output_stream("stdout", line, &redactor);
                }
            });
        }
        if let Some(stderr) = stderr_pipe {
            let entry_clone = arc.clone();
            let redactor = self.redactor.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut guard = entry_clone.write().await;
                    guard.push_output_stream("stderr", line, &redactor);
                }
            });
        }

        // Spawn background exit watcher + decoupled health monitor.
        let manager_clone = self.clone();
        let arc_clone = arc.clone();
        tokio::spawn(manager_clone.monitor_loop(
            arc_clone,
            health_cfg,
            identity,
            start_instant,
            monitor_gen,
            cancel_token,
        ));

        Ok(arc.read().await.summary())
    }

    fn monitor_loop(
        self,
        arc: Arc<RwLock<ManagedEntry>>,
        health_cfg: Option<HealthCheckConfig>,
        identity: ProcessIdentity,
        started_at: Instant,
        generation: u64,
        cancel: CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        Box::pin(async move {
            let mut evaluator = health_cfg
                .clone()
                .map(|cfg| HealthEvaluator::new(cfg, started_at));
            let poll_interval = health_cfg
                .as_ref()
                .map(|c| Duration::from_millis(c.interval_ms.max(50)))
                .unwrap_or_else(|| Duration::from_millis(150));

            let exit_code = loop {
                if cancel.is_cancelled() {
                    return;
                }
                // Check child exit non-blockingly without holding the lock across awaits.
                let exited = {
                    let mut guard = arc.write().await;
                    if guard.monitor_gen != generation || cancel.is_cancelled() {
                        return;
                    }
                    if let Some(ref mut child) = guard.child {
                        match child.try_wait() {
                            Ok(Some(status)) => Some(status.code()),
                            _ => None,
                        }
                    } else {
                        // Child handle already consumed (e.g., by `stop()`).
                        return;
                    }
                };

                if let Some(code) = exited {
                    break code;
                }

                if let (Some(cfg), Some(ev)) = (&health_cfg, evaluator.as_mut()) {
                    let result = run_health_probe(cfg, Some(&identity)).await;
                    // CRITICAL (M1-R2): Check cancellation immediately after async probe so an
                    // obsolete monitor cannot overwrite a stop-timed-out `Degraded` state!
                    if cancel.is_cancelled() {
                        return;
                    }
                    let (outcome, snapshot) = ev.record(&result);
                    let mut guard = arc.write().await;
                    if guard.monitor_gen != generation || cancel.is_cancelled() {
                        return;
                    }
                    // Do not overwrite terminal, Stopping, or stop-timeout Degraded states.
                    if guard.state.is_active() && guard.state != ProcessState::Stopping {
                        guard.last_health = Some(snapshot);
                        if !guard.stop_timeout_degraded {
                            match outcome {
                                HealthOutcome::Healthy if guard.state != ProcessState::Healthy => {
                                    let _ = guard.set_state(ProcessState::Healthy, result.message);
                                }
                                HealthOutcome::Degraded
                                    if guard.state != ProcessState::Degraded =>
                                {
                                    let _ = guard.set_state(ProcessState::Degraded, result.message);
                                }
                                _ => {}
                            }
                        }
                    }
                }

                tokio::select! {
                    _ = cancel.cancelled() => return,
                    _ = tokio::time::sleep(poll_interval) => {}
                }
            };

            // Process exited outside `stop()`. Determine terminal state and optional restart.
            let restart_decision = {
                let mut guard = arc.write().await;
                if guard.monitor_gen != generation {
                    return;
                }
                guard.child = None;
                guard.stdin = None;
                guard.job = None;
                guard.stop_timeout_degraded = false;
                guard.exit_code = exit_code;

                if guard.stop_requested {
                    let _ = guard.set_state(ProcessState::Stopped, "Stopped as requested");
                    None
                } else {
                    let crashed = exit_code != Some(0);
                    if crashed {
                        let msg = format!("Unexpected exit with code {exit_code:?}");
                        guard.last_failure_reason = Some(msg.clone());
                        let _ = guard.set_state(ProcessState::Crashed, msg);
                    } else {
                        let _ =
                            guard.set_state(ProcessState::Stopped, "Process exited cleanly (0)");
                    }

                    match guard.spec.restart_policy.clone() {
                        RestartPolicy::Never => None,
                        RestartPolicy::OnFailure {
                            max_retries,
                            backoff_ms,
                        } if crashed && guard.restart_count < max_retries => {
                            guard.restart_count += 1;
                            Some(Duration::from_millis(backoff_ms))
                        }
                        RestartPolicy::Always {
                            max_retries,
                            backoff_ms,
                        } if guard.restart_count < max_retries => {
                            guard.restart_count += 1;
                            Some(Duration::from_millis(backoff_ms))
                        }
                        _ => None,
                    }
                }
            };

            if let Some(backoff) = restart_decision {
                tokio::select! {
                    _ = cancel.cancelled() => return,
                    _ = tokio::time::sleep(backoff) => {}
                }
                let mgr = self.clone();
                let op_lock = arc.read().await.op_lock.clone();
                tokio::spawn(async move {
                    let _op_guard = op_lock.lock().await;
                    if !arc.read().await.stop_requested {
                        let _ = mgr.start_locked(arc, true).await;
                    }
                });
            }
        })
    }

    /// Gracefully stops a running process using its configured `ShutdownStrategy`.
    /// Never kills unrelated processes, and never force-kills if `allow_force_kill_on_timeout` is `false`.
    pub async fn stop(&self, id: &str) -> Result<ProcessSummary, ProcessError> {
        let arc = self.get_entry(id).await?;
        let op_lock = arc.read().await.op_lock.clone();
        let _op_guard = op_lock.lock().await;

        self.stop_locked(arc).await
    }

    async fn stop_locked(
        &self,
        arc: Arc<RwLock<ManagedEntry>>,
    ) -> Result<ProcessSummary, ProcessError> {
        let stop_start = Instant::now();
        let (spec, identity, job, mut stdin, cancel_token, mut child) = {
            let mut guard = arc.write().await;
            if !guard.state.is_active() {
                return Ok(guard.summary());
            }
            guard.stop_requested = true;
            if let Some(ref tok) = guard.run_cancel {
                tok.cancel();
            }
            guard.set_state(ProcessState::Stopping, "Graceful shutdown requested")?;
            let new_cancel = CancellationToken::new();
            guard.run_cancel = Some(new_cancel.clone());
            (
                guard.spec.clone(),
                guard.identity.clone(),
                guard.job.clone(),
                guard.stdin.take(),
                new_cancel,
                guard.child.take(),
            )
        };

        // 1. Trigger configured graceful shutdown mechanism.
        let mut graceful_cmd_error: Option<String> = None;
        match &spec.shutdown_strategy {
            ShutdownStrategy::StandardClose => {
                drop(stdin.take());
            }
            ShutdownStrategy::StdinLine { line } => {
                if let Some(mut s) = stdin.take() {
                    let payload = if line.ends_with('\n') {
                        line.clone()
                    } else {
                        format!("{line}\n")
                    };
                    let _ = s.write_all(payload.as_bytes()).await;
                    let _ = s.flush().await;
                    drop(s);
                }
            }
            ShutdownStrategy::NamedEvent { name_template } => {
                drop(stdin.take());
                if let Some(ref id) = identity {
                    let event_name = name_template.replace("{pid}", &id.pid.to_string());
                    if let Err(e) = signal_named_event(&event_name) {
                        tracing::warn!(process_id = %spec.id, error = %e, "Named event signal failed");
                    }
                }
            }
            ShutdownStrategy::GracefulCommand { executable, args } => {
                drop(stdin.take());
                let mut cmd = Command::new(executable);
                cmd.args(args)
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped());
                match cmd.spawn() {
                    Ok(graceful_child) => {
                        let proc_id = spec.id.clone();
                        let redactor = self.redactor.clone();
                        // Match the service's full graceful shutdown budget (e.g. 60 s for MySQL)
                        // instead of cutting off prematurely at 15 s (M1-R5). Dropping on timeout
                        // intentionally leaves `kill_on_drop(false)` so `mysqladmin` is never killed.
                        let cmd_timeout = Duration::from_millis(spec.shutdown_timeout_ms);
                        // Reap the graceful helper command asynchronously with a bounded wait and
                        // redacted stderr diagnostics instead of fire-and-forget.
                        tokio::spawn(async move {
                            match tokio::time::timeout(
                                cmd_timeout,
                                graceful_child.wait_with_output(),
                            )
                            .await
                            {
                                Ok(Ok(out)) if !out.status.success() => {
                                    let stderr =
                                        redactor.redact(&String::from_utf8_lossy(&out.stderr));
                                    tracing::warn!(
                                        process_id = %proc_id,
                                        exit_code = ?out.status.code(),
                                        stderr = %stderr.trim(),
                                        "Graceful shutdown command exited with non-zero status"
                                    );
                                }
                                Ok(Err(e)) => {
                                    tracing::warn!(
                                        process_id = %proc_id,
                                        error = %e,
                                        "Failed waiting for graceful shutdown command"
                                    );
                                }
                                Err(_) => {
                                    tracing::warn!(
                                        process_id = %proc_id,
                                        timeout_ms = cmd_timeout.as_millis() as u64,
                                        "Graceful shutdown command did not complete before timeout"
                                    );
                                }
                                Ok(Ok(_)) => {}
                            }
                        });
                    }
                    Err(e) => {
                        let msg = format!("Graceful command failed to start: {e}");
                        tracing::warn!(process_id = %spec.id, error = %e, "Graceful command failed to start");
                        graceful_cmd_error = Some(msg);
                    }
                }
            }
        }

        // 2. Wait up to `shutdown_timeout_ms` for clean exit (cancellable).
        let timeout = Duration::from_millis(spec.shutdown_timeout_ms);
        let wait_result = if let Some(ref mut c) = child {
            tokio::select! {
                res = tokio::time::timeout(timeout, c.wait()) => Some(res),
                _ = cancel_token.cancelled() => None,
            }
        } else {
            return Ok(arc.read().await.summary());
        };

        match wait_result {
            Some(Ok(Ok(status))) => {
                let mut guard = arc.write().await;
                guard.exit_code = status.code();
                guard.job = None;
                guard.stop_timeout_degraded = false;
                guard.shutdown_duration_ms = Some(stop_start.elapsed().as_millis() as u64);
                let _ = guard.set_state(
                    ProcessState::Stopped,
                    format!("Graceful exit (code {:?})", status.code()),
                );
                Ok(guard.summary())
            }
            None => {
                // Stop wait was cancelled while child is still alive; restore handle, keep active
                // (`Degraded`), preserve `started_at`, and resume `monitor_loop` with new generation.
                let respawn = {
                    let mut guard = arc.write().await;
                    guard.prepare_monitor_respawn(
                        child,
                        job,
                        "Shutdown wait cancelled; process still tracked".into(),
                        stop_start,
                    )
                };
                if let Some((hc, id, started, monitor_gen, fresh_cancel)) = respawn {
                    tokio::spawn(self.clone().monitor_loop(
                        arc.clone(),
                        hc,
                        id,
                        started,
                        monitor_gen,
                        fresh_cancel,
                    ));
                }
                Err(ProcessError::Cancelled(spec.id))
            }
            Some(Ok(Err(e))) => {
                // CRITICAL (M1-R7): Restore `child` handle & keep state active (`Degraded`)
                // on wait error so a potentially live child is never dropped or marked inactive.
                let msg = format!("Wait error during shutdown (process remains tracked): {e}");
                let respawn = {
                    let mut guard = arc.write().await;
                    guard.prepare_monitor_respawn(child, job, msg, stop_start)
                };
                if let Some((hc, id, started, monitor_gen, fresh_cancel)) = respawn {
                    tokio::spawn(self.clone().monitor_loop(
                        arc.clone(),
                        hc,
                        id,
                        started,
                        monitor_gen,
                        fresh_cancel,
                    ));
                }
                Err(ProcessError::Internal(e.to_string()))
            }
            Some(Err(_elapsed)) => {
                // Graceful shutdown timed out! Check explicit policy before touching the process.
                if !spec.allow_force_kill_on_timeout {
                    let detail_suffix = graceful_cmd_error
                        .as_deref()
                        .map(|e| format!(" ({e})"))
                        .unwrap_or_default();
                    let msg = format!(
                        "Graceful shutdown timed out after {} ms; force termination disabled — process remains running and tracked.{detail_suffix}",
                        spec.shutdown_timeout_ms
                    );
                    // CRITICAL (HIGH-6 / M1-R2 / M1-R9): Keep state active (`Degraded`), restore
                    // child handle, preserve `started_at`, bump `monitor_gen`, and restart `monitor_loop`.
                    let respawn = {
                        let mut guard = arc.write().await;
                        guard.shutdown_duration_ms = Some(stop_start.elapsed().as_millis() as u64);
                        guard.prepare_monitor_respawn(child, job, msg, stop_start)
                    };
                    if let Some((hc, id, started, monitor_gen, fresh_cancel)) = respawn {
                        tokio::spawn(self.clone().monitor_loop(
                            arc.clone(),
                            hc,
                            id,
                            started,
                            monitor_gen,
                            fresh_cancel,
                        ));
                    }
                    return Err(ProcessError::ShutdownTimeout {
                        id: spec.id,
                        timeout_ms: spec.shutdown_timeout_ms,
                    });
                }

                // Force-terminate ONLY verified owned identity / owned Job Object.
                let term_err = if let Some(ref j) = job
                    && j.kill_on_close()
                {
                    j.terminate(1).err().map(|e| e.to_string())
                } else if let Some(ref id) = identity {
                    terminate_verified_process(id, 1)
                        .err()
                        .map(|e| e.to_string())
                } else {
                    Some("No owned job or process identity available for force termination.".into())
                };

                let waited = if let Some(ref mut c) = child {
                    tokio::time::timeout(Duration::from_secs(5), c.wait()).await
                } else {
                    return Ok(arc.read().await.summary());
                };

                match waited {
                    Ok(Ok(status)) => {
                        let mut guard = arc.write().await;
                        guard.exit_code = status.code();
                        guard.job = None;
                        guard.stop_timeout_degraded = false;
                        guard.shutdown_duration_ms = Some(stop_start.elapsed().as_millis() as u64);
                        let _ = guard.set_state(
                            ProcessState::Stopped,
                            format!(
                                "Force-terminated owned process after {} ms graceful timeout",
                                spec.shutdown_timeout_ms
                            ),
                        );
                        Ok(guard.summary())
                    }
                    _ => {
                        // CRITICAL (HIGH-7): Never report `Stopped` if force-kill failed or the
                        // process did not actually exit! Keep it active (`Degraded`) and tracked.
                        let reason = format!(
                            "Force termination did not confirm process exit ({})",
                            term_err.as_deref().unwrap_or("wait timed out")
                        );
                        let respawn = {
                            let mut guard = arc.write().await;
                            guard.shutdown_duration_ms =
                                Some(stop_start.elapsed().as_millis() as u64);
                            guard.prepare_monitor_respawn(child, job, reason.clone(), stop_start)
                        };
                        if let Some((hc, id, started, monitor_gen, fresh_cancel)) = respawn {
                            tokio::spawn(self.clone().monitor_loop(
                                arc.clone(),
                                hc,
                                id,
                                started,
                                monitor_gen,
                                fresh_cancel,
                            ));
                        }
                        Err(ProcessError::Internal(reason))
                    }
                }
            }
        }
    }

    pub async fn restart(&self, id: &str) -> Result<ProcessSummary, ProcessError> {
        let arc = self.get_entry(id).await?;
        let op_lock = arc.read().await.op_lock.clone();
        let _op_guard = op_lock.lock().await;

        let active = arc.read().await.state.is_active();
        if active {
            self.stop_locked(arc.clone()).await?;
        }
        self.start_locked(arc, false).await
    }

    /// Gracefully stops all active registered processes (best-effort on app exit).
    pub async fn shutdown_all(&self) {
        let ids: Vec<String> = {
            let map = self.entries.read().await;
            map.keys().cloned().collect()
        };
        for id in ids {
            let _ = self.stop(&id).await;
        }
    }

    async fn get_entry(&self, id: &str) -> Result<Arc<RwLock<ManagedEntry>>, ProcessError> {
        let map = self.entries.read().await;
        map.get(id)
            .cloned()
            .ok_or_else(|| ProcessError::NotRegistered(id.to_string()))
    }
}

#[cfg(test)]
mod seq_tests {
    use super::*;
    use crate::config::OutputCaptureConfig;

    #[test]
    fn assigns_monotonic_sequence_numbers_to_repeated_lines() {
        let spec = ProcessSpec {
            id: "seq-test".into(),
            display_name: "Seq Test".into(),
            executable: std::path::PathBuf::from("cmd.exe"),
            args: vec![],
            working_dir: None,
            env: BTreeMap::new(),
            expected_port: None,
            startup_timeout_ms: 1000,
            shutdown_timeout_ms: 1000,
            restart_policy: RestartPolicy::Never,
            shutdown_strategy: ShutdownStrategy::StandardClose,
            kill_on_job_close: true,
            allow_force_kill_on_timeout: true,
            output: OutputCaptureConfig::default(),
        };
        let mut entry = ManagedEntry::new(spec, None);
        let redactor = SecretRedactor::new();
        entry.push_output_stream("stdout", "GET / 200 OK".into(), &redactor);
        entry.push_output_stream("stdout", "GET / 200 OK".into(), &redactor);
        entry.push_output_stream("stderr", "WARN retry".into(), &redactor);
        let diag = entry.diagnostics();
        assert_eq!(diag.log_entries.len(), 3);
        assert_eq!(diag.last_log_seq, 3);
        assert_eq!(diag.log_entries[0].seq, 1);
        assert_eq!(diag.log_entries[1].seq, 2);
        assert_eq!(diag.log_entries[1].text, "GET / 200 OK");
        assert_eq!(diag.log_entries[2].stream, "stderr");
    }
}
