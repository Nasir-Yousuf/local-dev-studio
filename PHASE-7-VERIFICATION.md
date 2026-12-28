# LocalDev Studio — Phase 7 Assessment Verification Report

**Date:** 2026-12-29  
**Branch:** `main`  
**Base Commit (Before Phase 7 Docs):** `be1b28546833216caa298bed7a7badef4fc2ea2e`  
**Scope:** Read-only Windows Packaging & Release Engineering Assessment. **Zero application source code modified. Zero installers built, signed, or published. Zero UAC/`hosts`/`PATH`/certificate/Laragon/XAMPP changes.**

---

## 1. Deliverables Created

1. [PHASE-7-ROADMAP-ASSESSMENT.md](./PHASE-7-ROADMAP-ASSESSMENT.md) — full packaging, directory, Data Root, runtime distribution, VC++/WebView2, first-launch, signing, upgrade/uninstall, CI/CD, licensing, clean-VM test matrix, open decisions (`OD-7.1`–`OD-7.6`), and M0–M9 roadmap.
2. [PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md](./PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md) — 19-row matrix of current status, verified evidence, solutions, acceptance criteria, priority, and approvals.
3. [PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md](./PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md) — three-root architecture (`Programs` / `LocalDevStudio` / `<DataRoot>`), ownership/upgrade/uninstall matrix, and recovery rules.
4. `PHASE-7-VERIFICATION.md` — this report.

---

## 2. Key Verified Findings (vs Recommendations & Open Decisions)

### Verified Facts (Directly Inspected)
- `src-tauri/tauri.conf.json`: `version: "0.1.0"`, `identifier: "com.localdevstudio.app"`, `targets: ["nsis"]`, `installMode: "currentUser"`, **no** `externalBin`/`resources` entry bundling `localdev-helper.exe`.
- `src-tauri/windows/`: does not exist (no NSIS hooks/branding).
- `.github/`: does not exist (no CI/CD workflows).
- `Cargo.toml`: no `[profile.release]` tuning.
- `vite.config.ts`: `sourcemap: false`, `minify: "esbuild"`, `target: "es2022"`.
- `src-tauri/icons/`: 5 valid icon files (`32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.ico`, `icon.png`).
- `target\release\localdev-studio.exe`: `24,069,120` B (`22.95 MiB`), **`NotSigned`**, OS DLLs + UCRT only.
- `target\release\localdev-helper.exe`: `2,074,624` B (`1.98 MiB`), **`NotSigned`**, imports **`VCRUNTIME140.dll`** (confirmed via MSVC `dumpbin.exe /DEPENDENTS`).
- `THIRD-PARTY-LICENSES.md` & `RUNTIME-DISTRIBUTIONS.md`: MySQL 8.4 Community Server is **GPLv2** (do not bundle); Apache Lounge discourages hotlinking/scraping.
- Stray root file `README.MD.txt` exists alongside `README.md`.
- Real Windows `hosts` (`C:\WINDOWS\System32\drivers\etc\hosts`): `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched).

### Recommendations
- NSIS `currentUser` x64 only (no MSI or portable ZIP in v1.0).
- Bundle `localdev-helper.exe` beside `localdev-studio.exe`, link helper with `+crt-static` (pending `OD-7.4`), and verify Authenticode + version before elevating.
- Keep PHP, Apache+`mod_fcgid`, MySQL 8.4 LTS, Composer, and CA bundle **unbundled** via guided official import + signature verification.
- Add `.localdev-root.json` + first-launch wizard + *"Locate Existing Data Root"* + NSIS running-service & data-preservation hooks.
- Defer `tauri-plugin-updater` to v1.1+ (manual update check only in v1.0).
- Complete **Phase 6 M0–M7** before cutting any public beta installer.

### Open Decisions & Unresolved Risks
- `OD-7.1`–`OD-7.6` in [PHASE-7-ROADMAP-ASSESSMENT.md](./PHASE-7-ROADMAP-ASSESSMENT.md#13-open-decisions-requiring-your-approval) (bundle ID rename, code signing provider, WebView2 bootstrapper mode, helper `+crt-static`, manual-only updater, `0.1.0-beta.1` vs `1.0.0`).
- Full Rust/npm license audit (`cargo deny` / `cargo about`) has not yet been executed; professional legal review recommended before any runtime bundling or commercial distribution.
- Clean Win10 22H2 / Win11 VM testing (14 scenarios) has not been executed.

---

## 3. Files Inspected
`src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/icons/*`, `src-tauri/src/lib.rs` (lines 3365–3450), `Cargo.toml`, `vite.config.ts`, `tsconfig.json`, `THIRD-PARTY-LICENSES.md`, `RUNTIME-DISTRIBUTIONS.md`, `crates/localdev-core/src/paths.rs` (lines 175–445), `crates/localdev-core/src/config.rs`, `crates/localdev-domains/src/elevation.rs` (lines 1–100), `PHASE-6-ROADMAP-ASSESSMENT.md`, `PHASE-6-PRODUCTION-READINESS-MATRIX.md`, plus read-only checks on `target\release\*.exe` (`Get-AuthenticodeSignature`, `dumpbin /DEPENDENTS`), `.github`, `src-tauri/windows`, and repo root files.

---

**STOP:** Phase 7 assessment is complete. Awaiting your review and explicit approval before starting implementation.
