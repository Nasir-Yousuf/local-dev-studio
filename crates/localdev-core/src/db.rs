use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::config::AppSettings;
use crate::error::CoreError;

const LATEST_SCHEMA_VERSION: i64 = 1;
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
}
