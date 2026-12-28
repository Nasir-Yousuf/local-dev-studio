use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use localdev_apache::{
    ApacheConfigSettings, VirtualHostSpec, apply_managed_apache_config, ensure_default_web_assets,
    probe_apache_installation, upsert_virtual_host,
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
    detect_external_php_installations, import_ca_bundle, wire_ca_bundle_into_php_ini,
};
use localdev_process::{
    PersistedProcessRecord, ProcessManager, ProcessState, RecoveryStatus, verify_persisted_identity,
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
    let outcomes = recover_persisted_services(&paths, &db_path, &redactor).await;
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

#[test]
#[ignore = "PENDING explicit user approval to import PHP 8.4 NTS x64 ZIP (no NTS PHP installed on host)"]
fn pending_real_apache_mod_fcgid_php_nts_http_execution() {
    panic!("Requires approved Windows x64 PHP 8.4 NTS distribution");
}
