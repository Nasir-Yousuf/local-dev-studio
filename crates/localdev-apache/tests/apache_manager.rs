use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use localdev_apache::{
    APACHE_PROCESS_ID, ApacheConfigSettings, ApacheError, ApacheState, apply_managed_apache_config,
    detect_external_apache_installations, discover_modules, ensure_default_web_assets,
    format_apache_path, managed_httpd_conf_path, map_process_state, parse_apache_build_info,
    parse_apache_version, parse_loaded_modules, probe_apache_installation, read_apache_log_tail,
    reload_managed_apache, render_fcgid_conf, run_httpd_check, set_default_apache,
    start_managed_apache, update_directive_preserving, validate_apache_installation,
    validate_document_root, validate_fastcgi_integration,
};
use localdev_core::{MetadataDb, SecretRedactor, StoragePaths};
use localdev_php::{PhpBuildInfo, detect_external_php_installations};
use localdev_process::{ProcessError, ProcessManager, ProcessState};

fn setup_env() -> (tempfile::TempDir, StoragePaths, MetadataDb) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
    (tmp, paths, db)
}

fn pick_free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn http_get(port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).unwrap();
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    resp
}

fn find_host_apache_root() -> Option<PathBuf> {
    let laragon_root = Path::new(r"C:\laragon\bin\apache");
    if laragon_root.is_dir()
        && let Ok(entries) = fs::read_dir(laragon_root)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.join("bin").join("httpd.exe").is_file() {
                return Some(p);
            }
        }
    }
    let xampp = PathBuf::from(r"C:\xampp\apache");
    if xampp.join("bin").join("httpd.exe").is_file() {
        return Some(xampp);
    }
    None
}

#[test]
fn parse_apache_version_build_info_and_modules() {
    let v_output = "\
Server version: Apache/2.4.71 (Win64)
Apache Lounge VS18 Server built:   Nov 11 2026 08:56:23
Server's Module Magic Number: 20120211:142
Server loaded:  APR 1.7.6, APR-UTIL 1.6.6, PCRE 10.49 2026-09-28
Architecture:   64-bit
Server MPM:     WinNT
";
    assert_eq!(
        parse_apache_version(v_output),
        Some(("2.4.71".into(), 2, 4, 71))
    );
    let info = parse_apache_build_info(v_output);
    assert!(info.distribution_label.contains("third-party"));
    assert_eq!(info.vc_tag.as_deref(), Some("VS18"));
    assert_eq!(info.arch.as_deref(), Some("x64"));
    assert_eq!(info.mpm.as_deref(), Some("WinNT"));
    assert_eq!(info.module_magic_number.as_deref(), Some("20120211:142"));

    let m_output = "\
Loaded Modules:
 core_module (static)
 win32_module (static)
 rewrite_module (shared)
 fcgid_module (shared)
";
    let mods = parse_loaded_modules(m_output);
    assert!(mods.contains(&"core_module".to_string()));
    assert!(mods.contains(&"rewrite_module".to_string()));
    assert!(mods.contains(&"fcgid_module".to_string()));
}

#[test]
fn update_directive_preserving_keeps_comments_crlf_and_blocks_injection() {
    let original = "# Header comment\r\nListen 127.0.0.1:80\r\n# Keep me\r\nServerTokens Prod\r\n";
    let updated = update_directive_preserving(original, "Listen", "127.0.0.1:8080").unwrap();
    assert!(updated.contains("# Header comment\r\n"));
    assert!(updated.contains("# Keep me\r\n"));
    assert!(updated.contains("Listen 127.0.0.1:8080\r\n"));
    assert!(updated.contains("ServerTokens Prod\r\n"));

    let appended = update_directive_preserving(updated.as_str(), "LogLevel", "info").unwrap();
    assert!(appended.contains("LogLevel info\r\n"));

    assert!(update_directive_preserving(original, "Listen", "80\nInclude evil.conf").is_err());
}

#[test]
fn validate_document_root_blocks_unsafe_paths_and_allows_managed_www() {
    let (_tmp, paths, _) = setup_env();
    // Managed `www` and `projects\<app>\public` are both allowed.
    let htdocs = ensure_default_web_assets(&paths).unwrap();
    validate_document_root(&htdocs, paths.data_root()).unwrap();
    let proj_public = paths.default_projects_dir().join("demo").join("public");
    fs::create_dir_all(&proj_public).unwrap();
    validate_document_root(&proj_public, paths.data_root()).unwrap();

    // Refuse drive roots, protected OS dirs, relative paths, and '..'.
    assert!(validate_document_root(Path::new(r"C:\"), paths.data_root()).is_err());
    assert!(validate_document_root(Path::new(r"C:\Windows"), paths.data_root()).is_err());
    assert!(validate_document_root(Path::new("relative/www"), paths.data_root()).is_err());
    assert!(validate_document_root(&htdocs.join("..").join("www"), paths.data_root()).is_err());

    // Refuse exposing DataRoot itself or any internal private directory.
    assert!(validate_document_root(paths.data_root(), paths.data_root()).is_err());
    assert!(validate_document_root(&paths.mysql_data_dir(), paths.data_root()).is_err());
    assert!(validate_document_root(&paths.config_apache_dir(), paths.data_root()).is_err());
    assert!(validate_document_root(&paths.backups_dir(), paths.data_root()).is_err());
    assert!(validate_document_root(&paths.apache_logs_dir(), paths.data_root()).is_err());
    assert!(validate_document_root(&paths.cache_composer_dir(), paths.data_root()).is_err());
    assert!(validate_document_root(&paths.runtime_php_dir(), paths.data_root()).is_err());

    #[cfg(windows)]
    {
        let outside = _tmp.path().join("outside_doc");
        fs::create_dir_all(&outside).unwrap();
        let junction = paths.default_projects_dir().join("doc-junc");
        let status = std::process::Command::new("cmd.exe")
            .args([
                "/c",
                "mklink",
                "/J",
                &junction.display().to_string(),
                &outside.display().to_string(),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("create junction");
        assert!(status.success());
        assert!(validate_document_root(&junction, paths.data_root()).is_err());
        let _ = fs::remove_dir(&junction);
    }
}

#[test]
fn format_apache_path_rejects_quotes_and_newlines() {
    assert!(format_apache_path(Path::new(r"C:\LocalDev\www")).is_ok());
    assert!(format_apache_path(Path::new("C:\\bad\"path")).is_err());
    assert!(format_apache_path(Path::new("C:\\bad\npath")).is_err());
}

#[test]
fn render_fcgid_conf_enforces_parity_and_phprc() {
    let settings = ApacheConfigSettings {
        fastcgi_enabled: true,
        fcgid_max_requests_per_process: 1000,
        ..ApacheConfigSettings::default_for_root(r"C:\LocalDev\www".into())
    };
    let php = PhpBuildInfo {
        executable_path: r"C:\LocalDev\runtimes\php\php-8.4\php.exe".into(),
        cgi_executable_path: Some(r"C:\LocalDev\runtimes\php\php-8.4\php-cgi.exe".into()),
        version: "8.4.5".into(),
        major: 8,
        minor: 4,
        patch: 5,
        thread_safe: false,
        is_nts: true,
        arch: "x64".into(),
        vc_tag: Some("vs17".into()),
        banner: "PHP 8.4.5".into(),
        loaded_ini: None,
        managed_ini: Some(r"C:\LocalDev\config\php\php-8.4\php.ini".into()),
        extension_dir: Some(r"C:\LocalDev\runtimes\php\php-8.4\ext".into()),
        enabled_extensions: vec!["openssl".into()],
        available_extension_dlls: vec![],
        is_managed: true,
        runtime_id: Some("php-8.4".into()),
        source_label: "managed".into(),
    };
    let rendered = render_fcgid_conf(
        &settings,
        &php,
        Path::new(r"C:\Apache\modules\mod_fcgid.so"),
    )
    .unwrap();
    assert!(rendered.contains("LoadModule fcgid_module \"C:/Apache/modules/mod_fcgid.so\""));
    assert!(rendered.contains("FcgidInitialEnv PHPRC \"C:/LocalDev/config/php/php-8.4\""));
    assert!(rendered.contains("FcgidInitialEnv PHP_FCGI_MAX_REQUESTS 1000"));
    assert!(rendered.contains("FcgidMaxRequestsPerProcess 1000"));
    assert!(
        rendered.contains("FcgidWrapper \"C:/LocalDev/runtimes/php/php-8.4/php-cgi.exe\" .php")
    );
    assert!(!rendered.contains("phpinfo"));
}

#[test]
fn read_apache_log_tail_redacts_handles_invalid_utf8_and_blocks_traversal() {
    let (_tmp, paths, _) = setup_env();
    let redactor = SecretRedactor::new();
    redactor.register_secret("CANARY_APACHE_99");

    assert!(matches!(
        read_apache_log_tail(&paths, "../secret", 50, &redactor),
        Err(ApacheError::Validation(_))
    ));

    let err_log = paths.apache_logs_dir().join("error.log");
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"line1 ok\nline2 password=CANARY_APACHE_99\nline3 ");
    bytes.extend_from_slice(&[0xFF, 0xFE, b'\n']);
    fs::write(&err_log, bytes).unwrap();

    let res = read_apache_log_tail(&paths, "error", 50, &redactor).unwrap();
    assert_eq!(res.lines.len(), 3);
    assert!(!res.lines.iter().any(|l| l.contains("CANARY_APACHE_99")));
    assert!(res.lines[1].contains("[REDACTED]"));
}

#[test]
fn map_process_state_and_selection_preserve_path() {
    assert_eq!(
        map_process_state(ProcessState::NotStarted),
        ApacheState::Configured
    );
    assert_eq!(
        map_process_state(ProcessState::Running),
        ApacheState::Running
    );
    assert_eq!(
        map_process_state(ProcessState::Healthy),
        ApacheState::Healthy
    );
    assert_eq!(
        map_process_state(ProcessState::Degraded),
        ApacheState::Degraded
    );
    assert_eq!(
        map_process_state(ProcessState::Crashed),
        ApacheState::Crashed
    );

    let (_tmp, _paths, db) = setup_env();
    let path_before = std::env::var("PATH").unwrap_or_default();
    assert!(matches!(
        set_default_apache(&db, Some("missing-apache")),
        Err(ApacheError::NotFound(_))
    ));
    assert!(set_default_apache(&db, None).unwrap().is_none());
    assert_eq!(std::env::var("PATH").unwrap_or_default(), path_before);
}

#[test]
fn real_apache_detection_validation_and_fastcgi_ts_rejection() {
    let externals = detect_external_apache_installations();
    if externals.is_empty() {
        eprintln!("No external Apache found on host; skipping real detection assertions.");
        return;
    }

    for inst in &externals {
        assert_eq!(inst.state, ApacheState::DetectedExternal);
        assert!(!inst.info.is_managed);
        assert_eq!(inst.info.arch, "x64");
        assert!(inst.validation.is_x64);
        assert!(inst.validation.is_2_4);
        assert!(inst.validation.core_dlls_ok);
        assert!(inst.validation.mime_types_ok);
        assert!(inst.info.modules_count > 0);
        let mods = discover_modules(Path::new(&inst.info.server_root));
        assert!(!mods.is_empty());
        assert!(
            mods.iter()
                .all(|m| m.valid_pe && m.arch.as_deref() == Some("x64"))
        );
    }

    // Verify FastCGI strictly refuses Thread-Safe (TS) host PHP installations.
    let phps = detect_external_php_installations();
    if let Some(ts_php) = phps.iter().find(|p| !p.is_nts) {
        let laragon_fcgid =
            Path::new(r"C:\laragon\etc\apache2\modules\mod_fcgid-2.3.10-win64-VS18.so");
        let fcgid_opt = laragon_fcgid.is_file().then_some(laragon_fcgid);
        let report = validate_fastcgi_integration(&externals[0].info, fcgid_opt, ts_php);
        assert!(
            !report.compatible,
            "TS PHP must be refused for mod_fcgid FastCGI!"
        );
        assert!(report.errors.iter().any(|e| e.contains("Thread Safe (TS)")));
    }
}

#[tokio::test]
async fn real_apache_config_validation_backup_rollback_and_http_lifecycle() {
    let Some(apache_root) = find_host_apache_root() else {
        eprintln!("No host Apache found; skipping real Apache HTTP lifecycle test.");
        return;
    };

    let path_before = std::env::var("PATH").unwrap_or_default();
    let (_tmp, paths, _db) = setup_env();
    let doc_root = ensure_default_web_assets(&paths).unwrap();
    let info = probe_apache_installation(&apache_root, false, None, "host-readonly").unwrap();
    let validation = validate_apache_installation(&info);
    assert!(
        validation.is_valid,
        "Host Apache should be valid: {:?}",
        validation.errors
    );

    let port = pick_free_port();
    let mut settings = ApacheConfigSettings::default_for_root(doc_root.display().to_string());
    settings.port = port;
    settings.server_name = "127.0.0.1".into();

    // 1. Apply managed config (validated by real `httpd.exe -t`).
    let first = apply_managed_apache_config(&paths, &info, &settings, None).unwrap();
    assert!(first.backup_path.is_none());
    assert!(first.validation_output.contains("Syntax OK"));
    let conf_path = managed_httpd_conf_path(&paths);
    assert!(conf_path.is_file());

    // 2. Verify `httpd.exe -S` and `httpd.exe -M` succeed on the isolated config.
    let (ok_s, _out_s) = run_httpd_check(Path::new(&info.httpd_exe), &conf_path, "-S").unwrap();
    assert!(ok_s);
    let (ok_m, out_m) = run_httpd_check(Path::new(&info.httpd_exe), &conf_path, "-M").unwrap();
    assert!(ok_m);
    assert!(!parse_loaded_modules(&out_m).is_empty());

    // 3. Re-applying creates a timestamped backup.
    settings.server_name = "localhost".into();
    let second = apply_managed_apache_config(&paths, &info, &settings, None).unwrap();
    assert!(
        second
            .backup_path
            .as_deref()
            .is_some_and(|p| Path::new(p).is_file())
    );

    // 4. Invalid config fails real `httpd.exe -t`.
    let bad_conf = paths.config_apache_dir().join("bad.conf");
    fs::write(&bad_conf, "LocalDevInvalidDirective 12345\r\n").unwrap();
    let (bad_ok, _bad_out) = run_httpd_check(Path::new(&info.httpd_exe), &bad_conf, "-t").unwrap();
    assert!(!bad_ok);
    let _ = fs::remove_file(&bad_conf);

    // 5. Real port conflict test: dummy listener must NOT be killed.
    let conflict_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let conflict_port = conflict_listener.local_addr().unwrap().port();
    let redactor = SecretRedactor::new();
    let mgr = ProcessManager::new(redactor.clone());
    let conflict_err =
        start_managed_apache(&mgr, &info, &conf_path, "127.0.0.1", conflict_port).await;
    assert!(matches!(
        conflict_err,
        Err(ApacheError::Process(ProcessError::PortConflict { .. }))
    ));
    drop(conflict_listener);

    // 6. Start real Apache on free ephemeral port -> wait for HTTP Healthy.
    let start_summary = start_managed_apache(&mgr, &info, &conf_path, "127.0.0.1", port)
        .await
        .unwrap();
    assert_eq!(start_summary.state, ProcessState::Running);

    let deadline = Instant::now() + Duration::from_secs(12);
    let mut healthy = false;
    while Instant::now() < deadline {
        let diag = mgr.diagnostics(APACHE_PROCESS_ID).await.unwrap();
        if diag.summary.state == ProcessState::Healthy {
            healthy = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    if !healthy {
        let diag = mgr.diagnostics(APACHE_PROCESS_ID).await.unwrap();
        let err_log = read_apache_log_tail(&paths, "error", 50, &redactor).unwrap();
        let _ = mgr.stop(APACHE_PROCESS_ID).await;
        panic!(
            "Apache did not become Healthy! state={:?} last_health={:?} stderr={:?} error_log={:?}",
            diag.summary.state, diag.summary.last_health, diag.stderr_lines, err_log.lines
        );
    }

    // 7. Real HTTP static file serving & internal health probe check (no phpinfo).
    let index_resp = http_get(port, "/");
    assert!(index_resp.starts_with("HTTP/1.1 200"));
    assert!(index_resp.contains("LocalDev Studio Apache Ready"));
    assert!(!index_resp.to_ascii_lowercase().contains("phpinfo"));

    let health_resp = http_get(port, "/__localdev_health");
    assert!(health_resp.starts_with("HTTP/1.1 200"));
    assert!(health_resp.contains("OK"));

    // 8. Safe reload (preflight `-t` -> graceful stop -> start).
    reload_managed_apache(&mgr, &info, &conf_path, "127.0.0.1", port)
        .await
        .unwrap();
    let reload_deadline = Instant::now() + Duration::from_secs(12);
    let mut re_healthy = false;
    while Instant::now() < reload_deadline {
        let diag = mgr.diagnostics(APACHE_PROCESS_ID).await.unwrap();
        if diag.summary.state == ProcessState::Healthy {
            re_healthy = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    assert!(re_healthy, "Apache did not return to Healthy after reload");

    // 9. Graceful shutdown via Win32 `ap<pid>_shutdown` event -> verify clean stop & port free.
    let stopped = mgr.stop(APACHE_PROCESS_ID).await.unwrap();
    assert_eq!(stopped.state, ProcessState::Stopped);
    assert!(
        stopped.job_active_processes.unwrap_or(0) == 0,
        "Expected zero surviving child processes inside Apache Job Object"
    );
    // Re-binding the port immediately confirms Apache released it cleanly.
    let rebound = TcpListener::bind(("127.0.0.1", port));
    assert!(
        rebound.is_ok(),
        "Apache did not release port {port} after graceful stop"
    );

    // 10. Real access log captured our HTTP requests.
    let access = read_apache_log_tail(&paths, "access", 50, &redactor).unwrap();
    assert!(
        access
            .lines
            .iter()
            .any(|l| l.contains("/__localdev_health")),
        "Expected health check in Apache access.log, got {:?}",
        access.lines
    );

    assert_eq!(std::env::var("PATH").unwrap_or_default(), path_before);
}
