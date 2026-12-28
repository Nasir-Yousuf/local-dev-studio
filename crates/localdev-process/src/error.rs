use localdev_core::{ApiError, ErrorCode};
use thiserror::Error;

use crate::state::ProcessState;

#[derive(Debug, Error)]
pub enum ProcessError {
    #[error("Invalid process specification: {0}")]
    InvalidConfig(String),

    #[error("Process '{0}' is not registered.")]
    NotRegistered(String),

    #[error("Process '{0}' is already registered.")]
    AlreadyRegistered(String),

    #[error("Invalid state transition for '{id}': {from:?} -> {to:?}")]
    InvalidTransition {
        id: String,
        from: ProcessState,
        to: ProcessState,
    },

    #[error("Port {port} is already in use by {owner_summary}.")]
    PortConflict {
        port: u16,
        owner_summary: String,
        suggested_port: Option<u16>,
    },

    #[error("Failed to spawn process '{id}': {reason}")]
    SpawnFailed { id: String, reason: String },

    #[error("Process '{id}' startup timed out after {timeout_ms} ms.")]
    StartupTimeout { id: String, timeout_ms: u64 },

    #[error("Process '{id}' did not exit gracefully within {timeout_ms} ms.")]
    ShutdownTimeout { id: String, timeout_ms: u64 },

    #[error("Operation for process '{0}' was cancelled.")]
    Cancelled(String),

    #[error("Process '{0}' is currently active and cannot be unregistered.")]
    StillActive(String),

    #[error("Internal process supervisor error: {0}")]
    Internal(String),
}

impl From<ProcessError> for ApiError {
    fn from(err: ProcessError) -> Self {
        match err {
            ProcessError::InvalidConfig(msg) => ApiError::new(ErrorCode::ConfigError, msg),
            ProcessError::NotRegistered(id) => {
                ApiError::new(ErrorCode::NotFound, format!("Process '{id}' is not registered."))
            }
            ProcessError::AlreadyRegistered(id) => ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Process '{id}' is already registered."),
            ),
            ProcessError::InvalidTransition { id, from, to } => ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Cannot transition '{id}' from {from:?} to {to:?}."),
            ),
            ProcessError::PortConflict {
                port,
                owner_summary,
                suggested_port,
            } => {
                let mut api = ApiError::new(
                    ErrorCode::PortConflict,
                    format!("Port {port} is already in use by {owner_summary}."),
                );
                if let Some(alt) = suggested_port {
                    api = api.with_remediation(format!(
                        "Stop the conflicting application manually or switch to port {alt}."
                    ));
                }
                api
            }
            ProcessError::SpawnFailed { id, reason } => {
                ApiError::new(ErrorCode::IoError, format!("Failed to start '{id}'."))
                    .with_detail(reason)
            }
            ProcessError::StartupTimeout { id, timeout_ms } => ApiError::new(
                ErrorCode::InternalError,
                format!("'{id}' did not start within {timeout_ms} ms."),
            )
            .retryable(true),
            ProcessError::ShutdownTimeout { id, timeout_ms } => ApiError::new(
                ErrorCode::InternalError,
                format!("'{id}' did not shut down gracefully within {timeout_ms} ms."),
            )
            .with_remediation(
                "Inspect the process logs. Force termination is disabled unless explicitly enabled for this process.",
            ),
            ProcessError::Cancelled(id) => {
                ApiError::new(ErrorCode::Cancelled, format!("Operation cancelled for '{id}'."))
            }
            ProcessError::StillActive(id) => ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Stop '{id}' before removing it."),
            ),
            ProcessError::Internal(msg) => ApiError::new(ErrorCode::InternalError, msg),
        }
    }
}
