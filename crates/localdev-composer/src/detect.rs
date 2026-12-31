use std::collections::BTreeSet;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use localdev_core::{MetadataDb, StoragePaths};
use localdev_runtime::{
    ArchiveFormat, RuntimeKind, VerificationStatus, list_registered_runtimes,
    validate_archive_magic,
};
use localdev_win::CREATE_NO_WINDOW;

use crate::error::ComposerError;
use crate::model::{ComposerInstallation, ComposerState};

/// Extracts the semantic version (e.g. `2.10.3`) from `Composer version 2.10.3 2026-08-27 ...`.
pub fn parse_composer_version(output: &str) -> Option<String> {
    for line in output.lines() {
        let trimmed = line.trim();
        let rest = if let Some(r) = trimmed.strip_prefix("Composer version ") {
            r
        } else if let Some(r) = trimmed.strip_prefix("Composer ") {
            r
        } else {
            continue;
        };
        let token = rest.split_whitespace().next()?;
        let clean = token.trim_start_matches('v');
        let mut parts = clean.split('.');
        let major = parts.next()?.parse::<u32>().ok();
        let minor = parts.next().and_then(|s| s.parse::<u32>().ok());
        if major.is_some() && minor.is_some() {
            return Some(clean.to_string());
        }
    }
    None
}

/// Validates a PHAR file's magic stub (never executes it).
pub fn validate_phar_file(phar_path: &Path) -> Result<(), ComposerError> {
    if !phar_path.is_file() {
        return Err(ComposerError::InvalidPhar(format!(
            "PHAR file does not exist: {}",
            phar_path.display()
        )));
    }
    match validate_archive_magic(phar_path) {
        Ok(ArchiveFormat::Phar) => Ok(()),
        Ok(ArchiveFormat::Zip) => Err(ComposerError::InvalidPhar(format!(
            "{} is a ZIP file, not a Composer PHAR.",
            phar_path.display()
        ))),
        Err(e) => Err(ComposerError::InvalidPhar(e.to_string())),
    }
}

/// Strips Windows extended-length verbatim prefix (`\\?\`) before passing paths to PHP CLI,
/// because `php.exe` on Windows rejects `\\?\C:\...` as an input file argument.
pub(crate) fn strip_verbatim_path(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{stripped}"))
    } else if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path.to_path_buf()
    }
}

/// Probes a real `composer.phar` using an **explicit** `php.exe` (and optional `-c <php_ini>`).
/// Never relies on ambient Windows `PATH`.
pub fn probe_composer_with_php(
    php_exe: &Path,
    php_ini: Option<&Path>,
    phar_path: &Path,
) -> Result<String, ComposerError> {
    let clean_php = strip_verbatim_path(php_exe);
    let clean_phar = strip_verbatim_path(phar_path);
    validate_phar_file(&clean_phar)?;
    if !clean_php.is_file() {
        return Err(ComposerError::Validation(format!(
            "PHP executable does not exist: {}",
            clean_php.display()
        )));
    }

    let mut cmd = Command::new(&clean_php);
    // Always pass `-n` before `-c <ini>` so ambient Windows registry / XAMPP / Laragon php.ini
    // and PHP_INI_SCAN_DIR can never leak into managed Composer probing.
    cmd.arg("-n");
    if let Some(ini) = php_ini
        && ini.is_file()
    {
        cmd.arg("-c").arg(strip_verbatim_path(ini));
    }
    cmd.arg(&clean_phar)
        .arg("--version")
        .arg("--no-interaction")
        .arg("--no-ansi")
        .env_remove("PHPRC")
        .env_remove("PHP_INI_SCAN_DIR")
        .env_remove("COMPOSER")
        .env_remove("COMPOSER_HOME")
        .env_remove("COMPOSER_CACHE_DIR")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let output = cmd.output().map_err(|source| ComposerError::Io {
        path: clean_php.display().to_string(),
        source,
    })?;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let combined = format!("{stdout}\n{stderr}");

    if !output.status.success() {
        return Err(ComposerError::ExecutionFailed(format!(
            "composer --version failed (exit {:?}): {}",
            output.status.code(),
            combined.trim()
        )));
    }

    parse_composer_version(&combined).ok_or_else(|| {
        ComposerError::InvalidPhar(format!(
            "Could not parse Composer version from output: {}",
            combined.trim()
        ))
    })
}

/// Strictly read-only detection of external Composer PHAR installations
/// (ComposerSetup, Laragon, PATH). Never modifies them.
pub fn detect_external_composers(
    probe_php: Option<(&Path, Option<&Path>)>,
) -> Vec<ComposerInstallation> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut candidates: Vec<(PathBuf, &'static str)> = vec![
        (
            PathBuf::from(r"C:\ProgramData\ComposerSetup\bin\composer.phar"),
            "composer-setup",
        ),
        (
            PathBuf::from(r"C:\laragon\bin\composer\composer.phar"),
            "laragon",
        ),
    ];

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let phar = dir.join("composer.phar");
            if phar.is_file() {
                candidates.push((phar, "path"));
            }
        }
    }

    let mut found = Vec::new();
    for (phar, label) in candidates {
        if !phar.is_file() {
            continue;
        }
        let key = phar
            .canonicalize()
            .unwrap_or_else(|_| phar.clone())
            .to_string_lossy()
            .to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }

        let size_bytes = fs::metadata(&phar).map(|m| m.len()).unwrap_or(0);
        let mut warnings = Vec::new();
        let (version, verified_with_php) = if let Some((php_exe, php_ini)) = probe_php {
            match probe_composer_with_php(php_exe, php_ini, &phar) {
                Ok(ver) => (Some(ver), Some(php_exe.display().to_string())),
                Err(e) => {
                    warnings.push(format!("Probe failed: {e}"));
                    (None, None)
                }
            }
        } else {
            if let Err(e) = validate_phar_file(&phar) {
                warnings.push(format!("PHAR check failed: {e}"));
            } else {
                warnings.push(
                    "Select a PHP runtime to verify this Composer PHAR is executable.".into(),
                );
            }
            (None, None)
        };

        found.push(ComposerInstallation {
            id: format!("external-{label}"),
            state: ComposerState::DetectedExternal,
            version,
            phar_path: phar.display().to_string(),
            size_bytes,
            is_managed: false,
            source_label: label.into(),
            verified_with_php,
            checksum: None,
            signature: None,
            verification_status: VerificationStatus::Unverified,
            warnings,
        });
    }

    found
}

/// Lists LocalDev-managed Composer installations registered in SQLite.
pub fn discover_managed_composers(
    _paths: &StoragePaths,
    db: &MetadataDb,
    probe_php: Option<(&Path, Option<&Path>)>,
) -> Result<Vec<ComposerInstallation>, ComposerError> {
    let runtimes = list_registered_runtimes(db)?;
    let mut out = Vec::new();

    for rt in runtimes {
        if rt.kind != RuntimeKind::Composer {
            continue;
        }
        let phar = PathBuf::from(&rt.install_dir).join("composer.phar");
        let size_bytes = fs::metadata(&phar).map(|m| m.len()).unwrap_or(0);
        let mut warnings = Vec::new();

        let (state, version, verified_with_php) = if !phar.is_file() {
            warnings.push("composer.phar is missing from install directory.".into());
            (ComposerState::Failed, Some(rt.version.clone()), None)
        } else if let Some((php_exe, php_ini)) = probe_php {
            match probe_composer_with_php(php_exe, php_ini, &phar) {
                Ok(ver) => (
                    ComposerState::Installed,
                    Some(ver),
                    Some(php_exe.display().to_string()),
                ),
                Err(e) => {
                    warnings.push(format!("Runtime check failed: {e}"));
                    (ComposerState::Failed, Some(rt.version.clone()), None)
                }
            }
        } else {
            (ComposerState::Installed, Some(rt.version.clone()), None)
        };

        out.push(ComposerInstallation {
            id: rt.id,
            state,
            version,
            phar_path: phar.display().to_string(),
            size_bytes,
            is_managed: true,
            source_label: "managed".into(),
            verified_with_php,
            checksum: Some(rt.checksum),
            signature: Some(rt.signature),
            verification_status: rt.verification_status,
            warnings,
        });
    }

    Ok(out)
}
