use localdev_process::ProcessSummary;
use localdev_runtime::VerificationStatus;
use serde::{Deserialize, Serialize};

/// Official ASF references (source code only — ASF does NOT distribute official Windows binaries).
pub const OFFICIAL_APACHE_HOME_URL: &str = "https://httpd.apache.org/";
pub const OFFICIAL_APACHE_WIN_DOCS_URL: &str =
    "https://httpd.apache.org/docs/2.4/platform/windows.html";
pub const OFFICIAL_APACHE_MOD_FCGID_DOCS_URL: &str =
    "https://httpd.apache.org/docs/2.4/mod/mod_fcgid.html";
pub const OFFICIAL_APACHE_LICENSE_URL: &str = "https://www.apache.org/licenses/LICENSE-2.0";

/// Third-party community Windows x64 binary provider (explicitly NOT an official ASF release).
pub const APACHE_LOUNGE_DOWNLOAD_URL: &str = "https://www.apachelounge.com/download/";
pub const APACHE_LICENSE: &str =
    "Apache License 2.0 (third-party Windows binary dependencies retain their own licenses)";

/// Conservative defaults for local Windows `mod_fcgid` development.
/// Parity invariant: `FcgidMaxRequestsPerProcess == PHP_FCGI_MAX_REQUESTS`.
pub const DEFAULT_FCGID_MAX_PROCESSES: u32 = 16;
pub const DEFAULT_FCGID_MAX_PROCESSES_PER_CLASS: u32 = 4;
pub const DEFAULT_FCGID_MAX_REQUEST_LEN: u64 = 67_108_864; // 64 MiB
pub const DEFAULT_FCGID_IO_TIMEOUT_SECS: u32 = 120;
pub const DEFAULT_FCGID_CONNECT_TIMEOUT_SECS: u32 = 15;
pub const DEFAULT_FCGID_MAX_REQUESTS_PER_PROCESS: u32 = 1000;

/// Explicit Apache lifecycle & installation states.
/// A spawned process enters `Running`, never `Healthy`, until an HTTP probe succeeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ApacheState {
    NotInstalled,
    DetectedExternal,
    Importing,
    Verifying,
    Installed,
    Configured,
    Starting,
    Running,
    Healthy,
    Degraded,
    Stopping,
    Stopped,
    Crashed,
    Failed,
}

/// Discovered Apache loadable module (`.so`) inside `<ServerRoot>\modules\`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApacheModuleInfo {
    pub filename: String,
    pub path: String,
    pub arch: Option<String>,
    pub size_bytes: u64,
    pub valid_pe: bool,
}

/// Detailed metadata probed from a real `httpd.exe` binary (read-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApacheBuildInfo {
    pub server_root: String,
    pub httpd_exe: String,
    pub version: String,
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    pub arch: String,
    pub distribution_label: String,
    pub vc_tag: Option<String>,
    pub mpm: Option<String>,
    pub module_magic_number: Option<String>,
    pub apr_info: Option<String>,
    pub banner: String,
    pub conf_dir_exists: bool,
    pub mime_types_exists: bool,
    pub missing_core_dlls: Vec<String>,
    pub modules_count: usize,
    pub fcgid_module_path: Option<String>,
    pub is_managed: bool,
    pub runtime_id: Option<String>,
    pub source_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApacheValidationReport {
    pub is_valid: bool,
    pub is_x64: bool,
    pub is_2_4: bool,
    pub vc_runtime_ok: bool,
    pub core_dlls_ok: bool,
    pub mime_types_ok: bool,
    pub has_mod_fcgid: bool,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

/// Combined installation record for the UI & IPC surface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApacheInstallation {
    pub id: String,
    pub state: ApacheState,
    pub info: ApacheBuildInfo,
    pub validation: ApacheValidationReport,
    pub verification_status: VerificationStatus,
}

/// Strictly validated FastCGI readiness report (enforces PHP NTS x64 + `php-cgi.exe` + `mod_fcgid`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FastCgiValidationReport {
    pub compatible: bool,
    pub apache_runtime_id: Option<String>,
    pub fcgid_module_path: Option<String>,
    pub fcgid_arch: Option<String>,
    pub php_runtime_id: Option<String>,
    pub php_version: Option<String>,
    pub php_arch: Option<String>,
    pub php_is_nts: bool,
    pub php_cgi_exe: Option<String>,
    pub php_ini_path: Option<String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// Managed Apache configuration settings (never modifies external `httpd.conf`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApacheConfigSettings {
    pub bind_address: String,
    pub port: u16,
    pub server_name: String,
    pub document_root: String,
    pub directory_index: String,
    pub allow_override: String,
    pub enable_directory_listing: bool,
    pub fastcgi_enabled: bool,
    pub fcgid_module_path: Option<String>,
    pub php_runtime_id: Option<String>,
    pub fcgid_max_processes: u32,
    pub fcgid_max_processes_per_class: u32,
    pub fcgid_max_request_len: u64,
    pub fcgid_io_timeout_secs: u32,
    pub fcgid_connect_timeout_secs: u32,
    pub fcgid_max_requests_per_process: u32,
}

impl ApacheConfigSettings {
    pub fn default_for_root(default_doc_root: String) -> Self {
        Self {
            bind_address: "127.0.0.1".into(),
            port: 80,
            server_name: "127.0.0.1".into(),
            document_root: default_doc_root,
            directory_index: "index.php index.html".into(),
            allow_override: "All".into(),
            enable_directory_listing: false,
            fastcgi_enabled: false,
            fcgid_module_path: None,
            php_runtime_id: None,
            fcgid_max_processes: DEFAULT_FCGID_MAX_PROCESSES,
            fcgid_max_processes_per_class: DEFAULT_FCGID_MAX_PROCESSES_PER_CLASS,
            fcgid_max_request_len: DEFAULT_FCGID_MAX_REQUEST_LEN,
            fcgid_io_timeout_secs: DEFAULT_FCGID_IO_TIMEOUT_SECS,
            fcgid_connect_timeout_secs: DEFAULT_FCGID_CONNECT_TIMEOUT_SECS,
            fcgid_max_requests_per_process: DEFAULT_FCGID_MAX_REQUESTS_PER_PROCESS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApacheConfigUpdateResult {
    pub config_path: String,
    pub fcgid_config_path: Option<String>,
    pub backup_path: Option<String>,
    pub validation_output: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApacheStatusSnapshot {
    pub state: ApacheState,
    pub active_runtime_id: Option<String>,
    pub version: Option<String>,
    pub httpd_exe: Option<String>,
    pub server_root: Option<String>,
    pub config_path: String,
    pub bind_address: String,
    pub port: u16,
    pub document_root: String,
    pub fastcgi_enabled: bool,
    pub selected_php_runtime_id: Option<String>,
    pub selected_php_cgi: Option<String>,
    pub pid: Option<u32>,
    pub http_healthy: bool,
    pub last_health_message: Option<String>,
    pub process: Option<ProcessSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApacheDiagnostics {
    pub status: ApacheStatusSnapshot,
    pub loaded_modules: Vec<String>,
    pub vhost_dump: String,
    pub syntax_ok: bool,
    pub syntax_output: String,
    pub orphan_php_cgi_pids: Vec<u32>,
    pub fastcgi: Option<FastCgiValidationReport>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApacheLogResult {
    pub log_kind: String,
    pub file_path: String,
    pub lines: Vec<String>,
    pub truncated: bool,
}
