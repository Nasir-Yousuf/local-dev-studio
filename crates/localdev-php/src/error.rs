use localdev_core::{ApiError, CoreError, ErrorCode};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PhpError {
    #[error("Invalid PHP installation or binary: {0}")]
    InvalidInstallation(String),

    #[error("PHP configuration error: {0}")]
    Config(String),

    #[error("Refused to modify external or unmanaged PHP path: {0}")]
    ExternalModificationRefused(String),

    #[error("Extension compatibility error: {0}")]
    ExtensionIncompatible(String),

    #[error("PHP validation command failed: {0}")]
    ValidationFailed(String),

    #[error("PHP runtime '{0}' not found.")]
    NotFound(String),

    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error(transparent)]
    Core(#[from] CoreError),
}

impl From<PhpError> for ApiError {
    fn from(err: PhpError) -> Self {
        match err {
            PhpError::InvalidInstallation(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            PhpError::Config(msg) => ApiError::new(ErrorCode::ConfigError, msg),
            PhpError::ExternalModificationRefused(msg) => {
                ApiError::new(ErrorCode::PathOutsideBoundary, msg).with_remediation(
                    "External installations (XAMPP, Laragon, system PHP) are read-only in LocalDev Studio.",
                )
            }
            PhpError::ExtensionIncompatible(msg) => {
                ApiError::new(ErrorCode::ValidationFailed, msg)
            }
            PhpError::ValidationFailed(msg) => ApiError::new(ErrorCode::ConfigError, msg)
                .with_remediation("Previous configuration was preserved or rolled back."),
            PhpError::NotFound(id) => {
                ApiError::new(ErrorCode::NotFound, format!("PHP runtime '{id}' not found."))
            }
            PhpError::Io { path, source } => {
                ApiError::new(ErrorCode::IoError, format!("File operation failed for {path}"))
                    .with_detail(source.to_string())
            }
            PhpError::Core(e) => ApiError::from(e),
        }
    }
}
