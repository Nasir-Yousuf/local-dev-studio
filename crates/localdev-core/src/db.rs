use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use chrono::Utc;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::config::AppSettings;
use crate::error::CoreError;
use crate::paths::normalize_path_key;

static BACKUP_TMP_SEQ: AtomicU64 = AtomicU64::new(0);
#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
#[cfg(windows)]
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0010;

const LATEST_SCHEMA_VERSION: i64 = 6;
const SETTINGS_KEY: &str = "app_settings";

const MIGRATION_V1: &str = r#"
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY NOT NULL,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS runtimes (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('php', 'apache', 'nginx', 'mysql', 'composer')),
    version TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('managed', 'external')),
    install_path TEXT NOT NULL,
    sha256 TEXT,
    verified_at TEXT,
    is_default INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS mysql_instances (
    id TEXT PRIMARY KEY NOT NULL,
    runtime_id TEXT NOT NULL,
    data_dir TEXT NOT NULL UNIQUE,
    port INTEGER NOT NULL,
    bind_address TEXT NOT NULL,
    pipe_name TEXT,
    credential_ref TEXT,
    initialized_at TEXT,
    last_clean_stop_at TEXT,
    last_pid INTEGER,
    last_pid_start_time TEXT,
    FOREIGN KEY (runtime_id) REFERENCES runtimes(id)
);

CREATE TABLE IF NOT EXISTS services (
    name TEXT PRIMARY KEY NOT NULL CHECK (name IN ('apache', 'nginx', 'mysql')),
    desired_port INTEGER NOT NULL,
    bind_address TEXT NOT NULL,
    auto_start INTEGER NOT NULL DEFAULT 0,
    last_clean_stop_at TEXT,
    last_pid INTEGER,
    last_pid_start_time TEXT
);

CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    root_path TEXT NOT NULL UNIQUE,
    php_runtime_id TEXT,
    domain TEXT,
    serve_mode TEXT NOT NULL CHECK (serve_mode IN ('apache', 'artisan')),
    mysql_instance_id TEXT,
    db_name TEXT,
    db_user TEXT,
    created_at TEXT NOT NULL,
    FOREIGN KEY (php_runtime_id) REFERENCES runtimes(id),
    FOREIGN KEY (mysql_instance_id) REFERENCES mysql_instances(id)
);

CREATE TABLE IF NOT EXISTS virtual_hosts (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT,
    domain TEXT NOT NULL UNIQUE,
    document_root TEXT NOT NULL,
    php_runtime_id TEXT,
    enabled INTEGER NOT NULL DEFAULT 1,
    config_path TEXT NOT NULL,
    hosts_synced INTEGER NOT NULL DEFAULT 0,
    FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE SET NULL,
    FOREIGN KEY (php_runtime_id) REFERENCES runtimes(id)
);

CREATE TABLE IF NOT EXISTS backups (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('mysql', 'config', 'hosts')),
    target_id TEXT NOT NULL,
    file_path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    sha256 TEXT NOT NULL,
    created_at TEXT NOT NULL,
    notes TEXT
);

CREATE TABLE IF NOT EXISTS tasks (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('running', 'succeeded', 'failed', 'cancelled')),
    summary TEXT NOT NULL,
    log_path TEXT,
    error_message TEXT,
    started_at TEXT NOT NULL,
    finished_at TEXT
);
"#;

const MIGRATION_V2: &str = r#"
ALTER TABLE runtimes ADD COLUMN metadata_json TEXT;
ALTER TABLE runtimes ADD COLUMN install_status TEXT NOT NULL DEFAULT 'installed';
ALTER TABLE runtimes ADD COLUMN verification_status TEXT NOT NULL DEFAULT 'unverified';
ALTER TABLE runtimes ADD COLUMN arch TEXT NOT NULL DEFAULT 'x64';
"#;

const MIGRATION_V3: &str = r#"
ALTER TABLE services ADD COLUMN exe_path TEXT;
ALTER TABLE services ADD COLUMN runtime_id TEXT;
ALTER TABLE services ADD COLUMN config_path TEXT;
ALTER TABLE services ADD COLUMN data_dir TEXT;
ALTER TABLE mysql_instances ADD COLUMN exe_path TEXT;
ALTER TABLE mysql_instances ADD COLUMN config_path TEXT;
"#;

const MIGRATION_V4: &str = r#"
ALTER TABLE virtual_hosts ADD COLUMN include_ipv6 INTEGER NOT NULL DEFAULT 0;
ALTER TABLE virtual_hosts ADD COLUMN desired_hosts_sync INTEGER NOT NULL DEFAULT 0;
ALTER TABLE virtual_hosts ADD COLUMN last_hosts_hash TEXT;
ALTER TABLE virtual_hosts ADD COLUMN last_synced_at TEXT;
ALTER TABLE virtual_hosts ADD COLUMN last_error TEXT;
"#;

const MIGRATION_V5_COLUMNS: &str = r#"
ALTER TABLE projects ADD COLUMN canonical_root_key TEXT;
ALTER TABLE projects ADD COLUMN project_type TEXT NOT NULL DEFAULT 'laravel';
ALTER TABLE projects ADD COLUMN laravel_version TEXT;
ALTER TABLE projects ADD COLUMN php_requirement TEXT;
ALTER TABLE projects ADD COLUMN composer_runtime_id TEXT REFERENCES runtimes(id);
ALTER TABLE projects ADD COLUMN vhost_id TEXT REFERENCES virtual_hosts(id) ON DELETE SET NULL;
ALTER TABLE projects ADD COLUMN db_credential_ref TEXT;
ALTER TABLE projects ADD COLUMN health_status TEXT NOT NULL DEFAULT 'unknown';
ALTER TABLE projects ADD COLUMN last_health_check_at TEXT;
ALTER TABLE projects ADD COLUMN last_error TEXT;
ALTER TABLE projects ADD COLUMN updated_at TEXT;
"#;

const MIGRATION_V5_INDEXES: &str = r#"
CREATE UNIQUE INDEX IF NOT EXISTS idx_projects_canonical_root_key
    ON projects(canonical_root_key)
    WHERE canonical_root_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_projects_php_runtime_id
    ON projects(php_runtime_id);
CREATE INDEX IF NOT EXISTS idx_projects_composer_runtime_id
    ON projects(composer_runtime_id);
CREATE INDEX IF NOT EXISTS idx_projects_mysql_instance_id
    ON projects(mysql_instance_id);
CREATE INDEX IF NOT EXISTS idx_projects_vhost_id
    ON projects(vhost_id);
"#;

const MIGRATION_V6_REBUILD_TABLES: &str = r#"
CREATE TABLE runtimes_new (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('php', 'apache', 'nginx', 'mysql', 'composer')),
    version TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('managed', 'external')),
    install_path TEXT NOT NULL,
    sha256 TEXT,
    verified_at TEXT,
    is_default INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    metadata_json TEXT,
    install_status TEXT NOT NULL DEFAULT 'installed',
    verification_status TEXT NOT NULL DEFAULT 'unverified',
    arch TEXT NOT NULL DEFAULT 'x64'
);
INSERT INTO runtimes_new (
    id, kind, version, source, install_path, sha256, verified_at, is_default,
    created_at, metadata_json, install_status, verification_status, arch
)
SELECT
    id, kind, version, source, install_path, sha256, verified_at, is_default,
    created_at, metadata_json, install_status, verification_status, arch
FROM runtimes;
DROP TABLE runtimes;
ALTER TABLE runtimes_new RENAME TO runtimes;

CREATE TABLE services_new (
    name TEXT PRIMARY KEY NOT NULL CHECK (name IN ('apache', 'nginx', 'mysql')),
    desired_port INTEGER NOT NULL,
    bind_address TEXT NOT NULL,
    auto_start INTEGER NOT NULL DEFAULT 0,
    last_clean_stop_at TEXT,
    last_pid INTEGER,
    last_pid_start_time TEXT,
    exe_path TEXT,
    runtime_id TEXT,
    config_path TEXT,
    data_dir TEXT
);
INSERT INTO services_new (
    name, desired_port, bind_address, auto_start, last_clean_stop_at, last_pid,
    last_pid_start_time, exe_path, runtime_id, config_path, data_dir
)
SELECT
    name, desired_port, bind_address, auto_start, last_clean_stop_at, last_pid,
    last_pid_start_time, exe_path, runtime_id, config_path, data_dir
FROM services;
DROP TABLE services;
ALTER TABLE services_new RENAME TO services;
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProjectServeMode {
    #[default]
    Apache,
    Artisan,
}

impl ProjectServeMode {
    fn as_str(self) -> &'static str {
        match self {
            ProjectServeMode::Apache => "apache",
            ProjectServeMode::Artisan => "artisan",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "artisan" => ProjectServeMode::Artisan,
            _ => ProjectServeMode::Apache,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProjectHealthStatus {
    #[default]
    Unknown,
    Healthy,
    IncompleteInstall,
    MissingEnv,
    MissingAppKey,
    PhpIncompatible,
    MissingExtensions,
    RuntimeMissing,
    DirectoryMissing,
    DbMissing,
    InvalidProject,
    UntrustedPath,
    Error,
}

impl ProjectHealthStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ProjectHealthStatus::Unknown => "unknown",
            ProjectHealthStatus::Healthy => "healthy",
            ProjectHealthStatus::IncompleteInstall => "incomplete_install",
            ProjectHealthStatus::MissingEnv => "missing_env",
            ProjectHealthStatus::MissingAppKey => "missing_app_key",
            ProjectHealthStatus::PhpIncompatible => "php_incompatible",
            ProjectHealthStatus::MissingExtensions => "missing_extensions",
            ProjectHealthStatus::RuntimeMissing => "runtime_missing",
            ProjectHealthStatus::DirectoryMissing => "directory_missing",
            ProjectHealthStatus::DbMissing => "db_missing",
            ProjectHealthStatus::InvalidProject => "invalid_project",
            ProjectHealthStatus::UntrustedPath => "untrusted_path",
            ProjectHealthStatus::Error => "error",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "healthy" => ProjectHealthStatus::Healthy,
            "incomplete_install" => ProjectHealthStatus::IncompleteInstall,
            "missing_env" => ProjectHealthStatus::MissingEnv,
            "missing_app_key" => ProjectHealthStatus::MissingAppKey,
            "php_incompatible" => ProjectHealthStatus::PhpIncompatible,
            "missing_extensions" => ProjectHealthStatus::MissingExtensions,
            "runtime_missing" => ProjectHealthStatus::RuntimeMissing,
            "directory_missing" => ProjectHealthStatus::DirectoryMissing,
            "db_missing" => ProjectHealthStatus::DbMissing,
            "invalid_project" => ProjectHealthStatus::InvalidProject,
            "untrusted_path" => ProjectHealthStatus::UntrustedPath,
            "error" => ProjectHealthStatus::Error,
            _ => ProjectHealthStatus::Unknown,
        }
    }
}

/// Typed SQLite row for a registered Laravel project (Migration V5).
/// Never contains plaintext passwords, API keys, or database credentials — `db_credential_ref`
/// stores only a Windows Credential Manager target reference (`LocalDevStudio/...`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectDbRow {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub canonical_root_key: String,
    pub project_type: String,
    pub laravel_version: Option<String>,
    pub php_requirement: Option<String>,
    pub php_runtime_id: Option<String>,
    pub composer_runtime_id: Option<String>,
    pub domain: Option<String>,
    pub serve_mode: ProjectServeMode,
    pub vhost_id: Option<String>,
    pub mysql_instance_id: Option<String>,
    pub db_name: Option<String>,
    pub db_user: Option<String>,
    pub db_credential_ref: Option<String>,
    pub health_status: ProjectHealthStatus,
    pub last_health_check_at: Option<String>,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Explicit metadata update payload for `MetadataDb::update_project`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectUpdate {
    pub name: Option<String>,
    pub root_path: Option<String>,
    pub laravel_version: Option<Option<String>>,
    pub php_requirement: Option<Option<String>>,
    pub php_runtime_id: Option<Option<String>>,
    pub composer_runtime_id: Option<Option<String>>,
    pub domain: Option<Option<String>>,
    pub serve_mode: Option<ProjectServeMode>,
    pub vhost_id: Option<Option<String>>,
    pub mysql_instance_id: Option<Option<String>>,
    pub db_name: Option<Option<String>>,
    pub db_user: Option<Option<String>>,
    pub db_credential_ref: Option<Option<String>>,
}

fn validate_project_id_str(id: &str) -> Result<String, CoreError> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(CoreError::Validation(format!(
            "Invalid project id '{id}'. Use 1–64 ASCII letters, digits, '-' or '_'."
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_credential_ref(cred_ref: Option<&str>) -> Result<(), CoreError> {
    let Some(r) = cred_ref else {
        return Ok(());
    };
    let trimmed = r.trim();
    if trimmed.is_empty()
        || !trimmed.starts_with("LocalDevStudio/")
        || trimmed.contains('\r')
        || trimmed.contains('\n')
        || trimmed.contains(' ')
        || trimmed.contains('=')
        || trimmed.len() > 200
    {
        return Err(CoreError::Validation(
            "Invalid db_credential_ref: must be a namespaced Windows Credential Manager key starting with 'LocalDevStudio/' (never a plaintext password)."
                .into(),
        ));
    }
    Ok(())
}

fn map_project_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectDbRow> {
    let serve_str: String = row.get(10)?;
    let health_str: String = row.get(16)?;
    let created_at: String = row.get(19)?;
    let updated_opt: Option<String> = row.get(20)?;
    Ok(ProjectDbRow {
        id: row.get(0)?,
        name: row.get(1)?,
        root_path: row.get(2)?,
        canonical_root_key: row.get(3)?,
        project_type: row.get(4)?,
        laravel_version: row.get(5)?,
        php_requirement: row.get(6)?,
        php_runtime_id: row.get(7)?,
        composer_runtime_id: row.get(8)?,
        domain: row.get(9)?,
        serve_mode: ProjectServeMode::parse(&serve_str),
        vhost_id: row.get(11)?,
        mysql_instance_id: row.get(12)?,
        db_name: row.get(13)?,
        db_user: row.get(14)?,
        db_credential_ref: row.get(15)?,
        health_status: ProjectHealthStatus::parse(&health_str),
        last_health_check_at: row.get(17)?,
        last_error: row.get(18)?,
        updated_at: updated_opt.unwrap_or_else(|| created_at.clone()),
        created_at,
    })
}

const PROJECT_SELECT_COLUMNS: &str = "id, name, root_path, canonical_root_key, project_type, \
    laravel_version, php_requirement, php_runtime_id, composer_runtime_id, domain, serve_mode, \
    vhost_id, mysql_instance_id, db_name, db_user, db_credential_ref, health_status, \
    last_health_check_at, last_error, created_at, updated_at";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeDbRow {
    pub id: String,
    pub kind: String,
    pub version: String,
    pub source: String,
    pub install_path: String,
    pub sha256: Option<String>,
    pub verified_at: Option<String>,
    pub is_default: bool,
    pub created_at: String,
    pub metadata_json: Option<String>,
    pub install_status: String,
    pub verification_status: String,
    pub arch: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MysqlInstanceDbRow {
    pub id: String,
    pub runtime_id: String,
    pub data_dir: String,
    pub port: u16,
    pub bind_address: String,
    pub pipe_name: Option<String>,
    pub credential_ref: Option<String>,
    pub initialized_at: Option<String>,
    pub last_clean_stop_at: Option<String>,
    pub last_pid: Option<u32>,
    pub last_pid_start_time: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupDbRow {
    pub id: String,
    pub kind: String,
    pub target_id: String,
    pub file_path: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub created_at: String,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualHostDbRow {
    pub id: String,
    pub project_id: Option<String>,
    pub domain: String,
    pub document_root: String,
    pub php_runtime_id: Option<String>,
    pub enabled: bool,
    pub config_path: String,
    pub hosts_synced: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualHostDomainMeta {
    pub id: String,
    pub include_ipv6: bool,
    pub desired_hosts_sync: bool,
    pub last_hosts_hash: Option<String>,
    pub last_synced_at: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceDbRow {
    pub name: String,
    pub desired_port: u16,
    pub bind_address: String,
    pub auto_start: bool,
    pub last_clean_stop_at: Option<String>,
    pub last_pid: Option<u32>,
    pub last_pid_start_time: Option<String>,
    pub exe_path: Option<String>,
    pub runtime_id: Option<String>,
    pub config_path: Option<String>,
    pub data_dir: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl TaskStatus {
    fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Running => "running",
            TaskStatus::Succeeded => "succeeded",
            TaskStatus::Failed => "failed",
            TaskStatus::Cancelled => "cancelled",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "succeeded" => TaskStatus::Succeeded,
            "failed" => TaskStatus::Failed,
            "cancelled" => TaskStatus::Cancelled,
            _ => TaskStatus::Running,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRecord {
    pub id: String,
    pub kind: String,
    pub status: TaskStatus,
    pub summary: String,
    pub log_path: Option<String>,
    pub error_message: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

/// Wrapper around LocalDev Studio's SQLite metadata database.
/// Contains app metadata only — never user databases or plaintext passwords.
pub struct MetadataDb {
    conn: Connection,
    path: Option<PathBuf>,
}

impl MetadataDb {
    pub fn open(path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| CoreError::Io {
                path: parent.display().to_string(),
                source,
            })?;
        }
        let conn = Connection::open(path)?;
        let mut db = Self {
            conn,
            path: Some(path.to_path_buf()),
        };
        db.configure_pragmas()?;
        db.run_migrations()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self, CoreError> {
        let conn = Connection::open_in_memory()?;
        let mut db = Self { conn, path: None };
        db.configure_pragmas()?;
        db.run_migrations()?;
        Ok(db)
    }

    fn configure_pragmas(&mut self) -> Result<(), CoreError> {
        self.conn.busy_timeout(Duration::from_secs(5))?;
        self.conn.pragma_update(None, "foreign_keys", "ON")?;
        if self.path.is_some() {
            self.conn.pragma_update(None, "journal_mode", "WAL")?;
            self.conn.pragma_update(None, "synchronous", "NORMAL")?;
        }
        Ok(())
    }

    fn current_schema_version(&self) -> Result<i64, CoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY NOT NULL,
                applied_at TEXT NOT NULL
            );",
        )?;
        let version: Option<i64> = self
            .conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .optional()?
            .flatten();
        Ok(version.unwrap_or(0))
    }

    /// Creates a consistent, integrity-verified SQLite snapshot using `VACUUM INTO` via a unique
    /// same-directory staging file and durable atomic replacement.
    ///
    /// Never deletes an existing backup prior to staging, validation, `sync_all()`, and atomic
    /// publication — if any step fails, any previously valid backup at `dest` stays untouched.
    pub fn backup_to(&self, dest: &Path) -> Result<(), CoreError> {
        let escaped_ref = |tmp: &Path| {
            let escaped = tmp.to_string_lossy().replace('\'', "''");
            self.conn
                .execute_batch(&format!("VACUUM INTO '{escaped}';"))
                .map_err(CoreError::from)
        };
        backup_to_with_hooks(
            dest,
            escaped_ref,
            validate_sqlite_backup_file,
            publish_sqlite_backup_atomic,
        )
    }

    fn run_migrations(&mut self) -> Result<(), CoreError> {
        let current = self.current_schema_version()?;
        if current >= LATEST_SCHEMA_VERSION {
            return Ok(());
        }

        // Back up existing metadata DB before applying any upgrade migration.
        if current > 0
            && let Some(ref db_path) = self.path
        {
            let bak = db_path.with_extension(format!("sqlite.v{current}.bak"));
            self.backup_to(&bak)?;
        }

        if current < 1 {
            let tx = self.conn.transaction()?;
            tx.execute_batch(MIGRATION_V1)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![1_i64, Utc::now().to_rfc3339()],
            )?;
            tx.commit()?;
        }

        if current < 2 {
            let tx = self.conn.transaction()?;
            tx.execute_batch(MIGRATION_V2)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![2_i64, Utc::now().to_rfc3339()],
            )?;
            tx.commit()?;
        }

        if current < 3 {
            let tx = self.conn.transaction()?;
            tx.execute_batch(MIGRATION_V3)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![3_i64, Utc::now().to_rfc3339()],
            )?;
            tx.commit()?;
        }

        if current < 4 {
            let tx = self.conn.transaction()?;
            tx.execute_batch(MIGRATION_V4)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![4_i64, Utc::now().to_rfc3339()],
            )?;
            tx.commit()?;
        }

        if current < 5 {
            let tx = self.conn.transaction()?;
            tx.execute_batch(MIGRATION_V5_COLUMNS)?;

            // Backfill canonical_root_key and updated_at for any pre-existing V1–V4 project rows.
            // Detect Windows case-insensitive duplicates BEFORE creating the unique index so
            // a legacy DB conflict rolls back cleanly without corrupting existing data.
            let existing_rows: Vec<(String, String, String)> = {
                let mut stmt = tx.prepare("SELECT id, root_path, created_at FROM projects")?;
                let iter = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
                let mut rows = Vec::new();
                for r in iter {
                    rows.push(r?);
                }
                rows
            };
            let mut seen_keys = std::collections::HashMap::<String, String>::new();
            for (proj_id, root_path, created_at) in existing_rows {
                let canon_key = normalize_path_key(Path::new(&root_path));
                if let Some(prev_id) = seen_keys.insert(canon_key.clone(), proj_id.clone()) {
                    return Err(CoreError::Conflict(format!(
                        "Cannot complete Migration V5: projects '{prev_id}' and '{proj_id}' map to the same canonical path '{canon_key}'. Database left unchanged at V4."
                    )));
                }
                tx.execute(
                    "UPDATE projects SET canonical_root_key = ?2, updated_at = COALESCE(updated_at, ?3) WHERE id = ?1",
                    params![proj_id, canon_key, created_at],
                )?;
            }

            tx.execute_batch(MIGRATION_V5_INDEXES)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![5_i64, Utc::now().to_rfc3339()],
            )?;
            tx.commit()?;
        }

        if current < 6 {
            self.conn.pragma_update(None, "foreign_keys", "OFF")?;
            let mig_res = (|| -> Result<(), CoreError> {
                let tx = self.conn.transaction()?;
                tx.execute_batch(MIGRATION_V6_REBUILD_TABLES)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                    params![6_i64, Utc::now().to_rfc3339()],
                )?;
                tx.commit()?;
                Ok(())
            })();
            let _ = self.conn.pragma_update(None, "foreign_keys", "ON");
            mig_res?;
        }

        Ok(())
    }

    pub fn schema_version(&self) -> Result<i64, CoreError> {
        self.current_schema_version()
    }

    pub fn has_saved_settings(&self) -> Result<bool, CoreError> {
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM settings WHERE key = ?1 LIMIT 1",
                params![SETTINGS_KEY],
                |row| row.get(0),
            )
            .optional()?;
        Ok(exists.is_some())
    }

    pub fn get_settings(&self) -> Result<AppSettings, CoreError> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = ?1",
                params![SETTINGS_KEY],
                |row| row.get(0),
            )
            .optional()?;

        match raw {
            Some(json) => Ok(serde_json::from_str(&json)?),
            None => Ok(AppSettings::default()),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), CoreError> {
        settings.validate()?;
        let json = serde_json::to_string(settings)?;
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO settings (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![SETTINGS_KEY, json, now],
        )?;
        Ok(())
    }

    pub fn record_task_start(
        &self,
        id: &str,
        kind: &str,
        summary: &str,
        log_path: Option<&str>,
    ) -> Result<(), CoreError> {
        self.conn.execute(
            "INSERT INTO tasks (id, kind, status, summary, log_path, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                kind,
                TaskStatus::Running.as_str(),
                summary,
                log_path,
                Utc::now().to_rfc3339()
            ],
        )?;
        Ok(())
    }

    pub fn finish_task(
        &self,
        id: &str,
        status: TaskStatus,
        error_message: Option<&str>,
    ) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE tasks SET status = ?1, error_message = ?2, finished_at = ?3 WHERE id = ?4",
            params![status.as_str(), error_message, Utc::now().to_rfc3339(), id],
        )?;
        Ok(())
    }

    pub fn list_recent_tasks(&self, limit: usize) -> Result<Vec<TaskRecord>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, status, summary, log_path, error_message, started_at, finished_at
             FROM tasks
             ORDER BY started_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            let status_str: String = row.get(2)?;
            Ok(TaskRecord {
                id: row.get(0)?,
                kind: row.get(1)?,
                status: TaskStatus::parse(&status_str),
                summary: row.get(3)?,
                log_path: row.get(4)?,
                error_message: row.get(5)?,
                started_at: row.get(6)?,
                finished_at: row.get(7)?,
            })
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    }

    pub fn upsert_runtime(&self, row: &RuntimeDbRow) -> Result<(), CoreError> {
        self.conn.execute(
            "INSERT INTO runtimes (
                id, kind, version, source, install_path, sha256, verified_at,
                is_default, created_at, metadata_json, install_status, verification_status, arch
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
            ON CONFLICT(id) DO UPDATE SET
                install_path = excluded.install_path,
                sha256 = excluded.sha256,
                verified_at = excluded.verified_at,
                is_default = excluded.is_default,
                metadata_json = excluded.metadata_json,
                install_status = excluded.install_status,
                verification_status = excluded.verification_status,
                arch = excluded.arch",
            params![
                row.id,
                row.kind,
                row.version,
                row.source,
                row.install_path,
                row.sha256,
                row.verified_at,
                row.is_default as i64,
                row.created_at,
                row.metadata_json,
                row.install_status,
                row.verification_status,
                row.arch,
            ],
        )?;
        Ok(())
    }

    pub fn list_runtimes(&self) -> Result<Vec<RuntimeDbRow>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, version, source, install_path, sha256, verified_at,
                    is_default, created_at, metadata_json, install_status, verification_status, arch
             FROM runtimes
             ORDER BY kind ASC, version DESC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let is_default_int: i64 = row.get(7)?;
            Ok(RuntimeDbRow {
                id: row.get(0)?,
                kind: row.get(1)?,
                version: row.get(2)?,
                source: row.get(3)?,
                install_path: row.get(4)?,
                sha256: row.get(5)?,
                verified_at: row.get(6)?,
                is_default: is_default_int != 0,
                created_at: row.get(8)?,
                metadata_json: row.get(9)?,
                install_status: row.get(10)?,
                verification_status: row.get(11)?,
                arch: row.get(12)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_runtime(&self, id: &str) -> Result<Option<RuntimeDbRow>, CoreError> {
        self.conn
            .query_row(
                "SELECT id, kind, version, source, install_path, sha256, verified_at,
                        is_default, created_at, metadata_json, install_status, verification_status, arch
                 FROM runtimes WHERE id = ?1",
                params![id],
                |row| {
                    let is_default_int: i64 = row.get(7)?;
                    Ok(RuntimeDbRow {
                        id: row.get(0)?,
                        kind: row.get(1)?,
                        version: row.get(2)?,
                        source: row.get(3)?,
                        install_path: row.get(4)?,
                        sha256: row.get(5)?,
                        verified_at: row.get(6)?,
                        is_default: is_default_int != 0,
                        created_at: row.get(8)?,
                        metadata_json: row.get(9)?,
                        install_status: row.get(10)?,
                        verification_status: row.get(11)?,
                        arch: row.get(12)?,
                    })
                },
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn is_runtime_referenced(&self, id: &str) -> Result<bool, CoreError> {
        let count: i64 = self.conn.query_row(
            "SELECT
                (SELECT COUNT(*) FROM mysql_instances WHERE runtime_id = ?1) +
                (SELECT COUNT(*) FROM projects WHERE php_runtime_id = ?1) +
                (SELECT COUNT(*) FROM projects WHERE composer_runtime_id = ?1) +
                (SELECT COUNT(*) FROM virtual_hosts WHERE php_runtime_id = ?1)",
            params![id],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn delete_runtime(&self, id: &str) -> Result<(), CoreError> {
        self.conn
            .execute("DELETE FROM runtimes WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn upsert_mysql_instance(&self, row: &MysqlInstanceDbRow) -> Result<(), CoreError> {
        self.conn.execute(
            "INSERT INTO mysql_instances (
                id, runtime_id, data_dir, port, bind_address, pipe_name,
                credential_ref, initialized_at, last_clean_stop_at, last_pid, last_pid_start_time
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(id) DO UPDATE SET
                runtime_id = excluded.runtime_id,
                port = excluded.port,
                bind_address = excluded.bind_address,
                pipe_name = excluded.pipe_name,
                credential_ref = excluded.credential_ref,
                initialized_at = excluded.initialized_at,
                last_clean_stop_at = excluded.last_clean_stop_at,
                last_pid = excluded.last_pid,
                last_pid_start_time = excluded.last_pid_start_time",
            params![
                row.id,
                row.runtime_id,
                row.data_dir,
                row.port as i64,
                row.bind_address,
                row.pipe_name,
                row.credential_ref,
                row.initialized_at,
                row.last_clean_stop_at,
                row.last_pid.map(i64::from),
                row.last_pid_start_time,
            ],
        )?;
        Ok(())
    }

    pub fn get_mysql_instance(&self, id: &str) -> Result<Option<MysqlInstanceDbRow>, CoreError> {
        self.conn
            .query_row(
                "SELECT id, runtime_id, data_dir, port, bind_address, pipe_name,
                        credential_ref, initialized_at, last_clean_stop_at, last_pid, last_pid_start_time
                 FROM mysql_instances WHERE id = ?1",
                params![id],
                |row| {
                    let port: i64 = row.get(3)?;
                    let last_pid: Option<i64> = row.get(9)?;
                    Ok(MysqlInstanceDbRow {
                        id: row.get(0)?,
                        runtime_id: row.get(1)?,
                        data_dir: row.get(2)?,
                        port: port.clamp(0, u16::MAX as i64) as u16,
                        bind_address: row.get(4)?,
                        pipe_name: row.get(5)?,
                        credential_ref: row.get(6)?,
                        initialized_at: row.get(7)?,
                        last_clean_stop_at: row.get(8)?,
                        last_pid: last_pid.map(|p| p as u32),
                        last_pid_start_time: row.get(10)?,
                    })
                },
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn list_mysql_instances(&self) -> Result<Vec<MysqlInstanceDbRow>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, runtime_id, data_dir, port, bind_address, pipe_name,
                    credential_ref, initialized_at, last_clean_stop_at, last_pid, last_pid_start_time
             FROM mysql_instances ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let port: i64 = row.get(3)?;
            let last_pid: Option<i64> = row.get(9)?;
            Ok(MysqlInstanceDbRow {
                id: row.get(0)?,
                runtime_id: row.get(1)?,
                data_dir: row.get(2)?,
                port: port.clamp(0, u16::MAX as i64) as u16,
                bind_address: row.get(4)?,
                pipe_name: row.get(5)?,
                credential_ref: row.get(6)?,
                initialized_at: row.get(7)?,
                last_clean_stop_at: row.get(8)?,
                last_pid: last_pid.map(|p| p as u32),
                last_pid_start_time: row.get(10)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn insert_backup(&self, row: &BackupDbRow) -> Result<(), CoreError> {
        self.conn.execute(
            "INSERT INTO backups (id, kind, target_id, file_path, size_bytes, sha256, created_at, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                row.id,
                row.kind,
                row.target_id,
                row.file_path,
                row.size_bytes as i64,
                row.sha256,
                row.created_at,
                row.notes,
            ],
        )?;
        Ok(())
    }

    pub fn get_backup(&self, id: &str) -> Result<Option<BackupDbRow>, CoreError> {
        self.conn
            .query_row(
                "SELECT id, kind, target_id, file_path, size_bytes, sha256, created_at, notes
                 FROM backups WHERE id = ?1",
                params![id],
                |row| {
                    let size: i64 = row.get(4)?;
                    Ok(BackupDbRow {
                        id: row.get(0)?,
                        kind: row.get(1)?,
                        target_id: row.get(2)?,
                        file_path: row.get(3)?,
                        size_bytes: size.max(0) as u64,
                        sha256: row.get(5)?,
                        created_at: row.get(6)?,
                        notes: row.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn list_backups(&self, kind: &str, target_id: &str) -> Result<Vec<BackupDbRow>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, target_id, file_path, size_bytes, sha256, created_at, notes
             FROM backups WHERE kind = ?1 AND target_id = ?2 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![kind, target_id], |row| {
            let size: i64 = row.get(4)?;
            Ok(BackupDbRow {
                id: row.get(0)?,
                kind: row.get(1)?,
                target_id: row.get(2)?,
                file_path: row.get(3)?,
                size_bytes: size.max(0) as u64,
                sha256: row.get(5)?,
                created_at: row.get(6)?,
                notes: row.get(7)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn upsert_virtual_host(&self, row: &VirtualHostDbRow) -> Result<(), CoreError> {
        self.conn.execute(
            "INSERT INTO virtual_hosts (
                id, project_id, domain, document_root, php_runtime_id,
                enabled, config_path, hosts_synced
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(id) DO UPDATE SET
                project_id = excluded.project_id,
                domain = excluded.domain,
                document_root = excluded.document_root,
                php_runtime_id = excluded.php_runtime_id,
                enabled = excluded.enabled,
                config_path = excluded.config_path,
                hosts_synced = excluded.hosts_synced",
            params![
                row.id,
                row.project_id,
                row.domain,
                row.document_root,
                row.php_runtime_id,
                row.enabled as i64,
                row.config_path,
                row.hosts_synced as i64,
            ],
        )?;
        Ok(())
    }

    pub fn get_virtual_host(&self, id: &str) -> Result<Option<VirtualHostDbRow>, CoreError> {
        self.conn
            .query_row(
                "SELECT id, project_id, domain, document_root, php_runtime_id,
                        enabled, config_path, hosts_synced
                 FROM virtual_hosts WHERE id = ?1",
                params![id],
                |row| {
                    let enabled: i64 = row.get(5)?;
                    let hosts_synced: i64 = row.get(7)?;
                    Ok(VirtualHostDbRow {
                        id: row.get(0)?,
                        project_id: row.get(1)?,
                        domain: row.get(2)?,
                        document_root: row.get(3)?,
                        php_runtime_id: row.get(4)?,
                        enabled: enabled != 0,
                        config_path: row.get(6)?,
                        hosts_synced: hosts_synced != 0,
                    })
                },
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn list_virtual_hosts(&self) -> Result<Vec<VirtualHostDbRow>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, domain, document_root, php_runtime_id,
                    enabled, config_path, hosts_synced
             FROM virtual_hosts ORDER BY domain ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let enabled: i64 = row.get(5)?;
            let hosts_synced: i64 = row.get(7)?;
            Ok(VirtualHostDbRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                domain: row.get(2)?,
                document_root: row.get(3)?,
                php_runtime_id: row.get(4)?,
                enabled: enabled != 0,
                config_path: row.get(6)?,
                hosts_synced: hosts_synced != 0,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn delete_virtual_host(&self, id: &str) -> Result<(), CoreError> {
        self.conn
            .execute("DELETE FROM virtual_hosts WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn get_virtual_host_domain_meta(
        &self,
        id: &str,
    ) -> Result<Option<VirtualHostDomainMeta>, CoreError> {
        self.conn
            .query_row(
                "SELECT id, include_ipv6, desired_hosts_sync, last_hosts_hash, last_synced_at, last_error
                 FROM virtual_hosts WHERE id = ?1",
                params![id],
                |row| {
                    let ipv6: i64 = row.get(1)?;
                    let desired: i64 = row.get(2)?;
                    Ok(VirtualHostDomainMeta {
                        id: row.get(0)?,
                        include_ipv6: ipv6 != 0,
                        desired_hosts_sync: desired != 0,
                        last_hosts_hash: row.get(3)?,
                        last_synced_at: row.get(4)?,
                        last_error: row.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn set_virtual_host_ipv6(&self, id: &str, include_ipv6: bool) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE virtual_hosts SET include_ipv6 = ?2 WHERE id = ?1",
            params![id, include_ipv6 as i64],
        )?;
        Ok(())
    }

    pub fn update_virtual_host_hosts_sync(
        &self,
        id: &str,
        hosts_synced: bool,
        desired_hosts_sync: bool,
        last_hosts_hash: Option<&str>,
        last_error: Option<&str>,
    ) -> Result<(), CoreError> {
        let synced_at = hosts_synced.then(|| Utc::now().to_rfc3339());
        self.conn.execute(
            "UPDATE virtual_hosts
             SET hosts_synced = ?2,
                 desired_hosts_sync = ?3,
                 last_hosts_hash = COALESCE(?4, last_hosts_hash),
                 last_synced_at = COALESCE(?5, last_synced_at),
                 last_error = ?6
             WHERE id = ?1",
            params![
                id,
                hosts_synced as i64,
                desired_hosts_sync as i64,
                last_hosts_hash,
                synced_at,
                last_error,
            ],
        )?;
        Ok(())
    }

    pub fn upsert_service(&self, row: &ServiceDbRow) -> Result<(), CoreError> {
        self.conn.execute(
            "INSERT INTO services (
                name, desired_port, bind_address, auto_start, last_clean_stop_at,
                last_pid, last_pid_start_time, exe_path, runtime_id, config_path, data_dir
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(name) DO UPDATE SET
                desired_port = excluded.desired_port,
                bind_address = excluded.bind_address,
                auto_start = excluded.auto_start,
                last_clean_stop_at = excluded.last_clean_stop_at,
                last_pid = excluded.last_pid,
                last_pid_start_time = excluded.last_pid_start_time,
                exe_path = excluded.exe_path,
                runtime_id = excluded.runtime_id,
                config_path = excluded.config_path,
                data_dir = excluded.data_dir",
            params![
                row.name,
                row.desired_port as i64,
                row.bind_address,
                row.auto_start as i64,
                row.last_clean_stop_at,
                row.last_pid.map(i64::from),
                row.last_pid_start_time,
                row.exe_path,
                row.runtime_id,
                row.config_path,
                row.data_dir,
            ],
        )?;
        Ok(())
    }

    pub fn get_service(&self, name: &str) -> Result<Option<ServiceDbRow>, CoreError> {
        self.conn
            .query_row(
                "SELECT name, desired_port, bind_address, auto_start, last_clean_stop_at,
                        last_pid, last_pid_start_time, exe_path, runtime_id, config_path, data_dir
                 FROM services WHERE name = ?1",
                params![name],
                |row| {
                    let port: i64 = row.get(1)?;
                    let auto_start: i64 = row.get(3)?;
                    let last_pid: Option<i64> = row.get(5)?;
                    Ok(ServiceDbRow {
                        name: row.get(0)?,
                        desired_port: port.clamp(0, u16::MAX as i64) as u16,
                        bind_address: row.get(2)?,
                        auto_start: auto_start != 0,
                        last_clean_stop_at: row.get(4)?,
                        last_pid: last_pid.map(|p| p as u32),
                        last_pid_start_time: row.get(6)?,
                        exe_path: row.get(7)?,
                        runtime_id: row.get(8)?,
                        config_path: row.get(9)?,
                        data_dir: row.get(10)?,
                    })
                },
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn list_services(&self) -> Result<Vec<ServiceDbRow>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT name, desired_port, bind_address, auto_start, last_clean_stop_at,
                    last_pid, last_pid_start_time, exe_path, runtime_id, config_path, data_dir
             FROM services ORDER BY name ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let port: i64 = row.get(1)?;
            let auto_start: i64 = row.get(3)?;
            let last_pid: Option<i64> = row.get(5)?;
            Ok(ServiceDbRow {
                name: row.get(0)?,
                desired_port: port.clamp(0, u16::MAX as i64) as u16,
                bind_address: row.get(2)?,
                auto_start: auto_start != 0,
                last_clean_stop_at: row.get(4)?,
                last_pid: last_pid.map(|p| p as u32),
                last_pid_start_time: row.get(6)?,
                exe_path: row.get(7)?,
                runtime_id: row.get(8)?,
                config_path: row.get(9)?,
                data_dir: row.get(10)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn clear_service_process_identity(
        &self,
        name: &str,
        clean_stop: bool,
    ) -> Result<(), CoreError> {
        let stop_ts = clean_stop.then(|| Utc::now().to_rfc3339());
        self.conn.execute(
            "UPDATE services
             SET last_pid = NULL,
                 last_pid_start_time = NULL,
                 exe_path = NULL,
                 config_path = NULL,
                 data_dir = NULL,
                 last_clean_stop_at = COALESCE(?2, last_clean_stop_at)
             WHERE name = ?1",
            params![name, stop_ts],
        )?;
        Ok(())
    }

    pub fn update_mysql_process_identity(
        &self,
        instance_id: &str,
        pid: u32,
        creation_time_100ns: &str,
        exe_path: &str,
        config_path: &str,
    ) -> Result<(), CoreError> {
        let updated = self.conn.execute(
            "UPDATE mysql_instances
             SET last_pid = ?2,
                 last_pid_start_time = ?3,
                 exe_path = ?4,
                 config_path = ?5
             WHERE id = ?1",
            params![
                instance_id,
                i64::from(pid),
                creation_time_100ns,
                exe_path,
                config_path
            ],
        )?;
        if updated == 0 {
            return Err(CoreError::NotFound(format!(
                "MySQL instance '{instance_id}' not found when updating process identity."
            )));
        }
        Ok(())
    }

    /// Atomically persists a MySQL instance's process identity in `mysql_instances` and
    /// conditionally updates the legacy singleton `services["mysql"]` row within a single SQLite
    /// transaction (Phase 6 M1.2 / M1.1-R1).
    ///
    /// Never swallows DB read errors and rolls back completely if the instance row is missing or
    /// either SQL statement fails.
    #[allow(clippy::too_many_arguments)]
    pub fn persist_mysql_process_identity_tx<F>(
        &mut self,
        singleton_row: &ServiceDbRow,
        instance_id: &str,
        pid: u32,
        creation_time_100ns: &str,
        exe_path: &str,
        config_path: &str,
        should_update_singleton: F,
    ) -> Result<bool, CoreError>
    where
        F: FnOnce(Option<&ServiceDbRow>) -> bool,
    {
        let tx = self.conn.transaction()?;
        let existing_singleton = tx
            .query_row(
                "SELECT name, desired_port, bind_address, auto_start, last_clean_stop_at,
                        last_pid, last_pid_start_time, exe_path, runtime_id, config_path, data_dir
                 FROM services WHERE name = 'mysql'",
                [],
                |row| {
                    let port: i64 = row.get(1)?;
                    let auto_start: i64 = row.get(3)?;
                    let last_pid: Option<i64> = row.get(5)?;
                    Ok(ServiceDbRow {
                        name: row.get(0)?,
                        desired_port: port.clamp(0, u16::MAX as i64) as u16,
                        bind_address: row.get(2)?,
                        auto_start: auto_start != 0,
                        last_clean_stop_at: row.get(4)?,
                        last_pid: last_pid.map(|p| p as u32),
                        last_pid_start_time: row.get(6)?,
                        exe_path: row.get(7)?,
                        runtime_id: row.get(8)?,
                        config_path: row.get(9)?,
                        data_dir: row.get(10)?,
                    })
                },
            )
            .optional()?;

        let updated = tx.execute(
            "UPDATE mysql_instances
             SET last_pid = ?2,
                 last_pid_start_time = ?3,
                 exe_path = ?4,
                 config_path = ?5
             WHERE id = ?1",
            params![
                instance_id,
                i64::from(pid),
                creation_time_100ns,
                exe_path,
                config_path
            ],
        )?;
        if updated == 0 {
            return Err(CoreError::NotFound(format!(
                "MySQL instance '{instance_id}' not found when persisting process identity."
            )));
        }

        let update_singleton = should_update_singleton(existing_singleton.as_ref());
        if update_singleton {
            tx.execute(
                "INSERT INTO services (
                    name, desired_port, bind_address, auto_start, last_clean_stop_at,
                    last_pid, last_pid_start_time, exe_path, runtime_id, config_path, data_dir
                ) VALUES ('mysql', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                ON CONFLICT(name) DO UPDATE SET
                    desired_port = excluded.desired_port,
                    bind_address = excluded.bind_address,
                    auto_start = excluded.auto_start,
                    last_clean_stop_at = excluded.last_clean_stop_at,
                    last_pid = excluded.last_pid,
                    last_pid_start_time = excluded.last_pid_start_time,
                    exe_path = excluded.exe_path,
                    runtime_id = excluded.runtime_id,
                    config_path = excluded.config_path,
                    data_dir = excluded.data_dir",
                params![
                    singleton_row.desired_port as i64,
                    singleton_row.bind_address,
                    singleton_row.auto_start as i64,
                    singleton_row.last_clean_stop_at,
                    singleton_row.last_pid.map(i64::from),
                    singleton_row.last_pid_start_time,
                    singleton_row.exe_path,
                    singleton_row.runtime_id,
                    singleton_row.config_path,
                    singleton_row.data_dir,
                ],
            )?;
        }

        tx.commit()?;
        Ok(update_singleton)
    }

    /// Reads per-instance persisted MySQL process identity rows (`mysql_instances` where
    /// `last_pid IS NOT NULL`) without altering `services`'s `CHECK (name IN ('apache','mysql'))`
    /// constraint or requiring a schema migration (Phase 6 M1.1 / M1-R1 / M1-R3).
    pub fn list_mysql_process_identities(&self) -> Result<Vec<ServiceDbRow>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, port, bind_address, last_clean_stop_at, last_pid, last_pid_start_time,
                    exe_path, config_path, data_dir
             FROM mysql_instances
             WHERE last_pid IS NOT NULL
             ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let port: i64 = row.get(1)?;
                let pid: Option<i64> = row.get(4)?;
                Ok(ServiceDbRow {
                    name: format!("mysql:{id}"),
                    desired_port: port.clamp(0, i64::from(u16::MAX)) as u16,
                    bind_address: row.get(2)?,
                    auto_start: false,
                    last_clean_stop_at: row.get(3)?,
                    last_pid: pid.map(|p| p.max(0) as u32),
                    last_pid_start_time: row.get(5)?,
                    exe_path: row.get(6)?,
                    runtime_id: Some(id),
                    config_path: row.get(7)?,
                    data_dir: row.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn clear_mysql_process_identity(
        &self,
        instance_id: &str,
        clean_stop: bool,
    ) -> Result<(), CoreError> {
        let stop_ts = clean_stop.then(|| Utc::now().to_rfc3339());
        let updated = self.conn.execute(
            "UPDATE mysql_instances
             SET last_pid = NULL,
                 last_pid_start_time = NULL,
                 exe_path = NULL,
                 config_path = NULL,
                 last_clean_stop_at = COALESCE(?2, last_clean_stop_at)
             WHERE id = ?1",
            params![instance_id, stop_ts],
        )?;
        if updated == 0 {
            return Err(CoreError::NotFound(format!(
                "MySQL instance '{instance_id}' not found when clearing process identity."
            )));
        }
        Ok(())
    }

    /// Atomically clears a MySQL instance's process identity in `mysql_instances`, and clears the
    /// legacy singleton `services["mysql"]` row ONLY if its `runtime_id` matches `instance_id`
    /// (Phase 6 M1.2 / M1.1-R2). Never swallows read errors or leaves partial state.
    pub fn clear_mysql_process_identity_tx(
        &mut self,
        instance_id: &str,
        clean_stop: bool,
    ) -> Result<bool, CoreError> {
        let tx = self.conn.transaction()?;
        let legacy_runtime_id: Option<String> = tx
            .query_row(
                "SELECT runtime_id FROM services WHERE name = 'mysql'",
                [],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();

        let stop_ts = clean_stop.then(|| Utc::now().to_rfc3339());
        let updated = tx.execute(
            "UPDATE mysql_instances
             SET last_pid = NULL,
                 last_pid_start_time = NULL,
                 exe_path = NULL,
                 config_path = NULL,
                 last_clean_stop_at = COALESCE(?2, last_clean_stop_at)
             WHERE id = ?1",
            params![instance_id, stop_ts],
        )?;
        if updated == 0 {
            return Err(CoreError::NotFound(format!(
                "MySQL instance '{instance_id}' not found when clearing process identity."
            )));
        }

        let clear_singleton = legacy_runtime_id.as_deref() == Some(instance_id);
        if clear_singleton {
            tx.execute(
                "UPDATE services
                 SET last_pid = NULL,
                     last_pid_start_time = NULL,
                     exe_path = NULL,
                     config_path = NULL,
                     data_dir = NULL,
                     last_clean_stop_at = COALESCE(?1, last_clean_stop_at)
                 WHERE name = 'mysql'",
                params![stop_ts],
            )?;
        }

        tx.commit()?;
        Ok(clear_singleton)
    }

    /// Registers a new project in SQLite metadata without ever silently overwriting an existing
    /// record or allowing duplicate physical directories (case-insensitive on Windows).
    pub fn register_project(&mut self, row: &ProjectDbRow) -> Result<ProjectDbRow, CoreError> {
        let clean_id = validate_project_id_str(&row.id)?;
        let clean_name = row.name.trim();
        if clean_name.is_empty() || clean_name.len() > 120 {
            return Err(CoreError::Validation(
                "Project display name must be between 1 and 120 characters.".into(),
            ));
        }
        let clean_root = row.root_path.trim();
        if clean_root.is_empty() || !Path::new(clean_root).is_absolute() {
            return Err(CoreError::Validation(
                "Project root_path must be an absolute path.".into(),
            ));
        }
        let clean_type = row.project_type.trim();
        if clean_type.is_empty() || clean_type.len() > 32 {
            return Err(CoreError::Validation(
                "Project type must be 1–32 characters.".into(),
            ));
        }
        validate_credential_ref(row.db_credential_ref.as_deref())?;

        let canon_key = normalize_path_key(Path::new(clean_root));
        let now = Utc::now().to_rfc3339();
        let created_at = if row.created_at.trim().is_empty() {
            now.clone()
        } else {
            row.created_at.clone()
        };
        let updated_at = now;

        let tx = self.conn.transaction()?;
        let id_exists: Option<String> = tx
            .query_row(
                "SELECT id FROM projects WHERE id = ?1",
                params![&clean_id],
                |r| r.get(0),
            )
            .optional()?;
        if id_exists.is_some() {
            return Err(CoreError::Conflict(format!(
                "Project ID '{clean_id}' is already registered."
            )));
        }

        let path_exists: Option<String> = tx
            .query_row(
                "SELECT id FROM projects WHERE canonical_root_key = ?1",
                params![&canon_key],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(existing_id) = path_exists {
            return Err(CoreError::Conflict(format!(
                "Project directory '{clean_root}' is already registered under project '{existing_id}'."
            )));
        }

        tx.execute(
            "INSERT INTO projects (
                id, name, root_path, canonical_root_key, project_type, laravel_version,
                php_requirement, php_runtime_id, composer_runtime_id, domain, serve_mode,
                vhost_id, mysql_instance_id, db_name, db_user, db_credential_ref,
                health_status, last_health_check_at, last_error, created_at, updated_at
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6,
                ?7, ?8, ?9, ?10, ?11,
                ?12, ?13, ?14, ?15, ?16,
                ?17, ?18, ?19, ?20, ?21
            )",
            params![
                clean_id,
                clean_name,
                clean_root,
                canon_key,
                clean_type,
                row.laravel_version,
                row.php_requirement,
                row.php_runtime_id,
                row.composer_runtime_id,
                row.domain,
                row.serve_mode.as_str(),
                row.vhost_id,
                row.mysql_instance_id,
                row.db_name,
                row.db_user,
                row.db_credential_ref,
                row.health_status.as_str(),
                row.last_health_check_at,
                row.last_error,
                created_at,
                updated_at,
            ],
        )?;
        tx.commit()?;

        self.get_project(&clean_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project '{clean_id}'")))
    }

    pub fn get_project(&self, id: &str) -> Result<Option<ProjectDbRow>, CoreError> {
        let sql = format!("SELECT {PROJECT_SELECT_COLUMNS} FROM projects WHERE id = ?1");
        self.conn
            .query_row(&sql, params![id], map_project_row)
            .optional()
            .map_err(CoreError::from)
    }

    pub fn get_project_by_canonical_key(
        &self,
        root_path: &Path,
    ) -> Result<Option<ProjectDbRow>, CoreError> {
        let key = normalize_path_key(root_path);
        let sql =
            format!("SELECT {PROJECT_SELECT_COLUMNS} FROM projects WHERE canonical_root_key = ?1");
        self.conn
            .query_row(&sql, params![key], map_project_row)
            .optional()
            .map_err(CoreError::from)
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectDbRow>, CoreError> {
        let sql = format!(
            "SELECT {PROJECT_SELECT_COLUMNS} FROM projects ORDER BY LOWER(name) ASC, id ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], map_project_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Transactionally updates explicit metadata fields on a registered project.
    /// Never silently overwrites unrelated fields or allows colliding canonical root paths.
    pub fn update_project(
        &mut self,
        id: &str,
        update: &ProjectUpdate,
    ) -> Result<ProjectDbRow, CoreError> {
        let clean_id = validate_project_id_str(id)?;
        let tx = self.conn.transaction()?;
        let sql_get = format!("SELECT {PROJECT_SELECT_COLUMNS} FROM projects WHERE id = ?1");
        let existing = tx
            .query_row(&sql_get, params![&clean_id], map_project_row)
            .optional()?
            .ok_or_else(|| CoreError::NotFound(format!("Project '{clean_id}' not found.")))?;

        let next_name = match update.name {
            Some(ref n) => {
                let t = n.trim();
                if t.is_empty() || t.len() > 120 {
                    return Err(CoreError::Validation(
                        "Project display name must be between 1 and 120 characters.".into(),
                    ));
                }
                t.to_string()
            }
            None => existing.name,
        };

        let (next_root, next_key) = match update.root_path {
            Some(ref rp) => {
                let t = rp.trim();
                if t.is_empty() || !Path::new(t).is_absolute() {
                    return Err(CoreError::Validation(
                        "Project root_path must be an absolute path.".into(),
                    ));
                }
                let key = normalize_path_key(Path::new(t));
                let conflict: Option<String> = tx
                    .query_row(
                        "SELECT id FROM projects WHERE canonical_root_key = ?1 AND id <> ?2",
                        params![&key, &clean_id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(other) = conflict {
                    return Err(CoreError::Conflict(format!(
                        "Project directory '{t}' is already registered under project '{other}'."
                    )));
                }
                (t.to_string(), key)
            }
            None => (existing.root_path, existing.canonical_root_key),
        };

        let next_cred_ref = update
            .db_credential_ref
            .clone()
            .unwrap_or(existing.db_credential_ref);
        validate_credential_ref(next_cred_ref.as_deref())?;

        let next_laravel = update
            .laravel_version
            .clone()
            .unwrap_or(existing.laravel_version);
        let next_php_req = update
            .php_requirement
            .clone()
            .unwrap_or(existing.php_requirement);
        let next_php_rt = update
            .php_runtime_id
            .clone()
            .unwrap_or(existing.php_runtime_id);
        let next_comp_rt = update
            .composer_runtime_id
            .clone()
            .unwrap_or(existing.composer_runtime_id);
        let next_domain = update.domain.clone().unwrap_or(existing.domain);
        let next_serve = update.serve_mode.unwrap_or(existing.serve_mode);
        let next_vhost = update.vhost_id.clone().unwrap_or(existing.vhost_id);
        let next_mysql = update
            .mysql_instance_id
            .clone()
            .unwrap_or(existing.mysql_instance_id);
        let next_db_name = update.db_name.clone().unwrap_or(existing.db_name);
        let next_db_user = update.db_user.clone().unwrap_or(existing.db_user);
        let now = Utc::now().to_rfc3339();

        tx.execute(
            "UPDATE projects SET
                name = ?2,
                root_path = ?3,
                canonical_root_key = ?4,
                laravel_version = ?5,
                php_requirement = ?6,
                php_runtime_id = ?7,
                composer_runtime_id = ?8,
                domain = ?9,
                serve_mode = ?10,
                vhost_id = ?11,
                mysql_instance_id = ?12,
                db_name = ?13,
                db_user = ?14,
                db_credential_ref = ?15,
                updated_at = ?16
             WHERE id = ?1",
            params![
                clean_id,
                next_name,
                next_root,
                next_key,
                next_laravel,
                next_php_req,
                next_php_rt,
                next_comp_rt,
                next_domain,
                next_serve.as_str(),
                next_vhost,
                next_mysql,
                next_db_name,
                next_db_user,
                next_cred_ref,
                now,
            ],
        )?;
        tx.commit()?;

        self.get_project(&clean_id)?
            .ok_or_else(|| CoreError::NotFound(format!("Project '{clean_id}' not found.")))
    }

    pub fn update_project_health(
        &self,
        id: &str,
        status: ProjectHealthStatus,
        last_error: Option<&str>,
    ) -> Result<ProjectDbRow, CoreError> {
        let now = Utc::now().to_rfc3339();
        let changed = self.conn.execute(
            "UPDATE projects
             SET health_status = ?2,
                 last_health_check_at = ?3,
                 last_error = ?4,
                 updated_at = ?3
             WHERE id = ?1",
            params![id, status.as_str(), now, last_error],
        )?;
        if changed == 0 {
            return Err(CoreError::NotFound(format!("Project '{id}' not found.")));
        }
        self.get_project(id)?
            .ok_or_else(|| CoreError::NotFound(format!("Project '{id}' not found.")))
    }

    /// Removes ONLY the project metadata row from SQLite (never deletes project files or MySQL DBs).
    /// Linked `virtual_hosts.project_id` references are safely set to `NULL` by FK `ON DELETE SET NULL`.
    pub fn unregister_project(&mut self, id: &str) -> Result<Option<ProjectDbRow>, CoreError> {
        let tx = self.conn.transaction()?;
        let sql_get = format!("SELECT {PROJECT_SELECT_COLUMNS} FROM projects WHERE id = ?1");
        let existing = tx
            .query_row(&sql_get, params![id], map_project_row)
            .optional()?;
        if existing.is_some() {
            tx.execute("DELETE FROM projects WHERE id = ?1", params![id])?;
        }
        tx.commit()?;
        Ok(existing)
    }
}

/// Validates a regular, non-reparse, single-link filesystem entry without following symlinks.
///
/// Returns `Ok(false)` ONLY when `symlink_metadata` reports `NotFound`.
/// Returns `Err` for symlinks, dangling symlinks, junctions, directories, or hardlinks.
fn inspect_backup_target_no_reparse(path: &Path) -> Result<bool, CoreError> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(source) => {
            return Err(CoreError::Io {
                path: path.display().to_string(),
                source,
            });
        }
    };
    if metadata_is_reparse_point(&meta) {
        return Err(CoreError::PathBoundary(format!(
            "Refused symlink or reparse point at backup path: {}",
            path.display()
        )));
    }
    if !meta.is_file() {
        return Err(CoreError::Validation(format!(
            "Backup path is not a regular file: {}",
            path.display()
        )));
    }
    verify_regular_single_link_handle(path)?;
    Ok(true)
}

#[cfg(windows)]
fn verify_open_handle_regular_single_link(
    file: &std::fs::File,
    path: &Path,
) -> Result<(), CoreError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };

    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut info) };
    if ok == 0 {
        return Err(CoreError::Io {
            path: path.display().to_string(),
            source: std::io::Error::last_os_error(),
        });
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(CoreError::PathBoundary(format!(
            "Refused symlink or reparse point at backup path: {}",
            path.display()
        )));
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
        return Err(CoreError::Validation(format!(
            "Backup path is a directory, not a regular file: {}",
            path.display()
        )));
    }
    if info.nNumberOfLinks != 1 {
        return Err(CoreError::Validation(format!(
            "Refused hardlinked backup file (link count {}): {}",
            info.nNumberOfLinks,
            path.display()
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
fn verify_open_handle_regular_single_link(
    _file: &std::fs::File,
    _path: &Path,
) -> Result<(), CoreError> {
    Ok(())
}

#[cfg(windows)]
fn verify_regular_single_link_handle(path: &Path) -> Result<(), CoreError> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;

    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|source| CoreError::Io {
            path: path.display().to_string(),
            source,
        })?;
    verify_open_handle_regular_single_link(&file, path)
}

#[cfg(not(windows))]
fn verify_regular_single_link_handle(_path: &Path) -> Result<(), CoreError> {
    Ok(())
}

fn metadata_is_reparse_point(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Validates every existing segment in `dir`'s ancestor hierarchy for symlinks/junctions using
/// a single `symlink_metadata()` call per segment (never swallows non-`NotFound` errors — H8-2).
/// Returns `Ok(Some(meta))` when `dir` itself already exists, or `Ok(None)` when `NotFound`.
fn ensure_no_reparse_in_dir_hierarchy(dir: &Path) -> Result<Option<std::fs::Metadata>, CoreError> {
    let mut leaf_meta: Option<std::fs::Metadata> = None;
    for (idx, ancestor) in dir.ancestors().enumerate() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        match std::fs::symlink_metadata(ancestor) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(CoreError::Io {
                    path: ancestor.display().to_string(),
                    source,
                });
            }
            Ok(meta) => {
                if metadata_is_reparse_point(&meta) {
                    return Err(CoreError::PathBoundary(format!(
                        "Refused symlink or reparse point in backup directory hierarchy: {}",
                        ancestor.display()
                    )));
                }
                if !meta.is_dir() {
                    return Err(CoreError::Validation(format!(
                        "Backup directory ancestor is not a directory: {}",
                        ancestor.display()
                    )));
                }
                if idx == 0 {
                    leaf_meta = Some(meta);
                }
            }
        }
    }
    Ok(leaf_meta)
}

fn ensure_backup_parent_safe(dest: &Path) -> Result<PathBuf, CoreError> {
    let parent = match dest.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    // Resolve relative paths against CWD solely so CWD and all ancestors above CWD are validated (S2-H8-DIR).
    let resolved_parent = if parent.is_absolute() {
        parent.clone()
    } else {
        let cwd = std::env::current_dir().map_err(|source| CoreError::Io {
            path: ".".into(),
            source,
        })?;
        cwd.join(&parent)
    };

    let leaf_meta = ensure_no_reparse_in_dir_hierarchy(&resolved_parent)?;
    if leaf_meta.is_none() {
        std::fs::create_dir_all(&parent).map_err(|source| CoreError::Io {
            path: parent.display().to_string(),
            source,
        })?;
        // Re-walk the full ancestor hierarchy after creation to narrow concurrent swap races (S2-H8-DIR).
        let post_meta = ensure_no_reparse_in_dir_hierarchy(&resolved_parent)?;
        if post_meta.is_none() {
            return Err(CoreError::Io {
                path: parent.display().to_string(),
                source: std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "Backup parent directory disappeared immediately after creation.",
                ),
            });
        }
    }
    Ok(parent)
}

fn is_sqlite_preexisting_target_error(err: &CoreError) -> bool {
    if matches!(
        err,
        CoreError::Database(rusqlite::Error::SqliteFailure(ffi, _))
            if ffi.code == rusqlite::ffi::ErrorCode::NotADatabase
    ) {
        return true;
    }
    let msg = err.to_string().to_ascii_lowercase();
    msg.contains("output file already exists")
}

/// Atomically creates a unique same-volume staging directory (`CreateDirectoryW` fails with
/// `AlreadyExists` if any entry exists at that path — eliminating sibling filename races) and
/// returns `(stage_dir, tmp_file_path)`.
fn allocate_unique_backup_tmp(parent: &Path, dest: &Path) -> Result<(PathBuf, PathBuf), CoreError> {
    let fname = dest
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| {
            CoreError::Validation("Backup destination must include a file name.".into())
        })?;
    let pid = std::process::id();
    for _ in 0..16 {
        let nanos = Utc::now().timestamp_nanos_opt().unwrap_or_default();
        let seq = BACKUP_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let stage_dir = parent.join(format!(".{fname}.{pid}.{nanos}.{seq}.staging"));
        match std::fs::create_dir(&stage_dir) {
            Ok(()) => return Ok((stage_dir.clone(), stage_dir.join(format!("{fname}.tmp")))),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(CoreError::Io {
                    path: stage_dir.display().to_string(),
                    source,
                });
            }
        }
    }
    Err(CoreError::Conflict(format!(
        "Could not allocate a unique staging directory for backup {}.",
        dest.display()
    )))
}

#[cfg(windows)]
fn cleanup_backup_tmp_safely(tmp_path: &Path) -> Result<(), String> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_DISPOSITION_INFO, FILE_READ_ATTRIBUTES, FileDispositionInfo,
        SetFileInformationByHandle,
    };

    // Open exclusively with `FILE_FLAG_OPEN_REPARSE_POINT`, verify the exact handle is a
    // single-link non-reparse regular file, and mark THAT handle for deletion without closing
    // before unlink (eliminates post-validation path-swap TOCTOU — S2-H8-TOCTOU).
    let file = match std::fs::OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(tmp_path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("could not open staging file for cleanup: {e}")),
    };
    verify_open_handle_regular_single_link(&file, tmp_path)
        .map_err(|e| format!("refused to remove staging entry: {e}"))?;

    let disp = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle() as _,
            FileDispositionInfo,
            &disp as *const FILE_DISPOSITION_INFO as *const core::ffi::c_void,
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(format!(
            "could not mark staging file for deletion: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn cleanup_backup_tmp_safely(tmp_path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(tmp_path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("could not inspect staging file: {e}")),
        Ok(meta) => {
            if metadata_is_reparse_point(&meta) || !meta.is_file() {
                return Err("refused to remove unexpected non-regular staging entry".into());
            }
            verify_regular_single_link_handle(tmp_path)
                .map_err(|e| format!("refused to remove staging entry: {e}"))?;
            std::fs::remove_file(tmp_path)
                .map_err(|e| format!("could not remove staging file: {e}"))
        }
    }
}

fn attach_cleanup_error(orig: CoreError, tmp_path: &Path) -> CoreError {
    match cleanup_backup_tmp_safely(tmp_path) {
        Ok(()) => orig,
        Err(cleanup_msg) => {
            let suffix = format!(
                " (staging cleanup warning for {}: {cleanup_msg})",
                tmp_path.display()
            );
            // Preserve the original CoreError variant AND never drop cleanup warnings (S2-H8-DBWARN).
            match orig {
                CoreError::Io { path, source } => CoreError::Io {
                    path,
                    source: std::io::Error::new(source.kind(), format!("{source}{suffix}")),
                },
                CoreError::Database(db_err) => match db_err {
                    rusqlite::Error::SqliteFailure(ffi_err, msg) => {
                        CoreError::Database(rusqlite::Error::SqliteFailure(
                            ffi_err,
                            Some(format!("{}{suffix}", msg.unwrap_or_default())),
                        ))
                    }
                    other => CoreError::Database(rusqlite::Error::SqliteFailure(
                        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR),
                        Some(format!("{other}{suffix}")),
                    )),
                },
                CoreError::Serialization(err) => CoreError::Io {
                    path: tmp_path.display().to_string(),
                    source: std::io::Error::other(format!("{err}{suffix}")),
                },
                CoreError::PathBoundary(msg) => CoreError::PathBoundary(format!("{msg}{suffix}")),
                CoreError::Validation(msg) => CoreError::Validation(format!("{msg}{suffix}")),
                CoreError::Conflict(msg) => CoreError::Conflict(format!("{msg}{suffix}")),
                CoreError::NotFound(msg) => CoreError::NotFound(format!("{msg}{suffix}")),
            }
        }
    }
}

fn validate_sqlite_backup_file(tmp_path: &Path) -> Result<(), CoreError> {
    let exists = inspect_backup_target_no_reparse(tmp_path)?;
    if !exists {
        return Err(CoreError::Io {
            path: tmp_path.display().to_string(),
            source: std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "Staged SQLite backup file is missing.",
            ),
        });
    }
    let size = std::fs::symlink_metadata(tmp_path)
        .map_err(|source| CoreError::Io {
            path: tmp_path.display().to_string(),
            source,
        })?
        .len();
    if size == 0 {
        return Err(CoreError::Validation(
            "Staged SQLite backup file is empty.".into(),
        ));
    }

    // Open read-only to verify structural integrity and readability before publication.
    {
        let conn = Connection::open_with_flags(
            tmp_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let mut stmt = conn.prepare("PRAGMA integrity_check;")?;
        let results: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        if results.len() != 1 || !results[0].eq_ignore_ascii_case("ok") {
            return Err(CoreError::Validation(
                "Staged SQLite backup failed PRAGMA integrity_check.".into(),
            ));
        }
        let table_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table';",
            [],
            |r| r.get(0),
        )?;
        if table_count == 0 {
            return Err(CoreError::Validation(
                "Staged SQLite backup contains no tables.".into(),
            ));
        }
    }

    // Flush staged backup bytes durably before atomic publication, re-verifying the exact handle (H8-3).
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = opts.open(tmp_path).map_err(|source| CoreError::Io {
        path: tmp_path.display().to_string(),
        source,
    })?;
    verify_open_handle_regular_single_link(&file, tmp_path)?;
    file.sync_all().map_err(|source| CoreError::Io {
        path: tmp_path.display().to_string(),
        source,
    })?;
    Ok(())
}

#[cfg(windows)]
fn move_backup_file_windows(
    src: &Path,
    dst: &Path,
    replace_existing: bool,
) -> Result<(), CoreError> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    let w_src: Vec<u16> = OsStr::new(src)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let w_dst: Vec<u16> = OsStr::new(dst)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let flags = if replace_existing {
        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH
    } else {
        MOVEFILE_WRITE_THROUGH
    };

    let ok = unsafe { MoveFileExW(w_src.as_ptr(), w_dst.as_ptr(), flags) };
    if ok != 0 {
        return Ok(());
    }
    Err(CoreError::Io {
        path: dst.display().to_string(),
        source: std::io::Error::last_os_error(),
    })
}

fn publish_sqlite_backup_atomic(
    tmp_path: &Path,
    dest: &Path,
    existed_initially: bool,
) -> Result<(), CoreError> {
    // Re-validate destination immediately prior to publication to narrow swap races.
    let exists_now = inspect_backup_target_no_reparse(dest)?;
    let replace = existed_initially && exists_now;
    #[cfg(windows)]
    {
        move_backup_file_windows(tmp_path, dest, replace)
    }
    #[cfg(not(windows))]
    {
        let _ = replace;
        if exists_now && !existed_initially {
            return Err(CoreError::Conflict(format!(
                "Backup destination appeared concurrently: {}",
                dest.display()
            )));
        }
        std::fs::rename(tmp_path, dest).map_err(|source| CoreError::Io {
            path: dest.display().to_string(),
            source,
        })
    }
}

fn backup_to_with_hooks<CreateFn, ValidateFn, PublishFn>(
    dest: &Path,
    create_staged: CreateFn,
    validate_staged: ValidateFn,
    publish_staged: PublishFn,
) -> Result<(), CoreError>
where
    CreateFn: FnOnce(&Path) -> Result<(), CoreError>,
    ValidateFn: FnOnce(&Path) -> Result<(), CoreError>,
    PublishFn: FnOnce(&Path, &Path, bool) -> Result<(), CoreError>,
{
    let parent = ensure_backup_parent_safe(dest)?;
    let existed_initially = inspect_backup_target_no_reparse(dest)?;
    let (stage_dir, tmp_path) = allocate_unique_backup_tmp(&parent, dest)?;

    if let Err(err) = create_staged(&tmp_path) {
        // H8-1 / S2-H8-TOCTOU: Real SQLite `VACUUM INTO` fails with `"output file already exists"`
        // on a pre-existing SQLite DB and `SQLITE_NOTADB` (`"file is not a database"`) on a
        // pre-existing non-SQLite file. Never delete an entry we did not create.
        if is_sqlite_preexisting_target_error(&err) {
            // `remove_dir` only succeeds if empty, so any pre-existing file inside is preserved.
            let _ = std::fs::remove_dir(&stage_dir);
            return Err(err);
        }
        let wrapped = attach_cleanup_error(err, &tmp_path);
        let _ = std::fs::remove_dir(&stage_dir);
        return Err(wrapped);
    }
    if let Err(err) = validate_staged(&tmp_path) {
        let wrapped = attach_cleanup_error(err, &tmp_path);
        let _ = std::fs::remove_dir(&stage_dir);
        return Err(wrapped);
    }
    if let Err(err) = publish_staged(&tmp_path, dest, existed_initially) {
        let wrapped = attach_cleanup_error(err, &tmp_path);
        let _ = std::fs::remove_dir(&stage_dir);
        return Err(wrapped);
    }
    let _ = std::fs::remove_dir(&stage_dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_tmp_files(dir: &Path) -> usize {
        std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .count()
    }

    fn read_task_ids(sqlite_path: &Path) -> Vec<String> {
        let conn =
            Connection::open_with_flags(sqlite_path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let mut stmt = conn
            .prepare("SELECT id FROM tasks ORDER BY id ASC")
            .unwrap();
        stmt.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    #[test]
    fn s2_h8_dbwarn_preserves_cleanup_warning_on_database_and_serialization_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let dir_as_tmp = tmp.path().join("not_a_file_tmp");
        std::fs::create_dir_all(&dir_as_tmp).unwrap();

        // 1. CoreError::Database(SqliteFailure) preserves variant, FFI code, AND cleanup warning.
        let ffi_err = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL);
        let db_orig = CoreError::Database(rusqlite::Error::SqliteFailure(
            ffi_err,
            Some("disk full during VACUUM INTO".into()),
        ));
        let wrapped_db = attach_cleanup_error(db_orig, &dir_as_tmp);
        match wrapped_db {
            CoreError::Database(rusqlite::Error::SqliteFailure(code, Some(msg))) => {
                assert_eq!(code.code, rusqlite::ffi::ErrorCode::DiskFull);
                assert!(msg.contains("disk full during VACUUM INTO"));
                assert!(msg.contains("staging cleanup warning"));
            }
            other => panic!("unexpected error variant: {other:?}"),
        }

        // 2. Non-SqliteFailure CoreError::Database still preserves cleanup warning.
        let db_other = CoreError::Database(rusqlite::Error::QueryReturnedNoRows);
        let wrapped_other = attach_cleanup_error(db_other, &dir_as_tmp);
        assert!(
            wrapped_other
                .to_string()
                .contains("staging cleanup warning")
        );

        // 3. CoreError::Serialization preserves cleanup warning instead of silently dropping it.
        let ser_err = serde_json::from_str::<serde_json::Value>("{").unwrap_err();
        let wrapped_ser = attach_cleanup_error(CoreError::Serialization(ser_err), &dir_as_tmp);
        assert!(wrapped_ser.to_string().contains("staging cleanup warning"));
    }

    #[test]
    fn s2_h8_toctou_real_sqlite_vacuum_collision_preserves_existing_file_and_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("metadata.sqlite");
        let bak_path = tmp.path().join("metadata.sqlite.v4.bak");
        let db = MetadataDb::open(&db_path).unwrap();
        db.record_task_start("t1", "doctor", "initial", None)
            .unwrap();
        db.backup_to(&bak_path).unwrap();

        // 1. Pre-create a non-SQLite regular file at `staged` and execute REAL SQLite `VACUUM INTO`.
        let mut collided = None;
        let err = backup_to_with_hooks(
            &bak_path,
            |staged| {
                std::fs::write(staged, b"UNRELATED_PREEXISTING_FILE").unwrap();
                collided = Some(staged.to_path_buf());
                let escaped = staged.to_string_lossy().replace('\'', "''");
                db.conn
                    .execute_batch(&format!("VACUUM INTO '{escaped}';"))
                    .map_err(CoreError::from)
            },
            validate_sqlite_backup_file,
            publish_sqlite_backup_atomic,
        );
        assert!(
            err.is_err(),
            "real SQLite VACUUM INTO must refuse collision"
        );
        let err_ref = err.unwrap_err();
        let p = collided.unwrap();
        assert_eq!(
            std::fs::read(&p)
                .unwrap_or_else(|e| panic!("file vanished after err={err_ref:?}: {e}")),
            b"UNRELATED_PREEXISTING_FILE",
            "real SQLite collision must leave unrelated file untouched (err={err_ref:?})"
        );
        assert_eq!(read_task_ids(&bak_path), vec!["t1"]);
        std::fs::remove_file(&p).unwrap();
        let _ = std::fs::remove_dir(p.parent().unwrap());

        // 2. Pre-create a valid SQLite file at `staged` and execute REAL SQLite `VACUUM INTO`.
        let mut collided_db = None;
        let err2 = backup_to_with_hooks(
            &bak_path,
            |staged| {
                std::fs::copy(&bak_path, staged).unwrap();
                collided_db = Some(staged.to_path_buf());
                let escaped = staged.to_string_lossy().replace('\'', "''");
                db.conn
                    .execute_batch(&format!("VACUUM INTO '{escaped}';"))
                    .map_err(CoreError::from)
            },
            validate_sqlite_backup_file,
            publish_sqlite_backup_atomic,
        );
        assert!(
            err2.is_err(),
            "real SQLite VACUUM INTO must refuse existing DB"
        );
        let p2 = collided_db.unwrap();
        assert_eq!(read_task_ids(&p2), vec!["t1"]);
        assert_eq!(read_task_ids(&bak_path), vec!["t1"]);
        std::fs::remove_file(&p2).unwrap();
        let _ = std::fs::remove_dir(p2.parent().unwrap());

        // 3. Verify handle-based cleanup deletes an owned single-link regular file cleanly.
        let owned = tmp.path().join("owned_stage.tmp");
        std::fs::write(&owned, b"staged").unwrap();
        cleanup_backup_tmp_safely(&owned).unwrap();
        assert!(!owned.exists());
    }

    #[test]
    fn s2_h8_dir_validates_relative_path_and_nested_creation() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("metadata.sqlite");
        let db = MetadataDb::open(&db_path).unwrap();
        db.record_task_start("t1", "doctor", "nested", None)
            .unwrap();

        // 1. Relative path resolves CWD and ancestors without error (no file created).
        let rel_parent = ensure_backup_parent_safe(Path::new("metadata.bak")).unwrap();
        assert_eq!(rel_parent, Path::new("."));

        // 2. Nested missing directories are created and re-validated cleanly.
        let nested_dest = tmp.path().join("lvl1").join("lvl2").join("metadata.bak");
        db.backup_to(&nested_dest).unwrap();
        assert_eq!(read_task_ids(&nested_dest), vec!["t1"]);
        assert_eq!(count_tmp_files(nested_dest.parent().unwrap()), 0);

        // 3. Relative path whose parent is an existing regular file fails validation.
        let err = ensure_backup_parent_safe(Path::new("Cargo.toml/metadata.bak"));
        assert!(matches!(err, Err(CoreError::Validation(_))));
    }

    #[test]
    fn h8_1_collision_does_not_delete_preexisting_file_and_hardlink_cleanup_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let bak_path = tmp.path().join("metadata.sqlite.v4.bak");

        // 1. Simulated racing file created before VACUUM INTO fails with "output file already exists".
        let mut collided_path = None;
        let err = backup_to_with_hooks(
            &bak_path,
            |staged| {
                std::fs::write(staged, b"PREEXISTING_UNRELATED_FILE").unwrap();
                collided_path = Some(staged.to_path_buf());
                Err(CoreError::Validation("output file already exists".into()))
            },
            validate_sqlite_backup_file,
            publish_sqlite_backup_atomic,
        );
        assert!(err.is_err());
        let p = collided_path.unwrap();
        assert_eq!(
            std::fs::read(&p).unwrap(),
            b"PREEXISTING_UNRELATED_FILE",
            "must NOT delete unrelated pre-existing file on already-exists failure"
        );
        std::fs::remove_file(&p).unwrap();

        // 2. Hardlinked staging entry is refused by cleanup without unlinking the target.
        let victim = tmp.path().join("victim.dat");
        std::fs::write(&victim, b"KEEP_ME").unwrap();
        let hardlink_tmp = tmp.path().join("fake.tmp");
        std::fs::hard_link(&victim, &hardlink_tmp).unwrap();
        let cleanup_res = cleanup_backup_tmp_safely(&hardlink_tmp);
        assert!(
            cleanup_res.is_err(),
            "hardlinked staging entry must not be unlinked"
        );
        assert_eq!(std::fs::read(&victim).unwrap(), b"KEEP_ME");
        std::fs::remove_file(&hardlink_tmp).unwrap();
    }

    #[test]
    fn h8_3_rejects_empty_and_zero_table_sqlite_and_preserves_error_variant() {
        let tmp = tempfile::tempdir().unwrap();
        let empty_file = tmp.path().join("empty.sqlite");
        std::fs::write(&empty_file, b"").unwrap();
        assert!(matches!(
            validate_sqlite_backup_file(&empty_file),
            Err(CoreError::Validation(_))
        ));

        let zero_table = tmp.path().join("zero_tables.sqlite");
        {
            let conn = Connection::open(&zero_table).unwrap();
            conn.execute_batch("PRAGMA user_version = 1;").unwrap();
        }
        assert!(matches!(
            validate_sqlite_backup_file(&zero_table),
            Err(CoreError::Validation(_))
        ));

        // attach_cleanup_error preserves original CoreError::Io variant & kind.
        let dir_as_tmp = tmp.path().join("not_a_file_tmp");
        std::fs::create_dir_all(&dir_as_tmp).unwrap();
        let orig = CoreError::Io {
            path: "dest".into(),
            source: std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"),
        };
        let wrapped = attach_cleanup_error(orig, &dir_as_tmp);
        assert!(matches!(
            wrapped,
            CoreError::Io { ref source, .. } if source.kind() == std::io::ErrorKind::PermissionDenied
        ));
    }

    #[cfg(windows)]
    #[test]
    fn h8_2_refuses_ancestor_junction_and_junction_at_dest() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("metadata.sqlite");
        let db = MetadataDb::open(&db_path).unwrap();
        db.record_task_start("t1", "doctor", "win", None).unwrap();

        // 1. Ancestor junction above a nested parent directory.
        let real_root = tmp.path().join("real_root");
        std::fs::create_dir_all(&real_root).unwrap();
        let junc_root = tmp.path().join("junc_root");
        let st1 = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junc_root.to_string_lossy(),
                &real_root.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(st1.success());
        let nested_dest = junc_root.join("nested").join("metadata.bak");
        assert!(
            matches!(db.backup_to(&nested_dest), Err(CoreError::PathBoundary(_))),
            "junction in ancestor directory must be refused"
        );
        assert_eq!(std::fs::read_dir(&real_root).unwrap().count(), 0);

        // 2. Junction created directly AT `dest`.
        let junc_dest = tmp.path().join("dest_is_junction");
        let st2 = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junc_dest.to_string_lossy(),
                &real_root.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(st2.success());
        assert!(
            matches!(db.backup_to(&junc_dest), Err(CoreError::PathBoundary(_))),
            "junction directly at dest must be refused"
        );

        // 3. Regular directory directly AT `dest`.
        let dir_dest = tmp.path().join("dest_is_dir");
        std::fs::create_dir_all(&dir_dest).unwrap();
        assert!(db.backup_to(&dir_dest).is_err());

        // 4. File placed where parent directory should be.
        let file_parent = tmp.path().join("file_not_dir");
        std::fs::write(&file_parent, b"not a dir").unwrap();
        assert!(db.backup_to(&file_parent.join("metadata.bak")).is_err());
    }

    #[test]
    fn high8_backup_creates_replaces_and_leaves_no_tmp_files() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("metadata.sqlite");
        let bak_path = tmp.path().join("metadata.sqlite.v4.bak");

        let db = MetadataDb::open(&db_path).unwrap();
        db.record_task_start("t1", "doctor", "first", None).unwrap();
        db.backup_to(&bak_path).unwrap();
        assert_eq!(read_task_ids(&bak_path), vec!["t1"]);
        assert_eq!(count_tmp_files(tmp.path()), 0);

        db.record_task_start("t2", "doctor", "second", None)
            .unwrap();
        db.backup_to(&bak_path).unwrap();
        assert_eq!(read_task_ids(&bak_path), vec!["t1", "t2"]);
        assert_eq!(count_tmp_files(tmp.path()), 0);
    }

    #[test]
    fn high8_backup_preserves_existing_on_create_validation_and_publish_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("metadata.sqlite");
        let bak_path = tmp.path().join("metadata.sqlite.v4.bak");

        let db = MetadataDb::open(&db_path).unwrap();
        db.record_task_start("t1", "doctor", "initial", None)
            .unwrap();
        db.backup_to(&bak_path).unwrap();

        // 1. Simulated VACUUM INTO / disk-full write failure after partial staging write.
        let err_create = backup_to_with_hooks(
            &bak_path,
            |staged| {
                std::fs::write(staged, b"partial").unwrap();
                Err(CoreError::Io {
                    path: staged.display().to_string(),
                    source: std::io::Error::other("simulated disk full"),
                })
            },
            validate_sqlite_backup_file,
            publish_sqlite_backup_atomic,
        );
        assert!(err_create.is_err());
        assert_eq!(read_task_ids(&bak_path), vec!["t1"]);
        assert_eq!(count_tmp_files(tmp.path()), 0);

        // 2. Corrupt staged backup rejected by PRAGMA integrity_check before publication.
        let err_invalid = backup_to_with_hooks(
            &bak_path,
            |staged| {
                std::fs::write(staged, b"not a valid sqlite database payload").unwrap();
                Ok(())
            },
            validate_sqlite_backup_file,
            publish_sqlite_backup_atomic,
        );
        assert!(err_invalid.is_err());
        assert_eq!(read_task_ids(&bak_path), vec!["t1"]);
        assert_eq!(count_tmp_files(tmp.path()), 0);

        // 3. Simulated publication permission-denied error.
        let err_publish = backup_to_with_hooks(
            &bak_path,
            |staged| {
                let escaped = staged.to_string_lossy().replace('\'', "''");
                db.conn
                    .execute_batch(&format!("VACUUM INTO '{escaped}';"))
                    .map_err(CoreError::from)
            },
            validate_sqlite_backup_file,
            |_, dst, _| {
                Err(CoreError::Io {
                    path: dst.display().to_string(),
                    source: std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "simulated publish denial",
                    ),
                })
            },
        );
        assert!(err_publish.is_err());
        assert_eq!(read_task_ids(&bak_path), vec!["t1"]);
        assert_eq!(count_tmp_files(tmp.path()), 0);
    }

    #[test]
    fn high8_backup_refuses_concurrent_new_file_without_clobber() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("metadata.sqlite");
        let bak_path = tmp.path().join("metadata.sqlite.v4.bak");

        let db = MetadataDb::open(&db_path).unwrap();
        db.record_task_start("t1", "doctor", "first", None).unwrap();

        // Simulate an unrelated file appearing at `bak_path` while staging is in progress.
        let err = backup_to_with_hooks(
            &bak_path,
            |staged| {
                let escaped = staged.to_string_lossy().replace('\'', "''");
                db.conn
                    .execute_batch(&format!("VACUUM INTO '{escaped}';"))
                    .map_err(CoreError::from)?;
                std::fs::write(&bak_path, b"UNRELATED_EXISTING_CONTENT").unwrap();
                Ok(())
            },
            validate_sqlite_backup_file,
            publish_sqlite_backup_atomic,
        );
        assert!(err.is_err());
        assert_eq!(
            std::fs::read(&bak_path).unwrap(),
            b"UNRELATED_EXISTING_CONTENT"
        );
        assert_eq!(count_tmp_files(tmp.path()), 0);
    }

    #[test]
    fn high8_concurrent_backups_use_unique_tmp_and_stay_valid() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("metadata.sqlite");
        let bak_path = tmp.path().join("metadata.sqlite.v4.bak");

        let db = MetadataDb::open(&db_path).unwrap();
        db.record_task_start("t1", "doctor", "shared", None)
            .unwrap();
        drop(db);

        let mut handles = Vec::new();
        for _ in 0..2 {
            let db_p = db_path.clone();
            let bak_p = bak_path.clone();
            handles.push(std::thread::spawn(move || {
                let conn_db = MetadataDb::open(&db_p).unwrap();
                conn_db.backup_to(&bak_p)
            }));
        }
        let mut succeeded = 0;
        for h in handles {
            if h.join().unwrap().is_ok() {
                succeeded += 1;
            }
        }
        assert!(
            succeeded >= 1,
            "at least one concurrent backup must succeed"
        );
        assert_eq!(read_task_ids(&bak_path), vec!["t1"]);
        assert_eq!(count_tmp_files(tmp.path()), 0);
    }

    #[cfg(windows)]
    #[test]
    fn high8_windows_preserves_readonly_locked_and_refuses_junction_and_hardlink() {
        use std::os::windows::fs::OpenOptionsExt;

        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("metadata.sqlite");
        let bak_path = tmp.path().join("metadata.sqlite.v4.bak");

        let db = MetadataDb::open(&db_path).unwrap();
        db.record_task_start("t1", "doctor", "win", None).unwrap();
        db.backup_to(&bak_path).unwrap();

        // 1. Read-only existing backup preserved on failed replacement.
        let mut perms = std::fs::metadata(&bak_path).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&bak_path, perms.clone()).unwrap();
        let ro_res = db.backup_to(&bak_path);
        assert!(ro_res.is_err(), "readonly target must refuse overwrite");
        assert_eq!(read_task_ids(&bak_path), vec!["t1"]);
        assert_eq!(count_tmp_files(tmp.path()), 0);
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        std::fs::set_permissions(&bak_path, perms).unwrap();

        // 2. Exclusively locked existing backup preserved on sharing violation.
        let lock_file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&bak_path)
            .unwrap();
        let lock_res = db.backup_to(&bak_path);
        assert!(lock_res.is_err(), "locked target must fail cleanly");
        drop(lock_file);
        assert_eq!(read_task_ids(&bak_path), vec!["t1"]);
        assert_eq!(count_tmp_files(tmp.path()), 0);

        // 3. Hardlinked target refused without altering either link.
        let hardlink_path = tmp.path().join("metadata.hardlink.bak");
        std::fs::hard_link(&bak_path, &hardlink_path).unwrap();
        let hl_res = db.backup_to(&hardlink_path);
        assert!(hl_res.is_err(), "hardlink target must be refused");
        assert_eq!(read_task_ids(&bak_path), vec!["t1"]);
        assert_eq!(count_tmp_files(tmp.path()), 0);
        std::fs::remove_file(&hardlink_path).unwrap();

        // 4. Real NTFS junction parent directory refused.
        let real_dir = tmp.path().join("real_backup_dir");
        std::fs::create_dir_all(&real_dir).unwrap();
        let junc_dir = tmp.path().join("junction_backup_dir");
        let status = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junc_dir.to_string_lossy(),
                &real_dir.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J should succeed");
        let junc_res = db.backup_to(&junc_dir.join("metadata.bak"));
        assert!(junc_res.is_err(), "junction backup dir must be refused");
        assert_eq!(std::fs::read_dir(&real_dir).unwrap().count(), 0);
    }

    #[test]
    fn initializes_schema_and_persists_settings() {
        let db = MetadataDb::open_in_memory().unwrap();
        assert_eq!(db.schema_version().unwrap(), LATEST_SCHEMA_VERSION);

        let defaults = db.get_settings().unwrap();
        assert_eq!(defaults, AppSettings::default());

        let updated = AppSettings {
            apache_port: 8080,
            mysql_port: 3307,
            ..defaults
        };
        db.save_settings(&updated).unwrap();
        assert_eq!(db.get_settings().unwrap(), updated);
    }

    #[test]
    fn refuses_to_save_invalid_settings() {
        let db = MetadataDb::open_in_memory().unwrap();
        let bad = AppSettings {
            apache_port: 8080,
            mysql_port: 8080,
            ..Default::default()
        };
        assert!(db.save_settings(&bad).is_err());
    }

    #[test]
    fn tracks_tasks_and_creates_vacuum_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("metadata.sqlite");
        let bak_path = tmp.path().join("metadata.bak.sqlite");

        let db = MetadataDb::open(&db_path).unwrap();
        db.record_task_start("t1", "doctor", "Running system check", None)
            .unwrap();
        db.finish_task("t1", TaskStatus::Succeeded, None).unwrap();

        let tasks = db.list_recent_tasks(10).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].status, TaskStatus::Succeeded);

        db.backup_to(&bak_path).unwrap();
        assert!(bak_path.exists());
        assert!(std::fs::metadata(&bak_path).unwrap().len() > 0);
    }

    #[test]
    fn upgrades_v1_database_to_v2_with_backup_and_preserves_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("metadata.sqlite");

        // Create a real V1 schema database directly.
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY NOT NULL, applied_at TEXT NOT NULL);",
            )
            .unwrap();
            conn.execute_batch(MIGRATION_V1).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (1, '2026-12-28T00:00:00Z')",
                [],
            )
            .unwrap();
            let custom = serde_json::to_string(&AppSettings {
                apache_port: 8080,
                mysql_port: 3307,
                ..Default::default()
            })
            .unwrap();
            conn.execute(
                "INSERT INTO settings (key, value_json, updated_at) VALUES (?1, ?2, '2026-12-28T00:00:00Z')",
                params![SETTINGS_KEY, custom],
            )
            .unwrap();
        }

        let db = MetadataDb::open(&db_path).unwrap();
        assert_eq!(db.schema_version().unwrap(), LATEST_SCHEMA_VERSION);
        assert_eq!(db.get_settings().unwrap().apache_port, 8080);
        assert!(db_path.with_extension("sqlite.v1.bak").exists());

        let svc = ServiceDbRow {
            name: "apache".into(),
            desired_port: 8080,
            bind_address: "127.0.0.1".into(),
            auto_start: false,
            last_clean_stop_at: None,
            last_pid: Some(4242),
            last_pid_start_time: Some("133000000000000000".into()),
            exe_path: Some(r"C:\LocalDev\runtimes\apache\bin\httpd.exe".into()),
            runtime_id: Some("apache-2.4".into()),
            config_path: Some(r"C:\LocalDev\config\apache\httpd.conf".into()),
            data_dir: None,
        };
        db.upsert_service(&svc).unwrap();
        assert_eq!(db.get_service("apache").unwrap(), Some(svc));
        db.clear_service_process_identity("apache", true).unwrap();
        let cleared = db.get_service("apache").unwrap().unwrap();
        assert_eq!(cleared.last_pid, None);
        assert!(cleared.last_clean_stop_at.is_some());

        let vh = VirtualHostDbRow {
            id: "vh-m2".into(),
            project_id: None,
            domain: "m2-test.test".into(),
            document_root: r"C:\projects\m2".into(),
            php_runtime_id: None,
            enabled: true,
            config_path: r"C:\LocalDev\config\apache\vhosts\vh-m2.conf".into(),
            hosts_synced: false,
        };
        db.upsert_virtual_host(&vh).unwrap();
        db.set_virtual_host_ipv6("vh-m2", true).unwrap();
        db.update_virtual_host_hosts_sync("vh-m2", true, true, Some("abc123"), None)
            .unwrap();
        let meta = db.get_virtual_host_domain_meta("vh-m2").unwrap().unwrap();
        assert!(meta.include_ipv6);
        assert!(meta.desired_hosts_sync);
        assert_eq!(meta.last_hosts_hash.as_deref(), Some("abc123"));
        assert!(meta.last_synced_at.is_some());
        assert!(db.get_virtual_host("vh-m2").unwrap().unwrap().hosts_synced);

        let row = RuntimeDbRow {
            id: "php-8.4.1-nts".into(),
            kind: "php".into(),
            version: "8.4.1".into(),
            source: "managed".into(),
            install_path: r"C:\LocalDev\runtimes\php\php-8.4.1-nts".into(),
            sha256: Some("abc".into()),
            verified_at: None,
            is_default: false,
            created_at: "2026-12-28T00:00:00Z".into(),
            metadata_json: Some("{}".into()),
            install_status: "installed".into(),
            verification_status: "verified".into(),
            arch: "x64".into(),
        };
        db.upsert_runtime(&row).unwrap();
        assert_eq!(db.list_runtimes().unwrap().len(), 1);
        assert!(!db.is_runtime_referenced(&row.id).unwrap());
        db.delete_runtime(&row.id).unwrap();
        assert!(db.list_runtimes().unwrap().is_empty());
    }

    #[test]
    fn upgrades_v4_database_with_existing_project_to_v5_and_backs_up() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("metadata.sqlite");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY NOT NULL, applied_at TEXT NOT NULL);",
            )
            .unwrap();
            conn.execute_batch(MIGRATION_V1).unwrap();
            conn.execute_batch(MIGRATION_V2).unwrap();
            conn.execute_batch(MIGRATION_V3).unwrap();
            conn.execute_batch(MIGRATION_V4).unwrap();
            for v in 1..=4_i64 {
                conn.execute(
                    "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, '2026-12-28T00:00:00Z')",
                    params![v],
                )
                .unwrap();
            }
            conn.execute(
                "INSERT INTO projects (id, name, root_path, serve_mode, created_at)
                 VALUES ('legacy-1', 'Legacy Blog', 'C:\\LocalDev\\projects\\LegacyBlog\\', 'apache', '2026-12-28T00:00:00Z')",
                [],
            )
            .unwrap();
        }

        let db = MetadataDb::open(&db_path).unwrap();
        assert_eq!(db.schema_version().unwrap(), LATEST_SCHEMA_VERSION);
        assert!(db_path.with_extension("sqlite.v4.bak").exists());

        let legacy = db.get_project("legacy-1").unwrap().unwrap();
        assert_eq!(legacy.name, "Legacy Blog");
        assert_eq!(
            legacy.canonical_root_key,
            r"c:\localdev\projects\legacyblog"
        );
        assert_eq!(legacy.project_type, "laravel");
        assert_eq!(legacy.health_status, ProjectHealthStatus::Unknown);
        assert_eq!(legacy.updated_at, "2026-12-28T00:00:00Z");
    }

    #[test]
    fn v5_migration_rolls_back_cleanly_on_duplicate_windows_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("metadata.sqlite");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY NOT NULL, applied_at TEXT NOT NULL);",
            )
            .unwrap();
            conn.execute_batch(MIGRATION_V1).unwrap();
            conn.execute_batch(MIGRATION_V2).unwrap();
            conn.execute_batch(MIGRATION_V3).unwrap();
            conn.execute_batch(MIGRATION_V4).unwrap();
            for v in 1..=4_i64 {
                conn.execute(
                    "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, '2026-12-28T00:00:00Z')",
                    params![v],
                )
                .unwrap();
            }
            conn.execute(
                "INSERT INTO projects (id, name, root_path, serve_mode, created_at)
                 VALUES ('p1', 'Shop A', 'C:\\LocalDev\\projects\\Shop', 'apache', '2026-12-28T00:00:00Z')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO projects (id, name, root_path, serve_mode, created_at)
                 VALUES ('p2', 'Shop B', 'c:\\localdev\\projects\\shop\\', 'apache', '2026-12-28T00:00:00Z')",
                [],
            )
            .unwrap();
        }

        let err = MetadataDb::open(&db_path)
            .err()
            .expect("migration must fail");
        assert!(matches!(err, CoreError::Conflict(_)));

        // Verify database remained completely intact at V4 with both legacy rows preserved.
        let conn = Connection::open(&db_path).unwrap();
        let version: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(version, 4);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn project_crud_enforces_case_insensitive_uniqueness_references_and_safe_unregister() {
        let tmp = tempfile::tempdir().unwrap();
        let proj_dir = tmp.path().join("BlogApp");
        std::fs::create_dir_all(&proj_dir).unwrap();
        std::fs::write(proj_dir.join("artisan"), "keep-me").unwrap();

        let mut db = MetadataDb::open_in_memory().unwrap();
        let php_rt = RuntimeDbRow {
            id: "php-8.4-nts".into(),
            kind: "php".into(),
            version: "8.4.1".into(),
            source: "managed".into(),
            install_path: r"C:\LocalDev\runtimes\php\php-8.4-nts".into(),
            sha256: None,
            verified_at: None,
            is_default: false,
            created_at: "2026-12-28T00:00:00Z".into(),
            metadata_json: None,
            install_status: "installed".into(),
            verification_status: "verified".into(),
            arch: "x64".into(),
        };
        let comp_rt = RuntimeDbRow {
            id: "composer-2.10".into(),
            kind: "composer".into(),
            version: "2.10.3".into(),
            install_path: r"C:\LocalDev\runtimes\composer\composer-2.10".into(),
            ..php_rt.clone()
        };
        db.upsert_runtime(&php_rt).unwrap();
        db.upsert_runtime(&comp_rt).unwrap();

        let row = ProjectDbRow {
            id: "proj-blog".into(),
            name: "Blog App".into(),
            root_path: proj_dir.display().to_string(),
            canonical_root_key: String::new(),
            project_type: "laravel".into(),
            laravel_version: Some("12.x".into()),
            php_requirement: Some("^8.2".into()),
            php_runtime_id: Some("php-8.4-nts".into()),
            composer_runtime_id: Some("composer-2.10".into()),
            domain: Some("blog.test".into()),
            serve_mode: ProjectServeMode::Apache,
            vhost_id: None,
            mysql_instance_id: None,
            db_name: Some("laravel_blog".into()),
            db_user: Some("blog_usr".into()),
            db_credential_ref: Some("LocalDevStudio/project/proj-blog/db".into()),
            health_status: ProjectHealthStatus::Unknown,
            last_health_check_at: None,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };

        let created = db.register_project(&row).unwrap();
        assert_eq!(
            db.get_project_by_canonical_key(Path::new(
                &proj_dir.display().to_string().to_ascii_uppercase()
            ))
            .unwrap()
            .unwrap()
            .id,
            created.id
        );
        assert!(db.is_runtime_referenced("php-8.4-nts").unwrap());
        assert!(db.is_runtime_referenced("composer-2.10").unwrap());

        // Reject duplicate ID without overwriting.
        assert!(matches!(
            db.register_project(&row),
            Err(CoreError::Conflict(_))
        ));

        // Reject duplicate Windows path differing only by casing + trailing slash.
        let dup_case = ProjectDbRow {
            id: "proj-blog-dup".into(),
            root_path: format!("{}\\", proj_dir.display().to_string().to_ascii_lowercase()),
            ..row.clone()
        };
        assert!(matches!(
            db.register_project(&dup_case),
            Err(CoreError::Conflict(_))
        ));

        // Reject plaintext password in db_credential_ref.
        let bad_cred = ProjectDbRow {
            id: "proj-bad-cred".into(),
            root_path: tmp.path().join("OtherApp").display().to_string(),
            db_credential_ref: Some("password=supersecret".into()),
            ..row
        };
        assert!(matches!(
            db.register_project(&bad_cred),
            Err(CoreError::Validation(_))
        ));

        // Attach a VirtualHost row to verify ON DELETE SET NULL on unregister.
        db.upsert_virtual_host(&VirtualHostDbRow {
            id: "vh-blog".into(),
            project_id: Some("proj-blog".into()),
            domain: "blog.test".into(),
            document_root: proj_dir.join("public").display().to_string(),
            php_runtime_id: Some("php-8.4-nts".into()),
            enabled: true,
            config_path: r"C:\LocalDev\config\apache\vhosts\vh-blog.conf".into(),
            hosts_synced: false,
        })
        .unwrap();

        let renamed = db
            .update_project(
                "proj-blog",
                &ProjectUpdate {
                    name: Some("Company Blog".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(renamed.name, "Company Blog");
        assert_eq!(renamed.laravel_version.as_deref(), Some("12.x"));

        let healthy = db
            .update_project_health("proj-blog", ProjectHealthStatus::Healthy, None)
            .unwrap();
        assert_eq!(healthy.health_status, ProjectHealthStatus::Healthy);
        assert!(healthy.last_health_check_at.is_some());

        // Unregister removes SQLite row only; project files untouched; vhost.project_id set NULL.
        let removed = db.unregister_project("proj-blog").unwrap().unwrap();
        assert_eq!(removed.id, "proj-blog");
        assert!(db.list_projects().unwrap().is_empty());
        assert_eq!(
            std::fs::read_to_string(proj_dir.join("artisan")).unwrap(),
            "keep-me"
        );
        assert!(
            db.get_virtual_host("vh-blog")
                .unwrap()
                .unwrap()
                .project_id
                .is_none()
        );
        assert!(!db.is_runtime_referenced("composer-2.10").unwrap());
    }

    #[test]
    fn mysql_identity_tx_rolls_back_on_write_error_read_error_and_missing_row() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("tx.sqlite");
        let mut db = MetadataDb::open(&db_path).unwrap();
        let now = Utc::now().to_rfc3339();
        db.upsert_runtime(&RuntimeDbRow {
            id: "rt-1".into(),
            kind: "mysql".into(),
            version: "8.4.3".into(),
            source: "managed".into(),
            install_path: tmp.path().display().to_string(),
            sha256: None,
            verified_at: None,
            is_default: false,
            created_at: now,
            metadata_json: None,
            install_status: "installed".into(),
            verification_status: "verified".into(),
            arch: "x64".into(),
        })
        .unwrap();
        db.upsert_mysql_instance(&MysqlInstanceDbRow {
            id: "mysql-a".into(),
            runtime_id: "rt-1".into(),
            data_dir: tmp.path().join("dd-a").display().to_string(),
            port: 3307,
            bind_address: "127.0.0.1".into(),
            pipe_name: None,
            credential_ref: None,
            initialized_at: Some("2026-01-01T00:00:00Z".into()),
            last_clean_stop_at: None,
            last_pid: None,
            last_pid_start_time: None,
        })
        .unwrap();

        let svc_row = ServiceDbRow {
            name: "mysql".into(),
            desired_port: 3307,
            bind_address: "127.0.0.1".into(),
            auto_start: false,
            last_clean_stop_at: None,
            last_pid: Some(4242),
            last_pid_start_time: Some("9999".into()),
            exe_path: Some("mysqld.exe".into()),
            runtime_id: Some("mysql-a".into()),
            config_path: Some("my.ini".into()),
            data_dir: Some(tmp.path().join("dd-a").display().to_string()),
        };

        // 1. Inject real SQLite failure on `services` INSERT -> `mysql_instances` MUST roll back!
        db.conn
            .execute_batch(
                "CREATE TRIGGER fail_services_insert BEFORE INSERT ON services
                 BEGIN SELECT RAISE(ABORT, 'injected services write error'); END;",
            )
            .unwrap();
        assert!(
            db.persist_mysql_process_identity_tx(
                &svc_row,
                "mysql-a",
                4242,
                "9999",
                "mysqld.exe",
                "my.ini",
                |_| true,
            )
            .is_err()
        );
        assert_eq!(
            db.get_mysql_instance("mysql-a").unwrap().unwrap().last_pid,
            None,
            "mysql_instances update MUST roll back atomically on services INSERT error"
        );

        // 2. Remove insert trigger, persist cleanly, then inject UPDATE failure on clear.
        db.conn
            .execute_batch("DROP TRIGGER fail_services_insert;")
            .unwrap();
        assert!(
            db.persist_mysql_process_identity_tx(
                &svc_row,
                "mysql-a",
                4242,
                "9999",
                "mysqld.exe",
                "my.ini",
                |_| true,
            )
            .unwrap()
        );
        db.conn
            .execute_batch(
                "CREATE TRIGGER fail_services_update BEFORE UPDATE ON services
                 BEGIN SELECT RAISE(ABORT, 'injected services clear error'); END;",
            )
            .unwrap();
        assert!(db.clear_mysql_process_identity_tx("mysql-a", true).is_err());
        assert_eq!(
            db.get_mysql_instance("mysql-a").unwrap().unwrap().last_pid,
            Some(4242),
            "mysql_instances clear MUST roll back atomically on services UPDATE error"
        );

        // 3. Missing instance ID returns NotFound and leaves `services["mysql"]` untouched.
        db.conn
            .execute_batch("DROP TRIGGER fail_services_update;")
            .unwrap();
        assert!(matches!(
            db.persist_mysql_process_identity_tx(
                &svc_row,
                "mysql-missing",
                5555,
                "1111",
                "mysqld.exe",
                "my.ini",
                |_| true,
            ),
            Err(CoreError::NotFound(_))
        ));
        assert!(matches!(
            db.clear_mysql_process_identity_tx("mysql-missing", true),
            Err(CoreError::NotFound(_))
        ));
        assert_eq!(
            db.get_service("mysql")
                .unwrap()
                .unwrap()
                .runtime_id
                .as_deref(),
            Some("mysql-a")
        );

        // 4. Dropped `services` table forces real read error on both persist and clear tx.
        db.conn.execute_batch("DROP TABLE services;").unwrap();
        assert!(
            db.persist_mysql_process_identity_tx(
                &svc_row,
                "mysql-a",
                7777,
                "2222",
                "mysqld.exe",
                "my.ini",
                |_| true,
            )
            .is_err()
        );
        assert!(db.clear_mysql_process_identity_tx("mysql-a", true).is_err());
        assert_eq!(
            db.get_mysql_instance("mysql-a").unwrap().unwrap().last_pid,
            Some(4242),
            "read error on services must not alter mysql_instances"
        );
    }
}
