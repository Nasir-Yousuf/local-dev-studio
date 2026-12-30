# LocalDev Studio — Phase 6 Closure & Phase 7 Readiness Assessment

**Date:** 2026-12-29  
**Branch:** `main`  
**Verified Code Baseline:** `6a34f37`  
**Companion Security Register:** [PHASE-6-FINAL-SECURITY-STATUS.md](file:///d:/local-dev/PHASE-6-FINAL-SECURITY-STATUS.md)  
**Companion VM Test Plan:** [PHASE-6-M2-SEC-3-UAC-VM-TEST-PLAN.md](file:///d:/local-dev/PHASE-6-M2-SEC-3-UAC-VM-TEST-PLAN.md)

---

## 1. Phase 6 Scope & Delivered Capabilities

Across Phase 6 (`M0` → `M1`/`M1.1`/`M1.2`/`M1.3` → `M2`/`M2.1` → `HIGH-4` → `M2-SEC-6` closure pass), LocalDev Studio completed the core security and reliability hardening baseline:

- **M0 — Critical Security & Architecture Baseline:** Remediated `CRIT-1` (helper request-file deletion boundary & ADR), `CRIT-2` (MySQL wildcard `_` escaping in `GRANT`), and foundational Win32/path protections; established Option B Named Pipe ADR ([PHASE-6-M0-HELPER-IPC-ADR.md](file:///d:/local-dev/PHASE-6-M0-HELPER-IPC-ADR.md), `021fd43`).
- **M1 / M1.1 / M1.2 / M1.3 — Process Supervision, Locking, Shutdown & Recovery:** Enforced `Stopping → Degraded` on MySQL no-force-kill timeout, `monitor_gen` stale-probe protection, transactional multi-instance MySQL identity persistence & clearing, error propagation (`partial_failure` truthfulness), lock ordering (`stack_op_lock → project_lock → db.lock()`), `ensure_not_shutting_down` guard across all service-start/restart/reload IPC commands, and asynchronous `CloseRequested` handling. M1.3 independent review verdict: **`PASS`** (`21cf372`).
- **M2 / M2.1 — Authenticated Local Named Pipe IPC:** Replaced disk-based request/response IPC with `\\.\pipe\localdev-hosts-<128-bit-csprng-hex>`, `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`, protected DACL `D:P(A;;GA;;;<creator-sid>)(A;;GRGW;;;BA)`, `SECURITY_IDENTIFICATION`, `GetNamedPipeServerProcessId` + sibling `localdev-studio.exe` identity check (rejecting reparse points before `canonicalize()`), fail-closed null-handle/zero-PID launch check, and full `HelperResponse` invariant validation. M2.1 independent review verdict: **`PASS`** (`dace697`).
- **`HIGH-4` Remediation + Two-Stage Independent Review:** Eliminated `Path::exists()` dangling-symlink bypass, implemented exclusive `CREATE_NEW | FILE_FLAG_OPEN_REPARSE_POINT` + `FILE_ATTRIBUTE_NORMAL` + `sync_all()` staging with guaranteed temp cleanup on **every** error path (including re-validation errors), open-handle `FILE_ATTRIBUTE_READONLY` and `nNumberOfLinks == 1` validation, and SHA-256-verified explicit rollback reporting. Stage 1 (`40c3630`) → follow-up (`3e40dce`) → Stage 2 independent subagent review verdict: **`PASS`**.
- **`M2-SEC-6` Automated Depth Closure (`6a34f37`):** Added binary DACL + kernel `AccessCheck` denial (`C1`), dynamic `pipe_mode()` + SMB loopback rejection (`C2`), controlled `run_mysql_spawn_and_persist_flow` post-spawn DB persistence failure test (`C3`), and deterministic `Waker::noop()` `Poll::Pending` mutex-parking test (`C4`).

*(Note: Items originally planned in `PHASE-6-ROADMAP-ASSESSMENT.md` beyond security/lifecycle/IPC — such as broader license auditing, packaging, Authenticode signing, NSIS hooks, and clean-VM matrix — overlap directly with Phase 7 and remain tracked below in §§5–6, §10.)*

---

## 2. Security Findings Status

See complete per-finding table and evidence links in [PHASE-6-FINAL-SECURITY-STATUS.md](file:///d:/local-dev/PHASE-6-FINAL-SECURITY-STATUS.md):
- **Resolved & Independently Reviewed:** `M2-SEC-1`, `M2-SEC-2`, `M2-SEC-4`, `M2-SEC-5 / HIGH-4` *(code resolved; `HIGH4-R3` live dangling-symlink VM check pending)*.
- **Automated Gaps Closed (VM companion probes pending):** `M2-SEC-6` (`C1`–`C4` passing).
- **Deferred with Documented Rationale:** `M2.1-R1` (**Deferred to Phase 7 M6**), `M2-SEC-5 / HIGH-5` (**Deferred; audited**, track in Phase 7 M7 license/CVE pass or optional pre-RC decoupling).
- **Open Mandatory Release Gate (`NOT RUN`):** **`M2-SEC-3`** (same-user UAC `OQ-4.4` + cross-user OTS UAC).

**Zero Critical, zero High, and zero unaddressed code-level Medium vulnerabilities** remain in the audited Phase 6 IPC, lifecycle, and `hosts` backup/rollback code.

---

## 3. Test Coverage & Results

Verified on `main` @ `6a34f37`:

| Verification Step | Result | Exact Details |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | 0 diffs |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | 0 warnings (13.52s) |
| `cargo test --workspace` (`task-1521`) | **PASS** | **199 passed, 0 failed, 1 ignored** (`gated_real_windows_hosts_uac_smoke_test` / `OQ-4.4`) |
| `cargo build --release -p localdev-helper` | **PASS** | `2,113,536` bytes (`2.02 MiB`), 10.23s |
| `cargo build --release -p localdev-studio` | **PASS** | `24,591,872` bytes (`23.45 MiB`), 2m 16s |
| Real Windows `hosts` integrity | **PASS** | `C:\WINDOWS\System32\drivers\etc\hosts` — `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (unchanged) |

- **Per-target test breakdown:** `apache_manager` 9, `vhost` 5, `composer_manager` 15, `localdev-core` 27, `localdev-domains` (unit 2, `apply_m3` 2, `domains_m1` 7, `high4_backup` 5, `m4_client` 2, `pipe_security` 10), `localdev-helper` 3, `localdev-laravel` (`m2` 6, `m3` 5), `localdev-mysql` (unit 2, `mysql_manager` 9), `localdev-php` (`ca_bundle` 3, `php_manager` 6), `localdev-process` (unit 9, `real_process` 13, `recovery` 2), `localdev-runtime` (unit 3, `runtime_import` 10), `localdev-studio` (unit 20, `cross_service` 3, `domains_integration` 3 passed / 1 ignored, `projects_e2e` 1, `projects_integration` 3), `localdev-win` 14.
- **Transient test observation (reported honestly):** In the preceding `task-1517` run, untouched `real_composer_detection_install_switching_and_execution` hit a transient `Timeout(25000)` under parallel test load (previously noted during M2); it passed cleanly in `task-1521` (17.22s).
- **Environment-limited test (reported honestly):** `dangling_symlink_rejected_when_os_permits_creation` (`high4_backup.rs`) hits `ERROR_PRIVILEGE_NOT_HELD (1314)` on this non-Admin/non-Developer-Mode host and did not execute its live symlink branch.
- **Frontend checks:** Not re-run in this pass because zero frontend or shared IPC contract files were modified since M2.1 (`9289e2e`: `typecheck` PASS, `18/18` Vitest PASS, `npm run build` PASS).

---

## 4. Windows-Specific Verification Status

- **Verified on dev host:** Named Pipe `FILE_FLAG_FIRST_PIPE_INSTANCE`, binary protected DACL + `SE_DACL_PROTECTED`, kernel `AccessCheck` denial, SMB loopback `ERROR_ACCESS_DENIED (5)` (`\\127.0.0.1` & `\\<COMPUTERNAME>`), real NTFS junctions (`mklink /J`), real NTFS hardlinks, `GetSystemDirectoryW` resolution, exclusive-lock `.tmp` cleanup, open-handle `FILE_ATTRIBUTE_READONLY`, `FILE_ATTRIBUTE_NORMAL` attributes, Job Object supervision, MySQL no-force-kill safety, Windows Credential Manager, and real Apache/PHP/Composer/MySQL integration tests.
- **NOT yet verified on clean Windows VMs (`NOT RUN`):**
  1. `M2-SEC-3` Gate 1: same-user split-token UAC (`OQ-4.4`).
  2. `M2-SEC-3` Gate 2: cross-user OTS UAC (`UserA` → `AdminB`).
  3. `HIGH4-R3`: live dangling file-symlink test (Developer Mode / Admin VM).
  4. `M2-SEC-6` C1 live two-account `CreateFileW` denial (`UserC`).
  5. `M2-SEC-6` C2 true cross-host SMB rejection (second VM).
  6. Clean Win10 22H2 / Win11 14-scenario packaging & bare-OS tests (Phase 7 M8).

---

## 5. Outstanding Release Gates

1. **`M2-SEC-3` Gate 1 (`OQ-4.4`)** — mandatory before public v1.0 distribution (**`NOT RUN`**).
2. **`M2-SEC-3` Gate 2 (Cross-user OTS UAC)** — mandatory before public v1.0 distribution (**`NOT RUN`**).
3. **Phase 7 M6 Authenticode code signing** + handle-bound publisher verification for both `localdev-studio.exe` and `localdev-helper.exe` (closes `M2.1-R1`).
4. **Phase 7 M2 helper bundling** + **OD-7.4 `+crt-static`** (eliminates dynamic `VCRUNTIME140.dll` import verified by `dumpbin`).
5. **Phase 7 M7 license & CVE audit** (`cargo-deny`, `cargo-audit`, `THIRD-PARTY-LICENSES.txt`, `SHA256SUMS.txt`).
6. **Phase 7 M8 14-scenario clean-VM test matrix** (incl. `HIGH4-R3`, live `C1`/`C2` probes, Unicode/space paths, upgrade/uninstall preservation, gated live Packagist `create-project laravel/laravel` if approved).

---

## 6. Known Technical Debt

- **`HIGH-5`:** `localdev-helper.exe` transitively pulls `rusqlite v0.32.1` (`SQLite format 3` literal ×1, `sqlite3` ×10), `tracing-subscriber v0.3.24`, and `tracing-appender v0.2.6` via `localdev-core` (zero runtime calls).
- **`VCRUNTIME140.dll`:** `localdev-helper.exe` dynamically imports `VCRUNTIME140.dll` (addressed by Phase 7 `OD-7.4`).
- **Binary metadata / polish from Phase 6 assessment:** `localdev-helper.exe` and `localdev-studio.exe` are currently `NotSigned`; `tauri.conf.json` bundle ID is still `com.localdevstudio.app` (Phase 7 `OD-7.1`).
- **Test polish:** `high4_followup_tests` informational gaps noted in [PHASE-6-HIGH-4-FOLLOWUP-REVIEW.md](file:///d:/local-dev/PHASE-6-HIGH-4-FOLLOWUP-REVIEW.md); `real_composer_detection_install_switching_and_execution` 25s timeout margin under heavy parallel CPU/AV load.
- **Unverified broader Phase 6 assessment items:** Before public v1.0, confirm Phase 6 original items not part of the M0–M2.1 security-hardening stream (e.g., `cargo-audit`/`cargo-deny`, clean-VM failure-injection) are tracked in Phase 7 M7/M8 checklists.

---

## 7. Risk Acceptance Decisions

| Risk | Decision | Rationale | Re-Evaluation Trigger |
| :--- | :--- | :--- | :--- |
| **`M2.1-R1`** (ancestor reparse walk + exe path TOCTOU) | **Deferred to Phase 7 M6** (residual risk accepted for pre-signing Phase 7 work) | Same-user attackers under `currentUser` NSIS already control unelevated Studio; cross-user blocked by profile ACLs; full fix pairs ancestor walk with handle-bound Authenticode in Phase 7 M6. | Phase 7 M6 signing implementation |
| **`HIGH-5`** (transitive `rusqlite`/`tracing` in helper) | **Deferred (non-blocking)** | Zero runtime DB/logging/network calls; decoupling alters `CoreError` / workspace crates beyond Phase 6 closure scope. | Phase 7 M7 license/CVE audit |
| **`MoveFileExW` path-based replace caveat** | **Accepted residual OS risk** | Replacing existing files in `%WINDIR%\System32\drivers\etc\` already requires Admin/SYSTEM; no simpler safe FD-relative Win32 replace API exists; pre-replace re-validation minimizes window. | Only if helper scope ever leaves `System32\drivers\etc\` |
| **`M2-SEC-3`** (live UAC tests) | **NOT accepted for release** | Hard public-release blocker; requires clean Windows VM execution. | Before v1.0 public release |

---

## 8. Is Phase 6 Ready for Formal Closure?

**Engineering / Code-Level Closure:** **YES — conditional on preserving live VM gates explicitly.** All authorized Phase 6 security, lifecycle, Named Pipe IPC, `HIGH-4` remediation (two-stage reviewed), and `M2-SEC-6` automated regression-testing tasks are complete and verified (`199 passed, 0 failed, 1 ignored`, 0 Clippy warnings).

**Full Public-Release Verification Closure:** **NO** — do **not** claim full Phase 6 UAC verification is complete while **`M2-SEC-3`** (same-user `OQ-4.4` and cross-user OTS UAC), **`HIGH4-R3`**, and the live two-account/cross-host `M2-SEC-6` probes remain **`NOT RUN`**.

---

## 9. Can Phase 7 Implementation Safely Begin?

**YES — technical readiness evidence supports beginning Phase 7 implementation** (M0/M1/M2/M3/M4/M5 packaging, release profile, bundle ID, `+crt-static`, `localdev-helper.exe` bundling, NSIS hooks, `.localdev-root.json`, first-launch onboarding, CI/CD) **as soon as you explicitly authorize it**, because:
- Zero Critical, High, or blocking code-level Medium security defects remain in the Phase 6 IPC/lifecycle/`hosts` boundary.
- Packaging/installer development does **not** weaken or bypass `M2-SEC-3`; instead, building the signed installer enables executing `M2-SEC-3` and the 14-scenario VM matrix against the **real installed layout** (Phase 7 M8).

---

## 10. Explicit Prerequisites Remaining Before Public v1.0 Distribution

1. Approve Phase 7 open decisions (`OD-7.1`–`OD-7.6`: bundle ID, signing provider, WebView2 mode, helper `+crt-static`, manual updater, version tag).
2. Complete Phase 7 M1–M7 (release profile, bundle `localdev-helper.exe` + `+crt-static`, NSIS safe-uninstall & data-preservation hooks, `.localdev-root.json` & onboarding, Authenticode signing + handle-bound publisher verification closing `M2.1-R1`, CI/CD, `cargo-deny`/`cargo-audit`, `THIRD-PARTY-LICENSES.txt`, `SHA256SUMS.txt`).
3. Execute and archive SHA-256 evidence for **`M2-SEC-3` Gate 1 (`OQ-4.4`)** and **Gate 2 (cross-user OTS UAC)** on clean Win10 22H2 and Win11 VMs.
4. Execute companion VM checks: **`HIGH4-R3`** (dangling file symlink), **`M2-SEC-6` C1** (live two-account `CreateFileW` denial), **`M2-SEC-6` C2** (cross-host SMB rejection), plus all 14 Phase 7 M8 clean-VM scenarios.
5. Decide whether to decouple **`HIGH-5`** (`rusqlite`/`tracing` from `localdev-helper.exe`) prior to final v1.0 signing.
6. Separately approve and execute (or document deferral of) live Packagist `composer create-project laravel/laravel`.
