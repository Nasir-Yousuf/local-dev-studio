# ADR: `localdev-helper.exe` IPC Authorization Architecture
## Phase 6 M0 Final Security Review (Assessment Only)

**Date:** 2026-12-29  
**Branch:** `main`  
**Reviewed Baseline:** `57d631669f4f5c9f73905d4ac39c9ac6f0120430` (`PHASE-6-M0-VERIFICATION.md`)  
**Status:** **Proposed — Awaiting Approval (Not Implemented)**  
**Decision:** **Recommend Option B (Authenticated Local Named Pipe IPC)**, implemented in **Phase 6 M2** alongside `HIGH-4` (`hosts_path`/`sibling_bak` TOCTOU), `HIGH-5` (removing transitive `rusqlite`/`tracing` from `localdev-helper`), and `GetSystemDirectoryW`. **Does NOT block Phase 6 M1**, but **must land before executing `OQ-4.4` or shipping Phase 7.**

---

## 1. Threat Model & Current Source Evidence

### Assets & Trust Boundaries
- **Unelevated caller:** `localdev-studio.exe` (standard user token; also hosts WebView2/React UI).
- **Elevated target:** `localdev-helper.exe` (Administrator token via `ShellExecuteExW("runas")`; modifies `%SystemRoot%\System32\drivers\etc\hosts` and flushes DNS).
- **Threat actors considered:**
  1. **Unprivileged same-user process** attempting to invoke `localdev-helper.exe` directly or abuse its elevated token for arbitrary writes/deletes/redirects.
  2. **Cross-user local attacker** on a multi-user Windows machine intercepting or spoofing IPC files/pipes.
  3. **Compromised renderer (WebView2)** trying to escape the `*.test` loopback allow-list.
  4. **Over-The-Shoulder (OTS) UAC** where a standard user supplies a **different** administrator account's credentials at the UAC prompt.

### Verified Current Execution Path (`57d6316`)
- **`crates/localdev-helper/src/main.rs` (`run`):** Parses `--request <abs-path> --sha256 <64-hex>`; calls `validate_helper_request_path()` → `validate_sha256_hex()` → `verify_helper_request_file()` → `system_hosts_path()` → `apply_hosts_request_to_target()` → `write_response_no_reparse()`. Zero `secure_unlink_file` calls remain in the helper.
- **`crates/localdev-domains/src/apply.rs`:**
  - `validate_helper_request_path()`: enforces absolute non-traversal path, lowercase hyphenated UUID v4 filename (`localdev-hosts--<uuid>.json` or `localdev-hosts-<uuid>.json`), parent ending `\cache\ipc`, non-reparse ancestors, canonical parent outside OS dirs. **Cannot prove `<anything>\cache\ipc\` belongs to the user's configured `DataRoot`.**
  - `read_capped_no_reparse()`: opens with `FILE_FLAG_OPEN_REPARSE_POINT`, checks handle attributes + `GetFileInformationByHandle` (`nNumberOfLinks == 1`), caps at `MAX_HELPER_REQUEST_BYTES` (`64 KiB`).
  - `verify_helper_request_file()`: verifies SHA-256 matches CLI `--sha256` (integrity relative to caller arg, **not** caller authorization), parses strict `HelperRequest` (`#[serde(deny_unknown_fields)]`), runs `validate_helper_request()` (`validate.rs`: `schema == 1`, `nonce` 8–128 chars, 60 s TTL, `ApplyManagedHosts`/`RemoveManagedHosts` only, RFC 2606 ASCII `*.test` domains, `127.0.0.1`/`::1` only).
  - `write_response_no_reparse()`: `CreateFileW` with `CREATE_NEW | FILE_FLAG_OPEN_REPARSE_POINT`, capped at `16 KiB`.
- **`crates/localdev-domains/src/elevation.rs` (`invoke_elevated_helper`):** Serializes request into `SecureTempFile` (`D:P(A;;FA;;;<CurrentUserSID>)` — **breaks OTS UAC** when Admin SID ≠ StandardUserSID!), invokes `ShellExecuteExW("runas")`, waits up to 60 s, captures `GetExitCodeProcess` fallback, reads & unlinks `.resp`, drops `SecureTempFile`.

---

## 2. Remaining Attack Scenarios (Direct Answers)

1. **Can an unprivileged process invoke `localdev-helper.exe` directly and modify `hosts`?**
   - **Only if the user clicks Yes on Windows UAC.** `localdev-helper.exe` has no auto-elevate manifest and is not a service/scheduled task.
   - If the user **does** approve UAC on an attacker's invocation (`--request C:\attacker\cache\ipc\localdev-hosts-<uuid>.json --sha256 <matching-sha>`), and the JSON has valid schema, unexpired TTL, and `expected_hosts_sha256` matching the world-readable `hosts` file:
     - **Hosts-file blast radius (narrow):** Can only add/remove `*.test` → `127.0.0.1`/`::1` inside LocalDev Studio's managed marker block without external conflicts (cannot hijack `google.com`, cannot touch other files, cannot execute arbitrary commands).
     - **Non-`hosts` filesystem write (residual):** Writes **one** `CREATE_NEW` `.resp` file (≤ 16 KiB) beside the request file inside `C:\attacker\cache\ipc\`. **Zero** deletion, **zero** overwrite, **zero** symlink/hardlink traversal.
2. **Can an unprivileged process cause privileged deletion or unvalidated `.resp` creation?**
   - **No** (closed by `cbfef3c`).
3. **Can `%SystemRoot%`/`WINDIR` spoofing affect the helper?**
   - Low practical risk under normal `runas` (fresh admin env), **but** `system_hosts_path()` (`apply.rs:193`) and `flush_dns_ipconfig()` (`main.rs:23`) still read env vars instead of `GetSystemDirectoryW` / `GetWindowsDirectoryW` (scheduled for M2).
4. **Fundamental Windows Reality (Do Not Overclaim!):**
   - No client-side secret, HMAC, or pipe name held inside an unelevated `localdev-studio.exe` can defeat a **same-user malware process** with full access to that user's process memory/UI.
   - Therefore, **true security relies on defense-in-depth:** (a) the **Windows UAC prompt** (+ Authenticode publisher identity in Phase 7), (b) **strictly narrow helper semantics** (`*.test` loopback managed block only), and (c) **eliminating unnecessary privileged disk IPC writes**.

---

## 3. Architecture Comparison

| Criterion | A. Retain Disk IPC + Extra Checks | **B. Authenticated Local Named Pipe** *(Recommended)* | C. Hybrid (Pipe for Auth, File for Payload) |
| :--- | :--- | :--- | :--- |
| **Privileged non-`hosts` file writes** | Writes `.resp` in caller-chosen `cache\ipc\` | **Zero** (no request file, no `.resp`, no disk IPC) | Still writes request file + DACL issues |
| **Proves IPC origin / server binary** | **No** (filename + SHA-256 ≠ caller auth) | **Yes** (`GetNamedPipeServerProcessId` + exe path + future Authenticode) | Partial |
| **Same-user UAC compatibility** | Works | Works | Works |
| **OTS UAC (different Admin SID)** | **Broken today** (`SecureTempFile` owner-only DACL) | **Works cleanly** (DACL allows Creator/Owner + `BA` Administrators) | **Broken** if request file uses owner-only DACL |
| **TOCTOU / symlink / hardlink surface** | Must guard path, ancestors, handle, links, `.resp` | **Eliminated** for IPC (memory-only stream) | Retains file TOCTOU surface |
| **Helper remains minimal standalone exe** | Yes | Yes (adds ~4 Win32 pipe calls, **zero** SQLite/Tokio) | Yes, more moving parts |
| **Replay / lifecycle / timeout** | Nonce unused; `WAIT_TIMEOUT` drops file while helper runs | One-shot `nMaxInstances = 1`, `FILE_FLAG_FIRST_PIPE_INSTANCE`, 5 s read timeout, pipe closes on exit | Complex dual-channel teardown |
| **Testability (no UAC)** | High (`helper_cli.rs` + `apply_m3.rs`) | High (test server spawns helper exe directly with temp target or unit-tests pipe codec/validation) | Medium (two transports to test) |
| **Implementation complexity** | Low (leaves OTS & origin gaps open) | **Medium** (~200 lines across `elevation.rs`, `apply.rs`, `main.rs`) | High (worst of both worlds) |

---

## 4. Recommended Design — Option B: Authenticated Local Named Pipe IPC

1. **Server (`localdev-studio.exe`, unelevated, inside `elevation.rs`):**
   - Generate a 128-bit CSPRNG pipe ID (`Uuid::new_v4().simple()`) and 128-bit one-shot session nonce (`Uuid::new_v4()`).
   - Create `\\.\pipe\localdev-hosts-<pipe-id>` using `CreateNamedPipeW`:
     - `PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE`
     - `PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS`
     - `nMaxInstances = 1`, buffer size `65536`
     - **Explicit protected DACL:** `D:P(A;;GA;;;<CurrentUserSID>)(A;;GRGW;;;BA)` (wait: verify exact rights so **only** the creator and Built-in Administrators `BA` can open the client end — standard non-admin accounts and remote clients are strictly denied!).
   - Launch `localdev-helper.exe` via `ShellExecuteExW("runas")` with argv:
     - `--pipe \\.\pipe\localdev-hosts-<pipe-id> --nonce <uuid> --sha256 <64-hex>`
     - *(Zero filesystem paths, zero domain names, zero secrets on argv!)*
   - Wait for single client connection with bounded timeout (covering UAC prompt time, e.g., 60 s via overlapped/event wait or dedicated thread).
   - Send length-prefixed JSON `HelperRequest` (`≤ 64 KiB`), read length-prefixed JSON `HelperResponse` (`≤ 16 KiB`), close pipe, wait for helper exit code (`GetExitCodeProcess`).
2. **Client (`localdev-helper.exe`, elevated, standalone):**
   - Accept **only** `--version` or `--pipe <exact-pattern> --nonce <uuid-v4> --sha256 <64-hex>`.
   - Validate pipe name strictly matches `\\.\pipe\localdev-hosts-<32-lowercase-hex>`.
   - Connect with `CreateFileW(..., GENERIC_READ | GENERIC_WRITE, 0, ..., OPEN_EXISTING, SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, ...)` (prevents server impersonating the elevated helper!).
   - **Authenticate the pipe server before sending or executing anything:**
     1. Call `GetNamedPipeServerProcessId(handle, &mut server_pid)`.
     2. Open `server_pid` with `PROCESS_QUERY_LIMITED_INFORMATION`, query full image path via `QueryFullProcessImageNameW` (dynamic growable buffer — fixes Phase 6 long-path gap!).
     3. Verify normalized server exe path equals `<helper_dir>\localdev-studio.exe` (exact sibling binary!).
     4. *(Phase 7 M6, once Authenticode signed):* Verify server binary's Authenticode signature matches helper's publisher thumbprint!
   - Read single length-prefixed payload (≤ 64 KiB, timeout 5 s), verify `sha256 == --sha256`, parse strict `HelperRequest`, verify `req.nonce == --nonce`, run `validate_helper_request(&req, Utc::now())`.
   - Resolve `hosts` via `GetSystemDirectoryW` + `\drivers\etc\hosts` (replaces env var lookup).
   - Execute `apply_hosts_bytes_to_target(...)` (same validated managed-block + sibling backup + atomic `MoveFileExW` + post-write SHA check + `ipconfig.exe /flushdns` via `GetSystemDirectoryW`).
   - Write single length-prefixed `HelperResponse` back over the pipe, close handle, exit with deterministic exit code.
   - **Zero** disk IPC files, **zero** `.resp` files, **zero** `cache\ipc\localdev-hosts-*` cleanup needed!
3. **Timing Decision — Implement in Phase 6 M2 (NOT a blocker for M1):**
   - **Phase 6 M1** covers process supervision (`HIGH-6`/`HIGH-7`/`GracefulCommand`), `stack_op_lock`/`project_lock` (`HIGH-19`), `stack_get_status` (`HIGH-20`), multi-instance quit (`HIGH-21`), and PID persistence (`HIGH-22`). M1 does **not** touch `localdev-helper` or `hosts` IPC.
   - **Phase 6 M2** already groups all `localdev-helper`/`localdev-domains` hardening (`HIGH-4` `hosts_path`/`sibling_bak` TOCTOU, `HIGH-5` decoupling helper from `rusqlite`/`tracing`, `GetSystemDirectoryW`, `RemoveManagedHosts` prefix/suffix check, BOM line-1 fix). Landing Option B in **M2** keeps every helper change in one cohesive, independently verified milestone — **and before** `OQ-4.4` (real UAC `hosts` test) and Phase 7 signing/bundling.

---

## 5. OTS UAC Compatibility Analysis

| Aspect | Disk IPC (`SecureTempFile`) | Named Pipe Option B |
| :--- | :--- | :--- |
| Elevated token SID | Different Admin SID (`AdminSID`, member of `BA`) | Different Admin SID (`AdminSID`, member of `BA`) |
| Can elevated helper access IPC? | **No** (owner-only DACL grants only `StandardUserSID`) | **Yes** (`D:P` explicitly grants `BA` `GRGW`) |
| Does `GetNamedPipeServerProcessId` work across OTS? | N/A | **Yes** (elevated admin can query unelevated `localdev-studio.exe` with `PROCESS_QUERY_LIMITED_INFORMATION`) |
| Does `SECURITY_IDENTIFICATION` prevent impersonation? | N/A | **Yes** (prevents unelevated pipe server from impersonating the elevated admin token!) |
| Can non-admin User B connect to User A's pipe? | No | **No** (excluded from `D:P` DACL; `PIPE_REJECT_REMOTE_CLIENTS` blocks network) |

---

## 6. Required Regression Tests (When Option B Lands in M2)

1. Strict argv rejection (bad pipe prefix, non-hex pipe ID, missing `--nonce`, bad `--sha256`, legacy `--request` rejected).
2. `FILE_FLAG_FIRST_PIPE_INSTANCE` refuses pre-squatted pipe name.
3. Server verification rejects any pipe server whose executable is not sibling `localdev-studio.exe` (test spawning helper against a rogue test-binary pipe server!).
4. Non-admin / unauthorized ACL denied; `PIPE_REJECT_REMOTE_CLIENTS` verified via flags.
5. `SECURITY_IDENTIFICATION` flag set on helper `CreateFileW`.
6. Oversized payload (> 64 KiB), truncated frame, SHA-256 mismatch, nonce mismatch, expired TTL, non-`.test` domain, and non-loopback IP all rejected cleanly with zero `hosts` write and zero disk files created.
7. Same-user full loopback pipe round-trip against isolated temp `hosts` (plus gated `OQ-4.4` manual test covering same-user & OTS UAC when approved).

---

## 7. Migration Impact

- **`crates/localdev-domains`:** Replace `validate_helper_request_path` / `write_response_no_reparse` / `cleanup_stale_helper_ipc` / `SecureTempFile` usage in `elevation.rs` with Named Pipe server/client codec (`pipe.rs`); keep `apply_hosts_request_to_target` (or inner `apply_hosts_bytes_to_target`) unchanged for `apply_m3.rs`.
- **`crates/localdev-helper`:** Update `main.rs` to pipe client mode (`--pipe` / `--nonce` / `--sha256`), drop disk `.resp` logic, switch env lookups to `GetSystemDirectoryW`, update `helper_cli.rs`.
- **`src-tauri/src/lib.rs`:** Remove startup `cleanup_stale_helper_ipc` call (optionally keep a one-time legacy sweep during upgrade only).
- **Frontend (`src/features/domains/`):** **Zero changes required** — Tauri IPC contract (`domain_apply_hosts_diff`, `domain_remove_managed_hosts`) stays identical.

---

## 8. Explicit Limitations & Unresolved Risks

- **Same-user malware:** Until Authenticode signing lands (Phase 7 M6) — and even after, against an attacker who injects into `localdev-studio.exe` itself — a compromised same-user environment can spoof the UI or trigger a UAC prompt. Option B eliminates privileged file IPC and unauthorized non-sibling pipe servers, while **UAC + narrow `*.test` helper scope** remain the core enforcement boundary.
- **Unverified on real OTS UAC:** Cross-user OTS UAC behavior is designed from Win32 security specifications and must be verified manually during gated `OQ-4.4` / Phase 7 clean-VM testing.
- **Bundle & signing:** `localdev-helper.exe` still links transitive `rusqlite`/`tracing` (`HIGH-5`, M2), is not yet bundled in `tauri.conf.json` (Phase 7 M2), and is `NotSigned` (Phase 7 M6).

---

**STOP:** Assessment complete. Zero implementation changes made. Awaiting your approval of this decision (Option B in **Phase 6 M2**) and approval to begin **Phase 6 M1**.
