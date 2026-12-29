//! Standalone minimal elevated helper for LocalDev Studio (Option B: Named Pipe IPC).
//!
//! Security boundary:
//! - NO Tauri, NO WebView2, NO Tokio, NO SQLite, NO network, NO unrestricted shell execution.
//! - NO request files, NO response files, NO elevated arbitrary file deletion.
//! - Accepts ONLY `--version` or `--pipe \\.\pipe\localdev-hosts-<32hex> --nonce <uuid-v4> --sha256 <64-hex>`.
//! - Connects with `SECURITY_IDENTIFICATION` (prevents elevated token impersonation).
//! - Authenticates pipe server via `GetNamedPipeServerProcessId` + sibling `localdev-studio.exe`.
//! - Resolves `hosts` and `ipconfig.exe` strictly via `GetSystemDirectoryW`.

use std::os::windows::process::CommandExt;
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use chrono::Utc;
use localdev_domains::{
    EXIT_IO_ERROR, EXIT_UNAUTHORIZED_SERVER, EXIT_VALIDATION, MAX_HELPER_REQUEST_BYTES,
    MAX_HELPER_RESPONSE_BYTES, PipeClient, apply_hosts_bytes_to_target, error_to_exit_code,
    expected_studio_executable, system_hosts_path, validate_nonce_uuid_v4, validate_pipe_name,
    validate_sha256_hex,
};
use localdev_win::{CREATE_NO_WINDOW, windows_system32_dir};

const PIPE_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const PIPE_IO_TIMEOUT: Duration = Duration::from_secs(5);

fn flush_dns_ipconfig() -> Result<(), String> {
    let sys32 =
        windows_system32_dir().map_err(|e| format!("Failed to resolve System32 directory: {e}"))?;
    let ipconfig = sys32.join("ipconfig.exe");
    let output = Command::new(&ipconfig)
        .arg("/flushdns")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed to launch ipconfig.exe: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "ipconfig.exe /flushdns exited with {:?}",
            output.status.code()
        ))
    }
}

fn run() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 2 && args[1] == "--version" {
        println!("localdev-helper {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }

    if args.len() != 7 || args[1] != "--pipe" || args[3] != "--nonce" || args[5] != "--sha256" {
        eprintln!(
            "Usage: localdev-helper --pipe <\\\\.\\pipe\\localdev-hosts-32hex> --nonce <uuid-v4> --sha256 <64-hex>"
        );
        return EXIT_VALIDATION;
    }

    let pipe_name = &args[2];
    let expected_nonce = &args[4];
    let expected_sha = &args[6];

    if let Err(e) = validate_pipe_name(pipe_name) {
        eprintln!("Refused pipe name: {e}");
        return EXIT_VALIDATION;
    }
    if let Err(e) = validate_nonce_uuid_v4(expected_nonce) {
        eprintln!("Refused nonce: {e}");
        return EXIT_VALIDATION;
    }
    if let Err(e) = validate_sha256_hex(expected_sha, "request sha256") {
        eprintln!("Refused request sha256: {e}");
        return EXIT_VALIDATION;
    }

    let expected_studio = match expected_studio_executable() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Failed to resolve expected sibling Studio binary: {e}");
            return EXIT_UNAUTHORIZED_SERVER;
        }
    };

    let (client, _server_identity) =
        match PipeClient::connect_and_verify(pipe_name, &expected_studio, PIPE_CONNECT_TIMEOUT) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("Refused named pipe connection: {e}");
                return error_to_exit_code(&e);
            }
        };

    let raw_req = match client.read_frame(MAX_HELPER_REQUEST_BYTES, PIPE_IO_TIMEOUT) {
        Ok(bytes) => bytes,
        Err(e) => {
            eprintln!("Failed to read helper request frame: {e}");
            return error_to_exit_code(&e);
        }
    };

    let hosts_path = match system_hosts_path() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Failed to resolve Windows hosts path: {e}");
            return EXIT_VALIDATION;
        }
    };

    let resp = apply_hosts_bytes_to_target(
        &raw_req,
        expected_sha,
        expected_nonce,
        &hosts_path,
        Utc::now(),
        flush_dns_ipconfig,
    );

    if let Ok(resp_bytes) = serde_json::to_vec(&resp) {
        if resp_bytes.len() <= MAX_HELPER_RESPONSE_BYTES {
            if let Err(e) =
                client.write_frame(&resp_bytes, MAX_HELPER_RESPONSE_BYTES, PIPE_IO_TIMEOUT)
            {
                eprintln!("Failed to send helper response frame: {e}");
                return EXIT_IO_ERROR;
            }
        } else {
            eprintln!("Serialized response exceeded maximum allowed size.");
            return EXIT_IO_ERROR;
        }
    }

    resp.exit_code
}

fn main() -> ExitCode {
    let code = run();
    ExitCode::from(code.clamp(0, 255) as u8)
}
