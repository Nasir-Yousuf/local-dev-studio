use localdev_runtime::{ChecksumInfo, SignatureInfo, VerificationStatus};
use serde::{Deserialize, Serialize};

/// Verified official Composer references (never invents URLs or public keys).
pub const OFFICIAL_COMPOSER_HOME_URL: &str = "https://getcomposer.org/";
pub const OFFICIAL_COMPOSER_DOWNLOAD_URL: &str = "https://getcomposer.org/download/";
pub const OFFICIAL_COMPOSER_PUBKEYS_URL: &str = "https://composer.github.io/pubkeys.html";
pub const OFFICIAL_COMPOSER_INSTALLER_SIG_URL: &str = "https://composer.github.io/installer.sig";
pub const COMPOSER_LICENSE: &str = "MIT License";
/// Maximum allowed standalone `composer.phar` size (50 MiB).
pub const MAX_COMPOSER_PHAR_BYTES: u64 = 50 * 1024 * 1024;

/// Explicit Composer installation lifecycle states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ComposerState {
    NotInstalled,
    DetectedExternal,
    Downloading,
    Verifying,
    Installed,
    Failed,
    UpdateAvailable,
}

/// Discovered or managed Composer installation record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerInstallation {
    pub id: String,
    pub state: ComposerState,
    pub version: Option<String>,
    pub phar_path: String,
    pub size_bytes: u64,
    pub is_managed: bool,
    pub source_label: String,
    pub verified_with_php: Option<String>,
    pub checksum: Option<ChecksumInfo>,
    pub signature: Option<SignatureInfo>,
    pub verification_status: VerificationStatus,
    pub warnings: Vec<String>,
}

/// Explicit execution context pairing a verified PHP binary with a Composer PHAR.
/// Never relies on ambient Windows `PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerExecutionContext {
    pub php_runtime_id: String,
    pub php_exe: String,
    pub php_ini: Option<String>,
    pub php_version: String,
    pub composer_id: String,
    pub composer_phar: String,
    pub composer_version: String,
    pub composer_home: String,
    pub composer_cache_dir: String,
}

fn default_true() -> bool {
    true
}

/// Curated, typed Composer commands — zero unrestricted shell strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ComposerAction {
    Version,
    Diagnose,
    Validate,
    Install {
        #[serde(default)]
        no_dev: bool,
        #[serde(default)]
        prefer_dist: bool,
    },
    Update {
        #[serde(default)]
        dry_run: bool,
    },
    Require {
        package: String,
        #[serde(default)]
        dev: bool,
    },
    Remove {
        package: String,
        #[serde(default)]
        dev: bool,
    },
    CreateProject {
        package: String,
        target_dir: String,
        #[serde(default)]
        version: Option<String>,
        #[serde(default)]
        stability: Option<String>,
        #[serde(default = "default_true")]
        prefer_dist: bool,
    },
    DumpAutoload {
        #[serde(default)]
        optimize: bool,
    },
    ClearCache,
}

impl ComposerAction {
    /// Returns `true` if the action can modify project files (`composer.json`, `composer.lock`, `vendor/`).
    pub fn is_project_modifying(&self) -> bool {
        matches!(
            self,
            ComposerAction::Install { .. }
                | ComposerAction::Update { dry_run: false }
                | ComposerAction::Require { .. }
                | ComposerAction::Remove { .. }
                | ComposerAction::CreateProject { .. }
                | ComposerAction::DumpAutoload { .. }
        )
    }

    /// Returns `true` if the action requires a validated project directory with `composer.json`.
    pub fn requires_project_dir(&self) -> bool {
        !matches!(
            self,
            ComposerAction::Version
                | ComposerAction::Diagnose
                | ComposerAction::ClearCache
                | ComposerAction::CreateProject { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerExecutionResult {
    pub action: String,
    pub php_exe: String,
    pub php_version: String,
    pub composer_phar: String,
    pub working_dir: Option<String>,
    pub exit_code: Option<i32>,
    pub succeeded: bool,
    pub duration_ms: u64,
    pub stdout_lines: Vec<String>,
    pub stderr_lines: Vec<String>,
    pub modified_project: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerUpdateCheck {
    pub current_version: Option<String>,
    pub latest_stable_version: Option<String>,
    pub update_available: bool,
    pub checked_source: String,
    pub note: String,
}

/// Safe managed Composer settings (stored separately in `<DataRoot>\config\composer\config.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComposerConfigSettings {
    pub process_timeout_secs: u64,
    pub cache_ttl_secs: u64,
    pub preferred_install: String,
    pub http_proxy: Option<String>,
    pub https_proxy: Option<String>,
    pub extra_repositories: Vec<String>,
}

impl Default for ComposerConfigSettings {
    fn default() -> Self {
        Self {
            process_timeout_secs: 300,
            cache_ttl_secs: 15_552_000,
            preferred_install: "dist".into(),
            http_proxy: None,
            https_proxy: None,
            extra_repositories: Vec::new(),
        }
    }
}
