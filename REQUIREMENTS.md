# LocalDev Studio — Product & Technical Requirements

**Document Status:** Draft v1.0 (Initial Planning Phase — Pending Review)  
**Target Platform:** Windows 10 (22H2+) / Windows 11 (x64)  
**Date:** 2026-12-28

---

## 1. Product Vision

**LocalDev Studio** is a production-grade, lightweight Windows desktop application for PHP and Laravel developers, inspired by Laragon's practical usability while prioritizing **reliability, explicit safety guarantees, runtime isolation, real health verification, and long-term maintainability**.

It is **not** a UI prototype, demo, or multi-language kitchen sink. Developers must be able to depend on LocalDev Studio daily without risking their source code, databases, or system configuration.

---

## 2. Scope Boundaries

### 2.1 In Scope (Initial Product — v1.x)

- **PHP** (multiple isolated NTS versions, `php.ini` management, extension toggling, version switching, verification)
- **MySQL** (Community Server LTS management, safe initialization, real readiness checks, DB/user management, backup/restore, strict data protection)
- **Apache HTTP Server** (Windows x64 + `mod_fcgid` FastCGI integration with NTS PHP, virtual hosts, port/health checks, diagnostics)
- **Composer** (detection, verified installation, PHP compatibility checks, safe command execution)
- **Laravel** (project creation, per-project PHP selection, Composer install, `.env` editing, `key:generate`, DB setup, migrations, run/stop)
- **Local Domains** (`*.test` virtual hosts, safe Windows `hosts` file management with explicit confirmation and minimal UAC elevation)
- **Logs & Diagnostics** (app logs, runtime/task logs, Apache/MySQL/PHP error logs, port conflict inspection, config validation)

### 2.2 Explicitly Out of Scope (v1.x)

Do **not** design or implement support for the following in the initial release:

- Python
- Node.js / npm / Bun / nvm (note: Node.js is only a *build-time* tool for compiling LocalDev Studio's own frontend, not a managed runtime)
- MongoDB
- PostgreSQL
- Redis / Memcached
- Nginx / Caddy (possible future plugin/ADR after Apache is rock-solid)
- Docker / WSL2 orchestration
- Local TLS / auto-signed HTTPS CA (evaluated as a post-v1.0 enhancement — see Open Questions in [TECHNICAL-DECISIONS.md](./TECHNICAL-DECISIONS.md))
- Cloud deployment, tunneling (ngrok/expose), or team sync features
- Unrelated languages/runtimes (Go, Ruby, Java, etc.)

---

## 3. Target Users

1. **Solo PHP/Laravel developers on Windows** migrating from XAMPP or Laragon who need predictable PHP version switching and zero corrupted MySQL databases.
2. **Contractors/agencies** juggling multiple Laravel 12/13 (and legacy PHP 8.2/8.3) projects on one machine simultaneously.
3. **Developers co-existing with existing tools** (e.g., an already-installed Laragon, XAMPP, or system MySQL/IIS) who need clear port conflict detection and non-destructive isolation.

---

## 4. Host Environment Baseline (Observed on 2026-12-28)

The current development workstation demonstrates real-world conditions LocalDev Studio **must** handle cleanly from day one:

| Component | Observed Value | Implication |
| :--- | :--- | :--- |
| OS | Windows 11 Pro 64-bit (Build 26300) | Primary dev/test OS |
| Rust | `rustc 1.100.0`, `cargo 1.100.0`, `rustup 1.29.3` | Supports Edition 2024 |
| Default Rust Target | `stable-x86_64-pc-windows-gnu` (active!) | **Action required:** switch to `stable-x86_64-pc-windows-msvc` for Tauri 2 ([ADR-001](./TECHNICAL-DECISIONS.md#adr-001)) |
| MSVC Toolchain | `stable-x86_64-pc-windows-msvc` installed in rustup; `vswhere.exe` / `cl.exe` / `link.exe` not on `PATH` | Verify Visual Studio Build Tools & C++ workload before Phase 1 |
| WebView2 Runtime | `159.0.4402.78` | Already present on host |
| VC++ Redistributable (x64) | `v14.51.36247.00` (Major 14, Minor 51) | Satisfies VS16, VS17, and VS18 runtimes |
| Node.js / npm | `v24.21.0` / `11.19.0` | Frontend build toolchain ready |
| Git | `2.55.0.windows.5` | Ready |
| Existing PHP | `c:\xampp\php\php.exe` (8.2.12 ZTS VS16 x64) | Must be detected optionally, never altered |
| Existing Composer | `C:\ProgramData\ComposerSetup\bin\composer.bat` (2.8.12) | Must be detected optionally, never altered |
| Active Port `80` | `C:\laragon\bin\apache\httpd-2.4.71-261112-Win64-VS18\bin\httpd.exe` | Real port conflict on `80`! |
| Active Port `3306` | `C:\laragon\bin\mysql\mysql-8.4.3-winx64\bin\mysqld.exe` | Real port conflict on `3306`! |
| Active Port `8000` | `c:\xampp\php\php.exe` | Real port conflict on `8000`! |
| Packaging Tools | `makensis` / `wix` not on `PATH` | Tauri CLI downloads NSIS on build |
| Free Disk | `C:` 84.7 GB, `D:` 42.4 GB | Sufficient for dev + integration tests |

---

## 5. Functional Requirements

### Module A — Dashboard
- **FR-A1:** Display real-time state for PHP (default CLI version), MySQL, and Apache: `Stopped`, `Starting`, `Healthy`, `Degraded`, `Stopping`, `Crashed`, `ExternalConflict`, `NotInstalled`.
- **FR-A2:** Provide single-click Start / Stop / Restart controls for Apache and MySQL, plus "Stop All" with graceful shutdown ordering (Apache first, then MySQL).
- **FR-A3:** Show bound host/port per service and highlight external conflicts with owning PID, process name, and path (read-only inspection).
- **FR-A4:** Show list of registered/active Laravel projects with quick actions (Open in browser, Open folder, View logs, Start/Stop).
- **FR-A5:** Surface recent errors, pending tasks (downloads/installs/backups), and quick links to Logs & Diagnostics.

### Module B — PHP Manager
- **FR-B1:** Discover LocalDev-managed PHP installations under `<DataRoot>\runtimes\php\*`.
- **FR-B2:** Optionally detect external PHP installations (e.g., `PATH`, XAMPP, Laragon) as **read-only references** — never modify or delete them.
- **FR-B3:** Install supported official PHP for Windows **NTS x64** versions via verified download-on-demand (or user-provided local ZIP import).
- **FR-B4:** Isolate `php.ini` per installed PHP version; support safe structured editing of common directives (`memory_limit`, `max_execution_time`, `upload_max_filesize`, `post_max_size`, `display_errors`, `error_reporting`, `date.timezone`, `opcache.enable`, CA bundle paths).
- **FR-B5:** Enable and disable extensions shipped in `ext\` by checking actual `.dll` presence and updating managed `php.ini` lines atomically with backup and syntax/load verification (`php -m`, `php -v`).
- **FR-B6:** Switch the **default CLI PHP version** (via LocalDev shim directory or copy-safe pointer — never destructively mutating global system `PATH` without user opt-in) and allow **per-project PHP version selection**.
- **FR-B7:** Verify every PHP installation (`php.exe -v`, `php.exe -m`, `php-cgi.exe -v`, VC++ runtime presence, CA bundle reachability, Laravel required extension matrix).

### Module C — MySQL Manager
- **FR-C1:** Install MySQL Community Server **8.4 LTS** (default) or **9.7 LTS** (optional) via verified download-on-demand or local ZIP import; display EOL warnings if user imports MySQL 8.0.
- **FR-C2:** Support **named instances** or at minimum strictly versioned data directories (`<DataRoot>\data\mysql\<instance-id>\`). Never overwrite or reinitialize an existing data directory.
- **FR-C3:** Initialize a brand-new, verified-empty data directory safely with explicit confirmation, random/user-chosen root password stored in Windows Credential Manager, loopback binding (`127.0.0.1`), and `enable-named-pipe` or TCP auth.
- **FR-C4:** Start and stop MySQL gracefully using `mysqladmin shutdown` via an owner-only `--defaults-extra-file`. Never force-kill during normal shutdown.
- **FR-C5:** Verify **actual database readiness** by performing a real protocol ping / `SELECT 1` query after `mysqld.exe` starts (not just checking PID liveness).
- **FR-C6:** Create, list, inspect (size/table count/charset), and drop databases (drop requires explicit typed confirmation + optional auto-backup).
- **FR-C7:** Create/manage local project DB users with least-privilege grants scoped to the project database (no shared root credentials in Laravel `.env` unless explicitly chosen).
- **FR-C8:** Configure MySQL port, bind address (default `127.0.0.1`, warn strongly before changing to anything else), charset/collation (`utf8mb4` / `utf8mb4_unicode_ci`), and InnoDB buffer pool size.
- **FR-C9:** Perform verified logical backups (`mysqldump`) with SHA-256 checksums, compression option, and safe restore with mandatory pre-restore backup and confirmation.

### Module D — Apache Manager
- **FR-D1:** Install Apache HTTP Server 2.4 (`httpd.exe`) and `mod_fcgid` via verified download or user-supplied Apache Lounge ZIP import (respecting upstream download policies).
- **FR-D2:** Configure NTS PHP integration via `mod_fcgid` with per-VirtualHost PHP version selection (`FcgidInitialEnv PHPRC`, `FcgidWrapper`).
- **FR-D3:** Validate generated configuration with `httpd.exe -t` **before** applying or starting; roll back automatically on validation failure.
- **FR-D4:** Start, stop, and restart Apache cleanly using Win32 named events / `httpd.exe` lifecycle supervision and Job Object tracking to prevent orphaned `php-cgi.exe` workers.
- **FR-D5:** Monitor HTTP readiness (real loopback TCP/HTTP probe) and bound port health (default `80`, configurable e.g. `8080` when `80` is occupied by Laragon/IIS/XAMPP).
- **FR-D6:** Manage generated virtual host files cleanly inside `<DataRoot>\config\apache\vhosts\`, keeping base config separate from user overrides.
- **FR-D7:** Provide actionable diagnostics for common Windows Apache errors (`AH00526` syntax, `AH00072` port bound, missing `VCRUNTIME140.dll`, `mod_fcgid` pipe/timeout errors, `ExecCGI` missing).

### Module E — Composer Manager
- **FR-E1:** Detect LocalDev-managed `composer.phar` and optionally detect global Composer (read-only).
- **FR-E2:** Install/update `composer.phar` via official `getcomposer.org/installer` + SHA-384 + OpenSSL signature verification (or user-initiated update).
- **FR-E3:** Always invoke Composer using the **explicitly chosen PHP executable** (`<php_exe> <composer_phar> <validated_args...>`), never ambient `PATH` PHP.
- **FR-E4:** Pre-flight check PHP version, required extensions (`openssl`, `mbstring`, `curl`, `zip`, `fileinfo`, `dom`, `xml`, `tokenizer`, `ctype`, `bcmath`, `pdo`), `memory_limit`, and CA bundle before running Composer.
- **FR-E5:** Provide curated, typed Composer actions (`create-project`, `install`, `update`, `require`, `dump-autoload`, `diagnose`, `validate`, `self-update`) with streaming output, timeout, cancellation, and structured error summaries. **No arbitrary raw shell string execution.**

### Module F — Laravel Project Manager
- **FR-F1:** Create a new Laravel project (selecting Laravel 12 or 13, target folder, project name, PHP version, and optional database provisioning) using `composer create-project`. Never create into or overwrite a non-empty folder.
- **FR-F2:** Register/import an existing Laravel project folder (validating `artisan` and `composer.json`) without modifying files unless explicitly asked.
- **FR-F3:** Read and safely edit project `.env` keys (preserving comments, ordering, and blank lines; creating timestamped backup before writes; masking secrets in UI/logs by default).
- **FR-F4:** Run `php artisan key:generate`, `migrate`, `migrate:status`, `db:seed` (confirmation required), `config:clear`, `cache:clear`, `route:list`, `storage:link`, and `about` via validated typed commands using the project's assigned PHP version.
- **FR-F5:** Provision a dedicated MySQL database + least-privilege user and write matching `DB_*` keys into `.env` (only with user approval and backup).
- **FR-F6:** Serve a project via either:
  1. **Apache VirtualHost** (`http://<domain>.test`, recommended — multi-site, concurrent, proper FastCGI), or
  2. **Built-in PHP server** (`php artisan serve` on a free loopback port, clearly noting Windows' single-threaded limitation).
- **FR-F7:** Remove a project from LocalDev Studio's registry **without deleting project files or its database**.

### Module G — Local Domain Manager
- **FR-G1:** Support `.test` (RFC 2606) local domains mapped to `127.0.0.1` (and optionally `::1`). Block/warn against `.dev`, `.app`, `.localhost` anomalies, and reserved/public TLDs.
- **FR-G2:** Generate and validate Apache VirtualHost configs pointing to `<project>\public` with the project's assigned PHP version.
- **FR-G3:** Parse and update only a clearly delimited `# >>> LocalDev Studio Managed Start / End` block in `%WINDIR%\System32\drivers\etc\hosts`. Never touch user entries outside that block.
- **FR-G4:** Always show an exact before/after diff and ask for explicit confirmation before modifying the `hosts` file.
- **FR-G5:** Perform `hosts` edits via a minimal, signed (in release), single-purpose **UAC-elevated helper executable** invoked with `runas` only for that operation. Flush Windows DNS cache (`ipconfig /flushdns` or `DnsFlushResolverCache`) afterward.

### Module H — Logs and Diagnostics
- **FR-H1:** View, filter (level/source/search), tail (live stream with bounded ring buffer), and export:
  - LocalDev Studio structured application logs (`tracing` JSONL)
  - Task/command execution logs (installs, Composer, Artisan, backups)
  - Apache `error.log` and per-vhost logs
  - MySQL `mysqld.err` log
  - PHP `error_log` per version
- **FR-H2:** Redact passwords, secrets, tokens, and `APP_KEY`/`DB_PASSWORD` before writing to logs or sending to UI diagnostics bundles.
- **FR-H3:** Provide a **Port Conflict Inspector** mapping conflicting TCP ports (`80`, `443`, `3306`, custom) to PID, process name, executable path (when accessible), and suggested resolution (e.g., change LocalDev port or stop external tool manually — **never** offer to force-kill unknown processes silently).
- **FR-H4:** Provide a **System Readiness / Doctor** view checking VC++ Redistributable, WebView2, disk space, NTFS write permissions, path spaces/length, Defender exclusion tip, CA bundle validity, and runtime health.

---

## 6. Non-Functional Requirements

| Category | Requirement |
| :--- | :--- |
| **Performance** | Cold app startup < 2.0 s on SSD; idle RAM < 100 MB (excluding Apache/MySQL); UI interactions < 50 ms perceived latency; zero blocking I/O on the UI thread or Tokio worker threads. |
| **Reliability** | Explicit state machines for services and long-running tasks; crash detection within 2 s; idempotent config generation; graceful shutdown with bounded timeouts; clean recovery after unexpected app exit or power loss. |
| **Security** | Least privilege (main app runs **unelevated**); strict Tauri 2 capability ACLs; zero unrestricted shell execution; loopback-only default bindings; credentials in Windows Credential Manager; cryptographic signature verification for runtime downloads. |
| **Data Safety** | Zero data loss on crash, config error, upgrade, or uninstall. Hard physical separation between app binaries, app metadata, runtimes, DB data, configs, backups, and user projects. |
| **Compatibility** | Windows 10 22H2+ (x64) and Windows 11 (x64). Must work cleanly alongside Laragon, XAMPP, WAMP, Docker Desktop, or native MySQL/IIS. |
| **UX Quality** | Compact, clean, Laragon-inspired density. Minimal chrome, clear status indicators, actionable error messages with remediation hints, keyboard-accessible controls, light/dark system theme support, no decorative animations. |
| **Maintainability** | Modular Rust workspace (`edition = "2024"`), strict compiler/clippy lints, typed IPC contracts (generated or verified TS types), documented ADRs, automated unit + real-binary integration tests. |
| **Observability** | Structured `tracing` logs with rolling daily files, correlation IDs per task, redacted diagnostic export bundle (`.zip`). |

---

## 7. Key Assumptions

1. **64-bit Windows only:** 32-bit Windows is not supported in v1.x.
2. **Developer has standard user privileges most of the time**, and can approve an occasional UAC prompt for `hosts` file updates. Enterprise environments without admin rights can still use `127.0.0.1:<port>` or `localhost:<port>` without touching `hosts`.
3. **Internet access is available** for download-on-demand runtime installation, with an **offline local ZIP import** fallback for air-gapped or proxied machines.
4. **Paths without spaces** are strongly recommended for `<DataRoot>` (default `C:\LocalDev\`), though the app must still quote/escape paths safely when spaces exist (e.g., user project paths under `C:\Users\First Last\...`).
5. **Licensing model for LocalDev Studio itself** is still an open decision (OSS vs proprietary — see [TECHNICAL-DECISIONS.md](./TECHNICAL-DECISIONS.md)); our runtime architecture defaults to **download-on-demand** to remain compliant either way.

---

## 8. High-Level Acceptance Criteria for v1.0

1. Clean installation on Windows 11 (no pre-existing PHP/Apache/MySQL) can install PHP 8.4/8.5 NTS, Apache + `mod_fcgid`, MySQL 8.4 LTS, and Composer, create a Laravel 12/13 project, provision its DB, migrate, map `myapp.test`, and serve it over `http://myapp.test`.
2. Running alongside an active Laragon/XAMPP (ports `80`/`3306`/`8000` busy) detects every conflict accurately, explains which process owns each port, and runs cleanly on alternate ports (e.g., `8080`/`3307`).
3. Switching a project between PHP 8.3 and PHP 8.4 updates its VirtualHost and serves the matching `PHP_VERSION` concurrently with another site running a different PHP version.
4. Graceful stop of MySQL flushes InnoDB cleanly (`mysqladmin shutdown`) with zero crash recovery messages on next startup.
5. Simulated crash / power-off does not destroy data; next launch detects stale PID/state and offers safe recovery.
6. Upgrading from `vX.Y` to `vX.(Y+1)` and **uninstalling** LocalDev Studio leaves 100% of projects, MySQL databases, configs, and backups untouched.
