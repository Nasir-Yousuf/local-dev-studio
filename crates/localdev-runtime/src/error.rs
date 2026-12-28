use localdev_core::{ApiError, CoreError, ErrorCode};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("Invalid runtime metadata or request: {0}")]
    Validation(String),

    #[error("Runtime '{0}' already exists. Existing installations are never overwritten.")]
    AlreadyExists(String),

    #[error("Runtime '{0}' was not found.")]
    NotFound(String),

    #[error("Unsupported or invalid archive format: {0}")]
    InvalidArchive(String),

    #[error("Checksum mismatch for '{archive}': expected {expected}, got {actual}.")]
    ChecksumMismatch {
        archive: String,
        expected: String,
        actual: String,
    },

    #[error("Archive is unverified and explicit user override was not confirmed: {0}")]
    UnverifiedRefused(String),

    #[error("Security violation during archive extraction: {0}")]
    SecurityViolation(String),

    #[error("Extraction limit exceeded: {0}")]
    LimitExceeded(String),

    #[error("Cannot remove runtime '{id}': {reason}")]
    RemovalRefused { id: String, reason: String },

    #[error("Runtime operation cancelled.")]
    Cancelled,

    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error(transparent)]
    Core(#[from] CoreError),
}

impl From<RuntimeError> for ApiError {
    fn from(err: RuntimeError) -> Self {
        match err {
            RuntimeError::Validation(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            RuntimeError::AlreadyExists(id) => ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Runtime '{id}' is already installed."),
            )
            .with_remediation("Choose a different version ID or remove the unused runtime first."),
            RuntimeError::NotFound(id) => {
                ApiError::new(ErrorCode::NotFound, format!("Runtime '{id}' was not found."))
            }
            RuntimeError::InvalidArchive(msg) => ApiError::new(ErrorCode::ValidationFailed, msg)
                .with_remediation("Download a fresh archive from the official vendor page."),
            RuntimeError::ChecksumMismatch {
                archive,
                expected,
                actual,
            } => ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Checksum verification failed for {archive}."),
            )
            .with_detail(format!("Expected {expected}, computed {actual}."))
            .with_remediation("Do NOT install this file. Re-download it from the official source."),
            RuntimeError::UnverifiedRefused(msg) => ApiError::new(ErrorCode::ValidationFailed, msg)
                .with_remediation(
                    "Provide an official checksum/signature or explicitly confirm importing an unverified local archive.",
                ),
            RuntimeError::SecurityViolation(msg) => ApiError::new(
                ErrorCode::PathOutsideBoundary,
                format!("Blocked unsafe archive entry: {msg}"),
            )
            .with_remediation("Delete the suspicious archive and download directly from the official vendor."),
            RuntimeError::LimitExceeded(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            RuntimeError::RemovalRefused { id, reason } => ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Refused to remove runtime '{id}': {reason}"),
            ),
            RuntimeError::Cancelled => {
                ApiError::new(ErrorCode::Cancelled, "Runtime import operation was cancelled.")
            }
            RuntimeError::Io { path, source } => {
                ApiError::new(ErrorCode::IoError, format!("File operation failed for {path}"))
                    .with_detail(source.to_string())
            }
            RuntimeError::Zip(e) => ApiError::new(ErrorCode::ValidationFailed, "Invalid ZIP archive.")
                .with_detail(e.to_string()),
            RuntimeError::Core(e) => ApiError::from(e),
        }
    }
}
