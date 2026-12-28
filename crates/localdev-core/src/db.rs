use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::config::AppSettings;
use crate::error::CoreError;

const LATEST_SCHEMA_VERSION: i64 = 4;
const SETTINGS_KEY: &str = "app_settings";

const MIGRATION_V1: &str = r#"
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY NOT NULL,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS runtimes (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('php', 'apache', 'mysql', 'composer')),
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
    name TEXT PRIMARY KEY NOT NULL CHECK (name IN ('apache', 'mysql')),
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

    /// Creates a consistent SQLite snapshot using `VACUUM INTO`.
    pub fn backup_to(&self, dest: &Path) -> Result<(), CoreError> {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|source| CoreError::Io {
                path: parent.display().to_string(),
                source,
            })?;
        }
        if dest.exists() {
            std::fs::remove_file(dest).map_err(|source| CoreError::Io {
                path: dest.display().to_string(),
                source,
            })?;
        }
        let escaped = dest.to_string_lossy().replace('\'', "''");
        self.conn
            .execute_batch(&format!("VACUUM INTO '{escaped}';"))?;
        Ok(())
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

        Ok(())
    }

    pub fn schema_version(&self) -> Result<i64, CoreError> {
        self.current_schema_version()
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
        self.conn.execute(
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
        Ok(())
    }

    pub fn clear_mysql_process_identity(
        &self,
        instance_id: &str,
        clean_stop: bool,
    ) -> Result<(), CoreError> {
        let stop_ts = clean_stop.then(|| Utc::now().to_rfc3339());
        self.conn.execute(
            "UPDATE mysql_instances
             SET last_pid = NULL,
                 last_pid_start_time = NULL,
                 exe_path = NULL,
                 config_path = NULL,
                 last_clean_stop_at = COALESCE(?2, last_clean_stop_at)
             WHERE id = ?1",
            params![instance_id, stop_ts],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
