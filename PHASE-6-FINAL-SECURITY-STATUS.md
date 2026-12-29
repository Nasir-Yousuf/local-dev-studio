# LocalDev Studio — Phase 6 Final Security Status Register

**Date:** 2026-12-29  
**Branch:** `main`  
**Code Baseline Verified:** `6a34f37`  
**Workspace Verification:** `cargo fmt --check` PASS · `cargo clippy --workspace --all-targets --all-features -- -D warnings` PASS (0 warnings) · `cargo test --workspace` **199 passed, 0 failed, 1 ignored** (`OQ-4.4`) · release builds PASS (`localdev-helper.exe`: `2,113,536` bytes; `localdev-studio.exe`: `24,591,872` bytes).

> **Strict Evidence Discipline:** Every finding distinguishes separately between **Implemented**, **Automated tests passed**, **Independently reviewed**, **Windows VM verified**, and **Public-release gate satisfied**. No conditional/skipped test or unexecuted VM check is counted as verified.

---

## 1. Consolidated Five-Column Gate Matrix

| Finding | Severity | Implemented | Automated Tests Passed | Independently Reviewed | Windows VM Verified | Public-Release Gate Satisfied |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`M2.1-R1`** | Low | Partial (immediate parent + candidate) | Yes (`pipe_security.rs`) | Yes (`dace697`) | No | **Deferred to Phase 7 M6** (handle-bound Authenticode + ancestor walk) |
| **`M2-SEC-1`** | Medium | **Yes** (`bc38349`) | **Yes** | **Yes** (`dace697`, PASS) | Pending OTS VM check | Pending `M2-SEC-3` live UAC |
| **`M2-SEC-2`** | Medium | **Yes** (`2743113`) | **Yes** (real NTFS junction) | **Yes** (`dace697`, PASS) | Pending clean-VM install | Pending `M2-SEC-3` + Phase 7 M6 |
| **`M2-SEC-3`** | Medium | Test harness ready (`domains_integration.rs`) | N/A (`#[ignore]`) | Yes (plan reviewed) | **NO — `NOT RUN`** | **NO — HARD BLOCKER FOR v1.0** |
| **`M2-SEC-4`** | Low | **Yes** (`bc38349`) | **Yes** (all invariants) | **Yes** (`dace697`, PASS) | Pending `M2-SEC-3` | Pending `M2-SEC-3` |
| **`M2-SEC-5 / HIGH-4`** | Low *(prev. Med correctness)* | **Yes** (`e158dba`, `3e40dce`) | **Yes** *(dangling symlink env-limited 1314)* | **Yes** (`40c3630` Stage 1 + Stage 2 `PASS`) | **Dangling symlink VM item (`HIGH4-R3`)** | Pending `HIGH4-R3` VM check |
| **`M2-SEC-5 / HIGH-5`** | Low *(supply-chain)* | **Deferred** (zero runtime DB/tracing calls) | N/A (`cargo tree` + `dumpbin` audited) | Yes (`0ee58b9` + re-audit) | N/A | **Audit/license gate in Phase 7 M7** (`cargo-deny`/`cargo-audit` + optional decoupling) |
| **`M2-SEC-6`** | Low | **Yes** (`6a34f37`, C1–C4 tests) | **Yes** (C1–C4 passing) | Code-reviewed delta; VM live 2-user/cross-host pending | **C1 2-user + C2 cross-host VM items pending** | Pending clean-VM pass |

---

## 2. Detailed Register (All 8 Findings)

### `M2.1-R1` — Executable-Path TOCTOU & Ancestor Reparse Check
- **Original Description:** `validate_expected_server_executable()` (`pipe.rs:130-158`) validates `candidate.parent()` and `candidate` via `symlink_metadata()` + `ensure_not_reparse_point()` before `normalize_exe_path()` calls `canonicalize()`. Ancestor directories above `candidate.parent()` are not walked, and a theoretical microsecond swap window remains before `canonicalize()`.
- **Current Implementation Status:** Partially mitigated (immediate parent + candidate validated before `canonicalize()`, enforced in both `expected_studio_executable()` and `verify_pipe_server_identity()`).
- **Independent Review Status:** Identified as Low in [PHASE-6-M2.1-INDEPENDENT-SECURITY-REVIEW.md](file:///d:/local-dev/PHASE-6-M2.1-INDEPENDENT-SECURITY-REVIEW.md) (`dace697`); reassessed in [PHASE-6-REMAINING-SECURITY-FINDINGS-ASSESSMENT.md](file:///d:/local-dev/PHASE-6-REMAINING-SECURITY-FINDINGS-ASSESSMENT.md) (`0ee58b9`) and below.
- **Test Evidence:** `validate_expected_server_executable_blocks_missing_dir_and_reparse_parent` in [pipe_security.rs](file:///d:/local-dev/crates/localdev-domains/tests/pipe_security.rs) (PASS; real NTFS junction `mklink /J` parent refused).
- **Code-Level Security Decision:**
  - Under NSIS `currentUser` (`%LOCALAPPDATA%\Programs\LocalDev Studio\`), a **same-user** attacker already has write permissions on the install directory and memory/UI injection rights against unelevated `localdev-studio.exe`. No client-side path check can stop a same-user compromise. Against **cross-user** attackers, Windows user-profile ACLs block write access.
  - **Authenticode nuance:** Authenticode alone does *not* close path-substitution TOCTOU unless signature verification (`WinVerifyTrust` / publisher thumbprint check) is performed against an **open `FILE_FLAG_OPEN_REPARSE_POINT` handle** bound to the live process image (matching `QueryFullProcessImageNameW` / file identity for both `localdev-studio.exe` and `localdev-helper.exe`).
- **Remaining Limitations:** Ancestor reparse walk not implemented; Authenticode handle-binding not yet implemented (binaries currently `NotSigned`).
- **Severity:** **Low**
- **Blocks Phase 7 Implementation?** **No**
- **Blocks Public v1.0 Distribution?** **No independently** — subsumed by mandatory Phase 7 M6 Authenticode code signing & verification requirement.
- **Classification:** **`Deferred to Phase 7 M6`** (with documented residual risk accepted for Phase 6 closure).
- **Owner / Next Action:** Phase 7 M6 — walk ancestors above `candidate.parent()` and perform handle-bound Authenticode publisher verification on both executables.
- **Evidence:** `pipe.rs:117-171, 755-773`; commits `2743113`, `dace697`, `0ee58b9`.

---

### `M2-SEC-1` — Fail Closed on Null Helper Process Handle / Zero PID
- **Original Description:** `invoke_elevated_helper()` previously skipped client PID verification if `ShellExecuteExW("runas")` returned a null `sei.hProcess` or `GetProcessId(h_proc) == 0`.
- **Current Implementation Status:** **Implemented** (`validate_launched_helper_handle()` in `elevation.rs:80-97, 225-234`). Closes handle and drops pipe server on failure; zero pipe I/O occurs without valid handle + PID + `client_process_id() == launched_pid`. No cross-account `OpenProcess` requirement added (preserves OTS compatibility).
- **Independent Review Status:** **Independently reviewed — `PASS`** (`dace697`).
- **Test Evidence:** `validate_launched_helper_handle_fails_closed_on_null_or_zero_pid` in [pipe_security.rs](file:///d:/local-dev/crates/localdev-domains/tests/pipe_security.rs) (PASS; covers all 4 `(is_null, pid)` branches).
- **Remaining Limitations:** Uses extracted helper unit test rather than mocking Win32 `ShellExecuteExW` directly; real broker handle behavior verified during `M2-SEC-3` VM tests.
- **Severity:** Medium (resolved)
- **Blocks Phase 7 Implementation?** **No**
- **Blocks Public v1.0 Distribution?** **No** (live broker confirmation covered by `M2-SEC-3`).
- **Owner / Next Action:** Confirm under live same-user and OTS UAC during `M2-SEC-3`.
- **Evidence:** Commits `bc38349`, `9289e2e`, `dace697`.

---

### `M2-SEC-2` — Reject Reparse-Point Expected Server Executable Before `canonicalize()`
- **Original Description:** `expected_studio_executable()` did not run `ensure_not_reparse_point()` before `normalize_exe_path()` called `canonicalize()`.
- **Current Implementation Status:** **Implemented** (`validate_expected_server_executable()` in `pipe.rs:130-158`, called by both `expected_studio_executable()` and `verify_pipe_server_identity()`).
- **Independent Review Status:** **Independently reviewed — `PASS`** (`dace697`).
- **Test Evidence:** `validate_expected_server_executable_blocks_missing_dir_and_reparse_parent` in [pipe_security.rs](file:///d:/local-dev/crates/localdev-domains/tests/pipe_security.rs) (PASS; regular file, missing, directory, real NTFS junction parent).
- **Remaining Limitations:** Minor ancestor/TOCTOU item tracked separately under `M2.1-R1`.
- **Severity:** Medium (resolved)
- **Blocks Phase 7 Implementation?** **No**
- **Blocks Public v1.0 Distribution?** **No** (`M2.1-R1` deferred to Phase 7 M6).
- **Owner / Next Action:** None required beyond Phase 7 M6 (`M2.1-R1`).
- **Evidence:** Commits `2743113`, `9289e2e`, `dace697`.

---

### `M2-SEC-3` — Live Same-User (`OQ-4.4`) & Cross-User OTS UAC Smoke Tests
- **Original Description:** Real elevated helper execution against `%WINDIR%\System32\drivers\etc\hosts` has never been executed under either same-user split-token UAC (`OQ-4.4`) or cross-user Over-the-Shoulder (OTS) UAC with distinct Administrator credentials.
- **Current Implementation Status:** Test harness implemented in [domains_integration.rs](file:///d:/local-dev/src-tauri/tests/domains_integration.rs#L159-L400) (`#[ignore]`); detailed Windows VM execution plan documented in [PHASE-6-M2-SEC-3-UAC-VM-TEST-PLAN.md](file:///d:/local-dev/PHASE-6-M2-SEC-3-UAC-VM-TEST-PLAN.md).
- **Independent Review Status:** **NOT EXECUTED** (plan documented only; cannot be replaced by mocks or unit tests because `localdev-helper.exe` strictly resolves `System32\drivers\etc\hosts` via `GetSystemDirectoryW`).
- **Test Evidence:** **`NOT RUN`** *(ignored in `cargo test --workspace` — 1 ignored test)*. Real Windows `hosts` confirmed untouched (`880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65`).
- **Remaining Limitations:** Zero live runtime proof yet that `UserA` → `AdminB` OTS elevation succeeds across `D:P(A;;GA;;;<UserASID>)(A;;GRGW;;;BA)`, `GetNamedPipeServerProcessId`, `QueryFullProcessImageNameW`, and `sei.hProcess` wait.
- **Severity:** **Medium (Mandatory Release Gate)**
- **Blocks Phase 7 Implementation?** **No** (packaging/installer engineering can proceed safely).
- **Blocks Public v1.0 Distribution?** **YES — HARD BLOCKER.**
- **Owner / Next Action:** Execute both Gate 1 (`OQ-4.4`) and Gate 2 (OTS UAC) in disposable Win10 22H2 and Win11 VMs per [PHASE-6-M2-SEC-3-UAC-VM-TEST-PLAN.md](file:///d:/local-dev/PHASE-6-M2-SEC-3-UAC-VM-TEST-PLAN.md) and archive SHA-256 evidence before v1.0 release.
- **Evidence:** `domains_integration.rs:159-400`, `PHASE-6-M2-SEC-3-UAC-VM-TEST-PLAN.md`, `PHASE-6-REMAINING-SECURITY-FINDINGS-ASSESSMENT.md`.

---

### `M2-SEC-4` — Validate Helper Response Consistency Invariants
- **Original Description:** Client did not cross-check all successful `HelperResponse` fields against the approved `HelperRequest`.
- **Current Implementation Status:** **Implemented** (`validate_helper_response_consistency()` in `elevation.rs:101-151, 263`, enforced before `domains_ipc.rs:292-327` persists `hosts_synced`).
- **Independent Review Status:** **Independently reviewed — `PASS`** (`dace697`).
- **Test Evidence:** `validate_helper_response_consistency_checks_all_invariants` in [pipe_security.rs](file:///d:/local-dev/crates/localdev-domains/tests/pipe_security.rs) (PASS; covers `EXIT_OK`, `EXIT_DNS_FLUSH_WARN`, mismatched hashes, missing `new_hosts_sha256`, invalid exit codes, `dns_flushed` mismatches, `entry_count` mismatch, and `ok=false` rules).
- **Remaining Limitations:** None at unit/code level.
- **Severity:** Low (resolved)
- **Blocks Phase 7 Implementation?** **No**
- **Blocks Public v1.0 Distribution?** **No**
- **Owner / Next Action:** None (exercised end-to-end during `M2-SEC-3`).
- **Evidence:** Commits `bc38349`, `9289e2e`, `dace697`.

---

### `M2-SEC-5 / HIGH-4` — Secure Atomic Hosts Sibling Backup & Explicit Rollback
- **Original Description:** `apply.rs` previously used `sibling_bak.exists()` (follows dangling symlinks), non-atomic `fs::write(&sibling_bak, ...)`, and `let _ = fs::copy(...)` silent rollback.
- **Current Implementation Status:** **Implemented** (`e158dba`, `bf16945`, `3e40dce`). Eliminated `Path::exists()`, added open-handle `FILE_FLAG_OPEN_REPARSE_POINT` + `nNumberOfLinks == 1` + `FILE_ATTRIBUTE_READONLY` checks, `CREATE_NEW` + `FILE_ATTRIBUTE_NORMAL` + `sync_all()` staging, unified `publish_staged_file_atomic()` ensuring temp cleanup on **every** failure path (including re-validation errors) and failing closed on vanished targets for `hosts`, and SHA-256-verified explicit rollback reporting.
- **Independent Review Status:**
  - Stage 1 (`0ee58b9..99f2c6b`): **`PASS WITH TARGETED FOLLOW-UPS`** ([PHASE-6-HIGH-4-INDEPENDENT-SECURITY-REVIEW.md](file:///d:/local-dev/PHASE-6-HIGH-4-INDEPENDENT-SECURITY-REVIEW.md), `40c3630`) — 0 Critical, 0 High, 0 Medium, 3 Low (`HIGH4-R1`, `HIGH4-R2`, `HIGH4-R3`), 3 Informational.
  - Stage 2 (`3e40dce`): **`PASS`** ([PHASE-6-HIGH-4-FOLLOWUP-REVIEW.md](file:///d:/local-dev/PHASE-6-HIGH-4-FOLLOWUP-REVIEW.md), separate read-only subagent `1f7dc0e2-6333-4dc6-bce9-92c3b8b13763`) — `HIGH4-R1`, `HIGH4-R2`, `HIGH4-I1` **RESOLVED**, 0 Critical/High/Medium/Low introduced.
- **Test Evidence:**
  - `high4_backup.rs`: 5 passed (normal create/replace, real NTFS junction/dir/hardlink/parent-junction/exclusive-lock cleanup, rollback SHA tampering/missing/hardlink/junction, missing `hosts`).
  - `apply::high4_followup_tests`: 2 passed (temp cleanup on directory/hardlink re-validation errors, vanished target `NotFound`, concurrent no-clobber, `FILE_ATTRIBUTE_TEMPORARY == 0`, open-handle `readonly` rejection).
  - **Environment limitation (`HIGH4-R3`):** `dangling_symlink_rejected_when_os_permits_creation` hit `ERROR_PRIVILEGE_NOT_HELD (1314)` on this non-Admin/non-Developer-Mode host and **did not execute its live symlink branch**.
- **Remaining Limitations:** `HIGH4-R3` (VM test with Developer Mode/Admin), Win32 path-based `MoveFileExW` theoretical microsecond swap window when replacing an existing file inside Admin/SYSTEM-only `System32\drivers\etc\`, and non-blocking `HIGH4-I2`/`HIGH4-I3`.
- **Severity:** Low (residual VM/OS caveats only; original defect **resolved**)
- **Blocks Phase 7 Implementation?** **No**
- **Blocks Public v1.0 Distribution?** Run `HIGH4-R3` live dangling-symlink check during the `M2-SEC-3` VM pass.
- **Owner / Next Action:** Execute `HIGH4-R3` inside disposable VM with Developer Mode enabled.
- **Evidence:** Commits `e158dba`, `bf16945`, `99f2c6b`, `40c3630`, `3e40dce`; `PHASE-6-HIGH-4-REMEDIATION-REPORT.md`, `PHASE-6-HIGH-4-INDEPENDENT-SECURITY-REVIEW.md`, `PHASE-6-HIGH-4-FOLLOWUP-REVIEW.md`.

---

### `M2-SEC-5 / HIGH-5` — Elevated Helper Transitive Dependency Surface
- **Original Description:** `localdev-helper.exe` transitively pulls `rusqlite v0.32.1`, `tracing-subscriber v0.3.24`, and `tracing-appender v0.2.6` via `localdev-core` (imported unconditionally by both `localdev-win` and `localdev-domains`).
- **Current Implementation Status:** **Deferred** — cleanly assessed with **zero** redesign of `localdev-core` or Named Pipe IPC.
- **Verified Direct Inspection Findings (Correcting Earlier Report!):**
  - `cargo tree -p localdev-helper -i rusqlite`: `localdev-helper → {localdev-domains, localdev-win} → localdev-core → rusqlite v0.32.1`.
  - `cargo tree -p localdev-helper -i tracing`: `localdev-core` pulls `tracing-subscriber v0.3.24` and `tracing-appender v0.2.6`.
  - `cargo tree -p localdev-helper -e build`: zero extra build-script crates directly under helper.
  - `dumpbin.exe /DEPENDENTS target\release\localdev-helper.exe`: OS DLLs + UCRT + **`VCRUNTIME140.dll`** (tracked under Phase 7 `OD-7.4` `+crt-static`); zero `sqlite3.dll`.
  - Binary string scan of `target\release\localdev-helper.exe` (`2,113,536` bytes): `sqlite3` = **`10`**, **`SQLite format 3` = `1`** *(factual correction: earlier `0ee58b9` report stated `SQLite format 3` literal was absent)*, `sqlite3_open` = `0`, `rusqlite` = `0`, `tracing_subscriber` = `0`, `tracing_appender` = `0`, `libsqlite3` = `0`.
  - `crates/localdev-helper/src/main.rs` makes **zero** SQLite, `tracing`, Tokio, Tauri, or network calls at runtime.
- **Decoupling Assessment & Rationale for Deferral:**
  - `localdev-win` imports `CoreError` (`credentials.rs`, `process.rs`, `secure_file.rs`) + 2 port constants (`ports.rs`); `localdev-domains` imports `StoragePaths`/`MetadataDb`/`BackupDbRow` (`backup.rs`, `elevation.rs`) + `ApiError`/`ErrorCode` (`error.rs`).
  - `CoreError` unconditionally embeds `Database(#[from] rusqlite::Error)`. Feature-gating `db`/`logging` in `localdev-core` changes the public `CoreError` enum shape across 10+ crates, or extracting a tiny `localdev-domains-proto` crate alters workspace crate boundaries — both exceed narrow Phase 6 closure scope.
- **Severity:** **Low (supply-chain / binary hygiene)**
- **Blocks Phase 7 Implementation?** **No**
- **Blocks Public v1.0 Distribution?** **No hard runtime blocker**; recommended before v1.0 RC alongside `cargo-deny`/`cargo-audit` license & CVE scanning (Phase 7 M7) — or decouple via `localdev-domains-proto` / feature-gated `localdev-core` as a dedicated pre-RC PR.
- **Owner / Next Action:** Phase 7 M7 supply-chain audit (`cargo-deny` + `cargo-audit` + `THIRD-PARTY-LICENSES.txt`); evaluate decoupling before signing v1.0.
- **Evidence:** `crates/localdev-core/Cargo.toml`, `crates/localdev-core/src/error.rs`, `crates/localdev-win/Cargo.toml`, `crates/localdev-domains/Cargo.toml`, `crates/localdev-helper/Cargo.toml`, `cargo tree`, `dumpbin /DEPENDENTS`.

---

### `M2-SEC-6` — Four Remaining Regression-Test Depth Gaps (`C1`–`C4`)
- **Original Description:** Four depth gaps identified in M2/M2.1 reviews: (C1) non-admin User B pipe denial, (C2) dynamic `PIPE_REJECT_REMOTE_CLIENTS` verification, (C3) end-to-end MySQL post-spawn persistence failure, (C4) deterministic queued shutdown/start mutex parking proof.
- **Current Implementation Status:** **Automated coverage implemented & passing** in commit **`6a34f37`**:
  - **C1 (`c1_pipe_binary_dacl_and_kernel_access_check_deny_non_creator_non_admin_token`):** Parses actual binary kernel DACL (`SE_DACL_PROTECTED`, strictly 2 `ACCESS_ALLOWED_ACE`s: creator `0x001F_01FF` + `BA` `0x0012_019F` with zero `WRITE_DAC`/`WRITE_OWNER`/`DELETE`), creates a restricted impersonation token disabling **both** creator SID and `BUILTIN\Administrators` via `CreateRestrictedToken`, and verifies Win32 kernel **`AccessCheck`** denies `FILE_GENERIC_READ | FILE_GENERIC_WRITE` (`access_status == 0`). *Remaining VM item:* live two-account `CreateFileW` probe from non-admin `UserC`.
  - **C2 (`c2_pipe_server_configures_and_enforces_reject_remote_clients`):** Exposes `PipeServer::pipe_mode()` returning the exact `dwPipeMode` passed to `CreateNamedPipeW` (asserts `PIPE_REJECT_REMOTE_CLIENTS` bit set) AND dynamically attempts `CreateFileW` against the live pipe over both `\\127.0.0.1\pipe\...` and `\\<COMPUTERNAME>\pipe\...`, confirming both return **`ERROR_ACCESS_DENIED (5)`**. *Remaining VM item:* true cross-host SMB test from a second VM.
  - **C3 (`c3_mysql_post_spawn_identity_persistence_failure_reports_partial_and_preserves_process`):** Extracts `run_mysql_spawn_and_persist_flow()` in `src-tauri/src/orchestrator.rs`, spawns a real benign `PING.EXE` child process under `ProcessManager` with MySQL's exact safety flags (`kill_on_job_close: false`, `allow_force_kill_on_timeout: false`), passes an existing directory as `db_path` to trigger real `MetadataDb::open` failure post-spawn, and verifies `succeeded == false`, `partial_failure == true`, PID + persistence failure message, Apache never runs, process stays active (never force-killed), zero DB file created, and safe test-only cleanup.
  - **C4 (`c4_queued_starts_prove_mutex_parking_before_quit_release`):** Pins Apache, MySQL, and stack-start futures in `src-tauri/src/lib.rs`, polls all three directly against `stack_op_lock` with `Waker::noop()` verifying **`Poll::Pending`** (mathematically proving FIFO queue parking **before** `release_quit.notify_one()`), zero sleeps, then asserts all three wake and return `ErrorCode::Cancelled` after `allow_exit == true`.
- **Independent Review Status:** Self-implemented in `6a34f37` (not yet given a separate subagent review — strictly test additions + 2-method accessor/parameter extraction).
- **Test Evidence:** All 4 tests passed inside full `cargo test --workspace` (**199 passed, 0 failed, 1 ignored**). Note: untouched `real_composer_detection_install_switching_and_execution` hit its previously observed transient `Timeout(25000)` once during `task-1517` under parallel load, then passed cleanly on `task-1521`.
- **Remaining Limitations:** Live two-account `UserC` `CreateFileW` probe (C1) and true cross-host SMB probe (C2) remain companion items inside [PHASE-6-M2-SEC-3-UAC-VM-TEST-PLAN.md](file:///d:/local-dev/PHASE-6-M2-SEC-3-UAC-VM-TEST-PLAN.md).
- **Severity:** **Low** (automated gaps closed; 2 live VM probes remain)
- **Blocks Phase 7 Implementation?** **No**
- **Blocks Public v1.0 Distribution?** Run companion C1/C2 probes during the `M2-SEC-3` VM pass.
- **Owner / Next Action:** Execute companion VM probes alongside `M2-SEC-3`.
- **Evidence:** Commit `6a34f37`; `pipe_security.rs`, `orchestrator.rs`, `lib.rs`.
