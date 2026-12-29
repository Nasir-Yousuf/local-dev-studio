# LocalDev Studio — Phase 6 Remaining Security Findings Assessment

**Date:** 2026-12-29  
**Branch:** `main`  
**Verified Baseline:** `dace697` ([PHASE-6-M2.1-INDEPENDENT-SECURITY-REVIEW.md](file:///d:/local-dev/PHASE-6-M2.1-INDEPENDENT-SECURITY-REVIEW.md)), clean working tree  
**Mode:** **Assessment Only** — zero application source, tests, config, or existing documentation modified.

---

## 1. Executive Summary

Following the PASS verdict of Phase 6 M2 / M2.1 (**Authenticated Local Named Pipe IPC**), four items remain open or unverified: **`M2.1-R1`**, **`M2-SEC-5`** (`HIGH-4` & `HIGH-5`), **`M2-SEC-6`**, and **`M2-SEC-3`**. Direct source, dependency-tree, and binary inspection shows:

- **Zero Critical or High exploitable privilege-escalation bugs** remain in the M2/M2.1 Named Pipe IPC implementation.
- **`M2.1-R1` (exe-path TOCTOU):** Genuine **defense-in-depth improvement**, **not** an exploitable vulnerability in standard protected install locations (and **not** solved by Authenticode alone without handle-based verification). Non-blocking for Phase 6; recommended alongside Phase 7 M6 signing.
- **`M2-SEC-5 / HIGH-4` (`sibling_bak` write safety):** **Real correctness/defense-in-depth defect** (`Path::exists()` skips dangling symlinks before `fs::write`), mitigated in practice by `%WINDIR%\System32\drivers\etc\` being Administrator/SYSTEM-only. Small atomic handle-based fix recommended before v1.0.
- **`M2-SEC-5 / HIGH-5` (helper dependency surface):** **Confirmed via `cargo tree` and binary scan** (`localdev-helper.exe` `2,101,760` bytes; `10` ASCII hits for `sqlite3|rusqlite|tracing_subscriber`). Zero SQLite/tracing calls occur at runtime, but transitive `rusqlite`/`libsqlite3-sys` C code and `tracing-subscriber` inflate supply-chain, CVE, and license scope. Architectural split is desirable pre-v1.0, **not** a Phase 6/7 implementation blocker.
- **`M2-SEC-6` (test-depth gaps):** Real confidence gaps, non-blocking for implementation; concrete test designs documented below.
- **`M2-SEC-3` (live same-user `OQ-4.4` & cross-user OTS UAC):** **Mandatory pre-distribution release gate.** Cannot be replaced by mocks or automated unit tests.

---

## 2. Verified Git Baseline & Inspected Artifacts

- **Git:** `main` @ `dace697` (clean tree); prior commits `1052fe3`, `1a80026`, `9289e2e`, `dace697` intact.
- **Documents confirmed present and read:**
  - `PHASE-6-M2-INDEPENDENT-SECURITY-REVIEW.md`
  - `PHASE-6-M2.1-VERIFICATION.md`
  - `PHASE-6-M2.1-INDEPENDENT-SECURITY-REVIEW.md`
  - `PHASE-6-M0-HELPER-IPC-ADR.md`
  - `PHASE-6-ROADMAP-ASSESSMENT.md`
  - `PHASE-6-PRODUCTION-READINESS-MATRIX.md`
  - `PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md`
- **Source & artifacts inspected:**
  - `crates/localdev-domains/src/pipe.rs`, `apply.rs`, `elevation.rs`, `tests/pipe_security.rs`
  - `crates/localdev-helper/src/main.rs`, `crates/localdev-win/src/process.rs`, `secure_file.rs`
  - `src-tauri/src/orchestrator.rs`, `src-tauri/src/lib.rs`, `src-tauri/tests/domains_integration.rs`
  - `cargo tree -p localdev-helper` (`-e normal --depth 3`, `-i rusqlite`, `-i tracing`)
  - `target\release\localdev-helper.exe` (`2,101,760` bytes) read-only string check (`10` matches for `sqlite3|rusqlite|tracing_subscriber`; `sqlite3_open` / `SQLite format 3` exact literal not present)
  - Real `localdev_core` import scan across `localdev-win` and `localdev-domains`.

---

## 3. Summary Classification Matrix

| Finding | Severity | Confidence | Status | Phase 6 Impact | Phase 7 Impl Impact | Public Dist Impact |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`M2.1-R1`** (Exe-path TOCTOU & ancestor check) | **Low** | High | Partially Mitigated | Non-blocking | Optional polish alongside M6 | Recommended defense-in-depth |
| **`M2-SEC-5 / HIGH-4`** (`sibling_bak` `exists()` + `fs::write` & `fs::copy` rollback) | **Low** *(Medium for correctness)* | High | Open | Non-blocking | Recommended pre-RC | Fix before v1.0 RC |
| **`M2-SEC-5 / HIGH-5`** (Transitive `rusqlite` / `tracing` in helper) | **Low** *(supply-chain)* | High | Open | Non-blocking | Tracked for license/audit | Recommended pre-v1.0; not a blocker if audited |
| **`M2-SEC-6`** (4 regression-test depth gaps) | **Low** | High | Open | Non-blocking | Fold into clean-VM QA | Close VM items before v1.0 |
| **`M2-SEC-3`** (Live same-user `OQ-4.4` + cross-user OTS UAC) | **Medium** | High | **Release Gate** | Explicitly deferred | **Does not block coding; blocks release** | **Hard blocker for v1.0** |

---

## 4. Detailed Findings Analysis

### Finding A: `M2.1-R1` — Executable-Path TOCTOU & Ancestor Reparse Check

- **Exact locations:**
  - `crates/localdev-domains/src/pipe.rs:117-126` (`normalize_exe_path`)
  - `crates/localdev-domains/src/pipe.rs:130-158` (`validate_expected_server_executable`)
  - `crates/localdev-domains/src/pipe.rs:162-170` (`expected_studio_executable`)
  - `crates/localdev-domains/src/pipe.rs:755-770` (`verify_pipe_server_identity`)
- **Facts verified:**
  - `validate_expected_server_executable()` checks `candidate.parent()` and `candidate` via `symlink_metadata()` + `ensure_not_reparse_point()` **before** `normalize_exe_path()` calls `canonicalize()`.
  - Higher ancestors above `candidate.parent()` are **not** walked for junctions/reparse points.
  - There is a microsecond window between `symlink_metadata()` and `canonicalize()` (and note `verify_pipe_server_identity` compares against the **already-running** pipe server PID's OS-resolved image path from `QueryFullProcessImageNameW`, not a newly spawned process).
- **Threat & exploitability assessment:**
  - Exploiting this requires **write permission to the install directory** (or an ancestor directory) to swap `localdev-studio.exe` with a symlink in the microsecond window between `symlink_metadata` and `canonicalize`, **plus** winning the UAC prompt.
  - **Note on NSIS `currentUser` (`PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md` #1):** Under per-user install (`%LOCALAPPDATA%\...`), a *same-user* attacker **already** has write access to the install directory and memory/UI injection rights into unelevated `localdev-studio.exe` (explicitly documented as outside what any client-side path check can stop!). Against cross-user attackers, Windows user-profile ACLs block access to `%LOCALAPPDATA%\...`.
  - **Authenticode nuance:** Authenticode alone verifies the *signature of the file opened during verification*, **not** atomicity across separate path checks — unless verification runs on the **exact handle** or via `WinVerifyTrust` against the live process image / handle.
- **Classification:** **Defense-in-depth improvement** (theoretical race, not an exploitable cross-boundary vulnerability).
- **Smallest sound remediation:** Walk existing ancestors above `candidate.parent()` with `ensure_not_reparse_point`, and in Phase 7 M6 run Authenticode publisher verification against an open `FILE_FLAG_OPEN_REPARSE_POINT` handle (both `localdev-studio.exe` and `localdev-helper.exe`).

---

### Finding B: `M2-SEC-5` — Elevated Helper Backup-Write Safety (`HIGH-4`) & Dependency Surface (`HIGH-5`)

#### `HIGH-4` — `sibling_bak` (`hosts.localdev.last.bak`) write & rollback
- **Exact locations:**
  - `crates/localdev-domains/src/apply.rs:215-232` (`hosts_path` metadata/read)
  - `crates/localdev-domains/src/apply.rs:285-299` (`sibling_bak` check + `fs::write`)
  - `crates/localdev-domains/src/apply.rs:301-317` (temp write, `MoveFileExW`, `fs::read` verify, `let _ = fs::copy(&sibling_bak, hosts_path);`)
- **Facts verified:**
  - **Confirmed defect (line 290):** `if sibling_bak.exists() { check_no_reparse(&sibling_bak)?; } fs::write(&sibling_bak, &live_bytes)` — `Path::exists()` **follows symlinks**, returning `false` for a dangling symlink, so `check_no_reparse` is skipped and `fs::write` follows it!
  - Also `fs::write` overwrites in place without `sync_all()` or atomic rename (power-loss risk of truncated backup), and rollback line `312` discards `fs::copy` errors silently (`let _ =`).
  - **Caller-controlled paths?** **No.** Both `hosts_path` and `etc_dir` come strictly from `GetSystemDirectoryW` + `\drivers\etc\hosts` (`apply.rs:48-54`), and `SIBLING_BACKUP_NAME` is a hardcoded constant (`hosts.localdev.last.bak`).
  - **Exploitability:** Writing/planting a dangling symlink inside `%WINDIR%\System32\drivers\etc\` requires **Administrator or SYSTEM privileges already** — so there is **no unprivileged-to-admin privilege escalation**. The realistic risk is correctness/durability (truncated backup or ignored rollback failure).
- **Recommended remediation (~20 lines, pre-v1.0 RC):** Replace `exists()` + `fs::write` with `symlink_metadata()` check + `write_temp_no_reparse` + `sync_all()` + `move_replace_with_retry(&bak_tmp, &sibling_bak)` (reusing the exact helpers already in `apply.rs`!). Surface rollback `fs::copy` errors if post-write SHA check ever fails.

#### `HIGH-5` — Transitive `localdev-core`, `rusqlite` & `tracing` in `localdev-helper.exe`
- **Exact locations & evidence:**
  - `cargo tree -p localdev-helper -i rusqlite`: `localdev-helper → localdev-domains → localdev-core → rusqlite v0.32.1` AND `localdev-helper → localdev-win → localdev-core → rusqlite v0.32.1`.
  - `cargo tree -p localdev-helper -i tracing`: `localdev-core` pulls `tracing-subscriber v0.3.24` and `tracing-appender v0.2.6`.
  - `localdev_core` usage is tiny:
    - `localdev-win`: uses `CoreError` (`credentials.rs`, `process.rs`, `secure_file.rs`) and two port constants (`ports.rs`).
    - `localdev-domains`: uses `StoragePaths`/`MetadataDb`/`BackupDbRow` (`backup.rs`, `elevation.rs`) and `ApiError`/`ErrorCode` (`error.rs`).
  - `crates/localdev-helper/src/main.rs` makes **zero** SQLite, `tracing`, Tokio, or Tauri calls.
  - Release binary: `target\release\localdev-helper.exe` = **`2,101,760` bytes (~2.00 MiB)**; read-only scan found **`10`** ASCII hits for `sqlite3|rusqlite|tracing_subscriber` (exact `sqlite3_open` / `SQLite format 3` literals were not present, suggesting partial linker stripping while leaving residual metadata/symbols and full build-time C compilation/CVE exposure).
- **Assessment:** Desirable architectural cleanup, **not** an active runtime vulnerability. Decoupling `localdev-domains` into a tiny `localdev-domains-proto` crate (or making `localdev-core` an optional `db` feature in `localdev-domains`/`localdev-win`) would shrink `localdev-helper.exe` dramatically and eliminate `libsqlite3-sys` from the elevated helper's supply chain.

---

### Finding C: `M2-SEC-6` — Remaining Regression-Test Gaps

| # | Gap | Existing Test & What It Proves | Missing Assertion & Risk | Recommended Test Design & Env Needed |
| :-: | :--- | :--- | :--- | :--- |
| 1 | **Non-admin local user denial** | `pipe_security::pipe_server_enforces_first_instance_and_protected_dacl` (`pipe_security.rs:58-84`) checks kernel SDDL (`D:P`, creator, `BA`, `!WD`, `!AU`). | Does not attempt an actual `CreateFileW` open from a second non-admin user SID (`ERROR_ACCESS_DENIED`). | Disposable Windows VM with User A & non-admin User B: User A creates pipe, User B runs client probe asserting `ERROR_ACCESS_DENIED` (5). |
| 2 | **Dynamic `PIPE_REJECT_REMOTE_CLIENTS`** | Static inspection of `CreateNamedPipeW` flags (`pipe.rs:455`). | No runtime check confirming remote flag is active on the live handle (or SMB rejection test). | Automated SMB loopback test (`\\127.0.0.1\pipe\...` / `\\<hostname>\pipe\...`) or `NtQueryInformationFile` / VM network client asserting rejection. |
| 3 | **End-to-end MySQL post-spawn persistence failure** | `orchestrator::tests::finalize_start_all_report_sets_partial_failure_only_when_mysql_spawned` (`orchestrator.rs:1009`) proves the 3-line helper logic. | Does not execute `execute_stack_start_all` with a real spawned MySQL process + unopenable DB path to prove `partial_failure == true` end-to-end. | Local dev / CI with managed MySQL 8.4: run `execute_stack_start_all` against an isolated temp `DataRoot` with a directory-as-DB path, assert `succeeded == false && partial_failure == true`, then stop MySQL gracefully. |
| 4 | **Exact queued start vs quit parking** | `m1_stack_tests::queued_service_start_rejected_after_quit_authorizes_exit` (`lib.rs:4347`) asserts `lock.try_lock().is_err()` (proves `quit_task` holds lock). | Does not guarantee `queued_start` already reached `lock_s.lock().await` before `release_quit.notify_one()`. | Low risk (guard still rejects deterministically regardless of wake order); optional multi-thread test using a custom notified waiter wrapper if desired. |

---

### Finding D: `M2-SEC-3` — Live UAC Release Gates (UNVERIFIED)

- **Existing implementation:** `src-tauri/tests/domains_integration.rs:159-399` (`gated_real_windows_hosts_uac_smoke_test`, `#[ignore]`).
- **Can it use a temporary `hosts` file?** **No** — by design `localdev-helper.exe` refuses all caller-supplied target paths and resolves `%WINDIR%\System32\drivers\etc\hosts` exclusively via `GetSystemDirectoryW`. Therefore, verifying the true elevated helper path requires touching the real `hosts` file inside a controlled test environment (with automatic baseline backup + byte-for-byte restoration).
- **Required environments & evidence:**
  1. **Gate 1 — Same-user UAC (`OQ-4.4`):**
     - **Env:** Clean Windows 10 22H2 / Windows 11 VM snapshot (or explicitly approved dev machine), single Admin account (split-token UAC).
     - **Run:** `cargo test -p localdev-studio --test domains_integration gated_real_windows_hosts_uac_smoke_test -- --ignored --nocapture` (after building release `localdev-helper.exe`).
     - **Evidence:** Baseline size & SHA-256; Step 2 UAC **Cancel** → `ElevationCancelled` + identical hash; Step 3 UAC **Approve** → adds `127.0.0.1 localdev-phase4-smoke.test` only + verbatim prefix + empty `cache\ipc`; Step 4 DNS loopback check; Step 5 UAC **Approve** → byte-for-byte restoration matching baseline SHA-256.
  2. **Gate 2 — Cross-user Over-the-Shoulder (OTS) UAC:**
     - **Env:** Disposable Windows VM with (a) standard non-admin user running `localdev-studio.exe` and (b) separate local Administrator account credentials entered at the UAC prompt.
     - **Evidence:** All 5 steps above succeed across distinct SIDs — specifically confirming `D:P(A;;GA;;;<UserASID>)(A;;GRGW;;;BA)` allows `AdminB` to connect via `CreateFileW`, `GetNamedPipeServerProcessId` + `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` works from `AdminB` → `UserA`, `GetNamedPipeClientProcessId` + `WaitForSingleObject(sei.hProcess)` + `GetExitCodeProcess` work from `UserA` → `AdminB`, and `hosts` restores byte-for-byte.
- **Status:** **Neither gate was executed.** Do not claim either passed.

---

## 5. Cross-Finding Risk Assessment

- **Does `M2.1-R1` undermine Named Pipe server auth?** No under normal install-dir ACLs; same-user attackers on `currentUser` NSIS installs already control the unelevated Studio process itself.
- **Does `HIGH-4` undermine `hosts`-file safety?** No for unprivileged attackers (`System32\drivers\etc` is Admin-only); yes for power-loss durability of `hosts.localdev.last.bak` and dangling-symlink edge hygiene — easy 20-line fix.
- **Does `HIGH-5` undermine the minimal-helper architecture?** Partially at the **supply-chain & audit** level (C SQLite compiled into the crate graph), **not** at the runtime IPC boundary (helper makes zero DB/network/logging calls).
- **Are automated tests sufficient to validate the security boundary?** They cover the Named Pipe protocol, kernel DACL SDDL, rogue-server rejection, reparse junctions, `GetSystemDirectoryW`, and response consistency — **but cannot replace Gate 1 (`OQ-4.4`) and Gate 2 (OTS UAC)**.

---

## 6. Proposed Milestones & Security-Readiness Recommendation

1. **Before Phase 7 M6 (signing & RC packaging) — optional small `Phase 6 M3` cleanup PR (~1 small commit, no rewrite):**
   - Fix `HIGH-4` (`sibling_bak` atomic temp-write + `symlink_metadata` + rollback error handling in `apply.rs`).
   - Optionally tighten `M2.1-R1` (walk ancestor dirs in `validate_expected_server_executable`).
   - Optionally gate `localdev-core` behind default-on `db` feature / tiny `localdev-domains-proto` crate (`HIGH-5`) before generating final `THIRD-PARTY-LICENSES.txt` and signing `localdev-helper.exe`.
2. **Mandatory Before Public Distribution (Release Blockers):**
   - Execute **`M2-SEC-3` Gate 1** (same-user UAC `OQ-4.4`) and **Gate 2** (cross-user OTS UAC) in a disposable Windows VM and archive SHA-256 evidence.
   - Complete **`M2-SEC-6` #1 & #2** (non-admin User B pipe denial + remote pipe rejection) during the same VM pass.
   - Complete Phase 7 M6 Authenticode code signing and hook thumbprint verification into `verify_pipe_server_identity` & `resolve_helper_executable`.

**Updated Security-Readiness Verdict:** **Phase 6 IPC/lifecycle security hardening is ready to advance toward Phase 7 planning/implementation**, provided **`M2-SEC-3` (both live UAC gates)** remains a strict hard blocker before any public release, and **`HIGH-4`** is fixed before the v1.0 release candidate.

---

**STOP:** Assessment complete. Zero application source, tests, or config modified. Awaiting your explicit authorization before implementing any fixes or starting Phase 7.
