# LocalDev Studio — Phase 6 M2.1 Independent Security Review

**Date:** 2026-12-29  
**Branch:** `main`  
**Starting HEAD:** `9289e2e`  
**Reviewed Range:** `1a80026..9289e2e`  
**Commits Reviewed:**
- `2743113` — `fix(p6-m2.1): reject reparse-point server exe before canonicalize` (`M2-SEC-2`)
- `bc38349` — `fix(p6-m2.1): fail closed on null helper handle and validate response invariants` (`M2-SEC-1`, `M2-SEC-4`)
- `9289e2e` — `docs: add Phase 6 M2.1 verification report`

**Mode:** **Strictly Read-Only Security Review** — zero application source code, tests, config, or existing docs modified.  
**Finding Counts (M2.1 Delta):** **0 Critical · 0 High · 0 New Medium · 1 New Low (`M2.1-R1`) · 2 Informational**  
*(Previously tracked open items preserved untouched: `M2-SEC-3` Medium unverified live-UAC release gate, `M2-SEC-5` Low, `M2-SEC-6` Low.)*  
**Final Verdict:** **A. PASS** *(for the M2.1 code changes — Phase 6 M2 Named Pipe IPC code is now security-reviewed, with **`M2-SEC-3`** preserved as an explicit unverified release gate before Phase 7 distribution.)*

---

## 1. Review Baseline & Scope

- Confirmed `main` at `9289e2e`, clean working tree.
- Audited exact diffs for `2743113` and `bc38349`, plus caller context in [domains_ipc.rs](file:///d:/local-dev/src-tauri/src/domains_ipc.rs#L280-L340) and new tests in [pipe_security.rs](file:///d:/local-dev/crates/localdev-domains/tests/pipe_security.rs).
- Real Windows `hosts` file verified read-only: **`880` bytes**, SHA-256 **`73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65`** (unchanged).

---

## 2. Finding-by-Finding Assessment

| Finding | Status | Verified Facts & Source Evidence |
| :--- | :---: | :--- |
| **`M2-SEC-1`** (Medium) | **Resolved** (`bc38349`) | `validate_launched_helper_handle(h_proc.is_null(), raw_pid)` (`elevation.rs:80-97, 225-234`) fails closed with `DomainError::PermissionDenied` if `sei.hProcess` is null OR `GetProcessId(h_proc) == 0`. `drop(server)` and `if !h_proc.is_null() { CloseHandle(h_proc); }` execute cleanly on failure; zero pipe I/O occurs before handle + PID + `client_process_id() == launched_pid` succeed. Zero cross-account `OpenProcess` requirement introduced (preserves OTS compatibility). |
| **`M2-SEC-2`** (Medium) | **Resolved** (`2743113`) | `validate_expected_server_executable(candidate)` (`pipe.rs:130-158`) checks immediate parent + `candidate` with `symlink_metadata()` + `ensure_not_reparse_point()` **before** `normalize_exe_path()` calls `canonicalize()`. Enforced in both `expected_studio_executable()` (`pipe.rs:169`) and `verify_pipe_server_identity()` (`pipe.rs:762`). Missing files, directories, and reparse-point candidates/immediate parents fail closed with `PermissionDenied` (`EXIT_UNAUTHORIZED_SERVER = 18`). See minor Low note `M2.1-R1` below. |
| **`M2-SEC-4`** (Low) | **Resolved** (`bc38349`) | `validate_helper_response_consistency(request, expected_entry_count, &resp)` (`elevation.rs:101-151, 263`) executes inside `invoke_elevated_helper` **before** returning `Ok(resp)` to `domains_ipc.rs:292`, gating `db.update_virtual_host_hosts_sync(...)` (`domains_ipc.rs:314-327`). For `ok == true`: enforces `exit_code ∈ {EXIT_OK, EXIT_DNS_FLUSH_WARN}`, `EXIT_OK <=> dns_flushed == true`, `EXIT_DNS_FLUSH_WARN <=> dns_flushed == false`, case-insensitive `previous_hosts_sha256 == req.expected_hosts_sha256`, valid 64-hex `new_hosts_sha256`, and exact normalized `entry_count`. For `ok == false`: rejects success exit codes without imposing success-only hash/count checks. |

---

## 3. New M2.1 Observations

### Low Severity

- **`M2.1-R1` [Low] — `validate_expected_server_executable()` checks only the immediate parent directory and has a narrow TOCTOU before `canonicalize()`**
  - **File / Lines:** `crates/localdev-domains/src/pipe.rs:130-158, 762-764`.
  - **Impact:** Ancestor directories above `candidate.parent()` are not walked for junctions/reparse points, and a theoretical swap between `symlink_metadata()` and `canonicalize()` exists if an attacker has concurrent write access to the install directory.
  - **Blocks Phase 6 / Phase 7?** **No** (mitigated by install-dir ACLs and planned Phase 7 M6 Authenticode publisher thumbprint verification).
  - **Recommended Remediation:** Optional future hardening — walk ancestors or use `FILE_FLAG_OPEN_REPARSE_POINT` handle-based path resolution alongside Phase 7 M6 signing.

### Informational

- **`M2.1-I1` [Informational] — `validate_launched_helper_handle` unit test exercises extracted helper**
  - `validate_launched_helper_handle_fails_closed_on_null_or_zero_pid` (`pipe_security.rs`) proves all 4 `(is_null, pid)` branches cleanly, without mocking `ShellExecuteExW`. Acceptable given Win32 shell API mocking constraints.
- **`M2.1-I2` [Informational] — `M2-SEC-4` runs cleanly before `domains_ipc` DB sync**
  - Confirmed `domains_ipc.rs:292-327` aborts via `?` before updating `virtual_hosts.hosts_synced` whenever `validate_helper_response_consistency` returns `Err`.

---

## 4. Test Evidence & Regression Check

- **New M2.1 tests inspected (`crates/localdev-domains/tests/pipe_security.rs`):**
  - `validate_launched_helper_handle_fails_closed_on_null_or_zero_pid`: verifies `(true, 1234)`, `(true, 0)`, `(false, 0)` return `PermissionDenied` and `(false, 4242)` returns `Ok(4242)`.
  - `validate_expected_server_executable_blocks_missing_dir_and_reparse_parent`: verifies regular file pass, missing file reject, directory reject, and real Windows NTFS junction (`mklink /J`) parent rejection before `canonicalize()`.
  - `validate_helper_response_consistency_checks_all_invariants`: exercises valid `EXIT_OK`, valid `EXIT_DNS_FLUSH_WARN`, previous SHA mismatch, missing `new_hosts_sha256`, invalid exit code with `ok=true`, both mismatched `dns_flushed` cases, wrong `entry_count`, `ok=false` with `EXIT_OK`, and valid `ok=false` with `EXIT_IO_ERROR`.
- **Architecture & Phase 4–6 regressions:** **None found.** Named Pipe DACL (`D:P`, creator SID, `BA`, no `WD`/`AU`), `SECURITY_IDENTIFICATION`, `PIPE_REJECT_REMOTE_CLIENTS`, `FILE_FLAG_FIRST_PIPE_INSTANCE`, bounded framing, `deny_unknown_fields`, nonce/expiry/SHA-256 validation, `GetSystemDirectoryW`, `CancelIoEx` + sync `GetOverlappedResult(..., 1)`, and MySQL no-force-kill guarantees remain intact.

---

## 5. Preserved Unverified Release Gates & Open Items

- **`M2-SEC-3` [Medium — UNVERIFIED RELEASE GATE]:**
  - Live **same-user UAC** `hosts` smoke test (`OQ-4.4`) — **NOT RUN**.
  - Live **cross-user Over-the-Shoulder (OTS) UAC** smoke test (distinct Administrator account) — **NOT RUN**.
  - Both remain mandatory manual validation gates before Phase 7 public distribution.
- **`M2-SEC-5` [Low — Open, Deferred]:** Pre-existing `HIGH-4` (`fs::write` sibling backup in `apply.rs`) and `HIGH-5` (transitive `localdev-core`/`rusqlite` linked into `localdev-helper.exe`).
- **`M2-SEC-6` [Low — Open, Deferred]:** Pre-existing test-depth gaps (non-admin token denial, dynamic `PIPE_REJECT_REMOTE_CLIENTS` query, end-to-end `mysql_spawned` persistence error, strict mutex-park ordering).

---

## 6. Final Verdict & Recommendation

**A. PASS** *(M2.1 delta)* — **Phase 6 M2 / M2.1 Authenticated Local Named Pipe IPC can be considered security-reviewed at the code and automated Windows test level.**

Phase 6 may proceed to its next planned step (while keeping **`M2-SEC-3`** live same-user + OTS UAC validation explicitly open as a release gate prior to Phase 7 distribution, and tracking `M2-SEC-5` / `M2-SEC-6` / `M2.1-R1` transparently).

---

**STOP:** Independent security review complete. Zero application source or test files modified. Awaiting your explicit authorization before starting any further work or Phase 7.
