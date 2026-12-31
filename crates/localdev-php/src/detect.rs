use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use localdev_core::{MetadataDb, StoragePaths};
use localdev_runtime::{RuntimeKind, list_registered_runtimes};
use localdev_win::{CREATE_NO_WINDOW, PrerequisiteState, check_vc_redist_x64};

use crate::error::PhpError;
use crate::model::{ExtensionStatus, LARAVEL_EXTENSIONS, PhpBuildInfo, PhpValidationReport};

const PROBE_SCRIPT: &str = r#"echo 'VER='.PHP_VERSION."\n";echo 'ZTS='.PHP_ZTS."\n";echo 'INT='.PHP_INT_SIZE."\n";echo 'INI='.(php_ini_loaded_file() ?: '')."\n";echo 'EXT='.ini_get('extension_dir')."\n";"#;

fn clean_path_display(path: &Path) -> String {
    let raw = path.display().to_string();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw
    }
}

fn run_php_cmd(php_exe: &Path, args: &[&str]) -> Result<(String, String), PhpError> {
    if !php_exe.is_file() {
        return Err(PhpError::InvalidInstallation(format!(
            "PHP executable not found: {}",
            php_exe.display()
        )));
    }
    let output = Command::new(php_exe)
        .args(args)
        .env_remove("PHPRC")
        .env_remove("PHP_INI_SCAN_DIR")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|source| PhpError::Io {
            path: php_exe.display().to_string(),
            source,
        })?;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        return Err(PhpError::ValidationFailed(format!(
            "{} exited with {:?}: {}",
            php_exe.display(),
            output.status.code(),
            stderr.trim()
        )));
    }
    Ok((stdout, stderr))
}

fn parse_version_triple(ver: &str) -> (u32, u32, u32) {
    let mut parts = ver.split(['.', '-', '+']);
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (major, minor, patch)
}

fn detect_vc_tag(banner: &str) -> Option<String> {
    if banner.contains("Visual C++ 2026") || banner.contains("vs18") || banner.contains("VS18") {
        Some("vs18".into())
    } else if banner.contains("Visual C++ 2022")
        || banner.contains("vs17")
        || banner.contains("VS17")
    {
        Some("vs17".into())
    } else if banner.contains("Visual C++ 2019")
        || banner.contains("vs16")
        || banner.contains("VS16")
    {
        Some("vs16".into())
    } else {
        None
    }
}

fn parse_enabled_modules(php_m_stdout: &str) -> Vec<String> {
    let mut set = BTreeSet::new();
    for line in php_m_stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('[') {
            continue;
        }
        set.insert(trimmed.to_ascii_lowercase());
    }
    set.into_iter().collect()
}

fn list_extension_dlls(ext_dir: &Path) -> Vec<String> {
    if !ext_dir.is_dir() {
        return Vec::new();
    }
    let mut dlls = BTreeSet::new();
    if let Ok(entries) = fs::read_dir(ext_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("dll"))
                && let Some(name) = p.file_name().and_then(|n| n.to_str())
            {
                dlls.insert(name.to_ascii_lowercase());
            }
        }
    }
    dlls.into_iter().collect()
}

/// Probes a real `php.exe` binary read-only using direct argv invocation (zero shell).
/// For managed installations, strictly passes `-n -c <managed_ini>` (or `-n` when no managed
/// ini exists yet) so system/XAMPP/registry `php.ini` files can never contaminate results.
pub fn probe_php_binary(
    php_exe: &Path,
    is_managed: bool,
    runtime_id: Option<String>,
    source_label: impl Into<String>,
    managed_ini: Option<String>,
) -> Result<PhpBuildInfo, PhpError> {
    let mut ini_prefix: Vec<&str> = Vec::new();
    let valid_managed_ini = managed_ini
        .as_deref()
        .filter(|p| Path::new(p).is_file())
        .map(str::to_string);
    if is_managed {
        ini_prefix.push("-n");
        if let Some(ref ini) = valid_managed_ini {
            ini_prefix.push("-c");
            ini_prefix.push(ini.as_str());
        }
    }

    let mut v_args = ini_prefix.clone();
    v_args.push("-v");
    let (v_out, _) = run_php_cmd(php_exe, &v_args)?;
    let banner = v_out.lines().next().unwrap_or("").trim().to_string();

    let mut probe_args = ini_prefix.clone();
    probe_args.push("-r");
    probe_args.push(PROBE_SCRIPT);
    let (probe_out, _) = run_php_cmd(php_exe, &probe_args)?;
    let mut version = String::new();
    let mut thread_safe = false;
    let mut int_size: usize = 8;
    let mut loaded_ini: Option<String> = None;
    let mut extension_dir: Option<String> = None;

    for line in probe_out.lines() {
        if let Some(v) = line.strip_prefix("VER=") {
            version = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("ZTS=") {
            thread_safe = v.trim() == "1";
        } else if let Some(v) = line.strip_prefix("INT=") {
            int_size = v.trim().parse().unwrap_or(8);
        } else if let Some(v) = line.strip_prefix("INI=") {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                loaded_ini = Some(trimmed.to_string());
            }
        } else if let Some(v) = line.strip_prefix("EXT=") {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                extension_dir = Some(trimmed.to_string());
            }
        }
    }

    if version.is_empty() {
        return Err(PhpError::InvalidInstallation(format!(
            "Could not parse PHP_VERSION from {}",
            php_exe.display()
        )));
    }

    let (major, minor, patch) = parse_version_triple(&version);
    let arch = if int_size >= 8 { "x64" } else { "x86" }.to_string();
    let vc_tag = detect_vc_tag(&banner);

    let mut m_args = ini_prefix;
    m_args.push("-m");
    let (m_out, _) = run_php_cmd(php_exe, &m_args)?;
    let enabled_extensions = parse_enabled_modules(&m_out);

    let install_dir = php_exe.parent().unwrap_or_else(|| Path::new("."));
    let resolved_ext_dir = extension_dir
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(|| {
            let fallback = install_dir.join("ext");
            fallback.is_dir().then_some(fallback)
        });

    let available_extension_dlls = resolved_ext_dir
        .as_deref()
        .map(list_extension_dlls)
        .unwrap_or_default();

    let cgi_candidate = install_dir.join("php-cgi.exe");
    let cgi_executable_path = cgi_candidate
        .is_file()
        .then(|| cgi_candidate.display().to_string());

    Ok(PhpBuildInfo {
        executable_path: clean_path_display(php_exe),
        cgi_executable_path: cgi_executable_path.map(|s| clean_path_display(Path::new(&s))),
        version,
        major,
        minor,
        patch,
        thread_safe,
        is_nts: !thread_safe,
        arch,
        vc_tag,
        banner,
        loaded_ini: loaded_ini.map(|s| clean_path_display(Path::new(&s))),
        managed_ini: managed_ini.map(|s| clean_path_display(Path::new(&s))),
        extension_dir: resolved_ext_dir.map(|p| clean_path_display(&p)),
        enabled_extensions,
        available_extension_dlls,
        is_managed,
        runtime_id,
        source_label: source_label.into(),
    })
}

/// Validates a probed PHP installation against LocalDev Studio's NTS x64 and Laravel policy.
pub fn validate_php_installation(info: &PhpBuildInfo) -> PhpValidationReport {
    let mut warnings = Vec::new();
    let mut errors = Vec::new();

    let is_x64 = info.arch == "x64";
    if !is_x64 {
        errors.push("LocalDev Studio requires 64-bit (x64) PHP builds.".into());
    }

    let meets_target_version = (info.major, info.minor) >= (8, 4);
    if (info.major, info.minor) <= (8, 2) {
        warnings.push(format!(
            "PHP {}.{} reaches end-of-life on Dec 31, 2026. Upgrade to PHP 8.4 or newer.",
            info.major, info.minor
        ));
    } else if (info.major, info.minor) == (8, 3) {
        warnings.push(
            "PHP 8.3 is in security-fixes-only support. PHP 8.4/8.5 is recommended for new projects."
                .into(),
        );
    }

    if !info.is_nts {
        warnings.push(
            "This PHP build is Thread Safe (TS). LocalDev Studio prefers Non-Thread-Safe (NTS) builds for Apache mod_fcgid multi-version isolation."
                .into(),
        );
    }

    let has_php_cgi = info.cgi_executable_path.is_some();
    if !has_php_cgi {
        warnings.push("php-cgi.exe not found (required for Apache mod_fcgid FastCGI).".into());
    }

    let vc = check_vc_redist_x64();
    let vc_runtime_ok = vc.state != PrerequisiteState::Missing;
    if !vc_runtime_ok {
        errors.push("Microsoft Visual C++ Redistributable (x64) is missing.".into());
    }

    let extensions_dir_exists = info
        .extension_dir
        .as_deref()
        .is_some_and(|d| Path::new(d).is_dir());
    if !extensions_dir_exists {
        warnings.push("PHP extensions directory (ext\\) was not found.".into());
    }

    let enabled_set: BTreeSet<&str> = info.enabled_extensions.iter().map(String::as_str).collect();
    let dll_set: BTreeSet<&str> = info
        .available_extension_dlls
        .iter()
        .map(String::as_str)
        .collect();

    let laravel_extensions: Vec<ExtensionStatus> = LARAVEL_EXTENSIONS
        .iter()
        .map(|(name, dll, required)| {
            let enabled = enabled_set.contains(*name);
            let dll_present = dll_set.contains(*dll);
            let built_in = enabled && !dll_present;
            ExtensionStatus {
                name: (*name).to_string(),
                dll_name: (*dll).to_string(),
                enabled,
                dll_present,
                built_in,
                laravel_required: *required,
            }
        })
        .collect();

    let missing_required: Vec<&str> = laravel_extensions
        .iter()
        .filter(|e| e.laravel_required && !e.enabled)
        .map(|e| e.name.as_str())
        .collect();
    if !missing_required.is_empty() {
        warnings.push(format!(
            "Missing Laravel-required extensions: {}",
            missing_required.join(", ")
        ));
    }

    PhpValidationReport {
        is_valid: errors.is_empty(),
        meets_target_version,
        is_nts: info.is_nts,
        is_x64,
        vc_runtime_ok,
        has_php_cgi,
        extensions_dir_exists,
        laravel_extensions,
        warnings,
        errors,
    }
}

/// Checks PE binary header architecture (`MZ` + `PE\0\0` + COFF Machine) and ensures the
/// DLL resides strictly inside this PHP build's own `extension_dir` (never mixes DLLs!).
pub fn validate_extension_dll_compatibility(
    php_info: &PhpBuildInfo,
    dll_path: &Path,
) -> Result<(), PhpError> {
    let ext_dir = php_info
        .extension_dir
        .as_deref()
        .map(PathBuf::from)
        .ok_or_else(|| {
            PhpError::ExtensionIncompatible("PHP build has no valid extensions directory.".into())
        })?;

    StoragePaths::ensure_within(&ext_dir, dll_path).map_err(|_| {
        PhpError::ExtensionIncompatible(format!(
            "Extension DLL {} is outside this PHP build's extension directory ({}). Mixing DLLs across PHP versions is prohibited.",
            dll_path.display(),
            ext_dir.display()
        ))
    })?;

    let mut file = File::open(dll_path).map_err(|source| PhpError::Io {
        path: dll_path.display().to_string(),
        source,
    })?;
    let mut header = [0u8; 512];
    let n = file.read(&mut header).map_err(|source| PhpError::Io {
        path: dll_path.display().to_string(),
        source,
    })?;
    if n < 64 || &header[0..2] != b"MZ" {
        return Err(PhpError::ExtensionIncompatible(format!(
            "{} is not a valid Windows PE DLL.",
            dll_path.display()
        )));
    }
    let pe_offset = u32::from_le_bytes([header[60], header[61], header[62], header[63]]) as usize;
    if pe_offset + 6 > n || &header[pe_offset..pe_offset + 4] != b"PE\0\0" {
        return Err(PhpError::ExtensionIncompatible(format!(
            "{} has an invalid PE signature.",
            dll_path.display()
        )));
    }
    let machine = u16::from_le_bytes([header[pe_offset + 4], header[pe_offset + 5]]);
    let dll_arch = match machine {
        0x8664 => "x64",
        0x014C => "x86",
        other => {
            return Err(PhpError::ExtensionIncompatible(format!(
                "Unsupported PE machine type {other:#x} in {}.",
                dll_path.display()
            )));
        }
    };
    if dll_arch != php_info.arch {
        return Err(PhpError::ExtensionIncompatible(format!(
            "Architecture mismatch: DLL {} is {dll_arch}, PHP build is {}.",
            dll_path.display(),
            php_info.arch
        )));
    }
    Ok(())
}

/// Strictly read-only discovery of external PHP installations (XAMPP, Laragon, PATH).
/// Never modifies or registers them as removable managed runtimes.
pub fn detect_external_php_installations() -> Vec<PhpBuildInfo> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut results = Vec::new();

    let mut candidates: Vec<(PathBuf, &'static str)> =
        vec![(PathBuf::from(r"C:\xampp\php\php.exe"), "xampp")];

    let laragon_php_root = Path::new(r"C:\laragon\bin\php");
    if laragon_php_root.is_dir()
        && let Ok(entries) = fs::read_dir(laragon_php_root)
    {
        for entry in entries.flatten() {
            let candidate = entry.path().join("php.exe");
            if candidate.is_file() {
                candidates.push((candidate, "laragon"));
            }
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("php.exe");
            if candidate.is_file() {
                candidates.push((candidate, "path"));
            }
        }
    }

    for (exe, label) in candidates {
        if !exe.is_file() {
            continue;
        }
        let key = exe
            .canonicalize()
            .unwrap_or_else(|_| exe.clone())
            .to_string_lossy()
            .to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if let Ok(info) = probe_php_binary(&exe, false, None, label, None) {
            results.push(info);
        }
    }

    results
}

/// Discovers LocalDev-managed PHP runtimes from SQLite registry and probes each `php.exe`.
pub fn discover_managed_php_installations(
    paths: &StoragePaths,
    db: &MetadataDb,
) -> Result<Vec<PhpBuildInfo>, PhpError> {
    let runtimes =
        list_registered_runtimes(db).map_err(|e| PhpError::InvalidInstallation(e.to_string()))?;
    let mut out = Vec::new();
    for rt in runtimes {
        if rt.kind != RuntimeKind::Php {
            continue;
        }
        let exe = PathBuf::from(&rt.install_dir).join("php.exe");
        if !exe.is_file() {
            continue;
        }
        let managed_ini = paths.config_php_dir().join(&rt.id).join("php.ini");
        let managed_ini_str = managed_ini
            .is_file()
            .then(|| managed_ini.display().to_string());
        if let Ok(info) = probe_php_binary(&exe, true, Some(rt.id), "managed", managed_ini_str) {
            out.push(info);
        }
    }
    Ok(out)
}
