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

## Phase 1 — Core Foundation & Safety Skeleton *(Complete & Natively Verified — Ready for Phase 2 Approval)*
- **Goal:** Working Tauri 2 + React + TS + Rust workspace skeleton with SQLite metadata, strict IPC, structured logging, secret storage, and physical directory layout — zero runtime downloads yet.
- **Completed & Verified (2026-12-28):**
  - [x] Git repository initialized with incremental Conventional Commits.
  - [x] MIT `LICENSE` and separate `THIRD-PARTY-LICENSES.md` added (OQ-1).
  - [x] `crates/localdev-core`: typed errors/DTOs, strict storage separation (`<DataRoot>` outside AppData), validated settings (`deny_unknown_fields`), secret redactor, SQLite metadata store (`rusqlite` bundled, WAL, migrations, `VACUUM INTO` backup), redacted daily rolling JSONL `tracing` logger & bounded tail reader (**17/17 tests passing, clippy clean**).
  - [x] `crates/localdev-win`: WebView2 & VC++ Redistributable checks, Rust MSVC & VS C++ Build Tools detector with official Microsoft link (OQ-8), disk space & write probe, `GetExtendedTcpTable` read-only port conflict detector with `8080`/`3307` suggestions (OQ-5), Windows Credential Manager wrapper (**6/6 real Win32 tests passing, clippy clean**).
  - [x] React 19 + TypeScript + Vite + Tailwind v4 compact UI shell (Doctor, Port Conflicts with confirmation modal, App Logs, Settings) (**typecheck clean, 2/2 Vitest tests passing, production build succeeded**).
  - [x] `src-tauri/` scaffolded with strict CSP, minimal capability ACLs, single-instance guard, allow-listed external URL opener, and typed IPC handlers (JSON configs validated).
  - [x] Windows application icons generated and wired into `tauri.conf.json` (`32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.png`, multi-frame `icon.ico`).
  - [x] All 8 `npm audit` dev-dependency vulnerabilities resolved (`vitest` → `5.1.2`, `jsdom` → `31.3.0`; **0 vulnerabilities**).
  - [x] Rust workspace formatting verified (`cargo fmt --all -- --check` clean).
  - [x] **Visual Studio Community 2026 (`18.13.2`) MSVC Build Tools (`14.52.37025`) + Windows 11 SDK (`10.0.26100.0`) verified**; Rust default switched to `stable-x86_64-pc-windows-msvc` (`1.99.1`).
  - [x] `src-tauri` integrated into root `Cargo.toml` workspace; `cargo test --workspace` (**23/23 passed**) and `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**) passed under MSVC.
  - [x] `npm run tauri build -- --no-bundle` succeeded (`target\release\localdev-studio.exe`, **12.11 MB**, static WebView2).
  - [x] Native desktop smoke test passed: launched cleanly (**41.4 MB** RAM), single-instance guard blocked second launch (`ExitCode=0`), SQLite + JSONL logs created, graceful close succeeded.
- **Minor Follow-Up Items (Non-Blocking):**
  - [ ] Rename bundle identifier from `com.localdevstudio.app` to `com.localdevstudio.desktop` before Phase 7 bundling.
  - [ ] Move `"LocalDev Studio started"` log into Tauri `.setup()` so a blocked second launch doesn't emit a startup line.
  - [ ] Add `localdev-win` owner-only NTFS DACL temp-file helper (paired with MySQL `--defaults-extra-file` in Phase 3E).
- **Exit Gate:** Native MSVC `src-tauri` binary compiles, opens cleanly, Doctor displays live WebView2/VC++/MSVC/Laragon port conflicts (`80`/`3306`/`8000`) inside WebView2, and redaction + settings persistence work end-to-end in the desktop window.

---

## Phase 2 — Process Supervision & Diagnostics *(Complete & Verified — Pending Phase 3 Approval)*
- **Goal:** Battle-tested Windows process lifecycle engine before wiring real servers.
- **Completed & Verified (2026-12-28 — see [PHASE-2-VERIFICATION.md](./docs/archive/PHASE-2-VERIFICATION.md)):**
  - [x] `localdev-win/src/process.rs`: `ProcessIdentity` (PID + creation timestamp + normalized exe path), PID-reuse-safe `verify_process_identity` & `terminate_verified_process`, RAII `JobObject` (`kill_on_close` configurable), `signal_named_event`, `CREATE_NO_WINDOW`.
  - [x] `localdev-process` crate: explicit 9-state machine, strict `ProcessSpec` validation, `RestartPolicy` (`Never`/`OnFailure`/`Always`), `ShutdownStrategy` (`StandardClose`/`StdinLine`/`NamedEvent`/`GracefulCommand`), `allow_force_kill_on_timeout`, decoupled `HealthEvaluator` (`ProcessAlive`/`TcpPort`/`HttpGet`), bounded redacted stdout/stderr capture, per-process async operation locks, cancellation tokens.
  - [x] **11/11 real child-process integration tests** (`tests/real_process.rs` using `proc-fixture`), **47/47 total Rust tests**, **0 Clippy warnings**, **4/4 Vitest tests**.
  - [x] Typed Tauri IPC (`process_list`, `process_get_diagnostics`, `process_start`, `process_stop`, `process_restart`, `process_clear_output`) and compact **Processes** Diagnostics UI view.
- **Deferred / Follow-Up:**
  - [ ] Live Tauri event push streaming, diagnostic `.zip` export, and SQLite PID re-attachment (pair with real Apache/MySQL integration in Phase 3).
- **Exit Gate:** Met — all real child-process lifecycle, Job Object orphan cleanup, graceful timeout safety, health probe, port conflict, and cancellation tests pass.

---

## Phase 3 — Runtime Managers (PHP, Composer, Apache, MySQL)
- **Goal:** Install, configure, verify, start, and gracefully stop real runtimes with real health checks.
- **Suggested Sub-Order:**
  1. **3A — `localdev-runtime` (Foundation) — COMPLETE & VERIFIED (2026-12-28, see [PHASE-3A-VERIFICATION.md](./docs/archive/PHASE-3A-VERIFICATION.md)):** SQLite Migration V2, structured runtime metadata, guided official vendor pages (no scraping/hotlinking), read-only Downloads scanner, magic-byte & SHA-256/SHA-384 verification, honest `.asc`/`.sig` inspection, hardened Zip Slip/symlink/bomb-proof extraction, atomic staging promotion, interrupted-import recovery, disk marker rediscovery, safe managed-only removal, Tauri dialog/IPC, compact Runtimes UI (**61/61 Rust tests, 0 Clippy warnings, 5/5 Vitest**). Pending for later sub-phases: pinned-key PGP/OpenSSL signature verification & CA bundle provisioning.
  2. **3B — `localdev-php` — COMPLETE & VERIFIED (2026-12-28, see [PHASE-3B-VERIFICATION.md](./docs/archive/PHASE-3B-VERIFICATION.md)):** Read-only external PHP discovery (XAMPP 8.2.12 / Laragon 8.3.37 / PATH), managed probing, TS vs NTS & x64 & VC++ validation, 15-extension Laravel matrix, PE header DLL compatibility check, line-preserving `php.ini` manager with backup/real-`php.exe`-validate/rollback, app-scoped reversible CLI selection (`PATH` untouched) exposing `PhpCliSelection` for Phase 3C, Tauri IPC, compact PHP Installations UI (**67/67 Rust tests, 0 Clippy warnings, 6/6 Vitest**). Live PHP 8.4/8.5 NTS archive import test awaits explicit user approval to download.
  3. **3C — `localdev-composer` — COMPLETE & VERIFIED (2026-12-28, see [PHASE-3C-VERIFICATION.md](./docs/archive/PHASE-3C-VERIFICATION.md)):** Explicit `ComposerState` enum, PHAR magic validation, SHA-384 checksum + optional OpenSSL `.sig` verification (user-supplied official PEM key from `composer.github.io/pubkeys.html`; zero invented keys), isolated staging/atomic promotion/non-overwrite install, reversible version selection (`PATH` untouched), reuse of `localdev-php::get_composer_php_context()`, shell-free typed execution engine (`version`, `diagnose`, `validate`, `install`, `update`, `require`, `remove`, `dump-autoload`, `clear-cache`) with project/package guards, timeouts, cancellation, bounded redacted output, isolated managed `config.json` with backup/rollback, Tauri IPC & compact Composer Manager UI (**79/79 Rust tests, 0 Clippy warnings, 7/7 Vitest, production Vite build**). Real host `composer.phar` (`2.8.12`/`2.10.3`) tested read-only across PHP `8.2.12`/`8.3.37` (caught Windows `\\?\` verbatim-path issue in `php.exe`). Remote downloads/auto-updates intentionally excluded pending explicit user approval.
  4. **3D — `localdev-apache` — COMPLETE & VERIFIED (2026-12-28, see [PHASE-3D-VERIFICATION.md](./docs/archive/PHASE-3D-VERIFICATION.md)):** Read-only external detection (Laragon Apache `2.4.71` VS18 / XAMPP Apache `2.4.58` VS17) & managed discovery, PE x64 module & core DLL checks, isolated `<DataRoot>\config\apache\httpd.conf` + `fcgid.conf` with backup/real-`httpd.exe -t`/atomic promotion/rollback, document-root boundary guards (no `<DataRoot>`, no directory listing, no `phpinfo`), strict PHP NTS x64 + `php-cgi.exe` + `mod_fcgid` gate (refuses TS builds; `FcgidMaxRequestsPerProcess == PHP_FCGI_MAX_REQUESTS`), Win32 `ap<pid>_shutdown` graceful stop + Job Object containment + real HTTP `GET /__localdev_health` probe, safe reload (`-t` → stop → start), bounded secret-redacted log reader, Tauri IPC & compact Apache Manager UI (**88/88 Rust tests, 0 Clippy warnings, 8/8 Vitest, production Vite build**). Real HTTP PHP FastCGI execution test awaits explicit user approval to download a PHP NTS x64 archive (host PHP builds are TS).
  5. **3E — `localdev-mysql` — COMPLETE & VERIFIED (2026-12-28, see [PHASE-3E-VERIFICATION.md](./docs/archive/PHASE-3E-VERIFICATION.md)):** `localdev-win` owner-only NTFS `SecureTempFile` (explicit user-SID protected DACL, `CREATE_NEW`, no reparse points, zero-overwrite `Drop`), `DatabaseEngine` boundary (MySQL 8.4 LTS supported; XAMPP MariaDB classified read-only/unsupported), minimal init config (`basedir`/`datadir`/`tmpdir` only), strict non-empty & interrupted-init & LTS-series guards, Credential Manager root password storage, isolated `my.ini` + real `mysqld.exe --validate-config` + backup/rollback, non-force-kill supervision (`kill_on_job_close: false`, `allow_force_kill_on_timeout: false`, `mysqladmin shutdown`), `mysql_async 0.37.1` TLS (`rustls`/`ring`) + `@@datadir` identity verification, DB/table/user administration with system-DB protection, verified `mysqldump` logical backup & SHA-256-checked restore, Tauri IPC & compact MySQL Manager UI (**100/100 Rust tests, 0 Clippy warnings, 9/9 Vitest, production Vite build**). Real end-to-end MySQL 8.4.3 lifecycle/backup/restore verified strictly read-only against host Laragon binaries in isolated temp dirs (caught `rustls` SAN mismatch & `Healthy -> Stopped` transition bugs!).
  6. **3F — Stack Readiness, VirtualHost Engine & Cross-Service Integration — COMPLETE & VERIFIED (2026-12-28, see [PHASE-3F-VERIFICATION.md](./docs/archive/PHASE-3F-VERIFICATION.md)):** Managed CA bundle (`cacert.pem`) import & `php.ini` (`curl.cainfo`/`openssl.cafile`) wiring, guarded `ComposerAction::CreateProject` (refuses non-empty dirs & `<DataRoot>`), Apache VirtualHost engine (`crates/localdev-apache/src/vhost.rs`, default `<VirtualHost>` fix preventing `localhost`/health hijack, `httpd.exe -t/-S` validation & rollback, SQLite `virtual_hosts` persistence, zero `hosts` edits), MySQL user-management IPC & UI (loopback-only, DB-scoped, real restricted-user verification), SQLite Migration V3 & safe process identity persistence/recovery (`crates/localdev-process/src/recovery.rs`), ordered cross-service stack orchestrator (`src-tauri/src/orchestrator.rs`: MySQL→Apache start, Apache→MySQL graceful stop, Exit Safety modal), updated Dashboard & feature UIs, end-to-end cross-service canary-password security test, and **live `Apache 2.4.71 VS18 → mod_fcgid 2.3.10 VS18 → PHP 8.4.29 NTS → HTTP` verification + 6 failure/safety checks** (**117 passed, 0 failed, 0 ignored; 0 Clippy warnings; 9/9 Vitest; production Vite build**).
- **Exit Gate:** Real-binary integration tests pass for PHP, Composer, Apache + multi-PHP `mod_fcgid`, and MySQL 8.4 LTS (including Laragon coexistence on alternate ports and canary-secret non-leakage scan!).

---

## Phase 4 — Local Domain Manager & Elevated UAC Helper *(Automated Complete — Real `hosts` Smoke Test Gated Under `OQ-4.4`)*
- **Goal:** Safe `.test` domains linked to Apache VirtualHosts and managed Windows `hosts` entries.
- **Completed & Verified (2026-12-29 — see [PHASE-4-VERIFICATION.md](./docs/archive/PHASE-4-VERIFICATION.md)):**
  - [x] `localdev-domains` crate: strict RFC 2606 `.test` validator, lossless byte/BOM/CRLF/LF/legacy-ANSI `hosts` parser & managed-block diff codec, duplicate/conflict detector, backup catalog (`<DataRoot>\backups\hosts\`), DNS/HTTP loopback probe, `ShellExecuteExW("runas")` client.
  - [x] SQLite Migration V4 (`VACUUM INTO` backup) extending `virtual_hosts` (`include_ipv6`, `desired_hosts_sync`, `last_hosts_hash`, `last_synced_at`, `last_error`) + `ErrorCode::{PermissionDenied, ElevationCancelled, Conflict}`.
  - [x] `localdev-helper` standalone minimal binary (`1.98 MB` release — zero Tauri/WebView2/Tokio/SQLite/network): independent re-validation, request SHA-256 binding, reparse-point refusal, TOCTOU hash guard, sibling `hosts.localdev.last.bak`, atomic `MoveFileExW` replacement, `ipconfig.exe /flushdns`.
  - [x] 9 typed Tauri IPC commands + compact **Local Domains** UI with mandatory UAC checkbox diff modal, conflict blocking, effective port display, optional hosts removal on disable, and backup restore preview.
  - [x] **131 Rust tests passed, 0 failed, 1 gated (`OQ-4.4`); 0 Clippy warnings across 11 crates; 11/11 Vitest; release builds passed.**
  - [ ] **Gated (`OQ-4.4`):** Real interactive Windows UAC / `hosts` smoke test (`localdev-phase4-smoke.test` add + remove with hash restore) awaiting separate explicit approval.

---

## Phase 5 — Laravel Project Manager *(Automated Complete — Live Packagist & `OQ-4.4` Gated)*
- **Goal:** Complete day-to-day Laravel developer workflow.
- **Completed & Verified (2026-12-29 — see [PHASE-5-VERIFICATION.md](./docs/archive/PHASE-5-VERIFICATION.md)):**
  - [x] **M0:** Unified `<DataRoot>\projects` boundary & junction refusal, fail-closed Apache FastCGI & PHP/`.env` denial, Composer `env_clear()` + Job Object + cancel tokens, MySQL 8.4 32-char username limit, 13-variant `ErrorCode` sync ([PHASE-5-M0-VERIFICATION.md](./docs/archive/PHASE-5-M0-VERIFICATION.md)).
  - [x] **M1:** SQLite Migration V5 (`VACUUM INTO` V4 backup, case-insensitive `canonical_root_key`), `ProjectDbRow` CRUD, concurrency-safe `TaskRegistry` + `task_list`/`task_cancel` IPC ([PHASE-5-M1-VERIFICATION.md](./docs/archive/PHASE-5-M1-VERIFICATION.md)).
  - [x] **M2:** `crates/localdev-laravel` (pure Rust) — read-only discovery, semver/extension/FastCGI compatibility engine, line-preserving `.env` editor (masking/TOCTOU/backup/rollback), bounded redacted log reader ([PHASE-5-M2-VERIFICATION.md](./docs/archive/PHASE-5-M2-VERIFICATION.md)).
  - [x] **M3:** Guarded project creation wrapper, allow-listed Artisan runner (`key:generate` & `db:seed` gated by explicit confirmation), scoped MySQL 8.4 provisioning with Windows Credential Manager storage ([PHASE-5-M3-VERIFICATION.md](./docs/archive/PHASE-5-M3-VERIFICATION.md)).
  - [x] **M4:** `src-tauri/src/projects_ipc.rs` (22 typed IPC commands; **107** total), shared Apache VirtualHost sync, Phase 4 `.test` domain integration, narrow Open Folder & argv-only Terminal helpers ([PHASE-5-M4-VERIFICATION.md](./docs/archive/PHASE-5-M4-VERIFICATION.md)).
  - [x] **M5:** Modular React `src/features/projects/` UI — dashboard, 3-step creation wizard, read-only import modal, tabbed detail view, masked `.env` editor, live `TaskDrawer` ([PHASE-5-M5-VERIFICATION.md](./docs/archive/PHASE-5-M5-VERIFICATION.md)).
  - [x] **M6:** End-to-end lifecycle & canary secret scan (`src-tauri/tests/projects_e2e.rs`), full regression suite (**161 Rust passed, 0 failed, 1 ignored; 0 Clippy warnings across 12 crates; 18/18 Vitest; Vite production build; release `localdev-studio.exe` `22.95 MiB` & `localdev-helper.exe` `1.98 MiB`**).
  - [ ] **Gated (requires separate approval):** Live Packagist `composer create-project laravel/laravel` E2E test and Phase 4 interactive Windows `hosts`/UAC smoke test (`OQ-4.4`).
- **Deferred from Phase 5:** `php artisan serve` dual mode (shared Apache VirtualHost is the approved architecture), per-project `php.ini` copies, domain aliases, custom shell/Artisan commands, project deletion.
- **Exit Gate:** Automated E2E, security, canary redaction, real Apache/PHP/Composer/MySQL checks, and release builds passed; live Packagist scaffold & `OQ-4.4` await explicit user approval.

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
