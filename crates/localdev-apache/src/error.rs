use localdev_core::{ApiError, CoreError, ErrorCode};
use localdev_php::PhpError;
use localdev_process::ProcessError;
use localdev_runtime::RuntimeError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ApacheError {
    #[error("Apache installation '{0}' not found.")]
    NotFound(String),

    #[error("Invalid Apache installation: {0}")]
    InvalidInstallation(String),

    #[error("Apache configuration validation failed: {0}")]
    ConfigValidationFailed(String),

    #[error("Apache FastCGI / PHP NTS integration rejected: {0}")]
    FastCgiIncompatible(String),

    #[error("Unsafe document root or path rejected: {0}")]
    UnsafePath(String),

    #[error("Refused to modify external or unmanaged Apache installation: {0}")]
    ExternalModificationRefused(String),

    #[error("Port {port} is already in use by {owner_summary}.")]
    PortConflict {
        port: u16,
        owner_summary: String,
        suggested_port: Option<u16>,
    },

    #[error("Invalid Apache setting or request: {0}")]
    Validation(String),

    #[error("Apache operation failed: {0}")]
    OperationFailed(String),

    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error(transparent)]
    Core(#[from] CoreError),

    #[error(transparent)]
    Process(#[from] ProcessError),

    #[error(transparent)]
    Runtime(#[from] RuntimeError),

    #[error(transparent)]
    Php(#[from] PhpError),
}

impl From<ApacheError> for ApiError {
    fn from(err: ApacheError) -> Self {
        match err {
            ApacheError::NotFound(id) => ApiError::new(
                ErrorCode::NotFound,
                format!("Apache installation '{id}' was not found."),
            ),
            ApacheError::InvalidInstallation(msg) => {
                ApiError::new(ErrorCode::ValidationFailed, msg)
            }
            ApacheError::ConfigValidationFailed(msg) => ApiError::new(
                ErrorCode::ConfigError,
                "Apache configuration failed httpd.exe validation.",
            )
            .with_detail(msg)
            .with_remediation("Previous valid configuration was preserved or rolled back."),
            ApacheError::FastCgiIncompatible(msg) => ApiError::new(
                ErrorCode::PrerequisiteMissing,
                "PHP FastCGI integration requirements were not met.",
            )
            .with_detail(msg)
            .with_remediation(
                "Select a Windows x64 Non-Thread-Safe (NTS) PHP build with php-cgi.exe and a compatible mod_fcgid.so.",
            ),
            ApacheError::UnsafePath(msg) => ApiError::new(ErrorCode::PathOutsideBoundary, msg),
            ApacheError::ExternalModificationRefused(msg) => {
                ApiError::new(ErrorCode::PathOutsideBoundary, msg).with_remediation(
                    "External Apache installations (XAMPP, Laragon, standalone) are strictly read-only.",
                )
            }
            ApacheError::PortConflict {
                port,
                owner_summary,
                suggested_port,
            } => ApiError::new(
                ErrorCode::PortConflict,
                format!("Port {port} is already occupied by {owner_summary}."),
            )
            .with_remediation(match suggested_port {
                Some(alt) => {
                    format!("Confirm switching Apache to port {alt} instead of stopping external services.")
                }
                None => "Choose an unused loopback port and confirm the configuration update.".into(),
            }),
            ApacheError::Validation(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            ApacheError::OperationFailed(msg) => ApiError::new(ErrorCode::InternalError, msg),
            ApacheError::Io { path, source } => ApiError::new(
                ErrorCode::IoError,
                format!("File operation failed for {path}"),
            )
            .with_detail(source.to_string()),
            ApacheError::Core(e) => ApiError::from(e),
            ApacheError::Process(e) => ApiError::from(e),
            ApacheError::Runtime(e) => ApiError::from(e),
            ApacheError::Php(e) => ApiError::from(e),
        }
    }
}
