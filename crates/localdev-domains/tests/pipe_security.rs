use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use localdev_domains::{
    DomainError, HelperResponse, MAX_HELPER_REQUEST_BYTES, MAX_HELPER_RESPONSE_BYTES,
    PIPE_NAME_PREFIX, PipeClient, PipeServer, build_pipe_sddl, generate_pipe_name,
    validate_nonce_uuid_v4, validate_pipe_name,
};
use localdev_win::current_user_sid_string;
use uuid::Uuid;

#[test]
fn pipe_name_nonce_and_sddl_validation_enforced() {
    let name1 = generate_pipe_name();
    let name2 = generate_pipe_name();
    assert_ne!(name1, name2, "pipe names must be CSPRNG unique");
    assert!(validate_pipe_name(&name1).is_ok());

    for bad in [
        "",
        r"\\.\pipe\localdev-hosts-test",
        r"\\.\pipe\localdev-hosts-1234",
        r"\\.\pipe\localdev-hosts-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        r"\\.\pipe\other-0123456789abcdef0123456789abcdef",
        r"\\server\pipe\localdev-hosts-0123456789abcdef0123456789abcdef",
        r"\\.\pipe\localdev-hosts-0123456789abcdef0123456789abcde",
        r"\\.\pipe\localdev-hosts-0123456789abcdef0123456789abcdef0",
        r"\\.\pipe\localdev-hosts-0123456789abcdef0123456789abcdeg",
        &format!("{PIPE_NAME_PREFIX}0123456789abcdef0123456789abcdef\\..\\x"),
    ] {
        assert!(
            validate_pipe_name(bad).is_err(),
            "bad pipe name must be rejected: {bad}"
        );
    }

    let valid_nonce = Uuid::new_v4().to_string();
    assert!(validate_nonce_uuid_v4(&valid_nonce).is_ok());
    assert!(validate_nonce_uuid_v4(&valid_nonce.to_ascii_uppercase()).is_err());
    assert!(validate_nonce_uuid_v4("predictable-nonce").is_err());
    assert!(validate_nonce_uuid_v4("00000000-0000-0000-0000-000000000000").is_err());

    let sid = current_user_sid_string().unwrap();
    let sddl = build_pipe_sddl(&sid).unwrap();
    assert!(sddl.starts_with("D:P("));
    assert!(sddl.contains(&sid));
    assert!(sddl.contains(";;;BA)"));
    assert!(!sddl.contains(";;;WD)"));
    assert!(!sddl.contains(";;;AU)"));
    assert!(build_pipe_sddl("S-1-5-21-123)(A;;GA;;;WD").is_err());
    assert!(build_pipe_sddl("not-a-sid").is_err());
}

#[test]
fn pipe_server_enforces_first_instance_and_protected_dacl() {
    let pipe_name = generate_pipe_name();
    let server = PipeServer::create(&pipe_name).expect("first pipe server must succeed");

    // Second server on the same pipe name MUST fail (FILE_FLAG_FIRST_PIPE_INSTANCE).
    assert!(
        PipeServer::create(&pipe_name).is_err(),
        "second pipe server instance must be refused"
    );

    // Inspect actual OS-enforced kernel DACL on the live pipe handle.
    let sid = current_user_sid_string().unwrap();
    let dacl = server.dacl_sddl().expect("query pipe DACL");
    assert!(dacl.starts_with("D:P"), "DACL must be protected: {dacl}");
    assert!(
        dacl.contains(&sid),
        "DACL must allow creator SID {sid}: {dacl}"
    );
    assert!(
        dacl.contains(";;;BA)"),
        "DACL must allow BUILTIN\\Administrators for OTS UAC: {dacl}"
    );
    assert!(
        !dacl.contains(";;;WD)"),
        "DACL must NOT grant Everyone: {dacl}"
    );
    assert!(
        !dacl.contains(";;;AU)"),
        "DACL must NOT grant Authenticated Users: {dacl}"
    );
}

#[test]
fn pipe_client_authenticates_expected_server_exe_and_rejects_wrong_exe() {
    // 1. Accepted when expected server exe matches the actual pipe server process.
    let pipe_ok = generate_pipe_name();
    let mut server_ok = PipeServer::create(&pipe_ok).unwrap();
    let self_exe = std::env::current_exe().unwrap();

    let srv_thread = thread::spawn(move || {
        server_ok
            .accept_client_with_abort(Duration::from_secs(5), || None)
            .unwrap();
        let pid = server_ok.client_process_id().unwrap();
        assert_eq!(pid, std::process::id());
        server_ok
            .write_frame(
                b"PING_REQ",
                MAX_HELPER_REQUEST_BYTES,
                Duration::from_secs(5),
            )
            .unwrap();
        let reply = server_ok
            .read_frame(MAX_HELPER_RESPONSE_BYTES, Duration::from_secs(5))
            .unwrap();
        assert_eq!(reply, b"PONG_RESP");
    });

    let (client, ident) =
        PipeClient::connect_and_verify(&pipe_ok, &self_exe, Duration::from_secs(5)).unwrap();
    assert_eq!(ident.pid, std::process::id());
    let got = client
        .read_frame(MAX_HELPER_REQUEST_BYTES, Duration::from_secs(5))
        .unwrap();
    assert_eq!(got, b"PING_REQ");
    client
        .write_frame(
            b"PONG_RESP",
            MAX_HELPER_RESPONSE_BYTES,
            Duration::from_secs(5),
        )
        .unwrap();
    drop(client);
    srv_thread.join().unwrap();

    // 2. Rejected when expected server exe does NOT match the pipe server binary.
    let pipe_bad = generate_pipe_name();
    let mut server_bad = PipeServer::create(&pipe_bad).unwrap();
    let srv_bad_thread = thread::spawn(move || {
        let _ = server_bad.accept_client_with_abort(Duration::from_secs(5), || None);
    });
    let wrong_exe = PathBuf::from(r"C:\nonexistent\localdev-studio.exe");
    let err = PipeClient::connect_and_verify(&pipe_bad, &wrong_exe, Duration::from_secs(5));
    assert!(
        matches!(err, Err(DomainError::PermissionDenied(_))),
        "mismatched server exe must be rejected"
    );
    srv_bad_thread.join().unwrap();
}

#[test]
fn pipe_rejects_zero_oversized_truncated_and_malformed_response_frames() {
    let pipe_name = generate_pipe_name();
    let mut server = PipeServer::create(&pipe_name).unwrap();
    let self_exe = std::env::current_exe().unwrap();

    let srv_thread = thread::spawn(move || {
        server
            .accept_client_with_abort(Duration::from_secs(5), || None)
            .unwrap();
        // Oversized frame rejected before allocation.
        assert!(server.read_frame(64, Duration::from_secs(5)).is_err());
        // Zero-length frame rejected.
        assert!(
            server
                .write_frame(b"", MAX_HELPER_REQUEST_BYTES, Duration::from_secs(5))
                .is_err()
        );
        // Oversized outgoing frame rejected.
        assert!(
            server
                .write_frame(
                    &vec![b'a'; MAX_HELPER_REQUEST_BYTES + 1],
                    MAX_HELPER_REQUEST_BYTES,
                    Duration::from_secs(5),
                )
                .is_err()
        );
        // Disconnect immediately -> client sees EOF/error.
        drop(server);
    });

    let (client, _) =
        PipeClient::connect_and_verify(&pipe_name, &self_exe, Duration::from_secs(5)).unwrap();
    assert!(
        client
            .write_frame(&[b'x'; 128], 1024, Duration::from_secs(5))
            .is_ok()
    );
    assert!(
        client
            .read_frame(MAX_HELPER_REQUEST_BYTES, Duration::from_secs(5))
            .is_err()
    );
    drop(client);
    srv_thread.join().unwrap();

    // Malformed HelperResponse JSON (unknown field) MUST be rejected.
    let bad_resp = br#"{"ok":true,"exit_code":0,"entry_count":0,"dns_flushed":true,"message":"ok","sneaky":1}"#;
    assert!(serde_json::from_slice::<HelperResponse>(bad_resp).is_err());
}

#[test]
fn pipe_handles_connect_timeout_abort_and_response_timeout() {
    let pipe_abort = generate_pipe_name();
    let mut srv_abort = PipeServer::create(&pipe_abort).unwrap();
    let abort_err = srv_abort
        .accept_client_with_abort(Duration::from_secs(5), || {
            Some("helper exited early".into())
        })
        .unwrap_err();
    assert!(abort_err.to_string().contains("helper exited early"));

    let pipe_to = generate_pipe_name();
    let mut srv_to = PipeServer::create(&pipe_to).unwrap();
    let to_err = srv_to
        .accept_client_with_abort(Duration::from_millis(120), || None)
        .unwrap_err();
    assert!(to_err.to_string().to_lowercase().contains("timed out"));

    let pipe_rto = generate_pipe_name();
    let mut srv_rto = PipeServer::create(&pipe_rto).unwrap();
    let self_exe = std::env::current_exe().unwrap();
    let t = thread::spawn(move || {
        srv_rto
            .accept_client_with_abort(Duration::from_secs(5), || None)
            .unwrap();
        // Hold open without replying -> client read_frame MUST time out cleanly.
        thread::sleep(Duration::from_millis(350));
    });
    let (client, _) =
        PipeClient::connect_and_verify(&pipe_rto, &self_exe, Duration::from_secs(5)).unwrap();
    let rto = client.read_frame(MAX_HELPER_REQUEST_BYTES, Duration::from_millis(100));
    assert!(rto.is_err());
    drop(client);
    t.join().unwrap();
}

#[test]
fn validate_launched_helper_handle_fails_closed_on_null_or_zero_pid() {
    use localdev_domains::validate_launched_helper_handle;

    assert!(matches!(
        validate_launched_helper_handle(true, 1234),
        Err(DomainError::PermissionDenied(_))
    ));
    assert!(matches!(
        validate_launched_helper_handle(true, 0),
        Err(DomainError::PermissionDenied(_))
    ));
    assert!(matches!(
        validate_launched_helper_handle(false, 0),
        Err(DomainError::PermissionDenied(_))
    ));
    assert_eq!(validate_launched_helper_handle(false, 4242).unwrap(), 4242);
}

#[test]
fn validate_expected_server_executable_blocks_missing_dir_and_reparse_parent() {
    use localdev_domains::validate_expected_server_executable;
    use std::fs;
    use std::process::Command;

    let tmp = tempfile::tempdir().unwrap();

    // 1. Valid regular file passes.
    let valid = tmp.path().join("localdev-studio.exe");
    fs::write(&valid, b"MZ-dummy").unwrap();
    assert_eq!(validate_expected_server_executable(&valid).unwrap(), valid);

    // 2. Missing executable rejected.
    let missing = tmp.path().join("missing-studio.exe");
    assert!(matches!(
        validate_expected_server_executable(&missing),
        Err(DomainError::PermissionDenied(_))
    ));

    // 3. Directory instead of file rejected.
    let dir_target = tmp.path().join("studio-dir");
    fs::create_dir_all(&dir_target).unwrap();
    assert!(matches!(
        validate_expected_server_executable(&dir_target),
        Err(DomainError::PermissionDenied(_))
    ));

    // 4. Executable inside a real Windows junction (reparse-point parent) MUST be rejected
    //    before any canonicalize() call can resolve it to the target!
    let real_dir = tmp.path().join("real");
    fs::create_dir_all(&real_dir).unwrap();
    let real_exe = real_dir.join("localdev-studio.exe");
    fs::write(&real_exe, b"MZ-target").unwrap();
    let junc_dir = tmp.path().join("junc");
    let status = Command::new("cmd.exe")
        .args([
            "/C",
            "mklink",
            "/J",
            &junc_dir.display().to_string(),
            &real_dir.display().to_string(),
        ])
        .status()
        .unwrap();
    assert!(status.success(), "mklink /J failed");
    let via_junc = junc_dir.join("localdev-studio.exe");
    let err = validate_expected_server_executable(&via_junc);
    let _ = fs::remove_dir(&junc_dir);
    assert!(
        matches!(err, Err(DomainError::PermissionDenied(_))),
        "reparse-point parent must be refused before canonicalize(): {err:?}"
    );
}

#[test]
fn validate_helper_response_consistency_checks_all_invariants() {
    use localdev_domains::{
        EXIT_DNS_FLUSH_WARN, EXIT_IO_ERROR, EXIT_OK, EXIT_VALIDATION, HelperOperation, HostsEntry,
        build_helper_request, validate_helper_response_consistency,
    };

    let prev_sha = "1".repeat(64);
    let new_sha = "2".repeat(64);
    let req = build_helper_request(
        HelperOperation::ApplyManagedHosts,
        prev_sha.clone(),
        vec![HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "m21.test".into(),
        }],
    );

    // Valid EXIT_OK response.
    let ok_resp = HelperResponse {
        ok: true,
        exit_code: EXIT_OK,
        previous_hosts_sha256: Some(prev_sha.clone()),
        new_hosts_sha256: Some(new_sha.clone()),
        entry_count: 1,
        dns_flushed: true,
        message: "ok".into(),
    };
    assert!(validate_helper_response_consistency(&req, 1, &ok_resp).is_ok());

    // Valid EXIT_DNS_FLUSH_WARN response.
    let warn_resp = HelperResponse {
        exit_code: EXIT_DNS_FLUSH_WARN,
        dns_flushed: false,
        ..ok_resp.clone()
    };
    assert!(validate_helper_response_consistency(&req, 1, &warn_resp).is_ok());

    // Previous hash mismatch -> rejected.
    let bad_prev = HelperResponse {
        previous_hosts_sha256: Some("f".repeat(64)),
        ..ok_resp.clone()
    };
    assert!(validate_helper_response_consistency(&req, 1, &bad_prev).is_err());

    // Missing new_hosts_sha256 -> rejected.
    let no_new = HelperResponse {
        new_hosts_sha256: None,
        ..ok_resp.clone()
    };
    assert!(validate_helper_response_consistency(&req, 1, &no_new).is_err());

    // Invalid exit code with ok=true -> rejected.
    let bad_code = HelperResponse {
        exit_code: EXIT_VALIDATION,
        ..ok_resp.clone()
    };
    assert!(validate_helper_response_consistency(&req, 1, &bad_code).is_err());

    // Inconsistent dns_flushed flags -> rejected.
    let bad_dns_ok = HelperResponse {
        dns_flushed: false,
        ..ok_resp.clone()
    };
    assert!(validate_helper_response_consistency(&req, 1, &bad_dns_ok).is_err());
    let bad_dns_warn = HelperResponse {
        exit_code: EXIT_DNS_FLUSH_WARN,
        dns_flushed: true,
        ..ok_resp.clone()
    };
    assert!(validate_helper_response_consistency(&req, 1, &bad_dns_warn).is_err());

    // Entry count mismatch -> rejected.
    assert!(validate_helper_response_consistency(&req, 2, &ok_resp).is_err());

    // ok=false with success exit code -> rejected; ok=false with error exit code -> accepted.
    let fake_fail = HelperResponse {
        ok: false,
        exit_code: EXIT_OK,
        previous_hosts_sha256: None,
        new_hosts_sha256: None,
        entry_count: 0,
        dns_flushed: false,
        message: "contradiction".into(),
    };
    assert!(validate_helper_response_consistency(&req, 1, &fake_fail).is_err());
    let real_fail = HelperResponse {
        exit_code: EXIT_IO_ERROR,
        ..fake_fail
    };
    assert!(validate_helper_response_consistency(&req, 1, &real_fail).is_ok());
}
