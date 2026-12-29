use std::fs;
use std::process::Command;
use std::thread;
use std::time::Duration;

use chrono::{Duration as ChronoDuration, Utc};
use localdev_domains::{
    EXIT_UNAUTHORIZED_SERVER, EXIT_VALIDATION, HELPER_REQUEST_SCHEMA_VERSION, HelperOperation,
    HelperRequest, HostsEntry, PipeServer, apply_hosts_bytes_to_target, compute_bytes_sha256,
    generate_pipe_name, system_hosts_path, verify_helper_request_bytes,
};
use uuid::Uuid;

fn helper_bin() -> &'static str {
    env!("CARGO_BIN_EXE_localdev-helper")
}

fn valid_hex_sha() -> String {
    "a".repeat(64)
}

#[test]
fn version_flag_exits_zero_and_bad_or_legacy_argv_rejected() {
    let ver = Command::new(helper_bin())
        .arg("--version")
        .output()
        .unwrap();
    assert!(ver.status.success());
    assert!(String::from_utf8_lossy(&ver.stdout).contains("localdev-helper"));

    // Arbitrary exec rejected.
    let bad = Command::new(helper_bin())
        .args(["--exec", "whoami"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(EXIT_VALIDATION));

    // Legacy request-file IPC flag MUST be rejected (removed in Phase 6 M2).
    let legacy = Command::new(helper_bin())
        .args([
            "--request",
            r"C:\tmp\cache\ipc\req.json",
            "--sha256",
            &valid_hex_sha(),
        ])
        .output()
        .unwrap();
    assert_eq!(legacy.status.code(), Some(EXIT_VALIDATION));

    // Bad pipe name / nonce / sha256 rejected before any pipe connect.
    let nonce = Uuid::new_v4().to_string();
    let bad_pipe = Command::new(helper_bin())
        .args([
            "--pipe",
            r"\\.\pipe\localdev-hosts-predictable",
            "--nonce",
            &nonce,
            "--sha256",
            &valid_hex_sha(),
        ])
        .output()
        .unwrap();
    assert_eq!(bad_pipe.status.code(), Some(EXIT_VALIDATION));

    let pipe_name = generate_pipe_name();
    let bad_nonce = Command::new(helper_bin())
        .args([
            "--pipe",
            &pipe_name,
            "--nonce",
            "not-a-uuid",
            "--sha256",
            &valid_hex_sha(),
        ])
        .output()
        .unwrap();
    assert_eq!(bad_nonce.status.code(), Some(EXIT_VALIDATION));

    let bad_sha = Command::new(helper_bin())
        .args(["--pipe", &pipe_name, "--nonce", &nonce, "--sha256", "xyz"])
        .output()
        .unwrap();
    assert_eq!(bad_sha.status.code(), Some(EXIT_VALIDATION));
}

#[test]
fn helper_refuses_rogue_non_studio_pipe_server_without_reading_payload() {
    // This test binary is NOT sibling `localdev-studio.exe`, so the real `localdev-helper.exe`
    // MUST reject the connection via `GetNamedPipeServerProcessId` + exe path verification!
    let pipe_name = generate_pipe_name();
    let mut server = PipeServer::create(&pipe_name).expect("create test pipe server");
    let nonce = Uuid::new_v4().to_string();
    let sha = valid_hex_sha();

    let srv_thread = thread::spawn(move || {
        // Helper may connect briefly to inspect `GetNamedPipeServerProcessId`, then immediately
        // closes without sending/reading any payload bytes.
        let accepted = server.accept_client_with_abort(Duration::from_secs(5), || None);
        if accepted.is_ok() {
            let read = server.read_frame(1024, Duration::from_secs(2));
            assert!(
                read.is_err(),
                "helper must NOT send any frame to an unauthorized pipe server"
            );
        }
    });

    let out = Command::new(helper_bin())
        .args(["--pipe", &pipe_name, "--nonce", &nonce, "--sha256", &sha])
        .output()
        .unwrap();

    srv_thread.join().unwrap();
    assert_eq!(
        out.status.code(),
        Some(EXIT_UNAUTHORIZED_SERVER),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn system_hosts_path_uses_get_system_directory_and_applies_in_memory_without_disk_ipc() {
    let hosts_sys = system_hosts_path().expect("system_hosts_path via GetSystemDirectoryW");
    assert!(
        hosts_sys
            .to_string_lossy()
            .to_ascii_lowercase()
            .ends_with(r"\system32\drivers\etc\hosts")
    );

    let tmp = tempfile::tempdir().unwrap();
    let temp_hosts = tmp.path().join("hosts");
    let orig = b"127.0.0.1 localhost\r\n";
    fs::write(&temp_hosts, orig).unwrap();

    let now = Utc::now();
    let nonce = Uuid::new_v4().to_string();
    let req = HelperRequest {
        schema: HELPER_REQUEST_SCHEMA_VERSION,
        nonce: nonce.clone(),
        created_at: now.to_rfc3339(),
        expires_at: (now + ChronoDuration::seconds(60)).to_rfc3339(),
        operation: HelperOperation::ApplyManagedHosts,
        expected_hosts_sha256: compute_bytes_sha256(orig),
        entries: vec![HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "pipe-m2.test".into(),
        }],
    };
    let req_bytes = serde_json::to_vec(&req).unwrap();
    let req_sha = compute_bytes_sha256(&req_bytes);

    verify_helper_request_bytes(&req_bytes, &req_sha, &nonce, now).unwrap();
    let resp =
        apply_hosts_bytes_to_target(&req_bytes, &req_sha, &nonce, &temp_hosts, now, || Ok(()));
    assert!(resp.ok);
    assert_eq!(resp.entry_count, 1);

    // Zero .json / .resp IPC files created anywhere in temp dir!
    let entries: Vec<_> = fs::read_dir(tmp.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !entries
            .iter()
            .any(|n| n.ends_with(".json") || n.ends_with(".resp"))
    );
}
