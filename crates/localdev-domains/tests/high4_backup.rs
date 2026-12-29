use std::fs::{self, OpenOptions};
use std::process::Command;

use chrono::{Duration, Utc};
use localdev_domains::{
    DomainError, EXIT_OK, EXIT_REPARSE_POINT, HELPER_REQUEST_SCHEMA_VERSION, HelperOperation,
    HelperRequest, HostsEntry, SIBLING_BACKUP_NAME, apply_hosts_bytes_to_target,
    compute_bytes_sha256, read_regular_no_reparse_file, restore_hosts_from_backup,
    validate_regular_no_reparse_entry, write_sibling_backup_atomic,
};
use uuid::Uuid;

fn make_apply_req(orig_sha: &str, domain: &str) -> (Vec<u8>, String, String) {
    let now = Utc::now();
    let nonce = Uuid::new_v4().to_string();
    let req = HelperRequest {
        schema: HELPER_REQUEST_SCHEMA_VERSION,
        nonce: nonce.clone(),
        created_at: now.to_rfc3339(),
        expires_at: (now + Duration::seconds(60)).to_rfc3339(),
        operation: HelperOperation::ApplyManagedHosts,
        expected_hosts_sha256: orig_sha.to_string(),
        entries: vec![HostsEntry {
            ip: "127.0.0.1".into(),
            domain: domain.into(),
        }],
    };
    let bytes = serde_json::to_vec(&req).unwrap();
    let sha = compute_bytes_sha256(&bytes);
    (bytes, sha, nonce)
}

fn count_tmp_files(dir: &std::path::Path) -> usize {
    fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .count()
}

#[test]
fn atomic_sibling_backup_creates_replaces_and_leaves_no_tmp_files() {
    let tmp = tempfile::tempdir().unwrap();
    let bak = tmp.path().join(SIBLING_BACKUP_NAME);
    let v1 = b"127.0.0.1 first.test\r\n";
    let v2 = b"127.0.0.1 second.test\r\n# more bytes\r\n";

    // Create new backup cleanly.
    write_sibling_backup_atomic(tmp.path(), &bak, v1).unwrap();
    assert_eq!(read_regular_no_reparse_file(&bak).unwrap(), v1);
    assert_eq!(count_tmp_files(tmp.path()), 0);

    // Replace existing regular backup cleanly.
    write_sibling_backup_atomic(tmp.path(), &bak, v2).unwrap();
    assert_eq!(read_regular_no_reparse_file(&bak).unwrap(), v2);
    assert_eq!(count_tmp_files(tmp.path()), 0);
}

#[test]
fn sibling_backup_rejects_junction_directory_hardlink_and_cleans_up_tmp() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tmp.path().join("outside");
    let etc = tmp.path().join("etc");
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(&etc).unwrap();

    // 1. Junction at backup destination -> refused, outside target untouched, zero .tmp left.
    let junc_bak = etc.join(SIBLING_BACKUP_NAME);
    let status = Command::new("cmd.exe")
        .args([
            "/C",
            "mklink",
            "/J",
            &junc_bak.display().to_string(),
            &outside.display().to_string(),
        ])
        .status()
        .unwrap();
    assert!(status.success(), "mklink /J failed");

    let sentinel = outside.join("keep.txt");
    fs::write(&sentinel, b"DO_NOT_TOUCH").unwrap();

    let hosts = etc.join("hosts");
    let orig = b"127.0.0.1 localhost\r\n";
    fs::write(&hosts, orig).unwrap();
    let (req_bytes, req_sha, nonce) = make_apply_req(&compute_bytes_sha256(orig), "high4.test");
    let resp =
        apply_hosts_bytes_to_target(&req_bytes, &req_sha, &nonce, &hosts, Utc::now(), || Ok(()));
    assert!(!resp.ok);
    assert_eq!(resp.exit_code, EXIT_REPARSE_POINT);
    assert_eq!(fs::read(&hosts).unwrap(), orig);
    assert_eq!(fs::read(&sentinel).unwrap(), b"DO_NOT_TOUCH");
    assert_eq!(count_tmp_files(&etc), 0);
    let _ = fs::remove_dir(&junc_bak);

    // 2. Directory at backup destination -> refused.
    fs::create_dir_all(&junc_bak).unwrap();
    assert!(matches!(
        write_sibling_backup_atomic(&etc, &junc_bak, orig),
        Err(DomainError::ReparsePoint(_))
    ));
    assert_eq!(count_tmp_files(&etc), 0);
    fs::remove_dir(&junc_bak).unwrap();

    // 3. Hardlink at backup destination -> refused, linked target untouched.
    let precious = outside.join("precious.txt");
    fs::write(&precious, b"LINKED_ORIGINAL").unwrap();
    fs::hard_link(&precious, &junc_bak).unwrap();
    assert!(matches!(
        write_sibling_backup_atomic(&etc, &junc_bak, orig),
        Err(DomainError::ReparsePoint(_))
    ));
    assert_eq!(fs::read(&precious).unwrap(), b"LINKED_ORIGINAL");
    assert_eq!(count_tmp_files(&etc), 0);
    fs::remove_file(&junc_bak).unwrap();

    // 4. Junction as parent `etc` dir -> refused.
    let junc_etc = tmp.path().join("junc_etc");
    let status2 = Command::new("cmd.exe")
        .args([
            "/C",
            "mklink",
            "/J",
            &junc_etc.display().to_string(),
            &outside.display().to_string(),
        ])
        .status()
        .unwrap();
    assert!(status2.success(), "mklink /J etc failed");
    assert!(matches!(
        write_sibling_backup_atomic(&junc_etc, &junc_etc.join(SIBLING_BACKUP_NAME), orig),
        Err(DomainError::ReparsePoint(_))
    ));
    let _ = fs::remove_dir(&junc_etc);

    // 5. Exclusive lock on existing backup causes publish failure -> temp file cleaned up!
    write_sibling_backup_atomic(&etc, &junc_bak, b"OLD_BACKUP").unwrap();
    {
        use std::os::windows::fs::OpenOptionsExt;
        let _lock = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&junc_bak)
            .unwrap();
        let pub_res = write_sibling_backup_atomic(&etc, &junc_bak, b"NEW_BACKUP");
        assert!(pub_res.is_err(), "locked backup publish must fail");
    }
    assert_eq!(
        count_tmp_files(&etc),
        0,
        "failed publish must clean up .tmp"
    );
    assert_eq!(fs::read(&junc_bak).unwrap(), b"OLD_BACKUP");
}

#[test]
fn dangling_symlink_rejected_when_os_permits_creation() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("does-not-exist-target.txt");
    let link = tmp.path().join(SIBLING_BACKUP_NAME);
    match std::os::windows::fs::symlink_file(&target, &link) {
        Ok(()) => {
            assert!(matches!(
                validate_regular_no_reparse_entry(&link),
                Err(DomainError::ReparsePoint(_))
            ));
            assert!(matches!(
                write_sibling_backup_atomic(tmp.path(), &link, b"PAYLOAD"),
                Err(DomainError::ReparsePoint(_))
            ));
            assert!(
                !target.exists(),
                "dangling symlink target must never be created"
            );
            assert_eq!(count_tmp_files(tmp.path()), 0);
        }
        Err(e) if e.raw_os_error() == Some(1314) => {
            eprintln!(
                "[ENV_LIMITATION] Skipped live dangling file symlink creation (ERROR_PRIVILEGE_NOT_HELD=1314; requires Developer Mode or Admin VM)."
            );
        }
        Err(e) => panic!("Unexpected symlink_file failure: {e}"),
    }
}

#[test]
fn restore_hosts_from_backup_verifies_sha_refuses_tampering_and_reparse_targets() {
    let tmp = tempfile::tempdir().unwrap();
    let hosts = tmp.path().join("hosts");
    let bak = tmp.path().join(SIBLING_BACKUP_NAME);
    let orig = b"127.0.0.1 restore-me.test\r\n";
    let orig_sha = compute_bytes_sha256(orig);

    write_sibling_backup_atomic(tmp.path(), &bak, orig).unwrap();
    fs::write(&hosts, b"127.0.0.1 corrupted.test\r\n").unwrap();

    // 1. Valid rollback restores exact bytes and verifies SHA-256.
    restore_hosts_from_backup(&bak, &hosts, &orig_sha).unwrap();
    assert_eq!(fs::read(&hosts).unwrap(), orig);
    assert_eq!(count_tmp_files(tmp.path()), 0);

    // 2. Corrupted backup SHA-256 -> explicit Err, hosts untouched.
    fs::write(&hosts, b"127.0.0.1 keep-current.test\r\n").unwrap();
    write_sibling_backup_atomic(tmp.path(), &bak, b"TAMPERED_BACKUP").unwrap();
    assert!(restore_hosts_from_backup(&bak, &hosts, &orig_sha).is_err());
    assert_eq!(
        fs::read(&hosts).unwrap(),
        b"127.0.0.1 keep-current.test\r\n"
    );
    assert_eq!(count_tmp_files(tmp.path()), 0);

    // 3. Missing hosts target -> explicit Err (refuses to recreate blindly).
    write_sibling_backup_atomic(tmp.path(), &bak, orig).unwrap();
    fs::remove_file(&hosts).unwrap();
    assert!(restore_hosts_from_backup(&bak, &hosts, &orig_sha).is_err());
    assert!(!hosts.exists());

    // 4. Hardlinked backup -> explicit ReparsePoint Err.
    let linked_bak = tmp.path().join("linked.bak");
    fs::hard_link(&bak, &linked_bak).unwrap();
    fs::write(&hosts, b"127.0.0.1 safe.test\r\n").unwrap();
    assert!(matches!(
        restore_hosts_from_backup(&linked_bak, &hosts, &orig_sha),
        Err(DomainError::ReparsePoint(_))
    ));
    fs::remove_file(&linked_bak).unwrap();

    // 5. Junction at hosts target during rollback -> refused, outside dir untouched!
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::remove_file(&hosts).unwrap();
    let status = Command::new("cmd.exe")
        .args([
            "/C",
            "mklink",
            "/J",
            &hosts.display().to_string(),
            &outside.display().to_string(),
        ])
        .status()
        .unwrap();
    assert!(status.success());
    assert!(matches!(
        restore_hosts_from_backup(&bak, &hosts, &orig_sha),
        Err(DomainError::ReparsePoint(_))
    ));
    assert_eq!(count_tmp_files(tmp.path()), 0);
    let _ = fs::remove_dir(&hosts);
}

#[test]
fn apply_hosts_bytes_missing_target_does_not_create_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let missing_hosts = tmp.path().join("hosts");
    let bak = tmp.path().join(SIBLING_BACKUP_NAME);
    let (req_bytes, req_sha, nonce) = make_apply_req(&"0".repeat(64), "nope.test");
    let resp = apply_hosts_bytes_to_target(
        &req_bytes,
        &req_sha,
        &nonce,
        &missing_hosts,
        Utc::now(),
        || Ok(()),
    );
    assert!(!resp.ok);
    assert!(!bak.exists());
    assert_eq!(count_tmp_files(tmp.path()), 0);

    // Normal apply creates exact backup and leaves zero .tmp files.
    let orig = b"127.0.0.1 localhost\r\n";
    fs::write(&missing_hosts, orig).unwrap();
    let (ok_bytes, ok_sha, ok_nonce) = make_apply_req(&compute_bytes_sha256(orig), "ok-high4.test");
    let ok_resp = apply_hosts_bytes_to_target(
        &ok_bytes,
        &ok_sha,
        &ok_nonce,
        &missing_hosts,
        Utc::now(),
        || Ok(()),
    );
    assert!(ok_resp.ok);
    assert_eq!(ok_resp.exit_code, EXIT_OK);
    assert_eq!(read_regular_no_reparse_file(&bak).unwrap(), orig);
    assert_eq!(count_tmp_files(tmp.path()), 0);
}
