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

// ============================================================================
// Phase 6 M2-SEC-6 — C1 & C2 Regression Tests
// ============================================================================

#[test]
fn c1_pipe_binary_dacl_and_kernel_access_check_deny_non_creator_non_admin_token() {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GENERIC_ALL, GENERIC_READ, GENERIC_WRITE, LocalFree,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSidToSidW,
    };
    use windows_sys::Win32::Security::{
        ACCESS_ALLOWED_ACE, ACL, AccessCheck, CreateRestrictedToken, DACL_SECURITY_INFORMATION,
        DuplicateToken, GENERIC_MAPPING, GROUP_SECURITY_INFORMATION, GetAce,
        GetKernelObjectSecurity, GetSecurityDescriptorControl, GetSecurityDescriptorDacl,
        OWNER_SECURITY_INFORMATION, PRIVILEGE_SET, SE_DACL_PROTECTED, SID_AND_ATTRIBUTES,
        SecurityImpersonation, TOKEN_ALL_ACCESS,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;

    fn sid_to_string(sid: *mut c_void) -> String {
        let mut ptr: *mut u16 = std::ptr::null_mut();
        let ok = unsafe { ConvertSidToStringSidW(sid, &mut ptr) };
        assert_ne!(ok, 0, "ConvertSidToStringSidW failed");
        unsafe {
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            LocalFree(ptr.cast());
            s
        }
    }

    let creator_sid = current_user_sid_string().unwrap();
    let pipe_name = generate_pipe_name();
    let server = PipeServer::create(&pipe_name).unwrap();

    let sec_info =
        OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let mut needed = 0u32;
    unsafe {
        GetKernelObjectSecurity(
            server.raw_handle(),
            sec_info,
            std::ptr::null_mut(),
            0,
            &mut needed,
        )
    };
    assert!(needed > 0, "GetKernelObjectSecurity size failed");
    let mut sd_buf = vec![0u8; needed as usize];
    let ok_sd = unsafe {
        GetKernelObjectSecurity(
            server.raw_handle(),
            sec_info,
            sd_buf.as_mut_ptr().cast(),
            needed,
            &mut needed,
        )
    };
    assert_ne!(ok_sd, 0, "GetKernelObjectSecurity failed");
    let sd = sd_buf.as_mut_ptr().cast::<c_void>();

    // 1. Verify SE_DACL_PROTECTED bit is genuinely set in the kernel security descriptor.
    let mut control = 0u16;
    let mut revision = 0u32;
    assert_ne!(
        unsafe { GetSecurityDescriptorControl(sd, &mut control, &mut revision) },
        0
    );
    assert_ne!(
        control & SE_DACL_PROTECTED,
        0,
        "Pipe SD must have SE_DACL_PROTECTED set (inheritance stripped)"
    );

    // 2. Parse actual binary ACEs: MUST contain strictly 2 allow ACEs (creator + BA), zero others.
    let mut dacl_present = 0i32;
    let mut dacl_defaulted = 0i32;
    let mut p_dacl: *mut ACL = std::ptr::null_mut();
    assert_ne!(
        unsafe {
            GetSecurityDescriptorDacl(sd, &mut dacl_present, &mut p_dacl, &mut dacl_defaulted)
        },
        0
    );
    assert_ne!(dacl_present, 0);
    assert!(!p_dacl.is_null());
    let ace_count = unsafe { (*p_dacl).AceCount } as usize;
    assert_eq!(ace_count, 2, "Pipe DACL must contain strictly 2 ACEs");

    const PIPE_FILE_ALL_ACCESS: u32 = 0x001F_01FF; // Kernel-mapped GENERIC_ALL for Named Pipes
    const PIPE_FILE_GENERIC_RW: u32 = 0x0012_019F; // Kernel-mapped GENERIC_READ | GENERIC_WRITE (no DELETE/WRITE_DAC/WRITE_OWNER)
    const WRITE_DAC_MASK: u32 = 0x0004_0000;
    const WRITE_OWNER_MASK: u32 = 0x0008_0000;
    const DELETE_MASK: u32 = 0x0001_0000;

    let mut seen_creator = false;
    let mut seen_ba = false;
    for i in 0..ace_count {
        let mut p_ace: *mut c_void = std::ptr::null_mut();
        assert_ne!(unsafe { GetAce(p_dacl, i as u32, &mut p_ace) }, 0);
        let ace = unsafe { &*(p_ace as *const ACCESS_ALLOWED_ACE) };
        assert_eq!(
            ace.Header.AceType, ACCESS_ALLOWED_ACE_TYPE,
            "Unexpected ACE type at index {i}"
        );
        let sid_ptr = (&ace.SidStart as *const u32) as *mut c_void;
        let sid_str = sid_to_string(sid_ptr);
        if sid_str == creator_sid {
            assert!(
                ace.Mask == GENERIC_ALL || ace.Mask == PIPE_FILE_ALL_ACCESS,
                "Creator ACE must grant full pipe access (0x{PIPE_FILE_ALL_ACCESS:x}), got 0x{:x}",
                ace.Mask
            );
            seen_creator = true;
        } else if sid_str == "S-1-5-32-544" {
            // BUILTIN\Administrators: GR|GW only (no WRITE_DAC/WRITE_OWNER/DELETE).
            assert!(
                ace.Mask == (GENERIC_READ | GENERIC_WRITE) || ace.Mask == PIPE_FILE_GENERIC_RW,
                "BA ACE must grant strictly GR|GW (0x{PIPE_FILE_GENERIC_RW:x}), got 0x{:x}",
                ace.Mask
            );
            assert_eq!(
                ace.Mask & (WRITE_DAC_MASK | WRITE_OWNER_MASK | DELETE_MASK),
                0,
                "BA ACE must NOT grant WRITE_DAC, WRITE_OWNER, or DELETE"
            );
            seen_ba = true;
        } else {
            panic!("Unexpected SID granted access in pipe DACL: {sid_str}");
        }
    }
    assert!(seen_creator, "Creator SID ACE missing");
    assert!(seen_ba, "BUILTIN\\Administrators ACE missing");

    // 3. Kernel AccessCheck using a restricted impersonation token with creator SID AND
    //    BUILTIN\Administrators disabled (simulates an unrelated non-admin local User B).
    let mut proc_token = std::ptr::null_mut();
    assert_ne!(
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut proc_token) },
        0,
        "OpenProcessToken failed"
    );

    let to_wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let mut creator_sid_raw: *mut c_void = std::ptr::null_mut();
    let mut ba_sid_raw: *mut c_void = std::ptr::null_mut();
    assert_ne!(
        unsafe { ConvertStringSidToSidW(to_wide(&creator_sid).as_ptr(), &mut creator_sid_raw) },
        0
    );
    assert_ne!(
        unsafe { ConvertStringSidToSidW(to_wide("S-1-5-32-544").as_ptr(), &mut ba_sid_raw) },
        0
    );

    let deny_only = [
        SID_AND_ATTRIBUTES {
            Sid: creator_sid_raw,
            Attributes: 0,
        },
        SID_AND_ATTRIBUTES {
            Sid: ba_sid_raw,
            Attributes: 0,
        },
    ];
    let mut restricted_tok = std::ptr::null_mut();
    let ok_rt = unsafe {
        CreateRestrictedToken(
            proc_token,
            0,
            deny_only.len() as u32,
            deny_only.as_ptr(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            &mut restricted_tok,
        )
    };
    unsafe {
        LocalFree(creator_sid_raw);
        LocalFree(ba_sid_raw);
        CloseHandle(proc_token);
    }
    assert_ne!(ok_rt, 0, "CreateRestrictedToken failed");

    let mut imp_tok = std::ptr::null_mut();
    let ok_dup = unsafe { DuplicateToken(restricted_tok, SecurityImpersonation, &mut imp_tok) };
    unsafe { CloseHandle(restricted_tok) };
    assert_ne!(ok_dup, 0, "DuplicateToken failed");

    // Standard Windows Named Pipe generic mapping (FILE_GENERIC_* rights).
    let gm = GENERIC_MAPPING {
        GenericRead: 0x0012_0089,
        GenericWrite: 0x0012_0116,
        GenericExecute: 0x0012_00A0,
        GenericAll: 0x001F_01FF,
    };
    let desired_access = 0x0012_0089u32 | 0x0012_0116u32; // FILE_GENERIC_READ | FILE_GENERIC_WRITE
    let mut priv_buf = [0u8; 256];
    let mut priv_len = priv_buf.len() as u32;
    let mut granted = 0u32;
    let mut access_status = 1i32;
    let ok_ac = unsafe {
        AccessCheck(
            sd,
            imp_tok,
            desired_access,
            &gm,
            priv_buf.as_mut_ptr().cast::<PRIVILEGE_SET>(),
            &mut priv_len,
            &mut granted,
            &mut access_status,
        )
    };
    unsafe { CloseHandle(imp_tok) };
    assert_ne!(
        ok_ac,
        0,
        "AccessCheck API call failed: {}",
        std::io::Error::last_os_error()
    );
    assert_eq!(
        access_status, 0,
        "Non-creator, non-BA token MUST be denied access to live pipe SD (granted=0x{granted:x})"
    );
}

#[test]
fn c2_pipe_server_configures_and_enforces_reject_remote_clients() {
    use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, OPEN_EXISTING, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    };
    use windows_sys::Win32::System::Pipes::PIPE_REJECT_REMOTE_CLIENTS;

    let pipe_name = generate_pipe_name();
    let short_name = pipe_name.strip_prefix(r"\\.\pipe\").unwrap().to_string();
    let mut server = PipeServer::create(&pipe_name).unwrap();

    // 1. Verify the exact dwPipeMode passed into CreateNamedPipeW includes PIPE_REJECT_REMOTE_CLIENTS.
    assert_ne!(
        server.pipe_mode() & PIPE_REJECT_REMOTE_CLIENTS,
        0,
        "PipeServer must pass PIPE_REJECT_REMOTE_CLIENTS to CreateNamedPipeW"
    );

    // 2. Dynamically attempt opening the live pipe over SMB loopback (\\127.0.0.1 and \\<COMPUTERNAME>).
    //    `PIPE_REJECT_REMOTE_CLIENTS` MUST prevent remote/network-path connections.
    let srv_thread = thread::spawn(move || {
        let _ = server.accept_client_with_abort(Duration::from_millis(800), || None);
    });

    let computer = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "localhost".into());
    for remote_path in [
        format!(r"\\127.0.0.1\pipe\{short_name}"),
        format!(r"\\{computer}\pipe\{short_name}"),
    ] {
        let wide: Vec<u16> = remote_path
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let h = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                std::ptr::null_mut(),
            )
        };
        if h != INVALID_HANDLE_VALUE && !h.is_null() {
            unsafe { windows_sys::Win32::Foundation::CloseHandle(h) };
            panic!(
                "Remote/network pipe open MUST be rejected when PIPE_REJECT_REMOTE_CLIENTS is set: {remote_path}"
            );
        }
        let os_err = std::io::Error::last_os_error();
        eprintln!(
            "[C2] Remote pipe open rejected as expected: {remote_path} -> os_err={:?} ({os_err})",
            os_err.raw_os_error()
        );
    }

    srv_thread.join().unwrap();
}
