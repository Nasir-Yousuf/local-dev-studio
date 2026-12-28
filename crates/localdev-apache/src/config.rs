use std::fs::{self, File};
use std::io::Write;
use std::net::IpAddr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use chrono::Utc;
use localdev_core::StoragePaths;
use localdev_core::paths::{
    ensure_no_reparse_point_below, is_protected_internal_data_path, is_protected_system_path,
    is_reparse_point, is_within_normalized, resolve_candidate_path,
};
use localdev_php::PhpBuildInfo;
use localdev_win::CREATE_NO_WINDOW;

use crate::detect::strip_verbatim_path;
use crate::error::ApacheError;
use crate::fastcgi::{
    format_apache_path, render_dotenv_deny_block, render_fcgid_conf, render_php_deny_block,
    render_php_non_exec_deny_block, validate_fastcgi_integration,
};
use crate::model::{ApacheBuildInfo, ApacheConfigSettings, ApacheConfigUpdateResult};

const MAX_CONFIG_BACKUPS: usize = 20;

/// Core Apache 2.4 modules loaded conditionally when present in `<ServerRoot>\modules\`.
const BASE_MODULES: &[(&str, &str)] = &[
    ("access_compat_module", "mod_access_compat.so"),
    ("alias_module", "mod_alias.so"),
    ("authz_core_module", "mod_authz_core.so"),
    ("authz_host_module", "mod_authz_host.so"),
    ("autoindex_module", "mod_autoindex.so"),
    ("dir_module", "mod_dir.so"),
    ("env_module", "mod_env.so"),
    ("headers_module", "mod_headers.so"),
    ("log_config_module", "mod_log_config.so"),
    ("mime_module", "mod_mime.so"),
    ("rewrite_module", "mod_rewrite.so"),
    ("setenvif_module", "mod_setenvif.so"),
];

const ALLOWED_ALLOW_OVERRIDE: &[&str] = &["None", "All", "FileInfo", "AuthConfig", "Indexes"];

pub fn managed_httpd_conf_path(paths: &StoragePaths) -> PathBuf {
    paths.config_apache_dir().join("httpd.conf")
}

pub fn managed_fcgid_conf_path(paths: &StoragePaths) -> PathBuf {
    paths.config_apache_dir().join("fcgid.conf")
}

pub fn managed_health_file_path(paths: &StoragePaths) -> PathBuf {
    paths.apache_run_dir().join("health.txt")
}

/// Scans an Apache `vhosts` directory for enabled `*.conf` files that require PHP FastCGI
/// (`SetHandler fcgid-script` or `FcgidWrapper`).
pub fn find_enabled_php_vhosts_in_dir(vhosts_dir: &Path) -> Vec<String> {
    if !vhosts_dir.is_dir() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    if let Ok(entries) = fs::read_dir(vhosts_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.ends_with(".conf") || !path.is_file() {
                continue;
            }
            if let Ok(content) = fs::read_to_string(&path)
                && content.lines().any(|line| {
                    let t = line.trim_start();
                    !t.starts_with('#')
                        && (t.contains("SetHandler fcgid-script") || t.contains("FcgidWrapper"))
                })
            {
                hits.push(name.to_string());
            }
        }
    }
    hits.sort();
    hits
}

pub fn find_enabled_php_vhosts(paths: &StoragePaths) -> Vec<String> {
    find_enabled_php_vhosts_in_dir(&paths.config_apache_vhosts_dir())
}

/// Returns `true` if `httpd_conf` has an active (uncommented) `Include` referencing `fcgid.conf`.
pub fn httpd_conf_includes_fcgid(httpd_conf: &Path) -> bool {
    let Ok(content) = fs::read_to_string(httpd_conf) else {
        return false;
    };
    content.lines().any(|line| {
        let t = line.trim_start();
        !t.starts_with('#')
            && (t.starts_with("Include ") || t.starts_with("IncludeOptional "))
            && t.to_ascii_lowercase().contains("fcgid.conf")
    })
}

/// Validates a candidate document root so sensitive directories (DataRoot itself, MySQL data,
/// configs, backups, logs, runtimes, cache, app metadata, Windows system dirs, drive roots)
/// and reparse-point escapes can never be exposed. Uses the same shared boundary rules as
/// `localdev-composer` (while allowing `<DataRoot>\www` as Apache's default static root).
pub fn validate_document_root(doc_root: &Path, data_root: &Path) -> Result<PathBuf, ApacheError> {
    let canon_doc = resolve_candidate_path(doc_root).map_err(|e| {
        ApacheError::UnsafePath(e.to_string())
    })?;
    if !doc_root.is_dir() {
        return Err(ApacheError::UnsafePath(format!(
            "DocumentRoot directory does not exist: {}",
            doc_root.display()
        )));
    }
    if is_reparse_point(doc_root).map_err(|e| ApacheError::UnsafePath(e.to_string()))? {
        return Err(ApacheError::UnsafePath(format!(
            "Refused to expose symlink or reparse point as DocumentRoot: {}",
            doc_root.display()
        )));
    }
    if is_protected_system_path(&canon_doc) {
        return Err(ApacheError::UnsafePath(format!(
            "Refused to expose protected OS directory as DocumentRoot: {}",
            canon_doc.display()
        )));
    }
    if let Ok(resolved_data) = resolve_candidate_path(data_root) {
        if is_within_normalized(doc_root, data_root) {
            ensure_no_reparse_point_below(&resolved_data, doc_root)
                .map_err(|e| ApacheError::UnsafePath(e.to_string()))?;
        }
        if is_protected_internal_data_path(&canon_doc, &resolved_data, true) {
            return Err(ApacheError::UnsafePath(format!(
                "Refused to expose internal LocalDev directory as DocumentRoot: {}",
                canon_doc.display()
            )));
        }
    }

    Ok(canon_doc)
}

/// Ensures `<DataRoot>\www\index.html` and `<DataRoot>\cache\apache\health.txt` exist
/// without overwriting any existing user files and without exposing `phpinfo()`.
pub fn ensure_default_web_assets(paths: &StoragePaths) -> Result<PathBuf, ApacheError> {
    paths.ensure_layout()?;
    let htdocs = paths.apache_htdocs_dir();
    let index_file = htdocs.join("index.html");
    if !index_file.exists() {
        let html = "<!doctype html>\r\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>LocalDev Studio</title></head>\r\n<body><h1>LocalDev Studio Apache Ready</h1><p>Serving static content from your isolated document root.</p></body></html>\r\n";
        fs::write(&index_file, html).map_err(|source| ApacheError::Io {
            path: index_file.display().to_string(),
            source,
        })?;
    }

    let health_file = managed_health_file_path(paths);
    if !health_file.exists() {
        fs::write(&health_file, "OK\n").map_err(|source| ApacheError::Io {
            path: health_file.display().to_string(),
            source,
        })?;
    }
    Ok(strip_verbatim_path(&htdocs))
}

fn validate_settings(
    settings: &ApacheConfigSettings,
    paths: &StoragePaths,
) -> Result<(), ApacheError> {
    settings.bind_address.parse::<IpAddr>().map_err(|_| {
        ApacheError::Validation(format!(
            "Invalid bind address '{}'. Expected an IP address such as 127.0.0.1.",
            settings.bind_address
        ))
    })?;
    if settings.port == 0 {
        return Err(ApacheError::Validation(
            "Apache port must be between 1 and 65535.".into(),
        ));
    }
    let sn = settings.server_name.trim();
    if sn.is_empty()
        || sn.len() > 253
        || !sn
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
    {
        return Err(ApacheError::Validation(format!(
            "Invalid ServerName '{sn}'."
        )));
    }
    if !ALLOWED_ALLOW_OVERRIDE.contains(&settings.allow_override.as_str()) {
        return Err(ApacheError::Validation(format!(
            "Unsupported AllowOverride value '{}'.",
            settings.allow_override
        )));
    }
    for tok in settings.directory_index.split_whitespace() {
        if !tok
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        {
            return Err(ApacheError::Validation(format!(
                "Invalid DirectoryIndex token '{tok}'."
            )));
        }
    }
    if settings.directory_index.trim().is_empty() {
        return Err(ApacheError::Validation(
            "DirectoryIndex cannot be empty.".into(),
        ));
    }

    validate_document_root(Path::new(&settings.document_root), paths.data_root())?;
    Ok(())
}

/// Renders an isolated managed `httpd.conf` using explicit `<ServerRoot>`, separated logs/PID,
/// safe loopback binding, disabled directory listing by default, and `/__localdev_health`.
pub fn render_managed_httpd_conf(
    paths: &StoragePaths,
    apache_info: &ApacheBuildInfo,
    settings: &ApacheConfigSettings,
    fcgid_conf_path: Option<&Path>,
) -> Result<String, ApacheError> {
    let server_root_path = Path::new(&apache_info.server_root);
    let server_root = format_apache_path(server_root_path)?;
    let doc_root = format_apache_path(Path::new(&settings.document_root))?;
    let logs_dir = format_apache_path(&paths.apache_logs_dir())?;
    let run_dir = format_apache_path(&paths.apache_run_dir())?;
    let health_file = format_apache_path(&managed_health_file_path(paths))?;
    let vhosts_dir = format_apache_path(&paths.config_apache_vhosts_dir())?;
    let custom_dir = format_apache_path(&paths.config_apache_custom_dir())?;
    let mime_types = format_apache_path(&server_root_path.join("conf").join("mime.types"))?;

    let mut load_lines = String::new();
    for (mod_name, filename) in BASE_MODULES {
        let mod_path = server_root_path.join("modules").join(filename);
        if mod_path.is_file() {
            load_lines.push_str(&format!("LoadModule {mod_name} \"modules/{filename}\"\r\n"));
        }
    }

    let options_line = if settings.enable_directory_listing {
        "Options +Indexes +FollowSymLinks"
    } else {
        "Options -Indexes +FollowSymLinks"
    };

    let (fcgid_include, php_policy_block) = match fcgid_conf_path {
        Some(p) => (
            format!("Include \"{}\"\r\n", format_apache_path(p)?),
            render_php_non_exec_deny_block(""),
        ),
        None => (String::new(), render_php_deny_block("")),
    };
    let dotenv_deny = render_dotenv_deny_block("");
    let default_vhost_php_deny = match fcgid_conf_path {
        Some(_) => render_php_non_exec_deny_block("    "),
        None => render_php_deny_block("    "),
    };
    let default_vhost_dotenv_deny = render_dotenv_deny_block("    ");

    // Wrap IPv6 literals in brackets for Apache `Listen`.
    let listen_addr = match settings.bind_address.parse::<IpAddr>() {
        Ok(IpAddr::V6(v6)) => format!("[{v6}]:{}", settings.port),
        _ => format!("{}:{}", settings.bind_address, settings.port),
    };

    Ok(format!(
        "# Managed by LocalDev Studio — Isolated Apache 2.4 Configuration\r\n\
         # Place persistent custom directives inside config/apache/custom/*.conf\r\n\
         ServerRoot \"{server_root}\"\r\n\
         PidFile \"{run_dir}/httpd.pid\"\r\n\
         Listen {listen_addr}\r\n\
         ServerName {server_name}:{port}\r\n\
         ServerTokens Prod\r\n\
         ServerSignature Off\r\n\
         \r\n\
         {load_lines}\r\n\
         <IfModule unixd_module>\r\n\
         </IfModule>\r\n\
         \r\n\
         TypesConfig \"{mime_types}\"\r\n\
         ErrorLog \"{logs_dir}/error.log\"\r\n\
         LogLevel warn\r\n\
         <IfModule log_config_module>\r\n\
             LogFormat \"%h %l %u %t \\\"%r\\\" %>s %b\" common\r\n\
             CustomLog \"{logs_dir}/access.log\" common\r\n\
         </IfModule>\r\n\
         \r\n\
         <Directory />\r\n\
             AllowOverride none\r\n\
             Require all denied\r\n\
         </Directory>\r\n\
         \r\n\
         DocumentRoot \"{doc_root}\"\r\n\
         <Directory \"{doc_root}\">\r\n\
             {options_line}\r\n\
             AllowOverride {allow_override}\r\n\
             Require all granted\r\n\
         </Directory>\r\n\
         \r\n\
         <IfModule dir_module>\r\n\
             DirectoryIndex {dir_index}\r\n\
         </IfModule>\r\n\
         \r\n\
         # Internal readiness probe (static OK, never exposes phpinfo)\r\n\
         Alias /__localdev_health \"{health_file}\"\r\n\
         <Directory \"{run_dir}\">\r\n\
             Options -Indexes\r\n\
             AllowOverride none\r\n\
             <Files \"health.txt\">\r\n\
                 Require local\r\n\
             </Files>\r\n\
         </Directory>\r\n\
         \r\n\
         <Files \".ht*\">\r\n\
             Require all denied\r\n\
         </Files>\r\n\
         {dotenv_deny}\
         \r\n\
         {fcgid_include}\
         # Fail-closed PHP source protection (never wrapped in <IfModule>)\r\n\
         {php_policy_block}\
         # Default VirtualHost prevents user vhosts from hijacking localhost / health probes.\r\n\
         <VirtualHost *:{port}>\r\n\
             ServerName {server_name}\r\n\
             DocumentRoot \"{doc_root}\"\r\n\
             Alias /__localdev_health \"{health_file}\"\r\n\
         {default_vhost_dotenv_deny}\
         {default_vhost_php_deny}\
         </VirtualHost>\r\n\
         \r\n\
         IncludeOptional \"{vhosts_dir}/*.conf\"\r\n\
         IncludeOptional \"{custom_dir}/*.conf\"\r\n",
        server_name = settings.server_name.trim(),
        port = settings.port,
        allow_override = settings.allow_override,
        dir_index = settings.directory_index.trim(),
    ))
}

/// Runs `httpd.exe -f <conf_path> <flag>` (`-t`, `-S`, `-M`, `-V`) without invoking a shell.
pub fn run_httpd_check(
    httpd_exe: &Path,
    conf_path: &Path,
    flag: &str,
) -> Result<(bool, String), ApacheError> {
    if !matches!(flag, "-t" | "-S" | "-M" | "-V") {
        return Err(ApacheError::Validation(format!(
            "Unsupported httpd validation flag: {flag}"
        )));
    }
    let clean_exe = strip_verbatim_path(httpd_exe);
    let clean_conf = strip_verbatim_path(conf_path);
    let output = Command::new(&clean_exe)
        .args(["-f"])
        .arg(&clean_conf)
        .arg(flag)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|source| ApacheError::Io {
            path: clean_exe.display().to_string(),
            source,
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}{stderr}").trim().to_string();
    Ok((output.status.success(), combined))
}

fn backup_file(
    paths: &StoragePaths,
    path: &Path,
    prefix: &str,
) -> Result<Option<PathBuf>, ApacheError> {
    if !path.is_file() {
        return Ok(None);
    }
    let backup_dir = paths.backups_config_dir().join("apache");
    fs::create_dir_all(&backup_dir).map_err(|source| ApacheError::Io {
        path: backup_dir.display().to_string(),
        source,
    })?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let dest = backup_dir.join(format!("{prefix}.{stamp}.bak"));
    fs::copy(path, &dest).map_err(|source| ApacheError::Io {
        path: dest.display().to_string(),
        source,
    })?;

    if let Ok(entries) = fs::read_dir(&backup_dir) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".bak"))
            })
            .collect();
        files.sort();
        if files.len() > MAX_CONFIG_BACKUPS {
            let remove_count = files.len() - MAX_CONFIG_BACKUPS;
            for old in files.into_iter().take(remove_count) {
                let _ = fs::remove_file(old);
            }
        }
    }
    Ok(Some(dest))
}

fn write_atomic(target: &Path, content: &str) -> Result<(), ApacheError> {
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

/// Validates and atomically applies LocalDev's isolated Apache configuration (`httpd.conf` +
/// optional `fcgid.conf`). Validates with the **real `httpd.exe -t`** before promoting, and
/// preserves/rolls back the prior valid configuration on any error.
pub fn apply_managed_apache_config(
    paths: &StoragePaths,
    apache_info: &ApacheBuildInfo,
    settings: &ApacheConfigSettings,
    php_info: Option<&PhpBuildInfo>,
) -> Result<ApacheConfigUpdateResult, ApacheError> {
    paths.ensure_layout()?;
    ensure_default_web_assets(paths)?;
    validate_settings(settings, paths)?;

    let target_httpd = managed_httpd_conf_path(paths);
    let target_fcgid = managed_fcgid_conf_path(paths);
    StoragePaths::ensure_within(&paths.config_apache_dir(), &target_httpd)?;
    StoragePaths::ensure_within(&paths.config_apache_dir(), &target_fcgid)?;

    let fcgid_content = if settings.fastcgi_enabled {
        let php = php_info.ok_or_else(|| {
            ApacheError::FastCgiIncompatible(
                "FastCGI is enabled, but no PHP runtime is selected.".into(),
            )
        })?;
        let fcgid_override = settings.fcgid_module_path.as_deref().map(Path::new);
        let report = validate_fastcgi_integration(apache_info, fcgid_override, php);
        if !report.compatible {
            return Err(ApacheError::FastCgiIncompatible(report.errors.join(" ")));
        }
        let so_path = PathBuf::from(report.fcgid_module_path.unwrap());
        Some(render_fcgid_conf(settings, php, &so_path)?)
    } else {
        let php_vhosts = find_enabled_php_vhosts(paths);
        if !php_vhosts.is_empty() {
            return Err(ApacheError::FastCgiIncompatible(format!(
                "Cannot disable Apache FastCGI while PHP-enabled VirtualHost(s) are active: {}. \
                 Disable or switch those VirtualHosts to static mode first so PHP source cannot be exposed.",
                php_vhosts.join(", ")
            )));
        }
        None
    };

    // Write candidate temp files first so live config is untouched until `httpd -t` passes!
    let cand_fcgid = paths.config_apache_dir().join("fcgid.conf.candidate");
    let cand_httpd = paths.config_apache_dir().join("httpd.conf.candidate");

    if let Some(ref fc) = fcgid_content {
        fs::write(&cand_fcgid, fc).map_err(|source| ApacheError::Io {
            path: cand_fcgid.display().to_string(),
            source,
        })?;
    }

    let httpd_content = render_managed_httpd_conf(
        paths,
        apache_info,
        settings,
        fcgid_content.as_ref().map(|_| cand_fcgid.as_path()),
    )?;
    fs::write(&cand_httpd, &httpd_content).map_err(|source| ApacheError::Io {
        path: cand_httpd.display().to_string(),
        source,
    })?;

    let (ok, val_output) = run_httpd_check(Path::new(&apache_info.httpd_exe), &cand_httpd, "-t")
        .inspect_err(|_e| {
            let _ = fs::remove_file(&cand_httpd);
            let _ = fs::remove_file(&cand_fcgid);
        })?;

    if !ok {
        let _ = fs::remove_file(&cand_httpd);
        let _ = fs::remove_file(&cand_fcgid);
        return Err(ApacheError::ConfigValidationFailed(val_output));
    }

    let _ = fs::remove_file(&cand_httpd);
    let _ = fs::remove_file(&cand_fcgid);

    // Back up existing valid config before replacing.
    let backup_path = backup_file(paths, &target_httpd, "httpd.conf")?;
    let backup_fcgid = backup_file(paths, &target_fcgid, "fcgid.conf")?;

    let final_httpd_content = render_managed_httpd_conf(
        paths,
        apache_info,
        settings,
        fcgid_content.as_ref().map(|_| target_fcgid.as_path()),
    )?;

    if let Some(ref fc) = fcgid_content {
        write_atomic(&target_fcgid, fc)?;
    }

    if let Err(e) = write_atomic(&target_httpd, &final_httpd_content) {
        if let Some(ref bak) = backup_path {
            let _ = fs::copy(bak, &target_httpd);
        }
        if let Some(ref bak_fc) = backup_fcgid {
            let _ = fs::copy(bak_fc, &target_fcgid);
        }
        return Err(e);
    }

    // Remove stale fcgid.conf only after live httpd.conf no longer includes it.
    if fcgid_content.is_none() && target_fcgid.exists() {
        let _ = fs::remove_file(&target_fcgid);
    }

    Ok(ApacheConfigUpdateResult {
        config_path: strip_verbatim_path(&target_httpd).display().to_string(),
        fcgid_config_path: fcgid_content
            .as_ref()
            .map(|_| strip_verbatim_path(&target_fcgid).display().to_string()),
        backup_path: backup_path.map(|p| p.display().to_string()),
        validation_output: val_output,
    })
}

/// Line-preserving single-directive updater (preserves comments, unrelated directives, and CRLF/LF).
pub fn update_directive_preserving(
    content: &str,
    directive: &str,
    value: &str,
) -> Result<String, ApacheError> {
    if value.contains('\r') || value.contains('\n') || value.contains('\0') {
        return Err(ApacheError::Validation(format!(
            "Directive '{directive}' value cannot contain newline or null characters."
        )));
    }
    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut replaced = false;
    let mut lines: Vec<String> = content
        .split('\n')
        .map(|raw| {
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            let trimmed = line.trim_start();
            if !replaced
                && !trimmed.starts_with('#')
                && let Some(first) = trimmed.split_whitespace().next()
                && first.eq_ignore_ascii_case(directive)
            {
                let indent_len = line.len() - trimmed.len();
                replaced = true;
                return format!("{}{directive} {value}", &line[..indent_len]);
            }
            line.to_string()
        })
        .collect();

    if !replaced {
        // Avoid trailing double blank line when input ended with newline.
        if lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines.push(format!("{directive} {value}"));
        lines.push(String::new());
    }

    Ok(lines.join(eol))
}
