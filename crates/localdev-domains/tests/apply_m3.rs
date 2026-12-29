use std::fs;

use chrono::{Duration, Utc};
use localdev_domains::{
    EXIT_CONCURRENT_MOD, EXIT_CONFLICT, EXIT_DNS_FLUSH_WARN, EXIT_MALFORMED_MARKERS, EXIT_OK,
    EXIT_REQUEST_HASH, EXIT_VALIDATION, HELPER_REQUEST_SCHEMA_VERSION, HelperOperation,
    HelperRequest, HostsEntry, MANAGED_BLOCK_START, MAX_HELPER_REQUEST_BYTES, SIBLING_BACKUP_NAME,
    apply_hosts_bytes_to_target, compute_bytes_sha256,
};
use uuid::Uuid;

fn serialize_req(req: &HelperRequest) -> (Vec<u8>, String) {
    let bytes = serde_json::to_vec(req).unwrap();
    let sha = compute_bytes_sha256(&bytes);
    (bytes, sha)
}

#[test]
fn helper_core_applies_backs_up_verifies_and_removes_cleanly_on_temp_hosts() {
    let tmp = tempfile::tempdir().unwrap();
    let hosts = tmp.path().join("hosts");
    let orig = b"# Existing Laragon entry\r\n127.0.0.1 laragon.test\r\n";
    fs::write(&hosts, orig).unwrap();
    let orig_sha = compute_bytes_sha256(orig);

    let now = Utc::now();
    let nonce1 = Uuid::new_v4().to_string();
    let req = HelperRequest {
        schema: HELPER_REQUEST_SCHEMA_VERSION,
        nonce: nonce1.clone(),
        created_at: now.to_rfc3339(),
        expires_at: (now + Duration::seconds(60)).to_rfc3339(),
        operation: HelperOperation::ApplyManagedHosts,
        expected_hosts_sha256: orig_sha.clone(),
        entries: vec![HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "myapp.test".into(),
        }],
    };
    let (req_bytes, req_sha) = serialize_req(&req);

    let resp = apply_hosts_bytes_to_target(&req_bytes, &req_sha, &nonce1, &hosts, now, || Ok(()));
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
    let nonce2 = Uuid::new_v4().to_string();
    let rm_req = HelperRequest {
        nonce: nonce2.clone(),
        operation: HelperOperation::RemoveManagedHosts,
        expected_hosts_sha256: updated_sha,
        entries: vec![],
        ..req
    };
    let (rm_bytes, rm_sha) = serialize_req(&rm_req);
    let rm_resp = apply_hosts_bytes_to_target(&rm_bytes, &rm_sha, &nonce2, &hosts, now, || {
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
fn helper_core_rejects_hash_nonce_schema_domain_ip_toctou_conflict_expiry_and_malformed() {
    let tmp = tempfile::tempdir().unwrap();
    let hosts = tmp.path().join("hosts");
    let orig = b"127.0.0.1 taken.test\r\n";
    fs::write(&hosts, orig).unwrap();
    let orig_sha = compute_bytes_sha256(orig);
    let now = Utc::now();

    let nonce = Uuid::new_v4().to_string();
    let base = HelperRequest {
        schema: HELPER_REQUEST_SCHEMA_VERSION,
        nonce: nonce.clone(),
        created_at: now.to_rfc3339(),
        expires_at: (now + Duration::seconds(60)).to_rfc3339(),
        operation: HelperOperation::ApplyManagedHosts,
        expected_hosts_sha256: orig_sha.clone(),
        entries: vec![HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "fresh.test".into(),
        }],
    };
    let (req_bytes, req_sha) = serialize_req(&base);

    // 1. Wrong request SHA-256 -> refused.
    let bad_sha =
        apply_hosts_bytes_to_target(&req_bytes, &"0".repeat(64), &nonce, &hosts, now, || Ok(()));
    assert_eq!(bad_sha.exit_code, EXIT_REQUEST_HASH);

    // 2. Nonce mismatch (replay defense) -> refused.
    let other_nonce = Uuid::new_v4().to_string();
    let bad_nonce =
        apply_hosts_bytes_to_target(&req_bytes, &req_sha, &other_nonce, &hosts, now, || Ok(()));
    assert_eq!(bad_nonce.exit_code, EXIT_VALIDATION);

    // 3. Oversized payload -> refused.
    let huge = vec![b'x'; MAX_HELPER_REQUEST_BYTES + 1];
    let huge_sha = compute_bytes_sha256(&huge);
    let huge_resp = apply_hosts_bytes_to_target(&huge, &huge_sha, &nonce, &hosts, now, || Ok(()));
    assert_eq!(huge_resp.exit_code, EXIT_VALIDATION);

    // 4. Unknown JSON field / unknown operation -> refused.
    let unknown_field = br#"{"schema":1,"extra":true}"#;
    let uf_sha = compute_bytes_sha256(unknown_field);
    assert_eq!(
        apply_hosts_bytes_to_target(unknown_field, &uf_sha, &nonce, &hosts, now, || Ok(()))
            .exit_code,
        EXIT_VALIDATION
    );

    // 5. Invalid protocol version -> refused.
    let mut bad_ver = base.clone();
    bad_ver.schema = 99;
    let (bv_bytes, bv_sha) = serialize_req(&bad_ver);
    assert_eq!(
        apply_hosts_bytes_to_target(&bv_bytes, &bv_sha, &nonce, &hosts, now, || Ok(())).exit_code,
        EXIT_VALIDATION
    );

    // 6. Invalid domain (non-.test) and invalid IP (non-loopback) -> refused.
    let mut bad_dom = base.clone();
    bad_dom.entries = vec![HostsEntry {
        ip: "127.0.0.1".into(),
        domain: "evil.com".into(),
    }];
    let (bd_bytes, bd_sha) = serialize_req(&bad_dom);
    assert_eq!(
        apply_hosts_bytes_to_target(&bd_bytes, &bd_sha, &nonce, &hosts, now, || Ok(())).exit_code,
        EXIT_VALIDATION
    );

    let mut bad_ip = base.clone();
    bad_ip.entries = vec![HostsEntry {
        ip: "10.0.0.1".into(),
        domain: "fresh.test".into(),
    }];
    let (bi_bytes, bi_sha) = serialize_req(&bad_ip);
    assert_eq!(
        apply_hosts_bytes_to_target(&bi_bytes, &bi_sha, &nonce, &hosts, now, || Ok(())).exit_code,
        EXIT_VALIDATION
    );

    // 7. TOCTOU concurrent hosts modification -> refused.
    let mut toctou = base.clone();
    toctou.expected_hosts_sha256 = "f".repeat(64);
    let (t_bytes, t_sha) = serialize_req(&toctou);
    let t_resp = apply_hosts_bytes_to_target(&t_bytes, &t_sha, &nonce, &hosts, now, || Ok(()));
    assert_eq!(t_resp.exit_code, EXIT_CONCURRENT_MOD);

    // 8. External conflict -> refused.
    let mut conflict = base.clone();
    conflict.entries = vec![HostsEntry {
        ip: "127.0.0.1".into(),
        domain: "taken.test".into(),
    }];
    let (c_bytes, c_sha) = serialize_req(&conflict);
    let c_resp = apply_hosts_bytes_to_target(&c_bytes, &c_sha, &nonce, &hosts, now, || Ok(()));
    assert_eq!(c_resp.exit_code, EXIT_CONFLICT);

    // 9. Expired request -> refused.
    let e_resp = apply_hosts_bytes_to_target(
        &req_bytes,
        &req_sha,
        &nonce,
        &hosts,
        now + Duration::seconds(120),
        || Ok(()),
    );
    assert_eq!(e_resp.exit_code, EXIT_VALIDATION);

    // 10. Malformed markers -> refused.
    let bad_hosts = tmp.path().join("bad_hosts");
    let bad_bytes = format!("{MANAGED_BLOCK_START}\r\n127.0.0.1 orphan.test\r\n");
    fs::write(&bad_hosts, bad_bytes.as_bytes()).unwrap();
    let mut mal = base;
    mal.expected_hosts_sha256 = compute_bytes_sha256(bad_bytes.as_bytes());
    let (m_bytes, m_sha) = serialize_req(&mal);
    let m_resp = apply_hosts_bytes_to_target(&m_bytes, &m_sha, &nonce, &bad_hosts, now, || Ok(()));
    assert_eq!(m_resp.exit_code, EXIT_MALFORMED_MARKERS);

    // Original temp hosts file must be byte-for-byte untouched!
    assert_eq!(fs::read(&hosts).unwrap(), orig);
}
