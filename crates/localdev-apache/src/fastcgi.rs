use std::path::{Path, PathBuf};

use localdev_php::PhpBuildInfo;

use crate::detect::{inspect_pe_arch, strip_verbatim_path};
use crate::error::ApacheError;
use crate::model::{ApacheBuildInfo, ApacheConfigSettings, FastCgiValidationReport};

/// Converts a Windows path into an Apache-safe forward-slash string and rejects injection chars.
pub fn format_apache_path(path: &Path) -> Result<String, ApacheError> {
    let clean = strip_verbatim_path(path).display().to_string();
    if clean.is_empty()
        || clean.contains('\0')
        || clean.contains('\r')
        || clean.contains('\n')
        || clean.contains('"')
    {
        return Err(ApacheError::Validation(format!(
            "Path contains characters disallowed in Apache configuration: {clean}"
        )));
    }
    Ok(clean.replace('\\', "/"))
}

/// Strictly validates PHP NTS x64 + `php-cgi.exe` + `mod_fcgid.so` compatibility.
/// Never silently switches PHP versions and refuses Thread-Safe (TS) builds.
pub fn validate_fastcgi_integration(
    apache: &ApacheBuildInfo,
    fcgid_override: Option<&Path>,
    php: &PhpBuildInfo,
) -> FastCgiValidationReport {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    // 1. Validate Apache mod_fcgid.so presence and PE x64 architecture.
    let fcgid_candidate = fcgid_override
        .map(strip_verbatim_path)
        .or_else(|| apache.fcgid_module_path.as_deref().map(PathBuf::from));
    let mut fcgid_arch = None;
    let fcgid_path_str = fcgid_candidate.as_ref().map(|p| p.display().to_string());

    match fcgid_candidate {
        None => errors.push(
            "mod_fcgid.so was not found. Supply a matching Apache 2.4 mod_fcgid.so build.".into(),
        ),
        Some(ref path) if !path.is_file() => errors.push(format!(
            "Configured mod_fcgid module does not exist: {}",
            path.display()
        )),
        Some(ref path) => match inspect_pe_arch(path) {
            Ok(arch) => {
                if arch != apache.arch {
                    errors.push(format!(
                        "Architecture mismatch: mod_fcgid.so is {arch}, Apache is {}.",
                        apache.arch
                    ));
                }
                fcgid_arch = Some(arch);
            }
            Err(e) => errors.push(format!("Invalid mod_fcgid.so PE binary: {e}")),
        },
    }

    // 2. Validate PHP executable & install directory.
    let php_exe = strip_verbatim_path(Path::new(&php.executable_path));
    if !php_exe.is_file() {
        errors.push(format!(
            "Selected PHP executable does not exist: {}",
            php_exe.display()
        ));
    }

    // 3. Enforce x64 architecture.
    if php.arch != "x64" {
        errors.push(format!(
            "Selected PHP build is {} — LocalDev Studio requires x64 PHP for Apache FastCGI.",
            php.arch
        ));
    }

    // 4. Enforce Non-Thread-Safe (NTS) builds only.
    if !php.is_nts {
        errors.push(
            "Selected PHP build is Thread Safe (TS). Apache mod_fcgid integration requires PHP Non-Thread-Safe (NTS)."
                .into(),
        );
    }

    // 5. Enforce php-cgi.exe presence & ownership inside the same PHP install dir.
    let php_cgi_path = php.cgi_executable_path.as_deref().map(PathBuf::from);
    let mut php_cgi_str = None;
    match php_cgi_path {
        None => errors.push(
            "php-cgi.exe was not found in the selected PHP installation (php.exe cannot be used for FastCGI)."
                .into(),
        ),
        Some(ref cgi) => {
            let clean_cgi = strip_verbatim_path(cgi);
            let same_dir = php_exe
                .parent()
                .zip(clean_cgi.parent())
                .is_some_and(|(a, b)| {
                    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
                });
            if !same_dir {
                errors.push(
                    "php-cgi.exe does not belong to the selected PHP installation directory.".into(),
                );
            } else if !clean_cgi.is_file() {
                errors.push(format!("php-cgi.exe not found: {}", clean_cgi.display()));
            } else if let Ok(cgi_arch) = inspect_pe_arch(&clean_cgi) {
                if cgi_arch != "x64" {
                    errors.push(format!("php-cgi.exe is {cgi_arch}, expected x64."));
                } else {
                    php_cgi_str = Some(clean_cgi.display().to_string());
                }
            } else {
                errors.push(format!(
                    "php-cgi.exe failed PE header validation: {}",
                    clean_cgi.display()
                ));
            }
        }
    }

    // 6. Validate extension directory and PHP ini availability.
    if php
        .extension_dir
        .as_deref()
        .is_none_or(|d| !Path::new(d).is_dir())
    {
        errors.push("PHP extensions directory (ext\\) was not found.".into());
    }

    let ini_path = php.managed_ini.clone().or_else(|| php.loaded_ini.clone());
    if ini_path.as_deref().is_none_or(|p| !Path::new(p).is_file()) {
        warnings.push(
            "No explicit php.ini file is configured for this PHP runtime; PHP CGI will use defaults unless a managed php.ini is created."
                .into(),
        );
    }

    if let (Some(a_vc), Some(p_vc)) = (apache.vc_tag.as_deref(), php.vc_tag.as_deref())
        && !a_vc.eq_ignore_ascii_case(p_vc)
    {
        warnings.push(format!(
            "Compiler tag notice: Apache is {a_vc}, PHP is {p_vc}. FastCGI runs php-cgi.exe out-of-process so this is usually safe, provided VC++ Redistributable x64 (2015–2026) is installed."
        ));
    }

    FastCgiValidationReport {
        compatible: errors.is_empty(),
        apache_runtime_id: apache.runtime_id.clone(),
        fcgid_module_path: fcgid_path_str,
        fcgid_arch,
        php_runtime_id: php.runtime_id.clone(),
        php_version: Some(php.version.clone()),
        php_arch: Some(php.arch.clone()),
        php_is_nts: php.is_nts,
        php_cgi_exe: php_cgi_str,
        php_ini_path: ini_path,
        errors,
        warnings,
    }
}

/// Renders an isolated `fcgid.conf` with strict `FcgidMaxRequestsPerProcess == PHP_FCGI_MAX_REQUESTS`
/// parity and explicit `PHPRC` targeting the selected PHP configuration directory.
pub fn render_fcgid_conf(
    settings: &ApacheConfigSettings,
    php: &PhpBuildInfo,
    fcgid_so: &Path,
) -> Result<String, ApacheError> {
    if settings.fcgid_max_processes == 0 || settings.fcgid_max_processes > 128 {
        return Err(ApacheError::Validation(
            "FcgidMaxProcesses must be between 1 and 128.".into(),
        ));
    }
    if settings.fcgid_max_processes_per_class == 0
        || settings.fcgid_max_processes_per_class > settings.fcgid_max_processes
    {
        return Err(ApacheError::Validation(
            "FcgidMaxProcessesPerClass must be between 1 and FcgidMaxProcesses.".into(),
        ));
    }
    if settings.fcgid_io_timeout_secs < 5 || settings.fcgid_io_timeout_secs > 3600 {
        return Err(ApacheError::Validation(
            "FcgidIOTimeout must be between 5 and 3600 seconds.".into(),
        ));
    }
    if settings.fcgid_connect_timeout_secs < 1 || settings.fcgid_connect_timeout_secs > 120 {
        return Err(ApacheError::Validation(
            "FcgidConnectTimeout must be between 1 and 120 seconds.".into(),
        ));
    }

    let php_cgi_str = php
        .cgi_executable_path
        .as_deref()
        .ok_or_else(|| ApacheError::FastCgiIncompatible("Missing php-cgi.exe.".into()))?;
    let php_exe = strip_verbatim_path(Path::new(&php.executable_path));
    let php_dir = php_exe
        .parent()
        .ok_or_else(|| ApacheError::FastCgiIncompatible("Invalid PHP install path.".into()))?;
    let ini_dir = php
        .managed_ini
        .as_deref()
        .or(php.loaded_ini.as_deref())
        .and_then(|p| Path::new(p).parent())
        .unwrap_or(php_dir);

    let fcgid_apache = format_apache_path(fcgid_so)?;
    let php_dir_apache = format_apache_path(php_dir)?;
    let php_cgi_apache = format_apache_path(Path::new(php_cgi_str))?;
    let phprc_apache = format_apache_path(ini_dir)?;
    let temp_dir = format_apache_path(&std::env::temp_dir())?;

    // Maintain parity between Apache and PHP recycling limits to avoid HTTP 500 errors.
    let max_req = settings.fcgid_max_requests_per_process;

    Ok(format!(
        "# Managed by LocalDev Studio — PHP NTS FastCGI (mod_fcgid)\r\n\
         # Do not edit manually; put custom overrides in config/apache/custom/.\r\n\
         LoadModule fcgid_module \"{fcgid_apache}\"\r\n\
         \r\n\
         <IfModule fcgid_module>\r\n\
             FcgidInitialEnv PATH \"{php_dir_apache};C:/Windows/system32;C:/Windows;C:/Windows/System32/Wbem\"\r\n\
             FcgidInitialEnv SystemRoot \"C:/Windows\"\r\n\
             FcgidInitialEnv SystemDrive \"C:\"\r\n\
             FcgidInitialEnv TEMP \"{temp_dir}\"\r\n\
             FcgidInitialEnv TMP \"{temp_dir}\"\r\n\
             FcgidInitialEnv windir \"C:/Windows\"\r\n\
             FcgidInitialEnv PHPRC \"{phprc_apache}\"\r\n\
             FcgidInitialEnv PHP_FCGI_MAX_REQUESTS {max_req}\r\n\
         \r\n\
             FcgidMaxProcesses {max_proc}\r\n\
             FcgidMaxProcessesPerClass {max_per_class}\r\n\
             FcgidMaxRequestsPerProcess {max_req}\r\n\
             FcgidMaxRequestLen {max_len}\r\n\
             FcgidIOTimeout {io_timeout}\r\n\
             FcgidConnectTimeout {conn_timeout}\r\n\
         \r\n\
             <FilesMatch \"\\.php$\">\r\n\
                 SetHandler fcgid-script\r\n\
                 Options +ExecCGI\r\n\
                 FcgidWrapper \"{php_cgi_apache}\" .php\r\n\
             </FilesMatch>\r\n\
         </IfModule>\r\n",
        max_proc = settings.fcgid_max_processes,
        max_per_class = settings.fcgid_max_processes_per_class,
        max_len = settings.fcgid_max_request_len,
        io_timeout = settings.fcgid_io_timeout_secs,
        conn_timeout = settings.fcgid_connect_timeout_secs,
    ))
}
