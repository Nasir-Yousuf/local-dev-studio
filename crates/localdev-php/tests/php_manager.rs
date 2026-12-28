use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use localdev_core::{MetadataDb, StoragePaths};
use localdev_php::{
    ExtensionToggle, PhpError, apply_ini_edits, detect_external_php_installations,
    ensure_managed_ini_from_template, parse_ini_directives, probe_php_binary, set_default_cli_php,
    update_managed_php_ini, validate_extension_dll_compatibility, validate_php_installation,
};

fn setup_env() -> (tempfile::TempDir, StoragePaths, MetadataDb) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
    (tmp, paths, db)
}

#[test]
fn apply_ini_edits_preserves_comments_sections_crlf_and_unrelated_keys() {
    let original = concat!(
        "[PHP]\r\n",
        "; Keep this comment verbatim\r\n",
        "memory_limit = 128M\r\n",
        ";upload_max_filesize = 2M\r\n",
        "custom_unrelated = stay_here\r\n",
        ";extension=intl\r\n",
        "extension=curl\r\n"
    );

    let mut directives = BTreeMap::new();
    directives.insert("memory_limit".into(), "512M".into());
    directives.insert("upload_max_filesize".into(), "64M".into());
    let toggles = vec![
        ExtensionToggle {
            name: "intl".into(),
            enabled: true,
        },
        ExtensionToggle {
            name: "curl".into(),
            enabled: false,
        },
    ];

    let updated = apply_ini_edits(original, &directives, &toggles).unwrap();
    assert!(updated.contains("\r\n"));
    assert!(updated.contains("; Keep this comment verbatim\r\n"));
    assert!(updated.contains("custom_unrelated = stay_here\r\n"));
    assert!(updated.contains("memory_limit = 512M\r\n"));
    assert!(updated.contains("upload_max_filesize = 64M\r\n"));
    assert!(updated.contains("extension=intl\r\n"));
    assert!(updated.contains(";extension=curl\r\n"));

    let parsed = parse_ini_directives(&updated, &["memory_limit", "upload_max_filesize"]);
    assert_eq!(parsed.get("memory_limit").map(String::as_str), Some("512M"));
    assert_eq!(
        parsed.get("upload_max_filesize").map(String::as_str),
        Some("64M")
    );
}

#[test]
fn apply_ini_edits_rejects_disallowed_keys_and_crlf_injection() {
    let mut bad_key = BTreeMap::new();
    bad_key.insert("auto_prepend_file".into(), "evil.php".into());
    assert!(matches!(
        apply_ini_edits("", &bad_key, &[]),
        Err(PhpError::Config(_))
    ));

    let mut bad_val = BTreeMap::new();
    bad_val.insert("memory_limit".into(), "128M\nextension=evil".into());
    assert!(matches!(
        apply_ini_edits("", &bad_val, &[]),
        Err(PhpError::Config(_))
    ));
}

#[test]
fn ensure_managed_ini_never_overwrites_existing_file() {
    let (tmp, paths, _) = setup_env();
    let install_dir = tmp.path().join("php-inst");
    fs::create_dir_all(&install_dir).unwrap();
    fs::write(
        install_dir.join("php.ini-development"),
        "memory_limit = 128M\n",
    )
    .unwrap();

    let created = ensure_managed_ini_from_template(&paths, "php-test", &install_dir).unwrap();
    assert!(created.is_file());
    fs::write(&created, "memory_limit = 256M ; user edit\n").unwrap();

    let second = ensure_managed_ini_from_template(&paths, "php-test", &install_dir).unwrap();
    assert_eq!(second, created);
    assert!(fs::read_to_string(&created).unwrap().contains("user edit"));
}

#[test]
fn refuses_to_modify_external_php_ini_and_invalid_binary() {
    let (tmp, paths, _) = setup_env();
    let external_ini = tmp.path().join("xampp-php.ini");
    fs::write(&external_ini, "memory_limit = 128M\n").unwrap();

    let res = update_managed_php_ini(
        &paths,
        "ext",
        Path::new(r"C:\nonexistent\php.exe"),
        &external_ini,
        &BTreeMap::new(),
        &[],
    );
    assert!(matches!(res, Err(PhpError::ExternalModificationRefused(_))));

    let bad_probe = probe_php_binary(
        Path::new(r"C:\nonexistent\php.exe"),
        false,
        None,
        "test",
        None,
    );
    assert!(matches!(bad_probe, Err(PhpError::InvalidInstallation(_))));
}

#[test]
fn cli_selection_preserves_windows_path_and_rejects_missing_runtime() {
    let (_tmp, paths, db) = setup_env();
    let path_before = std::env::var("PATH").unwrap_or_default();

    let err = set_default_cli_php(&paths, &db, Some("nonexistent-php"));
    assert!(matches!(err, Err(PhpError::NotFound(_))));

    let cleared = set_default_cli_php(&paths, &db, None).unwrap();
    assert!(cleared.is_none());

    let path_after = std::env::var("PATH").unwrap_or_default();
    assert_eq!(
        path_before, path_after,
        "Windows PATH must never be mutated"
    );
}

#[test]
fn real_external_php_detection_validation_and_ini_rollback() {
    let externals = detect_external_php_installations();
    if externals.is_empty() {
        eprintln!("No external PHP found on host; skipping real-PHP assertions.");
        return;
    }

    let php = &externals[0];
    assert!(!php.version.is_empty());
    assert!(!php.is_managed);
    assert_eq!(php.arch, "x64");

    let report = validate_php_installation(php);
    assert!(report.is_x64);
    assert!(!report.laravel_extensions.is_empty());
    // External XAMPP/Laragon installs on this workstation are TS (ZTS=1).
    if php.thread_safe {
        assert!(!report.is_nts);
        assert!(report.warnings.iter().any(|w| w.contains("Thread Safe")));
    }

    // Check real PE header compatibility on an existing DLL inside extension_dir.
    if let Some(ref ext_dir) = php.extension_dir {
        let ext_path = PathBuf::from(ext_dir);
        if let Some(dll_name) = php.available_extension_dlls.first() {
            let dll_path = ext_path.join(dll_name);
            validate_extension_dll_compatibility(php, &dll_path).unwrap();
        }
        // DLL outside this build's extension_dir must be refused.
        let outside = std::env::temp_dir().join("outside_fake.dll");
        assert!(matches!(
            validate_extension_dll_compatibility(php, &outside),
            Err(PhpError::ExtensionIncompatible(_))
        ));
    }

    // Test real php.exe validation, backup creation, and rollback using a disposable managed ini.
    let (_tmp, paths, _) = setup_env();
    let managed_dir = paths.config_php_dir().join("real-probe");
    fs::create_dir_all(&managed_dir).unwrap();
    let managed_ini = managed_dir.join("php.ini");
    let ext_dir_line = php
        .extension_dir
        .as_deref()
        .map(|d| format!("extension_dir = \"{}\"\n", d.replace('\\', "/")))
        .unwrap_or_default();
    fs::write(
        &managed_ini,
        format!("; test comment\n{ext_dir_line}memory_limit = 128M\n"),
    )
    .unwrap();

    let mut directives = BTreeMap::new();
    directives.insert("memory_limit".into(), "256M".into());
    let ok = update_managed_php_ini(
        &paths,
        "real-probe",
        Path::new(&php.executable_path),
        &managed_ini,
        &directives,
        &[],
    )
    .unwrap();
    assert!(
        ok.backup_path
            .as_deref()
            .is_some_and(|p| Path::new(p).is_file())
    );
    let content_after = fs::read_to_string(&managed_ini).unwrap();
    assert!(content_after.contains("memory_limit = 256M"));
    assert!(content_after.contains("; test comment"));

    // Enabling a nonexistent extension must fail php.exe validation AND leave php.ini unchanged.
    let bad_ext = vec![ExtensionToggle {
        name: "localdev_nonexistent_ext_xyz".into(),
        enabled: true,
    }];
    let err = update_managed_php_ini(
        &paths,
        "real-probe",
        Path::new(&php.executable_path),
        &managed_ini,
        &BTreeMap::new(),
        &bad_ext,
    );
    assert!(matches!(err, Err(PhpError::ValidationFailed(_))));
    assert_eq!(fs::read_to_string(&managed_ini).unwrap(), content_after);
    assert!(!managed_ini.with_extension("ini.localdev.tmp").exists());
}
