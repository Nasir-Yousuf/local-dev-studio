use serde::{Deserialize, Serialize};

pub const OFFICIAL_NGINX_HOME_URL: &str = "https://nginx.org/";
pub const OFFICIAL_NGINX_DOWNLOAD_URL: &str = "https://nginx.org/en/download.html";
pub const NGINX_LICENSE: &str = "BSD-2-Clause";
pub const DEFAULT_NGINX_PORT: u16 = 80;
pub const PHP_FCGI_PORT_START: u16 = 9000;
pub const PHP_FCGI_PORT_END: u16 = 9099;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NginxState {
    #[default]
    NotInstalled,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NginxBuildInfo {
    pub runtime_id: Option<String>,
    pub install_dir: String,
    pub nginx_exe: String,
    pub conf_dir: String,
    pub version: String,
    pub valid: bool,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NginxInstallation {
    pub id: String,
    pub version: String,
    pub install_dir: String,
    pub source: String,
    pub is_default: bool,
    pub info: NginxBuildInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NginxSiteSpec {
    pub slug: String,
    pub domain: String,
    pub project_root: String,
    pub document_root: String,
    pub port: u16,
    pub php_cgi_port: u16,
    pub fastcgi_params_path: String,
    pub tls_cert_path: Option<String>,
    pub tls_key_path: Option<String>,
    pub https_port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NginxValidationReport {
    pub valid: bool,
    pub conf_path: String,
    pub output: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NginxLogResult {
    pub log_kind: String,
    pub file_path: String,
    pub lines: Vec<String>,
    pub truncated: bool,
}
