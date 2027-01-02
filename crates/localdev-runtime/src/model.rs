use serde::{Deserialize, Serialize};

use crate::error::RuntimeError;

pub const RUNTIME_MARKER_FILENAME: &str = ".localdev-runtime.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeKind {
    Php,
    Apache,
    Nginx,
    Mysql,
    Composer,
}

impl RuntimeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RuntimeKind::Php => "php",
            RuntimeKind::Apache => "apache",
            RuntimeKind::Nginx => "nginx",
            RuntimeKind::Mysql => "mysql",
            RuntimeKind::Composer => "composer",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "php" => Some(RuntimeKind::Php),
            "apache" => Some(RuntimeKind::Apache),
            "nginx" => Some(RuntimeKind::Nginx),
            "mysql" => Some(RuntimeKind::Mysql),
            "composer" => Some(RuntimeKind::Composer),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeArch {
    X64,
    X86,
}

impl RuntimeArch {
    pub fn as_str(self) -> &'static str {
        match self {
            RuntimeArch::X64 => "x64",
            RuntimeArch::X86 => "x86",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistributionSource {
    OfficialGuide,
    LocalImport,
    ExternalDetected,
}

impl DistributionSource {
    pub fn as_db_source(self) -> &'static str {
        match self {
            DistributionSource::ExternalDetected => "external",
            DistributionSource::OfficialGuide | DistributionSource::LocalImport => "managed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallStatus {
    Staging,
    Installed,
    Validating,
    Invalid,
    Interrupted,
    Removing,
}

impl InstallStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            InstallStatus::Staging => "staging",
            InstallStatus::Installed => "installed",
            InstallStatus::Validating => "validating",
            InstallStatus::Invalid => "invalid",
            InstallStatus::Interrupted => "interrupted",
            InstallStatus::Removing => "removing",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Verified,
    ChecksumMismatch,
    Unverified,
    SignatureInvalid,
    SignatureUnavailable,
}

impl VerificationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            VerificationStatus::Verified => "verified",
            VerificationStatus::ChecksumMismatch => "checksum_mismatch",
            VerificationStatus::Unverified => "unverified",
            VerificationStatus::SignatureInvalid => "signature_invalid",
            VerificationStatus::SignatureUnavailable => "signature_unavailable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChecksumAlgorithm {
    Sha256,
    Sha384,
}

impl ChecksumAlgorithm {
    pub fn as_str(self) -> &'static str {
        match self {
            ChecksumAlgorithm::Sha256 => "sha256",
            ChecksumAlgorithm::Sha384 => "sha384",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecksumInfo {
    pub algorithm: ChecksumAlgorithm,
    pub expected: Option<String>,
    pub actual: String,
    pub matched: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureFormat {
    GpgAsc,
    OpenSslSig,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignatureInfo {
    pub format: SignatureFormat,
    pub signature_path: Option<String>,
    pub verified: bool,
    pub note: String,
}

/// Complete structured metadata for an isolated runtime installation.
/// Persisted both in SQLite (`runtimes.metadata_json`) and as `.localdev-runtime.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeMetadata {
    pub schema: u32,
    pub id: String,
    pub kind: RuntimeKind,
    pub version: String,
    pub arch: RuntimeArch,
    pub os: String,
    pub source: DistributionSource,
    pub install_dir: String,
    pub import_source_filename: Option<String>,
    pub checksum: ChecksumInfo,
    pub signature: SignatureInfo,
    pub install_status: InstallStatus,
    pub verification_status: VerificationStatus,
    pub created_at: String,
    pub verified_at: Option<String>,
    pub notes: Option<String>,
}

/// Official vendor download guide entry (never scrapes or hotlinks).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficialVendorGuide {
    pub kind: RuntimeKind,
    pub display_name: String,
    pub official_url: String,
    pub license: String,
    pub filename_hint: String,
    pub verification_note: String,
}

pub fn official_vendor_guides() -> Vec<OfficialVendorGuide> {
    vec![
        OfficialVendorGuide {
            kind: RuntimeKind::Php,
            display_name: "PHP for Windows (NTS x64)".into(),
            official_url: "https://windows.php.net/".into(),
            license: "PHP License v3.01".into(),
            filename_hint: "php-8.x.y-nts-Win32-vs17-x64.zip".into(),
            verification_note: "Verify SHA-256 against the official windows.php.net releases.json manifest.".into(),
        },
        OfficialVendorGuide {
            kind: RuntimeKind::Nginx,
            display_name: "Nginx for Windows (stable)".into(),
            official_url: "https://nginx.org/en/download.html".into(),
            license: "BSD-2-Clause".into(),
            filename_hint: "nginx-1.x.y.zip".into(),
            verification_note: "Bundled standalone archive verified by SHA-256 from nginx.org.".into(),
        },
        OfficialVendorGuide {
            kind: RuntimeKind::Apache,
            display_name: "Apache HTTP Server 2.4 (Win64 + mod_fcgid)".into(),
            official_url: "https://www.apachelounge.com/download/".into(),
            license: "Apache License 2.0 (Apache Lounge community build)".into(),
            filename_hint: "httpd-2.4.x-...-Win64-VS18.zip / mod_fcgid-2.3.x-win64-VS18.zip".into(),
            verification_note: "Verify PGP (.asc) signature from Apache Lounge. Do not hotlink or scrape.".into(),
        },
        OfficialVendorGuide {
            kind: RuntimeKind::Mysql,
            display_name: "MySQL Community Server (8.4 LTS / 9.7 LTS ZIP)".into(),
            official_url: "https://dev.mysql.com/downloads/mysql/".into(),
            license: "GPLv2 (Oracle dual-licensed — never bundled in non-GPL apps)".into(),
            filename_hint: "mysql-8.4.x-winx64.zip".into(),
            verification_note: "Verify detached GPG (.asc) signature from Oracle MySQL Release Engineering. MD5 alone is insufficient.".into(),
        },
        OfficialVendorGuide {
            kind: RuntimeKind::Composer,
            display_name: "Composer (composer.phar)".into(),
            official_url: "https://getcomposer.org/download/".into(),
            license: "MIT License".into(),
            filename_hint: "composer.phar".into(),
            verification_note: "Verify SHA-384 and official OpenSSL .sig signature from getcomposer.org.".into(),
        },
    ]
}

/// Candidate archive detected in a Downloads directory (read-only filename scan).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedArchive {
    pub path: String,
    pub filename: String,
    pub size_bytes: u64,
    pub guessed_kind: Option<RuntimeKind>,
    pub guessed_version: Option<String>,
    pub guessed_arch: Option<RuntimeArch>,
    pub suggested_id: Option<String>,
    pub source_label: String,
    pub has_adjacent_signature: bool,
}

/// Metadata parsed heuristically from an official runtime archive filename.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedArchiveName {
    pub kind: RuntimeKind,
    pub version: Option<String>,
    pub arch: RuntimeArch,
    pub suggested_id: String,
    pub is_nts: Option<bool>,
}

fn extract_leading_version(s: &str) -> Option<String> {
    let mut chars = s.chars().peekable();
    let mut out = String::new();
    let mut saw_digit = false;
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            saw_digit = true;
            out.push(c);
            chars.next();
        } else if c == '.' && saw_digit {
            out.push(c);
            chars.next();
        } else {
            break;
        }
    }
    let trimmed = out.trim_end_matches('.');
    if saw_digit && trimmed.contains('.') {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Parses an official PHP, Apache, MySQL, or Composer archive filename into safe defaults
/// so users can import detected downloads in one click without typing IDs or versions.
pub fn parse_runtime_filename(filename: &str) -> Option<ParsedArchiveName> {
    let lower = filename.to_ascii_lowercase();
    let arch = if lower.contains("x86")
        || lower.contains("win32") && !lower.contains("x64") && !lower.contains("win64")
    {
        RuntimeArch::X86
    } else {
        RuntimeArch::X64
    };

    if let Some(rest) = lower
        .strip_prefix("php-")
        .filter(|_| lower.ends_with(".zip"))
    {
        let version = extract_leading_version(rest);
        let is_nts = Some(lower.contains("-nts-"));
        let suffix = if lower.contains("-nts-") {
            "-nts"
        } else {
            "-ts"
        };
        let suggested_id = version
            .as_deref()
            .map(|v| format!("php-{v}{suffix}"))
            .unwrap_or_else(|| format!("php-local{suffix}"));
        return Some(ParsedArchiveName {
            kind: RuntimeKind::Php,
            version,
            arch,
            suggested_id,
            is_nts,
        });
    }

    if let Some(rest) = lower
        .strip_prefix("mysql-")
        .filter(|_| lower.ends_with(".zip"))
    {
        let version = extract_leading_version(rest);
        let suggested_id = version
            .as_deref()
            .map(|v| format!("mysql-{v}"))
            .unwrap_or_else(|| "mysql-local".into());
        return Some(ParsedArchiveName {
            kind: RuntimeKind::Mysql,
            version,
            arch: RuntimeArch::X64,
            suggested_id,
            is_nts: None,
        });
    }

    if lower.starts_with("nginx-") && lower.ends_with(".zip") {
        let rest = lower.strip_prefix("nginx-").unwrap_or("");
        let version = extract_leading_version(rest);
        let suggested_id = version
            .as_deref()
            .map(|v| format!("nginx-{v}"))
            .unwrap_or_else(|| "nginx-local".into());
        return Some(ParsedArchiveName {
            kind: RuntimeKind::Nginx,
            version,
            arch: RuntimeArch::X64,
            suggested_id,
            is_nts: None,
        });
    }

    if lower.starts_with("httpd-") && lower.ends_with(".zip") {
        let rest = lower.strip_prefix("httpd-").unwrap_or("");
        let version = extract_leading_version(rest);
        let suggested_id = version
            .as_deref()
            .map(|v| format!("apache-{v}"))
            .unwrap_or_else(|| "apache-local".into());
        return Some(ParsedArchiveName {
            kind: RuntimeKind::Apache,
            version,
            arch: if lower.contains("win64") || lower.contains("x64") {
                RuntimeArch::X64
            } else {
                RuntimeArch::X86
            },
            suggested_id,
            is_nts: None,
        });
    }

    if lower == "composer.phar" || (lower.starts_with("composer") && lower.ends_with(".phar")) {
        let version = lower
            .strip_prefix("composer-")
            .and_then(extract_leading_version);
        let suggested_id = version
            .as_deref()
            .map(|v| format!("composer-{v}"))
            .unwrap_or_else(|| "composer-local".into());
        return Some(ParsedArchiveName {
            kind: RuntimeKind::Composer,
            version,
            arch: RuntimeArch::X64,
            suggested_id,
            is_nts: None,
        });
    }

    None
}

/// Validates a safe runtime ID (`a-z`, `0-9`, `.`, `-`, `_`; no path separators or `..`).
pub fn validate_runtime_id(id: &str) -> Result<(), RuntimeError> {
    if id.is_empty()
        || id.len() > 80
        || id.contains("..")
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
    {
        return Err(RuntimeError::Validation(
            "Runtime ID must be 1–80 ASCII characters containing only letters, digits, '.', '-', or '_' (no '..').".into(),
        ));
    }
    Ok(())
}

/// Validates a clean version string (e.g. `8.4.1`, `2.4.71`, `2.8.12`).
pub fn validate_version_string(version: &str) -> Result<(), RuntimeError> {
    if version.is_empty()
        || version.len() > 40
        || version.contains("..")
        || !version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
    {
        return Err(RuntimeError::Validation(
            "Version must contain only ASCII letters, digits, '.', '-', or '_'.".into(),
        ));
    }
    Ok(())
}
