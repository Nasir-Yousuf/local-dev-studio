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

    // 1. Auto-provision real bundled CA bundle, PHP 8.4.29 NTS x64, and Composer 2.11.4.
    let rep1 = provision_bundled_runtimes_from_dir(&bundle, &paths, &db, wire_ca_cb);
    assert!(rep1.manifest_found, "manifest must be found");
    assert!(rep1.errors.is_empty(), "errors={:?}", rep1.errors);
    assert_eq!(
        rep1.provisioned.len(),
        3,
        "provisioned={:?}",
        rep1.provisioned
    );

    // 2. Second run must be strictly idempotent (skip all 3, zero errors, never overwrite).
    let rep2 = provision_bundled_runtimes_from_dir(&bundle, &paths, &db, wire_ca_cb);
    assert!(rep2.errors.is_empty(), "errors={:?}", rep2.errors);
    assert!(
        rep2.provisioned.is_empty(),
        "provisioned={:?}",
        rep2.provisioned
    );
    assert_eq!(rep2.skipped.len(), 3, "skipped={:?}", rep2.skipped);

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
