use std::net::IpAddr;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::paths::{DEFAULT_DATA_ROOT, validate_data_root_path};

pub const DEFAULT_APACHE_PORT: u16 = 80;
pub const SUGGESTED_ALT_APACHE_PORT: u16 = 8080;
pub const DEFAULT_NGINX_PORT: u16 = 80;
pub const SUGGESTED_ALT_NGINX_PORT: u16 = 8080;
pub const DEFAULT_MYSQL_PORT: u16 = 3306;
pub const SUGGESTED_ALT_MYSQL_PORT: u16 = 3307;
pub const DEFAULT_BIND_ADDRESS: &str = "127.0.0.1";
pub const DEFAULT_MYSQL_SHUTDOWN_TIMEOUT_SECS: u64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

/// Core LocalDev Studio application settings stored in SQLite metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppSettings {
    pub data_root: String,
    pub bind_address: String,
    pub apache_port: u16,
    pub mysql_port: u16,
    pub graceful_mysql_timeout_secs: u64,
    pub auto_start_apache: bool,
    pub auto_start_mysql: bool,
    pub theme: ThemePreference,
    pub default_php_runtime_id: Option<String>,
    #[serde(default)]
    pub default_composer_runtime_id: Option<String>,
    #[serde(default)]
    pub default_apache_runtime_id: Option<String>,
    #[serde(default)]
    pub apache_fastcgi_enabled: bool,
    #[serde(default)]
    pub apache_php_runtime_id: Option<String>,
    #[serde(default)]
    pub apache_document_root: Option<String>,
    #[serde(default)]
    pub default_mysql_runtime_id: Option<String>,
    #[serde(default)]
    pub active_mysql_instance_id: Option<String>,
    #[serde(default)]
    pub onboarding_completed: bool,
    #[serde(default)]
    pub apache_auto_port_from: Option<u16>,
    #[serde(default)]
    pub mysql_auto_port_from: Option<u16>,
    #[serde(default = "default_nginx_port")]
    pub nginx_port: u16,
    #[serde(default)]
    pub nginx_auto_port_from: Option<u16>,
    #[serde(default)]
    pub default_nginx_runtime_id: Option<String>,
    #[serde(default)]
    pub auto_start_nginx: bool,
}

fn default_nginx_port() -> u16 {
    DEFAULT_NGINX_PORT
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            data_root: DEFAULT_DATA_ROOT.to_string(),
            bind_address: DEFAULT_BIND_ADDRESS.to_string(),
            apache_port: DEFAULT_APACHE_PORT,
            mysql_port: DEFAULT_MYSQL_PORT,
            graceful_mysql_timeout_secs: DEFAULT_MYSQL_SHUTDOWN_TIMEOUT_SECS,
            auto_start_apache: false,
            auto_start_mysql: false,
            theme: ThemePreference::System,
            default_php_runtime_id: None,
            default_composer_runtime_id: None,
            default_apache_runtime_id: None,
            apache_fastcgi_enabled: false,
            apache_php_runtime_id: None,
            apache_document_root: None,
            default_mysql_runtime_id: None,
            active_mysql_instance_id: None,
            onboarding_completed: false,
            apache_auto_port_from: None,
            mysql_auto_port_from: None,
            nginx_port: DEFAULT_NGINX_PORT,
            nginx_auto_port_from: None,
            default_nginx_runtime_id: None,
            auto_start_nginx: false,
        }
    }
}

impl AppSettings {
    /// Validates user-supplied settings before persisting.
    /// Does not silently modify ports — callers must confirm conflicts explicitly (OQ-5).
    pub fn validate(&self) -> Result<(), CoreError> {
        validate_data_root_path(&PathBuf::from(&self.data_root))?;

        self.bind_address.parse::<IpAddr>().map_err(|_| {
            CoreError::Validation(format!(
                "Invalid bind address '{}'. Expected an IP address such as 127.0.0.1.",
                self.bind_address
            ))
        })?;

        if self.apache_port == 0 {
            return Err(CoreError::Validation(
                "Apache port must be between 1 and 65535.".into(),
            ));
        }

        if self.mysql_port == 0 {
            return Err(CoreError::Validation(
                "MySQL port must be between 1 and 65535.".into(),
            ));
        }

        if self.nginx_port == 0 {
            return Err(CoreError::Validation(
                "Nginx port must be between 1 and 65535.".into(),
            ));
        }

        if self.nginx_port == self.mysql_port {
            return Err(CoreError::Validation(format!(
                "Nginx and MySQL cannot share the same port ({}).",
                self.nginx_port
            )));
        }

        if self.apache_port == self.mysql_port {
            return Err(CoreError::Validation(format!(
                "Apache and MySQL cannot share the same port ({}).",
                self.apache_port
            )));
        }

        if !(10..=300).contains(&self.graceful_mysql_timeout_secs) {
            return Err(CoreError::Validation(
                "MySQL graceful shutdown timeout must be between 10 and 300 seconds.".into(),
            ));
        }

        Ok(())
    }

    /// Returns true if the configured bind address is strictly loopback (`127.0.0.1` or `::1`).
    pub fn is_loopback_bind(&self) -> bool {
        self.bind_address
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::default_metadata_dir;

    #[test]
    fn default_settings_are_safe_and_valid() {
        let settings = AppSettings::default();
        assert!(settings.validate().is_ok());
        assert!(settings.is_loopback_bind());
        assert_eq!(settings.bind_address, "127.0.0.1");
        assert_eq!(settings.apache_port, 80);
        assert_eq!(settings.mysql_port, 3306);
        assert_eq!(settings.graceful_mysql_timeout_secs, 60);
    }

    #[test]
    fn rejects_invalid_ports_and_duplicate_ports() {
        let s1 = AppSettings {
            apache_port: 0,
            ..Default::default()
        };
        assert!(s1.validate().is_err());

        let s2 = AppSettings {
            apache_port: 3306,
            mysql_port: 3306,
            ..Default::default()
        };
        assert!(s2.validate().is_err());
    }

    #[test]
    fn rejects_relative_data_root_and_bad_ip() {
        let s1 = AppSettings {
            data_root: "LocalDev".into(),
            ..Default::default()
        };
        assert!(s1.validate().is_err());

        let s2 = AppSettings {
            bind_address: "not-an-ip".into(),
            ..Default::default()
        };
        assert!(s2.validate().is_err());
    }

    #[test]
    fn rejects_protected_traversal_control_char_and_metadata_data_roots() {
        for bad in [
            r"C:\",
            r"C:\Windows",
            r"C:\Windows\System32\LocalDev",
            r"C:\Program Files\LocalDev",
            r"C:\Program Files (x86)\LocalDev",
            r"C:\ProgramData\LocalDev",
            r"C:\Users",
            r"C:\LocalDev\..\Other",
            "C:\\LocalDev\0bad",
            "C:\\LocalDev\r\nbad",
        ] {
            let s = AppSettings {
                data_root: bad.into(),
                ..Default::default()
            };
            assert!(
                s.validate().is_err(),
                "expected data_root '{bad}' to be rejected"
            );
        }

        if let Some(meta_dir) = default_metadata_dir() {
            let s = AppSettings {
                data_root: meta_dir.join("nested").display().to_string(),
                ..Default::default()
            };
            assert!(
                s.validate().is_err(),
                "data_root inside AppData metadata directory must be rejected"
            );
        }
    }

    #[test]
    fn rejects_unknown_json_fields() {
        let raw = r#"{"data_root":"C:\\LocalDev","unexpected":true}"#;
        let parsed: Result<AppSettings, _> = serde_json::from_str(raw);
        assert!(parsed.is_err());
    }

    #[test]
    fn deserializes_legacy_settings_without_onboarding_flag() {
        let raw = r#"{
            "data_root":"C:\\LocalDev",
            "bind_address":"127.0.0.1",
            "apache_port":80,
            "mysql_port":3306,
            "graceful_mysql_timeout_secs":60,
            "auto_start_apache":false,
            "auto_start_mysql":false,
            "theme":"system",
            "default_php_runtime_id":null
        }"#;
        let parsed: AppSettings = serde_json::from_str(raw).unwrap();
        assert!(!parsed.onboarding_completed);
        assert!(parsed.validate().is_ok());
    }
}
