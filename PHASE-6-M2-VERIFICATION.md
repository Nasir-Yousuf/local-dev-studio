# LocalDev Studio — Phase 6 M2 Verification Report
## Option B: Authenticated Local Named Pipe IPC

**Date:** 2026-12-29  
**Branch:** `main`  
**Starting HEAD:** `21cf372` ([PHASE-6-M1.3-INDEPENDENT-REVIEW.md](file:///d:/local-dev/PHASE-6-M1.3-INDEPENDENT-REVIEW.md))  
**Code Commits:**
- `a31f949` — `feat(p6-m2): add GetSystemDirectoryW, SID export, and dynamic exe path buffer`
- `b55526e` — `feat(p6-m2): replace request-file helper IPC with authenticated local Named Pipe`
- `0e3ab54` — `chore(p6-m2): remove startup disk-IPC sweep, migrate tests, add M1.3 coverage`

**Approved Design:** Option B per [PHASE-6-M0-HELPER-IPC-ADR.md](file:///d:/local-dev/PHASE-6-M0-HELPER-IPC-ADR.md).  
**Scope:** **Phase 6 M2 only.** Phase 7 (installer, Authenticode signing, updater) and the gated Phase 4 real Windows `hosts`/UAC smoke test (`OQ-4.4`) were **not** executed or started.

---

## 1. Starting Baseline & Previous IPC Architecture

- Before M2 (`21cf372`), `localdev-studio.exe` wrote JSON request files via `SecureTempFile` (`D:P(A;;FA;;;<CurrentUserSID>)`) into `<DataRoot>\cache\ipc\localdev-hosts-*.json`, invoked `localdev-helper.exe --request <path> --sha256 <hex>`, and `localdev-helper.exe` created `<path>.resp` beside it.
- Limitations resolved by M2:
  - Filename + SHA-256 did not authenticate IPC origin.
  - Owner-only `SecureTempFile` DACL broke Over-The-Shoulder (OTS) UAC when Admin SID ≠ StandardUserSID.
  - Residual privileged `CREATE_NEW` `.resp` write inside caller-selected `cache\ipc\` directories.
  - `%SystemRoot%`/`WINDIR` environment variables were trusted for `hosts` and `ipconfig.exe`.
  - Fixed 1024-char buffer in `QueryFullProcessImageNameW`.

---

## 2. New Named Pipe Architecture (`crates/localdev-domains/src/pipe.rs`)

- **Pipe name:** `\\.\pipe\localdev-hosts-<32-lowercase-hex>` generated via `Uuid::new_v4().simple()` (128-bit CSPRNG).
- **Server (`PipeServer`, owned by unelevated `localdev-studio.exe`):**
  - `PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED`
  - `PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS`
  - `nMaxInstances = 1`, buffer size `65536` bytes.
  - Single-use RAII handle; `DisconnectNamedPipe` + `CloseHandle` on drop.
  - Overlapped I/O with explicit `CancelIoEx` + synchronous `GetOverlappedResult(..., 1)` on timeout so stack `OVERLAPPED` structs are never freed in-flight.
- **Zero new external crates:** Enabled 3 existing feature flags on workspace `windows-sys` (`Win32_System_IO`, `Win32_System_Pipes`, `Win32_System_SystemInformation`).

---

## 3. Security Descriptor & Protected DACL

- `build_pipe_sddl(creator_sid)` validates `S-1-<digits-and-hyphens>` strictly (max 128 chars, blocks SDDL injection) and produces:
  `D:P(A;;GA;;;<creator-sid>)(A;;GRGW;;;BA)`
  - `D:P` — protected DACL (inheritance stripped).
  - Creator SID — full control (`GA`).
  - `BUILTIN\Administrators` (`BA`) — `GENERIC_READ | GENERIC_WRITE` (`GRGW`) for both same-user and OTS UAC.
  - Unrelated standard local users (`WD` / `AU`) — strictly excluded.
  - Remote SMB clients — strictly rejected via `PIPE_REJECT_REMOTE_CLIENTS`.

---

## 4. Pipe Server & Client Authentication

- **Helper client (`PipeClient::connect_and_verify`):**
  1. Validates pipe name strictly matches `\\.\pipe\localdev-hosts-<32-lowercase-hex>`.
  2. Connects using `CreateFileW(..., FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, ...)` — prevents the unelevated server from impersonating the elevated helper's Administrator token.
  3. Calls `GetNamedPipeServerProcessId(handle, &mut server_pid)` → `capture_process_identity(server_pid)` (using upgraded dynamically growable `QueryFullProcessImageNameW` buffer up to 32,768 UTF-16 chars).
  4. Compares normalized server executable path strictly against sibling `<helper_dir>\localdev-studio.exe` **before reading or sending a single byte**.
  5. *(Phase 7 M6 hook documented; Authenticode thumbprint verification is **NOT** implemented yet.)*
- **Studio server (`invoke_elevated_helper`):**
  - Verifies `server.client_process_id()` matches `GetProcessId(sei.hProcess)` (when `hProcess` is non-null) **before** sending the `HelperRequest` payload.
  - Polls `WaitForSingleObject(hProcess, 0)` every 200 ms during `accept_client_with_abort` so helper startup crashes return immediately with the actual exit code instead of hanging for 60 s.

---

## 5. Request/Response Protocol & Replay Protections

- **Framing:** 4-byte little-endian length prefix + UTF-8 JSON payload.
  - Rejects `len == 0` and `len > max_bytes` **before** allocating payload buffer.
  - `MAX_HELPER_REQUEST_BYTES = 64 KiB`, `MAX_HELPER_RESPONSE_BYTES = 16 KiB`.
- **CLI args (zero paths, zero domains, zero secrets):**
  - `--version`
  - `--pipe \\.\pipe\localdev-hosts-<32hex> --nonce <uuid-v4> --sha256 <64-hex>`
- **Strict deserialization & validation:**
  - `#[serde(deny_unknown_fields)]` enforced on **both** `HelperRequest` and `HelperResponse`.
  - Independent helper validation (`verify_helper_request_bytes`): size bound, SHA-256 match, strict JSON parse, `req.nonce == --nonce`, UUID v4 check, schema version `1`, `created_at`/`expires_at` TTL (`<= 300 s`, unexpired), `ApplyManagedHosts`/`RemoveManagedHosts` only, RFC 2606 ASCII `*.test` domains, `127.0.0.1`/`::1` only.
  - One-shot pipe (`nMaxInstances = 1`, `FILE_FLAG_FIRST_PIPE_INSTANCE`, closed immediately after single request/response).
- **Authoritative Windows paths:** Both `system_hosts_path()` and `flush_dns_ipconfig()` now resolve `System32` via `GetSystemDirectoryW` (`localdev_win::windows_system32_dir()`), eliminating mutable `%SystemRoot%`/`%WINDIR%` env-var trust.

---

## 6. UAC Integration & Old IPC Removal

- **UAC flow preserved:** User confirmation → `PipeServer::create` → `ShellExecuteExW("runas")` → `accept_client_with_abort` (60 s) → client PID match → `write_frame` (5 s) → `read_frame` (30 s) → strict `HelperResponse` parse → pipe drop → exit wait (10 s). Handles `ERROR_CANCELLED` (`ElevationCancelled`), startup crash, timeouts, malformed frames, and disconnects.
- **Obsolete request-file IPC removed:**
  - Deleted `validate_helper_request_path`, `write_response_no_reparse`, `verify_helper_request_file`, `apply_hosts_request_to_target`, `secure_unlink_file`, `cleanup_stale_helper_ipc`, `HELPER_IPC_PREFIX`.
  - Removed startup `cleanup_stale_helper_ipc` call from `src-tauri/src/lib.rs`.
  - Legacy `--request` CLI flag is rejected with `EXIT_VALIDATION` (`10`).
  - `localdev_win::SecureTempFile` was **preserved** (used by MySQL `--defaults-extra-file`).

---

## 7. Security, Protocol & Regression Test Results

| Category | Test | Type | Result |
| :--- | :--- | :--- | :---: |
| Pipe name, nonce & SDDL injection | `pipe_security::pipe_name_nonce_and_sddl_validation_enforced` | Automated unit | **PASS** |
| `FILE_FLAG_FIRST_PIPE_INSTANCE` & live kernel DACL (`D:P`, creator, `BA`, no `WD`/`AU`) | `pipe_security::pipe_server_enforces_first_instance_and_protected_dacl` | Real Windows kernel API | **PASS** |
| Server exe auth accept & wrong-exe reject + `client_process_id` | `pipe_security::pipe_client_authenticates_expected_server_exe_and_rejects_wrong_exe` | Real Windows Named Pipe | **PASS** |
| Zero/oversized/EOF/malformed `HelperResponse` (`deny_unknown_fields`) | `pipe_security::pipe_rejects_zero_oversized_truncated_and_malformed_response_frames` | Real Windows Named Pipe | **PASS** |
| Abort-on-early-exit, connect timeout, response timeout | `pipe_security::pipe_handles_connect_timeout_abort_and_response_timeout` | Real Windows Named Pipe | **PASS** |
| Legacy `--request`, bad pipe/nonce/sha256, `--exec` | `helper_cli::version_flag_exits_zero_and_bad_or_legacy_argv_rejected` | Real helper exe | **PASS** |
| Rogue non-`localdev-studio.exe` pipe server rejected (`EXIT_UNAUTHORIZED_SERVER`, 0 bytes sent) | `helper_cli::helper_refuses_rogue_non_studio_pipe_server_without_reading_payload` | Real Windows helper exe | **PASS** |
| `GetSystemDirectoryW` + in-memory apply (zero `.json`/`.resp` files) | `helper_cli::system_hosts_path_uses_get_system_directory_and_applies_in_memory_without_disk_ipc` | Real Windows API + temp hosts | **PASS** |
| Hash/nonce/oversized/unknown-field/version/domain/IP/TOCTOU/conflict/expiry/markers | `apply_m3::helper_core_rejects_...` | Automated integration | **PASS** |
| M1.3 carry-forward: `finalize_start_all_report` | `orchestrator::tests::finalize_start_all_report_sets_partial_failure_only_when_mysql_spawned` | Automated unit | **PASS** |
| M1.3 carry-forward: deterministic lock check before quit release | `m1_stack_tests::queued_service_start_rejected_after_quit_authorizes_exit` | Automated async | **PASS** |
| **Same-user UAC `hosts` smoke test** | `domains_integration::gated_real_windows_hosts_uac_smoke_test` | Manual UAC (`OQ-4.4`) | **NOT EXECUTED** (gated) |
| **Over-the-Shoulder (OTS) UAC with separate Admin account** | Manual clean-VM test | Manual UAC | **NOT EXECUTED** (requires separate admin credentials) |

---

## 8. Full Verification Suite Results (`task-1260`)

| Check | Result | Notes |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | 0 diffs |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | 0 warnings (2.93s) |
| `cargo test --workspace` | **PASS** | **185 passed, 0 failed, 1 ignored** (`OQ-4.4`) *(note: an earlier parallel run hit a transient 25s timeout in untouched `real_composer_detection_install_switching_and_execution`; passed cleanly here in 22.03s)* |
| `cargo build --release -p localdev-helper` | **PASS** | `2,100,224` bytes (20.59s) — smaller than M1.3 (`2,116,096` bytes) |
| `cargo build --release -p localdev-studio` | **PASS** | `24,537,088` bytes (3m 09s) |
| `npm run typecheck` | **PASS** | `tsc --noEmit` exit 0 |
| `npm test -- --run` | **PASS** | **18 passed (2 files)** (`Projects.test.tsx`: 6, `App.test.tsx`: 12) |
| `npm run build` | **PASS** | `dist/index.html` 0.49 kB, `index-DQOrRXxQ.css` 29.13 kB, `index-EHEsPEUy.js` 424.43 kB |
| Real Windows `hosts` integrity | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (unchanged) |

---

## 9. Remaining Limitations & Unverified Assumptions

- **Live UAC execution not yet run:** Same-user UAC (`OQ-4.4`) and cross-user Over-The-Shoulder (OTS) UAC with a distinct Administrator account are designed from Win32 security specifications and verified at the kernel DACL (`D:P`, creator SID, `BA`, no `WD`/`AU`) level, **not** yet manually executed with real UAC prompts.
- **Authenticode signing pending (Phase 7 M6):** `verify_pipe_server_identity` currently authenticates `GetNamedPipeServerProcessId` + sibling executable path; publisher thumbprint verification awaits Phase 7 signing.
- **Pre-existing `HIGH-4` / `HIGH-5` notes:** `localdev-helper.exe` still links transitive `localdev-core` (`rusqlite`) via `localdev-win`/`localdev-domains` (tracked separately from M2 IPC transport); `hosts_path` sibling backup uses `fs::write` rather than `CREATE_NEW` handle-based write.
- **Zero-overclaim security boundary:** Against same-user malware with memory/UI injection rights inside unelevated `localdev-studio.exe`, the core boundary remains **Windows UAC confirmation + strictly narrow `*.test` loopback helper semantics**.
