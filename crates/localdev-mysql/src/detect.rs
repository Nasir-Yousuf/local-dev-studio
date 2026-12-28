use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use localdev_core::{MetadataDb, StoragePaths};
use localdev_runtime::{RuntimeKind, VerificationStatus, list_registered_runtimes};
use localdev_win::{CREATE_NO_WINDOW, PrerequisiteState, check_vc_redist_x64};

use crate::error::MysqlError;
use crate::model::{
    DatabaseCapabilities, DatabaseEngine, DatabaseVersion, MysqlBuildInfo, MysqlInstallation,
    MysqlState, MysqlValidationReport,
};

/// Strips Windows extended-length verbatim prefix (`\\?\`) before invoking MySQL binaries
/// or emitting `my.ini` directives.
pub fn strip_verbatim_path(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{stripped}"))
    } else if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path.to_path_buf()
    }
}

/// Validates a Windows PE binary header (`MZ` + `PE\0\0` + COFF machine) and returns `"x64"` or `"x86"`.
pub fn inspect_pe_arch(path: &Path) -> Result<String, MysqlError> {
    let mut file = File::open(path).map_err(|source| MysqlError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut header = [0u8; 512];
    let n = file.read(&mut header).map_err(|source| MysqlError::Io {
        path: path.display().to_string(),
        source,
    })?;
    if n < 64 || &header[0..2] != b"MZ" {
        return Err(MysqlError::InvalidInstallation(format!(
            "{} is not a valid Windows PE binary.",
            path.display()
        )));
    }
    let pe_offset = u32::from_le_bytes([header[60], header[61], header[62], header[63]]) as usize;
    if pe_offset + 6 > n || &header[pe_offset..pe_offset + 4] != b"PE\0\0" {
        return Err(MysqlError::InvalidInstallation(format!(
            "{} has an invalid PE signature.",
            path.display()
        )));
    }
    let machine = u16::from_le_bytes([header[pe_offset + 4], header[pe_offset + 5]]);
    match machine {
        0x8664 => Ok("x64".into()),
        0x014C => Ok("x86".into()),
        other => Err(MysqlError::InvalidInstallation(format!(
            "Unsupported PE machine type {other:#x} in {}.",
            path.display()
        ))),
    }
}

/// Parses `mysqld.exe --version` and strictly distinguishes **MySQL Community Server**
/// from **MariaDB** (e.g. XAMPP's `10.4.32-MariaDB`).
pub fn parse_mysql_version(output: &str) -> Option<(DatabaseEngine, DatabaseVersion)> {
    let first_line = output.lines().find(|l| !l.trim().is_empty())?.trim();
    let lower = first_line.to_ascii_lowercase();
    let engine = if lower.contains("mariadb") {
        DatabaseEngine::MariaDbUnsupported
    } else if lower.contains("mysql") {
        DatabaseEngine::MySql
    } else {
        return None;
    };

    // Locate `Ver <version>` token.
    let ver_pos = lower.find("ver ")?;
    let token = first_line[ver_pos + 4..].split_whitespace().next()?;
    let clean = token.split(['-', '+']).next().unwrap_or(token);
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    let patch = parts
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let series = format!("{major}.{minor}");
    let is_lts = engine == DatabaseEngine::MySql && matches!((major, minor), (8, 4) | (9, 7));

    Some((
        engine,
        DatabaseVersion {
            raw: clean.to_string(),
            major,
            minor,
            patch,
            series,
            is_lts,
        },
    ))
}

fn run_mysql_version(exe: &Path) -> Result<String, MysqlError> {
    let clean = strip_verbatim_path(exe);
    if !clean.is_file() {
        return Err(MysqlError::InvalidInstallation(format!(
            "Executable not found: {}",
            clean.display()
        )));
    }
    let output = Command::new(&clean)
        .arg("--version")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|source| MysqlError::Io {
            path: clean.display().to_string(),
            source,
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}{stderr}").trim().to_string();
    if !output.status.success() {
        return Err(MysqlError::InvalidInstallation(format!(
            "{} --version failed (exit {:?}): {combined}",
            clean.display(),
            output.status.code()
        )));
    }
    Ok(combined)
}

/// Probes a real MySQL/MariaDB installation directory strictly read-only.
pub fn probe_mysql_installation(
    base_dir: &Path,
    is_managed: bool,
    runtime_id: Option<String>,
    source_label: impl Into<String>,
) -> Result<MysqlBuildInfo, MysqlError> {
    let clean_base = strip_verbatim_path(base_dir);
    let bin_dir = clean_base.join("bin");
    let mysqld_exe = bin_dir.join("mysqld.exe");
    if !mysqld_exe.is_file() {
        return Err(MysqlError::InvalidInstallation(format!(
            "Missing bin\\mysqld.exe under {}",
            clean_base.display()
        )));
    }

    let arch = inspect_pe_arch(&mysqld_exe)?;
    let banner = run_mysql_version(&mysqld_exe)?;
    let (engine, version) = parse_mysql_version(&banner).ok_or_else(|| {
        MysqlError::InvalidInstallation(format!("Could not parse MySQL version from '{}'", banner))
    })?;

    // Verify companion CLI tools exist and respond to `--version`.
    let probe_opt = |name: &str| -> Option<String> {
        let p = bin_dir.join(name);
        if p.is_file() && run_mysql_version(&p).is_ok() {
            Some(p.display().to_string())
        } else {
            None
        }
    };
    let mysql_exe = probe_opt("mysql.exe");
    let mysqladmin_exe = probe_opt("mysqladmin.exe");
    let mysqldump_exe = probe_opt("mysqldump.exe");

    let has_errmsg_sys = clean_base
        .join("share")
        .join("english")
        .join("errmsg.sys")
        .is_file();

    let capabilities = DatabaseCapabilities {
        engine,
        supports_validate_config: engine == DatabaseEngine::MySql
            && (version.major, version.minor) >= (8, 0),
        uses_redo_log_capacity: engine == DatabaseEngine::MySql
            && (version.major, version.minor) >= (8, 4),
        has_mysqldump: mysqldump_exe.is_some(),
        has_mysqladmin: mysqladmin_exe.is_some(),
        default_auth_plugin: if engine == DatabaseEngine::MySql && version.major >= 8 {
            "caching_sha2_password".into()
        } else {
            "mysql_native_password".into()
        },
    };

    Ok(MysqlBuildInfo {
        engine,
        base_dir: clean_base.display().to_string(),
        mysqld_exe: mysqld_exe.display().to_string(),
        mysql_exe,
        mysqladmin_exe,
        mysqldump_exe,
        version,
        arch,
        banner,
        has_errmsg_sys,
        is_managed,
        runtime_id,
        source_label: source_label.into(),
        capabilities,
    })
}

/// Validates a probed installation against Phase 3E MySQL 8.4 LTS requirements.
pub fn validate_mysql_installation(info: &MysqlBuildInfo) -> MysqlValidationReport {
    let mut warnings = Vec::new();
    let mut errors = Vec::new();

    let is_supported_engine = info.engine == DatabaseEngine::MySql;
    if !is_supported_engine {
        errors.push(
            "Detected MariaDB — LocalDev Studio v1.0 supports MySQL Community Server only (MariaDB is deferred to a future phase)."
                .into(),
        );
    }

    let is_x64 = info.arch == "x64";
    if !is_x64 {
        errors.push("LocalDev Studio requires 64-bit (x64) MySQL builds.".into());
    }

    let is_supported_series = is_supported_engine && info.version.is_lts;
    if is_supported_engine && !info.version.is_lts {
        if (info.version.major, info.version.minor) == (8, 0) {
            warnings.push(
                "MySQL 8.0 reached Community EOL in April 2026. Prefer MySQL 8.4 LTS.".into(),
            );
        } else {
            warnings.push(format!(
                "MySQL {} is not a supported LTS series (8.4 LTS recommended; 9.7 LTS optional).",
                info.version.series
            ));
        }
    }

    let vc = check_vc_redist_x64();
    let vc_runtime_ok = vc.state != PrerequisiteState::Missing;
    if !vc_runtime_ok {
        errors.push("Microsoft Visual C++ Redistributable (x64) is missing.".into());
    }

    let has_required_tools =
        info.mysql_exe.is_some() && info.mysqladmin_exe.is_some() && info.mysqldump_exe.is_some();
    if !has_required_tools {
        errors.push(
            "One or more required tools (mysql.exe, mysqladmin.exe, mysqldump.exe) are missing or failed --version."
                .into(),
        );
    }

    let has_errmsg_sys = info.has_errmsg_sys;
    if !has_errmsg_sys {
        errors.push("Missing share\\english\\errmsg.sys in MySQL base directory.".into());
    }

    MysqlValidationReport {
        is_valid: errors.is_empty(),
        is_supported_engine,
        is_x64,
        is_supported_series,
        vc_runtime_ok,
        has_required_tools,
        has_errmsg_sys,
        warnings,
        errors,
    }
}

/// Strictly read-only discovery of external MySQL/MariaDB installations (Laragon, XAMPP, PATH).
/// Never modifies or registers them as removable managed runtimes.
pub fn detect_external_mysql_installations() -> Vec<MysqlInstallation> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut candidates: Vec<(PathBuf, &'static str)> =
        vec![(PathBuf::from(r"C:\xampp\mysql"), "xampp")];

    let laragon_root = Path::new(r"C:\laragon\bin\mysql");
    if laragon_root.is_dir()
        && let Ok(entries) = fs::read_dir(laragon_root)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.join("bin").join("mysqld.exe").is_file() {
                candidates.push((p, "laragon"));
            }
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if dir.join("mysqld.exe").is_file()
                && let Some(base) = dir.parent()
            {
                candidates.push((base.to_path_buf(), "path"));
            }
        }
    }

    let mut out = Vec::new();
    for (base, label) in candidates {
        if !base.join("bin").join("mysqld.exe").is_file() {
            continue;
        }
        let key = base
            .canonicalize()
            .unwrap_or_else(|_| base.clone())
            .to_string_lossy()
            .to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if let Ok(info) = probe_mysql_installation(&base, false, None, label) {
            let validation = validate_mysql_installation(&info);
            let engine_tag = if info.engine == DatabaseEngine::MySql {
                "mysql"
            } else {
                "mariadb"
            };
            out.push(MysqlInstallation {
                id: format!("external-{label}-{engine_tag}-{}", info.version.raw),
                state: MysqlState::DetectedExternal,
                info,
                validation,
                verification_status: VerificationStatus::Unverified,
            });
        }
    }
    out
}

/// Discovers LocalDev-managed MySQL runtimes registered in SQLite.
pub fn discover_managed_mysql_installations(
    _paths: &StoragePaths,
    db: &MetadataDb,
) -> Result<Vec<MysqlInstallation>, MysqlError> {
    let runtimes = list_registered_runtimes(db)?;
    let mut out = Vec::new();
    for rt in runtimes {
        if rt.kind != RuntimeKind::Mysql {
            continue;
        }
        let base = PathBuf::from(&rt.install_dir);
        if let Ok(info) = probe_mysql_installation(&base, true, Some(rt.id.clone()), "managed") {
            let validation = validate_mysql_installation(&info);
            let state = if validation.is_valid {
                MysqlState::Installed
            } else {
                MysqlState::Failed
            };
            out.push(MysqlInstallation {
                id: rt.id,
                state,
                info,
                validation,
                verification_status: rt.verification_status,
            });
        }
    }
    Ok(out)
}
