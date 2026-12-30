pub mod config;
pub mod diagnostics;
pub mod error;
pub mod health;
pub mod manager;
pub mod recovery;
pub mod state;

pub use config::{
    OutputCaptureConfig, ProcessSpec, RestartPolicy, ShutdownStrategy, is_sensitive_env_key,
};
pub use diagnostics::{
    HealthSnapshot, ProcessDiagnostics, ProcessSummary, SequencedLogLine, StateTransition,
};
pub use error::ProcessError;
pub use health::{
    HealthCheckConfig, HealthCheckKind, HealthCheckResult, HealthEvaluator, HealthOutcome,
    run_health_probe,
};
pub use manager::ProcessManager;
pub use recovery::{
    PersistedProcessRecord, RecoveryOutcome, RecoveryStatus, normalize_windows_path_for_match,
    verify_mysql_recovery_server, verify_persisted_identity,
};
pub use state::ProcessState;
