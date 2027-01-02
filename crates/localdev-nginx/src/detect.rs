use std::path::{Path, PathBuf};
use std::process::Command;

use localdev_core::{MetadataDb, StoragePaths};
use localdev_runtime::{RuntimeKind, list_registered_runtimes};

use crate::config::strip_verbatim_path;
use crate::error::NginxError;
use crate::model::{NginxBuildInfo, NginxInstallation};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Extracts the version string from `nginx -v` stderr output (e.g. `nginx version: nginx/1.30.9`).
pub fn parse_nginx_version(output: &str) -> Option<String> {
    for line in output.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(pos) = lower.find("nginx/") {
            let rest = &line[pos + "nginx/".len()..];
            let ver: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            let trimmed = ver.trim_end_matches('.');
            if !trimmed.is_empty() && trimmed.contains('.') {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Probes an extracted Nginx installation directory (read-only).
pub fn probe_nginx_installation(runtime_id: Option<String>, install_dir: &Path) -> NginxBuildInfo {
    let clean_dir = strip_verbatim_path(install_dir);
    let nginx_exe = clean_dir.join("nginx.exe");
    let conf_dir = clean_dir.join("conf");
    let mut issues = Vec::new();

    if !nginx_exe.is_file() {
        issues.push(format!("nginx.exe not found at {}", nginx_exe.display()));
    }
    if !conf_dir.join("mime.types").is_file() {
        issues.push(format!(
            "conf\\mime.types not found at {}",
            conf_dir.join("mime.types").display()
        ));
    }
    if !conf_dir.join("fastcgi_params").is_file() {
        issues.push(format!(
            "conf\\fastcgi_params not found at {}",
            conf_dir.join("fastcgi_params").display()
        ));
    }

    let version = if nginx_exe.is_file() {
        let mut cmd = Command::new(&nginx_exe);
        cmd.arg("-v");
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        match cmd.output() {
            Ok(out) => {
                let combined = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                parse_nginx_version(&combined).unwrap_or_else(|| "unknown".into())
            }
            Err(e) => {
                issues.push(format!("Failed to execute nginx.exe -v: {e}"));
                "unknown".into()
            }
        }
    } else {
        "unknown".into()
    };

    NginxBuildInfo {
        runtime_id,
        install_dir: clean_dir.display().to_string(),
        nginx_exe: nginx_exe.display().to_string(),
        conf_dir: conf_dir.display().to_string(),
        version,
        valid: issues.is_empty(),
        issues,
    }
}

/// Validates a managed Nginx installation and returns an error if unusable.
pub fn validate_nginx_installation(info: &NginxBuildInfo) -> Result<(), NginxError> {
    if !info.valid {
        return Err(NginxError::InvalidInstallation(info.issues.join("; ")));
    }
    Ok(())
}

/// Lists all registered LocalDev-managed Nginx installations strictly inside `<DataRoot>\runtimes\nginx\`.
pub fn discover_managed_nginx_installations(
    paths: &StoragePaths,
    db: &MetadataDb,
) -> Result<Vec<NginxInstallation>, NginxError> {
    let settings = db.get_settings()?;
    let default_id = settings.default_nginx_runtime_id.as_deref();
    let base_dir = paths.runtime_nginx_dir();
    let runtimes = list_registered_runtimes(db)?;
    let mut out = Vec::new();

    for rt in runtimes {
        if rt.kind != RuntimeKind::Nginx {
            continue;
        }
        let candidate = PathBuf::from(&rt.install_dir);
        if base_dir.is_dir() && StoragePaths::ensure_within(&base_dir, &candidate).is_err() {
            continue;
        }
        let info = probe_nginx_installation(Some(rt.id.clone()), &candidate);
        let version = if info.version != "unknown" {
            info.version.clone()
        } else {
            rt.version.clone()
        };
        out.push(NginxInstallation {
            is_default: default_id == Some(rt.id.as_str()),
            id: rt.id,
            version,
            install_dir: info.install_dir.clone(),
            source: "managed".into(),
            info,
        });
    }

    Ok(out)
}
