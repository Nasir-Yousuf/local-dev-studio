use localdev_core::{ApiError, CoreError, ErrorCode};
use localdev_php::PhpError;
use localdev_process::ProcessError;
use localdev_runtime::RuntimeError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum NginxError {
    #[error("Nginx installation '{0}' not found.")]
    NotFound(String),

    #[error("Invalid Nginx installation: {0}")]
    InvalidInstallation(String),

    #[error("Nginx configuration validation failed: {0}")]
    ConfigValidationFailed(String),

    #[error("Nginx FastCGI / PHP integration error: {0}")]
    FastCgiError(String),

    #[error("Unsafe path rejected: {0}")]
    UnsafePath(String),

    #[error("Invalid Nginx setting or request: {0}")]
    Validation(String),

    #[error("Nginx operation failed: {0}")]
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

impl From<NginxError> for ApiError {
    fn from(err: NginxError) -> Self {
        match err {
            NginxError::NotFound(id) => ApiError::new(
                ErrorCode::NotFound,
                format!("Nginx installation '{id}' was not found."),
            ),
            NginxError::InvalidInstallation(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            NginxError::ConfigValidationFailed(msg) => ApiError::new(
                ErrorCode::ConfigError,
                "Nginx configuration failed nginx.exe -t validation.",
            )
            .with_detail(msg)
            .with_remediation("Previous valid configuration was preserved."),
            NginxError::FastCgiError(msg) => ApiError::new(
                ErrorCode::PrerequisiteMissing,
                "PHP FastCGI pool failed to start or validate.",
            )
            .with_detail(msg)
            .with_remediation(
                "Ensure a managed x64 NTS PHP runtime with php-cgi.exe is installed.",
            ),
            NginxError::UnsafePath(msg) => ApiError::new(ErrorCode::PathOutsideBoundary, msg),
            NginxError::Validation(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            NginxError::OperationFailed(msg) => ApiError::new(ErrorCode::InternalError, msg),
            NginxError::Io { path, source } => {
                ApiError::new(ErrorCode::IoError, format!("I/O error at {path}: {source}"))
            }
            NginxError::Core(e) => ApiError::from(e),
            NginxError::Process(e) => ApiError::from(e),
            NginxError::Runtime(e) => ApiError::from(e),
            NginxError::Php(e) => ApiError::from(e),
        }
    }
}
