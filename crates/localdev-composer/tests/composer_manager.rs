use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use localdev_composer::{
    ComposerAction, ComposerConfigSettings, ComposerError, ComposerExecutionContext, ComposerState,
    InstallComposerRequest, build_composer_args, build_composer_env,
    build_composer_env_with_ambient, build_execution_context, detect_external_composers,
    install_composer_from_phar, is_newer_version, parse_composer_version, probe_composer_with_php,
    read_managed_composer_config, run_composer_action, run_composer_action_with_root,
    set_default_composer, validate_create_project_target, validate_package_spec,
    validate_phar_file, validate_project_dir, validate_stability, validate_version_constraint,
    verify_composer_sha384, verify_composer_signature, write_managed_composer_config,
};
use localdev_core::{MetadataDb, RuntimeDbRow, SecretRedactor, StoragePaths};
use localdev_php::{PhpCliSelection, set_default_cli_php};
use localdev_runtime::{
    ChecksumAlgorithm, ChecksumInfo, DistributionSource, InstallStatus, RuntimeArch, RuntimeKind,
    RuntimeMetadata, SignatureFormat, SignatureInfo, VerificationStatus,
};
use tokio_util::sync::CancellationToken;

fn setup_env() -> (tempfile::TempDir, StoragePaths, MetadataDb) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
    (tmp, paths, db)
}

fn find_host_php_exes() -> Vec<PathBuf> {
    [
        r"C:\laragon\bin\php\php-8.3.37-Win32-vs16-x64\php.exe",
        r"C:\xampp\php\php.exe",
    ]
    .into_iter()
    .map(PathBuf::from)
    .filter(|p| p.is_file())
    .collect()
}

fn find_host_composer_phars() -> Vec<PathBuf> {
    [
        r"C:\laragon\bin\composer\composer.phar",
        r"C:\ProgramData\ComposerSetup\bin\composer.phar",
    ]
    .into_iter()
    .map(PathBuf::from)
    .filter(|p| p.is_file())
    .collect()
}

/// Registers an existing host PHP directory in our **disposable test SQLite DB only**
/// so `localdev_php::get_composer_php_context()` can resolve it read-only without
/// copying, modifying, or touching the host PHP installation or Windows `PATH`.
fn register_readonly_php_row(db: &MetadataDb, id: &str, php_exe: &Path) {
    let install_dir = php_exe.parent().unwrap().to_path_buf();
    let now = Utc::now().to_rfc3339();
    let meta = RuntimeMetadata {
        schema: 1,
        id: id.into(),
        kind: RuntimeKind::Php,
        version: "8.x".into(),
        arch: RuntimeArch::X64,
        os: "windows".into(),
        source: DistributionSource::OfficialGuide,
        install_dir: install_dir.display().to_string(),
        import_source_filename: None,
        checksum: ChecksumInfo {
            algorithm: ChecksumAlgorithm::Sha256,
            expected: None,
            actual: "test-readonly".into(),
            matched: None,
        },
        signature: SignatureInfo {
            format: SignatureFormat::None,
            signature_path: None,
            verified: false,
            note: "Read-only host PHP test reference".into(),
        },
        install_status: InstallStatus::Installed,
        verification_status: VerificationStatus::Unverified,
        created_at: now.clone(),
        verified_at: None,
        notes: Some("Read-only integration test fixture".into()),
    };
    db.upsert_runtime(&RuntimeDbRow {
        id: id.into(),
        kind: "php".into(),
        version: "8.x".into(),
        source: "managed".into(),
        install_path: install_dir.display().to_string(),
        sha256: None,
        verified_at: None,
        is_default: false,
        created_at: now,
        metadata_json: Some(serde_json::to_string(&meta).unwrap()),
        install_status: "installed".into(),
        verification_status: "unverified".into(),
        arch: "x64".into(),
    })
    .unwrap();
}

#[test]
fn parse_composer_version_handles_standard_and_invalid_strings() {
    assert_eq!(
        parse_composer_version("Composer version 2.10.3 2026-08-27 10:00:00"),
        Some("2.10.3".into())
    );
    assert_eq!(
        parse_composer_version("Warning: something\nComposer version 2.8.12 2025-09-10"),
        Some("2.8.12".into())
    );
    assert_eq!(
        parse_composer_version("Composer v2.9.0"),
        Some("2.9.0".into())
    );
    assert_eq!(parse_composer_version("not composer output"), None);
    assert_eq!(parse_composer_version(""), None);
}

#[test]
fn validate_phar_file_checks_stub_and_rejects_zip_and_garbage() {
    let tmp = tempfile::tempdir().unwrap();

    let valid_phar = tmp.path().join("composer.phar");
    fs::write(
        &valid_phar,
        b"#!/usr/bin/env php\n<?php\n__HALT_COMPILER(); ?>",
    )
    .unwrap();
    validate_phar_file(&valid_phar).unwrap();

    let fake_zip = tmp.path().join("zipped.phar");
    fs::write(&fake_zip, [0x50, 0x4B, 0x03, 0x04, 0x00, 0x00]).unwrap();
    assert!(matches!(
        validate_phar_file(&fake_zip),
        Err(ComposerError::InvalidPhar(msg)) if msg.contains("ZIP")
    ));

    let garbage = tmp.path().join("garbage.phar");
    fs::write(&garbage, b"hello world not a phar").unwrap();
    assert!(matches!(
        validate_phar_file(&garbage),
        Err(ComposerError::InvalidPhar(_))
    ));

    assert!(matches!(
        validate_phar_file(&tmp.path().join("missing.phar")),
        Err(ComposerError::InvalidPhar(_))
    ));
}

#[test]
fn verify_composer_sha384_match_mismatch_and_unverified() {
    let tmp = tempfile::tempdir().unwrap();
    let phar = tmp.path().join("composer.phar");
    fs::write(&phar, b"#!/usr/bin/env php\n<?php __HALT_COMPILER(); ?>").unwrap();
    let cancel = CancellationToken::new();

    let (info_unverified, status_unverified) =
        verify_composer_sha384(&phar, None, &cancel).unwrap();
    assert_eq!(status_unverified, VerificationStatus::Unverified);
    assert_eq!(info_unverified.matched, None);
    assert_eq!(info_unverified.algorithm, ChecksumAlgorithm::Sha384);
    assert_eq!(info_unverified.actual.len(), 96);

    let (info_ok, status_ok) =
        verify_composer_sha384(&phar, Some(&info_unverified.actual), &cancel).unwrap();
    assert_eq!(status_ok, VerificationStatus::Verified);
    assert_eq!(info_ok.matched, Some(true));

    let bad_digest = "0".repeat(96);
    assert!(matches!(
        verify_composer_sha384(&phar, Some(&bad_digest), &cancel),
        Err(ComposerError::ChecksumMismatch { .. })
    ));
}

#[test]
fn verify_composer_signature_reports_honestly_without_invented_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let phar = tmp.path().join("composer.phar");
    fs::write(&phar, b"<?php __HALT_COMPILER(); ?>").unwrap();

    // No signature supplied.
    let none = verify_composer_signature(None, None, &phar, None, None).unwrap();
    assert_eq!(none.format, SignatureFormat::None);
    assert!(!none.verified);

    // Empty signature rejected.
    let empty_sig = tmp.path().join("empty.sig");
    fs::write(&empty_sig, b"").unwrap();
    assert!(matches!(
        verify_composer_signature(None, None, &phar, Some(&empty_sig), None),
        Err(ComposerError::SignatureInvalid(_))
    ));

    // Non-empty signature without pinned public key must honestly report unverified.
    let sig = tmp.path().join("composer.sig");
    fs::write(&sig, b"deadbeef").unwrap();
    let unverified = verify_composer_signature(None, None, &phar, Some(&sig), None).unwrap();
    assert_eq!(unverified.format, SignatureFormat::OpenSslSig);
    assert!(!unverified.verified);
    assert!(unverified.note.contains("NOT verified"));

    // Missing signature path fails validation.
    assert!(matches!(
        verify_composer_signature(None, None, &phar, Some(&tmp.path().join("nope.sig")), None),
        Err(ComposerError::Validation(_))
    ));
}

#[test]
fn validate_package_spec_and_project_dir_block_unsafe_inputs() {
    assert_eq!(
        validate_package_spec("laravel/framework:^12.0").unwrap(),
        "laravel/framework:^12.0"
    );
    assert_eq!(
        validate_package_spec("symfony/console").unwrap(),
        "symfony/console"
    );
    assert_eq!(
        validate_package_spec("foo_bar/baz-qux:~1.0||^2.0").unwrap(),
        "foo_bar/baz-qux:~1.0||^2.0"
    );

    for bad in [
        "",
        "-v",
        "--help",
        "laravel/framework; calc",
        "Laravel/Framework",
        "onlyone",
        "a/b/c",
        "a/b:^1.0 && echo hi",
        "a/b: ",
    ] {
        assert!(
            validate_package_spec(bad).is_err(),
            "Expected rejection for '{bad}'"
        );
    }

    assert!(matches!(
        validate_project_dir(Path::new(r"C:\"), false),
        Err(ComposerError::UnsafeProjectDir(_))
    ));
    assert!(matches!(
        validate_project_dir(Path::new(r"C:\Windows"), false),
        Err(ComposerError::UnsafeProjectDir(_))
    ));
    assert!(matches!(
        validate_project_dir(Path::new("relative/path"), false),
        Err(ComposerError::UnsafeProjectDir(_))
    ));

    let tmp = tempfile::tempdir().unwrap();
    assert!(matches!(
        validate_project_dir(tmp.path(), true),
        Err(ComposerError::Validation(_))
    ));
    fs::write(tmp.path().join("composer.json"), "{}").unwrap();
    validate_project_dir(tmp.path(), true).unwrap();
}

#[test]
fn build_composer_args_and_env_are_isolated_and_shell_free() {
    let ctx = ComposerExecutionContext {
        php_runtime_id: "php-test".into(),
        php_exe: r"C:\LocalDev\runtimes\php\php-8.4\php.exe".into(),
        php_ini: None,
        php_version: "8.4.0".into(),
        composer_id: "composer-2.10".into(),
        composer_phar: r"C:\LocalDev\runtimes\composer\composer-2.10\composer.phar".into(),
        composer_version: "2.10.3".into(),
        composer_home: r"C:\LocalDev\config\composer".into(),
        composer_cache_dir: r"C:\LocalDev\cache\composer".into(),
    };
    let (label, args) = build_composer_args(
        &ctx,
        &ComposerAction::Require {
            package: "guzzlehttp/guzzle:^7.0".into(),
            dev: true,
        },
    )
    .unwrap();
    assert_eq!(label, "require");
    assert_eq!(args[0], ctx.composer_phar);
    assert_eq!(args[1], "require");
    assert_eq!(args[2], "--dev");
    assert_eq!(args[3], "guzzlehttp/guzzle:^7.0");
    assert!(args.contains(&"--no-interaction".to_string()));
    assert!(args.contains(&"--no-ansi".to_string()));
    assert!(!args.iter().any(|a| a.to_ascii_lowercase().contains("cmd")));

    let cfg = ComposerConfigSettings {
        http_proxy: Some("http://127.0.0.1:8080".into()),
        https_proxy: Some("https://127.0.0.1:8443".into()),
        ..Default::default()
    };
    let env = build_composer_env(&ctx, &cfg);
    assert_eq!(
        env.get("COMPOSER_HOME").map(String::as_str),
        Some(ctx.composer_home.as_str())
    );
    assert_eq!(
        env.get("COMPOSER_CACHE_DIR").map(String::as_str),
        Some(ctx.composer_cache_dir.as_str())
    );
    assert_eq!(
        env.get("COMPOSER_ALLOW_SUPERUSER").map(String::as_str),
        Some("0")
    );
    assert_eq!(
        env.get("HTTP_PROXY").map(String::as_str),
        Some("http://127.0.0.1:8080")
    );

    // Allow-list strips ambient secrets, conflicting PHPRC, and unrelated PATH entries.
    let mut ambient = std::collections::BTreeMap::new();
    ambient.insert("SystemRoot".into(), r"C:\Windows".into());
    ambient.insert(
        "PATH".into(),
        r"C:\xampp\php;C:\laragon\bin\php;C:\Windows\System32".into(),
    );
    ambient.insert("PHPRC".into(), r"C:\evil\php".into());
    ambient.insert("PHP_INI_SCAN_DIR".into(), r"C:\evil\scan".into());
    ambient.insert("COMPOSER".into(), r"C:\evil\composer.json".into());
    ambient.insert("COMPOSER_HOME".into(), r"C:\evil\composer".into());
    ambient.insert("AWS_SECRET_ACCESS_KEY".into(), "CANARY_AWS_SECRET".into());
    ambient.insert("DB_PASSWORD".into(), "CANARY_DB_PW".into());
    ambient.insert("UNRELATED_TOKEN".into(), "CANARY_TOKEN".into());
    let mut ctx_with_ini = ctx;
    let tmp_ini_dir = tempfile::tempdir().unwrap();
    let tmp_ini = tmp_ini_dir.path().join("php.ini");
    fs::write(&tmp_ini, "; managed test ini\n").unwrap();
    ctx_with_ini.php_ini = Some(tmp_ini.display().to_string());
    let (_, ini_args) = build_composer_args(&ctx_with_ini, &ComposerAction::Version).unwrap();
    assert_eq!(ini_args[0], "-n");
    assert_eq!(ini_args[1], "-c");
    let isolated = build_composer_env_with_ambient(&ctx_with_ini, &cfg, &ambient);
    assert!(!isolated.contains_key("AWS_SECRET_ACCESS_KEY"));
    assert!(!isolated.contains_key("DB_PASSWORD"));
    assert!(!isolated.contains_key("UNRELATED_TOKEN"));
    assert!(!isolated.contains_key("PHPRC"));
    assert!(!isolated.contains_key("PHP_INI_SCAN_DIR"));
    assert!(!isolated.contains_key("COMPOSER"));
    assert_eq!(
        isolated
            .get("COMPOSER_DISABLE_XDEBUG_WARN")
            .map(String::as_str),
        Some("1")
    );
    assert_eq!(
        isolated.get("COMPOSER_HOME").map(String::as_str),
        Some(r"C:\LocalDev\config\composer")
    );
    let path_val = isolated.get("PATH").unwrap();
    assert!(path_val.starts_with(r"C:\LocalDev\runtimes\php\php-8.4;"));
    assert!(!path_val.to_ascii_lowercase().contains("xampp"));
    assert!(!path_val.to_ascii_lowercase().contains("laragon"));
}

#[tokio::test]
async fn cancellation_terminates_composer_process_and_grandchild_via_job_object() {
    let php_exes = find_host_php_exes();
    if php_exes.is_empty() {
        eprintln!("No host PHP found; skipping Job Object grandchild cancellation test.");
        return;
    }

    let (tmp, paths, _) = setup_env();
    let pid_file = tmp.path().join("grandchild.pid");
    // Tiny PHP script (acting as our fake `composer.phar`) spawns a long-running grandchild
    // `ping.exe -n 60 127.0.0.1`, records the grandchild PID, and sleeps.
    let script = tmp.path().join("spawn_grandchild.php");
    let pid_file_escaped = pid_file.display().to_string().replace('\\', "\\\\");
    fs::write(
        &script,
        format!(
            "<?php\n\
             $desc = [0 => ['pipe','r'], 1 => ['pipe','w'], 2 => ['pipe','w']];\n\
             $p = proc_open(['ping.exe', '-n', '60', '127.0.0.1'], $desc, $pipes);\n\
             $st = proc_get_status($p);\n\
             file_put_contents('{pid_file_escaped}', (string)$st['pid']);\n\
             sleep(60);\n"
        ),
    )
    .unwrap();

    let ctx = ComposerExecutionContext {
        php_runtime_id: "host-php-cancel".into(),
        php_exe: php_exes[0].display().to_string(),
        php_ini: None,
        php_version: "8.x".into(),
        composer_id: "fake-composer".into(),
        composer_phar: script.display().to_string(),
        composer_version: "0.0.0-test".into(),
        composer_home: paths.config_composer_dir().display().to_string(),
        composer_cache_dir: paths.cache_composer_dir().display().to_string(),
    };
    let cancel = CancellationToken::new();
    let cancel_trigger = cancel.clone();
    let pid_file_wait = pid_file.clone();

    let task = tokio::spawn(async move {
        run_composer_action_with_root(
            &ctx,
            &ComposerConfigSettings::default(),
            &ComposerAction::Version,
            None,
            Some(paths.data_root()),
            Duration::from_secs(30),
            &SecretRedactor::new(),
            &cancel,
        )
        .await
    });

    // Wait up to 5 s for the grandchild PID file to appear.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !pid_file_wait.is_file() && std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let grandchild_pid: u32 = fs::read_to_string(&pid_file_wait)
        .expect("grandchild pid written")
        .trim()
        .parse()
        .expect("numeric pid");
    assert!(localdev_win::is_pid_alive(grandchild_pid));

    cancel_trigger.cancel();
    let res = task.await.unwrap();
    assert!(matches!(res, Err(ComposerError::Cancelled)));

    // Wait briefly for Windows Job Object teardown and confirm grandchild is gone.
    let exit_deadline = std::time::Instant::now() + Duration::from_secs(3);
    while localdev_win::is_pid_alive(grandchild_pid) && std::time::Instant::now() < exit_deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        !localdev_win::is_pid_alive(grandchild_pid),
        "Grandchild PID {grandchild_pid} survived Composer cancellation!"
    );
}

#[test]
fn managed_config_validates_urls_and_creates_backups() {
    let (_tmp, paths, _) = setup_env();

    let bad_creds = ComposerConfigSettings {
        http_proxy: Some("http://alice:secret@proxy.local:8080".into()),
        ..Default::default()
    };
    assert!(matches!(
        write_managed_composer_config(&paths, &bad_creds),
        Err(ComposerError::Validation(_))
    ));

    let bad_repo = ComposerConfigSettings {
        extra_repositories: vec!["http://insecure.example.com".into()],
        ..Default::default()
    };
    assert!(matches!(
        write_managed_composer_config(&paths, &bad_repo),
        Err(ComposerError::Validation(_))
    ));

    let bad_timeout = ComposerConfigSettings {
        process_timeout_secs: 2,
        ..Default::default()
    };
    assert!(matches!(
        write_managed_composer_config(&paths, &bad_timeout),
        Err(ComposerError::Validation(_))
    ));

    let bad_install = ComposerConfigSettings {
        preferred_install: "tarball".into(),
        ..Default::default()
    };
    assert!(matches!(
        write_managed_composer_config(&paths, &bad_install),
        Err(ComposerError::Validation(_))
    ));

    let valid = ComposerConfigSettings {
        process_timeout_secs: 180,
        extra_repositories: vec!["https://repo.packagist.org".into()],
        ..Default::default()
    };
    let first = write_managed_composer_config(&paths, &valid).unwrap();
    assert!(first.backup_path.is_none());
    assert_eq!(read_managed_composer_config(&paths).unwrap(), valid);

    let updated = ComposerConfigSettings {
        process_timeout_secs: 240,
        ..valid
    };
    let second = write_managed_composer_config(&paths, &updated).unwrap();
    assert!(
        second
            .backup_path
            .as_deref()
            .is_some_and(|p| Path::new(p).is_file())
    );
    assert_eq!(read_managed_composer_config(&paths).unwrap(), updated);
}

#[test]
fn is_newer_version_compares_semver_numerically() {
    assert!(is_newer_version("2.8.12", "2.10.3"));
    assert!(is_newer_version("v2.8.12", "2.9.0"));
    assert!(!is_newer_version("2.10.3", "2.10.3"));
    assert!(!is_newer_version("2.10.3", "2.8.12"));
    assert!(!is_newer_version("invalid", "2.10.3"));
}

#[test]
fn build_execution_context_refuses_without_selected_php() {
    let (_tmp, paths, db) = setup_env();
    let res = build_execution_context(&paths, &db, None, None);
    assert!(matches!(res, Err(ComposerError::NoPhpSelected)));
}

#[test]
fn install_composer_rejects_unverified_mismatch_and_cancelled() {
    let (tmp, paths, db) = setup_env();
    let fake_phar = tmp.path().join("composer.phar");
    fs::write(
        &fake_phar,
        b"#!/usr/bin/env php\n<?php __HALT_COMPILER(); ?>",
    )
    .unwrap();
    let php_ctx = PhpCliSelection {
        runtime_id: Some("php-dummy".into()),
        php_exe: r"C:\nonexistent\php.exe".into(),
        php_cgi_exe: None,
        php_ini: None,
        version: "8.4.0".into(),
        is_nts: true,
        arch: "x64".into(),
        verified: false,
        verified_banner: String::new(),
    };

    // Unverified refused when allow_unverified is false.
    let unverified_req = InstallComposerRequest {
        id: "comp-unverified".into(),
        phar_path: fake_phar.display().to_string(),
        expected_sha384: None,
        signature_path: None,
        public_key_path: None,
        allow_unverified: false,
        notes: None,
    };
    assert!(matches!(
        install_composer_from_phar(
            &paths,
            &db,
            &php_ctx,
            &unverified_req,
            &CancellationToken::new()
        ),
        Err(ComposerError::UnverifiedRefused(_))
    ));

    // Checksum mismatch always refused even if allow_unverified is true.
    let mismatch_req = InstallComposerRequest {
        id: "comp-mismatch".into(),
        phar_path: fake_phar.display().to_string(),
        expected_sha384: Some("f".repeat(96)),
        signature_path: None,
        public_key_path: None,
        allow_unverified: true,
        notes: None,
    };
    assert!(matches!(
        install_composer_from_phar(
            &paths,
            &db,
            &php_ctx,
            &mismatch_req,
            &CancellationToken::new()
        ),
        Err(ComposerError::ChecksumMismatch { .. })
    ));

    // Cancelled token aborts before staging.
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(matches!(
        install_composer_from_phar(&paths, &db, &php_ctx, &unverified_req, &cancelled),
        Err(ComposerError::Cancelled)
    ));
    assert!(
        !paths
            .runtime_composer_dir()
            .join("comp-unverified")
            .exists()
    );
}

#[tokio::test]
async fn real_composer_detection_install_switching_and_execution() {
    let php_exes = find_host_php_exes();
    let phars = find_host_composer_phars();
    if php_exes.is_empty() || phars.is_empty() {
        eprintln!(
            "No host PHP or Composer PHAR found; skipping real-Composer integration assertions."
        );
        return;
    }

    let path_before = std::env::var("PATH").unwrap_or_default();

    // 1. Read-only external detection with real PHP probing.
    let detected = detect_external_composers(Some((&php_exes[0], None)));
    assert!(
        !detected.is_empty(),
        "Expected at least one host composer.phar"
    );
    for inst in &detected {
        assert_eq!(inst.state, ComposerState::DetectedExternal);
        assert!(!inst.is_managed);
        assert!(
            inst.version.is_some(),
            "Expected parsed version for {}",
            inst.phar_path
        );
        assert_eq!(inst.verification_status, VerificationStatus::Unverified);
    }

    // 2. Verify every discovered PHAR works with every discovered host PHP binary.
    for php in &php_exes {
        for phar in &phars {
            let ver = probe_composer_with_php(php, None, phar).unwrap();
            assert!(ver.starts_with("2."), "Unexpected Composer version '{ver}'");
        }
    }

    // 3. Isolated installation, SHA-384 verification, duplicate rejection, and version switching.
    let (tmp, paths, db) = setup_env();
    register_readonly_php_row(&db, "host-php-a", &php_exes[0]);
    let php_ctx = set_default_cli_php(&paths, &db, Some("host-php-a"))
        .unwrap()
        .unwrap();

    let cancel = CancellationToken::new();
    let (digest_a, _) = verify_composer_sha384(&phars[0], None, &cancel).unwrap();
    let req_a = InstallComposerRequest {
        id: "comp-a".into(),
        phar_path: phars[0].display().to_string(),
        expected_sha384: Some(digest_a.actual.clone()),
        signature_path: None,
        public_key_path: None,
        allow_unverified: false,
        notes: Some("Real host PHAR copy in temp DataRoot".into()),
    };
    let inst_a = install_composer_from_phar(&paths, &db, &php_ctx, &req_a, &cancel).unwrap();
    assert_eq!(inst_a.state, ComposerState::Installed);
    assert_eq!(inst_a.verification_status, VerificationStatus::Verified);
    assert!(inst_a.version.is_some());

    // Duplicate installation refused (never overwrites).
    assert!(matches!(
        install_composer_from_phar(&paths, &db, &php_ctx, &req_a, &cancel),
        Err(ComposerError::AlreadyExists(_))
    ));

    // If a second host PHAR exists, install it too and verify reversible switching.
    let second_phar = phars.get(1).unwrap_or(&phars[0]);
    let (digest_b, _) = verify_composer_sha384(second_phar, None, &cancel).unwrap();
    let req_b = InstallComposerRequest {
        id: "comp-b".into(),
        phar_path: second_phar.display().to_string(),
        expected_sha384: Some(digest_b.actual),
        signature_path: None,
        public_key_path: None,
        allow_unverified: false,
        notes: Some("Second isolated Composer version".into()),
    };
    let inst_b = install_composer_from_phar(&paths, &db, &php_ctx, &req_b, &cancel).unwrap();
    assert_eq!(inst_b.state, ComposerState::Installed);

    assert_eq!(
        set_default_composer(&paths, &db, Some("comp-a")).unwrap(),
        Some("comp-a".into())
    );
    assert_eq!(
        set_default_composer(&paths, &db, Some("comp-b")).unwrap(),
        Some("comp-b".into())
    );
    // Both versions remain intact on disk.
    assert!(
        paths
            .runtime_composer_dir()
            .join("comp-a")
            .join("composer.phar")
            .is_file()
    );
    assert!(
        paths
            .runtime_composer_dir()
            .join("comp-b")
            .join("composer.phar")
            .is_file()
    );

    // Switch back to comp-a and build explicit execution context.
    set_default_composer(&paths, &db, Some("comp-a")).unwrap();
    let exec_ctx = build_execution_context(&paths, &db, None, None).unwrap();
    assert_eq!(exec_ctx.composer_id, "comp-a");
    assert_eq!(exec_ctx.php_exe, php_ctx.php_exe);

    // 4. Execute real `composer --version` and `composer validate` on a disposable temp project.
    let cfg = ComposerConfigSettings::default();
    let redactor = SecretRedactor::new();
    redactor.register_secret("super_secret_token_99");

    let ver_res = run_composer_action(
        &exec_ctx,
        &cfg,
        &ComposerAction::Version,
        None,
        Duration::from_secs(15),
        &redactor,
        &cancel,
    )
    .await
    .unwrap();
    assert!(ver_res.succeeded);
    assert_eq!(ver_res.exit_code, Some(0));
    assert!(!ver_res.modified_project);
    assert!(
        ver_res
            .stdout_lines
            .iter()
            .any(|l| l.contains("Composer version"))
    );

    let project_dir = tmp.path().join("disposable-project");
    fs::create_dir_all(&project_dir).unwrap();
    fs::write(
        project_dir.join("composer.json"),
        r#"{
  "name": "localdev/disposable-test",
  "description": "Temporary test project for Phase 3C verification",
  "type": "project",
  "license": "MIT",
  "require": {
    "php": ">=8.2"
  }
}
"#,
    )
    .unwrap();

    let val_res = run_composer_action(
        &exec_ctx,
        &cfg,
        &ComposerAction::Validate,
        Some(&project_dir),
        Duration::from_secs(20),
        &redactor,
        &cancel,
    )
    .await
    .unwrap();
    assert!(
        val_res.succeeded,
        "Expected composer validate to succeed; stderr={:?} stdout={:?}",
        val_res.stderr_lines, val_res.stdout_lines
    );
    assert!(!val_res.modified_project);

    // Invalid package spec is rejected before spawning.
    let bad_req = run_composer_action(
        &exec_ctx,
        &cfg,
        &ComposerAction::Require {
            package: "bad/pkg; whoami".into(),
            dev: false,
        },
        Some(&project_dir),
        Duration::from_secs(10),
        &redactor,
        &cancel,
    )
    .await;
    assert!(matches!(bad_req, Err(ComposerError::Validation(_))));

    // Real `composer diagnose` runs through isolated env (may return non-zero offline).
    let diag_res = run_composer_action(
        &exec_ctx,
        &cfg,
        &ComposerAction::Diagnose,
        None,
        Duration::from_secs(25),
        &redactor,
        &cancel,
    )
    .await
    .unwrap();
    assert!(
        !diag_res.stdout_lines.is_empty() || !diag_res.stderr_lines.is_empty(),
        "Expected diagnostic output from real composer diagnose"
    );

    // Pre-cancelled execution token returns Cancelled immediately.
    let cancel_now = CancellationToken::new();
    cancel_now.cancel();
    let cancelled_res = run_composer_action(
        &exec_ctx,
        &cfg,
        &ComposerAction::Version,
        None,
        Duration::from_secs(10),
        &redactor,
        &cancel_now,
    )
    .await;
    assert!(matches!(cancelled_res, Err(ComposerError::Cancelled)));

    // 5. Switch to a second host PHP version if present, confirming PHP binding follows selection.
    if let Some(php_b) = php_exes.get(1) {
        register_readonly_php_row(&db, "host-php-b", php_b);
        let ctx_b = set_default_cli_php(&paths, &db, Some("host-php-b"))
            .unwrap()
            .unwrap();
        let exec_b = build_execution_context(&paths, &db, None, None).unwrap();
        assert_eq!(exec_b.php_exe, ctx_b.php_exe);
        assert_ne!(exec_b.php_exe, php_ctx.php_exe);
    }

    let path_after = std::env::var("PATH").unwrap_or_default();
    assert_eq!(
        path_before, path_after,
        "Windows PATH must remain untouched"
    );
}

#[test]
fn real_openssl_signature_verifier_validates_and_rejects_with_ephemeral_test_key() {
    let Some(php_exe) = find_host_php_exes().into_iter().next() else {
        eprintln!("No host PHP found; skipping OpenSSL signature verifier test.");
        return;
    };

    let tmp = tempfile::tempdir().unwrap();
    let phar = tmp.path().join("composer.phar");
    let sig_ok = tmp.path().join("ok.sig");
    let sig_bad = tmp.path().join("bad.sig");
    let pub_pem = tmp.path().join("test_pub.pem");
    fs::write(&phar, b"#!/usr/bin/env php\n<?php __HALT_COMPILER(); ?>").unwrap();

    // Generate an ephemeral synthetic RSA keypair ONLY to test our OpenSSL verification code path.
    // This is NOT Composer's official public key (never invented/embedded).
    let openssl_cnf = php_exe
        .parent()
        .map(|d| d.join("extras").join("ssl").join("openssl.cnf"))
        .filter(|p| p.is_file());
    let gen_script = r#"
if (!extension_loaded('openssl')) { echo 'NO_OPENSSL'; exit(0); }
$opts = ['private_key_bits' => 2048, 'private_key_type' => OPENSSL_KEYTYPE_RSA];
if (!empty($argv[5]) && is_file($argv[5])) { $opts['config'] = $argv[5]; }
$res = openssl_pkey_new($opts);
if ($res === false) { echo 'NO_OPENSSL'; exit(0); }
$details = openssl_pkey_get_details($res);
file_put_contents($argv[2], $details['key']);
$data = file_get_contents($argv[1]);
openssl_sign($data, $sig, $res, OPENSSL_ALGO_SHA384);
file_put_contents($argv[3], base64_encode($sig));
file_put_contents($argv[4], base64_encode(strrev($sig)));
echo 'GENERATED';
"#;
    let output = std::process::Command::new(&php_exe)
        .arg("-r")
        .arg(gen_script)
        .arg("--")
        .arg(&phar)
        .arg(&pub_pem)
        .arg(&sig_ok)
        .arg(&sig_bad)
        .arg(
            openssl_cnf
                .as_deref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        )
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !stdout.contains("GENERATED") {
        eprintln!("Host PHP OpenSSL keygen unavailable; skipping OpenSSL test.");
        return;
    }

    let ok_res =
        verify_composer_signature(Some(&php_exe), None, &phar, Some(&sig_ok), Some(&pub_pem))
            .unwrap();
    assert!(ok_res.verified);
    assert_eq!(ok_res.format, SignatureFormat::OpenSslSig);

    let bad_res =
        verify_composer_signature(Some(&php_exe), None, &phar, Some(&sig_bad), Some(&pub_pem));
    assert!(matches!(bad_res, Err(ComposerError::SignatureInvalid(_))));
}

#[test]
fn create_project_validation_blocks_unsafe_targets_and_bad_options() {
    let (tmp, paths, _) = setup_env();

    // Valid new directory and nested directory inside `<DataRoot>\projects\` pass.
    let ok_new = paths.default_projects_dir().join("fresh-app");
    let resolved = validate_create_project_target(&ok_new, Some(paths.data_root())).unwrap();
    assert!(resolved.ends_with("fresh-app"));

    let ok_nested = paths
        .default_projects_dir()
        .join("team-a")
        .join("nested-app");
    assert!(validate_create_project_target(&ok_nested, Some(paths.data_root())).is_ok());

    // Existing empty directory inside `<DataRoot>\projects\` passes.
    let ok_empty = paths.default_projects_dir().join("empty-app");
    fs::create_dir_all(&ok_empty).unwrap();
    assert!(validate_create_project_target(&ok_empty, Some(paths.data_root())).is_ok());

    // Existing non-empty directory MUST be refused (never overwrite files!).
    let non_empty = paths.default_projects_dir().join("existing-app");
    fs::create_dir_all(&non_empty).unwrap();
    fs::write(non_empty.join("index.php"), "<?php echo 'keep me';").unwrap();
    assert!(matches!(
        validate_create_project_target(&non_empty, Some(paths.data_root())),
        Err(ComposerError::UnsafeProjectDir(msg)) if msg.contains("non-empty")
    ));
    assert_eq!(
        fs::read_to_string(non_empty.join("index.php")).unwrap(),
        "<?php echo 'keep me';"
    );

    // File path (not directory) refused.
    let file_target = non_empty.join("index.php");
    assert!(matches!(
        validate_create_project_target(&file_target, Some(paths.data_root())),
        Err(ComposerError::UnsafeProjectDir(_))
    ));

    // DataRoot itself, `projects` root itself, internal subdirs, `www`, and outside dirs refused.
    for bad_internal in [
        paths.data_root().to_path_buf(),
        paths.default_projects_dir(),
        paths.data_root().join("runtimes").join("bad-proj"),
        paths.mysql_data_dir().join("bad-proj"),
        paths.backups_dir().join("bad-proj"),
        paths.apache_logs_dir().join("bad-proj"),
        paths.config_apache_dir().join("bad-proj"),
        paths.cache_composer_dir().join("bad-proj"),
        paths.apache_htdocs_dir().join("bad-proj"),
        tmp.path().join("outside-projects").join("fresh-app"),
    ] {
        assert!(
            matches!(
                validate_create_project_target(&bad_internal, Some(paths.data_root())),
                Err(ComposerError::UnsafeProjectDir(_))
            ),
            "Expected UnsafeProjectDir for {}",
            bad_internal.display()
        );
    }

    // Drive roots, system dirs, relative paths, and parent traversal refused.
    for bad in [
        Path::new(r"C:\"),
        Path::new(r"C:\Windows\System32\proj"),
        Path::new(r"C:\Program Files\proj"),
        Path::new(r"C:\ProgramData\proj"),
        Path::new("relative/proj"),
    ] {
        assert!(
            matches!(
                validate_create_project_target(bad, Some(paths.data_root())),
                Err(ComposerError::UnsafeProjectDir(_))
            ),
            "Expected UnsafeProjectDir for {}",
            bad.display()
        );
    }
    let traversal = paths
        .default_projects_dir()
        .join("..")
        .join("config")
        .join("escape");
    assert!(matches!(
        validate_create_project_target(&traversal, Some(paths.data_root())),
        Err(ComposerError::UnsafeProjectDir(_))
    ));

    // Stability & version constraint allow-lists.
    assert_eq!(validate_stability("stable").unwrap(), "stable");
    assert_eq!(validate_stability("rc").unwrap(), "RC");
    assert_eq!(validate_stability("beta").unwrap(), "beta");
    assert_eq!(validate_stability("alpha").unwrap(), "alpha");
    assert_eq!(validate_stability("dev").unwrap(), "dev");
    assert!(validate_stability("nightly").is_err());
    assert!(validate_stability("stable;calc").is_err());

    assert_eq!(validate_version_constraint("^12.0").unwrap(), "^12.0");
    assert_eq!(validate_version_constraint("11.*").unwrap(), "11.*");
    assert!(validate_version_constraint("--prefer-source").is_err());
    assert!(validate_version_constraint("^12.0 && whoami").is_err());

    // Direct argv builder emits safe, shell-free arguments.
    let ctx = ComposerExecutionContext {
        php_runtime_id: "php-8.4".into(),
        php_exe: r"C:\LocalDev\runtimes\php\php-8.4\php.exe".into(),
        php_ini: None,
        php_version: "8.4.0".into(),
        composer_id: "comp-2.10".into(),
        composer_phar: r"C:\LocalDev\runtimes\composer\comp-2.10\composer.phar".into(),
        composer_version: "2.10.3".into(),
        composer_home: r"C:\LocalDev\config\composer".into(),
        composer_cache_dir: r"C:\LocalDev\cache\composer".into(),
    };
    let action = ComposerAction::CreateProject {
        package: "laravel/laravel".into(),
        target_dir: ok_new.display().to_string(),
        version: Some("^12.0".into()),
        stability: Some("rc".into()),
        prefer_dist: true,
    };
    assert!(action.is_project_modifying());
    assert!(!action.requires_project_dir());
    let (label, args) = build_composer_args(&ctx, &action).unwrap();
    assert_eq!(label, "create-project");
    assert_eq!(args[1], "create-project");
    assert_eq!(args[2], "--prefer-dist");
    assert_eq!(args[3], "--stability=RC");
    assert_eq!(args[4], "laravel/laravel");
    assert_eq!(args[6], "^12.0");
    assert!(args.contains(&"--no-interaction".to_string()));
    assert!(args.contains(&"--no-ansi".to_string()));

    // Double version specification (both package:^11 and version:^12) rejected.
    let double_ver = ComposerAction::CreateProject {
        package: "laravel/laravel:^11.0".into(),
        target_dir: ok_new.display().to_string(),
        version: Some("^12.0".into()),
        stability: None,
        prefer_dist: true,
    };
    assert!(build_composer_args(&ctx, &double_ver).is_err());
}

#[tokio::test]
async fn real_composer_create_project_guards_existing_files_and_data_root() {
    let php_exes = find_host_php_exes();
    let phars = find_host_composer_phars();
    if php_exes.is_empty() || phars.is_empty() {
        eprintln!("No host PHP or Composer PHAR found; skipping create-project test.");
        return;
    }

    let (tmp, paths, db) = setup_env();
    register_readonly_php_row(&db, "host-php-cp", &php_exes[0]);
    let php_ctx = set_default_cli_php(&paths, &db, Some("host-php-cp"))
        .unwrap()
        .unwrap();
    let cancel = CancellationToken::new();
    let (digest, _) = verify_composer_sha384(&phars[0], None, &cancel).unwrap();
    let req = InstallComposerRequest {
        id: "comp-cp".into(),
        phar_path: phars[0].display().to_string(),
        expected_sha384: Some(digest.actual),
        signature_path: None,
        public_key_path: None,
        allow_unverified: false,
        notes: None,
    };
    install_composer_from_phar(&paths, &db, &php_ctx, &req, &cancel).unwrap();
    set_default_composer(&paths, &db, Some("comp-cp")).unwrap();
    let exec_ctx = build_execution_context(&paths, &db, None, None).unwrap();
    let cfg = ComposerConfigSettings::default();
    let redactor = SecretRedactor::new();

    // Non-empty project dir is rejected BEFORE spawning composer.phar.
    let existing = tmp.path().join("existing-user-project");
    fs::create_dir_all(&existing).unwrap();
    fs::write(existing.join("important.txt"), "do not touch").unwrap();
    let refused_non_empty = run_composer_action_with_root(
        &exec_ctx,
        &cfg,
        &ComposerAction::CreateProject {
            package: "laravel/laravel".into(),
            target_dir: existing.display().to_string(),
            version: None,
            stability: None,
            prefer_dist: true,
        },
        None,
        Some(paths.data_root()),
        Duration::from_secs(10),
        &redactor,
        &cancel,
    )
    .await;
    assert!(matches!(
        refused_non_empty,
        Err(ComposerError::UnsafeProjectDir(_))
    ));
    assert_eq!(
        fs::read_to_string(existing.join("important.txt")).unwrap(),
        "do not touch"
    );

    // Target inside DataRoot is rejected BEFORE spawning composer.phar.
    let inside_root = paths.data_root().join("config").join("sneaky");
    let refused_data_root = run_composer_action_with_root(
        &exec_ctx,
        &cfg,
        &ComposerAction::CreateProject {
            package: "laravel/laravel".into(),
            target_dir: inside_root.display().to_string(),
            version: None,
            stability: None,
            prefer_dist: true,
        },
        None,
        Some(paths.data_root()),
        Duration::from_secs(10),
        &redactor,
        &cancel,
    )
    .await;
    assert!(matches!(
        refused_data_root,
        Err(ComposerError::UnsafeProjectDir(_))
    ));
    assert!(!inside_root.exists());
}
