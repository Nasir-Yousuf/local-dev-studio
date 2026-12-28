# LocalDev Studio — Phased Development Roadmap

**Document Status:** Draft v1.0 (Initial Planning Phase — Pending Review)  
**Date:** 2026-12-28

We build **LocalDev Studio** in controlled, verifiable phases. Each phase ends with a **Stop & Review Gate** before moving forward. No phase should pile unverified complexity onto an unstable foundation.

---

## Phase Overview

```mermaid
flowchart LR
    P0["Phase 0\nPlanning & Env\n(CURRENT)"] --> P1["Phase 1\nCore Foundation\n& Safety Skeleton"]
    P1 --> P2["Phase 2\nProcess Engine\n& Diagnostics"]
    P2 --> P3["Phase 3\nRuntime Managers\n(PHP/Apache/MySQL/Composer)"]
    P3 --> P4["Phase 4\nLocal Domains\n& UAC Helper"]
    P4 --> P5["Phase 5\nLaravel Project\nManager"]
    P5 --> P6["Phase 6\nBackup, Recovery\n& UI Polish"]
    P6 --> P7["Phase 7\nPackaging, Signing\n& Beta Release"]
```

---

## Phase 0 — Research, Architecture & Environment Readiness *(Current Phase)*
- **Status:** Documentation ready for review. **No code or binaries yet.**
- **Deliverables:**
  - All 9 planning documents (`REQUIREMENTS.md`, `ARCHITECTURE.md`, `SECURITY.md`, `DATA-SAFETY.md`, `RUNTIME-DISTRIBUTIONS.md`, `TESTING-STRATEGY.md`, `ROADMAP.md`, `TECHNICAL-DECISIONS.md`, `README.md`).
  - Host environment baseline audit completed.
- **Exit Gate (Before Phase 1 Starts):**
  - [ ] Planning documents reviewed and approved.
  - [ ] Open questions OQ-1 (license), OQ-2 (download UX for MySQL/Apache Lounge), OQ-5 (default conflict ports) decided.
  - [ ] Dev machine Rust default switched to `stable-x86_64-pc-windows-msvc` and MSVC linker (`cl.exe`/`link.exe`/VS Build Tools) verified working.

---

## Phase 1 — Core Foundation & Safety Skeleton
- **Goal:** Working Tauri 2 + React + TS + Rust workspace skeleton with SQLite metadata, strict IPC, structured logging, secret storage, and physical directory layout — zero runtime downloads yet.
- **Deliverables:**
  - Cargo workspace (`localdev-core`, `localdev-win`, shell `src-tauri`) with `edition = "2024"`, strict `clippy` config, and `rust-toolchain.toml`.
  - React + Vite + Tailwind v4 compact app shell (Dashboard, Logs, Settings placeholders — minimal, functional navigation).
  - SQLite metadata repository (`rusqlite` bundled, WAL, versioned migrations, `VACUUM INTO` backup).
  - Directory layout manager (`<DataRoot>` initialization with space/permission/disk checks).
  - Structured `tracing` daily rolling JSONL logs + centralized secret redaction layer.
  - `localdev-win`: VC++ Redistributable check, WebView2 check, Windows Credential Manager wrapper, owner-only NTFS DACL helper, TCP port/PID owner inspector.
  - System Readiness / **Doctor** screen wired to real backend checks.
  - Tauri 2 capability ACLs & strict CSP; single-instance lock.
- **Exit Gate:** App builds cleanly with MSVC, passes unit tests, Doctor accurately reports host VC++/WebView2/Laragon port conflicts (`80`/`3306`/`8000`), and redaction tests pass.

---

## Phase 2 — Process Supervision & Logs Engine
- **Goal:** Battle-tested Windows process lifecycle engine before wiring real servers.
- **Deliverables:**
  - `localdev-process` crate: service state machine, `CREATE_NO_WINDOW`, Win32 Job Objects (separate policies for Apache vs MySQL vs CLI tasks), cancellation tokens, timeouts, crash watcher, stale-PID-safe re-attachment.
  - Operation locks (prevent concurrent start/stop/reconfigure races).
  - Live log tailer with bounded ring buffer + streaming events + diagnostic `.zip` export (redacted).
  - Port conflict inspector UI in Dashboard/Diagnostics.
- **Exit Gate:** All Layer 2 process-fixture tests pass (graceful stop, timeout without kill, crash detection, cancel kills child tree, recycled PID rejection, port conflict detection).

---

## Phase 3 — Runtime Managers (PHP, Composer, Apache, MySQL)
- **Goal:** Install, configure, verify, start, and gracefully stop real runtimes with real health checks.
- **Suggested Sub-Order:**
  1. **3A — `localdev-runtime` (Foundation):** Manifest model, `reqwest` (`rustls-tls-native-roots`) resumable downloader, SHA-256/SHA-384 + GPG/OpenSSL signature verification, safe Zip Slip/bomb-proof extractor, staging → atomic promotion, CA bundle provisioning, local ZIP import flow.
  2. **3B — `localdev-php`:** Discover managed + read-only external PHP (`c:\xampp\php`), install PHP 8.3/8.4/8.5 NTS, isolated `php.ini` editor (comments preserved + backup + rollback), extension toggler with `.dll` + `php -m` check, default CLI version shim, verification check.
  3. **3C — `localdev-composer`:** Official installer + SHA-384 + OpenSSL `.sig` verification, explicit-PHP invocation, PHP compat pre-flight, curated typed runner with streaming logs & cancellation.
  4. **3D — `localdev-apache`:** Apache 2.4 + `mod_fcgid` setup, base `httpd.conf` + `custom/` separation, `httpd -t` preflight & rollback, `ap<pid>_shutdown` graceful stop, HTTP readiness probe, error log diagnostics.
  5. **3E — `localdev-mysql`:** MySQL 8.4 LTS (default) & 9.7 LTS setup, empty-dir init guard + `.localdev-instance.json`, Credential Manager root password, `--defaults-extra-file` owner-only `.cnf`, `--validate-config` preflight, real `SELECT 1` + `@@datadir` readiness check, `mysqladmin shutdown` (60 s grace, NO force-kill), DB & least-privilege user management.
- **Exit Gate:** Real-binary integration tests pass for PHP, Composer, Apache + multi-PHP `mod_fcgid`, and MySQL 8.4 LTS (including Laragon coexistence on alternate ports and canary-secret non-leakage scan!).

---

## Phase 4 — Local Domain Manager & Elevated UAC Helper
- **Goal:** Safe `.test` domains linked to Apache VirtualHosts and managed Windows `hosts` entries.
- **Deliverables:**
  - `localdev-domains` crate: strict `.test` validator, managed marker-block `hosts` parser/diff builder, backup catalog.
  - `localdev-helper` standalone minimal binary: independent re-validation, atomic write, DNS flush, zero extra capabilities.
  - UI diff preview & explicit confirmation modal before invoking UAC `runas`.
  - VirtualHost creation/editing linked to per-project PHP version (`PHPRC` + `FcgidWrapper`).
  - Restore previous `hosts` backup flow.
- **Exit Gate:** Fuzz/negative helper tests pass; real Windows UAC test confirms single prompt, user entries untouched, cancel fails safely, and `http://<name>.test` resolves & serves concurrently across two PHP versions.

---

## Phase 5 — Laravel Project Manager
- **Goal:** Complete day-to-day Laravel developer workflow.
- **Deliverables:**
  - `localdev-laravel` crate: scaffold Laravel 12/13 (empty-folder guard), read-only import of existing projects, unregister (never deletes files/DB).
  - Line-preserving `.env` editor with timestamped backup and secret masking.
  - Curated typed Artisan runner (`key:generate`, `migrate`, `migrate:status`, `db:seed` with confirmation, cache clears, `route:list`, `storage:link`, `about`) using project-specific PHP.
  - One-click DB + least-privilege user provisioning wired into `.env` (with user preview/approval).
  - Dual serve modes: Apache VirtualHost (default/recommended) and built-in `php artisan serve` (with Windows single-threaded note).
- **Exit Gate:** Real E2E test creates a brand-new Laravel project, provisions MySQL DB, migrates, configures `*.test`, and serves `HTTP 200` with verified DB query.

---

## Phase 6 — Backup, Recovery & UX Polish
- **Goal:** Rock-solid data protection workflows and crisp, compact Laragon-inspired UI polish.
- **Deliverables:**
  - Verified `mysqldump` backups (SHA-256, optional gzip, completion marker check, retention helper).
  - Safe restore with mandatory SHA-256 check + automatic pre-restore backup.
  - **"Rescan Data Root"** recovery utility to rebuild SQLite metadata if ever lost.
  - System tray integration (quick start/stop all, open dashboard, graceful quit flow warning if services busy).
  - Compact UI refinement: keyboard shortcuts, consistent spacing/typography, clear empty states, light/dark theme, zero decorative bloat.
- **Exit Gate:** Backup/restore round-trip (with UTF-8 `utf8mb4`, triggers, routines) passes; crash recovery & metadata rescan tests pass; usability walkthrough completed.

---

## Phase 7 — Packaging, Code Signing, Upgrade QA & Public Beta
- **Goal:** Production-quality installer safe for everyday developer machines.
- **Deliverables:**
  - Tauri 2 NSIS `currentUser` installer with custom data-preservation notice hook.
  - Authenticode code signing pipeline for `LocalDev Studio.exe`, `localdev-helper.exe`, and installer.
  - Optional Tauri signed auto-updater (if approved under OQ-6).
  - Full Layer 6 VM / Windows Sandbox test matrix (Windows 10 22H2 & Windows 11): fresh install, upgrade `vN → vN+1`, uninstall (unchecked & checked *"Delete app data"*).
  - User documentation, troubleshooting guide, and Defender exclusion guide.
- **Exit Gate:** Zero critical/high bugs, `cargo audit` clean, full release checklist green, beta testers confirm daily usability alongside or replacing Laragon.

---

## Post-v1.0 Candidate Ideas (Deferred)
- Local HTTPS (`https://*.test`) with explicit opt-in Root CA management.
- Nginx / Caddy alternative web server module.
- Mailpit / local mail catcher for Laravel email testing.
- Scheduled automated DB backups.
- Optional portable mode.
