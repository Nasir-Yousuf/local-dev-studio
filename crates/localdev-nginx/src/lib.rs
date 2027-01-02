pub mod config;
pub mod detect;
pub mod error;
pub mod logs;
pub mod model;
pub mod supervision;
pub mod vhost;

pub use config::{
    ensure_nginx_runtime_dirs, format_nginx_path, format_nginx_prefix, managed_nginx_conf_path,
    nginx_fastcgi_params_path, nginx_mime_types_path, nginx_pid_path, render_managed_nginx_conf,
    run_nginx_check, run_nginx_signal, strip_verbatim_path, write_managed_nginx_conf,
};
pub use detect::{
    discover_managed_nginx_installations, parse_nginx_version, probe_nginx_installation,
    validate_nginx_installation,
};
pub use error::NginxError;
pub use logs::read_nginx_log_tail;
pub use model::{
    DEFAULT_NGINX_PORT, NGINX_LICENSE, NginxBuildInfo, NginxInstallation, NginxLogResult,
    NginxSiteSpec, NginxState, NginxValidationReport, OFFICIAL_NGINX_DOWNLOAD_URL,
    OFFICIAL_NGINX_HOME_URL, PHP_FCGI_PORT_END, PHP_FCGI_PORT_START,
};
pub use supervision::{
    NGINX_PROCESS_ID, build_nginx_process_spec, build_php_cgi_process_spec,
    ensure_php_cgi_pool_running, map_process_state, php_cgi_process_id, reload_managed_nginx,
    sanitize_runtime_id, set_default_nginx, start_managed_nginx, stop_managed_nginx,
    stop_php_cgi_pools,
};
pub use vhost::{
    nginx_site_conf_path, remove_nginx_site, render_nginx_site_conf, validate_site_domain,
    validate_site_slug, write_nginx_site,
};
