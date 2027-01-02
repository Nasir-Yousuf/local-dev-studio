# LocalDev Studio

**A lightweight, reliable, data-safe Windows desktop environment for PHP and Laravel developers.**

- **Version:** `0.1.0` *(pre-release / unsigned build — preparing for controlled beta)*
- **Platform:** Windows 10 22H2 / Windows 11 (`x64`)
- **Installer Format:** Per-user NSIS (`currentUser`, no Admin required to install)
- **Status:** Phase 7 M0, M1, M4, and M7 (unsigned CI) implemented — see [PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md](./PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md)
- **License:** MIT ([LICENSE](./LICENSE)); third-party runtime terms listed in [THIRD-PARTY-LICENSES.md](./THIRD-PARTY-LICENSES.md)

---

## Overview

**LocalDev Studio** is a Windows local development stack manager built with **Rust (Edition 2024)**, **Tauri 2.13**, **React 19**, **TypeScript**, **Vite 6**, and **Tailwind CSS 4**. It prioritizes data preservation, unelevated operation, honest readiness checks, peaceful auto-port coexistence alongside Laragon/XAMPP, and strict runtime isolation — without modifying your system `PATH`. It ships a **zero-setup standalone bundle** (mere aggregation): PHP NTS x64, Composer, Mozilla `cacert.pem`, MySQL 8.4 LTS (GPLv2), and phpMyAdmin (GPLv2) are staged as separate unmodified archives, while Apache Lounge remains unbundled via guided official import.

### Implemented Features
- **First-Launch Onboarding & Data Root Discovery:** Guided 4-step setup wizard with native folder browsing, `.localdev-root.json` ownership/discovery marker, *Use existing Data Root & rescan*, and a blocking recovery banner when a configured Data Root is missing or unplugged (never silently recreates an empty folder).
- **System Doctor & Diagnostics:** Checks WebView2, Visual C++ Redistributable (`x64`), disk space, Data Root writability, path pitfalls, and non-destructive port conflicts (`80`/`3306`) with external process identification.
- **Pre-Bundled Zero-Setup Stack (Zero First-Launch Downloads):** NSIS installer stages SHA-256-verified **PHP 8.4.29 (NTS x64)**, **Composer 2.11.4**, Mozilla **`cacert.pem`**, **MySQL 8.4 LTS** (GPLv2 standalone archive — mere aggregation), and **phpMyAdmin 5.2.3** (GPLv2 standalone archive — mere aggregation) via `scripts/prepare-runtimes.ps1`. First launch auto-provisions them into `<DataRoot>` and initializes `<DataRoot>\data\mysql\default` with a CSPRNG root password in Windows Credential Manager (never overwriting existing runtimes or databases). **Apache 2.4 + `mod_fcgid` (Apache Lounge)** stays unbundled via guided official download & import.
- **Automatic Conflict-Free Port Coexistence:** Probes `127.0.0.1` ports before initializing or starting MySQL (`3306` → `3307` → …), Apache (`80` → `8080` → …), and Mail Catcher (`1025` → `1026` → …) so existing Laragon/XAMPP/Mailpit setups keep working uninterrupted, showing subtle `(auto)` hints with tooltips.
- **Guided Optional Runtime Import (Apache Lounge):** Apache 2.4 + `mod_fcgid` stays unbundled; users import an official Apache Lounge ZIP. Existing Laragon/XAMPP/system installs are detected strictly read-only.
- **Multi-PHP Apache Stack:** Apache 2.4 + `mod_fcgid` + NTS PHP (`php-cgi.exe`) with isolated per-project PHP selection, managed `php.ini` / `httpd.conf` / `my.ini` editing, backups, and config validation before apply.
- **Laravel Project Manager:** Create/import Laravel projects inside safe directory boundaries, inspect health, edit `.env` with preview/backup, run Artisan commands, browse logs, and provision local MySQL databases/users with Windows Credential Manager secret storage.
- **Local `.test` Domains & Isolated UAC Helper:** Manages Apache VirtualHosts and previews exact `hosts` diffs before launching a tiny, single-purpose, static-CRT helper (`localdev-helper.exe`) over authenticated Named Pipe IPC. Helper binary integrity and matching version are verified before elevation.
- **Process Supervision & Redacted Logging:** Lifecycle state tracking, protocol-level readiness probes (`SELECT 1` + `@@datadir` for MySQL; HTTP loopback probe for Apache), graceful MySQL shutdown, crash re-attachment, and secret-redacted structured logs.

### Out of Scope (v1.x)
- Python, Node.js, MongoDB, PostgreSQL, Redis, Nginx/Caddy, Docker/WSL2
- Bundling or re-hosting third-party Apache Lounge binaries (respects upstream policy)
- Silent automatic runtime downloads or an in-app auto-updater

---

## Tech Stack

- **Desktop & Backend:** Rust (Edition 2024), Tauri 2.13 (`plugin-dialog`, `plugin-opener`, `plugin-single-instance`), Tokio, Serde, SQLite (`rusqlite` bundled), `mysql_async` (`rustls-tls` + `ring`), `zip`, `sha2`, `uuid`, `chrono`, `thiserror`, `tracing`, `windows-sys`
- **Frontend:** React 19, TypeScript 5.7, Vite 6, Tailwind CSS 4, `lucide-react`, Vitest + Testing Library

---

## Three-Root Windows Storage Architecture

Application binaries, replaceable metadata, and user developer data are strictly separated:

| Root | Default Path | Ownership | Upgrade / Uninstall Behavior |
| :--- | :--- | :--- | :--- |
| **1. App Binaries** | `%LOCALAPPDATA%\Programs\LocalDev Studio\` | Installer (NSIS) | Replaced on upgrade; deleted on uninstall (`localdev-studio.exe`, `localdev-helper.exe`, `uninstall.exe`) |
| **2. App Metadata** | `%LOCALAPPDATA%\LocalDevStudio\` | App (replaceable) | `metadata.sqlite` + pre-migration backups + WebView2 cache; preserved on default uninstall |
| **3. User Data Root** | `C:\LocalDev\` *(user-selectable)* | **User (sacred)** | Contains `.localdev-root.json`, `runtimes\`, `data\mysql\`, `config\`, `www\`, `projects\`, `backups\`, `logs\`, `cache\`. **Never overwritten or deleted by upgrades or uninstalls.** |

Secrets (such as MySQL root/project passwords) are stored in **Windows Credential Manager**, never in SQLite or logs.

---

## Repository Layout

| Path | Description |
| :--- | :--- |
| `crates/localdev-core` | Paths, `.localdev-root.json` marker, settings validation, SQLite metadata DB, error types, redacted logging |
| `crates/localdev-win` | Windows prerequisites, port conflict inspection, Credential Manager, Job Objects/process identity, safe file helpers |
| `crates/localdev-process` | Process supervisor, lifecycle state machine, health probes, output ring buffers, re-attachment |
| `crates/localdev-runtime` | Guided archive import, staging, ZIP/PHAR verification, recovery, `.localdev-runtime.json` discovery |
| `crates/localdev-php` | PHP discovery/validation (NTS x64), managed `php.ini` editing, extension toggles, `cacert.pem` bundle |
| `crates/localdev-composer` | Composer PHAR import, config management, safe command execution |
| `crates/localdev-apache` | Apache 2.4 + `mod_fcgid` discovery, config/vhost generation, `httpd -t` validation, lifecycle |
| `crates/localdev-mysql` | MySQL 8.4 LTS discovery, instance init, `my.ini`, graceful shutdown, DB/user management, logical backups |
| `crates/localdev-domains` | RFC 2606 `.test` validation, `hosts` parser/diff/backup, Named Pipe IPC, helper version verification & UAC launcher |
| `crates/localdev-laravel` | Laravel project discovery/creation, `.env` editor/preview, Artisan runner, DB provisioning, log reader |
| `crates/localdev-helper` | Minimal standalone elevated helper binary (zero Tauri/WebView2/Tokio/SQLite/network) |
| `src-tauri/` | Tauri 2 desktop shell, IPC commands, task registry, stack orchestrator, onboarding, NSIS hooks |
| `src/` | React + TypeScript + Tailwind frontend and Vitest tests |
| `scripts/` | `prepare-helper.ps1` (static-CRT helper build + `dumpbin` gate) and `verify-release-artifacts.ps1` |
| `.github/workflows/` | `ci.yml` (PR checks) and `build-windows.yml` (manual unsigned NSIS artifact build) |

---

## Building, Testing & Packaging (Windows x64)

### Developer Prerequisites
- Windows 10/11 `x64`
- Node.js 20+ & `npm`
- Rust stable (`x86_64-pc-windows-msvc` target)
- Visual Studio C++ Build Tools (MSVC v143+ linker & Windows 10/11 SDK)

### Development
```powershell
npm install
npm run dev          # Vite frontend dev server only (preview mode, no Tauri bridge)
npm run tauri dev    # Full desktop app in dev mode
```

### Checks & Tests
```powershell
# Frontend
npm run typecheck
npm test
npm run build

# Rust
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

*(Note: `gated_real_windows_hosts_uac_smoke_test` (`OQ-4.4`) is `#[ignore]` and never runs automatically because it modifies the real Windows `hosts` file via interactive UAC.)*

### Release NSIS Installer (Unsigned)
```powershell
npm run tauri build -- --bundles nsis
```
This runs `scripts/prepare-helper.ps1` (builds `localdev-helper.exe` with `+crt-static` and verifies zero `VCRUNTIME140.dll`/`MSVCP140.dll` imports via `dumpbin`), builds `dist/` with `sourcemap: false`, compiles `localdev-studio.exe` with thin LTO, and bundles:
- `target\release\bundle\nsis\LocalDev Studio_0.1.0_x64-setup.exe`

---

## Code Signing & Verification

Free code signing is prepared via [SignPath.io](https://signpath.io/) with certificates from the [SignPath Foundation](https://signpath.org/) for tagged Windows releases. See [CODE-SIGNING.md](./CODE-SIGNING.md) for the signing policy, team roles, privacy statement, and `Get-AuthenticodeSignature` / `signtool verify /pa /v` + `SHA256SUMS.txt` verification steps.

---

## Current Beta Status & Known Limitations

LocalDev Studio is **not yet production-ready or publicly code-signed**. Key open items before a broad public `v1.0` release:
- **Unsigned binaries:** `localdev-studio.exe`, `localdev-helper.exe`, and the NSIS installer are currently `NotSigned` (SmartScreen/UAC will show *Unknown Publisher* until Phase 7 M6 code signing is configured).
- **Pending Phase 7 milestones:** **M5** (safe uninstall active-service gate & managed `hosts` cleanup reminder) and **M8** (14-scenario clean Windows 10/11 VM test matrix, including bare-VM WebView2/VC++/Unicode/spaces/upgrade/uninstall).
- **Pending security/verification carry-forwards:** Live `M2-SEC-3` (`OQ-4.4` same-user & cross-user Over-the-Shoulder UAC), `M2.1-R1` (ancestor/Authenticode helper hardening in M6), `HIGH-5` (helper transitive dependency decoupling), and remaining Phase 6 `HIGH` items tracked in [PHASE-7-M0-PACKAGING-BASELINE-AND-DECISIONS.md](./PHASE-7-M0-PACKAGING-BASELINE-AND-DECISIONS.md) and [PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md](./PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md).
- **No auto-updater:** Deferred until post-v1.0.
- **No guided cross-drive Data Root move yet:** Existing Data Roots can be located and reconnected via onboarding (*Use existing Data Root & rescan*), while moving files between drives remains manual.

---

## Documentation Index

| Document | Purpose |
| :--- | :--- |
| [PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md](./PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md) | Live status of packaging, helper, installer, onboarding, signing, CI/CD, and VM release gates |
| [PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md](./PHASE-7-WINDOWS-DIRECTORY-STRATEGY.md) | Three-root storage layout, ownership, upgrade/uninstall preservation, and recovery rules |
| [PHASE-7-M1-WINDOWS-INSTALLER-IMPLEMENTATION-REPORT.md](./PHASE-7-M1-WINDOWS-INSTALLER-IMPLEMENTATION-REPORT.md) | NSIS `currentUser` packaging, static-CRT helper sidecar, and live install/uninstall verification |
| [PHASE-7-M7-CICD-AND-RELEASE-VERIFICATION-REPORT.md](./PHASE-7-M7-CICD-AND-RELEASE-VERIFICATION-REPORT.md) | GitHub Actions PR CI, manual unsigned build workflow, and checksum/metadata script |
| [PHASE-6-M0-HELPER-IPC-ADR.md](./PHASE-6-M0-HELPER-IPC-ADR.md) | Option B authenticated Named Pipe IPC architecture for `localdev-helper.exe` |
| [REQUIREMENTS.md](./REQUIREMENTS.md) | Product vision, scope boundaries, modules, and NFRs |
| [ARCHITECTURE.md](./ARCHITECTURE.md) | System architecture, workspace layout, SQLite schema, lifecycle, IPC |
| [SECURITY.md](./SECURITY.md) | Threat model, ACLs, zero-shell policy, credential handling, archive safety |
| [DATA-SAFETY.md](./DATA-SAFETY.md) | Safety invariants, MySQL protection, rollback, hosts safety, recovery |
| [RUNTIME-DISTRIBUTIONS.md](./RUNTIME-DISTRIBUTIONS.md) | Official sources, TS vs NTS, `mod_fcgid`, licensing, and verification strategy |
| [TESTING-STRATEGY.md](./TESTING-STRATEGY.md) | Automated, integration, UAC/hosts, and upgrade/uninstall test strategy |
| [TECHNICAL-DECISIONS.md](./TECHNICAL-DECISIONS.md) | Architecture Decision Records (ADRs) and historical design rationale |
| [ROADMAP.md](./ROADMAP.md) | Overall phased roadmap (Phases 0–7) |
| [THIRD-PARTY-LICENSES.md](./THIRD-PARTY-LICENSES.md) | Third-party component and runtime licensing notes |
