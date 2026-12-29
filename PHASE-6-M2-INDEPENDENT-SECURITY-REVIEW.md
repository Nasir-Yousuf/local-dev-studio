# LocalDev Studio — Phase 6 M2 Independent Security Architecture Review

**Date:** 2026-12-29  
**Starting HEAD:** `21cf372`  
**Implementation HEAD:** `1052fe3`  
**Commits Reviewed:** `a31f949`, `b55526e`, `0e3ab54`, `1052fe3`  
**Approved Design:** Option B per [PHASE-6-M0-HELPER-IPC-ADR.md](file:///d:/local-dev/PHASE-6-M0-HELPER-IPC-ADR.md)  
**Mode:** **Strictly Read-Only Security Review** — zero application source code or test files modified.  
**Finding Counts:** **0 Critical · 0 High · 3 Medium · 3 Low · 1 Informational**  
**Overall Verdict:** **B. PASS WITH TARGETED FOLLOW-UPS** — The Named Pipe transport, protected DACL, framing, impersonation defense, `GetSystemDirectoryW` migration, and old request-file IPC removal are solid with zero Critical/High flaws. Three targeted Medium follow-ups (fail-closed `sei.hProcess` check, sibling `localdev-studio.exe` reparse check, and mandatory **live same-user + OTS UAC validation**) remain before declaring M2 fully validated for production distribution.

---

## 1. Evidence Legend

- **[SRC]** Verified through direct source inspection.
- **[AUTO]** Verified through automated unit/integration tests (`task-1260`, `185 passed, 0 failed, 1 ignored`).
- **[WIN]** Verified through real Windows kernel API / binary integration tests.
- **[UNV]** **Not verified** — requires interactive UAC approval or a distinct Administrator account.

---

## 2. Mandatory Final Assessment (A–H)

| Area | Assessment | Basis |
| :--- | :--- | :--- |
| **A. Named Pipe security** | **Strong** — 128-bit CSPRNG name, `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`, `nMaxInstances = 1`, protected DACL `D:P(A;;GA;;;<creator-sid>)(A;;GRGW;;;BA)`, no `WD`/`AU`, overlapped `CancelIoEx` + sync `GetOverlappedResult(..., 1)` cleanup. | [SRC], [AUTO], [WIN] |
| **B. Server process authentication** | **Strong with 1 Medium gap (`M2-SEC-2`)** — `GetNamedPipeServerProcessId` + `capture_process_identity` (dynamic buffer) + normalized sibling `localdev-studio.exe` check runs before any frame I/O; real rogue-server test exits `18` with 0 bytes sent. **Gap:** `expected_studio_executable()` is not checked with `ensure_not_reparse_point` before `canonicalize()`. Authenticode signing awaits Phase 7 M6. | [SRC], [WIN] |
| **C. Client process authentication** | **Good with 1 Medium gap (`M2-SEC-1`)** — `invoke_elevated_helper` compares `server.client_process_id() == GetProcessId(sei.hProcess)` before sending payload, and helper uses `SECURITY_IDENTIFICATION`. **Gap:** Silently skips check if `sei.hProcess` is null (`launched_pid == 0`) and checks PID equality without `exe_path` verification. | [SRC], [WIN] |
| **D. Request/response protocol security** | **Strong with 1 Low gap (`M2-SEC-4`)** — 4-byte LE framing, pre-allocation bounds (`64 KiB` / `16 KiB`), `deny_unknown_fields` on both `HelperRequest` and `HelperResponse`, SHA-256 + UUID v4 nonce + expiry + `*.test` + loopback checks. **Gap:** Client does not cross-check `resp.previous_hosts_sha256 == Some(req.expected_hosts_sha256)`. | [SRC], [AUTO] |
| **E. Privileged helper operation boundaries** | **Strong** — `GetSystemDirectoryW` used for both `hosts` and `ipconfig.exe`; zero client-supplied paths, zero arbitrary commands/registry/deletes. Residual pre-existing `HIGH-4` (`fs::write` sibling backup) & `HIGH-5` (transitive `rusqlite`) noted (`M2-SEC-5`). | [SRC], [WIN] |
| **F. Old IPC removal** | **Complete** — Repo-wide scan confirms zero remaining references to `validate_helper_request_path`, `verify_helper_request_file`, `write_response_no_reparse`, `secure_unlink_file`, `cleanup_stale_helper_ipc`, `HELPER_IPC_PREFIX`, or `apply_hosts_request_to_target`. Legacy `--request` rejected with `EXIT_VALIDATION`. `SecureTempFile` remains solely for MySQL `--defaults-extra-file`. | [SRC], [WIN] |
| **G. Same-user UAC compatibility** | **UNVERIFIED LIVE** — Designed correctly for same-user elevation; `gated_real_windows_hosts_uac_smoke_test` (`OQ-4.4`) remains unexecuted. | [UNV] |
| **H. Over-the-Shoulder (OTS) UAC compatibility** | **UNVERIFIED LIVE (`M2-SEC-3`)** — `D:P(A;;GA;;;<creator-sid>)(A;;GRGW;;;BA)` correctly grants `BUILTIN\Administrators` (`BA`) read/write access on paper and in kernel SDDL inspection, **but live cross-user OTS UAC with a distinct Administrator account has NOT been executed.** | [UNV] |

---

## 3. Detailed Security Findings

### Medium Severity

- **`M2-SEC-1` [Medium] — `invoke_elevated_helper` silently skips client PID check if `sei.hProcess` is null and verifies PID equality without executable-path check**
  - **File / Lines:** `crates/localdev-domains/src/elevation.rs:134-141, 159-167` (`invoke_elevated_helper`).
  - **Scenario:** If `ShellExecuteExW` succeeds with `sei.hProcess == NULL`, `launched_pid` is `0` and the `if launched_pid != 0` block is bypassed. When `sei.hProcess` is non-null, Windows guarantees PID non-reuse while `h_proc` remains open, though executable path is not cross-checked.
  - **Impact:** Low practical exploitability (128-bit CSPRNG pipe name + protected creator/`BA` DACL + `nMaxInstances = 1`), yet failing open on a null handle weakens defense-in-depth.
  - **Evidence:** [SRC].
  - **Remediation:** Fail closed (`return Err(DomainError::PermissionDenied(...))`) if `h_proc.is_null()` or `launched_pid == 0`. *(Note: do **not** require `capture_process_identity(client_pid)` from unelevated Studio to an elevated OTS admin process until empirically tested under live OTS UAC, as `OpenProcess` could return `ERROR_ACCESS_DENIED` across accounts.)*

- **`M2-SEC-2` [Medium] — `expected_studio_executable()` lacks reparse-point check before `canonicalize()`**
  - **File / Lines:** `crates/localdev-domains/src/pipe.rs:117-137` (`normalize_exe_path`, `expected_studio_executable`).
  - **Scenario:** If `<helper_dir>\localdev-studio.exe` were replaced with a symlink/reparse point targeting another binary, `expected_studio_executable()` returns the link path and `normalize_exe_path()` calls `path.canonicalize()`, silently resolving the symlink to the attacker's target path and accepting it as authorized.
  - **Impact:** Requires write access to the helper install directory (low risk inside protected installs, higher in writable dev/per-user dirs before Phase 7 Authenticode signing).
  - **Evidence:** [SRC].
  - **Remediation:** Call `ensure_not_reparse_point(&candidate)` inside `expected_studio_executable()` (mirroring `resolve_helper_executable()` in `elevation.rs:56`). Also note `identity.creation_time_100ns` is captured by `capture_process_identity` and not needed mid-stream on an already-open kernel pipe handle, while Authenticode publisher thumbprint verification remains scheduled for Phase 7 M6.

- **`M2-SEC-3` [Medium] — Mandatory live same-user UAC (`OQ-4.4`) and Over-the-Shoulder (OTS) UAC tests remain unexecuted**
  - **File / Lines:** `src-tauri/tests/domains_integration.rs:159` (`gated_real_windows_hosts_uac_smoke_test`); `crates/localdev-domains/src/pipe.rs:101-114` (`build_pipe_sddl`).
  - **Scenario:** Neither live same-user elevation nor cross-user OTS elevation (standard user + separate Administrator credentials) has been executed end-to-end against `ShellExecuteExW("runas")`, `D:P(A;;GA;;;<creator-sid>)(A;;GRGW;;;BA)`, `GetNamedPipeServerProcessId`, `GetNamedPipeClientProcessId`, `WaitForSingleObject(sei.hProcess)`, and `GetExitCodeProcess`.
  - **Impact:** Subtle cross-user Windows access-check differences (e.g., `SYNCHRONIZE` / `PROCESS_QUERY_LIMITED_INFORMATION` on `sei.hProcess` or `GRGW` expansion on client `CreateFileW`) cannot be ruled out without live execution.
  - **Evidence:** [UNV] (kernel SDDL verified via [WIN]).
  - **Remediation:** Execute both live same-user (`OQ-4.4`) and cross-user OTS UAC validation in a clean VM / approved test environment before shipping Phase 7.

### Low Severity

- **`M2-SEC-4` [Low] — Client does not cross-check `HelperResponse` SHA-256 / exit-code consistency**
  - **File / Lines:** `crates/localdev-domains/src/elevation.rs:169-174` (`invoke_elevated_helper`).
  - **Scenario:** Strict JSON deserialization (`deny_unknown_fields`) runs, but when `resp.ok == true`, the client does not assert `resp.previous_hosts_sha256.as_deref() == Some(&request.expected_hosts_sha256)`, `resp.new_hosts_sha256.is_some()`, and `matches!(resp.exit_code, EXIT_OK | EXIT_DNS_FLUSH_WARN)`.
  - **Evidence:** [SRC].
  - **Remediation:** Add that 5-line consistency check in `invoke_elevated_helper`.

- **`M2-SEC-5` [Low] — Pre-existing helper hardening items outside M2 transport (`HIGH-4`, `HIGH-5`)**
  - **File / Lines:** `crates/localdev-domains/src/apply.rs:285-299` (sibling backup uses `fs::write` after `check_no_reparse` rather than handle-based write); `crates/localdev-domains/Cargo.toml` (transitive `localdev-core` / `rusqlite` linked into `localdev-helper.exe`, `2,100,224` bytes).
  - **Evidence:** [SRC] (previously tracked; accurately disclosed in `PHASE-6-M2-VERIFICATION.md`).
  - **Remediation:** Address during pre-release hardening / Phase 6 cleanup.

- **`M2-SEC-6` [Low] — Test coverage depth gaps (pipe flags, unauthorized non-admin token, M1.3 carry-forward)**
  - **File / Lines:** `crates/localdev-domains/tests/pipe_security.rs:58-84`, `src-tauri/src/orchestrator.rs:1009`, `src-tauri/src/lib.rs:4347`.
  - **Details:**
    - `pipe_server_enforces_first_instance_and_protected_dacl` verifies kernel DACL (`D:P`, creator, `BA`, `!WD`, `!AU`) and `FILE_FLAG_FIRST_PIPE_INSTANCE`, but does not test a separate non-admin local user token being denied or assert `PIPE_REJECT_REMOTE_CLIENTS` dynamically via API.
    - `finalize_start_all_report_sets_partial_failure_only_when_mysql_spawned` unit-tests the helper, not `execute_stack_start_all` end-to-end with a post-spawn persistence error.
    - `queued_service_start_rejected_after_quit_authorizes_exit` asserts `lock.try_lock().is_err()` (proves `quit_task` holds `lock`, not strictly that `queued_start` already parked on `lock_s.lock().await` before release).
  - **Evidence:** [AUTO].

### Informational

- **`M2-INFO-1` [Informational] — `SECURITY_IDENTIFICATION` & overlapped cleanup verified safe**
  - `PipeClient::connect_and_verify` (`pipe.rs:634`) passes `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`.
  - `wait_overlapped` (`pipe.rs:152-186`) and `accept_client_with_abort` (`pipe.rs:527-572`) both call `CancelIoEx(handle, &ov)` followed by synchronous `GetOverlappedResult(..., 1)` before returning, preventing stack `OVERLAPPED` use-after-return.
  - All `CreateEventW`, `CreateNamedPipeW`, `CreateFileW`, `LocalFree`, and `sei.hProcess` handles are properly closed on every return/error path (`Drop` disconnects and closes pipe + event). Zero handle leaks or double-closes found.

---

## 4. Regression & Data-Safety Verification

- **Real Windows `hosts` file verified read-only:** `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (unchanged).
- **Zero regressions found** in Phase 4 domain parsing/diff/backup, MySQL no-force-kill, `process_identity` verification, M1/M1.1/M1.2 lifecycle/transactions, or M1.3 `ensure_not_shutting_down`.
- **`localdev-win::SecureTempFile`** confirmed used exclusively by `localdev-mysql` (`backup.rs`, `connection.rs`, `instance.rs`, `supervision.rs`).

---

## 5. Overall Verdict

**B. PASS WITH TARGETED FOLLOW-UPS.**

Safe to land the tiny ~15-line follow-up commit fixing **`M2-SEC-1`** (fail closed on null `sei.hProcess`), **`M2-SEC-2`** (`ensure_not_reparse_point` in `expected_studio_executable`), and **`M2-SEC-4`** (`HelperResponse` SHA/exit-code check), and **keep `M2-SEC-3` (live same-user `OQ-4.4` + cross-user OTS UAC validation) as an explicit release gate** before Phase 7 distribution.

---

**STOP:** Independent security review complete. Zero application source or test files modified. Awaiting your explicit authorization before fixing follow-ups or beginning Phase 7.
