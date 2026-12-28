pub mod config;
pub mod detect;
pub mod error;
pub mod fastcgi;
pub mod logs;
pub mod model;
pub mod supervision;
pub mod vhost;

pub use config::{
    apply_managed_apache_config, ensure_default_web_assets, find_enabled_php_vhosts,
    find_enabled_php_vhosts_in_dir, httpd_conf_includes_fcgid, managed_fcgid_conf_path,
    managed_health_file_path, managed_httpd_conf_path, render_managed_httpd_conf, run_httpd_check,
    update_directive_preserving, validate_document_root,
};
pub use detect::{
    check_apache_dlls, detect_external_apache_installations, discover_managed_apache_installations,
    discover_modules, inspect_pe_arch, parse_apache_build_info, parse_apache_version,
    parse_loaded_modules, probe_apache_installation, strip_verbatim_path,
    validate_apache_installation,
};
pub use error::ApacheError;
pub use fastcgi::{
    DOTENV_FILES_PATTERN, PHP_NON_EXEC_SOURCE_PATTERN, PHP_SOURCE_FILES_PATTERN,
    default_fcgid_max_requests, format_apache_path, render_dotenv_deny_block,
    render_fcgid_cmd_options, render_fcgid_conf, render_php_deny_block,
    render_php_non_exec_deny_block, validate_fastcgi_integration,
};
pub use logs::read_apache_log_tail;
pub use model::{
    APACHE_LICENSE, APACHE_LOUNGE_DOWNLOAD_URL, ApacheBuildInfo, ApacheConfigSettings,
    ApacheConfigUpdateResult, ApacheDiagnostics, ApacheInstallation, ApacheLogResult,
    ApacheModuleInfo, ApacheState, ApacheStatusSnapshot, ApacheValidationReport,
    DEFAULT_FCGID_CONNECT_TIMEOUT_SECS, DEFAULT_FCGID_IO_TIMEOUT_SECS, DEFAULT_FCGID_MAX_PROCESSES,
    DEFAULT_FCGID_MAX_PROCESSES_PER_CLASS, DEFAULT_FCGID_MAX_REQUEST_LEN,
    DEFAULT_FCGID_MAX_REQUESTS_PER_PROCESS, FastCgiValidationReport, OFFICIAL_APACHE_HOME_URL,
    OFFICIAL_APACHE_LICENSE_URL, OFFICIAL_APACHE_MOD_FCGID_DOCS_URL, OFFICIAL_APACHE_WIN_DOCS_URL,
};
pub use supervision::{
    APACHE_PROCESS_ID, build_apache_process_spec, map_process_state, reload_managed_apache,
    set_default_apache, start_managed_apache,
};
pub use vhost::{
    VirtualHostApplyResult, VirtualHostSpec, detect_fcgid_phprc_collision, list_virtual_hosts,
    remove_virtual_host, render_vhost_conf, set_virtual_host_enabled, upsert_virtual_host,
    validate_server_name, validate_vhost_id, vhost_conf_path,
};
