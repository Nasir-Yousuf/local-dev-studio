use std::fs;
use std::path::Path;

use chrono::{Duration, Utc};
use localdev_domains::{
    EXIT_CONCURRENT_MOD, EXIT_CONFLICT, EXIT_DNS_FLUSH_WARN, EXIT_MALFORMED_MARKERS, EXIT_OK,
    EXIT_REQUEST_HASH, EXIT_VALIDATION, HELPER_REQUEST_SCHEMA_VERSION, HelperOperation,
    HelperRequest, HostsEntry, MANAGED_BLOCK_START, SIBLING_BACKUP_NAME,
    apply_hosts_request_to_target, compute_bytes_sha256,
};

fn write_req(dir: &Path, name: &str, req: &HelperRequest) -> (std::path::PathBuf, String) {
    let bytes = serde_json::to_vec(req).unwrap();
    let path = dir.join(name);
    fs::write(&path, &bytes).unwrap();
    let sha = compute_bytes_sha256(&bytes);
    (path, sha)
}

#[test]
fn helper_core_applies_backs_up_verifies_and_removes_cleanly_on_temp_hosts() {
    let tmp = tempfile::tempdir().unwrap();
    let hosts = tmp.path().join("hosts");
    let orig = b"# Existing Laragon entry\r\n127.0.0.1 laragon.test\r\n";
    fs::write(&hosts, orig).unwrap();
    let orig_sha = compute_bytes_sha256(orig);

    let now = Utc::now();
    let req = HelperRequest {
        schema: HELPER_REQUEST_SCHEMA_VERSION,
        nonce: "m3-nonce-0001".into(),
        created_at: now.to_rfc3339(),
        expires_at: (now + Duration::seconds(60)).to_rfc3339(),
        operation: HelperOperation::ApplyManagedHosts,
        expected_hosts_sha256: orig_sha.clone(),
        entries: vec![HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "myapp.test".into(),
        }],
    };
    let (req_path, req_sha) = write_req(tmp.path(), "req1.json", &req);

    let resp = apply_hosts_request_to_target(&req_path, &req_sha, &hosts, now, || Ok(()));
    assert!(
        resp.ok,
        "resp failed ({}): {}",
        resp.exit_code, resp.message
    );
    assert_eq!(resp.exit_code, EXIT_OK);
    assert!(resp.dns_flushed);
    assert_eq!(resp.entry_count, 1);

    let updated = fs::read(&hosts).unwrap();
    assert!(updated.starts_with(orig));
    assert!(String::from_utf8_lossy(&updated).contains("127.0.0.1 myapp.test"));
    assert_eq!(
        fs::read(tmp.path().join(SIBLING_BACKUP_NAME)).unwrap(),
        orig
    );

    // DNS flush failure still returns ok=true with EXIT_DNS_FLUSH_WARN.
    let updated_sha = compute_bytes_sha256(&updated);
    let rm_req = HelperRequest {
        nonce: "m3-nonce-0002".into(),
        operation: HelperOperation::RemoveManagedHosts,
        expected_hosts_sha256: updated_sha,
        entries: vec![],
        ..req
    };
    let (rm_path, rm_sha) = write_req(tmp.path(), "req2.json", &rm_req);
    let rm_resp = apply_hosts_request_to_target(&rm_path, &rm_sha, &hosts, now, || {
        Err("DNS client stopped".into())
    });
    assert!(rm_resp.ok);
    assert_eq!(rm_resp.exit_code, EXIT_DNS_FLUSH_WARN);
    assert!(!rm_resp.dns_flushed);
    let after_rm = fs::read(&hosts).unwrap();
    assert!(!String::from_utf8_lossy(&after_rm).contains(MANAGED_BLOCK_START));
    assert_eq!(after_rm, orig);
    assert_eq!(compute_bytes_sha256(&after_rm), orig_sha);
}

#[test]
fn helper_core_rejects_hash_mismatch_toctou_conflict_expiry_and_malformed() {
    let tmp = tempfile::tempdir().unwrap();
    let hosts = tmp.path().join("hosts");
    let orig = b"127.0.0.1 taken.test\r\n";
    fs::write(&hosts, orig).unwrap();
    let orig_sha = compute_bytes_sha256(orig);
    let now = Utc::now();

    let base = HelperRequest {
        schema: HELPER_REQUEST_SCHEMA_VERSION,
        nonce: "m3-neg-0001".into(),
        created_at: now.to_rfc3339(),
        expires_at: (now + Duration::seconds(60)).to_rfc3339(),
        operation: HelperOperation::ApplyManagedHosts,
        expected_hosts_sha256: orig_sha.clone(),
        entries: vec![HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "fresh.test".into(),
        }],
    };
    let (req_path, req_sha) = write_req(tmp.path(), "neg.json", &base);

    // 1. Wrong request SHA-256 -> refused.
    let bad_sha = apply_hosts_request_to_target(&req_path, &"0".repeat(64), &hosts, now, || Ok(()));
    assert_eq!(bad_sha.exit_code, EXIT_REQUEST_HASH);

    // 2. TOCTOU concurrent hosts modification -> refused.
    let mut toctou = base.clone();
    toctou.expected_hosts_sha256 = "f".repeat(64);
    let (t_path, t_sha) = write_req(tmp.path(), "toctou.json", &toctou);
    let t_resp = apply_hosts_request_to_target(&t_path, &t_sha, &hosts, now, || Ok(()));
    assert_eq!(t_resp.exit_code, EXIT_CONCURRENT_MOD);

    // 3. External conflict -> refused.
    let mut conflict = base.clone();
    conflict.entries = vec![HostsEntry {
        ip: "127.0.0.1".into(),
        domain: "taken.test".into(),
    }];
    let (c_path, c_sha) = write_req(tmp.path(), "conflict.json", &conflict);
    let c_resp = apply_hosts_request_to_target(&c_path, &c_sha, &hosts, now, || Ok(()));
    assert_eq!(c_resp.exit_code, EXIT_CONFLICT);

    // 4. Expired request -> refused.
    let e_resp = apply_hosts_request_to_target(
        &req_path,
        &req_sha,
        &hosts,
        now + Duration::seconds(120),
        || Ok(()),
    );
    assert_eq!(e_resp.exit_code, EXIT_VALIDATION);

    // 5. Malformed markers -> refused.
    let bad_hosts = tmp.path().join("bad_hosts");
    let bad_bytes = format!("{MANAGED_BLOCK_START}\r\n127.0.0.1 orphan.test\r\n");
    fs::write(&bad_hosts, bad_bytes.as_bytes()).unwrap();
    let mut mal = base;
    mal.expected_hosts_sha256 = compute_bytes_sha256(bad_bytes.as_bytes());
    let (m_path, m_sha) = write_req(tmp.path(), "mal.json", &mal);
    let m_resp = apply_hosts_request_to_target(&m_path, &m_sha, &bad_hosts, now, || Ok(()));
    assert_eq!(m_resp.exit_code, EXIT_MALFORMED_MARKERS);

    // Original temp hosts file must be byte-for-byte untouched!
    assert_eq!(fs::read(&hosts).unwrap(), orig);
}
