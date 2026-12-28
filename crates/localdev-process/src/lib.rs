pub mod config;
pub mod diagnostics;
pub mod error;
pub mod health;
pub mod manager;
pub mod state;

pub use config::{
    OutputCaptureConfig, ProcessSpec, RestartPolicy, ShutdownStrategy, is_sensitive_env_key,
};
pub use diagnostics::{HealthSnapshot, ProcessDiagnostics, ProcessSummary, StateTransition};
pub use error::ProcessError;
pub use health::{
    HealthCheckConfig, HealthCheckKind, HealthCheckResult, HealthEvaluator, HealthOutcome,
    run_health_probe,
};
pub use manager::ProcessManager;
pub use state::ProcessState;
