use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use localdev_core::{MetadataDb, StoragePaths};
use localdev_runtime::{RuntimeKind, VerificationStatus, list_registered_runtimes};
use localdev_win::{CREATE_NO_WINDOW, PrerequisiteState, check_vc_redist_x64};

use crate::error::ApacheError;
use crate::model::{
    ApacheBuildInfo, ApacheInstallation, ApacheModuleInfo, ApacheState, ApacheValidationReport,
};

/// Core DLLs expected inside `<ServerRoot>\bin\` on Windows Apache Lounge builds.
const REQUIRED_CORE_DLLS: &[&str] = &["libhttpd.dll", "libapr-1.dll", "libaprutil-1.dll"];

/// Strips Windows extended-length verbatim prefix (`\\?\`) before passing paths to `httpd.exe`
/// or emitting Apache config directives.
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
pub fn inspect_pe_arch(path: &Path) -> Result<String, ApacheError> {
    let mut file = File::open(path).map_err(|source| ApacheError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut header = [0u8; 512];
    let n = file.read(&mut header).map_err(|source| ApacheError::Io {
        path: path.display().to_string(),
        source,
    })?;
    if n < 64 || &header[0..2] != b"MZ" {
        return Err(ApacheError::InvalidInstallation(format!(
            "{} is not a valid Windows PE binary.",
            path.display()
        )));
    }
    let pe_offset = u32::from_le_bytes([header[60], header[61], header[62], header[63]]) as usize;
    if pe_offset + 6 > n || &header[pe_offset..pe_offset + 4] != b"PE\0\0" {
        return Err(ApacheError::InvalidInstallation(format!(
            "{} has an invalid PE signature.",
            path.display()
        )));
    }
    let machine = u16::from_le_bytes([header[pe_offset + 4], header[pe_offset + 5]]);
    match machine {
        0x8664 => Ok("x64".into()),
        0x014C => Ok("x86".into()),
        other => Err(ApacheError::InvalidInstallation(format!(
            "Unsupported PE machine type {other:#x} in {}.",
            path.display()
        ))),
    }
}

/// Parses Apache semantic version from `httpd.exe -v` output.
/// Example: `Server version: Apache/2.4.71 (Win64)` -> `Some(("2.4.71", 2, 4, 71))`.
pub fn parse_apache_version(output: &str) -> Option<(String, u32, u32, u32)> {
    for line in output.lines() {
        let trimmed = line.trim();
        let Some(pos) = trimmed.find("Apache/") else {
            continue;
        };
        let after = &trimmed[pos + "Apache/".len()..];
        let token = after.split_whitespace().next()?;
        let mut parts = token.split(['.', '-', '+']);
        let major = parts.next()?.parse::<u32>().ok()?;
        let minor = parts.next()?.parse::<u32>().ok()?;
        let patch = parts
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        return Some((format!("{major}.{minor}.{patch}"), major, minor, patch));
    }
    None
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ParsedHttpdV {
    pub distribution_label: String,
    pub vc_tag: Option<String>,
    pub arch: Option<String>,
    pub mpm: Option<String>,
    pub module_magic_number: Option<String>,
    pub apr_info: Option<String>,
}

/// Parses `httpd.exe -V` metadata without executing a shell.
pub fn parse_apache_build_info(output: &str) -> ParsedHttpdV {
    let mut parsed = ParsedHttpdV {
        distribution_label: "Apache HTTP Server (unknown build)".into(),
        ..Default::default()
    };

    for line in output.lines() {
        let t = line.trim();
        if t.contains("Apache Lounge") {
            parsed.distribution_label = "Apache Lounge (third-party Windows build)".into();
        } else if t.starts_with("Server built:") && parsed.distribution_label.contains("unknown") {
            parsed.distribution_label = "Apache 2.4 Windows build".into();
        }

        if let Some(rest) = t.strip_prefix("Server's Module Magic Number:") {
            parsed.module_magic_number = Some(rest.trim().to_string());
        } else if let Some(rest) = t.strip_prefix("Server loaded:") {
            parsed.apr_info = Some(rest.trim().to_string());
        } else if let Some(rest) = t.strip_prefix("Architecture:") {
            let a = rest.trim().to_ascii_lowercase();
            parsed.arch = if a.contains("64") {
                Some("x64".into())
            } else if a.contains("32") {
                Some("x86".into())
            } else {
                None
            };
        } else if let Some(rest) = t.strip_prefix("Server MPM:") {
            parsed.mpm = Some(rest.trim().to_string());
        }

        if parsed.vc_tag.is_none() {
            for tag in ["VS18", "VS17", "VS16", "VS15", "VC15", "VC14"] {
                if t.contains(tag) {
                    parsed.vc_tag = Some(tag.to_string());
                    break;
                }
            }
        }
    }

    parsed
}

/// Parses loaded module identifiers from `httpd.exe -M`.
pub fn parse_loaded_modules(output: &str) -> Vec<String> {
    let mut modules = BTreeSet::new();
    for line in output.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("Loaded Modules:") {
            continue;
        }
        if let Some(name) = t.split_whitespace().next()
            && name.ends_with("_module")
        {
            modules.insert(name.to_string());
        }
    }
    modules.into_iter().collect()
}

/// Checks core DLL presence inside `<ServerRoot>\bin\`.
pub fn check_apache_dlls(server_root: &Path) -> Vec<String> {
    let bin_dir = server_root.join("bin");
    let mut missing = Vec::new();
    for dll in REQUIRED_CORE_DLLS {
        if !bin_dir.join(dll).is_file() {
            missing.push((*dll).to_string());
        }
    }
    let has_pcre = fs::read_dir(&bin_dir)
        .ok()
        .map(|rd| {
            rd.flatten().any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with("pcre")
                    && e.path()
                        .extension()
                        .and_then(|x| x.to_str())
                        .is_some_and(|x| x.eq_ignore_ascii_case("dll"))
            })
        })
        .unwrap_or(false);
    if !has_pcre {
        missing.push("pcre*.dll".into());
    }
    missing
}

/// Lists `.so` modules inside `<ServerRoot>\modules\` and validates each PE header.
pub fn discover_modules(server_root: &Path) -> Vec<ApacheModuleInfo> {
    let mods_dir = server_root.join("modules");
    if !mods_dir.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(&mods_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file()
                || !path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("so"))
            {
                continue;
            }
            let filename = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let (arch, valid_pe) = match inspect_pe_arch(&path) {
                Ok(a) => (Some(a), true),
                Err(_) => (None, false),
            };
            out.push(ApacheModuleInfo {
                filename,
                path: strip_verbatim_path(&path).display().to_string(),
                arch,
                size_bytes,
                valid_pe,
            });
        }
    }
    out.sort_by(|a, b| a.filename.cmp(&b.filename));
    out
}

fn run_httpd_flag(httpd_exe: &Path, args: &[&str]) -> Result<(String, String), ApacheError> {
    let clean = strip_verbatim_path(httpd_exe);
    if !clean.is_file() {
        return Err(ApacheError::InvalidInstallation(format!(
            "httpd.exe not found: {}",
            clean.display()
        )));
    }
    let output = Command::new(&clean)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|source| ApacheError::Io {
            path: clean.display().to_string(),
            source,
        })?;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        return Err(ApacheError::InvalidInstallation(format!(
            "{} {:?} failed (exit {:?}): {}",
            clean.display(),
            args,
            output.status.code(),
            stderr.trim()
        )));
    }
    Ok((stdout, stderr))
}

/// Probes a real Apache installation read-only via `httpd.exe -V` and PE header inspection.
pub fn probe_apache_installation(
    server_root: &Path,
    is_managed: bool,
    runtime_id: Option<String>,
    source_label: impl Into<String>,
) -> Result<ApacheBuildInfo, ApacheError> {
    let clean_root = strip_verbatim_path(server_root);
    let httpd_exe = clean_root.join("bin").join("httpd.exe");
    if !httpd_exe.is_file() {
        return Err(ApacheError::InvalidInstallation(format!(
            "Missing bin\\httpd.exe under {}",
            clean_root.display()
        )));
    }

    let pe_arch = inspect_pe_arch(&httpd_exe)?;
    let (v_out, v_err) = run_httpd_flag(&httpd_exe, &["-V"])?;
    let combined = format!("{v_out}\n{v_err}");

    let (version, major, minor, patch) = parse_apache_version(&combined).ok_or_else(|| {
        ApacheError::InvalidInstallation(format!(
            "Could not parse Apache version from {}",
            httpd_exe.display()
        ))
    })?;
    let meta = parse_apache_build_info(&combined);
    let banner = combined
        .lines()
        .find(|l| l.contains("Server version:"))
        .unwrap_or("")
        .trim()
        .to_string();

    let missing_core_dlls = check_apache_dlls(&clean_root);
    let modules = discover_modules(&clean_root);
    let fcgid_module_path = modules
        .iter()
        .find(|m| m.filename.eq_ignore_ascii_case("mod_fcgid.so") && m.valid_pe)
        .map(|m| m.path.clone());

    let conf_dir_exists = clean_root.join("conf").is_dir();
    let mime_types_exists = clean_root.join("conf").join("mime.types").is_file();

    Ok(ApacheBuildInfo {
        server_root: clean_root.display().to_string(),
        httpd_exe: httpd_exe.display().to_string(),
        version,
        major,
        minor,
        patch,
        arch: meta.arch.unwrap_or(pe_arch),
        distribution_label: meta.distribution_label,
        vc_tag: meta.vc_tag,
        mpm: meta.mpm,
        module_magic_number: meta.module_magic_number,
        apr_info: meta.apr_info,
        banner,
        conf_dir_exists,
        mime_types_exists,
        missing_core_dlls,
        modules_count: modules.len(),
        fcgid_module_path,
        is_managed,
        runtime_id,
        source_label: source_label.into(),
    })
}

/// Validates an Apache installation against LocalDev Studio requirements.
pub fn validate_apache_installation(info: &ApacheBuildInfo) -> ApacheValidationReport {
    let mut warnings = Vec::new();
    let mut errors = Vec::new();

    let is_x64 = info.arch == "x64";
    if !is_x64 {
        errors.push("LocalDev Studio requires 64-bit (x64) Apache builds.".into());
    }
    let is_2_4 = info.major == 2 && info.minor == 4;
    if !is_2_4 {
        errors.push(format!(
            "Unsupported Apache version {}. Expected Apache 2.4.x.",
            info.version
        ));
    }

    let vc = check_vc_redist_x64();
    let vc_runtime_ok = vc.state != PrerequisiteState::Missing;
    if !vc_runtime_ok {
        errors.push("Microsoft Visual C++ Redistributable (x64) is missing.".into());
    }

    let core_dlls_ok = info.missing_core_dlls.is_empty();
    if !core_dlls_ok {
        errors.push(format!(
            "Missing core Apache DLL(s): {}",
            info.missing_core_dlls.join(", ")
        ));
    }

    let mime_types_ok = info.mime_types_exists;
    if !mime_types_ok {
        errors.push("Missing conf/mime.types in Apache ServerRoot.".into());
    }

    let has_mod_fcgid = info.fcgid_module_path.is_some();
    if !has_mod_fcgid {
        warnings.push(
            "mod_fcgid.so not found in modules\\; specify a matching mod_fcgid.so build to enable PHP NTS FastCGI."
                .into(),
        );
    }

    ApacheValidationReport {
        is_valid: errors.is_empty(),
        is_x64,
        is_2_4,
        vc_runtime_ok,
        core_dlls_ok,
        mime_types_ok,
        has_mod_fcgid,
        warnings,
        errors,
    }
}

/// Strictly read-only discovery of external Apache installations (Laragon, XAMPP, PATH).
/// Never modifies or registers them as removable managed runtimes.
pub fn detect_external_apache_installations() -> Vec<ApacheInstallation> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut candidates: Vec<(PathBuf, &'static str)> =
        vec![(PathBuf::from(r"C:\xampp\apache"), "xampp")];

    let laragon_root = Path::new(r"C:\laragon\bin\apache");
    if laragon_root.is_dir()
        && let Ok(entries) = fs::read_dir(laragon_root)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.join("bin").join("httpd.exe").is_file() {
                candidates.push((p, "laragon"));
            }
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if dir.join("httpd.exe").is_file()
                && let Some(root) = dir.parent()
            {
                candidates.push((root.to_path_buf(), "path"));
            }
        }
    }

    let mut out = Vec::new();
    for (root, label) in candidates {
        if !root.join("bin").join("httpd.exe").is_file() {
            continue;
        }
        let key = root
            .canonicalize()
            .unwrap_or_else(|_| root.clone())
            .to_string_lossy()
            .to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if let Ok(info) = probe_apache_installation(&root, false, None, label) {
            let validation = validate_apache_installation(&info);
            out.push(ApacheInstallation {
                id: format!("external-{label}-{}", info.version),
                state: ApacheState::DetectedExternal,
                info,
                validation,
                verification_status: VerificationStatus::Unverified,
            });
        }
    }
    out
}

/// Discovers LocalDev-managed Apache runtimes registered in SQLite.
pub fn discover_managed_apache_installations(
    _paths: &StoragePaths,
    db: &MetadataDb,
) -> Result<Vec<ApacheInstallation>, ApacheError> {
    let runtimes = list_registered_runtimes(db)?;
    let mut out = Vec::new();
    for rt in runtimes {
        if rt.kind != RuntimeKind::Apache {
            continue;
        }
        let root = PathBuf::from(&rt.install_dir);
        if let Ok(info) = probe_apache_installation(&root, true, Some(rt.id.clone()), "managed") {
            let validation = validate_apache_installation(&info);
            let state = if validation.is_valid {
                ApacheState::Installed
            } else {
                ApacheState::Failed
            };
            out.push(ApacheInstallation {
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
