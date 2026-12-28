use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use localdev_core::{MetadataDb, StoragePaths, VirtualHostDbRow};
use localdev_php::PhpBuildInfo;
use serde::{Deserialize, Serialize};

use crate::config::{
    httpd_conf_includes_fcgid, managed_fcgid_conf_path, managed_httpd_conf_path, run_httpd_check,
    validate_document_root,
};
use crate::detect::strip_verbatim_path;
use crate::error::ApacheError;
use crate::fastcgi::{
    default_fcgid_max_requests, format_apache_path, render_dotenv_deny_block,
    render_fcgid_cmd_options, render_php_deny_block, render_php_non_exec_deny_block,
    validate_fastcgi_integration,
};
use crate::model::ApacheBuildInfo;

const MAX_VHOST_BACKUPS: usize = 20;
const ALLOWED_ALLOW_OVERRIDE: &[&str] = &["None", "All", "FileInfo", "AuthConfig", "Indexes"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualHostSpec {
    pub id: String,
    pub project_id: Option<String>,
    pub server_name: String,
    pub document_root: String,
    pub port: u16,
    pub php_runtime_id: Option<String>,
    pub allow_override: String,
    pub enable_directory_listing: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualHostApplyResult {
    pub row: VirtualHostDbRow,
    pub backup_path: Option<String>,
    pub validation_syntax: String,
    pub validation_vhosts: String,
}

/// Strictly validates a VirtualHost ID used as a filename stem inside `config/apache/vhosts/`.
pub fn validate_vhost_id(id: &str) -> Result<String, ApacheError> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
        || trimmed.starts_with('-')
    {
        return Err(ApacheError::Validation(format!(
            "Invalid VirtualHost id '{id}'. Use 1-64 lowercase letters, digits, '-' or '_'."
        )));
    }
    Ok(trimmed.to_string())
}

/// Strictly validates a local VirtualHost ServerName (e.g. `myapp.test`, `localhost`, `api.local.test`).
/// Rejects wildcards, spaces, ports, quotes, CRLF, leading/trailing dots/hyphens, and invalid labels.
pub fn validate_server_name(raw: &str) -> Result<String, ApacheError> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.len() > 253 {
        return Err(ApacheError::Validation(format!(
            "Invalid ServerName '{raw}': must be between 1 and 253 characters."
        )));
    }
    if lower.starts_with('.') || lower.ends_with('.') || lower.contains("..") {
        return Err(ApacheError::Validation(format!(
            "Invalid ServerName '{raw}': malformed domain dots."
        )));
    }
    for label in lower.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(ApacheError::Validation(format!(
                "Invalid ServerName '{raw}': each label must be 1-63 characters."
            )));
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err(ApacheError::Validation(format!(
                "Invalid ServerName '{raw}': labels cannot start or end with '-'."
            )));
        }
        if !label
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(ApacheError::Validation(format!(
                "Invalid ServerName '{raw}': disallowed character in DNS label '{label}'."
            )));
        }
    }
    Ok(lower)
}

pub fn vhost_conf_path(
    paths: &StoragePaths,
    id: &str,
    enabled: bool,
) -> Result<PathBuf, ApacheError> {
    let valid_id = validate_vhost_id(id)?;
    let filename = if enabled {
        format!("{valid_id}.conf")
    } else {
        format!("{valid_id}.conf.disabled")
    };
    let path =
        StoragePaths::ensure_within(&paths.config_apache_vhosts_dir(), Path::new(&filename))?;
    Ok(strip_verbatim_path(&path))
}

fn backup_vhost_file(
    paths: &StoragePaths,
    id: &str,
    path: &Path,
) -> Result<Option<PathBuf>, ApacheError> {
    if !path.is_file() {
        return Ok(None);
    }
    let backup_dir = paths.backups_config_dir().join("apache").join("vhosts");
    fs::create_dir_all(&backup_dir).map_err(|source| ApacheError::Io {
        path: backup_dir.display().to_string(),
        source,
    })?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let dest = backup_dir.join(format!("{id}.conf.{stamp}.bak"));
    fs::copy(path, &dest).map_err(|source| ApacheError::Io {
        path: dest.display().to_string(),
        source,
    })?;

    let prefix = format!("{id}.conf.");
    if let Ok(entries) = fs::read_dir(&backup_dir) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".bak"))
            })
            .collect();
        files.sort();
        if files.len() > MAX_VHOST_BACKUPS {
            let remove_count = files.len() - MAX_VHOST_BACKUPS;
            for old in files.into_iter().take(remove_count) {
                let _ = fs::remove_file(old);
            }
        }
    }
    Ok(Some(dest))
}

fn write_atomic_vhost(target: &Path, content: &str) -> Result<(), ApacheError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|source| ApacheError::Io {
            path: parent.display().to_string(),
            source,
        })?;
    }
    let tmp = target.with_extension("conf.localdev.tmp");
    {
        let mut f = File::create(&tmp).map_err(|source| ApacheError::Io {
            path: tmp.display().to_string(),
            source,
        })?;
        f.write_all(content.as_bytes())
            .map_err(|source| ApacheError::Io {
                path: tmp.display().to_string(),
                source,
            })?;
        f.sync_all().map_err(|source| ApacheError::Io {
            path: tmp.display().to_string(),
            source,
        })?;
    }
    if let Err(source) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(ApacheError::Io {
            path: target.display().to_string(),
            source,
        });
    }
    Ok(())
}

/// Checks whether any other enabled VirtualHost already binds the same `php-cgi.exe` path
/// to a different `PHPRC=` directory (which would collide inside `mod_fcgid`'s process class).
pub fn detect_fcgid_phprc_collision(
    vhosts_dir: &Path,
    exclude_id: &str,
    php_cgi_apache: &str,
    phprc_apache: &str,
) -> Option<String> {
    let Ok(entries) = fs::read_dir(vhosts_dir) else {
        return None;
    };
    let target_cmd = format!("FcgidCmdOptions \"{php_cgi_apache}\"").to_ascii_lowercase();
    let target_phprc = format!("PHPRC={phprc_apache}").to_ascii_lowercase();
    let exclude_name = format!("{exclude_id}.conf");

    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.ends_with(".conf") || name.eq_ignore_ascii_case(&exclude_name) || !path.is_file() {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let lower = content.to_ascii_lowercase();
        if !lower.contains(&target_cmd) {
            continue;
        }
        // Extract PHPRC=... within that vhost file and flag mismatch.
        if let Some(idx) = lower.find("initialenv \"phprc=") {
            let rest = &content[idx + "InitialEnv \"PHPRC=".len()..];
            let end = rest.find('"').unwrap_or(rest.len());
            let found = format!("PHPRC={}", &rest[..end]).to_ascii_lowercase();
            if found != target_phprc {
                return Some(name.to_string());
            }
        }
    }
    None
}

/// Renders a single isolated Apache `<VirtualHost>` configuration file.
/// Enforces strict server name validation, document root boundary checks, disabled directory
/// listings by default, fail-closed `.env`/PHP source protection (never wrapped in `<IfModule>`),
/// and complete `FcgidCmdOptions` environment setup when PHP NTS x64 FastCGI is attached.
/// Never modifies the Windows hosts file.
pub fn render_vhost_conf(
    paths: &StoragePaths,
    spec: &VirtualHostSpec,
    apache_info: &ApacheBuildInfo,
    php_info: Option<&PhpBuildInfo>,
    fcgid_override: Option<&Path>,
) -> Result<(String, PathBuf), ApacheError> {
    let valid_id = validate_vhost_id(&spec.id)?;
    let server_name = validate_server_name(&spec.server_name)?;
    if spec.port == 0 {
        return Err(ApacheError::Validation(
            "VirtualHost port must be between 1 and 65535.".into(),
        ));
    }
    if !ALLOWED_ALLOW_OVERRIDE.contains(&spec.allow_override.as_str()) {
        return Err(ApacheError::Validation(format!(
            "Unsupported AllowOverride value '{}'.",
            spec.allow_override
        )));
    }
    let canon_doc = validate_document_root(Path::new(&spec.document_root), paths.data_root())?;
    let doc_root_apache = format_apache_path(&canon_doc)?;
    let logs_dir = format_apache_path(&paths.apache_logs_dir())?;
    let options_line = if spec.enable_directory_listing {
        "Options +Indexes +FollowSymLinks"
    } else {
        "Options -Indexes +FollowSymLinks"
    };
    let dotenv_deny = render_dotenv_deny_block("    ");

    let php_block = if let Some(php) = php_info {
        let report = validate_fastcgi_integration(apache_info, fcgid_override, php);
        if !report.compatible {
            return Err(ApacheError::FastCgiIncompatible(report.errors.join(" ")));
        }
        let php_cgi = report.php_cgi_exe.ok_or_else(|| {
            ApacheError::FastCgiIncompatible("Validated PHP FastCGI executable missing.".into())
        })?;
        let php_cgi_path = Path::new(&php_cgi);
        let php_cgi_apache = format_apache_path(php_cgi_path)?;
        let php_dir_apache = php_cgi_path
            .parent()
            .ok_or_else(|| ApacheError::FastCgiIncompatible("Invalid php-cgi.exe parent.".into()))
            .and_then(format_apache_path)?;
        let ini_dir = php
            .managed_ini
            .as_deref()
            .or(php.loaded_ini.as_deref())
            .and_then(|p| Path::new(p).parent())
            .or_else(|| Path::new(&php.executable_path).parent())
            .ok_or_else(|| ApacheError::FastCgiIncompatible("Invalid PHPRC directory.".into()))?;
        let phprc_apache = format_apache_path(ini_dir)?;

        if let Some(conflict_file) = detect_fcgid_phprc_collision(
            &paths.config_apache_vhosts_dir(),
            &valid_id,
            &php_cgi_apache,
            &phprc_apache,
        ) {
            return Err(ApacheError::FastCgiIncompatible(format!(
                "PHPRC collision: '{conflict_file}' already binds '{php_cgi_apache}' to a different PHPRC directory. \
                 Use a shared php.ini per PHP runtime."
            )));
        }

        let cmd_opts = render_fcgid_cmd_options(
            &php_cgi_apache,
            &php_dir_apache,
            &phprc_apache,
            default_fcgid_max_requests(),
        )?;
        let non_exec_deny = render_php_non_exec_deny_block("    ");
        // Deliberately NOT wrapped in `<IfModule fcgid_module>`: fail closed during `httpd.exe -t`
        // if mod_fcgid is not loaded rather than silently serving `.php` files as plaintext.
        format!(
            "\r\n{non_exec_deny}\
             {cmd_opts}\
                 <FilesMatch \"\\.(?i:php[0-9]?|phtml)$\">\r\n\
                     SetHandler fcgid-script\r\n\
                     Options +ExecCGI\r\n\
                     FcgidWrapper \"{php_cgi_apache}\" .php\r\n\
                     FcgidWrapper \"{php_cgi_apache}\" .phtml\r\n\
                 </FilesMatch>\r\n"
        )
    } else if spec.php_runtime_id.is_some() {
        return Err(ApacheError::FastCgiIncompatible(
            "VirtualHost specifies a PHP runtime ID, but no PHP build metadata was provided."
                .into(),
        ));
    } else {
        // Static-only VirtualHost: fail closed so PHP files can never be served as plaintext.
        format!(
            "\r\n    # Static-only VirtualHost: deny PHP source files.\r\n{}",
            render_php_deny_block("    ")
        )
    };

    let conf = format!(
        "# Managed by LocalDev Studio — VirtualHost '{valid_id}'\r\n\
         # Windows hosts file is NOT modified by LocalDev Studio.\r\n\
         <VirtualHost *:{port}>\r\n\
             ServerName {server_name}\r\n\
             DocumentRoot \"{doc_root_apache}\"\r\n\
             <Directory \"{doc_root_apache}\">\r\n\
                 {options_line}\r\n\
                 AllowOverride {allow_override}\r\n\
                 Require all granted\r\n\
             </Directory>\r\n\
         {dotenv_deny}\
             ErrorLog \"{logs_dir}/vhost-{valid_id}-error.log\"\r\n\
             CustomLog \"{logs_dir}/vhost-{valid_id}-access.log\" common\r\n\
         {php_block}\
         </VirtualHost>\r\n",
        port = spec.port,
        allow_override = spec.allow_override,
    );

    Ok((conf, canon_doc))
}

fn validate_against_main_httpd(
    apache_info: &ApacheBuildInfo,
    main_httpd_conf: &Path,
) -> Result<(String, String), ApacheError> {
    if !main_httpd_conf.is_file() {
        return Err(ApacheError::ConfigValidationFailed(format!(
            "Managed httpd.conf not found at {}. Apply Apache configuration first.",
            main_httpd_conf.display()
        )));
    }
    let httpd_exe = Path::new(&apache_info.httpd_exe);
    let (ok_t, out_t) = run_httpd_check(httpd_exe, main_httpd_conf, "-t")?;
    if !ok_t {
        return Err(ApacheError::ConfigValidationFailed(out_t));
    }
    let (ok_s, out_s) = run_httpd_check(httpd_exe, main_httpd_conf, "-S")?;
    if !ok_s {
        return Err(ApacheError::ConfigValidationFailed(out_s));
    }
    Ok((out_t, out_s))
}

/// Creates or updates a managed Apache VirtualHost:
/// 1. Validates ServerName, DocumentRoot boundary, and optional PHP NTS x64 FastCGI compatibility
/// 2. Backs up any existing vhost config file
/// 3. Atomically writes `<DataRoot>\config\apache\vhosts\<id>.conf` (or `.conf.disabled`)
/// 4. Validates full server configuration with real `httpd.exe -t` and `httpd.exe -S`
/// 5. Automatically rolls back on failure
/// 6. Persists VirtualHost metadata in SQLite (`hosts_synced = false`)
pub fn upsert_virtual_host(
    paths: &StoragePaths,
    db: &MetadataDb,
    apache_info: &ApacheBuildInfo,
    spec: &VirtualHostSpec,
    php_info: Option<&PhpBuildInfo>,
    fcgid_override: Option<&Path>,
) -> Result<VirtualHostApplyResult, ApacheError> {
    paths.ensure_layout()?;
    let main_conf = managed_httpd_conf_path(paths);
    if spec.enabled && spec.php_runtime_id.is_some() {
        let fcgid_conf = managed_fcgid_conf_path(paths);
        if !fcgid_conf.is_file() || !httpd_conf_includes_fcgid(&main_conf) {
            return Err(ApacheError::FastCgiIncompatible(
                "Apache FastCGI (fcgid.conf) must be enabled and included in httpd.conf before enabling a PHP VirtualHost. \
                 Enable FastCGI in Apache settings with a managed PHP NTS x64 runtime first."
                    .into(),
            ));
        }
    }
    let (rendered, canon_doc) =
        render_vhost_conf(paths, spec, apache_info, php_info, fcgid_override)?;
    let valid_id = validate_vhost_id(&spec.id)?;
    let server_name = validate_server_name(&spec.server_name)?;

    let enabled_path = vhost_conf_path(paths, &valid_id, true)?;
    let disabled_path = vhost_conf_path(paths, &valid_id, false)?;
    let target_path = if spec.enabled {
        &enabled_path
    } else {
        &disabled_path
    };
    let opposite_path = if spec.enabled {
        &disabled_path
    } else {
        &enabled_path
    };

    let backup_target = backup_vhost_file(paths, &valid_id, target_path)?;
    let backup_opposite = backup_vhost_file(paths, &valid_id, opposite_path)?;

    let prev_target_exists = target_path.is_file();
    let prev_opposite_exists = opposite_path.is_file();

    write_atomic_vhost(target_path, &rendered)?;
    if prev_opposite_exists {
        let _ = fs::remove_file(opposite_path);
    }

    let validation = validate_against_main_httpd(apache_info, &main_conf);
    let (val_t, val_s) = match validation {
        Ok(pair) => pair,
        Err(err) => {
            // Roll back target & opposite files to their exact prior state.
            if prev_target_exists {
                if let Some(ref bak) = backup_target {
                    let _ = fs::copy(bak, target_path);
                }
            } else {
                let _ = fs::remove_file(target_path);
            }
            if prev_opposite_exists && let Some(ref bak) = backup_opposite {
                let _ = fs::copy(bak, opposite_path);
            }
            return Err(err);
        }
    };

    let row = VirtualHostDbRow {
        id: valid_id,
        project_id: spec.project_id.clone(),
        domain: server_name,
        document_root: canon_doc.display().to_string(),
        php_runtime_id: spec.php_runtime_id.clone(),
        enabled: spec.enabled,
        config_path: target_path.display().to_string(),
        hosts_synced: false, // Never modifies Windows hosts file in Phase 3F.
    };
    db.upsert_virtual_host(&row)?;

    Ok(VirtualHostApplyResult {
        row,
        backup_path: backup_target
            .or(backup_opposite)
            .map(|p| p.display().to_string()),
        validation_syntax: val_t,
        validation_vhosts: val_s,
    })
}

/// Enables or disables an existing managed VirtualHost safely with backup, `httpd -t`/`-S`, and rollback.
pub fn set_virtual_host_enabled(
    paths: &StoragePaths,
    db: &MetadataDb,
    apache_info: &ApacheBuildInfo,
    id: &str,
    enabled: bool,
) -> Result<VirtualHostApplyResult, ApacheError> {
    let valid_id = validate_vhost_id(id)?;
    let existing = db
        .get_virtual_host(&valid_id)?
        .ok_or_else(|| ApacheError::NotFound(format!("virtual host '{valid_id}'")))?;

    let from_path = vhost_conf_path(paths, &valid_id, existing.enabled)?;
    let to_path = vhost_conf_path(paths, &valid_id, enabled)?;
    if existing.enabled == enabled && to_path.is_file() {
        let (val_t, val_s) =
            validate_against_main_httpd(apache_info, &managed_httpd_conf_path(paths))?;
        return Ok(VirtualHostApplyResult {
            row: existing,
            backup_path: None,
            validation_syntax: val_t,
            validation_vhosts: val_s,
        });
    }
    if !from_path.is_file() {
        return Err(ApacheError::Validation(format!(
            "VirtualHost config file missing: {}",
            from_path.display()
        )));
    }

    if enabled && existing.php_runtime_id.is_some() {
        let main_conf = managed_httpd_conf_path(paths);
        let fcgid_conf = managed_fcgid_conf_path(paths);
        if !fcgid_conf.is_file() || !httpd_conf_includes_fcgid(&main_conf) {
            return Err(ApacheError::FastCgiIncompatible(
                "Cannot enable PHP VirtualHost because fcgid.conf is missing or not included in httpd.conf."
                    .into(),
            ));
        }
    }

    let backup = backup_vhost_file(paths, &valid_id, &from_path)?;
    fs::rename(&from_path, &to_path).map_err(|source| ApacheError::Io {
        path: to_path.display().to_string(),
        source,
    })?;

    let main_conf = managed_httpd_conf_path(paths);
    let (val_t, val_s) = match validate_against_main_httpd(apache_info, &main_conf) {
        Ok(pair) => pair,
        Err(err) => {
            let _ = fs::rename(&to_path, &from_path);
            return Err(err);
        }
    };

    let updated = VirtualHostDbRow {
        enabled,
        config_path: to_path.display().to_string(),
        ..existing
    };
    db.upsert_virtual_host(&updated)?;

    Ok(VirtualHostApplyResult {
        row: updated,
        backup_path: backup.map(|p| p.display().to_string()),
        validation_syntax: val_t,
        validation_vhosts: val_s,
    })
}

/// Safely removes a managed VirtualHost config (backing it up first) without touching the project's
/// DocumentRoot or files, re-validates with `httpd.exe -t`, and deletes the SQLite metadata row.
pub fn remove_virtual_host(
    paths: &StoragePaths,
    db: &MetadataDb,
    apache_info: &ApacheBuildInfo,
    id: &str,
) -> Result<Option<String>, ApacheError> {
    let valid_id = validate_vhost_id(id)?;
    let enabled_path = vhost_conf_path(paths, &valid_id, true)?;
    let disabled_path = vhost_conf_path(paths, &valid_id, false)?;

    let bak_en = backup_vhost_file(paths, &valid_id, &enabled_path)?;
    let bak_dis = backup_vhost_file(paths, &valid_id, &disabled_path)?;

    let had_en = enabled_path.is_file();
    let had_dis = disabled_path.is_file();
    if had_en {
        fs::remove_file(&enabled_path).map_err(|source| ApacheError::Io {
            path: enabled_path.display().to_string(),
            source,
        })?;
    }
    if had_dis {
        fs::remove_file(&disabled_path).map_err(|source| ApacheError::Io {
            path: disabled_path.display().to_string(),
            source,
        })?;
    }

    let main_conf = managed_httpd_conf_path(paths);
    if main_conf.is_file() {
        let (ok, out) = run_httpd_check(Path::new(&apache_info.httpd_exe), &main_conf, "-t")?;
        if !ok {
            if had_en && let Some(ref b) = bak_en {
                let _ = fs::copy(b, &enabled_path);
            }
            if had_dis && let Some(ref b) = bak_dis {
                let _ = fs::copy(b, &disabled_path);
            }
            return Err(ApacheError::ConfigValidationFailed(out));
        }
    }

    db.delete_virtual_host(&valid_id)?;
    Ok(bak_en.or(bak_dis).map(|p| p.display().to_string()))
}

pub fn list_virtual_hosts(db: &MetadataDb) -> Result<Vec<VirtualHostDbRow>, ApacheError> {
    Ok(db.list_virtual_hosts()?)
}
