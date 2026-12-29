use std::fs;
use std::path::PathBuf;
use std::process::Command;

use localdev_domains::{EXIT_REPARSE_POINT, EXIT_REQUEST_HASH, EXIT_VALIDATION, HelperResponse};

fn helper_bin() -> &'static str {
    env!("CARGO_BIN_EXE_localdev-helper")
}

fn valid_hex_sha() -> String {
    "a".repeat(64)
}

#[test]
fn version_flag_exits_zero_and_bad_argv_rejected() {
    let ver = Command::new(helper_bin())
        .arg("--version")
        .output()
        .unwrap();
    assert!(ver.status.success());
    let stdout = String::from_utf8_lossy(&ver.stdout);
    assert!(stdout.contains("localdev-helper"));

    let bad = Command::new(helper_bin())
        .arg("--exec")
        .arg("whoami")
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(EXIT_VALIDATION));
}

#[test]
fn rejects_arbitrary_request_path_without_writing_resp_or_deleting_target() {
    let tmp = tempfile::tempdir().unwrap();
    let victim = tmp.path().join("victim.json");
    let victim_resp = PathBuf::from(format!("{}.resp", victim.display()));
    fs::write(&victim, r#"{"important":true}"#).unwrap();

    let out = Command::new(helper_bin())
        .args([
            "--request",
            &victim.display().to_string(),
            "--sha256",
            &valid_hex_sha(),
        ])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(EXIT_VALIDATION));
    assert!(victim.is_file(), "arbitrary file must NEVER be unlinked");
    assert!(
        !victim_resp.exists(),
        "must NEVER write .resp outside cache\\ipc"
    );
    assert_eq!(
        fs::read_to_string(&victim).unwrap(),
        r#"{"important":true}"#
    );
}

#[test]
fn rejects_bad_sha_and_wrong_prefix_inside_ipc_without_deleting_or_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let ipc = tmp.path().join("cache").join("ipc");
    fs::create_dir_all(&ipc).unwrap();

    // Wrong filename prefix inside cache\ipc
    let wrong_name = ipc.join("not-localdev.json");
    let wrong_resp = PathBuf::from(format!("{}.resp", wrong_name.display()));
    fs::write(&wrong_name, b"keep").unwrap();
    let out = Command::new(helper_bin())
        .args([
            "--request",
            &wrong_name.display().to_string(),
            "--sha256",
            &valid_hex_sha(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(EXIT_VALIDATION));
    assert!(wrong_name.is_file());
    assert!(!wrong_resp.exists());

    // Valid name, invalid SHA-256 hex
    let req = ipc.join("localdev-hosts-0001.json");
    let resp = PathBuf::from(format!("{}.resp", req.display()));
    fs::write(&req, b"keep").unwrap();
    let out2 = Command::new(helper_bin())
        .args([
            "--request",
            &req.display().to_string(),
            "--sha256",
            "not-hex",
        ])
        .output()
        .unwrap();
    assert_eq!(out2.status.code(), Some(EXIT_VALIDATION));
    assert!(req.is_file(), "invalid sha256 must not unlink request file");
    assert!(!resp.exists(), "invalid sha256 must not write .resp");
}

#[test]
fn refuses_to_overwrite_existing_resp_file_and_handles_hash_mismatch_safely() {
    let tmp = tempfile::tempdir().unwrap();
    let ipc = tmp.path().join("cache").join("ipc");
    fs::create_dir_all(&ipc).unwrap();

    // Case 1: valid request path, wrong sha -> writes .resp and unlinks request, exits 11.
    let req1 = ipc.join("localdev-hosts-mismatch.json");
    let resp1 = PathBuf::from(format!("{}.resp", req1.display()));
    fs::write(&req1, b"{}").unwrap();
    let out1 = Command::new(helper_bin())
        .args([
            "--request",
            &req1.display().to_string(),
            "--sha256",
            &valid_hex_sha(),
        ])
        .output()
        .unwrap();
    assert_eq!(out1.status.code(), Some(EXIT_REQUEST_HASH));
    assert!(!req1.exists(), "validated request file should be unlinked");
    let parsed: HelperResponse = serde_json::from_slice(&fs::read(&resp1).unwrap()).unwrap();
    assert!(!parsed.ok);
    assert_eq!(parsed.exit_code, EXIT_REQUEST_HASH);

    // Case 2: pre-existing `.resp` must NEVER be overwritten (`CREATE_NEW`).
    let req2 = ipc.join("localdev-hosts-no-overwrite.json");
    let resp2 = PathBuf::from(format!("{}.resp", req2.display()));
    fs::write(&req2, b"{}").unwrap();
    fs::write(&resp2, b"SENTINEL_KEEP").unwrap();
    let out2 = Command::new(helper_bin())
        .args([
            "--request",
            &req2.display().to_string(),
            "--sha256",
            &valid_hex_sha(),
        ])
        .output()
        .unwrap();
    assert_eq!(out2.status.code(), Some(EXIT_REQUEST_HASH));
    assert_eq!(fs::read_to_string(&resp2).unwrap(), "SENTINEL_KEEP");
}

#[test]
fn rejects_windows_junction_ipc_directory_without_writing_outside() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tmp.path().join("outside");
    let cache = tmp.path().join("cache");
    let junction = cache.join("ipc");
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(&cache).unwrap();

    let status = Command::new("cmd.exe")
        .args([
            "/C",
            "mklink",
            "/J",
            &junction.display().to_string(),
            &outside.display().to_string(),
        ])
        .status()
        .unwrap();
    assert!(status.success(), "mklink /J failed");

    let target = outside.join("localdev-hosts-junc.json");
    let outside_resp = outside.join("localdev-hosts-junc.json.resp");
    fs::write(&target, b"keep-outside").unwrap();

    let via_junc = junction.join("localdev-hosts-junc.json");
    let out = Command::new(helper_bin())
        .args([
            "--request",
            &via_junc.display().to_string(),
            "--sha256",
            &valid_hex_sha(),
        ])
        .output()
        .unwrap();

    let _ = fs::remove_dir(&junction);
    assert_eq!(out.status.code(), Some(EXIT_REPARSE_POINT));
    assert!(target.is_file(), "outside target must not be deleted");
    assert!(
        !outside_resp.exists(),
        "must not write .resp through junction"
    );
}
