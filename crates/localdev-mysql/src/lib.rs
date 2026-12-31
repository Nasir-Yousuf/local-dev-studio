pub mod admin;
pub mod backup;
pub mod config;
pub mod connection;
pub mod detect;
pub mod error;
pub mod instance;
pub mod logs;
pub mod model;
pub mod supervision;

pub use admin::{
    MAX_MYSQL_DB_NAME_LEN, MAX_MYSQL_USERNAME_LEN, create_database, create_user, delete_user,
    drop_database, escape_mysql_grant_db_name, grant_database_privileges, list_databases,
    list_tables, list_users, update_user_password, validate_mysql_host, validate_mysql_username,
    validate_sql_identifier,
};
pub use backup::{
    MysqlBackupParams, MysqlRestoreParams, create_mysql_backup, list_mysql_backups,
    managed_instance_backups_dir, restore_mysql_backup, verify_dump_completion_marker,
};
pub use config::{
    MysqlConfigUpdateResult, apply_managed_my_ini, format_mysql_path, managed_error_log_path,
    managed_instance_cache_dir, managed_instance_logs_dir, managed_my_ini_path,
    managed_pid_file_path, managed_tmp_dir, render_minimal_init_ini, render_my_ini,
    sync_managed_my_ini_port, update_my_ini_key_preserving, validate_config_with_mysqld,
    validate_mysql_config,
};
pub use connection::{
    MysqlIdentityProbe, build_opts, connect_instance, generate_strong_password,
    rotate_expired_root_password, verify_instance_identity,
};
pub use detect::{
    detect_external_mysql_installations, discover_managed_mysql_installations, inspect_pe_arch,
    parse_mysql_version, probe_mysql_installation, strip_verbatim_path,
    validate_mysql_installation,
};
pub use error::MysqlError;
pub use instance::{
    INIT_MARKER_FILENAME, INSTANCE_MARKER_FILENAME, InstanceMarker, MysqlInitResult,
    create_mysql_instance, initialize_mysql_instance, is_init_interrupted, is_instance_initialized,
    mark_instance_password_rotated, parse_temporary_root_password, read_instance_marker,
    root_credential_target, validate_instance_id, validate_new_datadir_empty,
};
pub use logs::read_mysql_error_log_tail;
pub use model::{
    BackupRecord, DEFAULT_MYSQL_BIND_ADDRESS, DEFAULT_MYSQL_GRACEFUL_TIMEOUT_SECS,
    DEFAULT_MYSQL_PORT, DatabaseCapabilities, DatabaseEngine, DatabaseInfo, DatabaseVersion,
    MYSQL_COMMUNITY_LICENSE, MysqlBuildInfo, MysqlConfigSettings, MysqlDiagnostics,
    MysqlInstallation, MysqlInstanceSummary, MysqlLogResult, MysqlState, MysqlUserInfo,
    MysqlValidationReport, OFFICIAL_MYSQL_DOCS_URL, OFFICIAL_MYSQL_DOWNLOAD_URL,
    OFFICIAL_MYSQL_LICENSE_URL, OFFICIAL_MYSQL_WINDOWS_DOCS_URL, SYSTEM_DATABASES, TableInfo,
    is_system_database,
};
pub use supervision::{
    MysqlStartParams, MysqlStopParams, build_client_cnf_content, build_mysql_process_spec,
    map_process_state, mysql_process_id, set_default_mysql_runtime, start_managed_mysql,
    stop_managed_mysql,
};
