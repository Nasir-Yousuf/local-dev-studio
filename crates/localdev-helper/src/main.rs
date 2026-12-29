//! Standalone minimal elevated helper for LocalDev Studio.
//!
//! Security boundary:
//! - NO Tauri, NO WebView2, NO Tokio, NO SQLite, NO network, NO unrestricted shell execution.
//! - Accepts ONLY `--version` or `--request <abs-json-path> --sha256 <64-hex>`.
//! - Target hosts path is ALWAYS dynamically resolved `%SystemRoot%\System32\drivers\etc\hosts`.
//! - Sibling backup is ALWAYS fixed `hosts.localdev.last.bak`.
//! - Flushes DNS exclusively via official `%SystemRoot%\System32\ipconfig.exe /flushdns`.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

use chrono::Utc;
use localdev_domains::{
    EXIT_VALIDATION, HelperResponse, apply_hosts_request_to_target, error_to_exit_code,
    secure_unlink_file, system_hosts_path, validate_helper_request_path, validate_sha256_hex,
    write_response_no_reparse,
};
use localdev_win::CREATE_NO_WINDOW;

fn flush_dns_ipconfig() -> Result<(), String> {
    let win_dir = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
        .ok_or_else(|| "SystemRoot not set.".to_string())?;
    let ipconfig = win_dir.join("System32").join("ipconfig.exe");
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

    if args.len() != 5 || args[1] != "--request" || args[3] != "--sha256" {
        eprintln!("Usage: localdev-helper --request <abs-json-path> --sha256 <64-hex>");
        return EXIT_VALIDATION;
    }

    let req_path = PathBuf::from(&args[2]);
    let expected_sha = &args[4];

    // CRITICAL: Validate the request path and SHA-256 format BEFORE any file read,
    // `.resp` write, or unlink so an unprivileged caller cannot use the elevated helper
    // to overwrite or delete arbitrary files outside `<DataRoot>\cache\ipc\`.
    if let Err(e) = validate_helper_request_path(&req_path) {
        eprintln!("Refused request path: {e}");
        return error_to_exit_code(&e);
    }
    if let Err(e) = validate_sha256_hex(expected_sha, "request sha256") {
        eprintln!("Refused request sha256: {e}");
        return EXIT_VALIDATION;
    }

    let hosts_path = match system_hosts_path() {
        Ok(p) => p,
        Err(e) => {
            let resp = HelperResponse {
                ok: false,
                exit_code: EXIT_VALIDATION,
                previous_hosts_sha256: None,
                new_hosts_sha256: None,
                entry_count: 0,
                dns_flushed: false,
                message: e.to_string(),
            };
            let _ = write_response_no_reparse(&req_path, &resp);
            return resp.exit_code;
        }
    };

    let resp = apply_hosts_request_to_target(
        &req_path,
        expected_sha,
        &hosts_path,
        Utc::now(),
        flush_dns_ipconfig,
    );
    let _ = write_response_no_reparse(&req_path, &resp);
    // Zero-wipe & remove the ephemeral request file regardless of outcome.
    secure_unlink_file(&req_path);
    resp.exit_code
}

fn main() -> ExitCode {
    let code = run();
    ExitCode::from(code.clamp(0, 255) as u8)
}
