# LocalDev Studio — Phase 7 M1: Windows Installer & Packaging Implementation Report

**Date:** 2026-12-29  
**Branch:** `main`  
**Starting HEAD:** `bf83e55` *(includes M0.3.6 independent `HIGH-10` review)*  
**Status:** M1 Packaging Implementation **Complete** (unsigned local build; public-release gates remain open)

---

## 1. Summary of Implementation

Implemented a real, installable **Windows x64 per-user NSIS installer** using Tauri 2.13's official bundler without modifying any completed Phase 0–6 application logic, IPC contracts, frontend code, or adding any new dependencies.

### Files Added or Modified

| File | Change |
| :--- | :--- |
| [Cargo.toml](./Cargo.toml) | Added `[profile.release]` (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "unwind"`, `strip = "none"`) |
| [.gitignore](./.gitignore) | Added `/src-tauri/binaries/` so staged sidecar `.exe` is never committed |
| [scripts/prepare-helper.ps1](./scripts/prepare-helper.ps1) | Helper-only `+crt-static` release build in isolated `target/helper-static-crt`, `--version` smoke check, MSVC `dumpbin /DEPENDENTS` gate (refuses `VCRUNTIME140`/`MSVCP140`), and sidecar staging |
| [src-tauri/windows/hooks.nsh](./src-tauri/windows/hooks.nsh) | Minimal safe NSIS hooks preserving `<DataRoot>`, `%LOCALAPPDATA%\LocalDevStudio\`, and `hosts` (silent-safe `IfSilent` uninstall notice; zero `RMDir /r`, zero `PATH`/service/process-kill actions) |
| [src-tauri/tauri.conf.json](./src-tauri/tauri.conf.json) | Added `beforeBuildCommand` (`prepare-helper.ps1 && npm run build`), `externalBin: ["binaries/localdev-helper"]`, `webviewInstallMode: { type: "downloadBootstrapper", silent: true }`, bundle descriptions/category, NSIS icons, `startMenuFolder`, `compression: "lzma"`, and `installerHooks` |
| [PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md](./PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md) | Updated only M1-affected rows (#1, #2, #3, #6, #8, #12) |

---

## 2. Packaging Architecture & Key Decisions

### 2.1 Three-Root Directory Separation
- **Root 1 (installer-owned):** `%LOCALAPPDATA%\LocalDev Studio\` *(Tauri 2.13 default `currentUser` NSIS path — verified live; contains `localdev-studio.exe`, `localdev-helper.exe`, `uninstall.exe`)*.
  - *Note vs M0 strategy doc:* `PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md` listed `%LOCALAPPDATA%\Programs\LocalDev Studio\`. Root 1 (`LocalDev Studio`, with space) is already physically distinct from Root 2 (`LocalDevStudio`, no space) and Root 3 (`C:\LocalDev\`). Moving Root 1 under `\Programs\` requires a custom forked `.nsi` template; deferred as an optional M2 refinement to avoid maintaining a forked Tauri template prematurely.
- **Root 2 (app-owned):** `%LOCALAPPDATA%\LocalDevStudio\` — untouched on upgrade and default uninstall.
- **Root 3 (user-owned, sacred):** `C:\LocalDev\` (or user-selected DataRoot) — untouched on upgrade and uninstall.

### 2.2 Elevated Helper Packaging & Static CRT
- Built **only** `localdev-helper` with `RUSTFLAGS="-C target-feature=+crt-static"` in an isolated `target/helper-static-crt` directory (leaves `localdev-studio` flags and cache untouched).
- Staged via Tauri `externalBin: ["binaries/localdev-helper"]`, verified in generated `installer.nsi` line 405:
  `File /a "/oname=localdev-helper.exe" "D:\local-dev\src-tauri\binaries\localdev-helper-x86_64-pc-windows-msvc.exe"`.
- Installed **directly beside `localdev-studio.exe`**, matching `resolve_helper_executable()` in `crates/localdev-domains/src/elevation.rs`.
- **PE dependency verification (`dumpbin.exe /DEPENDENTS`):**
  - **`localdev-helper.exe`** (`621,056` B, down from `2,113,536` B): imports **only 4 OS DLLs** — `bcryptprimitives.dll`, `kernel32.dll`, `ntdll.dll`, `api-ms-win-core-synch-l1-2-0.dll` (**zero `VCRUNTIME140.dll`, zero `MSVCP140.dll`**).
  - **`localdev-studio.exe`** (`22,515,712` B, down from `24,591,872` B): OS DLLs + UCRT (`api-ms-win-crt-*`); zero `VCRUNTIME140.dll`; `.rsrc` present (`FileVersion = 0.1.0`, `ProductName = LocalDev Studio`).

### 2.3 WebView2 & Runtime Boundaries
- Configured `bundle.windows.webviewInstallMode` as `{ "type": "downloadBootstrapper", "silent": true }` (confirmed in generated `installer.nsi` lines 62–63: `INSTALLWEBVIEW2MODE "downloadBootstrapper"`, `WEBVIEW2INSTALLERARGS "/silent"`).
- **Zero third-party runtimes bundled:** PHP, Apache, MySQL 8.4 LTS (GPLv2), Composer, and CA bundle remain unbundled via guided import. Total compressed installer is **`5.74 MiB`**.

### 2.4 Bundle Identifier & Signing
- Preserved `"identifier": "com.localdevstudio.app"` per §10 (`OD-7.1` remains awaiting explicit user approval).
- Version consistent across all manifests and installer metadata: **`0.1.0`**.
- All three artifacts are **`NotSigned`** (Authenticode code signing is Phase 7 M6).

---

## 3. Built Artifacts & Checksums

| Artifact | Path | Size (bytes) | SHA-256 | Authenticode |
| :--- | :--- | ---: | :--- | :---: |
| **NSIS Installer (x64)** | `target\release\bundle\nsis\LocalDev Studio_0.1.0_x64-setup.exe` | `6,022,094` (`5.74 MiB`) | `A81C7D47DEDBFF839DDEB05FDABE092C2159CE419384F335B55DA8DDAF9E4B79` | `NotSigned` |
| **Studio Executable** | `target\release\localdev-studio.exe` | `22,515,712` (`21.47 MiB`) | `A496AF193357CA315FC8D26C409A593B65D1A5F54D468519FD39F82222AC7381` | `NotSigned` |
| **Helper Sidecar (static CRT)** | `src-tauri\binaries\localdev-helper-x86_64-pc-windows-msvc.exe` | `621,056` (`0.59 MiB`) | `A7EB4604AD46662E743F5E4DF05EB34182AC0F8DDE2932AC175285B5F3A0347F` | `NotSigned` |

---

## 4. Verification Results

### 4.1 Build & Static Checks
| Check | Status | Exact Result |
| :--- | :---: | :--- |
| `scripts/prepare-helper.ps1` (`+crt-static` + `dumpbin`) | **PASS** | `localdev-helper 0.1.0`, zero `VCRUNTIME140`/`MSVCP140`, `621,056` B |
| `npm run typecheck` (`tsc --noEmit`) | **PASS** | Exit `0` |
| `npm test` (`vitest run`) | **PASS** | `2` files, **`18/18` passed** |
| `npm run build` (`vite build`, inside `tauri build`) | **PASS** | `dist/` built in `5.37s`, **`0` `.map` files** |
| `npm run tauri build -- --bundles nsis` | **PASS** | Exit `0`, `LocalDev Studio_0.1.0_x64-setup.exe` (`5.74 MiB`) |
| `cargo fmt --all -- --check` | **PASS** | Exit `0` |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | Exit `0` (0 warnings, `54.56s`) |
| `cargo test --workspace` | *Not re-run (0 `.rs` changes)* | Prior baseline at `d46a55f`: `246 passed, 0 failed, 1 ignored` (`OQ-4.4`) |

### 4.2 Real Per-User Install / Upgrade / Uninstall / Preservation Test
Executed live against `LocalDev Studio_0.1.0_x64-setup.exe` on this workstation with disposable fixtures (`%TEMP%\localdev-m1-fixture-*`) and read-only snapshots of real `C:\LocalDev` and `%LOCALAPPDATA%\LocalDevStudio`:

| Step | Result |
| :--- | :--- |
| 1. Fresh silent per-user install (`/S`, no Admin UAC) | **PASS** (`exit=0`) → `%LOCALAPPDATA%\LocalDev Studio\` (`localdev-studio.exe`, `localdev-helper.exe`, `uninstall.exe`) |
| 2. Helper launch from installed directory (`--version`) | **PASS** (`localdev-helper 0.1.0`, `exit=0`) |
| 3. Start Menu shortcut & HKCU Uninstall entry | **PASS** (`LocalDev Studio.lnk` exists; `DisplayName=LocalDev Studio`, `DisplayVersion=0.1.0`, `Publisher=localdevstudio`, `1` entry) |
| 4. Silent upgrade (`/S` re-install over existing) | **PASS** (`exit=0`; `1` HKCU entry — no duplicate; fixture SHA-256 preserved `True`) |
| 5. Silent uninstall (`uninstall.exe /S`) | **PASS** (`exit=0`; install dir removed, Start Menu shortcut removed, HKCU entries `0`) |
| 6. Disposable fixture preserved (`.env`, `ibdata1`, `php.ini`, `dump.sql`, `metadata.sqlite`) | **PASS** (100% SHA-256 match) |
| 7. Real `C:\LocalDev` preserved (`2` files, `35,367,738` B) | **PASS** (untouched) |
| 8. Real `%LOCALAPPDATA%\LocalDevStudio` preserved (`3` files, `131,656` B) | **PASS** (untouched) |
| 9. Real Windows `hosts` preserved | **PASS** (`880` B, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65`) |

---

## 5. Tests Not Executed & Remaining Release Gates

- **Interactive Studio GUI launch from installed dir:** Not executed (avoids opening/migrating the developer's real `C:\LocalDev\` and `%LOCALAPPDATA%\LocalDevStudio\`).
- **Bare Win10 22H2 WebView2 download test & offline-with-WebView2 test:** Pending clean Windows VM (Phase 7 M8).
- **Bare Win11 VM without VC++ Redistributable:** Static PE check verified zero `VCRUNTIME140.dll`, live VM test pending M8.
- **Authenticode signing & `OD-7.1` bundle ID rename:** Pending user decisions (`OD-7.1`, `OD-7.2`) / Phase 7 M6.
- **`localdev-helper.exe` `.rsrc` version resource:** Not yet embedded (reports `0.1.0` via `--version`; avoids adding a new build crate).
- **Unresolved security / release gates (NOT cleared by M1):**
  - **`HIGH-10`:** Latest independent reassessment (**M0.3.6**, `bf83e55`) returned **`FAIL`** (3 High + 5 Medium remaining).
  - **`HIGH-8`:** `PASS WITH TARGETED FOLLOW-UPS`; dangling file symlink & physical disk-full VM items pending.
  - **`M2-SEC-3`:** `OQ-4.4` same-user UAC & cross-user Over-the-Shoulder UAC (`NOT RUN`, hard v1.0 blocker).
  - **`M2.1-R1`**, **`HIGH-5`**, **`HIGH4-R3`**, **`H8-I1`**, and remaining Phase 6 `HIGH` findings (`HIGH-9`, `HIGH-11`–`HIGH-15`, `HIGH-17`, `HIGH-23`).
