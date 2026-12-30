use localdev_win::ProcessIdentity;
use serde::{Deserialize, Serialize};

use crate::state::ProcessState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateTransition {
    pub from: ProcessState,
    pub to: ProcessState,
    pub reason: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthSnapshot {
    pub ok: bool,
    pub latency_ms: u64,
    pub message: String,
    pub checked_at: String,
    pub consecutive_successes: u32,
    pub consecutive_failures: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessSummary {
    pub id: String,
    pub display_name: String,
    pub state: ProcessState,
    pub identity: Option<ProcessIdentity>,
    pub exit_code: Option<i32>,
    pub restart_count: u32,
    pub startup_duration_ms: Option<u64>,
    pub shutdown_duration_ms: Option<u64>,
    pub last_failure_reason: Option<String>,
    pub last_health: Option<HealthSnapshot>,
    pub job_active_processes: Option<u32>,
    pub kill_on_job_close: bool,
    pub allow_force_kill_on_timeout: bool,
    pub expected_port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SequencedLogLine {
    pub seq: u64,
    pub stream: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessDiagnostics {
    pub summary: ProcessSummary,
    pub stdout_lines: Vec<String>,
    pub stderr_lines: Vec<String>,
    #[serde(default)]
    pub log_entries: Vec<SequencedLogLine>,
    #[serde(default)]
    pub last_log_seq: u64,
    pub transitions: Vec<StateTransition>,
}
