use std::fs::{self, OpenOptions};
use std::path::Path;

use localdev_core::StoragePaths;
use localdev_core::paths::is_reparse_point;
use serde::{Deserialize, Serialize};

use crate::env_file::{apply_env_updates, read_env_view};
use crate::error::LaravelError;
use crate::model::EnvEdit;

pub const SQLITE_RELATIVE_PATH: &str = r"database\database.sqlite";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SqliteConfigureResult {
    pub db_path: String,
    pub created_file: bool,
    pub env_updated: bool,
    pub env_backup_path: Option<String>,
    pub env_created_from_example: bool,
}

fn clean_path_str(p: &Path) -> String {
    let raw = p.display().to_string();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

/// Ensures a Laravel project has a usable SQLite database file and `.env` configuration.
///
/// Safety invariants:
/// - Never overwrites or truncates an existing `database/database.sqlite` file.
/// - Never overwrites an existing `.env` without backing it up first (via `apply_env_updates`).
/// - Refuses symlink/reparse points for `database/`, `database/database.sqlite`, or `.env`.
/// - Never deletes any existing MySQL database.
pub fn configure_project_sqlite(
    paths: &StoragePaths,
    project_id: &str,
    project_root: &Path,
) -> Result<SqliteConfigureResult, LaravelError> {
    if !project_root.is_dir() {
        return Err(LaravelError::NotFound(format!(
            "Project directory not found: {}",
            project_root.display()
        )));
    }

    let db_dir = project_root.join("database");
    if db_dir.symlink_metadata().is_ok()
        && is_reparse_point(&db_dir).map_err(|e| LaravelError::UnsafePath(e.to_string()))?
    {
        return Err(LaravelError::UnsafePath(
            "Refused symlink or reparse point at project database/ directory.".into(),
        ));
    }
    if !db_dir.exists() {
        fs::create_dir_all(&db_dir).map_err(|source| LaravelError::Io {
            path: db_dir.display().to_string(),
            source,
        })?;
    }

    let sqlite_file = db_dir.join("database.sqlite");
    let mut created_file = false;
    if sqlite_file.symlink_metadata().is_ok() {
        if is_reparse_point(&sqlite_file).map_err(|e| LaravelError::UnsafePath(e.to_string()))? {
            return Err(LaravelError::UnsafePath(
                "Refused symlink or reparse point at database/database.sqlite.".into(),
            ));
        }
        if !sqlite_file.is_file() {
            return Err(LaravelError::Validation(
                "database/database.sqlite exists but is not a regular file.".into(),
            ));
        }
    } else {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&sqlite_file)
            .map_err(|source| LaravelError::Io {
                path: sqlite_file.display().to_string(),
                source,
            })?;
        created_file = true;
    }

    let env_path = project_root.join(".env");
    let env_example = project_root.join(".env.example");
    let mut env_created_from_example = false;
    if env_path.symlink_metadata().is_err() && env_example.is_file() {
        fs::copy(&env_example, &env_path).map_err(|source| LaravelError::Io {
            path: env_path.display().to_string(),
            source,
        })?;
        env_created_from_example = true;
    }

    let db_path_str = clean_path_str(&sqlite_file);
    let mut env_updated = false;
    let mut env_backup_path = None;

    if env_path.is_file() {
        let view = read_env_view(project_root, &[])?;
        let edits = vec![
            EnvEdit {
                key: "DB_CONNECTION".into(),
                value: "sqlite".into(),
                remove: false,
            },
            EnvEdit {
                key: "DB_DATABASE".into(),
                value: db_path_str.clone(),
                remove: false,
            },
            EnvEdit {
                key: "DB_HOST".into(),
                value: String::new(),
                remove: true,
            },
            EnvEdit {
                key: "DB_PORT".into(),
                value: String::new(),
                remove: true,
            },
            EnvEdit {
                key: "DB_USERNAME".into(),
                value: String::new(),
                remove: true,
            },
            EnvEdit {
                key: "DB_PASSWORD".into(),
                value: String::new(),
                remove: true,
            },
        ];
        let applied =
            apply_env_updates(paths, project_id, project_root, &view.sha256, &edits, true)?;
        env_updated = applied.applied_changes > 0;
        env_backup_path = applied.backup_path;
    }

    Ok(SqliteConfigureResult {
        db_path: db_path_str,
        created_file,
        env_updated,
        env_backup_path,
        env_created_from_example,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configures_sqlite_creates_db_once_and_backs_up_env() {
        let tmp = tempfile::tempdir().unwrap();
        let meta = tmp.path().join("meta");
        let data = tmp.path().join("data");
        let paths = StoragePaths::new(meta, data).unwrap();
        paths.ensure_layout().unwrap();

        let proj = paths.default_projects_dir().join("demo");
        fs::create_dir_all(&proj).unwrap();
        fs::write(
            proj.join(".env"),
            "APP_KEY=base64:keepme\nDB_CONNECTION=mysql\nDB_HOST=127.0.0.1\nDB_DATABASE=old_db\n",
        )
        .unwrap();

        let r1 = configure_project_sqlite(&paths, "demo-1", &proj).unwrap();
        assert!(r1.created_file);
        assert!(r1.env_updated);
        assert!(r1.env_backup_path.is_some());
        let env_after = fs::read_to_string(proj.join(".env")).unwrap();
        assert!(env_after.contains("APP_KEY=base64:keepme"));
        assert!(env_after.contains("DB_CONNECTION=sqlite"));
        assert!(!env_after.contains("DB_HOST="));

        // Write sentinel bytes into SQLite file and re-run: must NEVER overwrite!
        let db_file = proj.join("database").join("database.sqlite");
        fs::write(&db_file, b"existing-sqlite-bytes").unwrap();
        let r2 = configure_project_sqlite(&paths, "demo-1", &proj).unwrap();
        assert!(!r2.created_file);
        assert_eq!(fs::read(&db_file).unwrap(), b"existing-sqlite-bytes");
    }
}
