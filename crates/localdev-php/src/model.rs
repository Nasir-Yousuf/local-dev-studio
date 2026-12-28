use serde::{Deserialize, Serialize};

/// Core Laravel extension matrix tracked by LocalDev Studio (Windows PHP 8.x).
pub const LARAVEL_EXTENSIONS: &[(&str, &str, bool)] = &[
    ("openssl", "php_openssl.dll", true),
    ("pdo", "php_pdo.dll", true),
    ("pdo_mysql", "php_pdo_mysql.dll", true),
    ("mbstring", "php_mbstring.dll", true),
    ("tokenizer", "php_tokenizer.dll", true),
    ("xml", "php_xml.dll", true),
    ("ctype", "php_ctype.dll", true),
    ("json", "php_json.dll", true),
    ("bcmath", "php_bcmath.dll", true),
    ("fileinfo", "php_fileinfo.dll", true),
    ("curl", "php_curl.dll", true),
    ("gd", "php_gd.dll", false),
    ("intl", "php_intl.dll", false),
    ("zip", "php_zip.dll", false),
    ("sodium", "php_sodium.dll", false),
];

/// Detailed metadata probed from a real `php.exe` binary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhpBuildInfo {
    pub executable_path: String,
    pub cgi_executable_path: Option<String>,
    pub version: String,
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    pub thread_safe: bool,
    pub is_nts: bool,
    pub arch: String,
    pub vc_tag: Option<String>,
    pub banner: String,
    pub loaded_ini: Option<String>,
    pub managed_ini: Option<String>,
    pub extension_dir: Option<String>,
    pub enabled_extensions: Vec<String>,
    pub available_extension_dlls: Vec<String>,
    pub is_managed: bool,
    pub runtime_id: Option<String>,
    pub source_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionStatus {
    pub name: String,
    pub dll_name: String,
    pub enabled: bool,
    pub dll_present: bool,
    pub built_in: bool,
    pub laravel_required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhpValidationReport {
    pub is_valid: bool,
    pub meets_target_version: bool,
    pub is_nts: bool,
    pub is_x64: bool,
    pub vc_runtime_ok: bool,
    pub has_php_cgi: bool,
    pub extensions_dir_exists: bool,
    pub laravel_extensions: Vec<ExtensionStatus>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

/// Verified CLI selection contract exposed to Phase 3C (Composer) without relying on ambient PATH.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhpCliSelection {
    pub runtime_id: Option<String>,
    pub php_exe: String,
    pub php_cgi_exe: Option<String>,
    pub php_ini: Option<String>,
    pub version: String,
    pub is_nts: bool,
    pub arch: String,
    pub verified: bool,
    pub verified_banner: String,
}
