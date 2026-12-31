use localdev_process::ProcessSummary;
use localdev_runtime::VerificationStatus;
use serde::{Deserialize, Serialize};

/// Official Oracle MySQL Community Server references (no invented URLs, no hotlinking).
pub const OFFICIAL_MYSQL_DOWNLOAD_URL: &str = "https://dev.mysql.com/downloads/mysql/";
pub const OFFICIAL_MYSQL_DOCS_URL: &str = "https://dev.mysql.com/doc/refman/8.4/en/";
pub const OFFICIAL_MYSQL_WINDOWS_DOCS_URL: &str =
    "https://dev.mysql.com/doc/refman/8.4/en/windows-installation.html";
pub const OFFICIAL_MYSQL_LICENSE_URL: &str = "https://www.mysql.com/about/legal/licensing/";
pub const MYSQL_COMMUNITY_LICENSE: &str = "GPLv2 (bundled as standalone executable archive — mere aggregation, not linked into LocalDev Studio)";

pub const DEFAULT_MYSQL_PORT: u16 = 3306;
pub const DEFAULT_MYSQL_BIND_ADDRESS: &str = "127.0.0.1";
pub const DEFAULT_MYSQL_GRACEFUL_TIMEOUT_SECS: u64 = 60;

/// Protected MySQL system schemas that can never be dropped via LocalDev Studio.
pub const SYSTEM_DATABASES: &[&str] = &["mysql", "information_schema", "performance_schema", "sys"];

pub fn is_system_database(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    SYSTEM_DATABASES.contains(&lower.as_str())
}

/// Database engine abstraction designed to allow future MariaDB support without scattering
/// MySQL-specific assumptions across generic infrastructure. Only `MySql` is implemented in v1.0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseEngine {
    MySql,
    MariaDbUnsupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseVersion {
    pub raw: String,
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    pub series: String,
    pub is_lts: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseCapabilities {
    pub engine: DatabaseEngine,
    pub supports_validate_config: bool,
    pub uses_redo_log_capacity: bool,
    pub has_mysqldump: bool,
    pub has_mysqladmin: bool,
    pub default_auth_plugin: String,
}

/// Explicit MySQL installation and lifecycle states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MysqlState {
    NotInstalled,
    DetectedExternal,
    Importing,
    Verifying,
    Installed,
    Uninitialized,
    Initializing,
    Configured,
    Starting,
    Running,
    Healthy,
    Degraded,
    Stopping,
    Stopped,
    Crashed,
    Failed,
}

/// Detailed metadata probed from a real MySQL/MariaDB installation (read-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MysqlBuildInfo {
    pub engine: DatabaseEngine,
    pub base_dir: String,
    pub mysqld_exe: String,
    pub mysql_exe: Option<String>,
    pub mysqladmin_exe: Option<String>,
    pub mysqldump_exe: Option<String>,
    pub version: DatabaseVersion,
    pub arch: String,
    pub banner: String,
    pub has_errmsg_sys: bool,
    pub is_managed: bool,
    pub runtime_id: Option<String>,
    pub source_label: String,
    pub capabilities: DatabaseCapabilities,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MysqlValidationReport {
    pub is_valid: bool,
    pub is_supported_engine: bool,
    pub is_x64: bool,
    pub is_supported_series: bool,
    pub vc_runtime_ok: bool,
    pub has_required_tools: bool,
    pub has_errmsg_sys: bool,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MysqlInstallation {
    pub id: String,
    pub state: MysqlState,
    pub info: MysqlBuildInfo,
    pub validation: MysqlValidationReport,
    pub verification_status: VerificationStatus,
}

/// Safe managed `my.ini` settings (stored in `<DataRoot>\config\mysql\<instance-id>\my.ini`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MysqlConfigSettings {
    pub bind_address: String,
    pub port: u16,
    pub character_set_server: String,
    pub collation_server: String,
    pub max_connections: u32,
    pub max_allowed_packet_mb: u32,
    pub innodb_buffer_pool_size_mb: u32,
    /// Used on MySQL 8.4+ (`innodb_redo_log_capacity`).
    pub innodb_redo_log_capacity_mb: u32,
    pub default_storage_engine: String,
    pub sql_mode: String,
}

impl Default for MysqlConfigSettings {
    fn default() -> Self {
        Self {
            bind_address: DEFAULT_MYSQL_BIND_ADDRESS.into(),
            port: DEFAULT_MYSQL_PORT,
            character_set_server: "utf8mb4".into(),
            collation_server: "utf8mb4_0900_ai_ci".into(),
            max_connections: 100,
            max_allowed_packet_mb: 64,
            innodb_buffer_pool_size_mb: 256,
            innodb_redo_log_capacity_mb: 128,
            default_storage_engine: "InnoDB".into(),
            sql_mode: "STRICT_TRANS_TABLES,NO_ZERO_IN_DATE,NO_ZERO_DATE,ERROR_FOR_DIVISION_BY_ZERO,NO_ENGINE_SUBSTITUTION".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MysqlInstanceSummary {
    pub id: String,
    pub runtime_id: String,
    pub version: Option<String>,
    pub data_dir: String,
    pub config_path: String,
    pub error_log_path: String,
    pub bind_address: String,
    pub port: u16,
    pub initialized: bool,
    pub initialization_interrupted: bool,
    pub has_root_credential: bool,
    pub state: MysqlState,
    pub pid: Option<u32>,
    pub db_healthy: bool,
    pub last_health_message: Option<String>,
    pub process: Option<ProcessSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseInfo {
    pub name: String,
    pub charset: Option<String>,
    pub collation: Option<String>,
    pub table_count: u64,
    pub size_bytes: u64,
    pub is_system: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableInfo {
    pub name: String,
    pub engine: Option<String>,
    pub estimated_rows: u64,
    pub data_bytes: u64,
    pub collation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MysqlUserInfo {
    pub user: String,
    pub host: String,
    pub plugin: Option<String>,
    pub account_locked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupRecord {
    pub id: String,
    pub instance_id: String,
    pub database_name: Option<String>,
    pub file_path: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub created_at: String,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MysqlDiagnostics {
    pub instance: MysqlInstanceSummary,
    pub database_count: Option<u64>,
    pub server_version: Option<String>,
    pub server_datadir: Option<String>,
    pub config_valid: bool,
    pub config_output: String,
    pub backup_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MysqlLogResult {
    pub file_path: String,
    pub lines: Vec<String>,
    pub truncated: bool,
}
