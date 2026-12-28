use serde::{Deserialize, Serialize};

use crate::error::RuntimeError;

pub const RUNTIME_MARKER_FILENAME: &str = ".localdev-runtime.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeKind {
    Php,
    Apache,
    Mysql,
    Composer,
}

impl RuntimeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RuntimeKind::Php => "php",
            RuntimeKind::Apache => "apache",
            RuntimeKind::Mysql => "mysql",
            RuntimeKind::Composer => "composer",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "php" => Some(RuntimeKind::Php),
            "apache" => Some(RuntimeKind::Apache),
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

/// Candidate archive detected in the user's Downloads directory (read-only filename scan).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedArchive {
    pub path: String,
    pub filename: String,
    pub size_bytes: u64,
    pub guessed_kind: Option<RuntimeKind>,
    pub has_adjacent_signature: bool,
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
