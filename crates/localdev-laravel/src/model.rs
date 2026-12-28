use localdev_core::ProjectHealthStatus;
use serde::{Deserialize, Serialize};

/// Non-secret database indicators parsed read-only from `.env` (never contains `DB_PASSWORD`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseIndicators {
    pub connection: Option<String>,
    pub host: Option<String>,
    pub port: Option<String>,
    pub database: Option<String>,
    pub username: Option<String>,
    pub has_password: bool,
    pub is_mysql_like: bool,
}

/// Strictly read-only inspection result for a candidate Laravel project directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectDiscoveryReport {
    pub root_path: String,
    pub canonical_root_key: String,
    pub suggested_name: String,
    pub is_laravel_project: bool,
    pub has_composer_json: bool,
    pub composer_json_valid: bool,
    pub has_composer_lock: bool,
    pub has_artisan: bool,
    pub artisan_signature_valid: bool,
    pub has_vendor_autoload: bool,
    pub has_public_dir: bool,
    pub has_public_index: bool,
    pub has_env_file: bool,
    pub has_env_example: bool,
    pub has_app_key: bool,
    pub has_storage_logs_dir: bool,
    pub has_bootstrap_app: bool,
    pub has_legacy_http_kernel: bool,
    pub laravel_requirement: Option<String>,
    pub laravel_installed_version: Option<String>,
    pub php_requirement: Option<String>,
    pub php_lock_requirement: Option<String>,
    pub required_extensions: Vec<String>,
    pub composer_runtime_requirement: Option<String>,
    pub apache_document_root: Option<String>,
    pub apache_docroot_compatible: bool,
    pub apache_docroot_note: Option<String>,
    pub database: DatabaseIndicators,
    pub health_status: ProjectHealthStatus,
    pub warnings: Vec<String>,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompatibilityStatus {
    Compatible,
    Warning,
    MissingRequirement,
    Incompatible,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityCheck {
    pub id: String,
    pub label: String,
    pub status: CompatibilityStatus,
    pub message: String,
    pub remediation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityReport {
    pub overall: CompatibilityStatus,
    pub php_runtime_id: Option<String>,
    pub php_version: Option<String>,
    pub checks: Vec<CompatibilityCheck>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvEntryView {
    pub key: String,
    pub value: String,
    pub is_secret: bool,
    pub masked: bool,
    pub line_number: usize,
    pub quoted: Option<char>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvView {
    pub file_path: String,
    pub sha256: String,
    pub entries: Vec<EnvEntryView>,
    pub line_ending: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvEdit {
    pub key: String,
    pub value: String,
    #[serde(default)]
    pub remove: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvDiffKind {
    Add,
    Modify,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvDiffLine {
    pub kind: EnvDiffKind,
    pub key: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub is_secret: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvDiffPreview {
    pub file_path: String,
    pub current_sha256: String,
    pub changes: Vec<EnvDiffLine>,
    pub has_changes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvApplyResult {
    pub file_path: String,
    pub backup_path: Option<String>,
    pub new_sha256: String,
    pub applied_changes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaravelLogFile {
    pub name: String,
    pub size_bytes: u64,
    pub modified_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaravelLogTailResult {
    pub filename: String,
    pub file_size_bytes: u64,
    pub total_lines_scanned: usize,
    pub offset_from_end: usize,
    pub lines: Vec<String>,
    pub has_more: bool,
    pub truncated: bool,
}
