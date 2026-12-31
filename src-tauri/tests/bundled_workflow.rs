use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use localdev_core::{MetadataDb, SecretRedactor, StoragePaths};
use localdev_laravel::configure_project_sqlite;
use localdev_php::{
    discover_managed_php_installations, ensure_managed_ini_from_template,
    inspect_managed_ca_bundle, wire_ca_bundle_into_php_ini,
};
use localdev_process::{
    HealthCheckConfig, OutputCaptureConfig, ProcessManager, ProcessSpec, RestartPolicy,
    ShutdownStrategy,
};
use localdev_studio_lib::bundled::{
    ensure_default_laravel_extensions, provision_bundled_runtimes_from_dir,
};
use localdev_studio_lib::dev_server::find_free_loopback_port;

fn bundled_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("bundled-runtimes")
}

fn wire_ca_cb(paths: &StoragePaths, db: &MetadataDb, runtime_id: &str) -> bool {
    let bundle = inspect_managed_ca_bundle(paths);
    if !bundle.exists {
        return false;
    }
    let Ok(phps) = discover_managed_php_installations(paths, db) else {
        return false;
    };
    let Some(php) = phps
        .into_iter()
        .find(|p| p.runtime_id.as_deref() == Some(runtime_id))
    else {
        return false;
    };
    let Some(install_dir) = Path::new(&php.executable_path).parent() else {
        return false;
    };
    let Ok(ini_path) = ensure_managed_ini_from_template(paths, runtime_id, install_dir) else {
        return false;
    };
    wire_ca_bundle_into_php_ini(
        paths,
        runtime_id,
        Path::new(&php.executable_path),
        &ini_path,
        Path::new(&bundle.path),
    )
    .is_ok()
}

#[tokio::test]
async fn real_bundled_php_composer_ca_sqlite_and_loopback_http_workflow() {
    let bundle = bundled_dir();
    if !bundle.join("bundle-manifest.json").is_file() {
        eprintln!(
            "Skipping real bundled workflow test: {} not staged.",
            bundle.display()
        );
        return;
    }

    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
    paths.ensure_layout().unwrap();
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();

    // 1. Auto-provision real bundled CA bundle, PHP 8.4.29 NTS x64, Composer 2.11.4, and
    //    phpMyAdmin 5.2.3 (when staged). We build a filtered temp bundle excluding `mysql` for the
    //    auto-init call so tests never overwrite a developer's real Windows Credential Manager entry
    //    (`LocalDevStudio/mysql/default/root`), then verify the staged MySQL archive separately below.
    let raw_manifest = std::fs::read_to_string(bundle.join("bundle-manifest.json")).unwrap();
    let parsed_manifest: serde_json::Value =
        serde_json::from_str(raw_manifest.trim_start_matches('\u{feff}')).unwrap();
    let all_items = parsed_manifest["items"].as_array().unwrap();
    let non_mysql_items: Vec<serde_json::Value> = all_items
        .iter()
        .filter(|it| it["kind"].as_str() != Some("mysql"))
        .cloned()
        .collect();
    let expected_non_mysql = non_mysql_items.len();
    let mysql_item = all_items
        .iter()
        .find(|it| it["kind"].as_str() == Some("mysql"))
        .cloned();

    let safe_bundle = tmp.path().join("safe-bundle");
    std::fs::create_dir_all(&safe_bundle).unwrap();
    for it in &non_mysql_items {
        let fname = it["filename"].as_str().unwrap();
        let src = bundle.join(fname);
        if src.is_file() {
            std::fs::hard_link(&src, safe_bundle.join(fname))
                .or_else(|_| std::fs::copy(&src, safe_bundle.join(fname)).map(|_| ()))
                .unwrap();
        }
    }
    std::fs::write(
        safe_bundle.join("bundle-manifest.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "schema": 1,
            "items": non_mysql_items,
        }))
        .unwrap(),
    )
    .unwrap();

    let rep1 = provision_bundled_runtimes_from_dir(&safe_bundle, &paths, &db, wire_ca_cb);
    assert!(rep1.manifest_found, "manifest must be found");
    assert!(rep1.errors.is_empty(), "errors={:?}", rep1.errors);
    assert_eq!(
        rep1.provisioned.len(),
        expected_non_mysql,
        "provisioned={:?}",
        rep1.provisioned
    );

    // 2. Second run must be strictly idempotent (skip all items, zero errors, never overwrite).
    let rep2 = provision_bundled_runtimes_from_dir(&safe_bundle, &paths, &db, wire_ca_cb);
    assert!(rep2.errors.is_empty(), "errors={:?}", rep2.errors);
    assert!(
        rep2.provisioned.is_empty(),
        "provisioned={:?}",
        rep2.provisioned
    );
    assert_eq!(
        rep2.skipped.len(),
        expected_non_mysql,
        "skipped={:?}",
        rep2.skipped
    );

    // 2b. Verify phpMyAdmin (if staged) unpacked cleanly with loopback-only cookie-auth config.
    if non_mysql_items
        .iter()
        .any(|it| it["kind"].as_str() == Some("phpmyadmin"))
    {
        let pma_dir = localdev_studio_lib::phpmyadmin::find_phpmyadmin_web_dir(&paths)
            .expect("phpMyAdmin web dir must exist");
        let cfg = std::fs::read_to_string(pma_dir.join("config.inc.php"))
            .expect("phpMyAdmin config.inc.php must exist");
        assert!(cfg.contains("'cookie'"));
        assert!(cfg.contains("'127.0.0.1'"));
    }

    // 2c. Verify staged MySQL 8.4 LTS ZIP (if present) extracts cleanly through
    //     ExtractionLimits::for_mysql() + single-wrapper unwrapping and probes as real MySQL LTS.
    if let Some(m) = mysql_item {
        let fname = m["filename"].as_str().unwrap();
        let archive = bundle.join(fname);
        if archive.is_file() {
            let req = localdev_runtime::ImportRuntimeRequest {
                id: m["id"].as_str().unwrap().to_string(),
                kind: localdev_runtime::RuntimeKind::Mysql,
                version: m["version"].as_str().unwrap().to_string(),
                arch: localdev_runtime::RuntimeArch::X64,
                archive_path: archive.display().to_string(),
                signature_path: None,
                checksum_algorithm: localdev_runtime::ChecksumAlgorithm::Sha256,
                expected_checksum: Some(m["sha256"].as_str().unwrap().to_string()),
                allow_unverified: false,
                required_relative_files: vec![],
                notes: None,
                source: localdev_runtime::DistributionSource::OfficialGuide,
            };
            let meta = localdev_runtime::import_runtime_archive(
                &paths,
                &db,
                &req,
                &localdev_runtime::ExtractionLimits::for_mysql(),
                &tokio_util::sync::CancellationToken::new(),
            )
            .expect("real MySQL 8.4 LTS archive must extract and verify cleanly");
            assert!(
                Path::new(&meta.install_dir)
                    .join("bin")
                    .join("mysqld.exe")
                    .is_file(),
                "unwrapped bin/mysqld.exe must exist under {}",
                meta.install_dir
            );
            let probed = localdev_mysql::discover_managed_mysql_installations(&paths, &db)
                .expect("discover managed MySQL");
            assert_eq!(probed.len(), 1);
            assert!(probed[0].info.version.is_lts);
            assert!(probed[0].validation.is_valid, "{:?}", probed[0].validation);
        }
    }

    let settings = db.get_settings().unwrap();
    let php_id = settings
        .default_php_runtime_id
        .expect("default php must be set");
    let comp_id = settings
        .default_composer_runtime_id
        .expect("default composer must be set");
    let _ = ensure_default_laravel_extensions(&paths, &db, &php_id);

    // 3. Verify real PHP extensions are loaded.
    let phps = discover_managed_php_installations(&paths, &db).unwrap();
    let php = phps
        .into_iter()
        .find(|p| p.runtime_id.as_deref() == Some(php_id.as_str()))
        .expect("provisioned php discoverable");
    let ini = php
        .managed_ini
        .as_deref()
        .expect("managed php.ini must exist");
    let mods_out = Command::new(&php.executable_path)
        .args(["-c", ini, "-m"])
        .output()
        .expect("run php -m");
    assert!(mods_out.status.success(), "php -m failed");
    let mods = String::from_utf8_lossy(&mods_out.stdout).to_ascii_lowercase();
    for ext in [
        "pdo_sqlite",
        "sqlite3",
        "openssl",
        "mbstring",
        "curl",
        "fileinfo",
    ] {
        assert!(
            mods.contains(ext),
            "missing loaded extension '{ext}' in:\n{mods}"
        );
    }

    // 4. Verify real Composer 2.11.4 executes under the managed PHP & CA bundle.
    let comp_phar = paths
        .runtime_composer_dir()
        .join(&comp_id)
        .join("composer.phar");
    assert!(
        comp_phar.is_file(),
        "composer.phar missing at {}",
        comp_phar.display()
    );
    let comp_out = Command::new(&php.executable_path)
        .args(["-c", ini, &comp_phar.display().to_string(), "--version"])
        .output()
        .expect("run composer --version");
    assert!(comp_out.status.success(), "composer --version failed");
    let comp_ver = String::from_utf8_lossy(&comp_out.stdout);
    assert!(
        comp_ver.contains("2.11.4"),
        "expected Composer 2.11.4, got: {comp_ver}"
    );

    // 5. Verify SQLite project config & real PDO('sqlite:...') connectivity via managed PHP.
    let proj = paths.default_projects_dir().join("smoke-app");
    std::fs::create_dir_all(proj.join("public")).unwrap();
    std::fs::write(
        proj.join(".env"),
        "APP_NAME=SmokeApp\nAPP_KEY=base64:test\nDB_CONNECTION=mysql\n",
    )
    .unwrap();
    let sqlite_res = configure_project_sqlite(&paths, "smoke-app-1", &proj).unwrap();
    assert!(sqlite_res.created_file);
    assert!(sqlite_res.env_updated);
    assert!(sqlite_res.env_backup_path.is_some());

    let db_path_escaped = sqlite_res.db_path.replace('\\', "/");
    let php_sql = format!(
        "$pdo = new PDO('sqlite:{db_path_escaped}'); $pdo->exec('CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT)'); $pdo->exec(\"INSERT INTO t (name) VALUES ('ok')\"); echo $pdo->query('SELECT name FROM t')->fetchColumn();"
    );
    let sql_out = Command::new(&php.executable_path)
        .args(["-c", ini, "-r", &php_sql])
        .output()
        .expect("run php sqlite test");
    assert!(
        sql_out.status.success(),
        "php sqlite failed: {}",
        String::from_utf8_lossy(&sql_out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&sql_out.stdout).trim(), "ok");

    // 6. Verify real supervised loopback HTTP server starts, serves HTTP 200, and stops cleanly.
    std::fs::write(
        proj.join("public").join("index.php"),
        "<?php echo 'HELLO_LOCALDEV';",
    )
    .unwrap();
    let port = find_free_loopback_port(&[]).unwrap();
    let mgr = ProcessManager::new(SecretRedactor::new());
    let spec = ProcessSpec {
        id: "test-smoke-http".into(),
        display_name: "Smoke PHP Server".into(),
        executable: PathBuf::from(&php.executable_path),
        args: vec![
            "-c".into(),
            ini.to_string(),
            "-S".into(),
            format!("127.0.0.1:{port}"),
            "-t".into(),
            proj.join("public").display().to_string(),
        ],
        working_dir: Some(proj.clone()),
        env: Default::default(),
        expected_port: Some(port),
        startup_timeout_ms: 10_000,
        shutdown_timeout_ms: 5_000,
        restart_policy: RestartPolicy::default(),
        shutdown_strategy: ShutdownStrategy::StandardClose,
        kill_on_job_close: true,
        allow_force_kill_on_timeout: true,
        output: OutputCaptureConfig::default(),
    };
    mgr.register(spec, Some(HealthCheckConfig::tcp_port("127.0.0.1", port)))
        .await
        .expect("register loopback php server");
    let started = mgr
        .start("test-smoke-http")
        .await
        .expect("start loopback php server");
    assert!(started.identity.is_some());

    // Fetch real HTTP response over loopback TCP.
    let body = {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .write_all(
                format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        resp
    };
    assert!(body.contains("200 OK"), "expected 200 OK, got:\n{body}");
    assert!(
        body.contains("HELLO_LOCALDEV"),
        "expected body marker, got:\n{body}"
    );

    let stopped = mgr
        .stop("test-smoke-http")
        .await
        .expect("stop loopback php server");
    assert_eq!(stopped.state, localdev_process::ProcessState::Stopped);
}
