use std::fs;
use std::path::PathBuf;
use std::process::Command;

use chrono::{Duration, Utc};
use localdev_core::StoragePaths;
use localdev_domains::{
    EXIT_OK, EXIT_REPARSE_POINT, EXIT_REQUEST_HASH, EXIT_VALIDATION, HELPER_IPC_PREFIX,
    HELPER_REQUEST_SCHEMA_VERSION, HelperOperation, HelperRequest, HostsEntry,
    apply_hosts_request_to_target, compute_bytes_sha256, validate_helper_request_path,
    verify_helper_request_file, write_response_no_reparse,
};
use localdev_win::SecureTempFile;
use uuid::Uuid;

fn helper_bin() -> &'static str {
    env!("CARGO_BIN_EXE_localdev-helper")
}

fn valid_hex_sha() -> String {
    "a".repeat(64)
}

fn uuid_req_name() -> String {
    format!("{HELPER_IPC_PREFIX}-{}.json", Uuid::new_v4())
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
    let victim_bytes = br#"{"important":true}"#;
    let victim_sha = compute_bytes_sha256(victim_bytes);
    let victim_resp = PathBuf::from(format!("{}.resp", victim.display()));
    fs::write(&victim, victim_bytes).unwrap();

    // Even with a matching SHA-256, an untrusted path outside cache\ipc MUST be refused.
    let out = Command::new(helper_bin())
        .args([
            "--request",
            &victim.display().to_string(),
            "--sha256",
            &victim_sha,
        ])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(EXIT_VALIDATION));
    assert!(victim.is_file(), "arbitrary file must NEVER be deleted");
    assert!(
        !victim_resp.exists(),
        "must NEVER write .resp outside cache\\ipc"
    );
    assert_eq!(fs::read(&victim).unwrap(), victim_bytes);
}

#[test]
fn attacker_cache_ipc_cannot_trigger_privileged_deletion_or_unvalidated_resp() {
    let tmp = tempfile::tempdir().unwrap();
    let ipc = tmp.path().join("cache").join("ipc");
    fs::create_dir_all(&ipc).unwrap();

    // 1. Non-UUID filename inside attacker-created cache\ipc with matching SHA-256.
    let non_uuid = ipc.join("localdev-hosts-custom.json");
    let non_uuid_bytes = b"keep-non-uuid";
    let non_uuid_sha = compute_bytes_sha256(non_uuid_bytes);
    let non_uuid_resp = PathBuf::from(format!("{}.resp", non_uuid.display()));
    fs::write(&non_uuid, non_uuid_bytes).unwrap();
    let out0 = Command::new(helper_bin())
        .args([
            "--request",
            &non_uuid.display().to_string(),
            "--sha256",
            &non_uuid_sha,
        ])
        .output()
        .unwrap();
    assert_eq!(out0.status.code(), Some(EXIT_VALIDATION));
    assert!(
        non_uuid.is_file(),
        "helper must NEVER delete non-UUID request"
    );
    assert!(
        !non_uuid_resp.exists(),
        "helper must NEVER write .resp for non-UUID"
    );

    // 2. Valid UUID filename, matching SHA-256, invalid/unauthorized JSON -> NO delete, NO .resp!
    let bad_json = ipc.join(uuid_req_name());
    let bad_json_bytes = br#"{"not":"a-valid-helper-request"}"#;
    let bad_json_sha = compute_bytes_sha256(bad_json_bytes);
    let bad_json_resp = PathBuf::from(format!("{}.resp", bad_json.display()));
    fs::write(&bad_json, bad_json_bytes).unwrap();
    let out1 = Command::new(helper_bin())
        .args([
            "--request",
            &bad_json.display().to_string(),
            "--sha256",
            &bad_json_sha,
        ])
        .output()
        .unwrap();
    assert_eq!(out1.status.code(), Some(EXIT_VALIDATION));
    assert!(
        bad_json.is_file(),
        "helper must NEVER delete attacker request file"
    );
    assert_eq!(fs::read(&bad_json).unwrap(), bad_json_bytes);
    assert!(
        !bad_json_resp.exists(),
        "valid hash alone must NOT write .resp for invalid request"
    );

    // 3. Valid UUID filename, wrong SHA-256 -> NO delete, NO .resp!
    let mismatch = ipc.join(uuid_req_name());
    let mismatch_resp = PathBuf::from(format!("{}.resp", mismatch.display()));
    fs::write(&mismatch, b"{}").unwrap();
    let out2 = Command::new(helper_bin())
        .args([
            "--request",
            &mismatch.display().to_string(),
            "--sha256",
            &valid_hex_sha(),
        ])
        .output()
        .unwrap();
    assert_eq!(out2.status.code(), Some(EXIT_REQUEST_HASH));
    assert!(
        mismatch.is_file(),
        "hash mismatch must NEVER delete request file"
    );
    assert!(
        !mismatch_resp.exists(),
        "hash mismatch must NEVER write .resp"
    );
}

#[test]
fn rejects_hardlinked_request_file_without_deleting_or_writing_resp() {
    let tmp = tempfile::tempdir().unwrap();
    let ipc = tmp.path().join("cache").join("ipc");
    fs::create_dir_all(&ipc).unwrap();
    let original = tmp.path().join("precious.json");
    let now = Utc::now();
    let req = HelperRequest {
        schema: HELPER_REQUEST_SCHEMA_VERSION,
        nonce: "hardlink-test-01".into(),
        created_at: now.to_rfc3339(),
        expires_at: (now + Duration::seconds(60)).to_rfc3339(),
        operation: HelperOperation::RemoveManagedHosts,
        expected_hosts_sha256: "0".repeat(64),
        entries: vec![],
    };
    let req_bytes = serde_json::to_vec(&req).unwrap();
    let req_sha = compute_bytes_sha256(&req_bytes);
    fs::write(&original, &req_bytes).unwrap();

    let linked = ipc.join(uuid_req_name());
    let linked_resp = PathBuf::from(format!("{}.resp", linked.display()));
    fs::hard_link(&original, &linked).unwrap();

    let out = Command::new(helper_bin())
        .args([
            "--request",
            &linked.display().to_string(),
            "--sha256",
            &req_sha,
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(EXIT_REPARSE_POINT));
    assert!(
        original.is_file(),
        "hardlinked original must stay untouched"
    );
    assert!(linked.is_file(), "hardlink must NOT be deleted by helper");
    assert!(
        !linked_resp.exists(),
        "hardlinked request must NOT write .resp"
    );
}

#[test]
fn refuses_to_overwrite_existing_resp_file() {
    let tmp = tempfile::tempdir().unwrap();
    let ipc = tmp.path().join("cache").join("ipc");
    fs::create_dir_all(&ipc).unwrap();

    let req = ipc.join(uuid_req_name());
    let resp_path = PathBuf::from(format!("{}.resp", req.display()));
    fs::write(&resp_path, b"SENTINEL_KEEP").unwrap();

    let fake_resp = localdev_domains::HelperResponse {
        ok: true,
        exit_code: EXIT_OK,
        previous_hosts_sha256: None,
        new_hosts_sha256: None,
        entry_count: 0,
        dns_flushed: false,
        message: "should-not-overwrite".into(),
    };
    assert!(write_response_no_reparse(&req, &fake_resp).is_err());
    assert_eq!(fs::read_to_string(&resp_path).unwrap(), "SENTINEL_KEEP");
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

    let name = uuid_req_name();
    let target = outside.join(&name);
    let outside_resp = outside.join(format!("{name}.resp"));
    fs::write(&target, b"keep-outside").unwrap();

    let via_junc = junction.join(&name);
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

#[test]
fn legitimate_secure_temp_file_request_passes_validation_and_applies_to_temp_hosts() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data_root")).unwrap();
    paths.ensure_layout().unwrap();

    let temp_hosts = tmp.path().join("hosts");
    let orig = b"127.0.0.1 localhost\r\n";
    fs::write(&temp_hosts, orig).unwrap();
    let orig_sha = compute_bytes_sha256(orig);

    let now = Utc::now();
    let req = HelperRequest {
        schema: HELPER_REQUEST_SCHEMA_VERSION,
        nonce: Uuid::new_v4().to_string(),
        created_at: now.to_rfc3339(),
        expires_at: (now + Duration::seconds(60)).to_rfc3339(),
        operation: HelperOperation::ApplyManagedHosts,
        expected_hosts_sha256: orig_sha,
        entries: vec![HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "legit-flow.test".into(),
        }],
    };
    let req_bytes = serde_json::to_vec(&req).unwrap();
    let req_sha = compute_bytes_sha256(&req_bytes);

    let secure_req = SecureTempFile::create(
        &paths.cache_ipc_dir(),
        HELPER_IPC_PREFIX,
        "json",
        &req_bytes,
    )
    .unwrap();
    let req_path = secure_req.path().to_path_buf();

    // Verify exact `SecureTempFile` path format passes helper guards!
    validate_helper_request_path(&req_path).unwrap();
    verify_helper_request_file(&req_path, &req_sha, now).unwrap();

    let resp = apply_hosts_request_to_target(&req_path, &req_sha, &temp_hosts, now, || Ok(()));
    assert!(resp.ok, "{}", resp.message);
    assert_eq!(resp.exit_code, EXIT_OK);
    write_response_no_reparse(&req_path, &resp).unwrap();

    let resp_path = PathBuf::from(format!("{}.resp", req_path.display()));
    assert!(resp_path.is_file());
    // Dropping `secure_req` (unelevated caller ownership) removes the request file.
    drop(secure_req);
    assert!(!req_path.exists());
    let _ = fs::remove_file(&resp_path);
}
