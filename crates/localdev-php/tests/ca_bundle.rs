use std::fs;
use std::path::Path;

use localdev_core::StoragePaths;
use localdev_php::{
    detect_external_php_installations, import_ca_bundle, inspect_managed_ca_bundle,
    managed_ca_bundle_path, parse_ini_directives, validate_pem_bundle, wire_ca_bundle_into_php_ini,
};
use localdev_runtime::VerificationStatus;
use tokio_util::sync::CancellationToken;

const SAMPLE_PEM_1: &str = concat!(
    "-----BEGIN CERTIFICATE-----\n",
    "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAtestsampledata123456\n",
    "-----END CERTIFICATE-----\n",
);

const SAMPLE_PEM_2: &str = concat!(
    "-----BEGIN CERTIFICATE-----\n",
    "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAsecondcertdata987654\n",
    "-----END CERTIFICATE-----\n",
    "-----BEGIN CERTIFICATE-----\n",
    "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAthirdcertdataabcdefg\n",
    "-----END CERTIFICATE-----\n",
);

fn setup_env() -> (tempfile::TempDir, StoragePaths) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();
    (tmp, paths)
}

#[test]
fn validate_pem_bundle_accepts_valid_and_rejects_bad_inputs() {
    assert_eq!(validate_pem_bundle(SAMPLE_PEM_1).unwrap(), 1);
    assert_eq!(validate_pem_bundle(SAMPLE_PEM_2).unwrap(), 2);

    assert!(validate_pem_bundle("").is_err());
    assert!(validate_pem_bundle("not a certificate").is_err());
    assert!(
        validate_pem_bundle("-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----").is_err()
    );
    assert!(
        validate_pem_bundle(
            "-----BEGIN CERTIFICATE-----\nnot-valid!@#$\n-----END CERTIFICATE-----"
        )
        .is_err()
    );
    assert!(
        validate_pem_bundle("-----BEGIN CERTIFICATE-----\nabcdefghijklmnopqrstuvwxyz\n").is_err()
    );
}

#[test]
fn import_ca_bundle_verifies_backs_up_and_preserves_on_failure_or_cancel() {
    let (tmp, paths) = setup_env();
    let cancel = CancellationToken::new();

    let src1 = tmp.path().join("cacert1.pem");
    let src2 = tmp.path().join("cacert2.pem");
    fs::write(&src1, SAMPLE_PEM_1).unwrap();
    fs::write(&src2, SAMPLE_PEM_2).unwrap();

    // First import (unverified digest allowed when omitted, returns actual SHA-256).
    let first = import_ca_bundle(&paths, &src1, None, &cancel).unwrap();
    assert_eq!(first.certificate_count, 1);
    assert!(first.backup_path.is_none());
    assert_eq!(first.verification_status, VerificationStatus::Unverified);

    // Mismatched SHA-256 must fail AND preserve the existing bundle!
    let bad = "0".repeat(64);
    assert!(import_ca_bundle(&paths, &src2, Some(&bad), &cancel).is_err());
    assert_eq!(
        fs::read_to_string(managed_ca_bundle_path(&paths)).unwrap(),
        SAMPLE_PEM_1
    );

    // Cancelled import must preserve existing bundle!
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(import_ca_bundle(&paths, &src2, None, &cancelled).is_err());
    assert_eq!(
        fs::read_to_string(managed_ca_bundle_path(&paths)).unwrap(),
        SAMPLE_PEM_1
    );

    // Verified second import creates backup and replaces atomically.
    let info2 = import_ca_bundle(&paths, &src2, None, &cancel).unwrap();
    assert_eq!(info2.certificate_count, 2);
    assert!(
        info2
            .backup_path
            .as_deref()
            .is_some_and(|p| Path::new(p).is_file())
    );
    let inspected = inspect_managed_ca_bundle(&paths);
    assert!(inspected.exists);
    assert_eq!(inspected.certificate_count, 2);

    // Verified match succeeds cleanly.
    let verified = import_ca_bundle(&paths, &src2, Some(&info2.sha256), &cancel).unwrap();
    assert_eq!(verified.verification_status, VerificationStatus::Verified);
}

#[test]
fn real_php_reads_wired_ca_bundle_and_preserves_ini_comments() {
    let externals = detect_external_php_installations();
    let Some(php) = externals.first() else {
        eprintln!("No host PHP found; skipping real PHP CA wiring check.");
        return;
    };

    let (tmp, paths) = setup_env();
    let src = tmp.path().join("cacert.pem");
    fs::write(&src, SAMPLE_PEM_1).unwrap();
    let imported = import_ca_bundle(&paths, &src, None, &CancellationToken::new()).unwrap();

    let ini_dir = paths.config_php_dir().join("ca-test");
    fs::create_dir_all(&ini_dir).unwrap();
    let ini_path = ini_dir.join("php.ini");
    let ext_dir_line = php
        .extension_dir
        .as_deref()
        .map(|d| {
            let mut lines = format!("extension_dir = \"{}\"\r\n", d.replace('\\', "/"));
            let dir = Path::new(d);
            if dir.join("php_curl.dll").is_file() {
                lines.push_str("extension=curl\r\n");
            }
            if dir.join("php_openssl.dll").is_file() {
                lines.push_str("extension=openssl\r\n");
            }
            lines
        })
        .unwrap_or_default();
    fs::write(
        &ini_path,
        format!("; Preserve this comment\r\n{ext_dir_line}memory_limit = 256M\r\n"),
    )
    .unwrap();

    let res = wire_ca_bundle_into_php_ini(
        &paths,
        "ca-test",
        Path::new(&php.executable_path),
        &ini_path,
        Path::new(&imported.bundle_path),
    )
    .unwrap();
    assert!(
        res.backup_path
            .as_deref()
            .is_some_and(|p| Path::new(p).is_file())
    );

    let updated = fs::read_to_string(&ini_path).unwrap();
    assert!(updated.contains("; Preserve this comment\r\n"));
    assert!(updated.contains("memory_limit = 256M\r\n"));
    let parsed = parse_ini_directives(&updated, &["curl.cainfo", "openssl.cafile"]);
    assert!(
        parsed
            .get("curl.cainfo")
            .is_some_and(|v| v.contains("cacert.pem"))
    );
    assert!(
        parsed
            .get("openssl.cafile")
            .is_some_and(|v| v.contains("cacert.pem"))
    );

    // Confirm real `php.exe -c <ini>` reports both configured directives!
    let out = std::process::Command::new(&php.executable_path)
        .arg("-c")
        .arg(&ini_path)
        .args([
            "-r",
            "echo get_cfg_var('curl.cainfo').'|'.get_cfg_var('openssl.cafile').'|'.ini_get('curl.cainfo').'|'.ini_get('openssl.cafile');",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "php.exe failed: stdout={stdout} stderr={stderr}"
    );
    let parts: Vec<&str> = stdout.split('|').collect();
    assert_eq!(parts.len(), 4, "unexpected stdout={stdout} stderr={stderr}");
    assert!(
        parts[0].ends_with("cacert.pem"),
        "cfg curl.cainfo missing: stdout={stdout} stderr={stderr}"
    );
    assert!(
        parts[1].ends_with("cacert.pem"),
        "cfg openssl.cafile missing: stdout={stdout} stderr={stderr}"
    );
    if let Some(d) = php.extension_dir.as_deref()
        && Path::new(d).join("php_curl.dll").is_file()
    {
        assert!(
            parts[2].ends_with("cacert.pem"),
            "ini_get curl.cainfo missing: stdout={stdout} stderr={stderr}"
        );
    }
    if let Some(d) = php.extension_dir.as_deref()
        && Path::new(d).join("php_openssl.dll").is_file()
    {
        assert!(
            parts[3].ends_with("cacert.pem"),
            "ini_get openssl.cafile missing: stdout={stdout} stderr={stderr}"
        );
    }

    // Confirm invalid update fails validation and preserves existing php.ini unchanged.
    let before_bad = fs::read_to_string(&ini_path).unwrap();
    let bad_ext = [localdev_php::ExtensionToggle {
        name: "nonexistent_localdev_ext".into(),
        enabled: true,
    }];
    let bad_res = localdev_php::update_managed_php_ini(
        &paths,
        "ca-test",
        Path::new(&php.executable_path),
        &ini_path,
        &std::collections::BTreeMap::new(),
        &bad_ext,
    );
    assert!(bad_res.is_err());
    assert_eq!(fs::read_to_string(&ini_path).unwrap(), before_bad);
}
