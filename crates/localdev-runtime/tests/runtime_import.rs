use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use localdev_core::{MetadataDb, RuntimeDbRow, StoragePaths};
use localdev_runtime::{
    ChecksumAlgorithm, DistributionSource, ExtractionLimits, ImportRuntimeRequest, InstallStatus,
    RUNTIME_MARKER_FILENAME, RuntimeArch, RuntimeError, RuntimeKind, RuntimeMetadata,
    SignatureFormat, VerificationStatus, compute_file_hash, detect_downloaded_archives,
    discover_runtimes_from_disk, extract_zip_securely, import_runtime_archive,
    list_registered_runtimes, recover_interrupted_imports, remove_managed_runtime,
    validate_runtime_installation,
};
use tokio_util::sync::CancellationToken;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn setup_env() -> (tempfile::TempDir, StoragePaths, MetadataDb) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
    (tmp, paths, db)
}

fn write_zip(path: &Path, entries: &[(&str, &[u8], Option<u32>)]) {
    let file = File::create(path).unwrap();
    let mut writer = ZipWriter::new(file);
    for (name, content, unix_mode) in entries {
        if let Some(mode) = unix_mode
            && (mode & 0o170000) == 0o120000
        {
            let target = String::from_utf8_lossy(content);
            writer
                .add_symlink(*name, target.as_ref(), SimpleFileOptions::default())
                .unwrap();
            continue;
        }
        let mut opts = SimpleFileOptions::default();
        if let Some(mode) = unix_mode {
            opts = opts.unix_permissions(*mode);
        }
        writer.start_file(*name, opts).unwrap();
        writer.write_all(content).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn imports_valid_verified_zip_validates_and_removes_safely() {
    let (tmp, paths, db) = setup_env();
    let archive = tmp.path().join("php-8.4.1-nts-Win32-vs17-x64.zip");
    write_zip(
        &archive,
        &[
            ("php.exe", b"placeholder-not-executed", None),
            ("ext/php_mbstring.dll", b"placeholder-dll", None),
        ],
    );
    let cancel = CancellationToken::new();
    let sha256 = compute_file_hash(&archive, ChecksumAlgorithm::Sha256, &cancel).unwrap();

    let req = ImportRuntimeRequest {
        id: "php-8.4.1-nts".into(),
        kind: RuntimeKind::Php,
        version: "8.4.1".into(),
        arch: RuntimeArch::X64,
        archive_path: archive.display().to_string(),
        signature_path: None,
        checksum_algorithm: ChecksumAlgorithm::Sha256,
        expected_checksum: Some(sha256.clone()),
        allow_unverified: false,
        required_relative_files: vec!["php.exe".into()],
        notes: Some("test import".into()),
        source: DistributionSource::OfficialGuide,
    };

    let meta =
        import_runtime_archive(&paths, &db, &req, &ExtractionLimits::default(), &cancel).unwrap();
    assert_eq!(meta.install_status, InstallStatus::Installed);
    assert_eq!(meta.verification_status, VerificationStatus::Verified);
    assert_eq!(meta.checksum.actual, sha256);
    assert_eq!(list_registered_runtimes(&db).unwrap().len(), 1);

    let report = validate_runtime_installation(&paths, &db, "php-8.4.1-nts").unwrap();
    assert!(report.valid, "{:?}", report.issues);

    // Duplicate ID must be refused and preserve existing installation.
    let dup = import_runtime_archive(&paths, &db, &req, &ExtractionLimits::default(), &cancel);
    assert!(matches!(dup, Err(RuntimeError::AlreadyExists(_))));
    assert!(
        paths
            .runtime_php_dir()
            .join("php-8.4.1-nts")
            .join("php.exe")
            .is_file()
    );

    // Safe removal removes managed runtime and leaves data_root intact.
    remove_managed_runtime(&paths, &db, "php-8.4.1-nts").unwrap();
    assert!(!paths.runtime_php_dir().join("php-8.4.1-nts").exists());
    assert!(list_registered_runtimes(&db).unwrap().is_empty());
}

#[test]
fn imports_valid_phar_archive_with_magic_stub() {
    let (tmp, paths, db) = setup_env();
    let phar = tmp.path().join("composer.phar");
    fs::write(&phar, b"#!/usr/bin/env php\n<?php __HALT_COMPILER(); ?>\n").unwrap();
    let cancel = CancellationToken::new();
    let sha384 = compute_file_hash(&phar, ChecksumAlgorithm::Sha384, &cancel).unwrap();

    let req = ImportRuntimeRequest {
        id: "composer-2.8.12".into(),
        kind: RuntimeKind::Composer,
        version: "2.8.12".into(),
        arch: RuntimeArch::X64,
        archive_path: phar.display().to_string(),
        signature_path: None,
        checksum_algorithm: ChecksumAlgorithm::Sha384,
        expected_checksum: Some(sha384),
        allow_unverified: false,
        required_relative_files: vec!["composer.phar".into()],
        notes: None,
        source: DistributionSource::OfficialGuide,
    };

    let meta =
        import_runtime_archive(&paths, &db, &req, &ExtractionLimits::default(), &cancel).unwrap();
    assert_eq!(meta.verification_status, VerificationStatus::Verified);
    assert!(
        paths
            .runtime_composer_dir()
            .join("composer-2.8.12")
            .join("composer.phar")
            .is_file()
    );
}

#[test]
fn rejects_checksum_mismatch_even_with_allow_unverified_and_refuses_missing_checksum() {
    let (tmp, paths, db) = setup_env();
    let archive = tmp.path().join("sample.zip");
    write_zip(&archive, &[("a.txt", b"hello", None)]);
    let cancel = CancellationToken::new();

    // Missing checksum without explicit override -> refused.
    let no_hash = ImportRuntimeRequest {
        id: "php-unv".into(),
        kind: RuntimeKind::Php,
        version: "8.4.0".into(),
        arch: RuntimeArch::X64,
        archive_path: archive.display().to_string(),
        signature_path: None,
        checksum_algorithm: ChecksumAlgorithm::Sha256,
        expected_checksum: None,
        allow_unverified: false,
        required_relative_files: vec![],
        notes: None,
        source: DistributionSource::LocalImport,
    };
    assert!(matches!(
        import_runtime_archive(&paths, &db, &no_hash, &ExtractionLimits::default(), &cancel),
        Err(RuntimeError::UnverifiedRefused(_))
    ));

    // Wrong checksum -> ALWAYS refused even if allow_unverified = true!
    let mut bad_hash = no_hash.clone();
    bad_hash.expected_checksum = Some("f".repeat(64));
    bad_hash.allow_unverified = true;
    assert!(matches!(
        import_runtime_archive(
            &paths,
            &db,
            &bad_hash,
            &ExtractionLimits::default(),
            &cancel
        ),
        Err(RuntimeError::ChecksumMismatch { .. })
    ));

    // Explicit allow_unverified with no checksum succeeds and records Unverified honestly.
    let mut explicit_ok = no_hash;
    explicit_ok.allow_unverified = true;
    let meta = import_runtime_archive(
        &paths,
        &db,
        &explicit_ok,
        &ExtractionLimits::default(),
        &cancel,
    )
    .unwrap();
    assert_eq!(meta.verification_status, VerificationStatus::Unverified);
    assert_eq!(meta.signature.format, SignatureFormat::None);
}

#[test]
fn rejects_invalid_non_zip_archive() {
    let (tmp, paths, db) = setup_env();
    let fake = tmp.path().join("httpd.zip");
    fs::write(&fake, b"not a real archive").unwrap();
    let cancel = CancellationToken::new();
    let req = ImportRuntimeRequest {
        id: "apache-bad".into(),
        kind: RuntimeKind::Apache,
        version: "2.4.71".into(),
        arch: RuntimeArch::X64,
        archive_path: fake.display().to_string(),
        signature_path: None,
        checksum_algorithm: ChecksumAlgorithm::Sha256,
        expected_checksum: None,
        allow_unverified: true,
        required_relative_files: vec![],
        notes: None,
        source: DistributionSource::LocalImport,
    };
    assert!(matches!(
        import_runtime_archive(&paths, &db, &req, &ExtractionLimits::default(), &cancel),
        Err(RuntimeError::InvalidArchive(_))
    ));
}

#[test]
fn blocks_zip_slip_absolute_ads_reserved_symlinks_and_case_duplicates() {
    let tmp = tempfile::tempdir().unwrap();
    let cancel = CancellationToken::new();
    let limits = ExtractionLimits::default();

    type ZipEntry<'a> = (&'a str, &'a [u8], Option<u32>);
    let bad_cases: Vec<(&str, Vec<ZipEntry<'_>>)> = vec![
        ("traversal", vec![("../escape.txt", b"x", None)]),
        (
            "nested-traversal",
            vec![("sub/../../escape.txt", b"x", None)],
        ),
        ("absolute-slash", vec![("/Windows/evil.dll", b"x", None)]),
        ("drive-letter", vec![("C:/evil.dll", b"x", None)]),
        ("ntfs-ads", vec![("file.txt:hidden", b"x", None)]),
        ("reserved-con", vec![("CON.txt", b"x", None)]),
        ("symlink", vec![("link", b"../target", Some(0o120777))]),
        (
            "case-dup",
            vec![("Readme.txt", b"a", None), ("readme.txt", b"b", None)],
        ),
    ];

    for (label, entries) in bad_cases {
        let zip_path = tmp.path().join(format!("{label}.zip"));
        write_zip(&zip_path, &entries);
        let dest = tmp.path().join(format!("out-{label}"));
        let res = extract_zip_securely(&zip_path, &dest, &limits, &cancel);
        assert!(
            matches!(res, Err(RuntimeError::SecurityViolation(_))),
            "case '{label}' should be blocked as SecurityViolation, got: {res:?}"
        );
    }
}

#[test]
fn blocks_archive_bombs_file_count_and_size_limits() {
    let tmp = tempfile::tempdir().unwrap();
    let cancel = CancellationToken::new();

    // 1. Ratio bomb: 2 MiB of zeros compresses dramatically (> 100:1).
    let bomb = tmp.path().join("bomb.zip");
    let zeros = vec![0u8; 2 * 1024 * 1024];
    write_zip(&bomb, &[("zeros.bin", &zeros, None)]);
    let err = extract_zip_securely(
        &bomb,
        &tmp.path().join("out-bomb"),
        &ExtractionLimits::default(),
        &cancel,
    );
    assert!(
        matches!(err, Err(RuntimeError::LimitExceeded(_))),
        "{err:?}"
    );

    // 2. Max files limit.
    let many = tmp.path().join("many.zip");
    write_zip(
        &many,
        &[
            ("1.txt", b"1", None),
            ("2.txt", b"2", None),
            ("3.txt", b"3", None),
        ],
    );
    let tight = ExtractionLimits {
        max_files: 2,
        ..Default::default()
    };
    let err2 = extract_zip_securely(&many, &tmp.path().join("out-many"), &tight, &cancel);
    assert!(matches!(err2, Err(RuntimeError::LimitExceeded(_))));

    // 3. Total extracted bytes limit.
    let big = tmp.path().join("big.zip");
    write_zip(
        &big,
        &[
            ("a.bin", b"0123456789", None),
            ("b.bin", b"0123456789", None),
        ],
    );
    let tight_bytes = ExtractionLimits {
        max_total_bytes: 15,
        ..Default::default()
    };
    let err3 = extract_zip_securely(&big, &tmp.path().join("out-big"), &tight_bytes, &cancel);
    assert!(matches!(err3, Err(RuntimeError::LimitExceeded(_))));
}

#[test]
fn cancellation_aborts_import_cleanly_without_leaving_runtime_or_staging() {
    let (tmp, paths, db) = setup_env();
    let archive = tmp.path().join("cancel.zip");
    write_zip(&archive, &[("a.txt", b"hello", None)]);

    let cancel = CancellationToken::new();
    cancel.cancel();

    let req = ImportRuntimeRequest {
        id: "php-cancelled".into(),
        kind: RuntimeKind::Php,
        version: "8.4.1".into(),
        arch: RuntimeArch::X64,
        archive_path: archive.display().to_string(),
        signature_path: None,
        checksum_algorithm: ChecksumAlgorithm::Sha256,
        expected_checksum: None,
        allow_unverified: true,
        required_relative_files: vec![],
        notes: None,
        source: DistributionSource::LocalImport,
    };

    let err = import_runtime_archive(&paths, &db, &req, &ExtractionLimits::default(), &cancel);
    assert!(matches!(err, Err(RuntimeError::Cancelled)));
    assert!(!paths.runtime_php_dir().join("php-cancelled").exists());
    assert!(list_registered_runtimes(&db).unwrap().is_empty());
}

#[test]
fn recovers_interrupted_imports_and_rediscovers_disk_markers() {
    let (tmp, paths, db) = setup_env();

    // Seed an orphaned staging dir + a stuck SQLite staging row.
    let orphan_stage = paths.cache_staging_dir().join("stale-uuid");
    fs::create_dir_all(&orphan_stage).unwrap();
    fs::write(orphan_stage.join("partial.bin"), b"partial").unwrap();

    let stuck_meta = RuntimeMetadata {
        schema: 1,
        id: "mysql-stuck".into(),
        kind: RuntimeKind::Mysql,
        version: "8.4.3".into(),
        arch: RuntimeArch::X64,
        os: "windows".into(),
        source: DistributionSource::OfficialGuide,
        install_dir: paths
            .runtime_mysql_dir()
            .join("mysql-stuck")
            .display()
            .to_string(),
        import_source_filename: Some("mysql.zip".into()),
        checksum: localdev_runtime::ChecksumInfo {
            algorithm: ChecksumAlgorithm::Sha256,
            expected: None,
            actual: "0".repeat(64),
            matched: None,
        },
        signature: localdev_runtime::SignatureInfo {
            format: SignatureFormat::None,
            signature_path: None,
            verified: false,
            note: "none".into(),
        },
        install_status: InstallStatus::Staging,
        verification_status: VerificationStatus::Unverified,
        created_at: "2026-12-28T00:00:00Z".into(),
        verified_at: None,
        notes: None,
    };
    db.upsert_runtime(&RuntimeDbRow {
        id: stuck_meta.id.clone(),
        kind: "mysql".into(),
        version: "8.4.3".into(),
        source: "managed".into(),
        install_path: stuck_meta.install_dir.clone(),
        sha256: None,
        verified_at: None,
        is_default: false,
        created_at: stuck_meta.created_at.clone(),
        metadata_json: Some(serde_json::to_string(&stuck_meta).unwrap()),
        install_status: "staging".into(),
        verification_status: "unverified".into(),
        arch: "x64".into(),
    })
    .unwrap();

    let recovery = recover_interrupted_imports(&paths, &db).unwrap();
    assert_eq!(recovery.staging_dirs_cleaned, 1);
    assert_eq!(recovery.interrupted_rows_marked, 1);
    assert!(!orphan_stage.exists());
    let listed = list_registered_runtimes(&db).unwrap();
    assert_eq!(listed[0].install_status, InstallStatus::Interrupted);

    // Import a valid runtime, then wipe metadata DB and confirm disk rediscovery restores it.
    let archive = tmp.path().join("ok.zip");
    write_zip(&archive, &[("ok.txt", b"ok", None)]);
    let cancel = CancellationToken::new();
    let req = ImportRuntimeRequest {
        id: "php-disk-1".into(),
        kind: RuntimeKind::Php,
        version: "8.4.2".into(),
        arch: RuntimeArch::X64,
        archive_path: archive.display().to_string(),
        signature_path: None,
        checksum_algorithm: ChecksumAlgorithm::Sha256,
        expected_checksum: None,
        allow_unverified: true,
        required_relative_files: vec![],
        notes: None,
        source: DistributionSource::LocalImport,
    };
    import_runtime_archive(&paths, &db, &req, &ExtractionLimits::default(), &cancel).unwrap();

    let fresh_db = MetadataDb::open_in_memory().unwrap();
    let found = discover_runtimes_from_disk(&paths, &fresh_db).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "php-disk-1");
}

#[test]
fn refuses_removing_external_or_unmarked_runtimes() {
    let (tmp, paths, db) = setup_env();
    let ext_dir = tmp.path().join("xampp-php");
    fs::create_dir_all(&ext_dir).unwrap();
    fs::write(ext_dir.join("php.exe"), b"external").unwrap();

    let ext_meta = RuntimeMetadata {
        schema: 1,
        id: "ext-php".into(),
        kind: RuntimeKind::Php,
        version: "8.2.12".into(),
        arch: RuntimeArch::X64,
        os: "windows".into(),
        source: DistributionSource::ExternalDetected,
        install_dir: ext_dir.display().to_string(),
        import_source_filename: None,
        checksum: localdev_runtime::ChecksumInfo {
            algorithm: ChecksumAlgorithm::Sha256,
            expected: None,
            actual: "0".repeat(64),
            matched: None,
        },
        signature: localdev_runtime::SignatureInfo {
            format: SignatureFormat::None,
            signature_path: None,
            verified: false,
            note: "external".into(),
        },
        install_status: InstallStatus::Installed,
        verification_status: VerificationStatus::Unverified,
        created_at: "2026-12-28T00:00:00Z".into(),
        verified_at: None,
        notes: None,
    };
    db.upsert_runtime(&RuntimeDbRow {
        id: "ext-php".into(),
        kind: "php".into(),
        version: "8.2.12".into(),
        source: "external".into(),
        install_path: ext_meta.install_dir.clone(),
        sha256: None,
        verified_at: None,
        is_default: false,
        created_at: ext_meta.created_at.clone(),
        metadata_json: Some(serde_json::to_string(&ext_meta).unwrap()),
        install_status: "installed".into(),
        verification_status: "unverified".into(),
        arch: "x64".into(),
    })
    .unwrap();

    assert!(matches!(
        remove_managed_runtime(&paths, &db, "ext-php"),
        Err(RuntimeError::RemovalRefused { .. })
    ));
    assert!(ext_dir.join("php.exe").is_file());

    // Managed dir lacking marker file must also be refused.
    let unmarked_dir = paths.runtime_php_dir().join("unmarked");
    fs::create_dir_all(&unmarked_dir).unwrap();
    fs::write(unmarked_dir.join("keep.txt"), b"keep").unwrap();
    let unmarked_meta = RuntimeMetadata {
        id: "unmarked".into(),
        source: DistributionSource::LocalImport,
        install_dir: unmarked_dir.display().to_string(),
        ..ext_meta
    };
    db.upsert_runtime(&RuntimeDbRow {
        id: "unmarked".into(),
        kind: "php".into(),
        version: "8.4.0".into(),
        source: "managed".into(),
        install_path: unmarked_meta.install_dir.clone(),
        sha256: None,
        verified_at: None,
        is_default: false,
        created_at: unmarked_meta.created_at.clone(),
        metadata_json: Some(serde_json::to_string(&unmarked_meta).unwrap()),
        install_status: "installed".into(),
        verification_status: "unverified".into(),
        arch: "x64".into(),
    })
    .unwrap();
    assert!(!unmarked_dir.join(RUNTIME_MARKER_FILENAME).exists());
    assert!(matches!(
        remove_managed_runtime(&paths, &db, "unmarked"),
        Err(RuntimeError::RemovalRefused { .. })
    ));
    assert!(unmarked_dir.join("keep.txt").is_file());
}

#[test]
fn detects_eligible_downloaded_archives_read_only() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("php-8.4.5-nts-Win32-vs17-x64.zip"), b"a").unwrap();
    fs::write(tmp.path().join("mysql-8.4.3-winx64.zip"), b"b").unwrap();
    fs::write(tmp.path().join("mysql-8.4.3-winx64.zip.asc"), b"sig").unwrap();
    fs::write(tmp.path().join("random-vacation.zip"), b"ignored").unwrap();
    fs::write(tmp.path().join("composer.phar"), b"c").unwrap();

    let found = detect_downloaded_archives(tmp.path());
    assert_eq!(found.len(), 3);
    assert!(
        found
            .iter()
            .any(|f| f.guessed_kind == Some(RuntimeKind::Php))
    );
    assert!(
        found
            .iter()
            .any(|f| f.guessed_kind == Some(RuntimeKind::Mysql) && f.has_adjacent_signature)
    );
    assert!(
        found
            .iter()
            .any(|f| f.guessed_kind == Some(RuntimeKind::Composer))
    );
}
