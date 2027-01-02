use std::fs;
use std::path::{Path, PathBuf};

use localdev_core::StoragePaths;

use crate::config::format_nginx_path;
use crate::error::NginxError;
use crate::model::NginxSiteSpec;

/// Validates a site slug (`a-z`, `0-9`, `-`, `_`, max 64 chars; no path separators or `..`).
pub fn validate_site_slug(slug: &str) -> Result<String, NginxError> {
    let trimmed = slug.trim().to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || trimmed.contains("..")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(NginxError::Validation(format!(
            "Invalid site slug '{slug}'. Use 1–64 ASCII letters, digits, '-' or '_'."
        )));
    }
    Ok(trimmed)
}

/// Validates a loopback server_name domain (rejects whitespace, quotes, semicolons, wildcards).
pub fn validate_site_domain(domain: &str) -> Result<String, NginxError> {
    let trimmed = domain.trim().to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed.len() > 253
        || trimmed.contains("..")
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return Err(NginxError::Validation(format!(
            "Invalid Nginx server_name domain '{domain}'."
        )));
    }
    Ok(trimmed)
}

pub fn nginx_site_conf_path(paths: &StoragePaths, slug: &str) -> Result<PathBuf, NginxError> {
    let safe_slug = validate_site_slug(slug)?;
    let sites_dir = paths.config_nginx_sites_dir();
    let candidate = sites_dir.join(format!("{safe_slug}.conf"));
    if sites_dir.is_dir() {
        Ok(StoragePaths::ensure_within(&sites_dir, &candidate)?)
    } else {
        Ok(candidate)
    }
}

/// Renders a Laravel-ready Nginx `server` block for a `.test` project site with isolated PHP FastCGI
/// and optional TLS block when managed certificate + key exist.
pub fn render_nginx_site_conf(spec: &NginxSiteSpec) -> Result<String, NginxError> {
    let _ = validate_site_slug(&spec.slug)?;
    let domain = validate_site_domain(&spec.domain)?;
    if spec.port == 0 || spec.php_cgi_port == 0 {
        return Err(NginxError::Validation(
            "Nginx and PHP-CGI ports must be between 1 and 65535.".into(),
        ));
    }

    let doc_root = format_nginx_path(Path::new(&spec.document_root))?;
    let fastcgi_params = format_nginx_path(Path::new(&spec.fastcgi_params_path))?;

    let locations = format!(
        "    root \"{doc_root}\";\n\
             index index.php index.html;\n\
         \n\
             location = /__localdev_health {{\n\
                 default_type text/plain;\n\
                 return 200 \"ok\\n\";\n\
             }}\n\
         \n\
             location / {{\n\
                 try_files $uri $uri/ /index.php?$query_string;\n\
             }}\n\
         \n\
             location ~ \\.php$ {{\n\
                 fastcgi_pass 127.0.0.1:{php_port};\n\
                 fastcgi_index index.php;\n\
                 include \"{fastcgi_params}\";\n\
                 fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;\n\
             }}\n\
         \n\
             location ~ /\\.(?!well-known).* {{\n\
                 deny all;\n\
             }}\n",
        php_port = spec.php_cgi_port,
    );

    let mut out = format!(
        "# Managed by LocalDev Studio — site {domain}\n\
         server {{\n\
             listen 127.0.0.1:{port};\n\
             server_name {domain};\n\
         \n\
         {locations}\
         }}\n",
        port = spec.port,
    );

    if let (Some(cert), Some(key)) = (&spec.tls_cert_path, &spec.tls_key_path)
        && Path::new(cert).is_file()
        && Path::new(key).is_file()
    {
        let cert_path = format_nginx_path(Path::new(cert))?;
        let key_path = format_nginx_path(Path::new(key))?;
        let https_port = spec.https_port.unwrap_or(443);
        out.push_str(&format!(
            "\nserver {{\n\
                 listen 127.0.0.1:{https_port} ssl;\n\
                 server_name {domain};\n\
                 ssl_certificate \"{cert_path}\";\n\
                 ssl_certificate_key \"{key_path}\";\n\
             \n\
             {locations}\
             }}\n"
        ));
    }

    Ok(out)
}

/// Writes `<DataRoot>\config\nginx\sites\<slug>.conf`.
pub fn write_nginx_site(paths: &StoragePaths, spec: &NginxSiteSpec) -> Result<PathBuf, NginxError> {
    let sites_dir = paths.config_nginx_sites_dir();
    fs::create_dir_all(&sites_dir).map_err(|source| NginxError::Io {
        path: sites_dir.display().to_string(),
        source,
    })?;
    let path = nginx_site_conf_path(paths, &spec.slug)?;
    let content = render_nginx_site_conf(spec)?;
    fs::write(&path, content).map_err(|source| NginxError::Io {
        path: path.display().to_string(),
        source,
    })?;
    Ok(path)
}

/// Removes a project's Nginx site config if present.
pub fn remove_nginx_site(paths: &StoragePaths, slug: &str) -> Result<bool, NginxError> {
    let path = nginx_site_conf_path(paths, slug)?;
    if path.is_file() {
        fs::remove_file(&path).map_err(|source| NginxError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Ok(true)
    } else {
        Ok(false)
    }
}
