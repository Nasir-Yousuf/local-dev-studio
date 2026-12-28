use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use localdev_apache::{
    APACHE_PROCESS_ID, ApacheConfigSettings, VirtualHostSpec, apply_managed_apache_config,
    ensure_default_web_assets, managed_httpd_conf_path, probe_apache_installation,
    start_managed_apache, upsert_virtual_host,
};
use localdev_composer::{ComposerConfigSettings, ComposerExecutionContext};
use localdev_core::{MetadataDb, RuntimeDbRow, SecretRedactor, StoragePaths};
use localdev_domains::{
    HostsEntry, build_hosts_diff_preview, compute_bytes_sha256, system_hosts_path,
};
use localdev_laravel::{
    ArtisanAction, CreateLaravelProjectRequest, EnvEdit, apply_env_updates,
    create_laravel_project_with_context, evaluate_project_compatibility, preview_env_updates,
    read_env_view, read_laravel_log_tail, run_artisan_action,
};
use localdev_process::{ProcessManager, ProcessState};
use localdev_studio_lib::projects_ipc::{
    ProjectUnregisterRequest, check_project_health_impl, project_detail_impl,
    unregister_project_impl,
};
use tokio_util::sync::CancellationToken;

const CANARY_ENV_SECRET: &str = "CANARY_M6_ENV_SECRET_9911";
const CANARY_APP_KEY: &str = "base64:CANARY_M6_APPKEY_7722==";

fn setup_env() -> (tempfile::TempDir, StoragePaths) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    (tmp, paths)
}

fn pick_free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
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

fn find_host_php_exe() -> Option<PathBuf> {
    [
        r"C:\laragon\bin\php\php-8.3.37-Win32-vs16-x64\php.exe",
        r"C:\xampp\php\php.exe",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
}

fn find_host_apache_root() -> Option<PathBuf> {
    let laragon = Path::new(r"C:\laragon\bin\apache");
    if laragon.is_dir()
        && let Ok(entries) = fs::read_dir(laragon)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.join("bin").join("httpd.exe").is_file() {
                return Some(p);
            }
        }
    }
    let xampp = PathBuf::from(r"C:\xampp\apache");
    xampp
        .join("bin")
        .join("httpd.exe")
        .is_file()
        .then_some(xampp)
}

#[tokio::test]
async fn phase5_end_to_end_lifecycle_security_and_canary_scan() {
    let Some(php_exe) = find_host_php_exe() else {
        eprintln!("No host PHP found; skipping Phase 5 E2E test.");
        return;
    };
    let Some(apache_root) = find_host_apache_root() else {
        eprintln!("No host Apache found; skipping Phase 5 E2E test.");
        return;
    };

    let path_before = std::env::var("PATH").unwrap_or_default();
    let hosts_before = system_hosts_path()
        .ok()
        .and_then(|p| fs::read(p).ok())
        .map(|b| compute_bytes_sha256(&b));

    let (tmp, paths) = setup_env();
    let db_path = paths.metadata_db_path();
    let redactor = SecretRedactor::new();
    redactor.register_secret(CANARY_ENV_SECRET);
    redactor.register_secret(CANARY_APP_KEY);

    // Seed runtime records so SQLite foreign keys are satisfied.
    {
        let db = MetadataDb::open(&db_path).unwrap();
        let now = chrono::Utc::now().to_rfc3339();
        db.upsert_runtime(&RuntimeDbRow {
            id: "m6-php".into(),
            kind: "php".into(),
            version: "8.3.37".into(),
            source: "managed".into(),
            install_path: php_exe.parent().unwrap().display().to_string(),
            sha256: None,
            verified_at: None,
            is_default: false,
            created_at: now.clone(),
            metadata_json: None,
            install_status: "installed".into(),
            verification_status: "verified".into(),
            arch: "x64".into(),
        })
        .unwrap();
        db.upsert_runtime(&RuntimeDbRow {
            id: "m6-comp".into(),
            kind: "composer".into(),
            version: "2.10.3".into(),
            source: "managed".into(),
            install_path: tmp.path().display().to_string(),
            sha256: None,
            verified_at: None,
            is_default: false,
            created_at: now,
            metadata_json: None,
            install_status: "installed".into(),
            verification_status: "verified".into(),
            arch: "x64".into(),
        })
        .unwrap();
    }

    // 1. Local fake-composer scaffold (ZERO Packagist network traffic!).
    let fake_comp = tmp.path().join("m6_fake_composer.php");
    fs::write(
        &fake_comp,
        r##"<?php
$target = null;
foreach ($argv as $i => $arg) {
    if ($arg === 'laravel/laravel' && isset($argv[$i + 1])) { $target = $argv[$i + 1]; break; }
}
if (!$target) { exit(2); }
@mkdir("$target/public", 0777, true);
@mkdir("$target/vendor", 0777, true);
@mkdir("$target/storage/logs", 0777, true);
file_put_contents("$target/composer.json", json_encode([
    'name' => 'acme/m6-e2e',
    'require' => ['php' => '^8.2', 'laravel/framework' => '^12.0'],
]));
file_put_contents("$target/artisan", "#!/usr/bin/env php\n<?php echo 'E2E_ARTISAN=' . (\$argv[1] ?? '') . ' DB_PASSWORD=CANARY_M6_ENV_SECRET_9911';\n");
file_put_contents("$target/vendor/autoload.php", "<?php\n");
file_put_contents("$target/public/index.html", "M6_LARAVEL_STATIC_OK");
file_put_contents("$target/public/index.php", "<?php echo 'M6_PHP_SOURCE_CANARY';");
file_put_contents("$target/.env", "APP_NAME=M6App\r\nAPP_KEY=\r\nDB_PASSWORD=old\r\n");
file_put_contents("$target/storage/logs/laravel.log", "[2026-12-29] local.ERROR: DB_PASSWORD=CANARY_M6_ENV_SECRET_9911 boom\n");
echo "ok\n";
"##,
    )
    .unwrap();

    let ctx = ComposerExecutionContext {
        php_runtime_id: "m6-php".into(),
        php_exe: php_exe.display().to_string(),
        php_ini: None,
        php_version: "8.3.37".into(),
        composer_id: "m6-comp".into(),
        composer_phar: fake_comp.display().to_string(),
        composer_version: "2.10.3".into(),
        composer_home: paths.config_composer_dir().display().to_string(),
        composer_cache_dir: paths.cache_composer_dir().display().to_string(),
    };
    let req = CreateLaravelProjectRequest {
        id: Some("proj-m6".into()),
        name: "M6 E2E App".into(),
        folder_name: "m6-e2e".into(),
        parent_dir: None,
        laravel_version: Some("^12.0".into()),
        stability: Some("stable".into()),
        php_runtime_id: "m6-php".into(),
        composer_runtime_id: Some("m6-comp".into()),
    };
    let created = create_laravel_project_with_context(
        &paths,
        &db_path,
        &req,
        &ctx,
        &ComposerConfigSettings::default(),
        Duration::from_secs(20),
        &redactor,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let app_dir = PathBuf::from(&created.project.root_path);

    // 2. Compatibility check (reusing localdev-laravel).
    let compat =
        evaluate_project_compatibility(&created.discovery, None, Some("2.10.3"), None, None, None);
    assert!(!compat.checks.is_empty());

    // 3. Safe `.env` preview & apply with canary secrets + backup verification.
    let edits = vec![
        EnvEdit {
            key: "APP_KEY".into(),
            value: CANARY_APP_KEY.into(),
            remove: false,
        },
        EnvEdit {
            key: "DB_PASSWORD".into(),
            value: CANARY_ENV_SECRET.into(),
            remove: false,
        },
    ];
    let env_prev = preview_env_updates(&app_dir, &edits).unwrap();
    let env_prev_json = serde_json::to_string(&env_prev).unwrap();
    assert!(!env_prev_json.contains(CANARY_ENV_SECRET));
    assert!(!env_prev_json.contains(CANARY_APP_KEY));
    let env_applied = apply_env_updates(
        &paths,
        "proj-m6",
        &app_dir,
        &env_prev.current_sha256,
        &edits,
        true,
    )
    .unwrap();
    assert!(Path::new(env_applied.backup_path.as_deref().unwrap()).is_file());
    let env_view = read_env_view(&app_dir, &[]).unwrap();
    let env_view_json = serde_json::to_string(&env_view).unwrap();
    assert!(!env_view_json.contains(CANARY_ENV_SECRET));
    assert!(!env_view_json.contains(CANARY_APP_KEY));

    // 4. Configure real Apache VirtualHost (static fail-closed) on ephemeral port + HTTP verify.
    let apache_info = probe_apache_installation(
        &apache_root,
        false,
        Some("m6-apache".into()),
        "host-readonly",
    )
    .unwrap();
    let doc_default = ensure_default_web_assets(&paths).unwrap();
    let port = pick_free_port();
    let mut ap_cfg = ApacheConfigSettings::default_for_root(doc_default.display().to_string());
    ap_cfg.port = port;
    ap_cfg.fastcgi_enabled = false;
    apply_managed_apache_config(&paths, &apache_info, &ap_cfg, None).unwrap();

    {
        let db = MetadataDb::open(&db_path).unwrap();
        upsert_virtual_host(
            &paths,
            &db,
            &apache_info,
            &VirtualHostSpec {
                id: "proj-proj-m6".into(),
                project_id: Some("proj-m6".into()),
                server_name: "m6-e2e.test".into(),
                document_root: app_dir.join("public").display().to_string(),
                port,
                php_runtime_id: None,
                allow_override: "All".into(),
                enable_directory_listing: false,
                enabled: true,
            },
            None,
            None,
        )
        .unwrap();
    }

    // Preview hosts diff purely against in-memory bytes (NEVER edits real hosts!).
    let hosts_preview = build_hosts_diff_preview(
        b"127.0.0.1 localhost\r\n",
        &[HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "m6-e2e.test".into(),
        }],
    )
    .unwrap();
    assert!(hosts_preview.can_apply);

    // Start Apache, verify static 200 OK, PHP source 403 Forbidden, .env 403 Forbidden, graceful stop.
    let mgr = ProcessManager::new(redactor.clone());
    start_managed_apache(
        &mgr,
        &apache_info,
        &managed_httpd_conf_path(&paths),
        "127.0.0.1",
        port,
    )
    .await
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if let Ok(d) = mgr.diagnostics(APACHE_PROCESS_ID).await
            && d.summary.state == ProcessState::Healthy
        {
            break;
        }
        assert!(Instant::now() < deadline, "Apache failed to reach Healthy");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let static_resp = http_get_host(port, "m6-e2e.test", "/index.html");
    let php_resp = http_get_host(port, "m6-e2e.test", "/index.php");
    let env_resp = http_get_host(port, "m6-e2e.test", "/.env");
    mgr.stop(APACHE_PROCESS_ID).await.unwrap();

    assert!(static_resp.contains("M6_LARAVEL_STATIC_OK"));
    assert!(php_resp.contains("403 Forbidden") && !php_resp.contains("M6_PHP_SOURCE_CANARY"));
    assert!(env_resp.contains("403 Forbidden") && !env_resp.contains(CANARY_ENV_SECRET));

    // 5. Run curated Artisan action + redacted log tail.
    let art_res = run_artisan_action(
        &php_exe,
        None,
        &app_dir,
        Some(paths.data_root()),
        &ArtisanAction::About,
        Duration::from_secs(10),
        &redactor,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert!(
        art_res.succeeded,
        "artisan failed: exit={:?} stdout={:?} stderr={:?}",
        art_res.exit_code, art_res.stdout_lines, art_res.stderr_lines
    );
    assert!(!art_res.stdout_lines.join("\n").contains(CANARY_ENV_SECRET));
    assert!(!art_res.stderr_lines.join("\n").contains(CANARY_ENV_SECRET));

    let log_res = read_laravel_log_tail(&app_dir, "laravel.log", 20, 0, &redactor).unwrap();
    assert!(!log_res.lines.join("\n").contains(CANARY_ENV_SECRET));

    // 6. Simulate app restart by reopening SQLite DB & verifying metadata + health + detail JSON.
    let reopened = MetadataDb::open(&db_path).unwrap();
    let hc =
        check_project_health_impl(&paths, &reopened, "proj-m6", Some(&apache_info), port).unwrap();
    let detail =
        project_detail_impl(&paths, &reopened, "proj-m6", Some(&apache_info), port, None).unwrap();
    assert!(
        !serde_json::to_string(&hc)
            .unwrap()
            .contains(CANARY_ENV_SECRET)
    );
    assert!(
        !serde_json::to_string(&detail)
            .unwrap()
            .contains(CANARY_APP_KEY)
    );
    assert!(
        !serde_json::to_string(&detail)
            .unwrap()
            .contains(CANARY_ENV_SECRET)
    );
    drop(reopened);

    // 7. Canary scan over SQLite DB bytes (must NEVER contain plaintext secrets).
    let sqlite_text = String::from_utf8_lossy(&fs::read(&db_path).unwrap()).into_owned();
    assert!(!sqlite_text.contains(CANARY_ENV_SECRET));
    assert!(!sqlite_text.contains(CANARY_APP_KEY));

    // 8. Safe unregister leaves project files intact.
    let mut db_unreg = MetadataDb::open(&db_path).unwrap();
    unregister_project_impl(
        &paths,
        &mut db_unreg,
        Some(&apache_info),
        ProjectUnregisterRequest {
            project_id: "proj-m6".into(),
            remove_vhost: true,
            remove_credential: false,
        },
    )
    .unwrap();
    assert!(app_dir.join("artisan").is_file());
    assert!(db_unreg.list_projects().unwrap().is_empty());

    // 9. Confirm host PATH and real Windows hosts file are completely unchanged.
    assert_eq!(std::env::var("PATH").unwrap_or_default(), path_before);
    if let Some(before) = hosts_before {
        let after = system_hosts_path()
            .ok()
            .and_then(|p| fs::read(p).ok())
            .map(|b| compute_bytes_sha256(&b))
            .unwrap();
        assert_eq!(before, after, "Real Windows hosts file was modified!");
    }
}
