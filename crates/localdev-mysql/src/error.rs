use localdev_core::{ApiError, CoreError, ErrorCode};
use localdev_process::ProcessError;
use localdev_runtime::RuntimeError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MysqlError {
    #[error("MySQL runtime '{0}' not found.")]
    RuntimeNotFound(String),

    #[error("MySQL instance '{0}' not found.")]
    InstanceNotFound(String),

    #[error("MySQL instance '{0}' already exists.")]
    InstanceAlreadyExists(String),

    #[error("Invalid MySQL installation: {0}")]
    InvalidInstallation(String),

    #[error("Unsupported database engine: {0}")]
    UnsupportedEngine(String),

    #[error("Unsafe MySQL data directory refused: {0}")]
    UnsafeDataDir(String),

    #[error("Refused to initialize non-empty or already-initialized MySQL data directory: {0}")]
    DataDirNotEmpty(String),

    #[error("Previous initialization appears interrupted at {0}. Refusing automatic re-init.")]
    InterruptedInitialization(String),

    #[error("MySQL configuration validation failed: {0}")]
    ConfigValidationFailed(String),

    #[error("MySQL system database '{0}' is protected and cannot be modified or dropped.")]
    ProtectedSystemDatabase(String),

    #[error("Invalid SQL identifier or parameter: {0}")]
    InvalidIdentifier(String),

    #[error("MySQL authentication or credential error: {0}")]
    AuthError(String),

    #[error("MySQL connection failed: {0}")]
    ConnectionFailed(String),

    #[error("MySQL query failed: {0}")]
    QueryFailed(String),

    #[error("MySQL backup or restore failed: {0}")]
    BackupFailed(String),

    #[error("Refused to modify external or unmanaged MySQL installation: {0}")]
    ExternalModificationRefused(String),

    #[error("Invalid MySQL setting or request: {0}")]
    Validation(String),

    #[error("MySQL operation failed: {0}")]
    OperationFailed(String),

    #[error("MySQL operation cancelled.")]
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
    Process(#[from] ProcessError),

    #[error(transparent)]
    Runtime(#[from] RuntimeError),
}

impl From<MysqlError> for ApiError {
    fn from(err: MysqlError) -> Self {
        match err {
            MysqlError::RuntimeNotFound(id) => ApiError::new(
                ErrorCode::NotFound,
                format!("MySQL runtime '{id}' was not found."),
            ),
            MysqlError::InstanceNotFound(id) => ApiError::new(
                ErrorCode::NotFound,
                format!("MySQL instance '{id}' was not found."),
            ),
            MysqlError::InstanceAlreadyExists(id) => ApiError::new(
                ErrorCode::ValidationFailed,
                format!("MySQL instance '{id}' already exists."),
            ),
            MysqlError::InvalidInstallation(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            MysqlError::UnsupportedEngine(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            MysqlError::UnsafeDataDir(msg) => ApiError::new(ErrorCode::PathOutsideBoundary, msg),
            MysqlError::DataDirNotEmpty(msg) => ApiError::new(ErrorCode::ValidationFailed, msg)
                .with_remediation(
                    "Choose a brand-new empty directory. LocalDev Studio never overwrites or re-initializes existing MySQL data.",
                ),
            MysqlError::InterruptedInitialization(msg) => ApiError::new(ErrorCode::ConfigError, msg)
                .with_remediation(
                    "Inspect mysql error logs and remove the failed temporary directory manually only after confirming it holds no user data.",
                ),
            MysqlError::ConfigValidationFailed(msg) => ApiError::new(
                ErrorCode::ConfigError,
                "MySQL configuration failed mysqld --validate-config.",
            )
            .with_detail(msg)
            .with_remediation("Previous valid my.ini was preserved or rolled back."),
            MysqlError::ProtectedSystemDatabase(name) => ApiError::new(
                ErrorCode::ValidationFailed,
                format!("System database '{name}' is protected and cannot be dropped."),
            ),
            MysqlError::InvalidIdentifier(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            MysqlError::AuthError(msg) => ApiError::new(ErrorCode::ConfigError, msg)
                .with_remediation("Verify the root credential stored in Windows Credential Manager."),
            MysqlError::ConnectionFailed(msg) => {
                ApiError::new(ErrorCode::InternalError, msg).retryable(true)
            }
            MysqlError::QueryFailed(msg) => ApiError::new(ErrorCode::InternalError, msg),
            MysqlError::BackupFailed(msg) => ApiError::new(ErrorCode::InternalError, msg),
            MysqlError::ExternalModificationRefused(msg) => {
                ApiError::new(ErrorCode::PathOutsideBoundary, msg).with_remediation(
                    "External installations (Laragon MySQL, XAMPP MariaDB, standalone) are strictly read-only.",
                )
            }
            MysqlError::Validation(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            MysqlError::OperationFailed(msg) => ApiError::new(ErrorCode::InternalError, msg),
            MysqlError::Cancelled => {
                ApiError::new(ErrorCode::Cancelled, "MySQL operation was cancelled.")
            }
            MysqlError::Io { path, source } => ApiError::new(
                ErrorCode::IoError,
                format!("File operation failed for {path}"),
            )
            .with_detail(source.to_string()),
            MysqlError::Core(e) => ApiError::from(e),
            MysqlError::Process(e) => ApiError::from(e),
            MysqlError::Runtime(e) => ApiError::from(e),
        }
    }
}
