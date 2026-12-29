# LocalDev Studio — Phase 7 M0: Packaging Baseline & Decisions

**Document Status:** M0 Deliverable — Baseline Verification & Open Decision Record (Zero Source, Config, Installer, Signing, or CI/CD Changes Made)  
**Date:** 2026-12-29  
**Repository Baseline:** Branch `main`, HEAD `921edd50374c04c02b10ccca0e88f7286a488d22` (`921edd5`, clean working tree)  
**Approved Roadmap Source:** [PHASE-7-ROADMAP-ASSESSMENT.md](./PHASE-7-ROADMAP-ASSESSMENT.md) §12 (M0), §13 (`OD-7.1`–`OD-7.6`)  
**Companion Phase 7 Docs:** [PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md](./PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md) · [PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md](./PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md) · [PHASE-7-VERIFICATION.md](./PHASE-7-VERIFICATION.md)  
**Companion Phase 6 Docs:** [PHASE-6-7-PLANNING-REPORT.md](./PHASE-6-7-PLANNING-REPORT.md) · [PHASE-6-FINAL-SECURITY-STATUS.md](./PHASE-6-FINAL-SECURITY-STATUS.md) · [PHASE-6-PHASE-7-READINESS-AND-CLOSURE-ASSESSMENT.md](./PHASE-6-PHASE-7-READINESS-AND-CLOSURE-ASSESSMENT.md) · [PHASE-6-ROADMAP-ASSESSMENT.md](./PHASE-6-ROADMAP-ASSESSMENT.md)

---

## 1. Exact M0 Scope (From Approved Phase 7 Roadmap)

From [PHASE-7-ROADMAP-ASSESSMENT.md](./PHASE-7-ROADMAP-ASSESSMENT.md) §12:

| Milestone | Objective | Key Gaps / Files | Complexity | Dependencies |
| :--- | :--- | :--- | :---: | :--- |
| **M0 — Packaging Baseline & Decisions** | Lock installer, bundle ID, CRT/helper, licensing, updater decisions & clear Phase 6 blockers | Open decisions `OD-7.1`..`OD-7.6`; verify Phase 6 M0–M7 green | **S** | Phase 6 complete |

**Execution Boundary:** M0 is strictly a **baseline verification, gate reconciliation, and decision-lock milestone**. No M1–M9 implementation work (such as editing `tauri.conf.json`, `Cargo.toml`, `.cargo/config.toml`, `build.rs`, removing `README.MD.txt`, adding `src-tauri/windows/hooks.nsh`, creating `.github/`, signing, or modifying application source code) is executed in M0.

---

## 2. Verified Live Packaging & Toolchain Baseline (`main` @ `921edd5`)

The original Phase 7 assessment documents were written against `be1b285` (prior to Phase 6 implementation). Below is the **directly re-verified** baseline at HEAD `921edd5`:

| Item | Verified State at `921edd5` | Delta vs `be1b285` | Evidence |
| :--- | :--- | :--- | :--- |
| **Git Root / Branch / HEAD** | `D:/local-dev`, `main`, `921edd50374c04c02b10ccca0e88f7286a488d22` | Phase 6 commits `f594fa1..921edd5` present | `git rev-parse`, `git status` (clean) |
| **Toolchain** | `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1`, `node v24.21.0`, `npm 11.19.0`, MSVC `14.52.37032.0` (`dumpbin`) | Verified live | CLI output |
| **Tauri Config** | `productName: "LocalDev Studio"`, `version: "0.1.0"`, `identifier: "com.localdevstudio.app"`, `targets: ["nsis"]`, `installMode: "currentUser"` | Unchanged | [tauri.conf.json](./src-tauri/tauri.conf.json) |
| **Capabilities ACL** | Minimal: `core:default`, `dialog:allow-open` (`main` window only) | Unchanged | [default.json](./src-tauri/capabilities/default.json) |
| **Helper Bundling** | **Missing.** No `externalBin` or `resources` entry in `tauri.conf.json`; `resolve_helper_executable()` expects `localdev-helper.exe` beside `current_exe()` | Unchanged | [tauri.conf.json](./src-tauri/tauri.conf.json), [elevation.rs](./crates/localdev-domains/src/elevation.rs#L42-L58) |
| **NSIS Hooks / Branding** | **Missing.** `src-tauri/windows/` does not exist | Unchanged | `Test-Path src-tauri\windows` (`False`) |
| **CI/CD** | **Missing.** `.github/` does not exist | Unchanged | `Test-Path .github` (`False`) |
| **Cargo Release Profile** | **Missing.** No `[profile.release]` in root `Cargo.toml`; no `.cargo/config.toml` | Unchanged | [Cargo.toml](./Cargo.toml), `Test-Path .cargo\config.toml` (`False`) |
| **`build.rs`** | Default `tauri_build::build()` only (no custom helper manifest/version resource) | Unchanged | [build.rs](./src-tauri/build.rs) |
| **Icons** | `32x32.png` (845 B), `128x128.png` (2,734 B), `128x128@2x.png` (5,258 B), `icon.ico` (7,791 B), `icon.png` (11,916 B) | Unchanged | `src-tauri/icons/` |
| **Frontend Prod Config** | `target: "es2022"`, `minify: "esbuild"`, `sourcemap: false` | Unchanged | [vite.config.ts](./vite.config.ts) |
| **Auto-Updater** | **Not configured.** No `tauri-plugin-updater` in `src-tauri/Cargo.toml` or `tauri.conf.json` | Unchanged | [src-tauri/Cargo.toml](./src-tauri/Cargo.toml) |
| **Release Binary: `localdev-studio.exe`** | `24,591,872` bytes (`23.45 MiB`), **`NotSigned`**, has `.rsrc` section (`3000`) | +522,752 B vs `be1b285` (`24,069,120` B) | `Get-Item`, `Get-AuthenticodeSignature`, `dumpbin` |
| **Release Binary: `localdev-helper.exe`** | `2,113,536` bytes (`2.02 MiB`), **`NotSigned`**, **no `.rsrc` section** | +38,912 B vs `be1b285` (`2,074,624` B) | `Get-Item`, `Get-AuthenticodeSignature`, `dumpbin` |
| **PE DLL Imports (`localdev-studio.exe`)** | OS DLLs + UCRT (`api-ms-win-crt-*`); **no** `VCRUNTIME140.dll` | Unchanged | `dumpbin.exe /DEPENDENTS` |
| **PE DLL Imports (`localdev-helper.exe`)** | OS DLLs + UCRT + **`VCRUNTIME140.dll`** | Unchanged | `dumpbin.exe /DEPENDENTS` |
| **Helper Transitive Tree (`HIGH-5`)** | `localdev-helper` → `{localdev-domains, localdev-win}` → `localdev-core` → `rusqlite v0.32.1`, `tracing-subscriber v0.3.24`, `tracing-appender v0.2.6` | Confirmed still present | `cargo tree -p localdev-helper -i rusqlite` / `tracing` |
| **Local Release Tooling** | `signtool.exe`: **present off `PATH`** (`C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\signtool.exe`); `cargo-audit`, `cargo-deny`, `cargo-about`, `makensis`: **NOT FOUND** on `PATH` / standard NSIS paths | Newly clarified | `Get-Command`, `Get-ChildItem` |
| **Stray Root File** | `README.MD.txt` exists (0 bytes, empty) alongside `README.md` | Confirmed empty (0 B) | `read_file` |
| **Doc Drift (Still Present)** | `README.md` still says "Current Phase: Phase 1"; `THIRD-PARTY-LICENSES.md` still marks `cacert.pem` as "planned Phase 3" and lists `reqwest` as direct | Unchanged (tracked for M1/M7) | [README.md](./README.md), [THIRD-PARTY-LICENSES.md](./THIRD-PARTY-LICENSES.md) |
| **Real Windows `hosts`** | `C:\WINDOWS\System32\drivers\etc\hosts`: `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` | **Untouched** | `Get-FileHash` |

---

## 3. Phase 6 Dependency & Security Gate Reconciliation

> **Key M0 Finding:** M0 requires verifying *"Phase 6 M0–M7 green"* ([PHASE-7-ROADMAP-ASSESSMENT.md](./PHASE-7-ROADMAP-ASSESSMENT.md) §12) and clearing *"Phase 6 Critical/High defects"* ([PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md](./PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md) row #4). Direct inspection at `921edd5` shows **two distinct facts** that must not be conflated:
> 1. The **Phase 6 security-hardening / Named Pipe IPC / lifecycle / `HIGH-4` stream** is complete at the engineering level (`199 passed, 0 failed, 1 ignored`), with documented release gates preserved below.
> 2. **Ten original `HIGH`-severity defects** from [PHASE-6-ROADMAP-ASSESSMENT.md](./PHASE-6-ROADMAP-ASSESSMENT.md) (outside the IPC/lifecycle/`HIGH-4` stream) **were NOT remediated** and remain verified open in the live codebase at `921edd5` (tracked as decision **`OD-7.9`** below).

### 3.1 Phase 6 Security Carry-Forwards (Preserved Accurately)

| ID | Status at `921edd5` | Release-Gate Impact |
| :--- | :--- | :--- |
| **`M2-SEC-3`** | **NOT RUN** (`OQ-4.4` same-user UAC & cross-user Over-the-Shoulder UAC). Harness exists (`#[ignore]` in [domains_integration.rs](./src-tauri/tests/domains_integration.rs)). | **Hard blocker for public v1.0 distribution.** Do not run without separate explicit authorization. |
| **`M2.1-R1`** | **Deferred to Phase 7 M6** (immediate parent + candidate validated pre-`canonicalize()`; ancestor walk & handle-bound Authenticode verification not yet implemented). | Not resolved until Phase 7 M6 implements and independently verifies both. |
| **`HIGH-5`** | **Deferred technical debt** (`cargo tree` confirmed `rusqlite v0.32.1`, `tracing-subscriber v0.3.24`, `tracing-appender v0.2.6` still transitively linked in `localdev-helper.exe`). Zero runtime calls. | Tracked for Phase 7 M7 (`cargo-deny`/`cargo-audit` + optional decoupling via **`OD-7.7`**). |
| **`HIGH-4`** | **Code remediation passed independent Stage 1 & Stage 2 reviews** (`e158dba`, `bf16945`, `3e40dce`, `40c3630`). Existing regression tests preserved and passing. | Live dangling-symlink VM check (`HIGH4-R3`) remains an environment-dependent item (`ERROR_PRIVILEGE_NOT_HELD (1314)` on non-Admin/non-Developer-Mode host). |
| **`M2-SEC-6`** | Automated `C1`–`C4` tests passing (`6a34f37`). | Live 2-account `UserC` `CreateFileW` (`C1`) and cross-host SMB (`C2`) VM probes remain pending. |

### 3.2 Completed Phase 6 Engineering Items (Verified via Git History)

- **`CRIT-1`** (`9bf7c91`, `cbfef3c`, replaced in `b55526e` by Option B Named Pipe IPC)
- **`CRIT-2`** (`3edd2b2` — MySQL `_` wildcard escape in `GRANT` + protected account guard)
- **`HIGH-1`**, **`HIGH-2`** (`74b09f3` — `ports.rs` alignment UB, `credentials.rs` null/size guards)
- **`HIGH-3`**, **`HIGH-16`**, **`HIGH-18`** (`3edd2b2` — dangling-junction `ensure_within`, `validate_project_id`, `AppSettings::validate()` `data_root` hardening)
- **`HIGH-6`**, **`HIGH-7`**, **`HIGH-19`**, **`HIGH-20`**, **`HIGH-21`**, **`HIGH-22`** (`f4c48da`, `39cf7da`, `2daf5bb`, `3405cbd`, `2aa6eb0`, `52f39fd`, `76f59bc`, `bf994b3`, `9bb250d`)
- **`M2` / `M2.1`** (`a31f949`, `b55526e`, `0e3ab54`, `2743113`, `bc38349` — `M2-SEC-1`, `M2-SEC-2`, `M2-SEC-4`)

### 3.3 Original Phase 6 `HIGH` Defects Verified Still Open at `921edd5`

Direct spot-checks against the current source tree confirm the following items from [PHASE-6-ROADMAP-ASSESSMENT.md](./PHASE-6-ROADMAP-ASSESSMENT.md) remain open:

| ID | Verified Open Location at `921edd5` | Observed Fact |
| :--- | :--- | :--- |
| **`HIGH-8`** | [db.rs:544-560](./crates/localdev-core/src/db.rs#L544-L560) | `backup_to()` still calls `std::fs::remove_file(dest)` **before** `VACUUM INTO` (no temp file / integrity check / atomic swap). |
| **`HIGH-9`** | [db.rs:379-391](./crates/localdev-core/src/db.rs#L379-L391) | `MysqlInstanceDbRow` still omits `exe_path` and `config_path` despite `MIGRATION_V3` columns existing. |
| **`HIGH-10`** | [redaction.rs:35-89, 152-153](./crates/localdev-core/src/redaction.rs#L35-L89) | Case-sensitive `SENSITIVE_KEYS` & `"Bearer "`, no JSON-escaped `\"` handling, no URL-userinfo redaction, silently ignores poisoned `RwLock`. |
| **`HIGH-11`** | `localdev-runtime/src/registry.rs`, `localdev-composer/src/install.rs`, `localdev-php/src/ca_bundle.rs` | No `FILE_FLAG_OPEN_REPARSE_POINT` handle-bound verify→stage protection (verify-then-reopen TOCTOU remains). |
| **`HIGH-12`** | [fastcgi.rs:17, 326-327](./crates/localdev-apache/src/fastcgi.rs#L17), `vhost.rs:264-266, 320-321, 345`, `config.rs:249-251` | `DOTENV_FILES_PATTERN` is still `r"^\.env(\..*)?$"`, still `Options -Indexes +FollowSymLinks`, and `FcgidWrapper` maps `.php` and `.phtml` only. |
| **`HIGH-13`** | [config.rs:89](./crates/localdev-composer/src/config.rs#L89) | Still stores LocalDev's proprietary JSON schema at `config_composer_dir().join("config.json")`. |
| **`HIGH-14`** | [connection.rs:61-62](./crates/localdev-mysql/src/connection.rs#L61-L62) | Still sets `.with_danger_accept_invalid_certs(true)` and `.with_danger_skip_domain_validation(true)` unconditionally (authenticates before `verify_instance_identity`). |
| **`HIGH-15`** | [backup.rs:42, 288, 427](./crates/localdev-mysql/src/backup.rs#L42) | `pre_restore_database` remains `Option<&'a str>`; `let _ = out_file.sync_all();` ignores sync errors. |
| **`HIGH-17`** | [env_file.rs:30-45, 165-206](./crates/localdev-laravel/src/env_file.rs#L30-L45) | Splits on `\n` (no multiline quoted value handling) and omits `APP_PREVIOUS_KEYS`, `*_SECRET_KEY`, `*_PASS`/`*_PWD`, `*_DSN`, `DB_URL`. |
| **`HIGH-23`** | `src/features/projects/ProjectsContainer.tsx:271`, `ProjectEnvEditor.tsx:57` | `Preview APP_KEY` / `envPreview` / `pendingEdits` flow unchanged since Phase 5. |

*(Additional broader Phase 6 M4/M5/M7 items such as `project_open_terminal` Composer shim, `mysql_drop_database` typed confirmation, `localdev_studio_lib=debug` logging target, startup `.expect()` native error dialog, SQLite indexes, and `THIRD-PARTY-LICENSES.md` sync also remain documented in [PHASE-6-ROADMAP-ASSESSMENT.md](./PHASE-6-ROADMAP-ASSESSMENT.md) and are not claimed resolved here.)*

---

## 4. Established Packaging Architecture (Confirmed, Not Re-Decided)

The following items from [PHASE-7-ROADMAP-ASSESSMENT.md](./PHASE-7-ROADMAP-ASSESSMENT.md) and [PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md](./PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md) carry forward as the approved baseline:

- **Primary installer format:** **NSIS `currentUser` (`x64`) only** for v1.0 (no MSI, no portable ZIP).
- **Three-Root Windows Directory Strategy:**
  1. Root 1 (installer-owned): `%LOCALAPPDATA%\Programs\LocalDev Studio\` (`localdev-studio.exe`, `localdev-helper.exe`, `uninstall.exe`).
  2. Root 2 (app-owned, replaceable): `%LOCALAPPDATA%\LocalDevStudio\` (`metadata.sqlite`, backups, WebView2 cache).
  3. Root 3 (user-owned, sacred): `<DataRoot>` (default `C:\LocalDev\`; never deleted or silently replaced by upgrades/uninstalls).
- **Runtime distribution:** **Unbundled guided official download + local ZIP import** for PHP (NTS x64), Apache + `mod_fcgid`, MySQL 8.4 LTS (**GPLv2** — must not be bundled in MIT installer), Composer (MIT), and Mozilla CA bundle (`cacert.pem`). Zero runtime binaries committed or bundled.
- **Frontend production build:** Maintain `sourcemap: false`, `minify: "esbuild"`, `target: "es2022"`.

---

## 5. Open Decisions Requiring Your Approval

No decision below has been implemented or silently locked. Each requires explicit approval before its target milestone begins.

### `OD-7.1` — Rename Bundle Identifier (`com.localdevstudio.app` → `com.localdevstudio.desktop`)
- **Current state:** `src-tauri/tauri.conf.json:5` is `"com.localdevstudio.app"`.
- **Technical implications:** Tauri uses `identifier` for WebView2 cache paths, Windows registry/uninstall keys, single-instance coordination, and installer upgrade identity. Changing it *after* users install a public beta splits metadata/WebView2 directories and breaks seamless in-place upgrade detection.
- **Options:**
  1. Rename to `com.localdevstudio.desktop` now (in M1, before first public installer).
  2. Keep `com.localdevstudio.app` permanently.
- **Recommendation:** **Option 1 (`com.localdevstudio.desktop`).** Matches roadmap docs cleanly and avoids painful post-beta migration.
- **Blocks:** Phase 7 **M1** (and M2/M4).

### `OD-7.2` — Authenticode Code Signing Provider
- **Current state:** Both `localdev-studio.exe` and `localdev-helper.exe` are `NotSigned`. `signtool.exe` (`10.0.26100.0\x64`) is present on this workstation (off `PATH`).
- **Technical implications:** `localdev-helper.exe` triggers Windows UAC; unsigned builds display *"Unknown Publisher"* and trigger SmartScreen warnings. Hardware USB tokens break unattended CI signing. All three artifacts (`localdev-helper.exe` → `localdev-studio.exe` → NSIS installer) require signing with an **RFC 3161 timestamp**.
- **Options:**
  1. **Azure Trusted Signing** (cloud HSM, low monthly cost, OIDC-friendly CI, strong SmartScreen posture where region/identity eligible).
  2. **OV/EV cloud-HSM certificate** (DigiCert / Sectigo / SSL.com — broader region availability, higher annual cost).
  3. **Defer signing for internal unsigned alpha only** (strictly non-public; still blocks M6 and public v1.0).
- **Recommendation:** **Option 1 (Azure Trusted Signing)** if your account/jurisdiction is eligible; otherwise **Option 2 (cloud-HSM OV/EV)**.
- **Blocks:** Phase 7 **M6** (and M7 signed release workflow, public beta / v1.0).

### `OD-7.3` — WebView2 NSIS Bootstrapper Mode
- **Current state:** `src-tauri/tauri.conf.json` does not set `bundle.windows.webviewInstallMode`; `localdev-win::prerequisites::check_webview2()` already detects WebView2 at runtime.
- **Technical implications:** Windows 11 ships WebView2 preinstalled, whereas fresh Windows 10 22H2 snapshots may lack it. Installer size, offline behavior, and first-install UX differ materially across Tauri's modes.
- **Options:**
  1. `downloadBootstrapper` — tiny installer (~10–15 MB); downloads WebView2 online if missing (must document online requirement on Win10 without WebView2).
  2. `embedBootstrapper` — adds ~2 MB bootstrapper binary; still requires internet to download the actual Evergreen runtime if missing.
  3. `offlineInstaller` — large installer (+~130–180 MB); works fully offline on bare Win10 22H2.
- **Recommendation:** **Option 1 (`downloadBootstrapper`)** paired with honest documentation stating WebView2 download requires internet on Win10 systems lacking WebView2 (or Option 2 if you prefer no bootstrapper download step).
- **Blocks:** Phase 7 **M2** (and M8 Scenario 3).

### `OD-7.4` — Static CRT (`+crt-static`) for `localdev-helper.exe`
- **Current state:** Confirmed via `dumpbin /DEPENDENTS`: `localdev-helper.exe` dynamically imports **`VCRUNTIME140.dll`**; `localdev-studio.exe` does **not**.
- **Technical implications:** On a bare Windows 10/11 VM without Microsoft Visual C++ Redistributable (x64), `localdev-helper.exe` fails to launch at DLL load time before `main()` runs — even for `--version` or `hosts` cleanup. Static CRT slightly increases binary size (tens of KB) and keeps UCRT dynamic (built into Windows 10/11). *Note:* Setting `+crt-static` globally in `.cargo/config.toml` applies to all workspace targets — M1 should scope it carefully (e.g., per-package build configuration or verify `localdev-studio.exe` / `ring` / `libsqlite3-sys` compatibility cleanly).
- **Options:**
  1. Enable `+crt-static` for `localdev-helper.exe` (eliminating `VCRUNTIME140.dll` dependency).
  2. Keep dynamic CRT and block elevated `hosts` operations whenever `check_vc_redist_x64()` reports `Missing`.
- **Recommendation:** **Option 1 (`+crt-static` for `localdev-helper.exe`).** Guarantees the elevated helper launches cleanly on bare Windows VMs independently of VC++ Redistributable state.
- **Blocks:** Phase 7 **M1** (and M2/M8 Scenario 2).

### `OD-7.5` — Auto-Updater Policy for v1.0
- **Current state:** No `tauri-plugin-updater`, signing key, or update manifest endpoint exists.
- **Technical implications:** Enabling auto-updates before v1.0 stability introduces update-signing key custody, downgrade-attack surface, and risk of replacing binaries while MySQL is running.
- **Options:**
  1. **Manual read-only update check only** for v1.0 (link to official GitHub Releases + SHA-256 instructions; defer `tauri-plugin-updater` to v1.1+).
  2. Implement signed `tauri-plugin-updater` inside Phase 7 for v1.0.
- **Recommendation:** **Option 1 (defer `tauri-plugin-updater` to v1.1+).** Reduces risk and keeps v1.0 release engineering focused on safe install/upgrade/uninstall.
- **Blocks:** Phase 7 **M0** lock (impacts M4/M7 scope).

### `OD-7.6` — First Public Release Version Tag
- **Current state:** Workspace `Cargo.toml`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, and `package.json` are all at `0.1.0`.
- **Technical implications:** Calling the first public build `1.0.0` before clean-VM testing, signing, and `M2-SEC-3` live UAC verification pass would overstate maturity.
- **Options:**
  1. Ship initial public preview as **`0.1.0-beta.1`** (unsigned or signed beta), reserving **`1.0.0`** strictly for after M8 + `M2-SEC-3` + signing pass.
  2. Wait and ship **`1.0.0`** as the very first public release after all gates pass.
- **Recommendation:** **Option 1 (`0.1.0-beta.1` for initial public beta, `1.0.0` only after all gates pass).** Honest maturity signal and safe staged feedback before `1.0.0`.
- **Blocks:** Phase 7 **M9** (final tag/release notes; M1 version metadata keeps `0.1.0` until decided).

### `OD-7.7` — `HIGH-5` Elevated Helper Decoupling Strategy *(from Planning Report)*
- **Current state:** Confirmed via `cargo tree`: `localdev-helper` pulls `rusqlite v0.32.1`, `tracing-subscriber v0.3.24`, and `tracing-appender v0.2.6` via `localdev-core` (zero runtime calls).
- **Technical implications:** Decoupling shrinks the elevated binary's attack surface, CVE scan scope, and `THIRD-PARTY-LICENSES.txt` footprint, but touches workspace crate boundaries (`localdev-core` / `localdev-win` / `localdev-domains`).
- **Options:**
  1. Keep deferred in Phase 7 M1–M6, audit with `cargo-deny`/`cargo-audit` in M7, and revisit before `1.0.0` signing.
  2. Schedule a dedicated small crate extraction (e.g., `localdev-domain-types` or feature-gating `localdev-core` `db`/`logging`) before M6 signing.
- **Recommendation:** **Option 2 before final `1.0.0` signing** (or Option 1 for `0.1.0-beta.1` if prioritizing speed — zero runtime calls exist today).
- **Blocks:** Optional pre-RC / Phase 7 **M7** (does **not** block M1).

### `OD-7.8` — Clean Windows 10 22H2 & Windows 11 Test VM Availability *(from Planning Report)*
- **Current state:** Verified on a single developer workstation only; `M2-SEC-3` (`OQ-4.4` + OTS UAC), `HIGH4-R3` (dangling symlink), `M2-SEC-6` live 2-user/cross-host probes, and the 14-scenario M8 matrix have not been run on clean VMs.
- **Technical implications:** Without disposable Win10 22H2 + Win11 x64 VMs, none of the mandatory public-release gates (`M2-SEC-3`, `HIGH4-R3`, M8) can be closed honestly.
- **Options:**
  1. Provision local Hyper-V / VMware / VirtualBox snapshots (Win10 22H2 + Win11 x64, standard user + separate Admin user + Developer Mode snapshot).
  2. Use cloud Windows VMs for the QA/release pass.
- **Recommendation:** **Option 1** (local snapshots make rollback after `hosts`/UAC/installer interruption tests fast and repeatable).
- **Blocks:** Phase 7 **M8** and **`M2-SEC-3`** release closure.

### `OD-7.9` — Sequencing for Remaining Original Phase 6 `HIGH` Defects *(Newly Surfaced in M0)*
- **Current state:** Section 3.3 confirms **10 original Phase 6 `HIGH` findings** (`HIGH-8`–`HIGH-15`, `HIGH-17`, `HIGH-23`) remain open at `921edd5`.
- **Technical implications:** Packaging work (M1/M2: release profile, helper bundling, `+crt-static`, NSIS hooks) is technically orthogonal to those 10 defects, **but** shipping any public beta/v1.0 installer with `HIGH-12` (Apache `/.ENV`/`.user.ini`/NTFS disclosure), `HIGH-8` (`backup_to` deletes old backup before `VACUUM INTO`), `HIGH-11` (import TOCTOU), `HIGH-14` (MySQL TLS bypass), or `HIGH-17`/`HIGH-23` (`.env` corruption/broken `Preview APP_KEY`) violates `PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md` row #4 (*"0 Critical, 0 High unresolved defects"*).
- **Options:**
  1. **Pause Phase 7 after M0** and remediate `HIGH-8`–`HIGH-15`, `HIGH-17`, `HIGH-23` first before starting M1.
  2. **Proceed with Phase 7 M1–M2 packaging engineering now**, and add a mandatory pre-beta/pre-RC remediation gate resolving `HIGH-8`–`HIGH-15`, `HIGH-17`, `HIGH-23` **before** cutting any public installer (M7/M8/M9).
  3. **Accept selected deferrals** explicitly for `0.1.0-beta.1` (must not defer `HIGH-8`, `HIGH-12`, or `HIGH-14` for `1.0.0`).
- **Recommendation:** **Option 2** (unblocks M1/M2 packaging immediately with zero weakening of release gates while guaranteeing all 10 `HIGH` defects are closed before any public distribution).
- **Blocks:** Public release / **M8–M9** (and M1 if you choose Option 1).

### `OD-7.10` — Local Installation of `cargo-audit`, `cargo-deny`, and NSIS (`makensis`) *(from Planning Report `AP-2`)*
- **Current state:** `cargo-audit`, `cargo-deny`, `cargo-about`, and standalone `makensis` are not installed (`Tauri CLI` downloads NSIS internally during `tauri build` when run).
- **Technical implications:** Supply-chain CVE scanning, Rust license compliance (`THIRD-PARTY-LICENSES.txt`), and verifying zero unreviewed copyleft crates cannot be executed without `cargo-audit`/`cargo-deny` (and `cargo-about`).
- **Options:**
  1. Approve installing `cargo-audit` and `cargo-deny` (and optionally `cargo-about`) before Phase 7 M7.
  2. Run them solely inside GitHub Actions CI once `.github/workflows/` exists (M7).
- **Recommendation:** **Option 1** (fast local feedback before M7 CI is configured).
- **Blocks:** Phase 7 **M7** (and `THIRD-PARTY-LICENSES.md` accuracy gate).

---

## 6. M0 Verification Results (Executed on `main` @ `921edd5`)

| Check | Status | Exact Result |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | Exit 0 (0 formatting diffs) |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | Exit 0 (0 warnings, 2.37s) |
| `cargo test --workspace` | **PASS** | **199 passed, 0 failed, 1 ignored** (exit 0) |
| `dangling_symlink_rejected_when_os_permits_creation` (`high4_backup.rs`) | **Env-limited** | Prints `ok` in `cargo test` because non-Admin/non-Developer-Mode host returns `ERROR_PRIVILEGE_NOT_HELD (1314)` — live symlink branch **NOT executed** (tracked as `HIGH4-R3`) |
| `gated_real_windows_hosts_uac_smoke_test` (`OQ-4.4`) | **Ignored (`NOT RUN`)** | Preserved `#[ignore]`; not executed (requires separate explicit authorization) |
| Cross-user Over-the-Shoulder (OTS) UAC test (`M2-SEC-3`) | **NOT RUN** | Requires disposable Windows VM + separate Admin account |
| `dumpbin.exe /DEPENDENTS` on release exes | **Verified** | `localdev-helper.exe`: imports `VCRUNTIME140.dll`, no `.rsrc`; `localdev-studio.exe`: no `VCRUNTIME140.dll`, has `.rsrc` |
| `Get-AuthenticodeSignature` on release exes | **Verified** | Both `NotSigned` |
| `cargo tree -p localdev-helper -i rusqlite` / `tracing` | **Verified** | Confirmed `HIGH-5` transitive deps still present |
| Frontend (`typecheck`, `vitest`, `vite build`) | **Not re-run (unaffected)** | Zero frontend or IPC contract changes since `9289e2e` (`typecheck` PASS, `18/18` Vitest PASS, `build` PASS) |
| Release builds (`cargo build --release`) | **Not re-run (unaffected)** | Zero source changes since `6a34f37` (`localdev-helper.exe` `2,113,536` B; `localdev-studio.exe` `24,591,872` B) |
| NSIS installer build / code signing | **NOT RUN** | Out of M0 scope (M2 / M6) |
| Real Windows `hosts` integrity | **PASS** | `C:\WINDOWS\System32\drivers\etc\hosts` — `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (unchanged) |

---

## 7. M0 Acceptance Criteria & M1 Readiness

### M0 Acceptance Criteria Status
- **Verified live packaging baseline at `921edd5`:** **Satisfied.**
- **Confirmed established architecture (NSIS `currentUser`, 3-root layout, unbundled runtimes, `sourcemap: false`):** **Satisfied.**
- **Documented all open decisions (`OD-7.1`–`OD-7.6` + `OD-7.7`–`OD-7.10`) with technical implications, options, and recommendations:** **Satisfied** (awaiting user approval — **not** silently locked).
- **Verified Phase 6 blockers & security carry-forwards accurately:** **Satisfied** — **surfaced critical gap** that 10 original Phase 6 `HIGH` defects (`HIGH-8`–`HIGH-15`, `HIGH-17`, `HIGH-23`) remain open alongside the mandatory `M2-SEC-3` live UAC gates.
- **Safety boundaries & clean Git tree:** **Satisfied** (zero source/config/system changes).

### Is M1 Safe to Begin?
**Conditional YES — ONLY after your explicit approval of `OD-7.1` (bundle ID), `OD-7.4` (helper `+crt-static`), and `OD-7.9` (whether to run M1/M2 in parallel with closing `HIGH-8`–`HIGH-15`, `HIGH-17`, `HIGH-23`, or close those Phase 6 items first).**

**STOP:** Phase 7 M0 is complete. Awaiting your decisions on `OD-7.1`–`OD-7.10` and explicit authorization before starting M1 (or Phase 6 remaining `HIGH` remediation).
