use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use localdev_core::StoragePaths;

use crate::error::NginxError;
use crate::model::NginxBuildInfo;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Strips Windows verbatim prefix (`\\?\`) so generated Nginx configs and CLI args remain clean.
pub fn strip_verbatim_path(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(stripped) = raw.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{stripped}"))
    } else if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path.to_path_buf()
    }
}

/// Converts a Windows path into an Nginx-safe forward-slash string with no `\\?\` prefix.
pub fn format_nginx_path(path: &Path) -> Result<String, NginxError> {
    let clean = strip_verbatim_path(path).display().to_string();
    if clean.is_empty()
        || clean.contains('\0')
        || clean.contains('\r')
        || clean.contains('\n')
        || clean.contains('"')
        || clean.contains(';')
    {
        return Err(NginxError::Validation(format!(
            "Path contains characters disallowed in Nginx configuration: {clean}"
        )));
    }
    Ok(clean.replace('\\', "/"))
}

/// Returns a trailing-slash forward-slash prefix directory string for `nginx -p`.
pub fn format_nginx_prefix(dir: &Path) -> Result<String, NginxError> {
    let p = format_nginx_path(dir)?;
    if p.ends_with('/') {
        Ok(p)
    } else {
        Ok(format!("{p}/"))
    }
}

pub fn managed_nginx_conf_path(paths: &StoragePaths) -> PathBuf {
    paths.config_nginx_dir().join("nginx.conf")
}

pub fn nginx_pid_path(paths: &StoragePaths) -> PathBuf {
    paths.nginx_cache_dir().join("nginx.pid")
}

pub fn nginx_mime_types_path(info: &NginxBuildInfo) -> PathBuf {
    Path::new(&info.conf_dir).join("mime.types")
}

pub fn nginx_fastcgi_params_path(info: &NginxBuildInfo) -> PathBuf {
    Path::new(&info.conf_dir).join("fastcgi_params")
}

/// Creates all writable runtime directories Nginx needs strictly under `<DataRoot>`.
pub fn ensure_nginx_runtime_dirs(paths: &StoragePaths) -> Result<(), NginxError> {
    let cache = paths.nginx_cache_dir();
    let dirs = [
        paths.config_nginx_dir(),
        paths.config_nginx_sites_dir(),
        paths.nginx_logs_dir(),
        cache.clone(),
        cache.join("logs"),
        cache.join("client_body_temp"),
        cache.join("proxy_temp"),
        cache.join("fastcgi_temp"),
        cache.join("uwsgi_temp"),
        cache.join("scgi_temp"),
    ];
    for d in dirs {
        fs::create_dir_all(&d).map_err(|source| NginxError::Io {
            path: d.display().to_string(),
            source,
        })?;
    }
    Ok(())
}

/// Renders an isolated, loopback-only `nginx.conf` where all paths use forward slashes,
/// all temp/pid/log files reside strictly under `<DataRoot>`, and `sites/*.conf` are included.
pub fn render_managed_nginx_conf(
    paths: &StoragePaths,
    info: &NginxBuildInfo,
    port: u16,
) -> Result<String, NginxError> {
    if port == 0 {
        return Err(NginxError::Validation(
            "Nginx port must be between 1 and 65535.".into(),
        ));
    }

    let cache = paths.nginx_cache_dir();
    let logs = paths.nginx_logs_dir();
    let sites = paths.config_nginx_sites_dir();

    let mime_types = format_nginx_path(&nginx_mime_types_path(info))?;
    let error_log = format_nginx_path(&logs.join("error.log"))?;
    let access_log = format_nginx_path(&logs.join("access.log"))?;
    let pid_file = format_nginx_path(&nginx_pid_path(paths))?;
    let client_body_temp = format_nginx_path(&cache.join("client_body_temp"))?;
    let proxy_temp = format_nginx_path(&cache.join("proxy_temp"))?;
    let fastcgi_temp = format_nginx_path(&cache.join("fastcgi_temp"))?;
    let uwsgi_temp = format_nginx_path(&cache.join("uwsgi_temp"))?;
    let scgi_temp = format_nginx_path(&cache.join("scgi_temp"))?;
    let sites_glob = format!("{}/{}*.conf", format_nginx_path(&sites)?, "");
    let sites_glob = sites_glob.replace("//", "/");

    Ok(format!(
        "# Managed by LocalDev Studio — isolated Windows Nginx configuration\n\
         # All writable logs, PID, and temp files reside strictly inside DataRoot.\n\
         worker_processes 1;\n\
         error_log \"{error_log}\" warn;\n\
         pid \"{pid_file}\";\n\
         \n\
         events {{\n\
             worker_connections 1024;\n\
         }}\n\
         \n\
         http {{\n\
             include \"{mime_types}\";\n\
             default_type application/octet-stream;\n\
         \n\
             access_log \"{access_log}\";\n\
         \n\
             client_body_temp_path \"{client_body_temp}\";\n\
             proxy_temp_path \"{proxy_temp}\";\n\
             fastcgi_temp_path \"{fastcgi_temp}\";\n\
             uwsgi_temp_path \"{uwsgi_temp}\";\n\
             scgi_temp_path \"{scgi_temp}\";\n\
         \n\
             sendfile on;\n\
             keepalive_timeout 65;\n\
             client_max_body_size 64m;\n\
             server_names_hash_bucket_size 128;\n\
         \n\
             server {{\n\
                 listen 127.0.0.1:{port} default_server;\n\
                 server_name localhost 127.0.0.1;\n\
         \n\
                 location = /__localdev_health {{\n\
                     default_type text/plain;\n\
                     return 200 \"ok\\n\";\n\
                 }}\n\
         \n\
                 location / {{\n\
                     default_type text/plain;\n\
                     return 200 \"LocalDev Studio Nginx is running.\\n\";\n\
                 }}\n\
             }}\n\
         \n\
             include \"{sites_glob}\";\n\
         }}\n"
    ))
}

/// Ensures writable directories exist and writes `<DataRoot>\config\nginx\nginx.conf`.
pub fn write_managed_nginx_conf(
    paths: &StoragePaths,
    info: &NginxBuildInfo,
    port: u16,
) -> Result<PathBuf, NginxError> {
    ensure_nginx_runtime_dirs(paths)?;
    let conf_path = managed_nginx_conf_path(paths);
    let content = render_managed_nginx_conf(paths, info, port)?;
    fs::write(&conf_path, content).map_err(|source| NginxError::Io {
        path: conf_path.display().to_string(),
        source,
    })?;
    Ok(conf_path)
}

/// Validates an Nginx config file using `nginx.exe -t -p <prefix> -c <conf>`.
pub fn run_nginx_check(
    nginx_exe: &Path,
    prefix_dir: &Path,
    conf_path: &Path,
) -> Result<(bool, String), NginxError> {
    let clean_exe = strip_verbatim_path(nginx_exe);
    let prefix = format_nginx_prefix(prefix_dir)?;
    let clean_conf = format_nginx_path(conf_path)?;
    let mut cmd = Command::new(&clean_exe);
    cmd.args(["-t", "-p", &prefix, "-c", &clean_conf]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().map_err(|source| NginxError::Io {
        path: clean_exe.display().to_string(),
        source,
    })?;
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string();
    Ok((out.status.success(), combined))
}

/// Sends a control signal (`"reload"` or `"quit"`) via `nginx.exe -p <prefix> -c <conf> -s <signal>`.
pub fn run_nginx_signal(
    nginx_exe: &Path,
    prefix_dir: &Path,
    conf_path: &Path,
    signal: &str,
) -> Result<(bool, String), NginxError> {
    if !matches!(signal, "reload" | "quit" | "stop" | "reopen") {
        return Err(NginxError::Validation(format!(
            "Unsupported nginx signal '{signal}'."
        )));
    }
    let clean_exe = strip_verbatim_path(nginx_exe);
    let prefix = format_nginx_prefix(prefix_dir)?;
    let clean_conf = format_nginx_path(conf_path)?;
    let mut cmd = Command::new(&clean_exe);
    cmd.args(["-p", &prefix, "-c", &clean_conf, "-s", signal]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().map_err(|source| NginxError::Io {
        path: clean_exe.display().to_string(),
        source,
    })?;
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string();
    Ok((out.status.success(), combined))
}
