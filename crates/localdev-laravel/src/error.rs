use localdev_core::{ApiError, CoreError, ErrorCode};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LaravelError {
    #[error("Validation failed: {0}")]
    Validation(String),

    #[error("Unsafe project path: {0}")]
    UnsafePath(String),

    #[error("Invalid Laravel project: {0}")]
    InvalidProject(String),

    #[error("Conflict: {0}")]
    Conflict(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("Metadata error: {0}")]
    Core(#[from] CoreError),
}

impl From<LaravelError> for ApiError {
    fn from(err: LaravelError) -> Self {
        match err {
            LaravelError::Validation(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            LaravelError::UnsafePath(msg) => ApiError::new(ErrorCode::PathOutsideBoundary, msg)
                .with_remediation("Choose a safe project directory without symlinks or traversal."),
            LaravelError::InvalidProject(msg) => ApiError::new(ErrorCode::ConfigError, msg)
                .with_remediation(
                    "Select a directory containing a valid Laravel composer.json and artisan file.",
                ),
            LaravelError::Conflict(msg) => ApiError::new(ErrorCode::Conflict, msg)
                .with_remediation(
                    "Refresh and review the latest file contents before applying changes.",
                ),
            LaravelError::NotFound(msg) => ApiError::new(ErrorCode::NotFound, msg),
            LaravelError::Io { path, source } => ApiError::new(
                ErrorCode::IoError,
                format!("File operation failed for {path}"),
            )
            .with_detail(source.to_string()),
            LaravelError::Core(e) => ApiError::from(e),
        }
    }
}
