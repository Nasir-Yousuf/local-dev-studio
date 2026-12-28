use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use localdev_apache::{
    APACHE_PROCESS_ID, ApacheConfigSettings, ApacheError, VirtualHostSpec,
    apply_managed_apache_config, detect_fcgid_phprc_collision, ensure_default_web_assets,
    find_enabled_php_vhosts, httpd_conf_includes_fcgid, list_virtual_hosts,
    managed_httpd_conf_path, probe_apache_installation, remove_virtual_host,
    render_fcgid_cmd_options, render_vhost_conf, set_virtual_host_enabled, start_managed_apache,
    upsert_virtual_host, validate_server_name, validate_vhost_id, vhost_conf_path,
};
use localdev_core::{MetadataDb, SecretRedactor, StoragePaths};
use localdev_php::detect_external_php_installations;
use localdev_process::{ProcessManager, ProcessState};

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
    let xampp = PathBuf::from(r"C:\xampp\apache");
    if xampp.join("bin").join("httpd.exe").is_file() {
        return Some(xampp);
    }
    None
}

#[test]
fn validate_server_name_and_vhost_id_reject_malformed_and_injection_inputs() {
    assert_eq!(validate_server_name("MyApp.Test").unwrap(), "myapp.test");
    assert_eq!(validate_server_name("localhost").unwrap(), "localhost");
    assert_eq!(
        validate_server_name("api-1.local.test").unwrap(),
        "api-1.local.test"
    );

    for bad in [
        "",
        "*.test",
        "bad domain.test",
        "app.test:8080",
        "app..test",
        ".app.test",
        "app.test.",
        "-app.test",
        "app-.test",
        "app.test\r\nRedirect / http://evil",
        "app.test\" quote",
        "app_underscore.test",
    ] {
        assert!(
            validate_server_name(bad).is_err(),
            "Expected ServerName rejection for '{bad}'"
        );
    }

    assert_eq!(validate_vhost_id("my-app_1").unwrap(), "my-app_1");
    for bad_id in ["", "../escape", "Upper", "has space", "-dash", "a/b", "a.b"] {
        assert!(
            validate_vhost_id(bad_id).is_err(),
            "Expected vhost id rejection for '{bad_id}'"
        );
    }
}

#[test]
fn render_vhost_conf_blocks_traversal_internal_dirs_and_ts_php() {
    let Some(apache_root) = find_host_apache_root() else {
        eprintln!("No host Apache found; skipping render_vhost_conf host-binary check.");
        return;
    };
    let (tmp, paths, _) = setup_env();
    let apache_info = probe_apache_installation(
        &apache_root,
        false,
        Some("host-apache".into()),
        "host-readonly",
    )
    .unwrap();

    // Traversal in DocumentRoot refused.
    let proj = tmp.path().join("site-a");
    fs::create_dir_all(&proj).unwrap();
    let trav = VirtualHostSpec {
        id: "site-a".into(),
        project_id: None,
        server_name: "site-a.test".into(),
        document_root: proj.join("..").join("site-a").display().to_string(),
        port: 8080,
        php_runtime_id: None,
        allow_override: "All".into(),
        enable_directory_listing: false,
        enabled: true,
    };
    assert!(matches!(
        render_vhost_conf(&paths, &trav, &apache_info, None, None),
        Err(ApacheError::UnsafePath(_))
    ));

    // Internal DataRoot subdirectories refused.
    let internal = VirtualHostSpec {
        document_root: paths.config_apache_dir().display().to_string(),
        ..trav.clone()
    };
    assert!(matches!(
        render_vhost_conf(&paths, &internal, &apache_info, None, None),
        Err(ApacheError::UnsafePath(_))
    ));

    // Host PHP builds are Thread-Safe (TS) and MUST be refused for FastCGI VirtualHosts!
    if let Some(ts_php) = detect_external_php_installations()
        .into_iter()
        .find(|p| !p.is_nts)
    {
        let ts_spec = VirtualHostSpec {
            document_root: proj.display().to_string(),
            php_runtime_id: ts_php.runtime_id.clone(),
            ..trav.clone()
        };
        assert!(matches!(
            render_vhost_conf(&paths, &ts_spec, &apache_info, Some(&ts_php), None),
            Err(ApacheError::FastCgiIncompatible(_))
        ));
    }

    // Valid static vhost disables directory listing by default and never touches hosts.
    let valid_spec = VirtualHostSpec {
        document_root: proj.display().to_string(),
        ..trav
    };
    let (conf, _) = render_vhost_conf(&paths, &valid_spec, &apache_info, None, None).unwrap();
    assert!(conf.contains("ServerName site-a.test"));
    assert!(conf.contains("Options -Indexes +FollowSymLinks"));
    assert!(!conf.contains("phpinfo"));
}

#[tokio::test]
async fn real_apache_multiple_vhosts_lifecycle_rollback_and_http_serving() {
    let Some(apache_root) = find_host_apache_root() else {
        eprintln!("No host Apache found; skipping real Apache VirtualHost integration test.");
        return;
    };

    let (tmp, paths, db) = setup_env();
    let apache_info = probe_apache_installation(
        &apache_root,
        false,
        Some("host-apache-vh".into()),
        "host-readonly",
    )
    .unwrap();
    let doc_default = ensure_default_web_assets(&paths).unwrap();
    let port = pick_free_port();

    let mut cfg = ApacheConfigSettings::default_for_root(doc_default.display().to_string());
    cfg.port = port;
    cfg.server_name = "localhost".into();
    cfg.directory_index = "index.html".into();
    apply_managed_apache_config(&paths, &apache_info, &cfg, None).unwrap();

    // Two isolated project docroots outside DataRoot.
    let site_a_dir = tmp.path().join("projects").join("alpha");
    let site_b_dir = tmp.path().join("projects").join("beta");
    fs::create_dir_all(&site_a_dir).unwrap();
    fs::create_dir_all(&site_b_dir).unwrap();
    fs::write(site_a_dir.join("index.html"), "ALPHA_VHOST_OK").unwrap();
    fs::write(site_b_dir.join("index.html"), "BETA_VHOST_OK").unwrap();

    let spec_a = VirtualHostSpec {
        id: "alpha".into(),
        project_id: None,
        server_name: "alpha.test".into(),
        document_root: site_a_dir.display().to_string(),
        port,
        php_runtime_id: None,
        allow_override: "All".into(),
        enable_directory_listing: false,
        enabled: true,
    };
    let spec_b = VirtualHostSpec {
        id: "beta".into(),
        project_id: None,
        server_name: "beta.test".into(),
        document_root: site_b_dir.display().to_string(),
        port,
        php_runtime_id: None,
        allow_override: "All".into(),
        enable_directory_listing: false,
        enabled: true,
    };

    let res_a = upsert_virtual_host(&paths, &db, &apache_info, &spec_a, None, None).unwrap();
    let res_b = upsert_virtual_host(&paths, &db, &apache_info, &spec_b, None, None).unwrap();
    assert!(!res_a.row.hosts_synced);
    assert!(!res_b.row.hosts_synced);
    assert!(res_a.validation_syntax.contains("Syntax OK"));
    assert!(res_a.validation_vhosts.contains("alpha.test"));
    assert!(res_b.validation_vhosts.contains("beta.test"));
    assert_eq!(list_virtual_hosts(&db).unwrap().len(), 2);

    // Start real Apache on ephemeral loopback port and confirm Host-header routing works
    // without touching the Windows hosts file!
    let mgr = ProcessManager::new(SecretRedactor::new());
    let main_conf = managed_httpd_conf_path(&paths);
    start_managed_apache(&mgr, &apache_info, &main_conf, "127.0.0.1", port)
        .await
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if let Ok(d) = mgr.diagnostics(APACHE_PROCESS_ID).await
            && d.summary.state == ProcessState::Healthy
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Apache VirtualHost instance did not become Healthy"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    let resp_a = http_get_host(port, "alpha.test", "/");
    let resp_b = http_get_host(port, "beta.test", "/");
    let stop_res = mgr.stop(APACHE_PROCESS_ID).await;
    assert!(
        stop_res.is_ok(),
        "Apache graceful stop failed: {stop_res:?}"
    );

    assert!(resp_a.contains("200 OK"), "alpha resp: {resp_a}");
    assert!(resp_a.contains("ALPHA_VHOST_OK"), "alpha resp: {resp_a}");
    assert!(resp_b.contains("200 OK"), "beta resp: {resp_b}");
    assert!(resp_b.contains("BETA_VHOST_OK"), "beta resp: {resp_b}");

    // Disable beta and verify `.conf.disabled` + SQLite state.
    let disabled = set_virtual_host_enabled(&paths, &db, &apache_info, "beta", false).unwrap();
    assert!(!disabled.row.enabled);
    assert!(vhost_conf_path(&paths, "beta", false).unwrap().is_file());
    assert!(!vhost_conf_path(&paths, "beta", true).unwrap().exists());

    // Corrupted manual directive inside a separate file causes rollback of `set_virtual_host_enabled`!
    let bad_file = paths.config_apache_vhosts_dir().join("zzz-broken.conf");
    fs::write(&bad_file, "InvalidLocalDevDirective Boom\r\n").unwrap();
    let rollback_err = set_virtual_host_enabled(&paths, &db, &apache_info, "beta", true);
    assert!(matches!(
        rollback_err,
        Err(ApacheError::ConfigValidationFailed(_))
    ));
    // Prior `.conf.disabled` state was restored on rollback!
    assert!(vhost_conf_path(&paths, "beta", false).unwrap().is_file());
    assert!(!vhost_conf_path(&paths, "beta", true).unwrap().exists());
    let _ = fs::remove_file(&bad_file);

    // Remove alpha & beta — backups created, SQLite cleared, project files UNTOUCHED!
    let bak_a = remove_virtual_host(&paths, &db, &apache_info, "alpha").unwrap();
    assert!(bak_a.as_deref().is_some_and(|p| Path::new(p).is_file()));
    remove_virtual_host(&paths, &db, &apache_info, "beta").unwrap();
    assert!(list_virtual_hosts(&db).unwrap().is_empty());
    assert_eq!(
        fs::read_to_string(site_a_dir.join("index.html")).unwrap(),
        "ALPHA_VHOST_OK"
    );
    assert_eq!(
        fs::read_to_string(site_b_dir.join("index.html")).unwrap(),
        "BETA_VHOST_OK"
    );
}

#[test]
fn fastcgi_cmd_options_includes_full_env_and_detects_phprc_collision() {
    let (_tmp, paths, _) = setup_env();
    let opts = render_fcgid_cmd_options(
        "C:/LocalDev/runtimes/php/php-8.4/php-cgi.exe",
        "C:/LocalDev/runtimes/php/php-8.4",
        "C:/LocalDev/config/php/php-8.4",
        1000,
    )
    .unwrap();
    for required in [
        "InitialEnv \"PATH=C:/LocalDev/runtimes/php/php-8.4;",
        "InitialEnv \"SystemRoot=",
        "InitialEnv \"SystemDrive=",
        "InitialEnv \"TEMP=",
        "InitialEnv \"TMP=",
        "InitialEnv \"windir=",
        "InitialEnv \"PHPRC=C:/LocalDev/config/php/php-8.4\"",
        "InitialEnv \"PHP_FCGI_MAX_REQUESTS=1000\"",
    ] {
        assert!(opts.contains(required), "Missing {required} in:\n{opts}");
    }

    let vhosts_dir = paths.config_apache_vhosts_dir();
    fs::write(vhosts_dir.join("proj-a.conf"), &opts).unwrap();
    // Same (php-cgi.exe, PHPRC) pair is allowed (shared php.ini per runtime).
    assert!(
        detect_fcgid_phprc_collision(
            &vhosts_dir,
            "proj-b",
            "C:/LocalDev/runtimes/php/php-8.4/php-cgi.exe",
            "C:/LocalDev/config/php/php-8.4",
        )
        .is_none()
    );
    // Different PHPRC for same php-cgi.exe collides and must be rejected!
    assert_eq!(
        detect_fcgid_phprc_collision(
            &vhosts_dir,
            "proj-b",
            "C:/LocalDev/runtimes/php/php-8.4/php-cgi.exe",
            "C:/LocalDev/config/php/other-ini",
        ),
        Some("proj-a.conf".into())
    );
}

#[tokio::test]
async fn real_apache_fail_closed_denies_php_and_env_plaintext_without_fastcgi() {
    let Some(apache_root) = find_host_apache_root() else {
        eprintln!("No host Apache found; skipping fail-closed Apache HTTP test.");
        return;
    };

    let (_tmp, paths, db) = setup_env();
    let apache_info = probe_apache_installation(
        &apache_root,
        false,
        Some("host-apache-fc".into()),
        "host-readonly",
    )
    .unwrap();
    let doc_default = ensure_default_web_assets(&paths).unwrap();
    let port = pick_free_port();

    let mut cfg = ApacheConfigSettings::default_for_root(doc_default.display().to_string());
    cfg.port = port;
    cfg.server_name = "localhost".into();
    cfg.directory_index = "index.html".into();
    cfg.fastcgi_enabled = false;
    apply_managed_apache_config(&paths, &apache_info, &cfg, None).unwrap();

    // Verify rendered httpd.conf never wraps PHP protection in `<IfModule>`.
    let main_conf = managed_httpd_conf_path(&paths);
    let main_text = fs::read_to_string(&main_conf).unwrap();
    assert!(!httpd_conf_includes_fcgid(&main_conf));
    assert!(main_text.contains("Require all denied"));
    assert!(!main_text.contains("<IfModule fcgid_module>"));

    // Place a static file, a PHP file with secret marker, and a `.env` file in a vhost docroot.
    let site_dir = paths
        .default_projects_dir()
        .join("static-site")
        .join("public");
    fs::create_dir_all(&site_dir).unwrap();
    fs::write(site_dir.join("index.html"), "STATIC_OK").unwrap();
    fs::write(
        site_dir.join("secret.php"),
        "<?php echo 'PHP_SECRET_CANARY_42';",
    )
    .unwrap();
    fs::write(site_dir.join(".env"), "DB_PASSWORD=ENV_SECRET_CANARY_99\n").unwrap();

    let spec = VirtualHostSpec {
        id: "static-site".into(),
        project_id: None,
        server_name: "static-site.test".into(),
        document_root: site_dir.display().to_string(),
        port,
        php_runtime_id: None,
        allow_override: "All".into(),
        enable_directory_listing: false,
        enabled: true,
    };
    upsert_virtual_host(&paths, &db, &apache_info, &spec, None, None).unwrap();

    // Start real Apache and assert static=200, .php=403 (NO plaintext!), .env=403 (NO plaintext!).
    let mgr = ProcessManager::new(SecretRedactor::new());
    start_managed_apache(&mgr, &apache_info, &main_conf, "127.0.0.1", port)
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if let Ok(d) = mgr.diagnostics(APACHE_PROCESS_ID).await
            && d.summary.state == ProcessState::Healthy
        {
            break;
        }
        assert!(Instant::now() < deadline, "Apache failed to become Healthy");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    let ok_static = http_get_host(port, "static-site.test", "/index.html");
    let deny_php = http_get_host(port, "static-site.test", "/secret.php");
    let deny_env = http_get_host(port, "static-site.test", "/.env");
    let _ = mgr.stop(APACHE_PROCESS_ID).await;

    assert!(ok_static.contains("200 OK"), "static: {ok_static}");
    assert!(ok_static.contains("STATIC_OK"), "static: {ok_static}");
    assert!(
        deny_php.contains("403 Forbidden"),
        "php must be 403: {deny_php}"
    );
    assert!(
        !deny_php.contains("PHP_SECRET_CANARY_42"),
        "PHP source leaked!"
    );
    assert!(!deny_php.contains("<?php"), "PHP tag leaked!");
    assert!(
        deny_env.contains("403 Forbidden"),
        ".env must be 403: {deny_env}"
    );
    assert!(!deny_env.contains("ENV_SECRET_CANARY_99"), ".env leaked!");

    // Refuses disabling FastCGI when an enabled PHP vhost exists, and refuses starting Apache
    // when a PHP vhost exists without `fcgid.conf` included in `httpd.conf`.
    let rogue_php_vhost = paths.config_apache_vhosts_dir().join("php-app.conf");
    fs::write(
        &rogue_php_vhost,
        "<VirtualHost *:8080>\r\n    ServerName php-app.test\r\n    SetHandler fcgid-script\r\n    FcgidWrapper \"C:/php/php-cgi.exe\" .php\r\n</VirtualHost>\r\n",
    )
    .unwrap();
    assert_eq!(
        find_enabled_php_vhosts(&paths),
        vec!["php-app.conf".to_string()]
    );
    assert!(matches!(
        apply_managed_apache_config(&paths, &apache_info, &cfg, None),
        Err(ApacheError::FastCgiIncompatible(_))
    ));
    let start_err = start_managed_apache(&mgr, &apache_info, &main_conf, "127.0.0.1", port).await;
    assert!(matches!(
        start_err,
        Err(ApacheError::FastCgiIncompatible(_))
    ));
    let _ = fs::remove_file(&rogue_php_vhost);

    // Refuses creating a PHP-enabled VirtualHost when `fcgid.conf` is missing.
    let php_spec = VirtualHostSpec {
        id: "needs-php".into(),
        php_runtime_id: Some("php-8.4".into()),
        ..spec
    };
    assert!(matches!(
        upsert_virtual_host(&paths, &db, &apache_info, &php_spec, None, None),
        Err(ApacheError::FastCgiIncompatible(_))
    ));
}
