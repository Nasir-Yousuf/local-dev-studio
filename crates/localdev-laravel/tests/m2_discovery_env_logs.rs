use std::fs;
use std::path::Path;

use localdev_core::{ProjectHealthStatus, SecretRedactor, StoragePaths};
use localdev_laravel::{
    CompatibilityStatus, EnvDiffKind, EnvDocument, EnvEdit, LaravelError, apply_env_updates,
    discover_laravel_project, evaluate_project_compatibility, list_laravel_logs,
    matches_php_constraint, preview_env_updates, read_env_view, read_laravel_log_tail,
    scan_projects_directory,
};
use localdev_mysql::{DatabaseEngine, DatabaseVersion};
use localdev_php::PhpBuildInfo;

fn setup_env() -> (tempfile::TempDir, StoragePaths) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    (tmp, paths)
}

fn create_laravel_fixture(dir: &Path, laravel_req: &str, php_req: &str, with_vendor: bool) {
    fs::create_dir_all(dir.join("public")).unwrap();
    fs::create_dir_all(dir.join("bootstrap")).unwrap();
    fs::create_dir_all(dir.join("storage").join("logs")).unwrap();
    fs::write(
        dir.join("composer.json"),
        format!(
            r#"{{
  "name": "acme/demo",
  "require": {{
    "php": "{php_req}",
    "laravel/framework": "{laravel_req}",
    "ext-mbstring": "*",
    "ext-intl": "*"
  }}
}}"#
        ),
    )
    .unwrap();
    fs::write(
        dir.join("composer.lock"),
        r#"{
  "packages": [
    { "name": "laravel/framework", "version": "v12.4.1" }
  ],
  "platform": { "php": "^8.2" }
}"#,
    )
    .unwrap();
    fs::write(
        dir.join("artisan"),
        "#!/usr/bin/env php\n<?php echo 'never executed';\n",
    )
    .unwrap();
    fs::write(dir.join("public").join("index.php"), "<?php\n").unwrap();
    fs::write(dir.join("bootstrap").join("app.php"), "<?php\n").unwrap();
    if with_vendor {
        fs::create_dir_all(dir.join("vendor")).unwrap();
        fs::write(dir.join("vendor").join("autoload.php"), "<?php\n").unwrap();
    }
    fs::write(
        dir.join(".env"),
        "APP_NAME=\"Demo App\"\r\n\
         APP_KEY=base64:CANARY_APP_KEY_XYZ==\r\n\
         # Database section\r\n\
         DB_CONNECTION=mysql\r\n\
         DB_HOST=127.0.0.1\r\n\
         DB_PORT=3307\r\n\
         DB_DATABASE=demo_db\r\n\
         DB_USERNAME=demo_usr\r\n\
         DB_PASSWORD='CANARY_DB_PASSWORD_789'\r\n",
    )
    .unwrap();
}

fn sample_php(
    version: (u32, u32, u32),
    is_nts: bool,
    enabled: &[&str],
    dlls: &[&str],
) -> PhpBuildInfo {
    PhpBuildInfo {
        executable_path: r"C:\LocalDev\runtimes\php\php-8.4\php.exe".into(),
        cgi_executable_path: Some(r"C:\LocalDev\runtimes\php\php-8.4\php-cgi.exe".into()),
        version: format!("{}.{}.{}", version.0, version.1, version.2),
        major: version.0,
        minor: version.1,
        patch: version.2,
        thread_safe: !is_nts,
        is_nts,
        arch: "x64".into(),
        vc_tag: Some("vs17".into()),
        banner: "PHP".into(),
        loaded_ini: None,
        managed_ini: None,
        extension_dir: Some(r"C:\LocalDev\runtimes\php\php-8.4\ext".into()),
        enabled_extensions: enabled.iter().map(|s| s.to_string()).collect(),
        available_extension_dlls: dlls.iter().map(|s| s.to_string()).collect(),
        is_managed: true,
        runtime_id: Some("php-8.4".into()),
        source_label: "managed".into(),
    }
}

#[test]
fn discovers_valid_laravel_project_without_modifying_files_or_leaking_secrets() {
    let (_tmp, paths) = setup_env();
    let app_dir = paths.default_projects_dir().join("ShopApp");
    create_laravel_fixture(&app_dir, "^12.0", "^8.2", true);
    let env_before = fs::read_to_string(app_dir.join(".env")).unwrap();

    let report = discover_laravel_project(&app_dir, Some(paths.data_root())).unwrap();
    assert!(report.is_laravel_project);
    assert_eq!(report.health_status, ProjectHealthStatus::Healthy);
    assert_eq!(report.laravel_installed_version.as_deref(), Some("v12.4.1"));
    assert_eq!(report.php_requirement.as_deref(), Some("^8.2"));
    assert!(report.required_extensions.contains(&"intl".to_string()));
    assert!(report.apache_docroot_compatible);
    assert!(report.has_bootstrap_app);
    assert!(report.has_app_key);
    assert!(report.database.is_mysql_like);
    assert_eq!(report.database.database.as_deref(), Some("demo_db"));
    assert!(report.database.has_password);

    // Ensure zero secrets appear anywhere in serialized discovery output.
    let json = serde_json::to_string(&report).unwrap();
    assert!(!json.contains("CANARY_APP_KEY_XYZ"));
    assert!(!json.contains("CANARY_DB_PASSWORD_789"));

    // Read-only invariant: .env untouched.
    assert_eq!(
        fs::read_to_string(app_dir.join(".env")).unwrap(),
        env_before
    );

    // One-level scan discovers valid project and ignores non-Laravel dir.
    let non_laravel = paths.default_projects_dir().join("plain-site");
    fs::create_dir_all(&non_laravel).unwrap();
    fs::write(non_laravel.join("index.html"), "hi").unwrap();
    let scanned =
        scan_projects_directory(&paths.default_projects_dir(), Some(paths.data_root())).unwrap();
    assert_eq!(scanned.len(), 1);
    assert_eq!(scanned[0].suggested_name, "ShopApp");
}

#[test]
fn handles_invalid_incomplete_malformed_and_missing_projects_gracefully() {
    let (_tmp, paths) = setup_env();

    // Missing dir.
    let missing = paths.default_projects_dir().join("does-not-exist");
    let rep_missing = discover_laravel_project(&missing, Some(paths.data_root())).unwrap();
    assert_eq!(
        rep_missing.health_status,
        ProjectHealthStatus::DirectoryMissing
    );
    assert!(!rep_missing.is_laravel_project);

    // Incomplete install (no vendor/autoload.php).
    let incomplete = paths.default_projects_dir().join("incomplete");
    create_laravel_fixture(&incomplete, "^12.0", "^8.2", false);
    assert_eq!(
        discover_laravel_project(&incomplete, Some(paths.data_root()))
            .unwrap()
            .health_status,
        ProjectHealthStatus::IncompleteInstall
    );

    // Missing .env.
    let no_env = paths.default_projects_dir().join("no-env");
    create_laravel_fixture(&no_env, "^12.0", "^8.2", true);
    fs::remove_file(no_env.join(".env")).unwrap();
    assert_eq!(
        discover_laravel_project(&no_env, Some(paths.data_root()))
            .unwrap()
            .health_status,
        ProjectHealthStatus::MissingEnv
    );

    // Empty APP_KEY.
    let no_key = paths.default_projects_dir().join("no-key");
    create_laravel_fixture(&no_key, "^12.0", "^8.2", true);
    fs::write(no_key.join(".env"), "APP_KEY=\n").unwrap();
    assert_eq!(
        discover_laravel_project(&no_key, Some(paths.data_root()))
            .unwrap()
            .health_status,
        ProjectHealthStatus::MissingAppKey
    );

    // Fake artisan (filename alone is NOT trusted!).
    let fake_art = paths.default_projects_dir().join("fake-artisan");
    create_laravel_fixture(&fake_art, "^12.0", "^8.2", true);
    fs::write(fake_art.join("artisan"), "not php at all").unwrap();
    let rep_fake = discover_laravel_project(&fake_art, Some(paths.data_root())).unwrap();
    assert!(!rep_fake.artisan_signature_valid);
    assert!(!rep_fake.is_laravel_project);

    // Malformed composer.json.
    let bad_json = paths.default_projects_dir().join("bad-json");
    create_laravel_fixture(&bad_json, "^12.0", "^8.2", true);
    fs::write(bad_json.join("composer.json"), "{ invalid json").unwrap();
    let rep_bad = discover_laravel_project(&bad_json, Some(paths.data_root())).unwrap();
    assert!(!rep_bad.composer_json_valid);
    assert!(!rep_bad.is_laravel_project);
}

#[test]
fn semver_matcher_and_compatibility_evaluator_detect_mismatches() {
    assert_eq!(matches_php_constraint("^8.2", 8, 4, 29), Some(true));
    assert_eq!(matches_php_constraint("^8.2", 8, 1, 30), Some(false));
    assert_eq!(matches_php_constraint("^8.2", 9, 0, 0), Some(false));
    assert_eq!(matches_php_constraint(">=8.2 <8.4", 8, 3, 10), Some(true));
    assert_eq!(matches_php_constraint(">=8.2 <8.4", 8, 4, 0), Some(false));
    assert_eq!(matches_php_constraint("^8.1 || ^8.3", 8, 3, 5), Some(true));
    assert_eq!(matches_php_constraint("8.3.*", 8, 3, 99), Some(true));
    assert_eq!(matches_php_constraint("~8.2.1", 8, 2, 5), Some(true));
    assert_eq!(matches_php_constraint("~8.2.1", 8, 3, 0), Some(false));
    assert_eq!(matches_php_constraint("invalid-constraint", 8, 3, 0), None);

    let (_tmp, paths) = setup_env();
    let app_dir = paths.default_projects_dir().join("CompatApp");
    create_laravel_fixture(&app_dir, "^12.0", "^8.2", true);
    let disc = discover_laravel_project(&app_dir, Some(paths.data_root())).unwrap();

    // Missing `intl` (DLL present but disabled) & PHP 8.1 too old -> Incompatible overall.
    let bad_php = sample_php(
        (8, 1, 20),
        true,
        &[
            "openssl",
            "pdo",
            "pdo_mysql",
            "mbstring",
            "tokenizer",
            "xml",
            "ctype",
            "json",
            "bcmath",
            "fileinfo",
            "curl",
        ],
        &["php_intl.dll"],
    );
    let mysql_84 = DatabaseVersion {
        raw: "8.4.3".into(),
        major: 8,
        minor: 4,
        patch: 3,
        series: "8.4".into(),
        is_lts: true,
    };
    let report = evaluate_project_compatibility(
        &disc,
        Some(&bad_php),
        Some("2.10.3"),
        None,
        None,
        Some(&mysql_84),
    );
    assert_eq!(report.overall, CompatibilityStatus::Incompatible);
    assert!(
        report
            .checks
            .iter()
            .any(|c| c.id == "php_extensions" && c.message.contains("intl"))
    );

    // Compatible PHP 8.4 + all required extensions + MySQL 8.4 LTS.
    let good_php = sample_php(
        (8, 4, 29),
        true,
        &[
            "openssl",
            "pdo",
            "pdo_mysql",
            "mbstring",
            "tokenizer",
            "xml",
            "ctype",
            "json",
            "bcmath",
            "fileinfo",
            "curl",
            "intl",
        ],
        &["php_intl.dll"],
    );
    let _ = DatabaseEngine::MySql;
    let ok_report = evaluate_project_compatibility(
        &disc,
        Some(&good_php),
        Some("2.10.3"),
        None,
        None,
        Some(&mysql_84),
    );
    assert_eq!(ok_report.overall, CompatibilityStatus::Compatible);
}

#[test]
fn env_editor_preserves_formatting_masks_secrets_checks_toctou_and_backs_up() {
    let (_tmp, paths) = setup_env();
    let app_dir = paths.default_projects_dir().join("EnvApp");
    create_laravel_fixture(&app_dir, "^12.0", "^8.2", true);

    // Round-trip untouched file preserves CRLF, comments, and quotes exactly.
    let original = fs::read_to_string(app_dir.join(".env")).unwrap();
    let parsed = EnvDocument::parse(&original);
    assert_eq!(parsed.render(), original);

    // Default read masks secrets.
    let view = read_env_view(&app_dir, &[]).unwrap();
    let pw_entry = view
        .entries
        .iter()
        .find(|e| e.key == "DB_PASSWORD")
        .unwrap();
    assert!(pw_entry.is_secret && pw_entry.masked);
    assert_eq!(pw_entry.value, "[MASKED]");
    assert!(
        !serde_json::to_string(&view)
            .unwrap()
            .contains("CANARY_DB_PASSWORD_789")
    );

    // Preview redacts secrets and preserves original file.
    let edits = vec![
        EnvEdit {
            key: "DB_DATABASE".into(),
            value: "new_demo_db".into(),
            remove: false,
        },
        EnvEdit {
            key: "DB_PASSWORD".into(),
            value: "NEW_CANARY_PW_456".into(),
            remove: false,
        },
    ];
    let preview = preview_env_updates(&app_dir, &edits).unwrap();
    assert!(preview.has_changes);
    assert_eq!(preview.changes.len(), 2);
    assert_eq!(preview.changes[0].kind, EnvDiffKind::Modify);
    let preview_json = serde_json::to_string(&preview).unwrap();
    assert!(!preview_json.contains("CANARY_DB_PASSWORD_789"));
    assert!(!preview_json.contains("NEW_CANARY_PW_456"));

    // Unconfirmed write refused.
    assert!(matches!(
        apply_env_updates(
            &paths,
            "proj-env",
            &app_dir,
            &preview.current_sha256,
            &edits,
            false
        ),
        Err(LaravelError::Validation(_))
    ));

    // Stale SHA-256 (TOCTOU) refused.
    assert!(matches!(
        apply_env_updates(&paths, "proj-env", &app_dir, "0000", &edits, true),
        Err(LaravelError::Conflict(_))
    ));

    // CRLF injection rejected.
    let bad_edit = vec![EnvEdit {
        key: "APP_NAME".into(),
        value: "Bad\nEVIL=1".into(),
        remove: false,
    }];
    assert!(matches!(
        preview_env_updates(&app_dir, &bad_edit),
        Err(LaravelError::Validation(_))
    ));

    // Confirmed apply creates backup, writes atomically, preserves comments & quotes.
    let applied = apply_env_updates(
        &paths,
        "proj-env",
        &app_dir,
        &preview.current_sha256,
        &edits,
        true,
    )
    .unwrap();
    assert_eq!(applied.applied_changes, 2);
    let bak = applied.backup_path.expect("backup created");
    assert!(Path::new(&bak).is_file());
    assert!(fs::read_to_string(&bak).unwrap().contains("demo_db"));

    let updated = fs::read_to_string(app_dir.join(".env")).unwrap();
    assert!(updated.contains("# Database section\r\n"));
    assert!(updated.contains("APP_NAME=\"Demo App\"\r\n"));
    assert!(updated.contains("DB_DATABASE=new_demo_db\r\n"));
    assert!(updated.contains("DB_PASSWORD='NEW_CANARY_PW_456'\r\n"));
}

#[test]
fn log_reader_handles_large_logs_pagination_invalid_utf8_redaction_and_traversal() {
    let (_tmp, paths) = setup_env();
    let app_dir = paths.default_projects_dir().join("LogApp");
    create_laravel_fixture(&app_dir, "^12.0", "^8.2", true);
    let log_path = app_dir.join("storage").join("logs").join("laravel.log");

    // Write > 1.2 MiB log with invalid UTF-8 bytes and secrets at the tail.
    let mut bytes = Vec::with_capacity(1_300_000);
    for i in 0..20_000 {
        bytes.extend_from_slice(
            format!("[2026-12-29 00:00:00] local.INFO: line {i} filler padding padding padding\n")
                .as_bytes(),
        );
    }
    bytes.extend_from_slice(
        b"corrupt-\xff-\xfe-bytes DB_PASSWORD=LOG_CANARY_SECRET Authorization: Bearer tok123\n",
    );
    bytes.extend_from_slice(b"final-tail-line\n");
    fs::write(&log_path, &bytes).unwrap();

    let files = list_laravel_logs(&app_dir).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "laravel.log");

    let redactor = SecretRedactor::new();
    let page1 = read_laravel_log_tail(&app_dir, "laravel.log", 2, 0, &redactor).unwrap();
    assert!(page1.truncated);
    assert!(page1.has_more);
    assert_eq!(page1.lines.len(), 2);
    assert_eq!(page1.lines[1], "final-tail-line");
    assert!(!page1.lines[0].contains("LOG_CANARY_SECRET"));
    assert!(!page1.lines[0].contains("tok123"));

    let page2 = read_laravel_log_tail(&app_dir, "laravel.log", 2, 2, &redactor).unwrap();
    assert_eq!(page2.lines.len(), 2);
    assert!(page2.lines[1].contains("line 19999"));

    // Traversal and non-log filenames rejected.
    for bad in [
        "../.env",
        r"..\..\secret.log",
        "sub/laravel.log",
        "notes.txt",
        r"C:\evil.log",
    ] {
        assert!(
            matches!(
                read_laravel_log_tail(&app_dir, bad, 10, 0, &redactor),
                Err(LaravelError::UnsafePath(_))
            ),
            "Expected UnsafePath for '{bad}'"
        );
    }
}

#[cfg(windows)]
#[test]
fn rejects_windows_junction_for_discovery_and_logs() {
    let (tmp, paths) = setup_env();
    let outside = tmp.path().join("outside_proj");
    create_laravel_fixture(&outside, "^12.0", "^8.2", true);

    let junction = paths.default_projects_dir().join("junc-app");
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
        .unwrap();
    assert!(status.success());

    assert!(matches!(
        discover_laravel_project(&junction, Some(paths.data_root())),
        Err(LaravelError::UnsafePath(_))
    ));
    assert!(matches!(
        list_laravel_logs(&junction),
        Err(LaravelError::UnsafePath(_))
    ));

    let _ = fs::remove_dir(&junction);
    assert!(outside.is_dir());
}
