use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Stable machine-readable error codes returned across the Tauri IPC boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    ValidationFailed,
    PathOutsideBoundary,
    IoError,
    DatabaseError,
    ConfigError,
    PortConflict,
    PrerequisiteMissing,
    NotFound,
    Cancelled,
    PermissionDenied,
    ElevationCancelled,
    Conflict,
    InternalError,
}

/// Safe, structured error payload serialized to the frontend.
/// Never includes raw panics, stack traces, or unredacted secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remediation: Option<String>,
    pub retryable: bool,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: None,
            remediation: None,
            retryable: false,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn with_remediation(mut self, remediation: impl Into<String>) -> Self {
        self.remediation = Some(remediation.into());
        self
    }

    pub fn retryable(mut self, retryable: bool) -> Self {
        self.retryable = retryable;
        self
    }
}

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("Validation failed: {0}")]
    Validation(String),

    #[error("Path escapes allowed directory boundary: {0}")]
    PathBoundary(String),

    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("Metadata database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Conflict: {0}")]
    Conflict(String),
}

impl From<CoreError> for ApiError {
    fn from(err: CoreError) -> Self {
        match err {
            CoreError::Validation(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            CoreError::PathBoundary(msg) => ApiError::new(ErrorCode::PathOutsideBoundary, msg)
                .with_remediation("Choose a path inside the configured LocalDev directory."),
            CoreError::Io { path, source } => ApiError::new(
                ErrorCode::IoError,
                format!("File operation failed for {path}"),
            )
            .with_detail(source.to_string())
            .with_remediation("Verify disk space, path length, and folder permissions."),
            CoreError::Database(e) => ApiError::new(
                ErrorCode::DatabaseError,
                "Failed to access LocalDev Studio metadata database.",
            )
            .with_detail(e.to_string())
            .with_remediation("Restart LocalDev Studio or inspect the application logs."),
            CoreError::Serialization(e) => {
                ApiError::new(ErrorCode::ConfigError, "Invalid configuration data format.")
                    .with_detail(e.to_string())
            }
            CoreError::NotFound(msg) => ApiError::new(ErrorCode::NotFound, msg),
            CoreError::Conflict(msg) => ApiError::new(ErrorCode::Conflict, msg),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_code_serde_matches_frontend_ipc_contract() {
        let cases = [
            (ErrorCode::ValidationFailed, "\"VALIDATION_FAILED\""),
            (ErrorCode::PathOutsideBoundary, "\"PATH_OUTSIDE_BOUNDARY\""),
            (ErrorCode::IoError, "\"IO_ERROR\""),
            (ErrorCode::DatabaseError, "\"DATABASE_ERROR\""),
            (ErrorCode::ConfigError, "\"CONFIG_ERROR\""),
            (ErrorCode::PortConflict, "\"PORT_CONFLICT\""),
            (ErrorCode::PrerequisiteMissing, "\"PREREQUISITE_MISSING\""),
            (ErrorCode::NotFound, "\"NOT_FOUND\""),
            (ErrorCode::Cancelled, "\"CANCELLED\""),
            (ErrorCode::PermissionDenied, "\"PERMISSION_DENIED\""),
            (ErrorCode::ElevationCancelled, "\"ELEVATION_CANCELLED\""),
            (ErrorCode::Conflict, "\"CONFLICT\""),
            (ErrorCode::InternalError, "\"INTERNAL_ERROR\""),
        ];
        for (code, expected_json) in cases {
            assert_eq!(serde_json::to_string(&code).unwrap(), expected_json);
            let parsed: ErrorCode = serde_json::from_str(expected_json).unwrap();
            assert_eq!(parsed, code);
        }
    }
}
