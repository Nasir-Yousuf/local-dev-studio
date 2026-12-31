use std::fs::{self, File};
use std::io::Write;
use std::net::IpAddr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use chrono::Utc;
use localdev_core::StoragePaths;
use localdev_win::CREATE_NO_WINDOW;
use serde::{Deserialize, Serialize};

use crate::detect::strip_verbatim_path;
use crate::error::MysqlError;
use crate::model::{DatabaseEngine, MysqlBuildInfo, MysqlConfigSettings};

const MAX_CONFIG_BACKUPS: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MysqlConfigUpdateResult {
    pub config_path: String,
    pub backup_path: Option<String>,
    pub validation_output: String,
}

pub fn managed_my_ini_path(paths: &StoragePaths, instance_id: &str) -> PathBuf {
    paths.config_mysql_dir().join(instance_id).join("my.ini")
}

pub fn managed_instance_logs_dir(paths: &StoragePaths, instance_id: &str) -> PathBuf {
    paths.mysql_logs_dir().join(instance_id)
}

pub fn managed_error_log_path(paths: &StoragePaths, instance_id: &str) -> PathBuf {
    managed_instance_logs_dir(paths, instance_id).join("error.log")
}

pub fn managed_instance_cache_dir(paths: &StoragePaths, instance_id: &str) -> PathBuf {
    paths
        .data_root()
        .join("cache")
        .join("mysql")
        .join(instance_id)
}

pub fn managed_tmp_dir(paths: &StoragePaths, instance_id: &str) -> PathBuf {
    managed_instance_cache_dir(paths, instance_id).join("tmp")
}

pub fn managed_pid_file_path(paths: &StoragePaths, instance_id: &str) -> PathBuf {
    managed_instance_cache_dir(paths, instance_id).join("mysqld.pid")
}

/// Converts a Windows path into a safe forward-slash `my.ini` value and blocks injection chars.
pub fn format_mysql_path(path: &Path) -> Result<String, MysqlError> {
    let clean = strip_verbatim_path(path).display().to_string();
    if clean.is_empty()
        || clean.contains('\0')
        || clean.contains('\r')
        || clean.contains('\n')
        || clean.contains('"')
    {
        return Err(MysqlError::Validation(format!(
            "Path contains characters disallowed in my.ini: {clean}"
        )));
    }
    Ok(clean.replace('\\', "/"))
}

fn validate_no_crlf(label: &str, value: &str) -> Result<(), MysqlError> {
    if value.contains('\0') || value.contains('\r') || value.contains('\n') {
        return Err(MysqlError::Validation(format!(
            "{label} cannot contain newline or null characters."
        )));
    }
    Ok(())
}

pub fn validate_mysql_config(cfg: &MysqlConfigSettings) -> Result<(), MysqlError> {
    cfg.bind_address.parse::<IpAddr>().map_err(|_| {
        MysqlError::Validation(format!(
            "Invalid bind_address '{}'. Expected an IP address such as 127.0.0.1.",
            cfg.bind_address
        ))
    })?;
    if cfg.port == 0 {
        return Err(MysqlError::Validation(
            "MySQL port must be between 1 and 65535.".into(),
        ));
    }
    if !(10..=2000).contains(&cfg.max_connections) {
        return Err(MysqlError::Validation(
            "max_connections must be between 10 and 2000.".into(),
        ));
    }
    if !(1..=1024).contains(&cfg.max_allowed_packet_mb) {
        return Err(MysqlError::Validation(
            "max_allowed_packet_mb must be between 1 and 1024.".into(),
        ));
    }
    if !(16..=16_384).contains(&cfg.innodb_buffer_pool_size_mb) {
        return Err(MysqlError::Validation(
            "innodb_buffer_pool_size_mb must be between 16 and 16384.".into(),
        ));
    }
    if !(8..=8_192).contains(&cfg.innodb_redo_log_capacity_mb) {
        return Err(MysqlError::Validation(
            "innodb_redo_log_capacity_mb must be between 8 and 8192.".into(),
        ));
    }
    validate_no_crlf("character_set_server", &cfg.character_set_server)?;
    validate_no_crlf("collation_server", &cfg.collation_server)?;
    validate_no_crlf("default_storage_engine", &cfg.default_storage_engine)?;
    validate_no_crlf("sql_mode", &cfg.sql_mode)?;
    Ok(())
}

/// Generates a **minimal dedicated initialization config** containing ONLY the required
/// directory settings for `mysqld --initialize`. Never passes ordinary server options during init.
pub fn render_minimal_init_ini(
    base_dir: &Path,
    data_dir: &Path,
    tmp_dir: &Path,
) -> Result<String, MysqlError> {
    let base = format_mysql_path(base_dir)?;
    let data = format_mysql_path(data_dir)?;
    let tmp = format_mysql_path(tmp_dir)?;
    Ok(format!(
        "[mysqld]\r\n\
         basedir=\"{base}\"\r\n\
         datadir=\"{data}\"\r\n\
         tmpdir=\"{tmp}\"\r\n"
    ))
}

/// Renders an isolated managed `my.ini` tailored to the target MySQL version.
pub fn render_my_ini(
    paths: &StoragePaths,
    instance_id: &str,
    info: &MysqlBuildInfo,
    data_dir: &Path,
    cfg: &MysqlConfigSettings,
) -> Result<String, MysqlError> {
    if info.engine != DatabaseEngine::MySql {
        return Err(MysqlError::UnsupportedEngine(
            "Only MySQL Community Server is supported in v1.0.".into(),
        ));
    }
    validate_mysql_config(cfg)?;

    let base = format_mysql_path(Path::new(&info.base_dir))?;
    let data = format_mysql_path(data_dir)?;
    let tmp = format_mysql_path(&managed_tmp_dir(paths, instance_id))?;
    let err_log = format_mysql_path(&managed_error_log_path(paths, instance_id))?;
    let pid_file = format_mysql_path(&managed_pid_file_path(paths, instance_id))?;

    let redo_line = if info.capabilities.uses_redo_log_capacity {
        format!(
            "innodb_redo_log_capacity={}M\r\n",
            cfg.innodb_redo_log_capacity_mb
        )
    } else {
        format!(
            "innodb_log_file_size={}M\r\n",
            cfg.innodb_redo_log_capacity_mb
        )
    };

    Ok(format!(
        "# Managed by LocalDev Studio — Isolated MySQL Configuration\r\n\
         # Never modifies external Laragon/XAMPP/system my.ini files.\r\n\
         [mysqld]\r\n\
         basedir=\"{base}\"\r\n\
         datadir=\"{data}\"\r\n\
         tmpdir=\"{tmp}\"\r\n\
         log-error=\"{err_log}\"\r\n\
         pid-file=\"{pid_file}\"\r\n\
         port={port}\r\n\
         bind-address={bind}\r\n\
         character-set-server={charset}\r\n\
         collation-server={collation}\r\n\
         default_storage_engine={engine}\r\n\
         max_connections={max_conn}\r\n\
         max_allowed_packet={max_pkt}M\r\n\
         innodb_buffer_pool_size={bp}M\r\n\
         {redo_line}\
         sql_mode=\"{sql_mode}\"\r\n\
         mysqlx=OFF\r\n\
         \r\n\
         [client]\r\n\
         port={port}\r\n\
         default-character-set={charset}\r\n",
        port = cfg.port,
        bind = cfg.bind_address.trim(),
        charset = cfg.character_set_server.trim(),
        collation = cfg.collation_server.trim(),
        engine = cfg.default_storage_engine.trim(),
        max_conn = cfg.max_connections,
        max_pkt = cfg.max_allowed_packet_mb,
        bp = cfg.innodb_buffer_pool_size_mb,
        sql_mode = cfg.sql_mode.trim(),
    ))
}

/// Validates a candidate `my.ini` using the real `mysqld.exe --defaults-file=<path> --validate-config`.
/// `--defaults-file` is always passed FIRST per MySQL specification.
pub fn validate_config_with_mysqld(
    mysqld_exe: &Path,
    ini_path: &Path,
) -> Result<(bool, String), MysqlError> {
    let clean_exe = strip_verbatim_path(mysqld_exe);
    let clean_ini = strip_verbatim_path(ini_path);
    let output = Command::new(&clean_exe)
        .arg(format!("--defaults-file={}", clean_ini.display()))
        .arg("--validate-config")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|source| MysqlError::Io {
            path: clean_exe.display().to_string(),
            source,
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}{stderr}").trim().to_string();
    Ok((output.status.success(), combined))
}

fn backup_my_ini(
    paths: &StoragePaths,
    instance_id: &str,
    path: &Path,
) -> Result<Option<PathBuf>, MysqlError> {
    if !path.is_file() {
        return Ok(None);
    }
    let backup_dir = paths.backups_config_dir().join("mysql").join(instance_id);
    fs::create_dir_all(&backup_dir).map_err(|source| MysqlError::Io {
        path: backup_dir.display().to_string(),
        source,
    })?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let dest = backup_dir.join(format!("my.ini.{stamp}.bak"));
    fs::copy(path, &dest).map_err(|source| MysqlError::Io {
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
                    .is_some_and(|n| n.starts_with("my.ini.") && n.ends_with(".bak"))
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

/// Validates and atomically writes an isolated `my.ini` for `instance_id` with backup & rollback.
pub fn apply_managed_my_ini(
    paths: &StoragePaths,
    instance_id: &str,
    info: &MysqlBuildInfo,
    data_dir: &Path,
    cfg: &MysqlConfigSettings,
) -> Result<MysqlConfigUpdateResult, MysqlError> {
    paths.ensure_layout()?;
    let logs_dir = managed_instance_logs_dir(paths, instance_id);
    let tmp_dir = managed_tmp_dir(paths, instance_id);
    let cfg_dir = paths.config_mysql_dir().join(instance_id);
    for d in [&logs_dir, &tmp_dir, &cfg_dir] {
        fs::create_dir_all(d).map_err(|source| MysqlError::Io {
            path: d.display().to_string(),
            source,
        })?;
    }

    let target = managed_my_ini_path(paths, instance_id);
    StoragePaths::ensure_within(&paths.config_mysql_dir(), &target)?;

    let content = render_my_ini(paths, instance_id, info, data_dir, cfg)?;
    let candidate = cfg_dir.join("my.ini.candidate");
    {
        let mut f = File::create(&candidate).map_err(|source| MysqlError::Io {
            path: candidate.display().to_string(),
            source,
        })?;
        f.write_all(content.as_bytes())
            .map_err(|source| MysqlError::Io {
                path: candidate.display().to_string(),
                source,
            })?;
        f.sync_all().map_err(|source| MysqlError::Io {
            path: candidate.display().to_string(),
            source,
        })?;
    }

    let (ok, val_output) = if info.capabilities.supports_validate_config {
        validate_config_with_mysqld(Path::new(&info.mysqld_exe), &candidate).inspect_err(|_| {
            let _ = fs::remove_file(&candidate);
        })?
    } else {
        (true, "validate-config unsupported by this version".into())
    };

    if !ok {
        let _ = fs::remove_file(&candidate);
        return Err(MysqlError::ConfigValidationFailed(val_output));
    }

    let backup_path = backup_my_ini(paths, instance_id, &target)?;
    if let Err(source) = fs::rename(&candidate, &target) {
        let _ = fs::remove_file(&candidate);
        if let Some(ref bak) = backup_path {
            let _ = fs::copy(bak, &target);
        }
        return Err(MysqlError::Io {
            path: target.display().to_string(),
            source,
        });
    }

    Ok(MysqlConfigUpdateResult {
        config_path: strip_verbatim_path(&target).display().to_string(),
        backup_path: backup_path.map(|p| p.display().to_string()),
        validation_output: if val_output.is_empty() {
            "Configuration valid (exit 0).".into()
        } else {
            val_output
        },
    })
}

/// Line-preserving `my.ini` updater (preserves comments, sections, unrelated keys, and CRLF/LF).
pub fn update_my_ini_key_preserving(
    content: &str,
    section: &str,
    key: &str,
    value: &str,
) -> Result<String, MysqlError> {
    validate_no_crlf(key, value)?;
    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let target_section = format!("[{section}]");
    let mut in_section = false;
    let mut seen_section = false;
    let mut updated = false;
    let mut lines = Vec::new();

    for raw in content.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_section && !updated {
                lines.push(format!("{key}={value}"));
                updated = true;
            }
            in_section = trimmed.eq_ignore_ascii_case(&target_section);
            if in_section {
                seen_section = true;
            }
            lines.push(line.to_string());
            continue;
        }
        if in_section
            && !updated
            && !trimmed.starts_with('#')
            && !trimmed.starts_with(';')
            && let Some((lhs, _)) = trimmed.split_once('=')
            && lhs.trim().eq_ignore_ascii_case(key)
        {
            lines.push(format!("{key}={value}"));
            updated = true;
            continue;
        }
        lines.push(line.to_string());
    }

    if !updated {
        if lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        if !seen_section {
            lines.push(target_section);
        }
        lines.push(format!("{key}={value}"));
        lines.push(String::new());
    }

    Ok(lines.join(eol))
}

/// Atomically updates `[mysqld]` and `[client]` `port` inside an existing managed `my.ini`,
/// preserving all custom options, backing up the previous file, and validating via `mysqld --validate-config`.
pub fn sync_managed_my_ini_port(
    paths: &StoragePaths,
    instance_id: &str,
    info: &MysqlBuildInfo,
    data_dir: &Path,
    bind_address: &str,
    new_port: u16,
) -> Result<MysqlConfigUpdateResult, MysqlError> {
    if new_port == 0 {
        return Err(MysqlError::Validation(
            "MySQL port must be between 1 and 65535.".into(),
        ));
    }
    let target = managed_my_ini_path(paths, instance_id);
    if !target.is_file() {
        let cfg = MysqlConfigSettings {
            bind_address: bind_address.to_string(),
            port: new_port,
            ..Default::default()
        };
        return apply_managed_my_ini(paths, instance_id, info, data_dir, &cfg);
    }
    StoragePaths::ensure_within(&paths.config_mysql_dir(), &target)?;
    let raw = fs::read_to_string(&target).map_err(|source| MysqlError::Io {
        path: target.display().to_string(),
        source,
    })?;
    let port_str = new_port.to_string();
    let updated = update_my_ini_key_preserving(&raw, "mysqld", "port", &port_str)?;
    let updated = update_my_ini_key_preserving(&updated, "client", "port", &port_str)?;

    let cfg_dir = paths.config_mysql_dir().join(instance_id);
    fs::create_dir_all(&cfg_dir).map_err(|source| MysqlError::Io {
        path: cfg_dir.display().to_string(),
        source,
    })?;
    let candidate = cfg_dir.join("my.ini.candidate");
    {
        let mut f = File::create(&candidate).map_err(|source| MysqlError::Io {
            path: candidate.display().to_string(),
            source,
        })?;
        f.write_all(updated.as_bytes())
            .map_err(|source| MysqlError::Io {
                path: candidate.display().to_string(),
                source,
            })?;
        f.sync_all().map_err(|source| MysqlError::Io {
            path: candidate.display().to_string(),
            source,
        })?;
    }

    let (ok, val_output) = if info.capabilities.supports_validate_config {
        validate_config_with_mysqld(Path::new(&info.mysqld_exe), &candidate).inspect_err(|_| {
            let _ = fs::remove_file(&candidate);
        })?
    } else {
        (true, "validate-config unsupported by this version".into())
    };
    if !ok {
        let _ = fs::remove_file(&candidate);
        return Err(MysqlError::ConfigValidationFailed(val_output));
    }

    let backup_path = backup_my_ini(paths, instance_id, &target)?;
    if let Err(source) = fs::rename(&candidate, &target) {
        let _ = fs::remove_file(&candidate);
        if let Some(ref bak) = backup_path {
            let _ = fs::copy(bak, &target);
        }
        return Err(MysqlError::Io {
            path: target.display().to_string(),
            source,
        });
    }

    Ok(MysqlConfigUpdateResult {
        config_path: strip_verbatim_path(&target).display().to_string(),
        backup_path: backup_path.map(|p| p.display().to_string()),
        validation_output: if val_output.is_empty() {
            "Configuration valid (exit 0).".into()
        } else {
            val_output
        },
    })
}
