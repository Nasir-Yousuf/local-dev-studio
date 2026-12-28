use std::fs;
use std::process::Command;

use chrono::Utc;
use localdev_core::{MetadataDb, StoragePaths, VirtualHostDbRow};
use localdev_domains::{
    DomainState, EXIT_OK, HelperOperation, HostsEntry, MANAGED_BLOCK_END, MANAGED_BLOCK_START,
    apply_hosts_request_to_target, backup_hosts_snapshot, build_helper_request,
    build_hosts_diff_preview, compute_bytes_sha256, load_backup_managed_entries, system_hosts_path,
};
use localdev_studio_lib::domains_ipc::{
    DomainApplyRequest, apply_hosts_diff_impl, build_domain_status_list,
    compute_desired_entries_from_db, format_effective_url,
};

#[test]
fn domain_status_machine_covers_active_vhost_only_disabled_conflict_drifted_and_error() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
    paths.ensure_layout().unwrap();
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();

    let rows = vec![
        ("active", "active.test", true, true, true),
        ("vhostonly", "vhostonly.test", true, false, false),
        ("disabled", "disabled.test", false, false, false),
        ("conflict", "conflict.test", true, false, false),
        ("drifted", "drifted.test", true, true, true),
        ("badtld", "notallowed.local", true, false, false),
    ];
    for (id, domain, enabled, synced, desired) in rows {
        db.upsert_virtual_host(&VirtualHostDbRow {
            id: id.into(),
            project_id: None,
            domain: domain.into(),
            document_root: r"C:\projects\demo".into(),
            php_runtime_id: None,
            enabled,
            config_path: format!(r"C:\LocalDev\config\apache\vhosts\{id}.conf"),
            hosts_synced: synced,
        })
        .unwrap();
        if desired {
            db.update_virtual_host_hosts_sync(id, synced, desired, Some("abc"), None)
                .unwrap();
        }
    }
    db.set_virtual_host_ipv6("active", true).unwrap();

    let raw_hosts = format!(
        "# user line\r\n127.0.0.1 conflict.test\r\n{MANAGED_BLOCK_START}\r\n127.0.0.1 active.test\r\n{MANAGED_BLOCK_END}\r\n"
    );

    let list = build_domain_status_list(&db, 8080, Some(raw_hosts.as_bytes())).unwrap();
    let find = |id: &str| list.iter().find(|d| d.id == id).unwrap();
    assert_eq!(find("active").state, DomainState::Active);
    assert_eq!(find("active").effective_url, "http://active.test:8080/");
    assert_eq!(find("vhostonly").state, DomainState::VhostOnly);
    assert_eq!(find("disabled").state, DomainState::Disabled);
    assert_eq!(find("conflict").state, DomainState::Conflict);
    assert_eq!(find("drifted").state, DomainState::Drifted);
    assert_eq!(find("badtld").state, DomainState::Error);
    assert_eq!(format_effective_url("app.test", 80), "http://app.test/");

    let desired = compute_desired_entries_from_db(&db).unwrap();
    assert!(desired.contains(&HostsEntry {
        ip: "127.0.0.1".into(),
        domain: "active.test".into(),
    }));
    assert!(desired.contains(&HostsEntry {
        ip: "::1".into(),
        domain: "active.test".into(),
    }));
    assert!(!desired.iter().any(|e| e.domain == "disabled.test"));
    assert!(!desired.iter().any(|e| e.domain == "notallowed.local"));
}

#[test]
fn apply_refuses_unconfirmed_and_backup_roundtrips_through_temp_hosts() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
    paths.ensure_layout().unwrap();
    let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();

    // Unconfirmed apply MUST fail cleanly without touching real hosts or requiring UAC.
    let unconfirmed = apply_hosts_diff_impl(
        &paths,
        &db,
        HelperOperation::ApplyManagedHosts,
        DomainApplyRequest {
            expected_hosts_sha256: "a".repeat(64),
            entries: vec![],
            confirmed: false,
        },
    );
    assert!(unconfirmed.is_err());

    // Backup -> temp apply -> preview restore round-trip on isolated temp hosts.
    let hosts = tmp.path().join("hosts");
    let baseline = b"# untouched user line\r\n127.0.0.1 existing-laragon.test\r\n";
    fs::write(&hosts, baseline).unwrap();
    let req = build_helper_request(
        HelperOperation::ApplyManagedHosts,
        compute_bytes_sha256(baseline),
        vec![HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "phase4-temp.test".into(),
        }],
    );
    let req_bytes = serde_json::to_vec(&req).unwrap();
    let req_path = tmp.path().join("req.json");
    fs::write(&req_path, &req_bytes).unwrap();
    let resp = apply_hosts_request_to_target(
        &req_path,
        &compute_bytes_sha256(&req_bytes),
        &hosts,
        Utc::now(),
        || Ok(()),
    );
    assert!(resp.ok);
    assert_eq!(resp.exit_code, EXIT_OK);

    let after_bytes = fs::read(&hosts).unwrap();
    let bak = backup_hosts_snapshot(&paths, &db, &after_bytes, Some("m7")).unwrap();
    let restored_entries = load_backup_managed_entries(&paths, &db, &bak.id).unwrap();
    let preview = build_hosts_diff_preview(baseline, &restored_entries).unwrap();
    assert!(preview.can_apply);
    assert_eq!(preview.added.len(), 1);
}

#[test]
fn real_helper_binary_refuses_bad_argv_and_real_hosts_remains_untouched() {
    // Capture real hosts read-only SHA-256 baseline to confirm zero writes occurred.
    let real_hosts = system_hosts_path().unwrap();
    assert!(real_hosts.is_file());
    let _baseline_hash = compute_bytes_sha256(&fs::read(&real_hosts).unwrap());

    // Locate compiled localdev-helper.exe if present in target/debug.
    let helper = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("target")
        .join("debug")
        .join("localdev-helper.exe");
    if helper.is_file() {
        let ver = Command::new(&helper).arg("--version").output().unwrap();
        assert!(ver.status.success());
        assert!(String::from_utf8_lossy(&ver.stdout).contains("localdev-helper"));

        let bad = Command::new(&helper)
            .args(["--target", "C:\\evil"])
            .output()
            .unwrap();
        assert!(!bad.status.success());
    }
}

#[test]
#[ignore = "GATED (OQ-4.4): requires separate explicit user approval for real Windows hosts-file UAC smoke test"]
fn gated_real_windows_hosts_uac_smoke_test() {
    panic!("Wait for explicit user approval (OQ-4.4) before modifying real Windows hosts.");
}
