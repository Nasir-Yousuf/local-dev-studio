use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

pub const DEFAULT_DATA_ROOT: &str = r"C:\LocalDev";
pub const APP_METADATA_FOLDER: &str = "LocalDevStudio";
pub const METADATA_DB_FILENAME: &str = "metadata.sqlite";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathWarnings {
    pub has_spaces: bool,
    pub exceeds_recommended_length: bool,
    pub in_program_files: bool,
}

/// Manages strictly separated storage locations for LocalDev Studio.
///
/// - `metadata_dir`: replaceable app metadata (`%LOCALAPPDATA%\LocalDevStudio\`)
/// - `data_root`: persistent user runtimes, DB data, configs, backups, logs, projects
///   (physically outside AppData so NSIS uninstall never deletes developer data)
#[derive(Debug, Clone)]
pub struct StoragePaths {
    metadata_dir: PathBuf,
    data_root: PathBuf,
}

impl StoragePaths {
    pub fn new(metadata_dir: PathBuf, data_root: PathBuf) -> Result<Self, CoreError> {
        if !metadata_dir.is_absolute() {
            return Err(CoreError::Validation(
                "Metadata directory must be an absolute path.".into(),
            ));
        }
        if !data_root.is_absolute() {
            return Err(CoreError::Validation(
                "Data root must be an absolute path (for example, C:\\LocalDev).".into(),
            ));
        }
        Ok(Self {
            metadata_dir,
            data_root,
        })
    }

    pub fn from_env_with_data_root(data_root: PathBuf) -> Result<Self, CoreError> {
        let local_app_data = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| {
                CoreError::Validation("LOCALAPPDATA environment variable is not set.".into())
            })?;
        Self::new(local_app_data.join(APP_METADATA_FOLDER), data_root)
    }

    pub fn metadata_dir(&self) -> &Path {
        &self.metadata_dir
    }

    pub fn metadata_db_path(&self) -> PathBuf {
        self.metadata_dir.join(METADATA_DB_FILENAME)
    }

    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    pub fn runtimes_dir(&self) -> PathBuf {
        self.data_root.join("runtimes")
    }

    pub fn runtime_php_dir(&self) -> PathBuf {
        self.runtimes_dir().join("php")
    }

    pub fn runtime_apache_dir(&self) -> PathBuf {
        self.runtimes_dir().join("apache")
    }

    pub fn runtime_mysql_dir(&self) -> PathBuf {
        self.runtimes_dir().join("mysql")
    }

    pub fn runtime_composer_dir(&self) -> PathBuf {
        self.runtimes_dir().join("composer")
    }

    pub fn runtime_ca_dir(&self) -> PathBuf {
        self.runtimes_dir().join("ca")
    }

    pub fn mysql_data_dir(&self) -> PathBuf {
        self.data_root.join("data").join("mysql")
    }

    pub fn config_dir(&self) -> PathBuf {
        self.data_root.join("config")
    }

    pub fn config_apache_dir(&self) -> PathBuf {
        self.config_dir().join("apache")
    }

    pub fn config_apache_vhosts_dir(&self) -> PathBuf {
        self.config_apache_dir().join("vhosts")
    }

    pub fn config_apache_custom_dir(&self) -> PathBuf {
        self.config_apache_dir().join("custom")
    }

    pub fn apache_htdocs_dir(&self) -> PathBuf {
        self.data_root.join("www")
    }

    pub fn apache_run_dir(&self) -> PathBuf {
        self.data_root.join("cache").join("apache")
    }

    pub fn config_php_dir(&self) -> PathBuf {
        self.config_dir().join("php")
    }

    pub fn config_mysql_dir(&self) -> PathBuf {
        self.config_dir().join("mysql")
    }

    pub fn config_composer_dir(&self) -> PathBuf {
        self.config_dir().join("composer")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.data_root.join("backups")
    }

    pub fn backups_mysql_dir(&self) -> PathBuf {
        self.backups_dir().join("mysql")
    }

    pub fn backups_config_dir(&self) -> PathBuf {
        self.backups_dir().join("config")
    }

    pub fn backups_hosts_dir(&self) -> PathBuf {
        self.backups_dir().join("hosts")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.data_root.join("logs")
    }

    pub fn app_logs_dir(&self) -> PathBuf {
        self.logs_dir().join("app")
    }

    pub fn apache_logs_dir(&self) -> PathBuf {
        self.logs_dir().join("apache")
    }

    pub fn mysql_logs_dir(&self) -> PathBuf {
        self.logs_dir().join("mysql")
    }

    pub fn php_logs_dir(&self) -> PathBuf {
        self.logs_dir().join("php")
    }

    pub fn task_logs_dir(&self) -> PathBuf {
        self.logs_dir().join("tasks")
    }

    pub fn cache_downloads_dir(&self) -> PathBuf {
        self.data_root.join("cache").join("downloads")
    }

    pub fn cache_staging_dir(&self) -> PathBuf {
        self.data_root.join("cache").join("staging")
    }

    pub fn cache_ipc_dir(&self) -> PathBuf {
        self.data_root.join("cache").join("ipc")
    }

    pub fn cache_composer_dir(&self) -> PathBuf {
        self.data_root.join("cache").join("composer")
    }

    pub fn default_projects_dir(&self) -> PathBuf {
        self.data_root.join("projects")
    }

    /// Idempotently creates the LocalDev directory structure.
    /// Never modifies, truncates, or deletes existing files.
    pub fn ensure_layout(&self) -> Result<(), CoreError> {
        let dirs = [
            self.metadata_dir.clone(),
            self.runtime_php_dir(),
            self.runtime_apache_dir(),
            self.runtime_mysql_dir(),
            self.runtime_composer_dir(),
            self.runtime_ca_dir(),
            self.mysql_data_dir(),
            self.config_apache_dir(),
            self.config_apache_vhosts_dir(),
            self.config_apache_custom_dir(),
            self.apache_htdocs_dir(),
            self.apache_run_dir(),
            self.config_php_dir(),
            self.config_mysql_dir(),
            self.config_composer_dir(),
            self.backups_mysql_dir(),
            self.backups_config_dir(),
            self.backups_hosts_dir(),
            self.app_logs_dir(),
            self.apache_logs_dir(),
            self.mysql_logs_dir(),
            self.php_logs_dir(),
            self.task_logs_dir(),
            self.cache_downloads_dir(),
            self.cache_staging_dir(),
            self.cache_ipc_dir(),
            self.cache_composer_dir(),
            self.default_projects_dir(),
        ];

        for dir in dirs {
            std::fs::create_dir_all(&dir).map_err(|source| CoreError::Io {
                path: dir.display().to_string(),
                source,
            })?;
        }
        Ok(())
    }

    /// Checks a candidate data root path for common Windows pitfalls.
    pub fn inspect_path_warnings(path: &Path) -> PathWarnings {
        let s = path.to_string_lossy();
        let lower = s.to_ascii_lowercase();
        PathWarnings {
            has_spaces: s.contains(' '),
            exceeds_recommended_length: s.len() > 64,
            in_program_files: lower.contains(r"\program files\")
                || lower.contains(r"\program files (x86)\")
                || lower.ends_with(r"\program files")
                || lower.ends_with(r"\program files (x86)"),
        }
    }

    /// Ensures a relative or absolute candidate path stays strictly within `base`.
    /// Rejects `..` parent traversal segments to prevent path traversal attacks.
    pub fn ensure_within(base: &Path, candidate: &Path) -> Result<PathBuf, CoreError> {
        for component in candidate.components() {
            if matches!(component, Component::ParentDir) {
                return Err(CoreError::PathBoundary(format!(
                    "Parent directory traversal is not allowed: {}",
                    candidate.display()
                )));
            }
        }

        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            base.join(candidate)
        };

        let norm_base = base.canonicalize().map_err(|source| CoreError::Io {
            path: base.display().to_string(),
            source,
        })?;

        let norm_target = if joined.exists() {
            joined.canonicalize().map_err(|source| CoreError::Io {
                path: joined.display().to_string(),
                source,
            })?
        } else {
            // Walk up to the nearest existing ancestor and verify it stays inside base.
            let mut ancestor = joined.as_path();
            let mut remainder = Vec::new();
            while !ancestor.exists() {
                let name = ancestor.file_name().ok_or_else(|| {
                    CoreError::PathBoundary(format!(
                        "Cannot validate path boundary for {}",
                        joined.display()
                    ))
                })?;
                remainder.push(name.to_os_string());
                ancestor = ancestor.parent().ok_or_else(|| {
                    CoreError::PathBoundary(format!(
                        "Cannot find existing ancestor for {}",
                        joined.display()
                    ))
                })?;
            }
            let mut resolved = ancestor.canonicalize().map_err(|source| CoreError::Io {
                path: ancestor.display().to_string(),
                source,
            })?;
            for part in remainder.into_iter().rev() {
                resolved.push(part);
            }
            resolved
        };

        if !norm_target.starts_with(&norm_base) {
            return Err(CoreError::PathBoundary(format!(
                "{} is outside {}",
                norm_target.display(),
                norm_base.display()
            )));
        }

        Ok(norm_target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_full_isolated_layout_idempotently() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let meta = tmp.path().join("meta");
        let data = tmp.path().join("data_root");
        let paths = StoragePaths::new(meta.clone(), data.clone()).unwrap();

        paths.ensure_layout().unwrap();
        // Calling twice must remain safe and idempotent.
        paths.ensure_layout().unwrap();

        assert!(paths.metadata_dir().is_dir());
        assert!(paths.runtime_php_dir().is_dir());
        assert!(paths.runtime_apache_dir().is_dir());
        assert!(paths.runtime_mysql_dir().is_dir());
        assert!(paths.mysql_data_dir().is_dir());
        assert!(paths.config_apache_custom_dir().is_dir());
        assert!(paths.backups_mysql_dir().is_dir());
        assert!(paths.app_logs_dir().is_dir());
        assert!(paths.cache_ipc_dir().is_dir());
        assert!(paths.default_projects_dir().is_dir());
        // Verify data_root is physically separate from metadata_dir.
        assert!(!paths.mysql_data_dir().starts_with(paths.metadata_dir()));
    }

    #[test]
    fn rejects_relative_paths() {
        let err = StoragePaths::new(PathBuf::from("meta"), PathBuf::from(r"C:\LocalDev"));
        assert!(err.is_err());

        let err2 = StoragePaths::new(PathBuf::from(r"C:\Meta"), PathBuf::from("LocalDev"));
        assert!(err2.is_err());
    }

    #[test]
    fn ensure_within_blocks_traversal_and_outside_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("allowed");
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        assert!(StoragePaths::ensure_within(&base, Path::new("sub/file.ini")).is_ok());
        assert!(StoragePaths::ensure_within(&base, Path::new("../outside/evil.ini")).is_err());
        assert!(StoragePaths::ensure_within(&base, &outside.join("secret.txt")).is_err());
    }

    #[test]
    fn warns_on_spaces_length_and_program_files() {
        let w = StoragePaths::inspect_path_warnings(Path::new(
            r"C:\Program Files\LocalDev Studio\data",
        ));
        assert!(w.has_spaces);
        assert!(w.in_program_files);
        assert!(!w.exceeds_recommended_length);

        let clean = StoragePaths::inspect_path_warnings(Path::new(r"C:\LocalDev"));
        assert!(!clean.has_spaces);
        assert!(!clean.in_program_files);
        assert!(!clean.exceeds_recommended_length);
    }
}
