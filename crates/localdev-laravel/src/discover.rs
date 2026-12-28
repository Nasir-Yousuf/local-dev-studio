use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use localdev_apache::validate_document_root;
use localdev_core::ProjectHealthStatus;
use localdev_core::paths::{
    ensure_no_reparse_point_below, is_protected_system_path, is_reparse_point,
    is_within_normalized, normalize_path_key, resolve_candidate_path,
};
use serde_json::Value;

use crate::env_file::EnvDocument;
use crate::error::LaravelError;
use crate::model::{DatabaseIndicators, ProjectDiscoveryReport};

const MAX_COMPOSER_JSON_BYTES: u64 = 2 * 1024 * 1024;
const MAX_COMPOSER_LOCK_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ENV_BYTES: u64 = 512 * 1024;

fn read_bounded_utf8_no_reparse(path: &Path, max_bytes: u64) -> Result<String, LaravelError> {
    if is_reparse_point(path).map_err(|e| LaravelError::UnsafePath(e.to_string()))? {
        return Err(LaravelError::UnsafePath(format!(
            "Refused to follow symlink or reparse point: {}",
            path.display()
        )));
    }
    let meta = fs::symlink_metadata(path).map_err(|source| LaravelError::Io {
        path: path.display().to_string(),
        source,
    })?;
    if !meta.is_file() {
        return Err(LaravelError::InvalidProject(format!(
            "Expected regular file: {}",
            path.display()
        )));
    }
    if meta.len() > max_bytes {
        return Err(LaravelError::InvalidProject(format!(
            "File exceeds safe inspection limit ({} bytes > {max_bytes}): {}",
            meta.len(),
            path.display()
        )));
    }
    let f = File::open(path).map_err(|source| LaravelError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut buf = Vec::with_capacity(meta.len().min(65_536) as usize);
    f.take(max_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|source| LaravelError::Io {
            path: path.display().to_string(),
            source,
        })?;
    if buf.len() as u64 > max_bytes {
        return Err(LaravelError::InvalidProject(format!(
            "File grew beyond safe inspection limit: {}",
            path.display()
        )));
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn check_artisan_signature(path: &Path) -> Result<bool, LaravelError> {
    if is_reparse_point(path).map_err(|e| LaravelError::UnsafePath(e.to_string()))? {
        return Err(LaravelError::UnsafePath(format!(
            "Refused to follow symlink or reparse point: {}",
            path.display()
        )));
    }
    let mut f = File::open(path).map_err(|source| LaravelError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut head = [0u8; 256];
    let n = f.read(&mut head).map_err(|source| LaravelError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let text = String::from_utf8_lossy(&head[..n]);
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    Ok(trimmed.starts_with("#!/usr/bin/env php")
        || trimmed.starts_with("#!")
        || trimmed.starts_with("<?php"))
}

fn extract_require_fields(
    composer_val: &Value,
) -> (Option<String>, Option<String>, Vec<String>, Option<String>) {
    let req = composer_val.get("require").and_then(Value::as_object);
    let laravel_req = req
        .and_then(|m| m.get("laravel/framework"))
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let php_req = req
        .and_then(|m| m.get("php"))
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let composer_rt = req
        .and_then(|m| m.get("composer-runtime-api"))
        .and_then(Value::as_str)
        .map(ToString::to_string);

    let mut exts = Vec::new();
    if let Some(m) = req {
        for key in m.keys() {
            if let Some(ext) = key.strip_prefix("ext-")
                && !ext.is_empty()
            {
                exts.push(ext.to_ascii_lowercase());
            }
        }
    }
    exts.sort();
    exts.dedup();
    (laravel_req, php_req, exts, composer_rt)
}

fn extract_lock_metadata(lock_val: &Value) -> (Option<String>, Option<String>) {
    let installed_ver = lock_val
        .get("packages")
        .and_then(Value::as_array)
        .and_then(|pkgs| {
            pkgs.iter()
                .find(|p| p.get("name").and_then(Value::as_str) == Some("laravel/framework"))
        })
        .and_then(|p| p.get("version").and_then(Value::as_str))
        .map(ToString::to_string);
    let platform_php = lock_val
        .get("platform")
        .and_then(Value::as_object)
        .and_then(|m| m.get("php"))
        .and_then(Value::as_str)
        .map(ToString::to_string);
    (installed_ver, platform_php)
}

fn extract_non_secret_db_indicators(doc: &EnvDocument) -> (DatabaseIndicators, bool) {
    let conn = doc.get_value("DB_CONNECTION");
    let host = doc.get_value("DB_HOST");
    let port = doc.get_value("DB_PORT");
    let db = doc.get_value("DB_DATABASE");
    let user = doc.get_value("DB_USERNAME");
    let has_password = doc
        .get_value("DB_PASSWORD")
        .is_some_and(|v| !v.trim().is_empty());
    let has_app_key = doc
        .get_value("APP_KEY")
        .is_some_and(|v| !v.trim().is_empty());
    let is_mysql_like = conn
        .as_deref()
        .is_some_and(|c| matches!(c.to_ascii_lowercase().as_str(), "mysql" | "mariadb"));

    (
        DatabaseIndicators {
            connection: conn,
            host,
            port,
            database: db,
            username: user,
            has_password,
            is_mysql_like,
        },
        has_app_key,
    )
}

fn suggested_project_name(root: &Path) -> String {
    root.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Laravel Project")
        .to_string()
}

/// Strictly read-only discovery & validation of a candidate Laravel project directory.
/// - Never executes PHP, Composer, or Artisan code.
/// - Never modifies, creates, or deletes any file in the target directory.
/// - Never exposes `.env` secret values (`DB_PASSWORD`, `APP_KEY`, tokens) in its output.
pub fn discover_laravel_project(
    candidate_dir: &Path,
    data_root: Option<&Path>,
) -> Result<ProjectDiscoveryReport, LaravelError> {
    let resolved = resolve_candidate_path(candidate_dir)
        .map_err(|e| LaravelError::UnsafePath(e.to_string()))?;

    if is_protected_system_path(&resolved) {
        return Err(LaravelError::UnsafePath(format!(
            "Refused to inspect protected OS directory: {}",
            candidate_dir.display()
        )));
    }
    if candidate_dir.symlink_metadata().is_ok()
        && is_reparse_point(candidate_dir).map_err(|e| LaravelError::UnsafePath(e.to_string()))?
    {
        return Err(LaravelError::UnsafePath(format!(
            "Refused to follow symlink or reparse point: {}",
            candidate_dir.display()
        )));
    }
    if let Some(root) = data_root
        && is_within_normalized(candidate_dir, root)
    {
        let resolved_root =
            resolve_candidate_path(root).map_err(|e| LaravelError::UnsafePath(e.to_string()))?;
        ensure_no_reparse_point_below(&resolved_root, candidate_dir)
            .map_err(|e| LaravelError::UnsafePath(e.to_string()))?;
    }

    let canon_key = normalize_path_key(&resolved);
    let suggested_name = suggested_project_name(&resolved);

    if !resolved.exists() {
        return Ok(ProjectDiscoveryReport {
            root_path: resolved.display().to_string(),
            canonical_root_key: canon_key,
            suggested_name,
            is_laravel_project: false,
            has_composer_json: false,
            composer_json_valid: false,
            has_composer_lock: false,
            has_artisan: false,
            artisan_signature_valid: false,
            has_vendor_autoload: false,
            has_public_dir: false,
            has_public_index: false,
            has_env_file: false,
            has_env_example: false,
            has_app_key: false,
            has_storage_logs_dir: false,
            has_bootstrap_app: false,
            has_legacy_http_kernel: false,
            laravel_requirement: None,
            laravel_installed_version: None,
            php_requirement: None,
            php_lock_requirement: None,
            required_extensions: vec![],
            composer_runtime_requirement: None,
            apache_document_root: None,
            apache_docroot_compatible: false,
            apache_docroot_note: Some("Project directory does not exist.".into()),
            database: DatabaseIndicators::default(),
            health_status: ProjectHealthStatus::DirectoryMissing,
            warnings: vec![],
            issues: vec!["Project directory does not exist.".into()],
        });
    }

    if !resolved.is_dir() {
        return Err(LaravelError::InvalidProject(format!(
            "Target path is not a directory: {}",
            resolved.display()
        )));
    }

    let mut warnings = Vec::new();
    let mut issues = Vec::new();

    // 1. Inspect composer.json (strict JSON parse, never trust filename alone).
    let composer_path = resolved.join("composer.json");
    let has_composer_json = composer_path.symlink_metadata().is_ok();
    let mut composer_json_valid = false;
    let mut laravel_requirement = None;
    let mut php_requirement = None;
    let mut required_extensions = Vec::new();
    let mut composer_runtime_requirement = None;

    if has_composer_json {
        match read_bounded_utf8_no_reparse(&composer_path, MAX_COMPOSER_JSON_BYTES) {
            Ok(raw) => match serde_json::from_str::<Value>(&raw) {
                Ok(val) if val.is_object() => {
                    composer_json_valid = true;
                    let (lr, pr, exts, cr) = extract_require_fields(&val);
                    laravel_requirement = lr;
                    php_requirement = pr;
                    required_extensions = exts;
                    composer_runtime_requirement = cr;
                }
                Ok(_) => issues.push("composer.json root value must be a JSON object.".into()),
                Err(e) => issues.push(format!("composer.json is malformed JSON: {e}")),
            },
            Err(e) => issues.push(e.to_string()),
        }
    } else {
        issues.push("Missing composer.json.".into());
    }

    // 2. Inspect artisan signature (never execute it!).
    let artisan_path = resolved.join("artisan");
    let has_artisan = artisan_path.symlink_metadata().is_ok();
    let artisan_signature_valid = if has_artisan {
        match check_artisan_signature(&artisan_path) {
            Ok(valid) => {
                if !valid {
                    warnings.push(
                        "artisan file exists but does not begin with a PHP shebang or '<?php'."
                            .into(),
                    );
                }
                valid
            }
            Err(e) => {
                issues.push(e.to_string());
                false
            }
        }
    } else {
        issues.push("Missing artisan file.".into());
        false
    };

    // 3. Inspect composer.lock for exact installed Laravel & platform requirements.
    let lock_path = resolved.join("composer.lock");
    let has_composer_lock = lock_path.symlink_metadata().is_ok();
    let mut laravel_installed_version = None;
    let mut php_lock_requirement = None;
    if has_composer_lock {
        match read_bounded_utf8_no_reparse(&lock_path, MAX_COMPOSER_LOCK_BYTES) {
            Ok(raw) => match serde_json::from_str::<Value>(&raw) {
                Ok(val) => {
                    let (lv, pv) = extract_lock_metadata(&val);
                    laravel_installed_version = lv;
                    php_lock_requirement = pv;
                }
                Err(e) => warnings.push(format!("composer.lock could not be parsed: {e}")),
            },
            Err(e) => warnings.push(format!("composer.lock skipped: {e}")),
        }
    }

    // 4. Inspect structural directories/files (without executing or modifying anything).
    let has_vendor_autoload = resolved.join("vendor").join("autoload.php").is_file();
    let public_dir = resolved.join("public");
    let has_public_dir = public_dir.is_dir();
    let has_public_index = public_dir.join("index.php").is_file();
    let has_env_example = resolved.join(".env.example").is_file();
    let has_storage_logs_dir = resolved.join("storage").join("logs").is_dir();
    let has_bootstrap_app = resolved.join("bootstrap").join("app.php").is_file();
    let has_legacy_http_kernel = resolved
        .join("app")
        .join("Http")
        .join("Kernel.php")
        .is_file();

    // 5. Inspect .env presence and NON-SECRET indicators only.
    let env_path = resolved.join(".env");
    let has_env_file = env_path.symlink_metadata().is_ok();
    let mut database = DatabaseIndicators::default();
    let mut has_app_key = false;
    if has_env_file {
        match read_bounded_utf8_no_reparse(&env_path, MAX_ENV_BYTES) {
            Ok(raw) => {
                let doc = EnvDocument::parse(&raw);
                let (db_ind, app_key_ok) = extract_non_secret_db_indicators(&doc);
                database = db_ind;
                has_app_key = app_key_ok;
            }
            Err(e) => warnings.push(format!(".env could not be read safely: {e}")),
        }
    }

    // 6. Validate Apache document root compatibility (reuses `localdev-apache`).
    let (apache_document_root, apache_docroot_compatible, apache_docroot_note) = if has_public_dir {
        let effective_root = data_root.unwrap_or(&resolved);
        match validate_document_root(&public_dir, effective_root) {
            Ok(canon_pub) => {
                if has_public_index {
                    (
                        Some(canon_pub.display().to_string()),
                        true,
                        Some(
                            "public/ directory and index.php ready for Apache VirtualHost.".into(),
                        ),
                    )
                } else {
                    warnings.push("public/ exists but public/index.php is missing.".into());
                    (
                        Some(canon_pub.display().to_string()),
                        false,
                        Some("public/index.php is missing.".into()),
                    )
                }
            }
            Err(e) => (None, false, Some(e.to_string())),
        }
    } else {
        issues.push("Missing public/ document root directory.".into());
        (
            None,
            false,
            Some("Missing public/ directory (Apache must not expose the project root).".into()),
        )
    };

    // Require BOTH valid composer.json referencing `laravel/framework` AND a valid `artisan`.
    let is_laravel_project = composer_json_valid
        && (laravel_requirement.is_some() || laravel_installed_version.is_some())
        && has_artisan
        && artisan_signature_valid;

    if composer_json_valid && laravel_requirement.is_none() && laravel_installed_version.is_none() {
        issues.push("composer.json does not require 'laravel/framework'.".into());
    }

    let health_status = if !is_laravel_project {
        ProjectHealthStatus::InvalidProject
    } else if !has_vendor_autoload {
        warnings.push("vendor/autoload.php missing — run Composer install.".into());
        ProjectHealthStatus::IncompleteInstall
    } else if !has_env_file {
        warnings.push(".env file missing — copy from .env.example after review.".into());
        ProjectHealthStatus::MissingEnv
    } else if !has_app_key {
        warnings.push("APP_KEY is empty — run artisan key:generate.".into());
        ProjectHealthStatus::MissingAppKey
    } else {
        ProjectHealthStatus::Healthy
    };

    Ok(ProjectDiscoveryReport {
        root_path: resolved.display().to_string(),
        canonical_root_key: canon_key,
        suggested_name,
        is_laravel_project,
        has_composer_json,
        composer_json_valid,
        has_composer_lock,
        has_artisan,
        artisan_signature_valid,
        has_vendor_autoload,
        has_public_dir,
        has_public_index,
        has_env_file,
        has_env_example,
        has_app_key,
        has_storage_logs_dir,
        has_bootstrap_app,
        has_legacy_http_kernel,
        laravel_requirement,
        laravel_installed_version,
        php_requirement,
        php_lock_requirement,
        required_extensions,
        composer_runtime_requirement,
        apache_document_root,
        apache_docroot_compatible,
        apache_docroot_note,
        database,
        health_status,
        warnings,
        issues,
    })
}

/// Scans immediate subdirectories of `projects_root` (one level deep) read-only,
/// skipping symlinks/junctions and returning only discovered Laravel projects.
pub fn scan_projects_directory(
    projects_root: &Path,
    data_root: Option<&Path>,
) -> Result<Vec<ProjectDiscoveryReport>, LaravelError> {
    if !projects_root.is_dir() {
        return Ok(Vec::new());
    }
    if is_reparse_point(projects_root).map_err(|e| LaravelError::UnsafePath(e.to_string()))? {
        return Err(LaravelError::UnsafePath(format!(
            "Refused to scan symlink or reparse point directory: {}",
            projects_root.display()
        )));
    }

    let mut candidates: Vec<PathBuf> = fs::read_dir(projects_root)
        .map_err(|source| LaravelError::Io {
            path: projects_root.display().to_string(),
            source,
        })?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.symlink_metadata().is_ok() && !is_reparse_point(p).unwrap_or(true) && p.is_dir()
        })
        .collect();
    candidates.sort();

    let mut reports = Vec::new();
    for dir in candidates {
        if let Ok(report) = discover_laravel_project(&dir, data_root)
            && report.is_laravel_project
        {
            reports.push(report);
        }
    }
    Ok(reports)
}
