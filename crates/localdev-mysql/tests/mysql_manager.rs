use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use localdev_core::{MetadataDb, RuntimeDbRow, SecretRedactor, StoragePaths};
use localdev_mysql::{
    DatabaseEngine, INIT_MARKER_FILENAME, MysqlBackupParams, MysqlConfigSettings, MysqlError,
    MysqlRestoreParams, MysqlStartParams, MysqlState, MysqlStopParams, apply_managed_my_ini,
    build_client_cnf_content, build_mysql_process_spec, connect_instance, create_database,
    create_mysql_backup, create_mysql_instance, create_user, delete_user,
    detect_external_mysql_installations, drop_database, generate_strong_password,
    grant_database_privileges, initialize_mysql_instance, is_init_interrupted,
    is_instance_initialized, list_databases, list_mysql_backups, list_tables, list_users,
    map_process_state, mysql_process_id, parse_mysql_version, parse_temporary_root_password,
    probe_mysql_installation, read_mysql_error_log_tail, render_minimal_init_ini,
    restore_mysql_backup, root_credential_target, rotate_expired_root_password,
    set_default_mysql_runtime, start_managed_mysql, stop_managed_mysql,
    update_my_ini_key_preserving, validate_config_with_mysqld, validate_mysql_host,
    validate_mysql_installation, validate_new_datadir_empty, validate_sql_identifier,
    verify_dump_completion_marker, verify_instance_identity,
};
use localdev_process::{ProcessManager, ProcessState};
use localdev_win::delete_secret;
use mysql_async::prelude::*;
use tokio_util::sync::CancellationToken;

fn setup_env() -> (tempfile::TempDir, StoragePaths, MetadataDb) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
    (tmp, paths, db)
}

fn pick_free_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

fn find_host_laragon_mysql_84() -> Option<PathBuf> {
    let base = PathBuf::from(r"C:\laragon\bin\mysql\mysql-8.4.3-winx64");
    base.join("bin")
        .join("mysqld.exe")
        .is_file()
        .then_some(base)
}

#[test]
fn parse_mysql_version_distinguishes_mysql_from_mariadb() {
    let (eng_my, ver_my) = parse_mysql_version(
        r"C:\laragon\bin\mysql\mysql-8.4.3-winx64\bin\mysqld.exe  Ver 8.4.3 for Win64 on x86_64 (MySQL Community Server - GPL)",
    )
    .unwrap();
    assert_eq!(eng_my, DatabaseEngine::MySql);
    assert_eq!(ver_my.raw, "8.4.3");
    assert_eq!(ver_my.series, "8.4");
    assert!(ver_my.is_lts);

    let (eng_ma, ver_ma) = parse_mysql_version(
        r"C:\xampp\mysql\bin\mysqld.exe  Ver 10.4.32-MariaDB for Win64 on AMD64 (mariadb.org binary distribution)",
    )
    .unwrap();
    assert_eq!(eng_ma, DatabaseEngine::MariaDbUnsupported);
    assert_eq!(ver_ma.raw, "10.4.32");
    assert!(!ver_ma.is_lts);

    assert!(parse_mysql_version("PostgreSQL 16.2").is_none());
}

#[test]
fn validate_sql_identifier_and_host_block_injection() {
    assert_eq!(
        validate_sql_identifier("laravel_app_1", "database").unwrap(),
        "laravel_app_1"
    );
    for bad in [
        "",
        "db; DROP TABLE users",
        "db`name",
        "my-db",
        "db name",
        "a\0b",
    ] {
        assert!(
            validate_sql_identifier(bad, "database").is_err(),
            "Expected rejection for '{bad}'"
        );
    }

    assert_eq!(validate_mysql_host("127.0.0.1").unwrap(), "127.0.0.1");
    assert_eq!(validate_mysql_host("localhost").unwrap(), "localhost");
    assert!(validate_mysql_host("%").is_err());
    assert!(validate_mysql_host("0.0.0.0").is_err());
}

#[test]
fn minimal_init_ini_contains_only_directory_settings() {
    let ini = render_minimal_init_ini(
        Path::new(r"C:\MySQL"),
        Path::new(r"C:\LocalDev\data\mysql\main"),
        Path::new(r"C:\LocalDev\cache\mysql\main\tmp"),
    )
    .unwrap();
    assert!(ini.contains("[mysqld]"));
    assert!(ini.contains("basedir=\"C:/MySQL\""));
    assert!(ini.contains("datadir=\"C:/LocalDev/data/mysql/main\""));
    assert!(ini.contains("tmpdir=\"C:/LocalDev/cache/mysql/main/tmp\""));
    assert!(!ini.contains("innodb_buffer_pool_size"));
    assert!(!ini.contains("port="));
    assert!(!ini.contains("sql_mode"));
}

#[test]
fn update_my_ini_key_preserving_keeps_comments_sections_and_crlf() {
    let orig = "# Top comment\r\n[mysqld]\r\nport=3306\r\n; keep comment\r\nmax_connections=100\r\n[client]\r\nport=3306\r\n";
    let updated = update_my_ini_key_preserving(orig, "mysqld", "port", "3307").unwrap();
    assert!(updated.contains("# Top comment\r\n"));
    assert!(updated.contains("; keep comment\r\n"));
    assert!(updated.contains("[mysqld]\r\nport=3307\r\n"));
    assert!(updated.contains("[client]\r\nport=3306\r\n"));
    assert!(update_my_ini_key_preserving(orig, "mysqld", "port", "3307\nfoo=bar").is_err());
}

#[test]
fn datadir_initialization_guards_block_non_empty_interrupted_and_outside_paths() {
    let (_tmp, paths, _) = setup_env();
    let valid_dir = paths.mysql_data_dir().join("inst1");
    validate_new_datadir_empty(&paths, "inst1", &valid_dir).unwrap();

    // Outside instance path refused.
    assert!(matches!(
        validate_new_datadir_empty(&paths, "inst1", paths.data_root()),
        Err(MysqlError::UnsafeDataDir(_))
    ));
    assert!(matches!(
        validate_new_datadir_empty(&paths, "inst1", Path::new(r"C:\laragon\data")),
        Err(MysqlError::UnsafeDataDir(_))
    ));

    // Non-empty directory refused.
    fs::create_dir_all(&valid_dir).unwrap();
    fs::write(valid_dir.join("stray.txt"), b"x").unwrap();
    assert!(matches!(
        validate_new_datadir_empty(&paths, "inst1", &valid_dir),
        Err(MysqlError::DataDirNotEmpty(_))
    ));
    fs::remove_file(valid_dir.join("stray.txt")).unwrap();

    // Interrupted marker refused (never auto-reinitializes!).
    fs::write(valid_dir.join(INIT_MARKER_FILENAME), b"in-progress").unwrap();
    assert!(is_init_interrupted(&valid_dir));
    assert!(matches!(
        validate_new_datadir_empty(&paths, "inst1", &valid_dir),
        Err(MysqlError::InterruptedInitialization(_))
    ));
}

#[test]
fn process_spec_disables_kill_on_job_close_and_force_kill() {
    let Some(base) = find_host_laragon_mysql_84() else {
        return;
    };
    let info = probe_mysql_installation(&base, false, None, "test").unwrap();
    let (spec, _hc) = build_mysql_process_spec(
        &info,
        "main",
        Path::new(r"C:\LocalDev\config\mysql\main\my.ini"),
        "127.0.0.1",
        13306,
        60,
    );
    assert!(
        !spec.kill_on_job_close,
        "MySQL MUST NOT set KILL_ON_JOB_CLOSE!"
    );
    assert!(
        !spec.allow_force_kill_on_timeout,
        "MySQL MUST NOT force-kill on normal shutdown timeout!"
    );
    assert!(
        spec.args[0].starts_with("--defaults-file="),
        "--defaults-file must be the very first argument"
    );
    assert_eq!(
        map_process_state(ProcessState::Healthy),
        MysqlState::Healthy
    );
    assert_eq!(
        parse_temporary_root_password(
            "2026-12-28 [Note] A temporary password is generated for root@localhost: AbC!123xyz\n"
        ),
        Some("AbC!123xyz".into())
    );
    let cnf = build_client_cnf_content("root", "a\"b\\c", "127.0.0.1", 3306).unwrap();
    assert!(cnf.contains("password=\"a\\\"b\\\\c\""));
}

#[test]
fn selection_and_log_tail_preserve_path_and_redact() {
    let (_tmp, paths, db) = setup_env();
    let path_before = std::env::var("PATH").unwrap_or_default();
    assert!(matches!(
        set_default_mysql_runtime(&db, Some("missing-mysql")),
        Err(MysqlError::RuntimeNotFound(_))
    ));
    assert!(set_default_mysql_runtime(&db, None).unwrap().is_none());
    assert_eq!(std::env::var("PATH").unwrap_or_default(), path_before);

    let redactor = SecretRedactor::new();
    redactor.register_secret("CANARY_MYSQL_PW_77");
    let log_dir = paths.mysql_logs_dir().join("inst1");
    fs::create_dir_all(&log_dir).unwrap();
    fs::write(
        log_dir.join("error.log"),
        b"ok line\nsecret password=CANARY_MYSQL_PW_77\nbad \xFF\xFE utf8\n",
    )
    .unwrap();
    let tail = read_mysql_error_log_tail(&paths, "inst1", 50, &redactor).unwrap();
    assert_eq!(tail.lines.len(), 3);
    assert!(!tail.lines.iter().any(|l| l.contains("CANARY_MYSQL_PW_77")));
    assert!(tail.lines[1].contains("[REDACTED]"));
}

#[test]
fn real_external_detection_classifies_mysql_84_and_mariadb() {
    let externals = detect_external_mysql_installations();
    if externals.is_empty() {
        eprintln!("No external MySQL/MariaDB found on host; skipping.");
        return;
    }
    let has_mysql = externals
        .iter()
        .any(|i| i.info.engine == DatabaseEngine::MySql);
    if has_mysql {
        let my = externals
            .iter()
            .find(|i| i.info.engine == DatabaseEngine::MySql)
            .unwrap();
        assert_eq!(my.state, MysqlState::DetectedExternal);
        assert!(!my.info.is_managed);
        assert!(my.validation.is_valid);
        assert!(my.info.capabilities.uses_redo_log_capacity);
        assert!(my.info.capabilities.supports_validate_config);
    }
    for ma in externals
        .iter()
        .filter(|i| i.info.engine == DatabaseEngine::MariaDbUnsupported)
    {
        assert!(!ma.validation.is_valid);
        assert!(ma.validation.errors.iter().any(|e| e.contains("MariaDB")));
    }
}

#[tokio::test]
async fn real_mysql_843_full_lifecycle_connection_admin_backup_and_restore() {
    let Some(base_dir) = find_host_laragon_mysql_84() else {
        eprintln!("Laragon MySQL 8.4.3 not found on host; skipping real lifecycle test.");
        return;
    };

    let path_before = std::env::var("PATH").unwrap_or_default();
    let (_tmp, paths, db) = setup_env();
    let info = probe_mysql_installation(&base_dir, false, None, "laragon-readonly").unwrap();
    assert!(validate_mysql_installation(&info).is_valid);

    let instance_id = format!("test-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    let cred_key = root_credential_target(&instance_id);
    let port = pick_free_port();
    let redactor = SecretRedactor::new();

    // Ensure test credential entry is always deleted from Credential Manager on return.
    struct CredCleanup(String);
    impl Drop for CredCleanup {
        fn drop(&mut self) {
            let _ = delete_secret(&self.0);
        }
    }
    let _cred_guard = CredCleanup(cred_key.clone());

    // Register read-only host executable reference row in our disposable test SQLite DB only.
    db.upsert_runtime(&RuntimeDbRow {
        id: "host-mysql-8.4.3".into(),
        kind: "mysql".into(),
        version: "8.4.3".into(),
        source: "external".into(),
        install_path: info.base_dir.clone(),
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

    // 1. Create instance metadata (uninitialized).
    let row = create_mysql_instance(
        &paths,
        &db,
        "host-mysql-8.4.3",
        &instance_id,
        "127.0.0.1",
        port,
    )
    .unwrap();
    let data_dir = PathBuf::from(&row.data_dir);
    assert!(!is_instance_initialized(&data_dir));

    // 2. Apply isolated managed my.ini & validate with real `mysqld.exe --validate-config`.
    let mut cfg = MysqlConfigSettings {
        port,
        innodb_buffer_pool_size_mb: 64,
        innodb_redo_log_capacity_mb: 32,
        ..Default::default()
    };
    let first_cfg = apply_managed_my_ini(&paths, &instance_id, &info, &data_dir, &cfg).unwrap();
    assert!(first_cfg.backup_path.is_none());

    // Re-applying creates backup.
    cfg.max_connections = 50;
    let second_cfg = apply_managed_my_ini(&paths, &instance_id, &info, &data_dir, &cfg).unwrap();
    assert!(
        second_cfg
            .backup_path
            .as_deref()
            .is_some_and(|p| Path::new(p).is_file())
    );

    // Invalid option fails real `--validate-config`.
    let bad_ini = paths.config_mysql_dir().join("bad.ini");
    fs::write(&bad_ini, "[mysqld]\r\nlocaldev_invalid_opt=123\r\n").unwrap();
    let (bad_ok, _bad_out) =
        validate_config_with_mysqld(Path::new(&info.mysqld_exe), &bad_ini).unwrap();
    assert!(!bad_ok);
    let _ = fs::remove_file(&bad_ini);

    // 3. Safe one-time initialization with minimal dedicated init config.
    let init = initialize_mysql_instance(&paths, &db, &info, &instance_id, &redactor).unwrap();
    assert!(init.temp_password_captured);
    assert!(is_instance_initialized(&data_dir));
    assert!(!is_init_interrupted(&data_dir));

    // 4. Re-initializing an existing data dir MUST FAIL.
    assert!(matches!(
        initialize_mysql_instance(&paths, &db, &info, &instance_id, &redactor),
        Err(MysqlError::DataDirNotEmpty(_))
    ));

    // 5. LTS series mismatch guard MUST REFUSE automatic in-place upgrade.
    let mgr = ProcessManager::new(redactor.clone());
    let mut wrong_info = info.clone();
    wrong_info.version.series = "9.7".into();
    let mismatch_res = start_managed_mysql(
        &mgr,
        &paths,
        MysqlStartParams {
            info: &wrong_info,
            instance_id: &instance_id,
            data_dir: &data_dir,
            bind_address: "127.0.0.1",
            port,
            graceful_timeout_secs: 30,
        },
    )
    .await;
    assert!(matches!(mismatch_res, Err(MysqlError::UnsafeDataDir(_))));

    // 6. Start real MySQL 8.4.3 and wait for TCP Healthy.
    let proc_id = mysql_process_id(&instance_id);
    start_managed_mysql(
        &mgr,
        &paths,
        MysqlStartParams {
            info: &info,
            instance_id: &instance_id,
            data_dir: &data_dir,
            bind_address: "127.0.0.1",
            port,
            graceful_timeout_secs: 45,
        },
    )
    .await
    .unwrap();

    let deadline = Instant::now() + Duration::from_secs(25);
    let mut healthy = false;
    while Instant::now() < deadline {
        let diag = mgr.diagnostics(&proc_id).await.unwrap();
        if diag.summary.state == ProcessState::Healthy {
            healthy = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    if !healthy {
        let err_tail = read_mysql_error_log_tail(&paths, &instance_id, 50, &redactor).unwrap();
        panic!(
            "MySQL 8.4.3 did not become Healthy! error.log={:?}",
            err_tail.lines
        );
    }

    // 7. Rotate expired temporary root password via stdin + owner-only SecureTempFile.
    let strong_pw = generate_strong_password();
    redactor.register_secret(&strong_pw);
    rotate_expired_root_password(
        &paths.cache_ipc_dir(),
        &info,
        &instance_id,
        "127.0.0.1",
        port,
        &strong_pw,
        &redactor,
    )
    .await
    .unwrap();

    // 8. Auth failure handling (wrong password rejected cleanly).
    let auth_err = connect_instance(
        &instance_id,
        "127.0.0.1",
        port,
        &data_dir,
        &redactor,
        Some("WrongPw!99"),
    )
    .await;
    if !matches!(auth_err, Err(MysqlError::AuthError(_))) {
        let _ = stop_managed_mysql(
            &mgr,
            &paths,
            &redactor,
            MysqlStopParams {
                info: &info,
                instance_id: &instance_id,
                bind_address: "127.0.0.1",
                port,
                graceful_timeout: Duration::from_secs(15),
                explicit_password: Some(&strong_pw),
            },
        )
        .await;
        panic!("Expected MysqlError::AuthError for wrong password, got: {auth_err:?}");
    }

    // 9. Real `mysql_async` TLS connection + identity verification (`SELECT 1, @@version, @@datadir`).
    let mut conn = connect_instance(&instance_id, "127.0.0.1", port, &data_dir, &redactor, None)
        .await
        .unwrap();
    let probe = verify_instance_identity(&mut conn, &data_dir)
        .await
        .unwrap();
    assert!(probe.ping_ok);
    assert!(probe.server_version.starts_with("8.4.3"));
    assert!(
        probe.datadir_matches_expected,
        "Expected datadir {:?}, server returned {:?}",
        data_dir, probe.server_datadir
    );

    // 10. Database & user administration + system DB protection.
    create_database(&mut conn, "localdev_test_app")
        .await
        .unwrap();
    let dbs = list_databases(&mut conn).await.unwrap();
    assert!(dbs.iter().any(|d| d.name == "localdev_test_app"));
    assert!(matches!(
        drop_database(&mut conn, "mysql", "mysql").await,
        Err(MysqlError::ProtectedSystemDatabase(_))
    ));

    conn.query_drop(
        "CREATE TABLE `localdev_test_app`.`notes` (id INT PRIMARY KEY AUTO_INCREMENT, body VARCHAR(255) NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    )
    .await
    .unwrap();
    conn.exec_drop(
        "INSERT INTO `localdev_test_app`.`notes` (body) VALUES (?)",
        ("hello utf8mb4 🚀",),
    )
    .await
    .unwrap();
    let tables = list_tables(&mut conn, "localdev_test_app").await.unwrap();
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].name, "notes");

    let app_pw = generate_strong_password();
    create_user(&mut conn, "app_user", "127.0.0.1", &app_pw)
        .await
        .unwrap();
    grant_database_privileges(&mut conn, "app_user", "127.0.0.1", "localdev_test_app")
        .await
        .unwrap();
    let users = list_users(&mut conn).await.unwrap();
    assert!(
        users
            .iter()
            .any(|u| u.user == "app_user" && u.host == "127.0.0.1")
    );

    // 10b. Verify restricted user boundary with a REAL separate connection as `app_user`:
    // CAN query its granted DB, CANNOT access `mysql.user` or create global databases.
    let app_opts = localdev_mysql::build_opts("127.0.0.1", port, "app_user", &app_pw, None);
    let mut app_conn = mysql_async::Conn::new(app_opts).await.unwrap();
    let allowed_body: Option<String> = app_conn
        .query_first("SELECT body FROM `localdev_test_app`.`notes` LIMIT 1")
        .await
        .unwrap();
    assert_eq!(allowed_body.as_deref(), Some("hello utf8mb4 🚀"));
    assert!(
        app_conn
            .query_drop("SELECT user FROM mysql.user LIMIT 1")
            .await
            .is_err(),
        "Restricted user must NOT be able to read mysql.user"
    );
    assert!(
        app_conn
            .query_drop("CREATE DATABASE `evil_localdev_unauth`")
            .await
            .is_err(),
        "Restricted user must NOT have global CREATE privilege"
    );
    assert!(
        app_conn.query_drop("DROP TABLE mysql.user").await.is_err(),
        "Restricted user must NOT be able to drop mysql.user"
    );
    let _ = app_conn.disconnect().await;

    // Rotate password and prove old password is rejected while new password succeeds.
    let app_pw_2 = generate_strong_password();
    localdev_mysql::update_user_password(&mut conn, "app_user", "127.0.0.1", &app_pw_2)
        .await
        .unwrap();
    assert!(
        mysql_async::Conn::new(localdev_mysql::build_opts(
            "127.0.0.1",
            port,
            "app_user",
            &app_pw,
            None,
        ))
        .await
        .is_err(),
        "Old password must fail after rotation"
    );
    let app_conn_2 = mysql_async::Conn::new(localdev_mysql::build_opts(
        "127.0.0.1",
        port,
        "app_user",
        &app_pw_2,
        None,
    ))
    .await
    .unwrap();
    let _ = app_conn_2.disconnect().await;

    // 11. Real `mysqldump.exe` logical backup + SHA-256 + completion marker.
    let cancel = CancellationToken::new();
    let backup = create_mysql_backup(
        &paths,
        &paths.metadata_db_path(),
        &redactor,
        MysqlBackupParams {
            info: &info,
            instance_id: &instance_id,
            database_name: Some("localdev_test_app"),
            bind_address: "127.0.0.1",
            port,
            notes: Some("Phase 3E real backup test"),
            explicit_password: None,
        },
        &cancel,
    )
    .await
    .unwrap();
    assert!(backup.size_bytes > 0);
    assert!(verify_dump_completion_marker(Path::new(&backup.file_path)).unwrap());
    assert_eq!(list_mysql_backups(&db, &instance_id).unwrap().len(), 1);

    // 12. Drop DB (with exact confirmation), restore from backup, verify UTF-8 emoji row intact!
    drop_database(&mut conn, "localdev_test_app", "localdev_test_app")
        .await
        .unwrap();
    let dbs_after_drop = list_databases(&mut conn).await.unwrap();
    assert!(!dbs_after_drop.iter().any(|d| d.name == "localdev_test_app"));

    restore_mysql_backup(
        &paths,
        &paths.metadata_db_path(),
        &redactor,
        MysqlRestoreParams {
            info: &info,
            instance_id: &instance_id,
            backup_id: &backup.id,
            bind_address: "127.0.0.1",
            port,
            pre_restore_database: None,
            explicit_password: None,
        },
        &cancel,
    )
    .await
    .unwrap();

    let restored_body: Option<String> = conn
        .query_first("SELECT body FROM `localdev_test_app`.`notes` LIMIT 1")
        .await
        .unwrap();
    assert_eq!(restored_body.as_deref(), Some("hello utf8mb4 🚀"));

    // 13. Tampered backup MUST be rejected by SHA-256 verification.
    let mut raw = fs::read(&backup.file_path).unwrap();
    raw.push(b'\n');
    fs::write(&backup.file_path, raw).unwrap();
    let tampered_res = restore_mysql_backup(
        &paths,
        &paths.metadata_db_path(),
        &redactor,
        MysqlRestoreParams {
            info: &info,
            instance_id: &instance_id,
            backup_id: &backup.id,
            bind_address: "127.0.0.1",
            port,
            pre_restore_database: None,
            explicit_password: None,
        },
        &cancel,
    )
    .await;
    assert!(matches!(tampered_res, Err(MysqlError::BackupFailed(msg)) if msg.contains("SHA-256")));

    delete_user(&mut conn, "app_user", "127.0.0.1")
        .await
        .unwrap();
    conn.disconnect().await.unwrap();

    // 14. Graceful shutdown via `mysqladmin.exe --defaults-extra-file=<owner-only-cnf> shutdown`.
    let stopped = stop_managed_mysql(
        &mgr,
        &paths,
        &redactor,
        MysqlStopParams {
            info: &info,
            instance_id: &instance_id,
            bind_address: "127.0.0.1",
            port,
            graceful_timeout: Duration::from_secs(30),
            explicit_password: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(stopped.state, ProcessState::Stopped);
    assert!(
        TcpListener::bind(("127.0.0.1", port)).is_ok(),
        "MySQL did not release port {port} after graceful shutdown"
    );

    // 15. Verify zero password canary leakage in error logs & PATH preserved.
    let err_log = read_mysql_error_log_tail(&paths, &instance_id, 200, &redactor).unwrap();
    assert!(!err_log.lines.iter().any(|l| l.contains(&strong_pw)));
    assert_eq!(std::env::var("PATH").unwrap_or_default(), path_before);
}
