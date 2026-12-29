use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::Duration;

use localdev_composer::{ComposerConfigSettings, ComposerExecutionContext};
use localdev_core::{MetadataDb, SecretRedactor, StoragePaths};
use localdev_laravel::{
    ArtisanAction, CreateLaravelProjectRequest, LaravelError, ProvisionMysqlParams,
    build_artisan_args, create_laravel_project_with_context, plan_create_project_target,
    preview_key_generate_env_diff, preview_project_db_provisioning, project_db_credential_target,
    provision_project_mysql_db, run_artisan_action, suggest_project_db_identifiers,
    validate_project_folder_name,
};
use localdev_mysql::{
    MysqlStartParams, MysqlStopParams, apply_managed_my_ini, initialize_mysql_instance,
    mysql_process_id, probe_mysql_installation, start_managed_mysql, stop_managed_mysql,
};
use localdev_process::{ProcessManager, ProcessState};
use localdev_win::{delete_secret, read_secret};
use tokio_util::sync::CancellationToken;

fn setup_env() -> (tempfile::TempDir, StoragePaths, MetadataDb) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
    (tmp, paths, db)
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

fn find_host_mysql_84() -> Option<PathBuf> {
    let root = Path::new(r"C:\laragon\bin\mysql");
    if root.is_dir()
        && let Ok(entries) = fs::read_dir(root)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.join("bin").join("mysqld.exe").is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.contains("8.4"))
            {
                return Some(p);
            }
        }
    }
    None
}

fn pick_free_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

#[test]
fn folder_name_and_create_target_validation_block_unsafe_paths() {
    let (_tmp, paths, _) = setup_env();
    for good in ["blog", "my-shop_v2", "app1"] {
        assert_eq!(validate_project_folder_name(good).unwrap(), good);
    }
    for bad in [
        "",
        "../escape",
        r"a\b",
        "a/b",
        "CON",
        "nul.txt",
        "bad.",
        "bad ",
        "c:evil",
    ] {
        assert!(
            validate_project_folder_name(bad).is_err(),
            "Expected rejection for '{bad}'"
        );
    }

    // Validate project_id traversal rejection in both validator and .env backup path (HIGH-16).
    for bad_id in ["../escape", r"..\escape", "a/b", "a:b", "CON", "bad.id", ""] {
        assert!(
            localdev_laravel::validate_project_id(bad_id).is_err(),
            "Expected project ID '{bad_id}' to be rejected"
        );
    }
    let app_dir = paths.default_projects_dir().join("env-id-guard");
    fs::create_dir_all(&app_dir).unwrap();
    fs::write(app_dir.join(".env"), "APP_NAME=Safe\n").unwrap();
    let env_edit = localdev_laravel::EnvEdit {
        key: "APP_NAME".into(),
        value: "Changed".into(),
        remove: false,
    };
    let env_prev =
        localdev_laravel::preview_env_updates(&app_dir, std::slice::from_ref(&env_edit)).unwrap();
    assert!(
        localdev_laravel::apply_env_updates(
            &paths,
            r"..\escape",
            &app_dir,
            &env_prev.current_sha256,
            std::slice::from_ref(&env_edit),
            true,
        )
        .is_err(),
        "apply_env_updates must reject path-traversal project_id"
    );

    let ok_req = CreateLaravelProjectRequest {
        id: None,
        name: "My Blog".into(),
        folder_name: "my-blog".into(),
        parent_dir: None,
        laravel_version: Some("^12.0".into()),
        stability: Some("stable".into()),
        php_runtime_id: "php-8.4".into(),
        composer_runtime_id: None,
    };
    let target = plan_create_project_target(&paths, &ok_req).unwrap();
    assert!(target.ends_with(r"projects\my-blog"));

    // Existing non-empty directory refused.
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("keep.txt"), "safe").unwrap();
    assert!(matches!(
        plan_create_project_target(&paths, &ok_req),
        Err(LaravelError::UnsafePath(_))
    ));

    // Protected internal directory refused.
    let bad_parent = CreateLaravelProjectRequest {
        parent_dir: Some(paths.mysql_data_dir().display().to_string()),
        ..ok_req
    };
    assert!(matches!(
        plan_create_project_target(&paths, &bad_parent),
        Err(LaravelError::UnsafePath(_))
    ));
}

#[tokio::test]
async fn create_project_registers_only_after_success_and_validation() {
    let Some(php_exe) = find_host_php_exe() else {
        eprintln!("No host PHP found; skipping local fake-composer creation test.");
        return;
    };
    let (tmp, paths, _) = setup_env();

    // Fake composer.phar PHP script that scaffolds a valid minimal Laravel directory locally
    // (ZERO network / Packagist access!).
    let fake_comp_ok = tmp.path().join("fake_composer_ok.php");
    fs::write(
        &fake_comp_ok,
        r##"<?php
$target = null;
foreach ($argv as $i => $arg) {
    if ($arg === 'laravel/laravel' && isset($argv[$i + 1])) {
        $target = $argv[$i + 1];
        break;
    }
}
if (!$target) { fwrite(STDERR, "missing target\n"); exit(2); }
@mkdir("$target/public", 0777, true);
@mkdir("$target/vendor", 0777, true);
@mkdir("$target/storage/logs", 0777, true);
file_put_contents("$target/composer.json", json_encode([
    'name' => 'local/test',
    'require' => ['php' => '^8.2', 'laravel/framework' => '^12.0'],
]));
file_put_contents("$target/artisan", "#!/usr/bin/env php\n<?php echo 'ok';\n");
file_put_contents("$target/vendor/autoload.php", "<?php\n");
file_put_contents("$target/public/index.php", "<?php\n");
file_put_contents("$target/.env", "APP_KEY=base64:testkey==\n");
echo "scaffolded ok\n";
exit(0);
"##,
    )
    .unwrap();

    let ctx_ok = ComposerExecutionContext {
        php_runtime_id: "host-php-m3".into(),
        php_exe: php_exe.display().to_string(),
        php_ini: None,
        php_version: "8.x".into(),
        composer_id: "fake-comp".into(),
        composer_phar: fake_comp_ok.display().to_string(),
        composer_version: "2.x".into(),
        composer_home: paths.config_composer_dir().display().to_string(),
        composer_cache_dir: paths.cache_composer_dir().display().to_string(),
    };
    let req = CreateLaravelProjectRequest {
        id: Some("proj-created".into()),
        name: "Created App".into(),
        folder_name: "created-app".into(),
        parent_dir: None,
        laravel_version: Some("^12.0".into()),
        stability: Some("stable".into()),
        php_runtime_id: "host-php-m3".into(),
        composer_runtime_id: Some("fake-comp".into()),
    };

    // Note: seed runtime rows so FK constraints pass in SQLite.
    {
        let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
        let now = chrono::Utc::now().to_rfc3339();
        db.upsert_runtime(&localdev_core::RuntimeDbRow {
            id: "host-php-m3".into(),
            kind: "php".into(),
            version: "8.3.0".into(),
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
        db.upsert_runtime(&localdev_core::RuntimeDbRow {
            id: "fake-comp".into(),
            kind: "composer".into(),
            version: "2.10.0".into(),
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

    let created = create_laravel_project_with_context(
        &paths,
        &paths.metadata_db_path(),
        &req,
        &ctx_ok,
        &ComposerConfigSettings::default(),
        Duration::from_secs(20),
        &SecretRedactor::new(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(created.project.id, "proj-created");
    assert!(created.discovery.is_laravel_project);

    // Failing fake composer MUST NOT register project in SQLite.
    let fake_comp_fail = tmp.path().join("fake_composer_fail.php");
    fs::write(&fake_comp_fail, "<?php fwrite(STDERR, 'boom'); exit(1);\n").unwrap();
    let ctx_fail = ComposerExecutionContext {
        composer_phar: fake_comp_fail.display().to_string(),
        ..ctx_ok
    };
    let fail_req = CreateLaravelProjectRequest {
        id: Some("proj-failed".into()),
        folder_name: "failed-app".into(),
        ..req
    };
    assert!(
        create_laravel_project_with_context(
            &paths,
            &paths.metadata_db_path(),
            &fail_req,
            &ctx_fail,
            &ComposerConfigSettings::default(),
            Duration::from_secs(10),
            &SecretRedactor::new(),
            &CancellationToken::new(),
        )
        .await
        .is_err()
    );
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
    assert!(db.get_project("proj-failed").unwrap().is_none());
}

#[tokio::test]
async fn artisan_allowlist_confirmation_gates_redaction_and_real_execution() {
    // Dangerous / arbitrary commands cannot even deserialize!
    for bad_json in [
        r#"{"action":"migrate:fresh"}"#,
        r#"{"action":"tinker","code":"system('calc')"}"#,
        r#"{"action":"custom","cmd":"whoami"}"#,
    ] {
        assert!(
            serde_json::from_str::<ArtisanAction>(bad_json).is_err(),
            "Must reject disallowed Artisan JSON: {bad_json}"
        );
    }

    let art = Path::new(r"C:\LocalDev\projects\demo\artisan");
    assert!(build_artisan_args(None, art, &ArtisanAction::DbSeed { confirmed: false }).is_err());
    assert!(
        build_artisan_args(None, art, &ArtisanAction::KeyGenerate { confirmed: false }).is_err()
    );
    let seed_args =
        build_artisan_args(None, art, &ArtisanAction::DbSeed { confirmed: true }).unwrap();
    assert!(seed_args.contains(&"db:seed".to_string()));
    assert!(seed_args.contains(&"--force".to_string()));

    let Some(php_exe) = find_host_php_exe() else {
        return;
    };
    let (_tmp, paths, _) = setup_env();
    let app_dir = paths.default_projects_dir().join("artisan-demo");
    fs::create_dir_all(app_dir.join("public")).unwrap();
    fs::write(
        app_dir.join("composer.json"),
        r#"{"require":{"laravel/framework":"^12.0"}}"#,
    )
    .unwrap();
    fs::write(
        app_dir.join("artisan"),
        "#!/usr/bin/env php\n<?php echo 'ARTISAN_CMD=' . $argv[1] . ' DB_PASSWORD=CANARY_ART_PW';\n",
    )
    .unwrap();
    fs::write(app_dir.join(".env"), "APP_KEY=base64:OLD_CANARY==\n").unwrap();

    let key_preview = preview_key_generate_env_diff(&app_dir).unwrap();
    assert!(key_preview.has_changes);
    assert!(
        !serde_json::to_string(&key_preview)
            .unwrap()
            .contains("OLD_CANARY")
    );

    let res = run_artisan_action(
        &php_exe,
        None,
        &app_dir,
        Some(paths.data_root()),
        &ArtisanAction::About,
        Duration::from_secs(10),
        &SecretRedactor::new(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert!(res.succeeded);
    assert!(res.stdout_lines[0].contains("ARTISAN_CMD=about"));
    assert!(!res.stdout_lines[0].contains("CANARY_ART_PW"));
}

#[test]
fn db_identifier_suggestions_and_preview_enforce_mysql_84_limits() {
    let (_tmp, paths, _) = setup_env();
    let app_dir = paths.default_projects_dir().join("very-long-app");
    fs::create_dir_all(&app_dir).unwrap();
    fs::write(app_dir.join(".env"), "DB_CONNECTION=sqlite\n").unwrap();

    let (db_name, db_user) =
        suggest_project_db_identifiers("this-is-a-very-long-laravel-project-name-exceeding-limit");
    assert!(db_name.len() <= 64);
    assert!(db_user.len() <= 32);

    // Rejects >32-char username, system DB, and root account.
    assert!(
        preview_project_db_provisioning(
            "p1",
            &app_dir,
            "mysql-1",
            "app_db",
            &"u".repeat(33),
            "127.0.0.1",
            3307
        )
        .is_err()
    );
    assert!(
        preview_project_db_provisioning(
            "p1",
            &app_dir,
            "mysql-1",
            "mysql",
            "app_usr",
            "127.0.0.1",
            3307
        )
        .is_err()
    );
    assert!(
        preview_project_db_provisioning(
            "p1",
            &app_dir,
            "mysql-1",
            "app_db",
            "root",
            "127.0.0.1",
            3307
        )
        .is_err()
    );

    let prev = preview_project_db_provisioning(
        "p1",
        &app_dir,
        "mysql-1",
        "laravel_demo",
        "demo_usr",
        "127.0.0.1",
        3307,
    )
    .unwrap();
    assert!(prev.privileges.contains(r"`laravel\_demo`.*"));
    assert!(prev.privileges.contains("NO global privileges"));
    let env_prev = prev.env_preview.unwrap();
    let json = serde_json::to_string(&env_prev).unwrap();
    assert!(!json.contains("[GENERATED]"));
    assert!(json.contains("[MASKED]"));
}

#[tokio::test]
async fn real_mysql_84_scoped_project_provisioning_and_env_update() {
    let Some(mysql_root) = find_host_mysql_84() else {
        eprintln!("No host MySQL 8.4 found; skipping real provisioning test.");
        return;
    };

    let (_tmp, paths, _) = setup_env();
    let info = probe_mysql_installation(
        &mysql_root,
        false,
        Some("m3-mysql-rt".into()),
        "host-readonly",
    )
    .unwrap();
    let inst_id = "m3-test-mysql";
    let port = pick_free_port();
    let data_dir = paths.mysql_data_dir().join(inst_id);
    let redactor = SecretRedactor::new();
    redactor.register_secret("M3RootPass!99");

    // Seed runtime + mysql_instance rows before calling initialize_mysql_instance.
    {
        let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
        let now = chrono::Utc::now().to_rfc3339();
        db.upsert_runtime(&localdev_core::RuntimeDbRow {
            id: "m3-mysql-rt".into(),
            kind: "mysql".into(),
            version: info.version.raw.clone(),
            source: "managed".into(),
            install_path: mysql_root.display().to_string(),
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
        db.upsert_mysql_instance(&localdev_core::MysqlInstanceDbRow {
            id: inst_id.into(),
            runtime_id: "m3-mysql-rt".into(),
            data_dir: data_dir.display().to_string(),
            port,
            bind_address: "127.0.0.1".into(),
            pipe_name: None,
            credential_ref: None,
            initialized_at: None,
            last_clean_stop_at: None,
            last_pid: None,
            last_pid_start_time: None,
        })
        .unwrap();
    }

    let db_for_init = MetadataDb::open(&paths.metadata_db_path()).unwrap();
    let init_res =
        initialize_mysql_instance(&paths, &db_for_init, &info, inst_id, &redactor).unwrap();
    let root_cred = init_res.credential_ref.clone();
    drop(db_for_init);

    let cfg = localdev_mysql::MysqlConfigSettings {
        bind_address: "127.0.0.1".into(),
        port,
        ..Default::default()
    };
    apply_managed_my_ini(&paths, inst_id, &info, &data_dir, &cfg).unwrap();

    let mgr = ProcessManager::new(SecretRedactor::new());
    start_managed_mysql(
        &mgr,
        &paths,
        MysqlStartParams {
            info: &info,
            instance_id: inst_id,
            data_dir: &data_dir,
            bind_address: "127.0.0.1",
            port,
            graceful_timeout_secs: 60,
        },
    )
    .await
    .unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(d) = mgr.diagnostics(&mysql_process_id(inst_id)).await
            && d.summary.state == ProcessState::Healthy
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "MySQL did not become Healthy"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    // Rotate expired root password cleanly before provisioning.
    localdev_mysql::rotate_expired_root_password(
        &paths.cache_ipc_dir(),
        &info,
        inst_id,
        "127.0.0.1",
        port,
        "M3RootPass!99",
        &redactor,
    )
    .await
    .unwrap();

    // Register minimal project row & `.env`.
    let app_dir = paths.default_projects_dir().join("m3-shop");
    fs::create_dir_all(&app_dir).unwrap();
    fs::write(
        app_dir.join(".env"),
        "APP_NAME=M3Shop\r\nDB_CONNECTION=sqlite\r\n",
    )
    .unwrap();
    let proj_id = format!("m3-proj-{}", uuid::Uuid::new_v4().simple());
    {
        let mut db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
        db.register_project(&localdev_core::ProjectDbRow {
            id: proj_id.clone(),
            name: "M3 Shop".into(),
            root_path: app_dir.display().to_string(),
            canonical_root_key: String::new(),
            project_type: "laravel".into(),
            laravel_version: Some("12.x".into()),
            php_requirement: Some("^8.2".into()),
            php_runtime_id: None,
            composer_runtime_id: None,
            domain: None,
            serve_mode: localdev_core::ProjectServeMode::Apache,
            vhost_id: None,
            mysql_instance_id: None,
            db_name: None,
            db_user: None,
            db_credential_ref: None,
            health_status: localdev_core::ProjectHealthStatus::Unknown,
            last_health_check_at: None,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
        })
        .unwrap();
    }

    let preview = preview_project_db_provisioning(
        &proj_id,
        &app_dir,
        inst_id,
        "laravel_m3shop",
        "m3shop_usr",
        "127.0.0.1",
        port,
    )
    .unwrap();
    let env_sha = preview.env_preview.unwrap().current_sha256;

    let res = provision_project_mysql_db(
        ProvisionMysqlParams {
            paths: &paths,
            db_path: &paths.metadata_db_path(),
            project_id: &proj_id,
            project_root: &app_dir,
            mysql_instance_id: inst_id,
            mysql_bind: "127.0.0.1",
            mysql_port: port,
            mysql_data_dir: &data_dir,
            mysql_root_password_override: Some("M3RootPass!99"),
            db_name: "laravel_m3shop",
            db_user: "m3shop_usr",
            db_host: "127.0.0.1",
            update_env: true,
            expected_env_sha256: Some(&env_sha),
            confirmed: true,
            store_in_credential_manager: true,
        },
        &redactor,
    )
    .await
    .unwrap();

    assert!(res.database_created && res.user_created && res.privileges_granted);
    assert!(res.credential_stored && res.env_updated);
    assert!(Path::new(res.env_backup_path.as_deref().unwrap()).is_file());

    // Confirm generated password is in Credential Manager and NOT in SQLite.
    let proj_cred_key = project_db_credential_target(&proj_id);
    let stored_pw = read_secret(&proj_cred_key).unwrap().expect("cred stored");
    let sqlite_bytes = fs::read(paths.metadata_db_path()).unwrap();
    assert!(!String::from_utf8_lossy(&sqlite_bytes).contains(&stored_pw));

    // Create a sibling database matching the unescaped `_` wildcard pattern (`laravelXm3shop`)
    // and prove the scoped user CANNOT read or write it!
    {
        let root_opts =
            localdev_mysql::build_opts("127.0.0.1", port, "root", "M3RootPass!99", Some(&data_dir));
        let mut root_conn = mysql_async::Conn::new(root_opts).await.unwrap();
        mysql_async::prelude::Queryable::query_drop(
            &mut root_conn,
            "CREATE DATABASE laravelXm3shop CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci",
        )
        .await
        .unwrap();
        mysql_async::prelude::Queryable::query_drop(
            &mut root_conn,
            "CREATE TABLE laravelXm3shop.secrets (id INT PRIMARY KEY, note VARCHAR(64))",
        )
        .await
        .unwrap();
        let _ = root_conn.disconnect().await;
    }

    // Verify scoped user can access its own DB and CANNOT access sibling wildcard DB, mysql.user, or CREATE DATABASE.
    use mysql_async::prelude::*;
    let opts =
        localdev_mysql::build_opts("127.0.0.1", port, "m3shop_usr", &stored_pw, Some(&data_dir))
            .db_name(Some("laravel_m3shop"));
    let mut user_conn = mysql_async::Conn::new(opts).await.unwrap();
    user_conn
        .query_drop("CREATE TABLE items (id INT PRIMARY KEY)")
        .await
        .unwrap();
    let grants: Vec<String> = user_conn.query("SHOW GRANTS").await.unwrap();
    assert!(
        grants.iter().any(|g| g.contains(r"`laravel\_m3shop`.*")),
        "expected escaped literal grant, got: {grants:?}"
    );
    assert!(
        user_conn
            .query_drop("SELECT * FROM laravelXm3shop.secrets")
            .await
            .is_err(),
        "scoped user for laravel_m3shop must NOT access laravelXm3shop!"
    );
    assert!(
        user_conn
            .query_drop("CREATE TABLE laravelXm3shop.evil (id INT PRIMARY KEY)")
            .await
            .is_err(),
        "scoped user for laravel_m3shop must NOT create tables in laravelXm3shop!"
    );
    assert!(
        user_conn
            .query_drop("SELECT user FROM mysql.user")
            .await
            .is_err()
    );
    assert!(
        user_conn
            .query_drop("CREATE DATABASE forbidden_db")
            .await
            .is_err()
    );
    let _ = user_conn.disconnect().await;

    // Clean up test credentials and gracefully stop MySQL (never force-kill!).
    let _ = delete_secret(&proj_cred_key);
    let _ = delete_secret(&root_cred);
    stop_managed_mysql(
        &mgr,
        &paths,
        &redactor,
        MysqlStopParams {
            info: &info,
            instance_id: inst_id,
            bind_address: "127.0.0.1",
            port,
            graceful_timeout: Duration::from_secs(60),
            explicit_password: Some("M3RootPass!99"),
        },
    )
    .await
    .unwrap();
}
