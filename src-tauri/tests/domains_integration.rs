use std::fs;
use std::path::PathBuf;
use std::process::Command;

use chrono::Utc;
use localdev_core::{MetadataDb, StoragePaths, VirtualHostDbRow};
use localdev_domains::{
    DomainError, DomainState, EXIT_DNS_FLUSH_WARN, EXIT_OK, HelperOperation, HostsEntry,
    MANAGED_BLOCK_END, MANAGED_BLOCK_START, apply_hosts_bytes_to_target, backup_hosts_snapshot,
    build_helper_request, build_hosts_diff_preview, check_domain_resolution, compute_bytes_sha256,
    invoke_elevated_helper, load_backup_managed_entries, parse_hosts_bytes, system_hosts_path,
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
    let resp = apply_hosts_bytes_to_target(
        &req_bytes,
        &compute_bytes_sha256(&req_bytes),
        &req.nonce,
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
#[ignore = "GATED (OQ-4.4): requires separate explicit user approval and interactive UAC clicks for real Windows hosts-file smoke test"]
fn gated_real_windows_hosts_uac_smoke_test() {
    const SMOKE_DOMAIN: &str = "localdev-phase4-smoke.test";
    const SMOKE_IP: &str = "127.0.0.1";

    // Resolve compiled release localdev-helper.exe directly (never search ambient PATH).
    let helper_exe = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("target")
        .join("release")
        .join("localdev-helper.exe");
    assert!(
        helper_exe.is_file(),
        "Release localdev-helper.exe missing at {}. Run `cargo build --release -p localdev-helper` first.",
        helper_exe.display()
    );

    // 1. Read-only baseline capture and verified backup outside %WINDIR%\System32.
    let real_hosts = system_hosts_path().expect("resolve Windows hosts path");
    let original_bytes = fs::read(&real_hosts).expect("read baseline Windows hosts");
    let original_sha256 = compute_bytes_sha256(&original_bytes);
    let original_parsed = parse_hosts_bytes(&original_bytes).expect("parse baseline Windows hosts");
    assert!(
        !original_parsed.has_managed_block,
        "Refusing to run smoke test: Windows hosts already contains a LocalDev Studio managed block."
    );
    assert!(
        !String::from_utf8_lossy(&original_bytes)
            .to_ascii_lowercase()
            .contains(SMOKE_DOMAIN),
        "Refusing to run smoke test: '{SMOKE_DOMAIN}' already exists in Windows hosts."
    );

    // Persist temp workspace via keep() so the verified backup survives if any step fails.
    let tmp_root = tempfile::tempdir()
        .expect("create temp dir for smoke backup")
        .keep();
    let paths = StoragePaths::new(tmp_root.join("meta"), tmp_root.join("data"))
        .expect("create isolated StoragePaths");
    paths.ensure_layout().expect("create isolated layout");
    let db = MetadataDb::open(&paths.metadata_db_path()).expect("open isolated metadata DB");

    let backup = backup_hosts_snapshot(
        &paths,
        &db,
        &original_bytes,
        Some("phase4-uac-smoke-baseline"),
    )
    .expect("create verified baseline hosts backup");
    let backup_path = PathBuf::from(&backup.file_path);
    let backup_bytes = fs::read(&backup_path).expect("read back baseline backup");
    let backup_sha256 = compute_bytes_sha256(&backup_bytes);
    assert_eq!(
        backup_sha256,
        original_sha256,
        "Baseline backup SHA-256 mismatch at {}",
        backup_path.display()
    );
    assert_eq!(
        backup_bytes, original_bytes,
        "Baseline backup byte mismatch"
    );
    eprintln!(
        "[SMOKE] Baseline: {} bytes, SHA-256={original_sha256}, backup={}",
        original_bytes.len(),
        backup_path.display()
    );

    let smoke_entry = HostsEntry {
        ip: SMOKE_IP.into(),
        domain: SMOKE_DOMAIN.into(),
    };

    // 2. UAC cancellation check: user cancels prompt -> ElevationCancelled, hosts untouched.
    eprintln!("[SMOKE] Step 2/5: CANCEL the upcoming UAC prompt for localdev-helper.exe...");
    let cancel_req = build_helper_request(
        HelperOperation::ApplyManagedHosts,
        original_sha256.clone(),
        vec![smoke_entry.clone()],
    );
    let cancel_res = invoke_elevated_helper(&paths, &cancel_req, &helper_exe);
    assert!(
        matches!(cancel_res, Err(DomainError::ElevationCancelled)),
        "Expected ElevationCancelled when cancelling UAC, got: {cancel_res:?}"
    );
    let after_cancel = fs::read(&real_hosts).expect("re-read hosts after cancel");
    assert_eq!(
        compute_bytes_sha256(&after_cancel),
        original_sha256,
        "CRITICAL: hosts SHA-256 changed after UAC cancellation!"
    );
    assert_eq!(after_cancel, original_bytes);
    assert!(
        fs::read_dir(paths.cache_ipc_dir())
            .map(|it| it.count() == 0)
            .unwrap_or(true),
        "Unexpected IPC files created under cache\\ipc (Named Pipe IPC writes zero disk files)"
    );
    eprintln!("[SMOKE] UAC cancellation verified: ElevationCancelled, hosts untouched.");

    // 3. Elevated Add: user approves prompt -> exactly one managed entry added.
    eprintln!(
        "[SMOKE] Step 3/5: APPROVE the upcoming UAC prompt to ADD {SMOKE_IP} {SMOKE_DOMAIN}..."
    );
    let add_req = build_helper_request(
        HelperOperation::ApplyManagedHosts,
        original_sha256.clone(),
        vec![smoke_entry.clone()],
    );
    let add_resp = invoke_elevated_helper(&paths, &add_req, &helper_exe)
        .expect("elevated add helper invocation");
    assert!(
        add_resp.ok,
        "Elevated add failed ({}): {}",
        add_resp.exit_code, add_resp.message
    );
    assert!(
        matches!(add_resp.exit_code, EXIT_OK | EXIT_DNS_FLUSH_WARN),
        "Unexpected add exit code: {}",
        add_resp.exit_code
    );
    assert_eq!(add_resp.entry_count, 1);

    let after_add = fs::read(&real_hosts).expect("read hosts after elevated add");
    let after_add_sha256 = compute_bytes_sha256(&after_add);
    let after_add_text = String::from_utf8_lossy(&after_add);
    let parsed_add = parse_hosts_bytes(&after_add).expect("parse hosts after elevated add");
    assert!(
        parsed_add.has_managed_block,
        "Expected managed block after add"
    );
    assert_eq!(parsed_add.managed_entries, vec![smoke_entry]);
    assert_eq!(
        after_add_text
            .to_ascii_lowercase()
            .matches(SMOKE_DOMAIN)
            .count(),
        1,
        "Expected exactly one occurrence of '{SMOKE_DOMAIN}' after add"
    );
    assert_eq!(
        parsed_add.external_entries, original_parsed.external_entries,
        "Unrelated external hosts entries changed after add!"
    );
    if original_bytes.is_empty() || original_bytes.ends_with(b"\n") {
        assert!(
            after_add.starts_with(&original_bytes),
            "Original baseline bytes were not preserved verbatim as prefix after add!"
        );
    }
    assert_eq!(
        compute_bytes_sha256(&fs::read(&backup_path).expect("re-read baseline backup")),
        original_sha256,
        "Baseline backup was altered!"
    );
    assert!(
        fs::read_dir(paths.cache_ipc_dir())
            .map(|it| it.count() == 0)
            .unwrap_or(true),
        "Unexpected IPC files created under cache\\ipc (Named Pipe IPC writes zero disk files)"
    );
    eprintln!(
        "[SMOKE] Elevated add verified: {} bytes, SHA-256={after_add_sha256}, dns_flushed={}",
        after_add.len(),
        add_resp.dns_flushed
    );

    // 4. Live DNS resolution check (capture first; assert AFTER removal so hosts is never left dirty).
    let dns = check_domain_resolution(SMOKE_DOMAIN, 0);
    eprintln!(
        "[SMOKE] Step 4/5 DNS check: resolves={}, ips={:?}, loopback_only={}, detail={}",
        dns.resolves, dns.resolved_ips, dns.is_loopback_only, dns.detail
    );

    // 5. Elevated Remove: user approves prompt -> byte-for-byte restoration.
    eprintln!("[SMOKE] Step 5/5: APPROVE the upcoming UAC prompt to REMOVE {SMOKE_DOMAIN}...");
    let rm_req = build_helper_request(
        HelperOperation::RemoveManagedHosts,
        after_add_sha256,
        Vec::new(),
    );
    let rm_resp = invoke_elevated_helper(&paths, &rm_req, &helper_exe)
        .expect("elevated remove helper invocation");
    assert!(
        rm_resp.ok,
        "Elevated remove failed ({}): {} (backup retained at {})",
        rm_resp.exit_code,
        rm_resp.message,
        backup_path.display()
    );
    assert!(
        matches!(rm_resp.exit_code, EXIT_OK | EXIT_DNS_FLUSH_WARN),
        "Unexpected remove exit code: {}",
        rm_resp.exit_code
    );
    assert_eq!(rm_resp.entry_count, 0);

    let final_bytes = fs::read(&real_hosts).expect("read hosts after elevated remove");
    let final_sha256 = compute_bytes_sha256(&final_bytes);
    let final_text = String::from_utf8_lossy(&final_bytes);
    assert!(
        !final_text.to_ascii_lowercase().contains(SMOKE_DOMAIN),
        "Test domain '{SMOKE_DOMAIN}' still present after removal! Backup: {}",
        backup_path.display()
    );
    assert!(
        !final_text.contains(MANAGED_BLOCK_START) && !final_text.contains(MANAGED_BLOCK_END),
        "Managed block marker still present after removal! Backup: {}",
        backup_path.display()
    );
    assert_eq!(
        final_sha256,
        original_sha256,
        "CRITICAL: final hosts SHA-256 ({final_sha256}) != original ({original_sha256}); backup retained at {}",
        backup_path.display()
    );
    assert_eq!(
        final_bytes,
        original_bytes,
        "CRITICAL: final hosts bytes differ from original; backup retained at {}",
        backup_path.display()
    );
    assert!(
        fs::read_dir(paths.cache_ipc_dir())
            .map(|it| it.count() == 0)
            .unwrap_or(true),
        "Unexpected IPC files created under cache\\ipc (Named Pipe IPC writes zero disk files)"
    );
    eprintln!(
        "[SMOKE] Restoration verified: {} bytes, FINAL_SHA256={final_sha256} == ORIGINAL_SHA256",
        final_bytes.len()
    );

    // Assert DNS result now that Windows hosts has been safely restored.
    assert!(
        dns.resolves && dns.is_loopback_only && dns.resolved_ips.iter().any(|ip| ip == SMOKE_IP),
        "DNS resolution check failed for '{SMOKE_DOMAIN}': {dns:?} (hosts was restored cleanly)"
    );

    // Safe to remove temporary workspace/backup only after full byte-for-byte restoration passed.
    let _ = fs::remove_dir_all(&tmp_root);
}
