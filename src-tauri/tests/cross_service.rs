use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use localdev_apache::{
    APACHE_PROCESS_ID, ApacheConfigSettings, ApacheError, VirtualHostSpec,
    apply_managed_apache_config, ensure_default_web_assets, managed_httpd_conf_path,
    probe_apache_installation, run_httpd_check, start_managed_apache, upsert_virtual_host,
    validate_fastcgi_integration,
};
use localdev_composer::{ComposerAction, ComposerError, validate_create_project_target};
use localdev_core::{MetadataDb, RuntimeDbRow, SecretRedactor, StoragePaths, init_logging};
use localdev_mysql::{
    apply_managed_my_ini, connect_instance, create_database, create_mysql_instance, create_user,
    generate_strong_password, grant_database_privileges, initialize_mysql_instance,
    probe_mysql_installation, rotate_expired_root_password, start_managed_mysql,
    stop_managed_mysql,
};
use localdev_php::{
    ExtensionToggle, detect_external_php_installations, discover_managed_php_installations,
    ensure_managed_ini_from_template, import_ca_bundle, update_managed_php_ini,
    wire_ca_bundle_into_php_ini,
};
use localdev_process::{
    PersistedProcessRecord, ProcessError, ProcessManager, ProcessState, RecoveryStatus,
    verify_persisted_identity,
};
use localdev_runtime::{
    ChecksumAlgorithm, DistributionSource, ImportRuntimeRequest, RuntimeArch, RuntimeKind,
    VerificationStatus, compute_file_hash, import_runtime_archive,
};
use localdev_studio_lib::orchestrator::{
    execute_stack_start_all, execute_stack_stop_all, recover_persisted_services,
};
use tokio_util::sync::CancellationToken;

const SAMPLE_CA_PEM: &str = concat!(
    "-----BEGIN CERTIFICATE-----\n",
    "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAcrossservicetest1234\n",
    "-----END CERTIFICATE-----\n",
);

fn pick_free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn http_get_host(port: u16, host: &str, path: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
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
    None
}

fn find_host_mysql_84_root() -> Option<PathBuf> {
    let laragon_root = Path::new(r"C:\laragon\bin\mysql");
    if laragon_root.is_dir()
        && let Ok(entries) = fs::read_dir(laragon_root)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains("8.4"))
                && p.join("bin").join("mysqld.exe").is_file()
            {
                return Some(p);
            }
        }
    }
    None
}

fn scan_dir_for_secret(dir: &Path, secret: &str, hits: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            scan_dir_for_secret(&p, secret, hits);
        } else if p.is_file()
            && let Ok(bytes) = fs::read(&p)
        {
            let text = String::from_utf8_lossy(&bytes);
            if text.contains(secret) {
                hits.push(p);
            }
        }
    }
}

#[tokio::test]
async fn cross_service_stack_security_and_log_canary_verification() {
    let Some(apache_root) = find_host_apache_root() else {
        eprintln!("No host Apache found; skipping cross-service integration test.");
        return;
    };
    let Some(mysql_root) = find_host_mysql_84_root() else {
        eprintln!("No host MySQL 8.4 found; skipping cross-service integration test.");
        return;
    };

    let path_before = std::env::var("PATH").unwrap_or_default();
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    let db_path = paths.metadata_db_path();
    let db = MetadataDb::open(&db_path).unwrap();

    let canary_pw = "CANARY_STACK_PW_7z9Q2mX!";
    let redactor = SecretRedactor::new();
    redactor.register_secret(canary_pw);
    let _log_guard = init_logging(&paths.app_logs_dir(), redactor.clone()).unwrap();

    // A. PHP CA bundle import + php.ini wiring (real host PHP read-only).
    let src_ca = tmp.path().join("cacert.pem");
    fs::write(&src_ca, SAMPLE_CA_PEM).unwrap();
    let ca_res = import_ca_bundle(&paths, &src_ca, None, &CancellationToken::new()).unwrap();
    assert_eq!(ca_res.certificate_count, 1);
    if let Some(php) = detect_external_php_installations().first() {
        let ini_dir = paths.config_php_dir().join("cs-php");
        fs::create_dir_all(&ini_dir).unwrap();
        let ini_path = ini_dir.join("php.ini");
        let ext_line = php
            .extension_dir
            .as_deref()
            .map(|d| format!("extension_dir = \"{}\"\r\n", d.replace('\\', "/")))
            .unwrap_or_default();
        fs::write(&ini_path, format!("; keep\r\n{ext_line}")).unwrap();
        wire_ca_bundle_into_php_ini(
            &paths,
            "cs-php",
            Path::new(&php.executable_path),
            &ini_path,
            Path::new(&ca_res.bundle_path),
        )
        .unwrap();
    }

    // B. Composer create-project boundary guard (never touches DataRoot or existing files).
    let existing_proj = tmp.path().join("user-proj");
    fs::create_dir_all(&existing_proj).unwrap();
    fs::write(existing_proj.join("keep.txt"), "safe").unwrap();
    assert!(matches!(
        validate_create_project_target(&existing_proj, Some(paths.data_root())),
        Err(ComposerError::UnsafeProjectDir(_))
    ));
    assert!(matches!(
        validate_create_project_target(&paths.config_apache_dir(), Some(paths.data_root())),
        Err(ComposerError::UnsafeProjectDir(_))
    ));
    let _ = ComposerAction::CreateProject {
        package: "laravel/laravel".into(),
        target_dir: tmp.path().join("new-app").display().to_string(),
        version: None,
        stability: Some("stable".into()),
        prefer_dist: true,
    };

    // C. Prepare isolated Apache + VirtualHost on free loopback port.
    let apache_port = pick_free_port();
    let apache_info = probe_apache_installation(
        &apache_root,
        false,
        Some("cs-apache".into()),
        "host-readonly",
    )
    .unwrap();
    let default_doc = ensure_default_web_assets(&paths).unwrap();
    let mut ap_cfg = ApacheConfigSettings::default_for_root(default_doc.display().to_string());
    ap_cfg.port = apache_port;
    ap_cfg.server_name = "localhost".into();
    apply_managed_apache_config(&paths, &apache_info, &ap_cfg, None).unwrap();

    let site_dir = tmp.path().join("projects").join("demo");
    fs::create_dir_all(&site_dir).unwrap();
    fs::write(site_dir.join("index.html"), "CROSS_SERVICE_VHOST_OK").unwrap();
    upsert_virtual_host(
        &paths,
        &db,
        &apache_info,
        &VirtualHostSpec {
            id: "demo".into(),
            project_id: None,
            server_name: "demo.test".into(),
            document_root: site_dir.display().to_string(),
            port: apache_port,
            php_runtime_id: None,
            allow_override: "All".into(),
            enable_directory_listing: false,
            enabled: true,
        },
        None,
        None,
    )
    .unwrap();

    // D. Prepare isolated MySQL 8.4.3 instance on free loopback port.
    let mysql_port = pick_free_port();
    let mysql_info =
        probe_mysql_installation(&mysql_root, false, Some("cs-mysql".into()), "host-readonly")
            .unwrap();
    let inst_id = format!("cs-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    db.upsert_runtime(&RuntimeDbRow {
        id: "cs-mysql".into(),
        kind: "mysql".into(),
        version: mysql_info.version.raw.clone(),
        source: "managed".into(),
        install_path: mysql_root.display().to_string(),
        sha256: None,
        verified_at: None,
        is_default: false,
        created_at: chrono::Utc::now().to_rfc3339(),
        metadata_json: None,
        install_status: "installed".into(),
        verification_status: "unverified".into(),
        arch: "x64".into(),
    })
    .unwrap();
    let inst =
        create_mysql_instance(&paths, &db, "cs-mysql", &inst_id, "127.0.0.1", mysql_port).unwrap();
    let data_dir = PathBuf::from(&inst.data_dir);
    let my_cfg = localdev_mysql::MysqlConfigSettings {
        port: mysql_port,
        innodb_buffer_pool_size_mb: 64,
        innodb_redo_log_capacity_mb: 32,
        ..Default::default()
    };
    apply_managed_my_ini(&paths, &inst_id, &mysql_info, &data_dir, &my_cfg).unwrap();
    let _init = initialize_mysql_instance(&paths, &db, &mysql_info, &inst_id, &redactor).unwrap();

    // Ordered Start All (MySQL -> verify -> Apache -> verify).
    let mgr = ProcessManager::new(redactor.clone());
    // Wait for MySQL first boot and rotate expired root password so start_all can run full SQL probe.
    let mysql_proc_id = localdev_mysql::mysql_process_id(&inst_id);
    start_managed_mysql(
        &mgr,
        &paths,
        localdev_mysql::MysqlStartParams {
            info: &mysql_info,
            instance_id: &inst_id,
            data_dir: &data_dir,
            bind_address: "127.0.0.1",
            port: mysql_port,
            graceful_timeout_secs: 30,
        },
    )
    .await
    .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(d) = mgr.diagnostics(&mysql_proc_id).await
            && d.summary.state == ProcessState::Healthy
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "MySQL first boot timed out"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let root_pw = generate_strong_password();
    redactor.register_secret(&root_pw);
    rotate_expired_root_password(
        &paths.cache_ipc_dir(),
        &mysql_info,
        &inst_id,
        "127.0.0.1",
        mysql_port,
        &root_pw,
        &redactor,
    )
    .await
    .unwrap();
    stop_managed_mysql(
        &mgr,
        &paths,
        &redactor,
        localdev_mysql::MysqlStopParams {
            info: &mysql_info,
            instance_id: &inst_id,
            bind_address: "127.0.0.1",
            port: mysql_port,
            graceful_timeout: Duration::from_secs(30),
            explicit_password: None,
        },
    )
    .await
    .unwrap();

    let start_rep = execute_stack_start_all(
        &mgr,
        &paths,
        &db_path,
        &redactor,
        Some((
            inst_id.clone(),
            mysql_info.clone(),
            data_dir.clone(),
            "127.0.0.1".into(),
            mysql_port,
            30,
        )),
        Some((apache_info.clone(), "127.0.0.1".into(), apache_port)),
    )
    .await;
    assert!(start_rep.succeeded, "stack_start_all failed: {start_rep:?}");
    assert_eq!(start_rep.steps.len(), 4);

    // Confirm VirtualHost serves over HTTP while stack is running!
    let resp = http_get_host(apache_port, "demo.test", "/");
    assert!(resp.contains("CROSS_SERVICE_VHOST_OK"), "resp={resp}");

    // Confirm persisted process identity recovery matches live MySQL & Apache processes!
    let outcomes = recover_persisted_services(&paths, &db_path, &redactor)
        .await
        .expect("recover_persisted_services should succeed");
    assert!(
        outcomes
            .iter()
            .any(|o| o.service_name == "mysql" && o.status == RecoveryStatus::Reattached),
        "outcomes={outcomes:?}"
    );
    assert!(
        outcomes
            .iter()
            .any(|o| o.service_name == "apache" && o.status == RecoveryStatus::Reattached),
        "outcomes={outcomes:?}"
    );
    // Tampered creation timestamp MUST report IdentityMismatch (never attach!).
    let svc_ap = db.get_service("apache").unwrap().unwrap();
    let bad_rec = PersistedProcessRecord {
        service_name: "apache".into(),
        runtime_id: svc_ap.runtime_id,
        pid: svc_ap.last_pid,
        creation_time_100ns: svc_ap
            .last_pid_start_time
            .and_then(|s| s.parse::<u64>().ok())
            .map(|t| t + 1),
        exe_path: svc_ap.exe_path,
        config_path: svc_ap.config_path,
        data_dir: None,
    };
    assert_eq!(
        verify_persisted_identity(&bad_rec).status,
        RecoveryStatus::IdentityMismatch
    );

    // Create a DB & restricted user using canary password.
    let mut conn = connect_instance(
        &inst_id,
        "127.0.0.1",
        mysql_port,
        &data_dir,
        &redactor,
        None,
    )
    .await
    .unwrap();
    create_database(&mut conn, "cs_demo_db").await.unwrap();
    create_user(&mut conn, "cs_app", "127.0.0.1", canary_pw)
        .await
        .unwrap();
    grant_database_privileges(&mut conn, "cs_app", "127.0.0.1", "cs_demo_db")
        .await
        .unwrap();
    let _ = conn.disconnect().await;

    // Ordered Stop All (Apache graceful -> MySQL graceful -> ports released).
    let stop_rep = execute_stack_stop_all(
        &mgr,
        &paths,
        &db_path,
        &redactor,
        Some((
            inst_id.clone(),
            mysql_info,
            "127.0.0.1".into(),
            mysql_port,
            30,
        )),
        Some(apache_port),
    )
    .await;
    assert!(stop_rep.succeeded, "stack_stop_all failed: {stop_rep:?}");
    assert_eq!(stop_rep.steps.len(), 4);

    // Canary password scan across EVERY log directory under DataRoot!
    tracing::info!(pw = %canary_pw, "Intentional canary test log line");
    let mut secret_hits = Vec::new();
    scan_dir_for_secret(&paths.data_root().join("logs"), canary_pw, &mut secret_hits);
    assert!(
        secret_hits.is_empty(),
        "Canary password leaked into log files: {secret_hits:?}"
    );

    // Windows PATH must remain completely untouched.
    assert_eq!(std::env::var("PATH").unwrap_or_default(), path_before);
}

const APPROVED_PHP84_NTS_ZIP: &str = r"C:\LocalDev\cache\php-8.4.29-nts-Win32-vs17-x64.zip";
const APPROVED_PHP84_NTS_SHA256: &str =
    "ed349675f2a8d34dd19867285465ee594e24157c4969c1fe7538366892f0eaa6";
const LARAGON_MOD_FCGID_VS18: &str =
    r"C:\laragon\etc\apache2\modules\mod_fcgid-2.3.10-win64-VS18.so";
const EXPECTED_LARAGON_FCGID_SHA256: &str =
    "ad5197f7d20e9d89ce0cbe3d1eea37a75453b0836cfe5527e17b4b06696ee398";
const EXPECTED_LARAGON_HTTPD_SHA256: &str =
    "4708bc74f2b394ccc16e8be65db9557197f2256acf96f2405839aae6dea992fe";

fn normalize_cmp(path: &str) -> String {
    path.trim()
        .strip_prefix(r"\\?\")
        .unwrap_or(path.trim())
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn count_temp_owned_processes(exe_substring: &str) -> usize {
    let needle = exe_substring.to_ascii_lowercase().replace('\'', "''");
    let script = format!(
        "@(Get-CimInstance Win32_Process | Where-Object {{ $_.ExecutablePath -and $_.ExecutablePath.ToLower().Contains('{needle}') }}).Count"
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .trim()
            .parse::<usize>()
            .unwrap_or(0),
        Err(_) => 0,
    }
}

fn resolve_approved_php84_zip() -> PathBuf {
    let cached = PathBuf::from(APPROVED_PHP84_NTS_ZIP);
    if cached.is_file() {
        return cached;
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("bundled-runtimes")
        .join("php-8.4.29-nts-Win32-vs17-x64.zip")
}

#[tokio::test]
async fn real_apache_mod_fcgid_php_nts_http_execution() {
    let zip_path_buf = resolve_approved_php84_zip();
    let zip_path = zip_path_buf.as_path();
    let fcgid_so = Path::new(LARAGON_MOD_FCGID_VS18);
    let Some(apache_root) = find_host_apache_root() else {
        panic!("Host Apache 2.4.71 VS18 not found; required for approved FastCGI test.");
    };
    assert!(
        zip_path.is_file(),
        "Approved PHP 8.4.29 NTS archive missing at {} (and fallback {APPROVED_PHP84_NTS_ZIP})",
        zip_path.display()
    );
    assert!(
        fcgid_so.is_file(),
        "Approved read-only mod_fcgid VS18 module missing at {LARAGON_MOD_FCGID_VS18}"
    );

    let cancel = CancellationToken::new();
    let path_before = std::env::var("PATH").unwrap_or_default();
    let httpd_exe_path = apache_root.join("bin").join("httpd.exe");

    // Baseline read-only integrity check on host Laragon binaries.
    let fcgid_hash_before =
        compute_file_hash(fcgid_so, ChecksumAlgorithm::Sha256, &cancel).unwrap();
    let httpd_hash_before =
        compute_file_hash(&httpd_exe_path, ChecksumAlgorithm::Sha256, &cancel).unwrap();
    assert_eq!(
        fcgid_hash_before.to_ascii_lowercase(),
        EXPECTED_LARAGON_FCGID_SHA256
    );
    assert_eq!(
        httpd_hash_before.to_ascii_lowercase(),
        EXPECTED_LARAGON_HTTPD_SHA256
    );

    // 1. Isolated temporary DataRoot + SQLite metadata DB.
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();

    // 2. Import PHP 8.4.29 NTS x64 via real localdev-runtime pipeline with SHA-256 verification.
    let req = ImportRuntimeRequest {
        id: "php-8.4.29-nts".into(),
        kind: RuntimeKind::Php,
        version: "8.4.29".into(),
        arch: RuntimeArch::X64,
        archive_path: zip_path.display().to_string(),
        signature_path: None,
        checksum_algorithm: ChecksumAlgorithm::Sha256,
        expected_checksum: Some(APPROVED_PHP84_NTS_SHA256.into()),
        allow_unverified: false,
        required_relative_files: vec!["php.exe".into(), "php-cgi.exe".into()],
        notes: Some("Approved PHP 8.4.29 NTS x64 FastCGI integration test".into()),
        source: DistributionSource::OfficialGuide,
    };
    let imported = import_runtime_archive(&paths, &db, &req, &Default::default(), &cancel).unwrap();
    assert_eq!(imported.verification_status, VerificationStatus::Verified);

    // 3. Discover managed PHP & verify x64 NTS + php-cgi.exe + managed php.ini.
    let managed_phps = discover_managed_php_installations(&paths, &db).unwrap();
    let mut php_info = managed_phps
        .into_iter()
        .find(|p| p.runtime_id.as_deref() == Some("php-8.4.29-nts"))
        .expect("Imported PHP 8.4.29 NTS not discovered");
    assert_eq!(php_info.version, "8.4.29");
    assert!(php_info.is_nts, "Expected PHP NTS build");
    assert!(!php_info.thread_safe, "Expected thread_safe == false");
    assert_eq!(php_info.arch, "x64");
    assert!(
        php_info
            .cgi_executable_path
            .as_deref()
            .is_some_and(|p| Path::new(p).is_file())
    );

    let php_install_dir = PathBuf::from(&php_info.executable_path)
        .parent()
        .unwrap()
        .to_path_buf();
    let managed_ini =
        ensure_managed_ini_from_template(&paths, "php-8.4.29-nts", &php_install_dir).unwrap();
    let ext_dir = php_install_dir.join("ext");
    let mut directives = std::collections::BTreeMap::new();
    directives.insert(
        "extension_dir".into(),
        format!("\"{}\"", ext_dir.display().to_string().replace('\\', "/")),
    );
    directives.insert("display_errors".into(), "Off".into());
    directives.insert("memory_limit".into(), "256M".into());
    update_managed_php_ini(
        &paths,
        "php-8.4.29-nts",
        Path::new(&php_info.executable_path),
        &managed_ini,
        &directives,
        &[ExtensionToggle {
            name: "mbstring".into(),
            enabled: true,
        }],
    )
    .unwrap();
    php_info.managed_ini = Some(managed_ini.display().to_string());

    // 4. Probe read-only Apache 2.4.71 VS18 + validate FastCGI integration gate.
    let apache_info = probe_apache_installation(
        &apache_root,
        false,
        Some("fcgi-apache".into()),
        "host-readonly",
    )
    .unwrap();
    let report = validate_fastcgi_integration(&apache_info, Some(fcgid_so), &php_info);
    assert!(
        report.compatible,
        "Expected compatible FastCGI report, errors={:?} warnings={:?}",
        report.errors, report.warnings
    );
    assert!(report.php_is_nts);

    // 5. Write isolated PHP test scripts (no phpinfo() exposed).
    let default_doc = ensure_default_web_assets(&paths).unwrap();
    fs::write(
        default_doc.join("fcgi_check.php"),
        concat!(
            "<?php\n",
            "$n = $_GET['n'] ?? '0';\n",
            "echo 'SAPI=' . php_sapi_name() . \"\\n\";\n",
            "echo 'VER=' . PHP_VERSION . \"\\n\";\n",
            "echo 'ZTS=' . (PHP_ZTS ? '1' : '0') . \"\\n\";\n",
            "echo 'INI=' . (php_ini_loaded_file() ?: '') . \"\\n\";\n",
            "echo 'CGI_PID=' . getmypid() . \"\\n\";\n",
            "echo 'MBSTRING=' . (extension_loaded('mbstring') ? '1' : '0') . \"\\n\";\n",
            "echo 'N=' . $n . \"\\n\";\n",
        ),
    )
    .unwrap();
    fs::write(
        default_doc.join("syntax_err.php"),
        "<?php this is invalid php syntax !!!\n",
    )
    .unwrap();

    // 6. Apply isolated Apache httpd.conf + fcgid.conf on a free ephemeral loopback port.
    let port = pick_free_port();
    let mut cfg = ApacheConfigSettings::default_for_root(default_doc.display().to_string());
    cfg.port = port;
    cfg.server_name = "localhost".into();
    cfg.directory_index = "index.php index.html".into();
    cfg.fastcgi_enabled = true;
    cfg.fcgid_module_path = Some(LARAGON_MOD_FCGID_VS18.into());
    let applied = apply_managed_apache_config(&paths, &apache_info, &cfg, Some(&php_info)).unwrap();
    assert!(applied.validation_output.contains("Syntax OK"));
    assert!(applied.fcgid_config_path.is_some());

    // Add a managed VirtualHost wired to PHP 8.4.29 NTS.
    let vh_dir = tmp.path().join("projects").join("vh-php");
    fs::create_dir_all(&vh_dir).unwrap();
    fs::write(
        vh_dir.join("vhost_check.php"),
        "<?php echo 'VHOST_PHP=' . PHP_VERSION . '|SAPI=' . php_sapi_name() . '|INI=' . (php_ini_loaded_file() ?: '');\n",
    )
    .unwrap();
    let vh_res = upsert_virtual_host(
        &paths,
        &db,
        &apache_info,
        &VirtualHostSpec {
            id: "fcgi-vhost".into(),
            project_id: None,
            server_name: "fcgi-vhost.test".into(),
            document_root: vh_dir.display().to_string(),
            port,
            php_runtime_id: Some("php-8.4.29-nts".into()),
            allow_override: "All".into(),
            enable_directory_listing: false,
            enabled: true,
        },
        Some(&php_info),
        Some(fcgid_so),
    )
    .unwrap();
    assert!(vh_res.validation_syntax.contains("Syntax OK"));
    assert!(vh_res.validation_vhosts.contains("fcgi-vhost.test"));

    // Confirm `httpd.exe -M` actually loads fcgid_module!
    let main_conf = managed_httpd_conf_path(&paths);
    let (ok_m, out_m) = run_httpd_check(&httpd_exe_path, &main_conf, "-M").unwrap();
    assert!(ok_m);
    assert!(
        out_m.contains("fcgid_module"),
        "Expected fcgid_module in httpd -M output: {out_m}"
    );

    // 7. Start real Apache on loopback and wait for HTTP Healthy.
    let redactor = SecretRedactor::new();
    let mgr = ProcessManager::new(redactor.clone());
    start_managed_apache(&mgr, &apache_info, &main_conf, "127.0.0.1", port)
        .await
        .unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    let mut healthy = false;
    while std::time::Instant::now() < deadline {
        if let Ok(d) = mgr.diagnostics(APACHE_PROCESS_ID).await
            && d.summary.state == ProcessState::Healthy
        {
            healthy = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    if !healthy {
        let err_log =
            fs::read_to_string(paths.apache_logs_dir().join("error.log")).unwrap_or_default();
        let _ = mgr.stop(APACHE_PROCESS_ID).await;
        panic!("Apache FastCGI did not become Healthy! error.log:\n{err_log}");
    }

    // 8. Execute real HTTP -> Apache -> mod_fcgid -> php-cgi.exe (NTS 8.4.29) requests!
    let resp1 = http_get_host(port, "localhost", "/fcgi_check.php?n=1");
    let resp2 = http_get_host(port, "localhost", "/fcgi_check.php?n=2");
    let resp_vh = http_get_host(port, "fcgi-vhost.test", "/vhost_check.php");
    let resp_err = http_get_host(port, "localhost", "/syntax_err.php");
    let resp3 = http_get_host(port, "localhost", "/fcgi_check.php?n=3");

    // Capture live php-cgi.exe worker count belonging to our temp DataRoot BEFORE shutdown.
    let temp_cgi_marker = paths
        .runtime_php_dir()
        .join("php-8.4.29-nts")
        .join("php-cgi.exe")
        .display()
        .to_string();
    let cgi_alive_during_run = count_temp_owned_processes(&temp_cgi_marker);

    // 9. Graceful shutdown via Win32 ap<pid>_shutdown event.
    let stop_summary = mgr.stop(APACHE_PROCESS_ID).await.unwrap();
    assert_eq!(stop_summary.state, ProcessState::Stopped);

    // Give Win32 Job Object / process teardown a short beat and assert ZERO surviving workers.
    tokio::time::sleep(Duration::from_millis(400)).await;
    let cgi_after_stop = count_temp_owned_processes(&temp_cgi_marker);
    assert_eq!(
        cgi_after_stop, 0,
        "Orphaned php-cgi.exe process remained after Apache graceful shutdown!"
    );

    let err_log_after =
        fs::read_to_string(paths.apache_logs_dir().join("error.log")).unwrap_or_default();

    // Assert Request #1
    assert!(
        resp1.contains("200 OK"),
        "resp1 failed:\n{resp1}\nerror.log:\n{err_log_after}"
    );
    assert!(resp1.contains("SAPI=cgi-fcgi"), "resp1:\n{resp1}");
    assert!(resp1.contains("VER=8.4.29"), "resp1:\n{resp1}");
    assert!(resp1.contains("ZTS=0"), "resp1:\n{resp1}");
    assert!(resp1.contains("MBSTRING=1"), "resp1:\n{resp1}");
    assert!(resp1.contains("N=1"), "resp1:\n{resp1}");
    let expected_ini_norm = normalize_cmp(&managed_ini.display().to_string());
    let resp1_ini_line = resp1
        .lines()
        .find_map(|l| l.strip_prefix("INI="))
        .unwrap_or("");
    assert_eq!(
        normalize_cmp(resp1_ini_line),
        expected_ini_norm,
        "PHP CGI did not load isolated managed php.ini! got='{resp1_ini_line}' expected='{}'",
        managed_ini.display()
    );

    // Assert Request #2 succeeded without restarting Apache (and confirm php-cgi worker ran!).
    assert!(resp2.contains("200 OK"), "resp2:\n{resp2}");
    assert!(resp2.contains("VER=8.4.29"), "resp2:\n{resp2}");
    assert!(resp2.contains("N=2"), "resp2:\n{resp2}");
    assert!(
        cgi_alive_during_run >= 1,
        "Expected at least 1 active temp php-cgi.exe worker during FastCGI requests"
    );

    // Assert VirtualHost routed to PHP 8.4.29 NTS via mod_fcgid!
    assert!(resp_vh.contains("200 OK"), "resp_vh:\n{resp_vh}");
    assert!(resp_vh.contains("VHOST_PHP=8.4.29"), "resp_vh:\n{resp_vh}");
    assert!(resp_vh.contains("SAPI=cgi-fcgi"), "resp_vh:\n{resp_vh}");

    // Assert invalid PHP script returned controlled HTTP 500 without crashing Apache!
    assert!(
        resp_err.contains("500 "),
        "Expected HTTP 500 for syntax error script, got:\n{resp_err}"
    );
    assert!(
        resp3.contains("200 OK"),
        "Apache failed to recover after syntax error:\n{resp3}"
    );
    assert!(resp3.contains("N=3"), "resp3:\n{resp3}");

    // 10. Verify Windows PATH and host Laragon binaries remained untouched byte-for-byte!
    assert_eq!(std::env::var("PATH").unwrap_or_default(), path_before);
    let fcgid_hash_after = compute_file_hash(fcgid_so, ChecksumAlgorithm::Sha256, &cancel).unwrap();
    let httpd_hash_after =
        compute_file_hash(&httpd_exe_path, ChecksumAlgorithm::Sha256, &cancel).unwrap();
    assert_eq!(fcgid_hash_after, fcgid_hash_before);
    assert_eq!(httpd_hash_after, httpd_hash_before);
}

#[tokio::test]
async fn fastcgi_failure_and_safety_checks() {
    let Some(apache_root) = find_host_apache_root() else {
        eprintln!("No host Apache found; skipping FastCGI failure & safety test.");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    let apache_info = probe_apache_installation(
        &apache_root,
        false,
        Some("fcgi-neg-apache".into()),
        "host-readonly",
    )
    .unwrap();
    let fcgid_so = Path::new(LARAGON_MOD_FCGID_VS18);

    // 1. Thread-Safe (TS) host PHP must be rejected by NTS validation.
    if let Some(ts_php) = detect_external_php_installations()
        .into_iter()
        .find(|p| !p.is_nts)
    {
        let r = validate_fastcgi_integration(&apache_info, Some(fcgid_so), &ts_php);
        assert!(!r.compatible);
        assert!(r.errors.iter().any(|e| e.contains("Thread Safe")));
    }

    // 2. Missing php-cgi.exe rejected.
    let fake_php_dir = tmp.path().join("fake-php");
    fs::create_dir_all(fake_php_dir.join("ext")).unwrap();
    fs::write(fake_php_dir.join("php.exe"), b"MZnotreal").unwrap();
    let missing_cgi = localdev_php::PhpBuildInfo {
        executable_path: fake_php_dir.join("php.exe").display().to_string(),
        cgi_executable_path: None,
        version: "8.4.29".into(),
        major: 8,
        minor: 4,
        patch: 29,
        thread_safe: false,
        is_nts: true,
        arch: "x64".into(),
        vc_tag: Some("vs17".into()),
        banner: String::new(),
        loaded_ini: None,
        managed_ini: None,
        extension_dir: Some(fake_php_dir.join("ext").display().to_string()),
        enabled_extensions: vec![],
        available_extension_dlls: vec![],
        is_managed: true,
        runtime_id: Some("fake-php".into()),
        source_label: "test".into(),
    };
    let r_no_cgi = validate_fastcgi_integration(&apache_info, Some(fcgid_so), &missing_cgi);
    assert!(!r_no_cgi.compatible);
    assert!(r_no_cgi.errors.iter().any(|e| e.contains("php-cgi.exe")));

    // 3. Invalid PHP executable (missing file) + invalid php-cgi.exe rejected.
    let mut bad_exe = missing_cgi.clone();
    bad_exe.executable_path = tmp.path().join("does-not-exist.exe").display().to_string();
    bad_exe.cgi_executable_path = Some(tmp.path().join("missing-cgi.exe").display().to_string());
    let r_bad_exe = validate_fastcgi_integration(&apache_info, Some(fcgid_so), &bad_exe);
    assert!(!r_bad_exe.compatible);

    // 4. Missing and invalid (non-PE) mod_fcgid.so rejected.
    let r_missing_mod = validate_fastcgi_integration(
        &apache_info,
        Some(&tmp.path().join("no_such_mod_fcgid.so")),
        &missing_cgi,
    );
    assert!(!r_missing_mod.compatible);
    let bad_so = tmp.path().join("bad_fcgid.so");
    fs::write(&bad_so, b"not a valid PE module").unwrap();
    let r_bad_mod = validate_fastcgi_integration(&apache_info, Some(&bad_so), &missing_cgi);
    assert!(!r_bad_mod.compatible);
    assert!(r_bad_mod.errors.iter().any(|e| e.contains("PE")));

    // 5. Invalid Apache FastCGI directive rejected by real `httpd.exe -t`.
    let bad_conf = paths.config_apache_dir().join("bad-fcgid.conf");
    fs::write(&bad_conf, "FcgidBogusDirective 999\r\n").unwrap();
    let (ok_bad, _) =
        run_httpd_check(&apache_root.join("bin").join("httpd.exe"), &bad_conf, "-t").unwrap();
    assert!(!ok_bad);

    // 6. Port conflict fails cleanly WITHOUT killing external listener.
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let occ_port = occupied.local_addr().unwrap().port();
    let default_doc = ensure_default_web_assets(&paths).unwrap();
    let mut cfg = ApacheConfigSettings::default_for_root(default_doc.display().to_string());
    cfg.port = occ_port;
    cfg.server_name = "localhost".into();
    apply_managed_apache_config(&paths, &apache_info, &cfg, None).unwrap();
    let mgr = ProcessManager::new(SecretRedactor::new());
    let conflict_err = start_managed_apache(
        &mgr,
        &apache_info,
        &managed_httpd_conf_path(&paths),
        "127.0.0.1",
        occ_port,
    )
    .await;
    assert!(matches!(
        conflict_err,
        Err(ApacheError::Process(ProcessError::PortConflict { .. }))
    ));
    assert!(occupied.local_addr().is_ok());
}
