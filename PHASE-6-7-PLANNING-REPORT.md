# LocalDev Studio — Combined Phase 6 & Phase 7 Planning Report

**Date:** 2026-12-29  
**Branch:** `main`  
**Verified Baseline:** Phase 5 M0–M6 complete (`125b3c8`), Phase 6 assessment complete (`e095cdd`, `be1b285`), Phase 7 assessment complete (`d2894ca`).  
**Mode:** Planning & Assessment Only — **zero application source-code changes, zero Phase 6/7 implementation started, zero system changes.**

---

## 1. Execution & Document Inventory

All queued assessment deliverables have been verified against the live repository and committed separately on `main`:

| Phase | Deliverable | Commit | Focus |
| :--- | :--- | :--- | :--- |
| **Phase 5 M6** | [PHASE-5-VERIFICATION.md](./PHASE-5-VERIFICATION.md), [ROADMAP.md](./ROADMAP.md), [projects_e2e.rs](./src-tauri/tests/projects_e2e.rs) | `48e9a28`, `125b3c8` | Full regression (`161` Rust passed / `1` ignored `OQ-4.4`, `18/18` Vitest, `0` Clippy warnings), release builds, canary scan |
| **Phase 6** | [PHASE-6-ROADMAP-ASSESSMENT.md](./PHASE-6-ROADMAP-ASSESSMENT.md) | `e095cdd` | Evidence-based production readiness audit (`2` Critical, `23` High, full M0–M7 roadmap, AC-1–AC-10) |
| **Phase 6** | [PHASE-6-PRODUCTION-READINESS-MATRIX.md](./PHASE-6-PRODUCTION-READINESS-MATRIX.md) | `be1b285` | Concise 28-row capability/status/evidence/gap/priority matrix |
| **Phase 7** | [PHASE-7-ROADMAP-ASSESSMENT.md](./PHASE-7-ROADMAP-ASSESSMENT.md), [PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md](./PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md), [PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md](./PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md), [PHASE-7-VERIFICATION.md](./PHASE-7-VERIFICATION.md) | `d2894ca` | NSIS `currentUser` packaging, 3-root directory strategy, runtime licensing, VC++/WebView2, helper CRT/bundling, signing, CI/CD, 14-scenario clean-VM test plan, M0–M9 roadmap |

---

## 2. Executive Synthesis: Can LocalDev Studio Ship Today?

**No.** Automated development foundations are solid, but source-level inspection revealed blockers in **both** production readiness (Phase 6) and packaging (Phase 7):

### Phase 6 Critical Blockers
1. **CRIT-1 (`localdev-helper/src/main.rs:46-94`):** Elevated helper accepts arbitrary absolute `--request <path>` and writes `<req_path>.resp` via plain `fs::write` without reparse-point or `CREATE_NEW` protection.
2. **CRIT-2 (`localdev-mysql/src/admin.rs:214-216` + `localdev-laravel/src/provision.rs:31-39`):** Unescaped `_` in ``GRANT ... ON `{clean_db}`.*`` acts as a single-character MySQL wildcard, and auto-suggested Laravel DB names (`laravel_{base}`) always contain `_`.

### Phase 6 Top High-Severity Themes (23 Total)
- **Win32 UB & boundary safety:** Unaligned `Vec<u8>` cast (`ports.rs`), unchecked nullable blob pointer (`credentials.rs`), dangling-symlink bypass (`paths.rs`), TOCTOU on `hosts`/`SecureTempFile`/runtime/Composer/CA imports, `settings_update` accepting arbitrary `data_root`, unvalidated `project_id` in `.env` backup path.
- **Process lifecycle & locking:** Timed-out MySQL (`allow_force_kill_on_timeout == false`) left unmonitored & marked `Failed` allowing duplicate `start()`, ignored force-kill failures, missing `stack_op_lock`/`project_lock`/hosts locks, active probes inside `stack_get_status`, multi-instance quit gap, missing PID persistence on individual service starts.
- **Apache, secrets, backups & UI:** Case-sensitive `/.ENV`, missing `.user.ini`, trailing-`.`/space/`::$DATA`, `AllowOverride All`, `FollowSymLinks`, incomplete `FcgidWrapper`; JSON-escaped/tab/case/`-p`/URL-userinfo redaction bypasses; `COMPOSER_HOME/config.json` collision; disabled MySQL TLS validation; `backup_to` deleting prior backup before `VACUUM INTO`; `mysql_instances` omitting `exe_path`/`config_path`; plaintext/unbounded MySQL backups & non-staged restore; multiline `.env` corruption/leakage; broken `Preview APP_KEY` / `pendingEdits = []` UI flow.
- **Doc drift caught:** `cargo tree -p localdev-helper` proves `localdev-helper.exe` **does** transitively link bundled `rusqlite`/`libsqlite3-sys` and `tracing-*` (contradicting its header and prior docs).

### Phase 7 Packaging Blockers
1. **`localdev-helper.exe` is NOT bundled** in `src-tauri/tauri.conf.json` (no `externalBin`/`resources` entry).
2. **`localdev-helper.exe` dynamically imports `VCRUNTIME140.dll`** (confirmed via `dumpbin /DEPENDENTS`) — breaks on bare Windows without VC++ Redistributable unless statically linked (`+crt-static`).
3. **Both release binaries are `NotSigned`** (`localdev-studio.exe` `22.95 MiB`, `localdev-helper.exe` `1.98 MiB`).
4. **No NSIS hooks (`src-tauri/windows/`), no `.github/` CI/CD, no `[profile.release]`, no `.localdev-root.json` / first-launch wizard, and bundle ID still `com.localdevstudio.app`.**

---

## 3. Cross-Phase Dependency Graph

```mermaid
flowchart TD
    P6M0["Phase 6 M0\nCritical Security & UB\n(CRIT-1, CRIT-2, HIGH-1..3,16,18)"]
    P6M1["Phase 6 M1\nProcess Lifecycle, Locks\n& Crash Recovery"]
    P6M2["Phase 6 M2\nApache, Redaction, TOCTOU,\nHelper Split, Composer, TLS"]
    P6M3["Phase 6 M3\nData Integrity, Backups\n& Rescan Data Root"]
    P6M4["Phase 6 M4\nFrontend Fixes, Terminal Shim,\nIndexes & Task Streaming"]
    P6M5["Phase 6 M5\nLogging, Startup Error Dialog\n& Diagnostic Bundle"]
    P6M6["Phase 6 M6\nFailure-Injection & Real-Win\nTest Closure"]
    P6M7["Phase 6 M7\nProduction Readiness Gate\n& License Audit"]

    P7M0["Phase 7 M0\nPackaging Decisions\n(OD-7.1..7.6)"]
    P7M1["Phase 7 M1\nRelease Profile, Bundle ID\n& Helper +crt-static"]
    P7M2["Phase 7 M2\nNSIS Installer, Hooks\n& Helper Bundling"]
    P7M3["Phase 7 M3\nRuntime Provisioning\n& Signature Polish"]
    P7M4["Phase 7 M4\nFirst-Launch, .localdev-root.json\n& Upgrade Recovery"]
    P7M5["Phase 7 M5\nSafe Uninstall & Hosts\nReminder UX"]
    P7M6["Phase 7 M6\nAuthenticode Signing &\nHelper Signature Check"]
    P7M7["Phase 7 M7\nCI/CD Workflows &\nRelease Artifacts"]
    P7M8["Phase 7 M8\n14-Scenario Clean-VM\nTest Matrix"]
    P7M9["Phase 7 M9\nPublic Beta / v1.0\nRelease Sign-Off"]

    P6M0 --> P6M1 & P6M2 & P6M3
    P6M1 --> P6M3 & P6M4
    P6M2 --> P6M4 & P6M5
    P6M3 --> P6M4
    P6M4 & P6M5 --> P6M6 --> P6M7

    P6M7 --> P7M0 --> P7M1 --> P7M2
    P6M2 & P6M3 --> P7M3
    P7M1 & P6M3 --> P7M4
    P7M2 & P7M4 --> P7M5
    P7M1 & P7M2 --> P7M6 --> P7M7
    P7M3 & P7M5 & P7M7 --> P7M8 --> P7M9
```

**Key hard cross-phase couplings:**
- Phase 7 M2 (**helper bundling**) depends on Phase 6 M0 (`CRIT-1`) & Phase 6 M2 (removing `rusqlite`/`tracing` from `localdev-helper.exe`).
- Phase 7 M4 (**`.localdev-root.json` & *"Locate Existing Data Root"***) depends on Phase 6 M3 (**Rescan Data Root**) and Phase 6 M0 (`HIGH-18` `data_root` validation).
- Phase 7 M5 (**safe uninstall**) depends on Phase 6 M1 (`HIGH-6` / `HIGH-21` safe MySQL stop & multi-instance check).
- Phase 7 M8 (**clean-VM matrix**) depends on resolving Phase 6 M0–M6 and explicitly approving `OQ-4.4` + live Packagist `create-project laravel/laravel`.
- **Single-pass opportunity:** Phase 6 M7 and Phase 7 M1/M7 share `com.localdevstudio.desktop`, `THIRD-PARTY-LICENSES.md` sync, and `cargo-deny`/`cargo-audit` execution — run them once when approved rather than duplicating work.

---

## 4. Recommended Implementation Sequence

1. **Immediate (Highest Risk Reduction):** **Phase 6 M0** — fix `CRIT-1`, `CRIT-2`, `HIGH-1`, `HIGH-2`, `HIGH-3`, `HIGH-16`, `HIGH-18`.
2. **Core Reliability:** **Phase 6 M1** → **Phase 6 M2** → **Phase 6 M3**.
3. **UX, Performance & Diagnostics:** **Phase 6 M4** → **Phase 6 M5**.
4. **Hardening Verification:** **Phase 6 M6** → **Phase 6 M7** (plus approved `cargo-audit`/`cargo-deny`).
5. **Windows Packaging:** **Phase 7 M0** → **M1** → **M2** → **M3** → **M4** → **M5**.
6. **Signing & Release Automation:** **Phase 7 M6** → **M7**.
7. **Release QA & Gate:** **Phase 7 M8** (all 14 clean-VM scenarios + approved `OQ-4.4` + live Packagist) → **Phase 7 M9**.

*(Do NOT skip Phase 6 to rush a Phase 7 installer — shipping an installer before fixing `CRIT-1`/`CRIT-2`/helper bundling would package known critical defects.)*

---

## 5. Consolidated Decisions Requiring Your Approval

| ID | Decision | Recommendation | Needed Before |
| :--- | :--- | :--- | :--- |
| **AP-1** | Approve starting **Phase 6 M0** (critical security & UB fixes) | **Yes — start first** | Phase 6 M0 |
| **AP-2** | Approve installing/running **`cargo-audit`** and **`cargo-deny`** (local supply-chain/license audit) | **Yes** | Phase 6 M7 / Phase 7 M7 |
| **AP-3** | Approve gated **`OQ-4.4`** real Windows `hosts`/UAC smoke test | Separate explicit approval on clean/testable machine | Phase 6 M6 / Phase 7 M8 |
| **AP-4** | Approve gated **live Packagist `composer create-project laravel/laravel`** E2E test | Separate explicit approval (requires PHP NTS runtime) | Phase 6 M6 / Phase 7 M8 |
| **OD-7.1** | Rename bundle ID `com.localdevstudio.app` → `com.localdevstudio.desktop` | **Yes** (before first public installer) | Phase 7 M1 |
| **OD-7.2** | Choose Authenticode signing provider (Azure Trusted Signing vs OV/EV cloud-HSM cert) | Evaluate Azure Trusted Signing if eligible; otherwise cloud HSM OV/EV | Phase 7 M6 |
| **OD-7.3** | Choose WebView2 NSIS mode (`downloadBootstrapper` vs `embedBootstrapper`/`offlineInstaller`) | `downloadBootstrapper` (small installer) + clear offline note, or `embedBootstrapper` | Phase 7 M2 |
| **OD-7.4** | Link `localdev-helper.exe` with static CRT (`+crt-static`) | **Yes** (eliminates `VCRUNTIME140.dll` on bare Windows) | Phase 7 M1 |
| **OD-7.5** | Confirm manual-only update check for v1.0 (defer `tauri-plugin-updater` to v1.1+) | **Yes** | Phase 7 M0 |
| **OD-7.6** | First public tag version (`0.1.0-beta.1` vs `1.0.0`) | **`0.1.0-beta.1`** until clean-VM matrix + signing complete | Phase 7 M9 |
| **OD-7.7** | Confirm how to handle `localdev-helper` decoupling from `rusqlite`/`tracing` | Feature-gate `localdev-core` or extract tiny zero-SQLite types crate | Phase 6 M2 |
| **OD-7.8** | Confirm clean Windows 10 22H2 + Windows 11 test VM availability | Needed to claim broad Windows compatibility | Phase 6 M6 / Phase 7 M8 |

---

## 6. Safety & Integrity Confirmation

- **Zero application source code modified** across Phase 6 and Phase 7 assessments.
- **Zero installers built, signed, or published; zero runtime downloads; zero `cargo`/`npm` installs.**
- **Zero UAC, `PATH`, certificate store, Laragon, XAMPP, project, or database modifications.**
- **Real Windows `hosts`:** `C:\WINDOWS\System32\drivers\etc\hosts`, **880 bytes**, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (**completely untouched**).

**STOP:** Both Phase 6 and Phase 7 assessments are complete and committed. Waiting for your review and explicit approval before starting **Phase 6 M0**.
