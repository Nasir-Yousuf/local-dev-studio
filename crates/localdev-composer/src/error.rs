use localdev_core::{ApiError, CoreError, ErrorCode};
use localdev_php::PhpError;
use localdev_runtime::RuntimeError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ComposerError {
    #[error("No PHP runtime is selected for Composer. Select a managed PHP version first.")]
    NoPhpSelected,

    #[error("Invalid Composer configuration or request: {0}")]
    Validation(String),

    #[error("Composer installation '{0}' not found.")]
    NotFound(String),

    #[error(
        "Composer installation '{0}' already exists. Existing installations are never overwritten."
    )]
    AlreadyExists(String),

    #[error("Invalid or corrupted PHAR file: {0}")]
    InvalidPhar(String),

    #[error("Composer checksum mismatch: expected {expected}, got {actual}.")]
    ChecksumMismatch { expected: String, actual: String },

    #[error("Composer signature verification failed: {0}")]
    SignatureInvalid(String),

    #[error("Composer distribution is unverified and explicit override was not confirmed: {0}")]
    UnverifiedRefused(String),

    #[error("Refused to modify external or unmanaged Composer installation: {0}")]
    ExternalModificationRefused(String),

    #[error("Unsafe project directory rejected: {0}")]
    UnsafeProjectDir(String),

    #[error("Composer execution failed: {0}")]
    ExecutionFailed(String),

    #[error("Composer execution timed out after {0} ms.")]
    Timeout(u64),

    #[error("Composer operation cancelled.")]
    Cancelled,

    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error(transparent)]
    Core(#[from] CoreError),

    #[error(transparent)]
    Php(#[from] PhpError),

    #[error(transparent)]
    Runtime(#[from] RuntimeError),
}

impl From<ComposerError> for ApiError {
    fn from(err: ComposerError) -> Self {
        match err {
            ComposerError::NoPhpSelected => ApiError::new(
                ErrorCode::PrerequisiteMissing,
                "No active PHP runtime is selected for Composer.",
            )
            .with_remediation("Open the Runtimes tab and select a verified PHP version first."),
            ComposerError::Validation(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            ComposerError::NotFound(id) => ApiError::new(
                ErrorCode::NotFound,
                format!("Composer installation '{id}' was not found."),
            ),
            ComposerError::AlreadyExists(id) => ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Composer installation '{id}' already exists."),
            ),
            ComposerError::InvalidPhar(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            ComposerError::ChecksumMismatch { expected, actual } => ApiError::new(
                ErrorCode::ValidationFailed,
                "Composer SHA-384 checksum verification failed.",
            )
            .with_detail(format!("Expected {expected}, computed {actual}."))
            .with_remediation("Do NOT install this PHAR. Download directly from getcomposer.org."),
            ComposerError::SignatureInvalid(msg) => ApiError::new(
                ErrorCode::ValidationFailed,
                "Composer cryptographic signature verification failed.",
            )
            .with_detail(msg),
            ComposerError::UnverifiedRefused(msg) => ApiError::new(ErrorCode::ValidationFailed, msg)
                .with_remediation(
                    "Provide an official SHA-384 digest or explicitly confirm importing an unverified local PHAR.",
                ),
            ComposerError::ExternalModificationRefused(msg) => {
                ApiError::new(ErrorCode::PathOutsideBoundary, msg).with_remediation(
                    "External Composer installations (ComposerSetup, Laragon, PATH) are read-only.",
                )
            }
            ComposerError::UnsafeProjectDir(msg) => ApiError::new(ErrorCode::PathOutsideBoundary, msg),
            ComposerError::ExecutionFailed(msg) => ApiError::new(ErrorCode::InternalError, msg),
            ComposerError::Timeout(ms) => ApiError::new(
                ErrorCode::InternalError,
                format!("Composer command timed out after {ms} ms."),
            )
            .retryable(true),
            ComposerError::Cancelled => {
                ApiError::new(ErrorCode::Cancelled, "Composer operation was cancelled.")
            }
            ComposerError::Io { path, source } => ApiError::new(
                ErrorCode::IoError,
                format!("File operation failed for {path}"),
            )
            .with_detail(source.to_string()),
            ComposerError::Core(e) => ApiError::from(e),
            ComposerError::Php(e) => ApiError::from(e),
            ComposerError::Runtime(e) => ApiError::from(e),
        }
    }
}
