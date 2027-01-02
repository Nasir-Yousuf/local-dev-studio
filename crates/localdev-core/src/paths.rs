use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

pub const DEFAULT_DATA_ROOT: &str = r"C:\LocalDev";
pub const APP_METADATA_FOLDER: &str = "LocalDevStudio";
pub const METADATA_DB_FILENAME: &str = "metadata.sqlite";
pub const DATA_ROOT_MARKER_FILENAME: &str = ".localdev-root.json";
pub const DATA_ROOT_MARKER_SCHEMA_VERSION: u32 = 1;
/// Subdirectories that indicate an existing LocalDev Studio Data Root layout on disk.
const KNOWN_LAYOUT_SUBDIRS: &[&str] = &["runtimes", "data", "config", "projects", "backups"];
/// Internal LocalDev Studio subdirectories that must never be used as web roots or project targets.
pub const PROTECTED_DATA_SUBDIRS: &[&str] =
    &["data", "config", "backups", "logs", "cache", "runtimes"];

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

/// Strips Windows verbatim prefix (`\\?\`) and normalizes separators and casing for comparison.
pub fn normalize_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let normalized = stripped.replace('/', "\\");
    let trimmed = normalized.trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        format!("{trimmed}\\").to_ascii_lowercase()
    } else {
        trimmed.to_ascii_lowercase()
    }
}

/// Returns `true` if `candidate` equals `root` or lies strictly within `root` on a segment boundary.
pub fn is_within_normalized(candidate: &Path, root: &Path) -> bool {
    let c = normalize_path_key(candidate);
    let r = normalize_path_key(root);
    let r_trimmed = r.trim_end_matches('\\');
    c == r_trimmed
        || c.strip_prefix(r_trimmed)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// Returns `true` for drive roots and protected Windows OS directories.
pub fn is_protected_system_path(path: &Path) -> bool {
    let lower = normalize_path_key(path);
    lower.len() <= 3
        || is_within_normalized(path, Path::new(r"C:\Windows"))
        || is_within_normalized(path, Path::new(r"C:\Program Files"))
        || is_within_normalized(path, Path::new(r"C:\Program Files (x86)"))
        || is_within_normalized(path, Path::new(r"C:\ProgramData"))
        || lower == r"c:\users"
}

/// Resolves `%LOCALAPPDATA%\LocalDevStudio` if `LOCALAPPDATA` is set.
pub fn default_metadata_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(APP_METADATA_FOLDER))
}

/// Returns `true` if `path` is the Data Root itself, inside any protected internal LocalDev
/// subdirectory (`data`, `config`, `backups`, `logs`, `cache`, `runtimes`, and optionally `www`),
/// or inside the application metadata directory (`%LOCALAPPDATA%\LocalDevStudio`).
pub fn is_protected_internal_data_path(
    path: &Path,
    data_root: &Path,
    allow_data_root_www: bool,
) -> bool {
    let canon_root = data_root
        .canonicalize()
        .unwrap_or_else(|_| data_root.to_path_buf());
    if normalize_path_key(path) == normalize_path_key(&canon_root) {
        return true;
    }
    for sub in PROTECTED_DATA_SUBDIRS {
        if is_within_normalized(path, &canon_root.join(sub)) {
            return true;
        }
    }
    if !allow_data_root_www && is_within_normalized(path, &canon_root.join("www")) {
        return true;
    }
    if let Some(meta_dir) = default_metadata_dir() {
        let canon_meta = meta_dir.canonicalize().unwrap_or(meta_dir);
        if is_within_normalized(path, &canon_meta) {
            return true;
        }
    }
    false
}

/// Returns `true` if an existing filesystem entry is a symlink or Windows reparse point (junction).
pub fn is_reparse_point(path: &Path) -> Result<bool, CoreError> {
    let meta = std::fs::symlink_metadata(path).map_err(|source| CoreError::Io {
        path: path.display().to_string(),
        source,
    })?;
    if meta.file_type().is_symlink() {
        return Ok(true);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Checks every existing path segment from `target` up to (and including) `base` for
/// symlinks or Windows junctions/reparse points.
pub fn ensure_no_reparse_point_below(base: &Path, target: &Path) -> Result<(), CoreError> {
    let base_key = normalize_path_key(base);
    let mut current = target.to_path_buf();
    loop {
        if current.symlink_metadata().is_ok() && is_reparse_point(&current)? {
            return Err(CoreError::PathBoundary(format!(
                "Symlink or reparse point is not allowed: {}",
                current.display()
            )));
        }
        if normalize_path_key(&current) == base_key {
            break;
        }
        if !current.pop() {
            break;
        }
    }
    Ok(())
}

/// Canonicalizes `target` even when trailing directory segments do not yet exist.
/// Rejects parent traversal (`..`), control characters, null bytes, and relative paths.
pub fn resolve_candidate_path(target: &Path) -> Result<PathBuf, CoreError> {
    let raw = target.to_string_lossy();
    if raw.trim().is_empty() || raw.contains('\0') || raw.contains('\r') || raw.contains('\n') {
        return Err(CoreError::Validation(
            "Path is empty or contains invalid characters.".into(),
        ));
    }
    if !target.is_absolute() {
        return Err(CoreError::PathBoundary(format!(
            "Path must be absolute: {}",
            target.display()
        )));
    }
    if target
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(CoreError::PathBoundary(format!(
            "Parent directory traversal ('..') is not allowed: {}",
            target.display()
        )));
    }

    let mut ancestor = target.to_path_buf();
    let mut tail = Vec::new();
    // Use symlink_metadata() instead of exists() so dangling symlinks/junctions are NOT skipped!
    while ancestor.symlink_metadata().is_err() {
        let Some(name) = ancestor.file_name() else {
            return Err(CoreError::PathBoundary(format!(
                "Cannot resolve existing ancestor for {}",
                target.display()
            )));
        };
        tail.push(name.to_os_string());
        if !ancestor.pop() {
            return Err(CoreError::PathBoundary(format!(
                "Cannot resolve existing ancestor for {}",
                target.display()
            )));
        }
    }

    if is_reparse_point(&ancestor)? && !ancestor.exists() {
        return Err(CoreError::PathBoundary(format!(
            "Refused dangling symlink or reparse point: {}",
            ancestor.display()
        )));
    }

    let mut resolved = ancestor.canonicalize().map_err(|source| {
        if source.kind() == std::io::ErrorKind::NotFound {
            CoreError::PathBoundary(format!(
                "Refused dangling symlink or missing ancestor: {}",
                ancestor.display()
            ))
        } else {
            CoreError::Io {
                path: ancestor.display().to_string(),
                source,
            }
        }
    })?;
    for seg in tail.into_iter().rev() {
        resolved.push(seg);
    }
    let clean = resolved
        .to_string_lossy()
        .strip_prefix(r"\\?\")
        .map(PathBuf::from)
        .unwrap_or(resolved);
    Ok(clean)
}

/// Shared validator for creating a **new** project directory under `<data_root>\projects\`.
/// Allows nested project directories (e.g. `<data_root>\projects\team\app`), rejects the
/// Data Root and `projects` root itself, rejects internal/metadata/OS directories, rejects
/// traversal and reparse points escaping the projects root, and never allows overwriting a
/// non-empty directory or regular file.
pub fn validate_new_project_dir_in_data_root(
    target: &Path,
    data_root: &Path,
) -> Result<PathBuf, CoreError> {
    let resolved_root = resolve_candidate_path(data_root)?;
    let projects_root = resolved_root.join("projects");
    let resolved_target = resolve_candidate_path(target)?;

    if is_protected_system_path(&resolved_target) {
        return Err(CoreError::PathBoundary(format!(
            "Refused to create project inside protected system directory: {}",
            target.display()
        )));
    }
    if is_protected_internal_data_path(&resolved_target, &resolved_root, false) {
        return Err(CoreError::PathBoundary(format!(
            "Refused to create project inside protected LocalDev internal directory: {}",
            target.display()
        )));
    }

    // Check raw path segments for reparse points before comparing canonical paths so
    // junctions inside `<DataRoot>\projects\` are always caught explicitly.
    if projects_root.exists() {
        ensure_no_reparse_point_below(&resolved_root, &projects_root)?;
        ensure_no_reparse_point_below(&projects_root, target)?;
    }

    // Must reside STRICTLY inside `<data_root>\projects\` (not equal to `projects` itself).
    if normalize_path_key(&resolved_target) == normalize_path_key(&projects_root)
        || !is_within_normalized(&resolved_target, &projects_root)
    {
        return Err(CoreError::PathBoundary(format!(
            "New projects must be created inside {} (got {}).",
            projects_root.display(),
            resolved_target.display()
        )));
    }

    if target.symlink_metadata().is_ok() {
        if is_reparse_point(target)? {
            return Err(CoreError::PathBoundary(format!(
                "Refused to create project at symlink or reparse point: {}",
                target.display()
            )));
        }
        if !target.is_dir() {
            return Err(CoreError::PathBoundary(format!(
                "Target path exists and is not a directory: {}",
                target.display()
            )));
        }
        let mut entries = std::fs::read_dir(target).map_err(|source| CoreError::Io {
            path: target.display().to_string(),
            source,
        })?;
        if entries.next().is_some() {
            return Err(CoreError::PathBoundary(format!(
                "Refused to run create-project in non-empty directory (existing files are never overwritten): {}",
                target.display()
            )));
        }
    }

    Ok(resolved_target)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathWarnings {
    pub has_spaces: bool,
    pub exceeds_recommended_length: bool,
    pub in_program_files: bool,
}

/// Ownership and discovery marker persisted at `<DataRoot>\.localdev-root.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataRootMarker {
    pub schema: u32,
    pub root_id: String,
    pub created_at: String,
    pub app_version: String,
}

impl DataRootMarker {
    pub fn new(app_version: impl Into<String>, root_id: impl Into<String>) -> Self {
        Self {
            schema: DATA_ROOT_MARKER_SCHEMA_VERSION,
            root_id: root_id.into(),
            created_at: chrono::Utc::now().to_rfc3339(),
            app_version: app_version.into(),
        }
    }
}

/// Read-only inspection result for a candidate or configured Data Root path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataRootInspection {
    pub path: String,
    pub exists: bool,
    pub is_directory: bool,
    pub has_marker: bool,
    pub marker: Option<DataRootMarker>,
    pub marker_error: Option<String>,
    pub has_existing_layout: bool,
    pub detected_subdirs: Vec<String>,
    pub warnings: PathWarnings,
    pub valid: bool,
    pub validation_error: Option<String>,
}

/// Validates that `data_root` is safe to use as a LocalDev Studio Data Root.
/// Never creates or modifies directories.
pub fn validate_data_root_path(data_root: &Path) -> Result<PathBuf, CoreError> {
    let raw = data_root.to_string_lossy();
    if raw.trim().is_empty() || raw.contains('\0') || raw.contains('\r') || raw.contains('\n') {
        return Err(CoreError::Validation(
            "Data root must be a valid absolute Windows path (e.g., C:\\LocalDev).".into(),
        ));
    }
    if !data_root.is_absolute() {
        return Err(CoreError::Validation(
            "Data root must be a valid absolute Windows path (e.g., C:\\LocalDev).".into(),
        ));
    }
    let resolved_root = resolve_candidate_path(data_root).map_err(|_| {
        CoreError::Validation(
            "Data root cannot contain parent traversal ('..'), invalid characters, or dangling symlinks.".into(),
        )
    })?;
    if is_protected_system_path(&resolved_root) {
        return Err(CoreError::Validation(format!(
            "Data root cannot be a drive root or protected Windows system directory ({}).",
            resolved_root.display()
        )));
    }
    if let Some(meta_dir) = default_metadata_dir()
        && is_within_normalized(&resolved_root, &meta_dir)
    {
        return Err(CoreError::Validation(
            "Data root cannot reside inside the LocalDev Studio AppData metadata directory.".into(),
        ));
    }
    if data_root.symlink_metadata().is_ok() && is_reparse_point(data_root).unwrap_or(true) {
        return Err(CoreError::Validation(
            "Data root cannot be a symlink or Windows reparse point.".into(),
        ));
    }
    Ok(resolved_root)
}

/// Reads `<DataRoot>\.localdev-root.json` strictly without following reparse points.
/// Returns `Ok(None)` when the marker file does not exist.
pub fn read_data_root_marker(data_root: &Path) -> Result<Option<DataRootMarker>, CoreError> {
    let marker_path = data_root.join(DATA_ROOT_MARKER_FILENAME);
    let meta = match std::fs::symlink_metadata(&marker_path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(CoreError::Io {
                path: marker_path.display().to_string(),
                source,
            });
        }
    };
    if is_reparse_point(&marker_path)? {
        return Err(CoreError::PathBoundary(format!(
            "Refused symlink or reparse point marker file: {}",
            marker_path.display()
        )));
    }
    if !meta.is_file() {
        return Err(CoreError::Validation(format!(
            "Data root marker path exists but is not a regular file: {}",
            marker_path.display()
        )));
    }
    let raw = std::fs::read_to_string(&marker_path).map_err(|source| CoreError::Io {
        path: marker_path.display().to_string(),
        source,
    })?;
    let marker: DataRootMarker = serde_json::from_str(&raw).map_err(|e| {
        CoreError::Validation(format!(
            "Corrupt {DATA_ROOT_MARKER_FILENAME} at {}: {e}",
            marker_path.display()
        ))
    })?;
    if marker.schema != DATA_ROOT_MARKER_SCHEMA_VERSION {
        return Err(CoreError::Validation(format!(
            "Unsupported {DATA_ROOT_MARKER_FILENAME} schema {} (expected {DATA_ROOT_MARKER_SCHEMA_VERSION}).",
            marker.schema
        )));
    }
    if marker.root_id.trim().is_empty() {
        return Err(CoreError::Validation(format!(
            "Invalid {DATA_ROOT_MARKER_FILENAME}: root_id is empty."
        )));
    }
    Ok(Some(marker))
}

/// Ensures `<DataRoot>\.localdev-root.json` exists without ever overwriting an existing marker.
///
/// - If a valid marker already exists, returns it unchanged.
/// - If an existing marker is corrupt, unsupported, or a reparse point, returns an error rather
///   than overwriting it.
/// - Otherwise writes a new marker atomically via a sibling temp file + rename.
pub fn write_data_root_marker(
    data_root: &Path,
    app_version: &str,
    root_id: &str,
) -> Result<DataRootMarker, CoreError> {
    let resolved = validate_data_root_path(data_root)?;
    if !resolved.is_dir() {
        return Err(CoreError::Validation(format!(
            "Data root directory does not exist: {}",
            resolved.display()
        )));
    }
    if let Some(existing) = read_data_root_marker(&resolved)? {
        return Ok(existing);
    }

    let marker = DataRootMarker::new(app_version, root_id);
    let json = serde_json::to_string_pretty(&marker)?;
    let marker_path = resolved.join(DATA_ROOT_MARKER_FILENAME);
    let tmp_name = format!(
        ".localdev-root.tmp-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    );
    let tmp_path = resolved.join(tmp_name);
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|source| CoreError::Io {
                path: tmp_path.display().to_string(),
                source,
            })?;
        if let Err(source) = f.write_all(json.as_bytes()).and_then(|_| f.sync_all()) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(CoreError::Io {
                path: tmp_path.display().to_string(),
                source,
            });
        }
    }
    if let Err(source) = std::fs::rename(&tmp_path, &marker_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(CoreError::Io {
            path: marker_path.display().to_string(),
            source,
        });
    }
    Ok(marker)
}

/// Performs a strictly read-only inspection of a candidate or configured Data Root path.
/// Never creates, modifies, or deletes any files or directories.
pub fn inspect_data_root(data_root: &Path) -> DataRootInspection {
    let warnings = StoragePaths::inspect_path_warnings(data_root);
    let validation = validate_data_root_path(data_root);
    let (valid, validation_error) = match &validation {
        Ok(_) => (true, None),
        Err(e) => (false, Some(e.to_string())),
    };

    let sym_meta = std::fs::symlink_metadata(data_root).ok();
    let exists = sym_meta.is_some();
    let is_directory = sym_meta.as_ref().is_some_and(|m| m.is_dir())
        && !is_reparse_point(data_root).unwrap_or(false);

    let mut detected_subdirs = Vec::new();
    let mut marker = None;
    let mut marker_error = None;
    let mut has_marker = false;

    if is_directory {
        for sub in KNOWN_LAYOUT_SUBDIRS {
            if data_root.join(sub).is_dir() {
                detected_subdirs.push((*sub).to_string());
            }
        }
        match read_data_root_marker(data_root) {
            Ok(Some(m)) => {
                has_marker = true;
                marker = Some(m);
            }
            Ok(None) => {}
            Err(e) => {
                has_marker = true;
                marker_error = Some(e.to_string());
            }
        }
    } else if exists && !is_directory && validation_error.is_none() {
        return DataRootInspection {
            path: data_root.display().to_string(),
            exists,
            is_directory: false,
            has_marker: false,
            marker: None,
            marker_error: None,
            has_existing_layout: false,
            detected_subdirs,
            warnings,
            valid: false,
            validation_error: Some("Selected path exists but is not a directory.".into()),
        };
    }

    let has_existing_layout = !detected_subdirs.is_empty();

    DataRootInspection {
        path: data_root.display().to_string(),
        exists,
        is_directory,
        has_marker,
        marker,
        marker_error,
        has_existing_layout,
        detected_subdirs,
        warnings,
        valid,
        validation_error,
    }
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

    pub fn runtime_nginx_dir(&self) -> PathBuf {
        self.runtimes_dir().join("nginx")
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

    pub fn config_nginx_dir(&self) -> PathBuf {
        self.config_dir().join("nginx")
    }

    pub fn config_nginx_sites_dir(&self) -> PathBuf {
        self.config_nginx_dir().join("sites")
    }

    pub fn nginx_cache_dir(&self) -> PathBuf {
        self.data_root.join("cache").join("nginx")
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

    pub fn nginx_logs_dir(&self) -> PathBuf {
        self.logs_dir().join("nginx")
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

    /// Idempotently creates only the replaceable app metadata directory (`%LOCALAPPDATA%\LocalDevStudio\`).
    /// Never creates or touches the user Data Root.
    pub fn ensure_metadata_dir(&self) -> Result<(), CoreError> {
        std::fs::create_dir_all(&self.metadata_dir).map_err(|source| CoreError::Io {
            path: self.metadata_dir.display().to_string(),
            source,
        })
    }

    /// Idempotently creates the LocalDev directory structure.
    /// Never modifies, truncates, or deletes existing files.
    pub fn ensure_layout(&self) -> Result<(), CoreError> {
        let dirs = [
            self.metadata_dir.clone(),
            self.runtime_php_dir(),
            self.runtime_apache_dir(),
            self.runtime_nginx_dir(),
            self.runtime_mysql_dir(),
            self.runtime_composer_dir(),
            self.runtime_ca_dir(),
            self.mysql_data_dir(),
            self.config_apache_dir(),
            self.config_apache_vhosts_dir(),
            self.config_apache_custom_dir(),
            self.config_nginx_dir(),
            self.config_nginx_sites_dir(),
            self.apache_htdocs_dir(),
            self.apache_run_dir(),
            self.nginx_cache_dir(),
            self.config_php_dir(),
            self.config_mysql_dir(),
            self.config_composer_dir(),
            self.backups_mysql_dir(),
            self.backups_config_dir(),
            self.backups_hosts_dir(),
            self.app_logs_dir(),
            self.apache_logs_dir(),
            self.nginx_logs_dir(),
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

        // Reject reparse points / dangling symlinks at any existing segment below `base`
        // (checked via symlink_metadata so dangling junctions are never climbed past).
        let joined_base_key = normalize_path_key(base);
        let norm_base_key = normalize_path_key(&norm_base);
        let mut check_seg = joined.as_path();
        loop {
            let key = normalize_path_key(check_seg);
            if key == joined_base_key || key == norm_base_key {
                break;
            }
            if check_seg.symlink_metadata().is_ok() && is_reparse_point(check_seg)? {
                return Err(CoreError::PathBoundary(format!(
                    "Symlink or reparse point is not allowed: {}",
                    check_seg.display()
                )));
            }
            match check_seg.parent() {
                Some(p) => check_seg = p,
                None => break,
            }
        }

        let norm_target = if joined.symlink_metadata().is_ok() {
            if is_reparse_point(&joined)? {
                return Err(CoreError::PathBoundary(format!(
                    "Symlink or reparse point is not allowed: {}",
                    joined.display()
                )));
            }
            joined.canonicalize().map_err(|source| CoreError::Io {
                path: joined.display().to_string(),
                source,
            })?
        } else {
            // Walk up to the nearest existing ancestor (stopping at dangling symlinks!)
            // and verify it stays inside base.
            let mut ancestor = joined.as_path();
            let mut remainder = Vec::new();
            while ancestor.symlink_metadata().is_err() {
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
            if is_reparse_point(ancestor)? {
                return Err(CoreError::PathBoundary(format!(
                    "Symlink or reparse point is not allowed: {}",
                    ancestor.display()
                )));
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

    #[test]
    fn validates_new_projects_strictly_inside_data_root_projects() {
        let tmp = tempfile::tempdir().unwrap();
        let meta = tmp.path().join("meta");
        let data = tmp.path().join("data_root");
        let paths = StoragePaths::new(meta, data).unwrap();
        paths.ensure_layout().unwrap();

        // Normal & nested project paths inside `<DataRoot>\projects\` succeed.
        let fresh = paths.default_projects_dir().join("blog");
        let resolved = validate_new_project_dir_in_data_root(&fresh, paths.data_root()).unwrap();
        assert!(resolved.ends_with(r"projects\blog"));

        let nested = paths.default_projects_dir().join("client-a").join("api");
        assert!(validate_new_project_dir_in_data_root(&nested, paths.data_root()).is_ok());

        // Existing empty directory succeeds.
        let empty = paths.default_projects_dir().join("empty-app");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(validate_new_project_dir_in_data_root(&empty, paths.data_root()).is_ok());

        // Existing non-empty directory is rejected without touching its contents.
        let existing = paths.default_projects_dir().join("existing-app");
        std::fs::create_dir_all(&existing).unwrap();
        std::fs::write(existing.join("artisan"), "keep").unwrap();
        assert!(validate_new_project_dir_in_data_root(&existing, paths.data_root()).is_err());
        assert_eq!(
            std::fs::read_to_string(existing.join("artisan")).unwrap(),
            "keep"
        );

        // DataRoot itself, projects root itself, internal dirs, www, metadata dir, and outside dirs rejected.
        let mut rejected = vec![
            paths.data_root().to_path_buf(),
            paths.default_projects_dir(),
            paths.mysql_data_dir().join("evil"),
            paths.runtime_php_dir().join("evil"),
            paths.backups_dir().join("evil"),
            paths.app_logs_dir().join("evil"),
            paths.config_apache_dir().join("evil"),
            paths.cache_ipc_dir().join("evil"),
            paths.apache_htdocs_dir().join("evil"),
            tmp.path().join("outside-app"),
            paths.default_projects_dir().join("..").join("escape"),
            PathBuf::from(r"C:\Windows\Temp\proj"),
            PathBuf::from("relative/proj"),
        ];
        if let Some(meta_dir) = default_metadata_dir() {
            rejected.push(meta_dir.join("evil-proj"));
        }
        for bad in rejected {
            assert!(
                validate_new_project_dir_in_data_root(&bad, paths.data_root()).is_err(),
                "Expected rejection for {}",
                bad.display()
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn rejects_windows_junction_escaping_projects_root() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data_root");
        let outside = tmp.path().join("outside_secret");
        std::fs::create_dir_all(&outside).unwrap();
        let paths = StoragePaths::new(tmp.path().join("meta"), data).unwrap();
        paths.ensure_layout().unwrap();

        let junction = paths.default_projects_dir().join("junc-escape");
        let status = std::process::Command::new("cmd.exe")
            .args([
                "/c",
                "mklink",
                "/J",
                &junction.display().to_string(),
                &outside.display().to_string(),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("create junction via mklink /J");
        assert!(status.success(), "mklink /J failed");

        assert!(validate_new_project_dir_in_data_root(&junction, paths.data_root()).is_err());
        assert!(
            validate_new_project_dir_in_data_root(&junction.join("nested"), paths.data_root())
                .is_err()
        );

        // Clean up junction without deleting `outside`.
        let _ = std::fs::remove_dir(&junction);
        assert!(outside.is_dir());
    }

    #[cfg(windows)]
    #[test]
    fn rejects_dangling_junction_in_ensure_within_and_resolve_candidate_path() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("base");
        let outside_target = tmp.path().join("temp_outside_target");
        let dangling_junc = base.join("dangling_link");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&outside_target).unwrap();

        let status = std::process::Command::new("cmd.exe")
            .args([
                "/C",
                "mklink",
                "/J",
                &dangling_junc.display().to_string(),
                &outside_target.display().to_string(),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J failed");

        // Remove the target so `dangling_link` becomes a dangling junction
        // (`exists()` == false, `symlink_metadata()` == Ok with REPARSE_POINT).
        std::fs::remove_dir(&outside_target).unwrap();
        assert!(!dangling_junc.exists());
        assert!(dangling_junc.symlink_metadata().is_ok());

        let r1 = resolve_candidate_path(&dangling_junc);
        let r2 = resolve_candidate_path(&dangling_junc.join("child"));
        let r3 = StoragePaths::ensure_within(&base, &dangling_junc);
        let r4 = StoragePaths::ensure_within(&base, &dangling_junc.join("nested.txt"));

        let _ = std::fs::remove_dir(&dangling_junc);

        assert!(
            r1.is_err(),
            "resolve_candidate_path must reject dangling junction"
        );
        assert!(
            r2.is_err(),
            "resolve_candidate_path must reject child under dangling junction"
        );
        assert!(r3.is_err(), "ensure_within must reject dangling junction");
        assert!(
            r4.is_err(),
            "ensure_within must reject child under dangling junction"
        );
    }

    #[test]
    fn data_root_marker_is_idempotent_and_refuses_corrupt_overwrite() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("my_localdev");
        let missing = inspect_data_root(&data);
        assert!(missing.valid);
        assert!(!missing.exists);
        assert!(!missing.has_marker);
        assert!(!missing.has_existing_layout);
        // Read-only guarantee: inspect_data_root must NOT create the directory.
        assert!(!data.exists());

        std::fs::create_dir_all(data.join("runtimes")).unwrap();
        let existing = inspect_data_root(&data);
        assert!(existing.valid);
        assert!(existing.exists);
        assert!(existing.is_directory);
        assert!(!existing.has_marker);
        assert!(existing.has_existing_layout);
        assert_eq!(existing.detected_subdirs, vec!["runtimes"]);

        let m1 = write_data_root_marker(&data, "0.1.0", "root-id-1").unwrap();
        assert_eq!(m1.schema, DATA_ROOT_MARKER_SCHEMA_VERSION);
        assert_eq!(m1.root_id, "root-id-1");

        // Second call must preserve existing root_id and created_at without overwriting.
        let m2 = write_data_root_marker(&data, "0.2.0", "root-id-2").unwrap();
        assert_eq!(m2, m1);

        let inspected = inspect_data_root(&data);
        assert!(inspected.has_marker);
        assert_eq!(inspected.marker, Some(m1));
        assert!(inspected.marker_error.is_none());

        // Corrupt marker must be reported and NEVER overwritten.
        let corrupt_root = tmp.path().join("corrupt_root");
        std::fs::create_dir_all(&corrupt_root).unwrap();
        std::fs::write(corrupt_root.join(DATA_ROOT_MARKER_FILENAME), "{bad json").unwrap();
        let bad = inspect_data_root(&corrupt_root);
        assert!(bad.has_marker);
        assert!(bad.marker_error.is_some());
        assert!(write_data_root_marker(&corrupt_root, "0.1.0", "root-id-3").is_err());
        assert_eq!(
            std::fs::read_to_string(corrupt_root.join(DATA_ROOT_MARKER_FILENAME)).unwrap(),
            "{bad json"
        );
    }
}
