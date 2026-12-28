use localdev_core::{ApiError, ErrorCode};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DomainError {
    #[error("Invalid local domain: {0}")]
    InvalidDomain(String),

    #[error("Invalid loopback IP address: {0}")]
    InvalidIp(String),

    #[error("Invalid hosts helper request: {0}")]
    InvalidRequest(String),

    #[error("Managed hosts block markers are malformed: {0}")]
    MalformedMarkers(String),

    #[error("External hosts entry conflict for '{domain}' ({detail})")]
    HostsConflict { domain: String, detail: String },

    #[error("Too many managed hosts entries (max {max}).")]
    TooManyEntries { max: usize },

    #[error("Concurrent modification detected: {0}")]
    ConcurrentModification(String),

    #[error("Refused reparse point or symlink: {0}")]
    ReparsePoint(String),

    #[error("Permission denied: {0}")]
    PermissionDenied(String),

    #[error("Elevation was cancelled by the user.")]
    ElevationCancelled,

    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

impl From<DomainError> for ApiError {
    fn from(err: DomainError) -> Self {
        match err {
            DomainError::InvalidDomain(msg)
            | DomainError::InvalidIp(msg)
            | DomainError::InvalidRequest(msg) => ApiError::new(ErrorCode::ValidationFailed, msg),
            DomainError::MalformedMarkers(msg) => ApiError::new(ErrorCode::ConfigError, msg)
                .with_remediation(
                    "Inspect C:\\Windows\\System32\\drivers\\etc\\hosts manually; LocalDev Studio refused to modify malformed markers.",
                ),
            DomainError::HostsConflict { domain, detail } => ApiError::new(
                ErrorCode::Conflict,
                format!("Domain '{domain}' conflicts with an existing unmanaged hosts entry."),
            )
            .with_detail(detail)
            .with_remediation(
                "Remove or update the conflicting unmanaged entry manually, or choose another *.test domain.",
            ),
            DomainError::TooManyEntries { max } => ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Exceeded maximum of {max} managed hosts entries."),
            ),
            DomainError::ConcurrentModification(msg) => ApiError::new(ErrorCode::Conflict, msg)
                .with_remediation("Refresh and preview the hosts diff again before applying.")
                .retryable(true),
            DomainError::ReparsePoint(msg) => ApiError::new(ErrorCode::PathOutsideBoundary, msg),
            DomainError::PermissionDenied(msg) => {
                ApiError::new(ErrorCode::PermissionDenied, msg)
            }
            DomainError::ElevationCancelled => ApiError::new(
                ErrorCode::ElevationCancelled,
                "Administrator elevation (UAC) was cancelled. Windows hosts was not modified.",
            ),
            DomainError::Io { path, source } => ApiError::new(
                ErrorCode::IoError,
                format!("File operation failed for {path}"),
            )
            .with_detail(source.to_string()),
        }
    }
}
