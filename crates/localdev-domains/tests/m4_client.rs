use std::fs;

use localdev_core::{MetadataDb, StoragePaths};
use localdev_domains::{
    HELPER_IPC_PREFIX, HostsEntry, MANAGED_BLOCK_END, MANAGED_BLOCK_START, backup_hosts_snapshot,
    check_domain_resolution, cleanup_stale_helper_ipc, list_hosts_backups,
    load_backup_managed_entries,
};

#[test]
fn backup_snapshot_records_sha256_and_restores_managed_entries_safely() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
    paths.ensure_layout().unwrap();
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();

    let raw = format!(
        "# user entry\r\n127.0.0.1 keep.test\r\n{MANAGED_BLOCK_START}\r\n127.0.0.1 myproj.test\r\n{MANAGED_BLOCK_END}\r\n"
    );
    let row = backup_hosts_snapshot(&paths, &db, raw.as_bytes(), Some("pre-apply")).unwrap();
    assert_eq!(row.kind, "hosts");
    assert_eq!(list_hosts_backups(&db).unwrap().len(), 1);

    let entries = load_backup_managed_entries(&paths, &db, &row.id).unwrap();
    assert_eq!(
        entries,
        vec![HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "myproj.test".into(),
        }]
    );

    // Tampered backup MUST fail SHA-256 check.
    fs::write(&row.file_path, b"corrupted").unwrap();
    assert!(load_backup_managed_entries(&paths, &db, &row.id).is_err());
}

#[test]
fn cleanup_stale_helper_ipc_removes_only_matching_files() {
    let tmp = tempfile::tempdir().unwrap();
    let stale_req = tmp.path().join(format!("{HELPER_IPC_PREFIX}abc.json"));
    let stale_resp = tmp.path().join(format!("{HELPER_IPC_PREFIX}abc.json.resp"));
    let unrelated = tmp.path().join("keep-me.json");
    fs::write(&stale_req, b"{}").unwrap();
    fs::write(&stale_resp, b"{}").unwrap();
    fs::write(&unrelated, b"{}").unwrap();

    assert_eq!(cleanup_stale_helper_ipc(tmp.path()), 2);
    assert!(!stale_req.exists());
    assert!(!stale_resp.exists());
    assert!(unrelated.exists());
}

#[test]
fn check_domain_resolution_rejects_invalid_and_handles_unresolved_cleanly() {
    let bad = check_domain_resolution("google.com", 8080);
    assert!(!bad.resolves);
    assert!(bad.detail.contains("Invalid"));

    let missing = check_domain_resolution("nonexistent-localdev-probe-99999.test", 8080);
    assert!(!missing.resolves);
    assert!(!missing.is_loopback_only);
}
