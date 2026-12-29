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
