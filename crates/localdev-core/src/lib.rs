pub mod config;
pub mod db;
pub mod error;
pub mod logging;
pub mod paths;
pub mod redaction;

pub use config::{AppSettings, ThemePreference};
pub use db::{
    BackupDbRow, MetadataDb, MysqlInstanceDbRow, ProjectDbRow, ProjectHealthStatus,
    ProjectServeMode, ProjectUpdate, RuntimeDbRow, ServiceDbRow, TaskRecord, TaskStatus,
    VirtualHostDbRow, VirtualHostDomainMeta,
};
pub use error::{ApiError, CoreError, ErrorCode};
pub use logging::{LogTailResult, LoggingGuard, init_logging, read_latest_app_log_tail};
pub use paths::{
    DATA_ROOT_MARKER_FILENAME, DATA_ROOT_MARKER_SCHEMA_VERSION, DEFAULT_DATA_ROOT,
    DataRootInspection, DataRootMarker, PathWarnings, StoragePaths, inspect_data_root,
    read_data_root_marker, validate_data_root_path, write_data_root_marker,
};
pub use redaction::SecretRedactor;
