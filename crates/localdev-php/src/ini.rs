use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use chrono::Utc;
use localdev_core::StoragePaths;
use localdev_win::CREATE_NO_WINDOW;
use serde::{Deserialize, Serialize};

use crate::error::PhpError;

const MAX_INI_BACKUPS: usize = 20;

/// Allow-listed common PHP directives editable through LocalDev Studio's structured UI.
pub const EDITABLE_INI_KEYS: &[&str] = &[
    "memory_limit",
    "max_execution_time",
    "upload_max_filesize",
    "post_max_size",
    "display_errors",
    "error_reporting",
    "date.timezone",
    "opcache.enable",
    "extension_dir",
    "curl.cainfo",
    "openssl.cafile",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionToggle {
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IniUpdateResult {
    pub ini_path: String,
    pub backup_path: Option<String>,
    pub validation_output: String,
}

/// Reads active values for allow-listed keys from a `php.ini` string.
pub fn parse_ini_directives(content: &str, keys: &[&str]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('[') {
            continue;
        }
        if let Some((lhs, rhs)) = trimmed.split_once('=') {
            let key = lhs.trim();
            if keys.iter().any(|k| k.eq_ignore_ascii_case(key)) {
                map.insert(key.to_ascii_lowercase(), rhs.trim().to_string());
            }
        }
    }
    map
}

fn line_ending(content: &str) -> &'static str {
    if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn normalize_ext_name(raw: &str) -> Result<String, PhpError> {
    let lower = raw
        .trim()
        .to_ascii_lowercase()
        .trim_start_matches("php_")
        .trim_end_matches(".dll")
        .to_string();
    if lower.is_empty() || !lower.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(PhpError::Config(format!(
            "Invalid PHP extension name: '{raw}'."
        )));
    }
    Ok(lower)
}

fn matches_extension_line(line: &str, ext_name: &str) -> Option<bool> {
    let trimmed = line.trim();
    let (commented, body) = if let Some(rest) = trimmed.strip_prefix(';') {
        (true, rest.trim())
    } else {
        (false, trimmed)
    };
    let (lhs, rhs) = body.split_once('=')?;
    if !lhs.trim().eq_ignore_ascii_case("extension") {
        return None;
    }
    let val = rhs
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .to_ascii_lowercase();
    let normalized = val.trim_start_matches("php_").trim_end_matches(".dll");
    if normalized == ext_name {
        Some(commented)
    } else {
        None
    }
}

/// Applies directive updates and extension toggles while preserving comments, blank lines,
/// section headers, line endings, and all unrelated directives byte-for-byte.
pub fn apply_ini_edits(
    content: &str,
    directives: &BTreeMap<String, String>,
    ext_toggles: &[ExtensionToggle],
) -> Result<String, PhpError> {
    for key in directives.keys() {
        if !EDITABLE_INI_KEYS
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(key))
        {
            return Err(PhpError::Config(format!(
                "Directive '{key}' is not in the editable allow-list."
            )));
        }
    }
    for (k, v) in directives {
        if v.contains('\r') || v.contains('\n') || v.contains('\0') {
            return Err(PhpError::Config(format!(
                "Directive value for '{k}' cannot contain newlines or null bytes."
            )));
        }
    }

    let mut normalized_toggles: Vec<(String, bool)> = Vec::new();
    for t in ext_toggles {
        normalized_toggles.push((normalize_ext_name(&t.name)?, t.enabled));
    }

    let eol = line_ending(content);
    let had_trailing_newline = content.ends_with('\n');
    let mut lines: Vec<String> = content.lines().map(ToString::to_string).collect();

    // Track which directives and extensions were updated in place.
    let mut handled_directives: BTreeMap<String, bool> = directives
        .keys()
        .map(|k| (k.to_ascii_lowercase(), false))
        .collect();
    let mut handled_exts: BTreeMap<String, bool> = normalized_toggles
        .iter()
        .map(|(n, _)| (n.clone(), false))
        .collect();

    for line in &mut lines {
        let trimmed = line.trim();

        // 1. Update matching directive (active or commented).
        let (is_comment, candidate_body) = if let Some(rest) = trimmed.strip_prefix(';') {
            (true, rest.trim())
        } else {
            (false, trimmed)
        };
        if !candidate_body.starts_with('[')
            && let Some((lhs, _)) = candidate_body.split_once('=')
        {
            let key_lower = lhs.trim().to_ascii_lowercase();
            if let Some((_, new_val)) = directives
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&key_lower))
            {
                let already_active = handled_directives.get(&key_lower).copied().unwrap_or(false);
                if !is_comment || !already_active {
                    let canonical_key = lhs.trim();
                    *line = format!("{canonical_key} = {new_val}");
                    handled_directives.insert(key_lower, true);
                    continue;
                }
            }
        }

        // 2. Toggle matching extension line (active or commented).
        for (ext_name, enable) in &normalized_toggles {
            if let Some(was_commented) = matches_extension_line(line, ext_name) {
                let already_enabled = handled_exts.get(ext_name).copied().unwrap_or(false);
                if *enable {
                    // Never uncomment duplicate doc-comment lines like `;   extension=mysqli`!
                    if !already_enabled {
                        *line = format!("extension={ext_name}");
                        handled_exts.insert(ext_name.clone(), true);
                    }
                } else if !was_commented {
                    *line = format!(";extension={ext_name}");
                    handled_exts.insert(ext_name.clone(), true);
                } else {
                    handled_exts.insert(ext_name.clone(), true);
                }
                break;
            }
        }
    }

    // Append missing directives or newly enabled extensions cleanly.
    let mut appended = Vec::new();
    for (k, v) in directives {
        if !handled_directives
            .get(&k.to_ascii_lowercase())
            .copied()
            .unwrap_or(false)
        {
            appended.push(format!("{k} = {v}"));
        }
    }
    for (ext_name, enable) in &normalized_toggles {
        if *enable && !handled_exts.get(ext_name).copied().unwrap_or(false) {
            appended.push(format!("extension={ext_name}"));
        }
    }

    let did_append = !appended.is_empty();
    if did_append {
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push("; Managed by LocalDev Studio".to_string());
        lines.extend(appended);
    }

    let mut out = lines.join(eol);
    if had_trailing_newline || did_append {
        out.push_str(eol);
    }
    Ok(out)
}

/// Ensures an isolated managed `php.ini` exists at `<DataRoot>\config\php\<runtime_id>\php.ini`.
/// Copies `php.ini-development` (falling back to `php.ini-production`) only if missing.
/// Never overwrites an existing managed `php.ini`.
pub fn ensure_managed_ini_from_template(
    paths: &StoragePaths,
    runtime_id: &str,
    install_dir: &Path,
) -> Result<PathBuf, PhpError> {
    let target_dir = StoragePaths::ensure_within(&paths.config_php_dir(), Path::new(runtime_id))?;
    let target_ini = target_dir.join("php.ini");
    if target_ini.is_file() {
        return Ok(target_ini);
    }

    let dev = install_dir.join("php.ini-development");
    let prod = install_dir.join("php.ini-production");
    let template = if dev.is_file() {
        dev
    } else if prod.is_file() {
        prod
    } else {
        return Err(PhpError::InvalidInstallation(format!(
            "No php.ini-development or php.ini-production found in {}.",
            install_dir.display()
        )));
    };

    fs::create_dir_all(&target_dir).map_err(|source| PhpError::Io {
        path: target_dir.display().to_string(),
        source,
    })?;
    fs::copy(&template, &target_ini).map_err(|source| PhpError::Io {
        path: target_ini.display().to_string(),
        source,
    })?;
    Ok(target_ini)
}

fn clean_verbatim_path(path: &Path) -> PathBuf {
    let raw = path.display().to_string();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

/// Validates a candidate `php.ini` file using the real `php.exe` binary.
/// Uses `-n -c <ini_path>` (and strips `PHPRC` / `PHP_INI_SCAN_DIR`) so PHP loads ONLY the
/// candidate ini file and ignores Windows registry, `C:\Windows\php.ini`, or XAMPP scan dirs.
pub fn validate_ini_with_php(php_exe: &Path, ini_path: &Path) -> Result<String, PhpError> {
    let clean_exe = clean_verbatim_path(php_exe);
    let clean_ini = clean_verbatim_path(ini_path);
    let output = Command::new(&clean_exe)
        .arg("-n")
        .arg("-c")
        .arg(&clean_ini)
        .args([
            "-d",
            "display_startup_errors=1",
            "-r",
            "echo 'LOCALDEV_INI_OK';",
        ])
        .env_remove("PHPRC")
        .env_remove("PHP_INI_SCAN_DIR")
        .env_remove("COMPOSER")
        .env_remove("COMPOSER_HOME")
        .env_remove("COMPOSER_CACHE_DIR")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|source| PhpError::Io {
            path: clean_exe.display().to_string(),
            source,
        })?;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let combined = format!("{stderr}\n{stdout}");

    let has_fatal_warning = combined.contains("Unable to load dynamic library")
        || combined.contains("Fatal error:")
        || combined.contains("Parse error:")
        || combined.contains("PHP Warning:")
        || combined.contains("PHP Startup:");

    if !output.status.success() || !stdout.contains("LOCALDEV_INI_OK") || has_fatal_warning {
        return Err(PhpError::ValidationFailed(format!(
            "php.ini validation failed: {}",
            combined.trim()
        )));
    }
    Ok(stdout.trim().to_string())
}

fn create_ini_backup(
    paths: &StoragePaths,
    runtime_id: &str,
    ini_path: &Path,
) -> Result<PathBuf, PhpError> {
    let backup_dir = paths.backups_config_dir().join("php");
    fs::create_dir_all(&backup_dir).map_err(|source| PhpError::Io {
        path: backup_dir.display().to_string(),
        source,
    })?;

    let stamp = Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let backup_path = backup_dir.join(format!("{runtime_id}.php.ini.{stamp}.bak"));
    fs::copy(ini_path, &backup_path).map_err(|source| PhpError::Io {
        path: backup_path.display().to_string(),
        source,
    })?;

    // Retention cap: keep latest MAX_INI_BACKUPS for this runtime.
    let prefix = format!("{runtime_id}.php.ini.");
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
        if files.len() > MAX_INI_BACKUPS {
            let remove_count = files.len() - MAX_INI_BACKUPS;
            for old in files.into_iter().take(remove_count) {
                let _ = fs::remove_file(old);
            }
        }
    }

    Ok(backup_path)
}

/// Safely updates a **managed** `php.ini` with:
/// 1. Strict boundary guard (refuses XAMPP/Laragon/system `php.ini`!)
/// 2. Timestamped backup
/// 3. Line-preserving edit written to sibling temp file + `sync_all()`
/// 4. Validation with the real `php.exe`
/// 5. Atomic replace or automatic rollback on failure
pub fn update_managed_php_ini(
    paths: &StoragePaths,
    runtime_id: &str,
    php_exe: &Path,
    ini_path: &Path,
    directives: &BTreeMap<String, String>,
    ext_toggles: &[ExtensionToggle],
) -> Result<IniUpdateResult, PhpError> {
    let in_config = StoragePaths::ensure_within(&paths.config_php_dir(), ini_path).is_ok();
    let in_runtime = StoragePaths::ensure_within(&paths.runtime_php_dir(), ini_path).is_ok();
    if !in_config && !in_runtime {
        return Err(PhpError::ExternalModificationRefused(format!(
            "Refused to modify unmanaged php.ini: {}",
            ini_path.display()
        )));
    }

    let original = fs::read_to_string(ini_path).map_err(|source| PhpError::Io {
        path: ini_path.display().to_string(),
        source,
    })?;

    let updated = apply_ini_edits(&original, directives, ext_toggles)?;
    let backup_path = create_ini_backup(paths, runtime_id, ini_path)?;

    let tmp_path = ini_path.with_extension("ini.localdev.tmp");
    {
        let mut f = File::create(&tmp_path).map_err(|source| PhpError::Io {
            path: tmp_path.display().to_string(),
            source,
        })?;
        f.write_all(updated.as_bytes())
            .map_err(|source| PhpError::Io {
                path: tmp_path.display().to_string(),
                source,
            })?;
        f.sync_all().map_err(|source| PhpError::Io {
            path: tmp_path.display().to_string(),
            source,
        })?;
    }

    let validation_output = match validate_ini_with_php(php_exe, &tmp_path) {
        Ok(out) => out,
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
    };

    if let Err(source) = fs::rename(&tmp_path, ini_path) {
        let _ = fs::remove_file(&tmp_path);
        // Best-effort restore from backup if target was affected.
        let _ = fs::copy(&backup_path, ini_path);
        return Err(PhpError::Io {
            path: ini_path.display().to_string(),
            source,
        });
    }

    tracing::info!(
        runtime_id = %runtime_id,
        ini_path = %ini_path.display(),
        backup = %backup_path.display(),
        "Updated managed php.ini after validation"
    );

    Ok(IniUpdateResult {
        ini_path: ini_path.display().to_string(),
        backup_path: Some(backup_path.display().to_string()),
        validation_output,
    })
}
