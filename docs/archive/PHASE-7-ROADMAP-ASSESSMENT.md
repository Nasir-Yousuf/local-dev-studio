# LocalDev Studio — Phase 7 Windows Packaging & Release Engineering Assessment

**Document Status:** Assessment Only (No Application Source Code, Installer, Signing, or CI/CD Changes Made)  
**Date:** 2026-12-29  
**Repository Baseline:** Branch `main`, HEAD `be1b28546833216caa298bed7a7badef4fc2ea2e` (working tree clean)  
**Prerequisite Assessments:** [PHASE-6-ROADMAP-ASSESSMENT.md](./PHASE-6-ROADMAP-ASSESSMENT.md) & [PHASE-6-PRODUCTION-READINESS-MATRIX.md](./PHASE-6-PRODUCTION-READINESS-MATRIX.md)  
**Verdict:** Current Tauri packaging is **dev-scaffold level only** — it compiles release binaries, but cannot safely ship to end users yet. Key gaps include: `localdev-helper.exe` is **not bundled** in `tauri.conf.json`, `localdev-helper.exe` dynamically imports **`VCRUNTIME140.dll`**, both binaries are **`NotSigned`**, no NSIS hooks or running-service guards exist, no CI/CD workflow (`.github/`) exists, no `[profile.release]` tuning exists, no first-launch Data Root discovery/wizard exists, and **Phase 6's 2 Critical & 23 High defects must be resolved before any public release**.

---

## 1. Verified Repository Packaging Baseline

| Item | Verified State | Evidence |
| :--- | :--- | :--- |
| **Git State** | `main` @ `be1b285` (clean tree) | Verified via `git status` / `git rev-parse` |
| **Tauri Config** | `version: "0.1.0"`, `identifier: "com.localdevstudio.app"`, `targets: ["nsis"]`, `installMode: "currentUser"` | `src-tauri/tauri.conf.json` |
| **Helper Bundling** | **Missing.** `tauri.conf.json` has no `externalBin`/`resources` entry for `localdev-helper.exe`, while `elevation.rs:36-54` expects it beside `current_exe()` | `src-tauri/tauri.conf.json`, `crates/localdev-domains/src/elevation.rs` |
| **NSIS Hooks / Branding** | **Missing.** `src-tauri/windows/` does not exist; no data-preservation notice, no running-service prompt, no custom header/sidebar BMPs | Verified via `Test-Path src-tauri\windows` (`False`) |
| **Icons** | `32x32.png` (845 B), `128x128.png` (2,734 B), `128x128@2x.png` (5,258 B), `icon.ico` (7,791 B), `icon.png` (11,916 B) | `src-tauri/icons/` |
| **Cargo Release Profile** | **None.** Root `Cargo.toml` has no `[profile.release]` (`lto`, `codegen-units`, `strip`, or PDB handling) | `Cargo.toml` |
| **`build.rs`** | Default `tauri_build::build()` only (no custom helper manifest/version resource) | `src-tauri/build.rs` |
| **Frontend Prod Build** | `target: "es2022"`, `minify: "esbuild"`, `sourcemap: false` (good — no `.map` leakage) | `vite.config.ts` |
| **Release Binaries** | `localdev-studio.exe`: **24,069,120 B (22.95 MiB)**, `NotSigned`; `localdev-helper.exe`: **2,074,624 B (1.98 MiB)**, `NotSigned` | `Get-Item`, `Get-AuthenticodeSignature` |
| **PE DLL Imports** *(actual `dumpbin /DEPENDENTS`)* | `localdev-studio.exe`: OS DLLs + UCRT `api-ms-win-crt-*` (**no** `VCRUNTIME140.dll`); `localdev-helper.exe`: OS DLLs + UCRT + **`VCRUNTIME140.dll`** | Verified via MSVC `dumpbin.exe` |
| **CI/CD** | **Missing.** `.github/` directory does not exist | Verified via `Test-Path .github` (`False`) |
| **Auto-Updater** | **Not configured.** No `tauri-plugin-updater`, signing key, or manifest endpoint | `src-tauri/Cargo.toml`, `tauri.conf.json` |
| **Stray Root File** | `README.MD.txt` exists alongside `README.md` | Repo root listing |
| **Phase 6 Gate** | **2 Critical & 23 High** defects open (incl. `CRIT-1` helper write, `CRIT-2` MySQL `_` wildcard, `HIGH-5` helper linking SQLite) | `PHASE-6-ROADMAP-ASSESSMENT.md` |

---

## 2. Primary Installer Format Recommendation: NSIS (`currentUser`)

| Criterion | NSIS (`currentUser`) — **Recommended** | MSI (WiX) |
| :--- | :--- | :--- |
| **Standard-user install (no UAC needed)** | **Yes** (`%LOCALAPPDATA%\Programs\LocalDev Studio\`) | Usually per-machine (`Program Files`, requires Admin) |
| **Existing Tauri 2 config** | Already set (`targets: ["nsis"]`, `installMode: "currentUser"`) | Requires WiX Toolset + extra config/maintenance |
| **Custom data-preservation & service-running hooks** | Simple NSIS include hooks (`.nsh`) | Complex WiX Custom Actions |
| **Bundling `localdev-helper.exe` beside main exe** | Supported directly via `bundle.externalBin` / `resources` | Supported, more boilerplate |
| **Enterprise GPO / silent mass deployment** | Basic (`/S`) | Stronger (AD/Intune) — **not primary target for v1.0** |
| **Maintenance cost** | Single installer format to sign, test & verify | Doubles matrix if maintained alongside NSIS |

**Decision:** Ship **NSIS `currentUser` (`x64`) only** for v1.0. Do **not** ship both NSIS and MSI, and do **not** ship a "portable ZIP" in v1.0 — a portable build complicates `localdev-helper.exe` trust/location, UAC publisher expectations, Start Menu/Add-Remove registration, and safe upgrade replacement. (Per-machine/MSI can be revisited post-v1.0 only if enterprise demand materializes.)

### What Current `tauri.conf.json` Supports vs Needs
- **Already works:** App icons, `productName`, `version`, `currentUser` NSIS mode, `minWidth`/`minHeight`, strict `script-src` CSP, `beforeBuildCommand`.
- **Requires implementation:**
  1. Rename `identifier` from `com.localdevstudio.app` → `com.localdevstudio.desktop` *(note: changes default `%LOCALAPPDATA%\<id>` directory — coordinate before first public beta!)*.
  2. Bundle `localdev-helper.exe` via `bundle.resources` or `bundle.externalBin` so it installs beside `localdev-studio.exe` with matching version metadata.
  3. Add NSIS installer hooks (`src-tauri/windows/hooks.nsh`):
     - Pre-install/pre-uninstall check for running `localdev-studio.exe`, `httpd.exe`, `mysqld.exe` (never force-kill MySQL!).
     - Clear uninstall notice confirming `<DataRoot>` (projects, DBs, runtimes, configs, backups) is **NOT** deleted.
     - Optional installer header/sidebar branding + Windows version info (`publisher`, `copyright`, `shortDescription`, `longDescription`).
  4. Configure `[profile.release]` (`lto = "thin"`, `codegen-units = 1`, `panic = "unwind"` or `"abort"` carefully evaluated; generate separate PDB symbols outside installer for crash triage).

---

## 3. Application Directory, Data Root & Preservation Summary

Complete layout, ownership, and uninstall matrices are documented in [PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md](./PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md). Core rules:
1. **App binaries** (`%LOCALAPPDATA%\Programs\LocalDev Studio\`) — installer-owned, replaced on upgrade, removed on uninstall. **Never** contains projects, DBs, or runtimes.
2. **Replaceable app metadata** (`%LOCALAPPDATA%\LocalDevStudio\metadata.sqlite`) — app-owned, auto-backed up via `VACUUM INTO` before migrations; safe to lose if Data Root markers + *Rescan Data Root* (Phase 6 M3) exist.
3. **Persistent Data Root** (default `C:\LocalDev\`, user-selectable) — **user-owned**, physically outside AppData & install dir. **Never silently modified, replaced, or deleted by upgrades or uninstalls.**
4. **Gap discovered for reinstall:** Because `settings.data_root` lives inside `metadata.sqlite`, uninstalling with *"Delete app data"* ticked erases the pointer to a custom `D:\MyLocalDev` Data Root (while leaving all files intact!). Phase 7 must add a `.localdev-root.json` marker inside `<DataRoot>` and a **first-launch "Locate Existing Data Root"** flow + *Rescan Data Root*.
5. **Data Root migration (to another drive):** Must **not** be a silent move. Design an explicit guided copy-verify-switch workflow (services stopped → disk-space check → copy with SHA-256 verification → update `settings.data_root` + `.localdev-root.json` → keep old folder intact until user deletes manually).

---

## 4. Runtime Distribution & Provisioning Strategy

| Runtime | Strategy | License | Rationale |
| :--- | :--- | :--- | :--- |
| **PHP (NTS x64)** | **Guided official download + local ZIP import** *(not bundled)* | PHP License v3.01 | Keeps installer tiny (~25–35 MB vs 200+ MB), avoids stale security branches (PHP 8.2 EOL Dec 31, 2026), respects PHP trademark terms, verifies SHA-256 vs `windows.php.net` `releases.json`. *(Must fix Phase 6 HIGH-11 TOCTOU first.)* |
| **Apache + `mod_fcgid`** | **Guided official download + local ZIP import** *(not bundled)* | Apache 2.0 *(Apache Lounge builds)* | Apache Lounge discourages bulk scraping/hotlinking; matching VS17/VS18 toolset pairing matters; requires PGP `.asc` verification once implemented. |
| **MySQL 8.4 LTS** | **Guided official download + local ZIP import** *(not bundled)* | **GPLv2** (dual-licensed w/ Oracle Commercial) | **Critical:** Strong copyleft — FOSS Exception covers client connectors, **not** server binaries. Do **not** bundle in an MIT installer! Oracle also discourages CDN hotlinking. Verify GPG `.asc` signature (not MD5 alone). **Never** auto-upgrade or overwrite `datadir`. |
| **Composer** | **Guided official download / verified PHAR import** *(optional future bundle w/ MIT notice)* | MIT License | Keeping unbundled for v1.0 ensures fresh releases + SHA-384/OpenSSL `.sig` verification (after fixing Phase 6 HIGH-11 & HIGH-13 `COMPOSER_HOME/config.json` collision). |
| **CA Bundle (`cacert.pem`)** | **Guided import** (current) — evaluate optional signed bundle later | MPL-2.0 | Required for HTTPS in Composer/Laravel; maintain attribution and upstream URL. |
| **Laravel Framework** | Per-project via Composer (`create-project`) | MIT License | Never bundled. |

*(Existing local installations such as Laragon/XAMPP may be detected strictly read-only for diagnostics, never silently adopted or modified.)*

---

## 5. Visual C++ & Windows System Dependencies

| Dependency | Verified Status | Strategy |
| :--- | :--- | :--- |
| **WebView2 Runtime** | Required by Tauri 2 desktop UI | Detect via `localdev-win::prerequisites` (already implemented). Use Tauri NSIS `embedBootstrapper` or `downloadBootstrapper` (explicitly documented, or offline note if desired) — **never** silently claim offline support if using `downloadBootstrapper`. |
| **Microsoft Visual C++ Redistributable (x64, v14.x)** | **Required by `localdev-helper.exe` (`VCRUNTIME140.dll` verified via `dumpbin`!), PHP, Apache, `mod_fcgid`, and MySQL!** | **Either** link `localdev-helper.exe` statically against CRT (`+crt-static` via `.cargo/config.toml`) so the elevated helper launches cleanly even on a bare Windows VM, **and** continue detecting VC++ x64 (`HKLM\...\VC\Runtimes\x64`) with explicit Microsoft download link for PHP/Apache/MySQL (never silently auto-installed!). |
| **Windows OS Version** | Windows 10 22H2 x64 & Windows 11 x64 | **Single-machine verified only** today — must pass clean-VM matrix (Section 11) before claiming broad support. |
| **Developer Tools (MSVC / VS Build Tools)** | Contributor/source-build only | **Not** required by end users installing the compiled NSIS binary. |

---

## 6. First-Launch Experience Design

Currently, `src-tauri/src/lib.rs:3377-3407` silently creates `C:\LocalDev\` and opens directly into the main dashboard with no onboarding. Recommended first-launch wizard (triggered only when no `.localdev-root.json` / completed onboarding flag exists):
1. **Welcome & System Readiness Check:** OS version, WebView2, VC++ x64 (VS16/VS17/VS18 tag notice), free disk space, Credential Manager probe, `localdev-helper.exe` presence & version match, occupied ports (`80`/`3306`).
2. **Choose Data Root:** Default `C:\LocalDev\` (warns on spaces, >200 chars, Program Files, OS/protected paths — requires Phase 6 HIGH-18 fix) **OR** *"Use Existing Data Root"* (discovers `.localdev-root.json` / existing `runtimes`/`data`/`projects` and offers *Rescan Data Root*).
3. **Readiness Checklist (Honest Status):** Displays PHP, Composer, Apache+`mod_fcgid`, MySQL 8.4 LTS, CA bundle, and Helper with exact status (*Ready* / *Needs Import* / *Missing Dependency*). Never marks a runtime "Installed" merely because a folder exists.
4. **Optional Next Action:** Guide user to *Runtimes* to import PHP/Apache/MySQL/Composer, then *Projects* to create/import a Laravel app.

---

## 7. Authenticode Code Signing Strategy

**Current state:** Both `localdev-studio.exe` and `localdev-helper.exe` are **`NotSigned`**.

| Trust Level | SmartScreen / UAC Appearance | Acceptable For |
| :--- | :--- | :--- |
| **Unsigned** | SmartScreen warning; UAC on `localdev-helper.exe` shows scary **"Unknown Publisher"** | Internal dev builds only |
| **Signed, Untrusted (self-signed)** | Still warns unless root cert manually trusted | Local VM testing only — **never** ask users to install self-signed root certs |
| **Validly Signed (Trusted Publisher + RFC 3161 Timestamp)** | Verified publisher identity on UAC & SmartScreen (reputation builds over time, or immediately with EV/Azure Trusted Signing) | **Public Beta & v1.0** |

**What must be signed (in exact order):**
1. `localdev-helper.exe` *(highest priority — triggers Windows UAC prompt!)*
2. `localdev-studio.exe`
3. Final NSIS installer (`LocalDev-Studio-<version>-x64-setup.exe`)
4. **Timestamping:** Always attach RFC 3161 timestamp so signatures stay valid after certificate expiration.
5. **Practical indie options (no purchase made now):** Compare **Azure Trusted Signing** (cloud HSM, low monthly cost, strong SmartScreen posture where eligible) vs **OV/EV cloud-HSM certificate** (DigiCert/Sectigo/SSL.com). Hardware tokens break unattended CI; cloud HSM / OIDC-gated signing keeps private keys completely outside GitHub secrets/logs.
6. **Helper authenticity verification (Phase 7 + Phase 6):** Once signed, have `resolve_helper_executable()` verify the Authenticode signature (same publisher thumbprint as `localdev-studio.exe`) **and** matching helper version before calling `ShellExecuteExW("runas")`.

---

## 8. Safe Upgrade & Uninstallation Architecture

### Upgrade Sequence (App Updates Strictly Separate From Runtime Updates)
1. **Never** auto-update PHP, Apache, MySQL, or Composer when LocalDev Studio updates.
2. NSIS detects running `localdev-studio.exe` and prompts graceful close. If Apache or MySQL is active, prompt user to stop them via `stack_stop_all` (**never** force-kill `mysqld.exe`!).
3. Refuse accidental downgrades (`installed_version > installer_version`) unless explicit override flag.
4. Replace **only** `%LOCALAPPDATA%\Programs\LocalDev Studio\` (`localdev-studio.exe` + matching `localdev-helper.exe`). Keep previous backup copy briefly or support clean reinstall of prior version.
5. On first launch of new version:
   - Native error dialog (no silent `.expect()` panic!) if metadata DB fails.
   - Atomic `VACUUM INTO` snapshot to `metadata.sqlite.v<old>.bak` (after Phase 6 HIGH-8 fix!).
   - Run additive, transactional SQLite migrations; rollback cleanly on failure.
   - Re-verify `localdev-helper.exe --version` matches expected protocol schema.
   - Re-attach or honestly report any still-running services via Phase 6 M1 `reattach()`.

### Uninstallation Sequence
1. Check for running `localdev-studio.exe`, `httpd.exe`, `mysqld.exe`. **Block uninstall or offer graceful Stop** while MySQL is active — **never force-kill MySQL or remove its `datadir`**.
2. Warn if managed `.test` entries still exist in Windows `hosts` (offer launching the app's existing Phase 4 UAC removal flow *before* removing the app/helper — **never** silently edit `hosts` during uninstall).
3. Remove **default scope:** app binaries (`localdev-studio.exe`, `localdev-helper.exe`), Start Menu/Desktop shortcuts, Add/Remove Programs entry.
4. **Always preserve by default:** `<DataRoot>` (projects, MySQL data, runtimes, configs, backups, logs).
5. **Optional explicit opt-in checkbox (unchecked by default):** *"Remove LocalDev Studio app metadata & settings (`%LOCALAPPDATA%\LocalDevStudio`)"* — clearly states that `<DataRoot>` is still untouched. Any deletion of `<DataRoot>` stays **out of the uninstaller** (user manually deletes after backing up if desired).

---

## 9. Release Artifacts, Reproducible Builds & CI/CD Design

### Recommended v1.0 Artifacts (per release tag `vX.Y.Z`)
1. `LocalDev-Studio-<ver>-x64-setup.exe` — signed NSIS `currentUser` installer (bundles `localdev-helper.exe`).
2. `LocalDev-Studio-<ver>-x64-setup.exe.sha256` — SHA-256 checksum file.
3. `SHA256SUMS.txt` (optionally signed) covering installer + release metadata.
4. `RELEASE-NOTES.md` — changelog, checksums, system requirements, upgrade notes, known issues.
5. `THIRD-PARTY-LICENSES.txt` — generated from `cargo-about`/`cargo-deny` + npm license inventory.
6. **Internal/CI only (not shipped to users):** `.pdb` debug symbols archived per release for crash triage; no JS source maps (`sourcemap: false`).

### Proposed GitHub Actions Pipeline (4 Separated Workflows — *Not Created Yet*)
1. **PR Validation (`ci.yml`):** `windows-latest` MSVC — `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace`, `tsc --noEmit`, Vitest, Vite build, `npm audit`, `cargo deny check`.
2. **Dev / Nightly Unsigned Build (`dev-build.yml`):** Manual/branch dispatch — builds unsigned NSIS artifact, verifies `localdev-helper.exe` bundled + `cargo tree` check, uploads short-retention artifact. Never publishes a GitHub Release.
3. **Release Candidate (`rc.yml`):** Triggered by `vX.Y.Z-rc.*` tag — full build + checksums + draft pre-release for clean-VM QA matrix.
4. **Official Signed Release (`release.yml`):** Manual approval environment (`release-signing`) on `vX.Y.Z` tag — builds reproducible binaries, signs `localdev-helper.exe` → `localdev-studio.exe` → installer via cloud HSM/OIDC (zero private keys in repo/logs), verifies signatures with `signtool verify /pa /v`, generates `SHA256SUMS.txt` + license report, attaches to **draft** GitHub Release for human publish.

### Auto-Updater Decision for v1.0
**Recommendation: Defer automatic updater (`tauri-plugin-updater`) to post-v1.0.** For v1.0, ship a **read-only manual update check** (links to official GitHub Releases page + SHA-256 verification instructions) rather than silent/automated binary replacement. Reasons: avoids managing update signing keys & downgrade-attack surfaces before v1.0 stability, prevents accidental mid-MySQL updates, and simplifies beta troubleshooting. (Revisit signed opt-in Tauri updater in v1.1+ once code signing & Phase 6 recovery are battle-tested.)

---

## 10. Licensing & Redistribution Summary

*(Not formal legal advice — resolve flagged items with qualified counsel before commercial or bundled distribution.)*

| Component | License | Bundled in v1.0? | Key Obligation / Open Question |
| :--- | :--- | :---: | :--- |
| **LocalDev Studio** | MIT | Yes | Preserve `LICENSE` |
| **Rust crates (`Cargo.lock`, 510 pkgs)** | Mostly MIT/Apache-2.0 *(unverified exhaustively)* | Yes (compiled) | **Action:** Run `cargo deny check licenses` / `cargo about` to verify zero unexpected GPL/AGPL/MPL-copyleft crates |
| **npm deps (`prod: 8`)** | MIT/Apache-2.0 *(verify via license tool)* | Yes (bundled JS) | Generate notice file for `react`, `react-dom`, `lucide-react`, `@tauri-apps/*` |
| **SQLite (via `rusqlite` bundled)** | Public Domain | Yes (in studio; **remove from helper!**) | None beyond standard notices |
| **Tauri 2** | MIT / Apache-2.0 | Yes | Preserve notices |
| **PHP for Windows** | PHP License v3.01 | **No** (guided import) | Retain notices if ever bundled; respect PHP trademark |
| **Apache + `mod_fcgid`** | Apache 2.0 | **No** (guided import) | Include `LICENSE`/`NOTICE`; respect Apache Lounge anti-hotlinking policy |
| **MySQL 8.4 Community Server** | **GPLv2** | **No** (guided import) | **Do not bundle in MIT installer!** Legal review required if ever considering redistribution |
| **Composer** | MIT | **No** (guided import) | Retain MIT notice if ever bundled |
| **Mozilla CA Bundle (`cacert.pem`)** | MPL-2.0 | **No** (guided import) | Attribution & URL; legal check if ever bundled |
| **VC++ Redistributable (x64)** | Microsoft Redist Terms | **No** (link/detect) | Confirm Microsoft redistribution terms if ever considering bundling |
| **WebView2 Runtime / Bootstrapper** | Microsoft License Terms | **Decision needed** (bootstrapper vs offline) | Evergreen bootstrapper standard for Tauri 2 NSIS |

---

## 11. Clean-Machine Release Testing Matrix (Required Before v1.0)

Test in **fresh snapshots** (zero Laragon, zero XAMPP, zero Rust/Node/VC++ preinstalled unless scenario requires it):

| # | Scenario | Environment | Measurable Pass Criteria |
| :--- | :--- | :--- | :--- |
| 1 | Fresh install (standard user) | Clean Win10 22H2 x64 & Win11 x64 | Installs to `%LOCALAPPDATA%\Programs\LocalDev Studio\` with **no UAC prompt**; shortcuts + Add/Remove Programs registered; `localdev-helper.exe` present beside main exe |
| 2 | Missing VC++ Redistributable | Clean Win11 VM (no VC++ 2015–2022+) | App opens cleanly; Doctor clearly flags missing VC++ with official Microsoft link; helper launches cleanly if `+crt-static` enabled |
| 3 | Missing WebView2 Runtime | Clean Win10 22H2 snapshot | Bootstrapper installs WebView2 cleanly (online) or shows clear offline prerequisite message |
| 4 | Unicode username & spaces in path | User `Tëst Üser`, `D:\Dev Projects\My LocalDev` | Install, startup, SQLite, Apache, PHP, Composer, MySQL, Laravel discovery all pass without path mangling |
| 5 | First-launch onboarding (fresh + existing Data Root) | Fresh vs pre-populated `D:\LocalDev` | Detects `.localdev-root.json`, runs *Rescan Data Root*, never claims unimported runtimes ready |
| 6 | Offline environment | Network disabled | Installer runs; UI shows honest offline state (no hangs/crashes); local ZIP import works |
| 7 | Occupied ports (`80`/`3306`) | Dummy TCP listeners on `80`/`3306` | Doctor detects conflicts; suggests `8080`/`3307`; never kills occupying processes |
| 8 | Interrupted install / upgrade | Kill installer mid-way (VM snapshot) | Prior version recovers or reinstalls cleanly; `<DataRoot>` untouched |
| 9 | Upgrade `vN → vN+1` with active data | App v0.1.0 → v0.2.0 test build | Prompts to stop active Apache/MySQL; backs up `metadata.sqlite.v0.1.0.bak`; preserves projects, DBs, configs, backups |
| 10 | Failed SQLite migration simulation | Corrupt/locked test metadata DB | Native error dialog shown (no panic); prior DB backup intact |
| 11 | Uninstall (default & metadata-checked) | Both modes with live project + DB | Stops/warns if services running; `<DataRoot>` projects, DBs, runtimes, backups **100% intact**; SHA-256 unchanged |
| 12 | Reinstall after uninstall | Same VM after Scenario 11 | Rediscovers existing `<DataRoot>` and resumes cleanly |
| 13 | Signature & SmartScreen check | Signed RC build | `signtool verify /pa /v` passes on helper, studio exe, and installer; UAC shows verified publisher |
| 14 | Gated `OQ-4.4` & live Packagist E2E | Approved test machine | Add+remove `localdev-phase4-smoke.test` restores `hosts` SHA-256; real `create-project laravel/laravel` serves HTTP 200 |

---

## 12. Proposed Phase 7 Milestone Roadmap (M0–M9)

| Milestone | Objective | Key Gaps / Files | Complexity | Dependencies |
| :--- | :--- | :--- | :---: | :--- |
| **M0 — Packaging Baseline & Decisions** | Lock installer, bundle ID, CRT/helper, licensing, updater decisions & clear Phase 6 blockers | Open decisions OD-7.1..7.6; verify Phase 6 M0–M7 green | **S** | Phase 6 complete |
| **M1 — Production Build Config & Metadata** | `com.localdevstudio.desktop`, `[profile.release]`, static CRT evaluation for helper, version info, remove stray `README.MD.txt`, PDB archiving | `Cargo.toml`, `.cargo/config.toml`, `src-tauri/tauri.conf.json`, `src-tauri/build.rs`, `localdev-helper` | **M** | M0 |
| **M2 — NSIS Installer & Helper Bundling** | Bundle `localdev-helper.exe` beside `localdev-studio.exe`, add `hooks.nsh` (running-service guard, uninstall data-preservation notice), branding assets, WebView2 mode | `src-tauri/tauri.conf.json`, `src-tauri/windows/hooks.nsh`, installer BMPs | **M** | M1 |
| **M3 — Runtime Provisioning Polish** | Guided import UX clarity, SHA-256/GPG `.asc`/PGP `.asc` verification alignment, CA bundle guidance, honest VC++ toolset tags | `localdev-runtime`, `localdev-php`, `localdev-composer`, `localdev-apache`, `localdev-mysql` | **M** | Phase 6 M2/M3 |
| **M4 — First-Launch, `.localdev-root.json` & Upgrades** | Onboarding wizard, `.localdev-root.json` marker, *Locate Existing Data Root*, downgrade guard, helper version check, guided Data Root move (optional) | `localdev-core/paths.rs`, `src-tauri/src/lib.rs`, `src/features/onboarding/*` | **L** | M1, Phase 6 M3 |
| **M5 — Safe Uninstall & Hosts Cleanup UX** | Pre-uninstall active-service gate, pre-uninstall managed `hosts` reminder (Phase 4 flow), explicit optional metadata checkbox, zero `<DataRoot>` deletion | `src-tauri/windows/hooks.nsh`, `src-tauri/src/domains_ipc.rs` | **M** | M2, M4 |
| **M6 — Code Signing & Helper Authenticity** | Integrate cloud HSM/OIDC signing (`helper` → `studio` → `installer` + RFC 3161 timestamp), Authenticode verification in `resolve_helper_executable()` | CI signing script, `localdev-domains/src/elevation.rs` | **M** | M1, M2, cert decision |
| **M7 — CI/CD & Reproducible Release Artifacts** | Add 4 GitHub Actions workflows (PR CI, dev build, RC, approval-gated signed release), `SHA256SUMS.txt`, `cargo-about`/`cargo-deny` license bundle, draft releases | `.github/workflows/*.yml`, release scripts | **M** | M2, M6 |
| **M8 — Clean-Machine VM Test Matrix** | Execute all 14 clean-VM scenarios (Win10 22H2 + Win11, non-admin, Unicode, spaces, offline, upgrade, uninstall/reinstall, gated `OQ-4.4`/Packagist) | Test matrix log & evidence | **L** | M2–M7 |
| **M9 — Final Release Acceptance & Public Beta** | Sign off acceptance criteria, publish verified `v0.1.0`/`v1.0.0-beta.1` notes, docs & troubleshooting/Defender guide | `PHASE-7-VERIFICATION.md`, `ROADMAP.md` | **S** | M8 |

---

## 13. Open Decisions Requiring Your Approval

- **OD-7.1:** Rename `identifier` from `com.localdevstudio.app` to `com.localdevstudio.desktop` before first public installer? *(Recommended: Yes — doing it after users install splits metadata dirs.)*
- **OD-7.2:** Code signing provider — **Azure Trusted Signing** vs **OV/EV cloud-HSM certificate**? *(Needed before M6.)*
- **OD-7.3:** WebView2 NSIS mode — `downloadBootstrapper` (small installer, needs internet on Win10 without WebView2) vs `embedBootstrapper` / `offlineInstaller`?
- **OD-7.4:** Link `localdev-helper.exe` with static CRT (`+crt-static`) so it has zero `VCRUNTIME140.dll` dependency? *(Recommended: Yes.)*
- **OD-7.5:** Confirm **manual update check only** for v1.0 (defer `tauri-plugin-updater` to v1.1+).
- **OD-7.6:** Should first public release version be `0.1.0-beta.1` (honest beta) or `1.0.0` (only after M8 clean-VM matrix passes)?

---

**STOP:** Phase 7 assessment is complete. Awaiting your review and explicit approval before starting implementation.
