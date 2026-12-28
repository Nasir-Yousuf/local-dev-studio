pub mod detect;
pub mod error;
pub mod model;

pub use detect::{
    check_apache_dlls, detect_external_apache_installations, discover_managed_apache_installations,
    discover_modules, inspect_pe_arch, parse_apache_build_info, parse_apache_version,
    parse_loaded_modules, probe_apache_installation, strip_verbatim_path,
    validate_apache_installation,
};
pub use error::ApacheError;
pub use model::{
    APACHE_LICENSE, APACHE_LOUNGE_DOWNLOAD_URL, ApacheBuildInfo, ApacheConfigSettings,
    ApacheConfigUpdateResult, ApacheDiagnostics, ApacheInstallation, ApacheLogResult,
    ApacheModuleInfo, ApacheState, ApacheStatusSnapshot, ApacheValidationReport,
    DEFAULT_FCGID_CONNECT_TIMEOUT_SECS, DEFAULT_FCGID_IO_TIMEOUT_SECS, DEFAULT_FCGID_MAX_PROCESSES,
    DEFAULT_FCGID_MAX_PROCESSES_PER_CLASS, DEFAULT_FCGID_MAX_REQUEST_LEN,
    DEFAULT_FCGID_MAX_REQUESTS_PER_PROCESS, FastCgiValidationReport, OFFICIAL_APACHE_HOME_URL,
    OFFICIAL_APACHE_LICENSE_URL, OFFICIAL_APACHE_MOD_FCGID_DOCS_URL, OFFICIAL_APACHE_WIN_DOCS_URL,
};
