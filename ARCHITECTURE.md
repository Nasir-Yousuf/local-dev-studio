# LocalDev Studio — System Architecture

**Document Status:** Draft v1.0 (Initial Planning Phase — Pending Review)  
**Date:** 2026-12-28

---

## 1. Architectural Principles

1. **Rust-first business logic:** React + TypeScript is a thin presentation layer. All state machines, file operations, process supervision, config generation, DB operations, downloads, and validation live inside testable Rust crates.
2. **Typed, minimal IPC surface:** Frontend invokes explicit, strongly typed Tauri 2 commands — never arbitrary shell commands or raw filesystem paths without backend validation.
3. **Explicit readiness over PID liveness:** A spawned process is `Starting` until a real protocol-level health check succeeds (`SELECT 1` for MySQL, TCP/HTTP probe for Apache).
4. **Defense-in-depth data isolation:** Application binaries, SQLite metadata, downloaded runtimes, MySQL data directories, configs, backups, logs, and user projects live in strictly separated directories.
5. **Unelevated by default:** The main desktop process runs as a standard Windows user. Only explicit `hosts` file updates invoke a narrow, single-purpose UAC helper executable.
6. **Windows-native lifecycle engineering:** Use Win32 Job Objects, named events, proper console flags (`CREATE_NO_WINDOW`), owner-only NTFS ACLs, Windows Credential Manager, and atomic temp-file + replace semantics.

---

## 2. High-Level System Architecture

```mermaid
flowchart TB
    subgraph UI["Frontend (WebView2 — React + TypeScript + Vite + Tailwind)"]
        Views["Views: Dashboard | PHP | MySQL | Apache | Composer | Projects | Domains | Logs | Settings"]
        Store["State & Cache (Zustand / TanStack Query)"]
        Bridge["Typed IPC Client (invoke + listen)"]
        Views --> Store --> Bridge
    end

    subgraph Tauri["Tauri 2 Host Process (Unelevated User Context)"]
        ACL["Capability ACLs & Input Validation"]
        Cmds["Tauri Commands & Event Emitters"]
        Core["localdev-core (AppState, SQLite Metadata, Config, Event Bus)"]
        ACL --> Cmds --> Core
    end

    subgraph Modules["Domain Crates (Pure Rust + Tokio)"]
        Proc["localdev-process (Job Objects, Lifecycle, Health, Port Probe)"]
        RT["localdev-runtime (Catalog, Downloader, Signature/Hash, Extractor)"]
        PHP["localdev-php (Versions, php.ini, Extensions, Shims)"]
        Apache["localdev-apache (httpd, mod_fcgid, VHosts, httpd -t)"]
        MySQL["localdev-mysql (Init, Graceful Stop, DB/User, Backup/Restore)"]
        Composer["localdev-composer (PHAR Verify, Safe Runner)"]
        Laravel["localdev-laravel (Scaffold, .env, Artisan, Serve)"]
        Domains["localdev-domains (Hosts Parser, Diff, VHost Link)"]
    end

    subgraph Helper["Elevated Helper (On-Demand via UAC runas)"]
        Elev["localdev-helper.exe (Single-Purpose: Apply/Remove Managed Hosts Block + Flush DNS)"]
    end

    subgraph External["Managed Child Processes & OS Resources"]
        Httpd["httpd.exe + mod_fcgid -> php-cgi.exe (NTS)"]
        Mysqld["mysqld.exe (127.0.0.1 + Named Pipe)"]
        PhpCli["php.exe (CLI / Composer / Artisan)"]
        Creds["Windows Credential Manager"]
        SQLite[("LocalDev SQLite DB")]
        FS["User Data Root (C:\\LocalDev\\)"]
        Hosts["System32\\drivers\\etc\\hosts"]
    end

    Bridge <-->|"Typed JSON IPC / Events"| ACL
    Core --> Proc
    Core --> RT
    Core --> PHP
    Core --> Apache
    Core --> MySQL
    Core --> Composer
    Core --> Laravel
    Core --> Domains
    Core <--> SQLite
    Core <--> Creds
    Core <--> FS
    Proc --> Httpd
    Proc --> Mysqld
    Proc --> PhpCli
    Domains -->|"User-confirmed request file"| Elev
    Elev --> Hosts
```

---

## 3. Recommended Repository & Cargo Workspace Structure

Splitting the Rust backend into focused workspace crates keeps compilation fast, enforces clean module boundaries, and allows unit/integration tests to run **without launching a WebView2 window**.

```text
localdev-studio/
├── Cargo.toml                        # Workspace root (resolver = "3", edition = "2024")
├── Cargo.lock
├── rust-toolchain.toml               # Pins stable-x86_64-pc-windows-msvc
├── package.json                      # Vite + React + TS + Tailwind + Tauri CLI
├── tsconfig.json
├── vite.config.ts
├── index.html
│
├── src/                              # React + TypeScript Frontend (thin UI)
│   ├── main.tsx
│   ├── App.tsx
│   ├── api/                          # Typed wrappers over Tauri invoke/listen
│   │   ├── services.ts
│   │   ├── php.ts
│   │   ├── mysql.ts
│   │   ├── apache.ts
│   │   ├── composer.ts
│   │   ├── projects.ts
│   │   ├── domains.ts
│   │   └── logs.ts
│   ├── components/                   # Reusable compact UI primitives
│   ├── features/                     # Feature modules matching A–H
│   │   ├── dashboard/
│   │   ├── php/
│   │   ├── mysql/
│   │   ├── apache/
│   │   ├── composer/
│   │   ├── projects/
│   │   ├── domains/
│   │   ├── logs/
│   │   └── settings/
│   ├── stores/                       # Lightweight client state
│   └── types/                        # Shared TS types (mirroring Rust DTOs)
│
├── src-tauri/                        # Tauri 2 Desktop Shell
│   ├── Cargo.toml
│   ├── build.rs
│   ├── tauri.conf.json
│   ├── capabilities/
│   │   └── default.json              # Strict minimal capability ACLs
│   ├── icons/
│   ├── nsis/                         # Custom NSIS hooks (data-preservation notice)
│   └── src/
│       ├── main.rs                   # Entry point, single-instance guard, tracing init
│       ├── lib.rs                    # App builder, state registration, tray setup
│       ├── state.rs                  # Managed AppState
│       ├── events.rs                 # Typed Tauri event emission bridge
│       └── commands/                 # Thin IPC handlers (validate -> delegate -> DTO)
│           ├── mod.rs
│           ├── system.rs
│           ├── services.rs
│           ├── php.rs
│           ├── mysql.rs
│           ├── apache.rs
│           ├── composer.rs
│           ├── projects.rs
│           ├── domains.rs
│           └── logs.rs
│
├── crates/
│   ├── localdev-core/                # Shared errors, paths, SQLite repo, settings, secrets, redaction
│   ├── localdev-win/                 # Win32 helpers (Job Objects, ACLs, ports/PIDs, VC++ check, Credential Manager, DNS flush)
│   ├── localdev-process/             # Supervised runner, cancellation, timeouts, health checks, crash watcher
│   ├── localdev-runtime/             # Runtime metadata, guided vendor import, SHA-256/384 verifier, hardened Zip/PHAR extractor, registry & recovery
│   ├── localdev-php/                 # Read-only external & managed PHP probing, NTS/TS & PE DLL checks, line-preserving php.ini backup/rollback, reversible CLI selection (Composer contract)
│   ├── localdev-apache/              # Read-only external & managed Apache 2.4 probing, PE module checks, isolated httpd.conf/fcgid.conf backup/rollback, PHP NTS mod_fcgid gate, httpd -t/-S/-M, Win32 ap<pid>_shutdown & HTTP health probe, bounded redacted logs
│   ├── localdev-mysql/               # MySQL 8.4 LTS detection (vs MariaDB), isolated my.ini + --validate-config rollback, safe minimal-config --initialize + Credential Manager, non-force-kill supervision, mysql_async TLS + @@datadir identity check, DB/user admin, verified mysqldump backup/restore
│   ├── localdev-composer/            # PHAR validation, SHA-384 + optional OpenSSL .sig verification, isolated install, explicit-PHP execution engine, safe managed config
│   ├── localdev-laravel/             # Scaffold, .env preserving editor, artisan typed runner, dev server wrapper
│   ├── localdev-domains/             # Domain validation, hosts file parser/diff/managed-block builder, helper invocation
│   └── localdev-helper/              # Standalone elevated binary (ONLY hosts block apply/remove + DNS flush)
│
├── tests/                            # End-to-end & real-binary integration tests (opt-in feature/env)
│   ├── integration/
│   └── fixtures/
│
├── docs/                             # Optional future move of planning docs & ADRs
├── REQUIREMENTS.md
├── ARCHITECTURE.md
├── SECURITY.md
├── DATA-SAFETY.md
├── RUNTIME-DISTRIBUTIONS.md
├── TESTING-STRATEGY.md
├── ROADMAP.md
├── TECHNICAL-DECISIONS.md
└── README.md
```

---

## 4. Storage & Directory Layout

All user-facing artifacts live in a dedicated **User Data Root** (default `C:\LocalDev\`, user-selectable on first run, avoiding spaces and `Program Files`):

| Zone | Default Path | Owned By | Removed on Upgrade? | Removed on Uninstall? |
| :--- | :--- | :--- | :--- | :--- |
| App Binaries | `%LOCALAPPDATA%\Programs\LocalDev Studio\` | NSIS Installer | Replaced | Yes |
| App Metadata | `%LOCALAPPDATA%\LocalDevStudio\` | LocalDev Studio | Migrated in-place | Optional (emptyable safely) |
| Managed Runtimes | `<DataRoot>\runtimes\{php,apache,mysql,composer,ca}\` | LocalDev Studio | **No** | **No** |
| MySQL Data | `<DataRoot>\data\mysql\<instance-id>\` | MySQL Server | **No** | **No** |
| Configs | `<DataRoot>\config\{apache,php,mysql}\` | LocalDev Studio | **No** | **No** |
| Backups | `<DataRoot>\backups\{mysql,config,hosts}\` | LocalDev Studio | **No** | **No** |
| Logs | `<DataRoot>\logs\{app,apache,mysql,php,tasks}\` | LocalDev Studio | **No** | **No** |
| Download Cache | `<DataRoot>\cache\downloads\` | LocalDev Studio | **No** | Safe to clear manually |
| Projects (Default) | `<DataRoot>\projects\` (or any user folder) | Developer | **No** | **No** |

> **Why keep everything outside `%LOCALAPPDATA%\<bundle-id>\`?**  
> Tauri 2's NSIS uninstaller includes an optional *"Delete the application data"* checkbox (`$DELETEAPPDATA`). Keeping runtimes, MySQL data, configs, backups, and projects in `<DataRoot>` physically guarantees zero user data loss even if the user checks that box. See [DATA-SAFETY.md](./DATA-SAFETY.md).

---

## 5. SQLite Application Metadata Schema

LocalDev Studio uses **SQLite** (via `rusqlite` with `bundled`, WAL mode, foreign keys enabled, versioned schema migrations) strictly for its own metadata — **never** for user project data or plaintext passwords.

| Table | Purpose |
| :--- | :--- |
| `schema_migrations` | Ordered integer migration tracking |
| `settings` | Key/value JSON settings (data root, default ports, theme, default PHP ID, start behavior) |
| `runtimes` | Registered runtimes (`kind`: `php`/`apache`/`mysql`/`composer`, `version`, `source`: `managed`/`external`, `install_path`, `sha256`, `verified_at`, `is_default`) |
| `mysql_instances` | Instance ID, runtime ID, `data_dir`, `port`, `bind_address`, `pipe_name`, `initialized_at`, `status_snapshot`, `credential_ref` (key in Windows Credential Manager — NOT password!) |
| `services` | Service configs (`apache`, `mysql`), desired port, auto-start flag, last clean stop timestamp, last PID |
| `projects` | Registered Laravel projects (`id`, `name`, `root_path`, `php_runtime_id`, `domain`, `serve_mode`, `mysql_instance_id`, `db_name`, `db_user`, `created_at`) |
| `virtual_hosts` | Managed Apache vhosts (`id`, `project_id`, `domain`, `document_root`, `php_runtime_id`, `enabled`, `config_path`, `hosts_synced`) |
| `backups` | Backup catalog (`id`, `kind`: `mysql`/`config`/`hosts`, `target_id`, `file_path`, `size_bytes`, `sha256`, `created_at`, `notes`) |
| `tasks` | History of long-running operations (install, scaffold, backup, restore, migration) with status, duration, log file path |

---

## 6. Recommended Rust Dependencies (Minimal & Focused)

Avoid dependency bloat. Recommended core dependencies:

| Crate | Purpose | Rationale |
| :--- | :--- | :--- |
| `tauri` (`2.x`), `tauri-build` (`2.x`) | Desktop shell, IPC, tray, capabilities | Core stack requirement |
| `tauri-plugin-dialog`, `tauri-plugin-opener`, `tauri-plugin-single-instance` | Native folder pickers, open browser/Explorer safely, single-instance lock | Small, official Tauri 2 plugins; avoids multiple controllers fighting over the same ports/DB |
| `tokio` (`rt-multi-thread`, `process`, `io-util`, `time`, `sync`, `net`, `fs`) | Async runtime, process/IO streaming, timers, cancellation | Core stack requirement |
| `tokio-util` (`CancellationToken`) | Clean cooperative cancellation for downloads, tasks, health loops | Standard Tokio companion |
| `serde`, `serde_json` | IPC/config/manifest serialization | Core stack requirement |
| `rusqlite` (`bundled`) | Local metadata SQLite DB | Simpler & leaner than `sqlx` for local single-user metadata ([ADR-002](./TECHNICAL-DECISIONS.md#adr-002)) |
| `reqwest` (`stream`, `json`, `rustls-tls-native-roots`, no default features) | Verified runtime downloads | Predictable TLS without OpenSSL DLL pain ([ADR-003](./TECHNICAL-DECISIONS.md#adr-003)) |
| `tracing`, `tracing-subscriber`, `tracing-appender` | Structured JSONL logs + rolling daily app logs | Core stack requirement |
| `thiserror` | Strongly typed library/domain error enums | Clean error mapping to frontend error codes |
| `windows-sys` (minimal feature set) | Job Objects, Win32 events, ACLs, CredMan, TCP table, DNS flush | Fast compile, direct Win32 bindings |
| `sha2` (+ `hex`) | SHA-256 / SHA-384 verification for downloads & backups | RustCrypto standard |
| `zip` | Safe runtime archive extraction & diagnostic bundle creation | Pure Rust zip handling |
| `uuid` (`v4`) | Entity & correlation IDs | Minimal |
| `chrono` (or `time`) | Timestamps for backups, logs, migrations | Pick one (`chrono` is ergonomic with `serde` + SQLite) |
| `futures-util` | Streaming download chunks | Lightweight |

**Evaluate carefully before adding (add only in the phase that needs it):**
- `mysql_async` or `sqlx` (MySQL feature) vs `mysql.exe` CLI for MySQL admin & `SELECT 1` ping: in Phase 3, decide whether a lightweight pure-Rust MySQL client (`mysql_async` / `mysql`) is better for health checks, DB listing, and user creation while keeping `mysqldump.exe` + `mysql.exe` for backup/restore. Using `mysql_async` for `SELECT 1` / `SHOW DATABASES` avoids spawning a process on every health check **and** avoids passing passwords via CLI!
- `keyring` (Windows Credential Manager) — or wrap `CredReadW` / `CredWriteW` / `CredDeleteW` directly in `localdev-win` (~80 lines of safe wrapper around `windows-sys`, zero extra crate tree).
- `openpgp` (`sequoia-openpgp` or `pgp` crate) for GPG signature verification of MySQL/Apache Lounge archives ([ADR-009](./TECHNICAL-DECISIONS.md#adr-009)). Note: `pgp` (rPGP) is pure Rust and much lighter to build on Windows than `sequoia` (which pulls Nettle/C deps)!

**Frontend dependencies (minimal):**
- `react`, `react-dom`, `typescript`, `vite`, `@vitejs/plugin-react`
- `tailwindcss` (v4)
- `@tauri-apps/api`, `@tauri-apps/plugin-dialog`, `@tauri-apps/plugin-opener`
- `lucide-react` (crisp lightweight icons)
- Optional: `zustand` (tiny state store) — skip Redux, heavy component kits, or animation libraries.

---

## 7. Process Supervision & Lifecycle Architecture

### 7.1 Implemented Process State Machine (`crates/localdev-process`)

The Phase 2 supervisor enforces an explicit 9-state lifecycle. **Invariant:** a freshly spawned process enters `Starting` → `Running`, never directly to `Healthy`. Only a passing probe from the decoupled `HealthEvaluator` promotes `Running` → `Healthy`.

```mermaid
stateDiagram-v2
    [*] --> NotStarted
    NotStarted --> Starting: start()
    Starting --> Running: spawn + identity captured
    Starting --> Failed: port conflict / spawn error
    Starting --> Stopped: cancelled
    Starting --> Crashed: immediate abnormal exit
    Running --> Healthy: health probe threshold met
    Running --> Degraded: health probe failures >= threshold
    Healthy --> Degraded: consecutive failures >= threshold
    Degraded --> Healthy: probe recovers
    Running --> Stopping: stop()
    Healthy --> Stopping: stop()
    Degraded --> Stopping: stop()
    Stopping --> Stopped: graceful exit (or allowed force-kill)
    Stopping --> Failed: timeout (force-kill disabled) / cancelled
    Running --> Crashed: unexpected non-zero exit
    Healthy --> Crashed: unexpected non-zero exit
    Degraded --> Crashed: unexpected non-zero exit
    Crashed --> Starting: bounded RestartPolicy / manual start
    Failed --> Starting: manual start
    Stopped --> Starting: manual start
    Crashed --> Stopped: clear / reset
    Failed --> Stopped: clear / reset
```

### 7.2 Windows Process Management Strategy

1. **No console window flashes:** Spawn background daemons (`httpd.exe`, `mysqld.exe`, `php-cgi.exe`, CLI tasks) with `CREATE_NO_WINDOW` (`0x08000000`).
2. **Win32 Job Objects:**
   - Assign Apache (`httpd.exe`) and its child tree (including `mod_fcgid`-spawned `php-cgi.exe`) to a **dedicated Job Object** (`ApacheJob`). **Do NOT set `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` blindly for MySQL!**
   - For **MySQL**: NEVER attach `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` in a way that hard-kills `mysqld.exe` if the UI crashes! Instead, track MySQL's PID + creation time + instance ID in SQLite. On LocalDev Studio exit, run graceful `mysqladmin shutdown` and wait before closing. If LocalDev Studio itself crashes, `mysqld.exe` stays healthy rather than suffering an abrupt forced termination; on next launch, LocalDev Studio detects and re-attaches to its running PID (verifying image path + start time + port + `SELECT 1`).
   - For **CLI tasks** (`composer`, `artisan`, `mysqldump`): attach a Job Object with `KILL_ON_JOB_CLOSE` so cancelling a Composer task terminates its entire subprocess tree cleanly.
3. **Apache Graceful Shutdown & Reload:**
   - Apache's `mpm_winnt` creates Win32 named events `ap<parent_pid>_shutdown` and `ap<parent_pid>_restart`.
   - LocalDev Studio opens and signals `ap<pid>_shutdown` via `OpenEventW` + `SetEvent` for graceful shutdown, then waits up to e.g. 15 seconds.
   - **Important `mod_fcgid` caveat:** Graceful restart (`ap<pid>_restart`) on Windows with `mpm_winnt` + `mod_fcgid` can occasionally deadlock on named pipe handles when PHP workers are busy. Therefore, **Apply VirtualHost / PHP Version Change** defaults to: `httpd.exe -t` preflight → graceful stop → verify workers exited → start (with a user-visible option for fast reload if desired later).
4. **MySQL Graceful Shutdown:**
   - Run `mysqladmin.exe --defaults-extra-file=<temp_owner_only_cnf> shutdown` (using named pipe or `127.0.0.1:<port>`).
   - Poll process exit + port release with a generous timeout (e.g., **60 seconds**, configurable up to 180 s for large InnoDB buffer pool flushes).
   - If timeout expires: report `StopTimeout`, display InnoDB shutdown status from `mysqld.err`, and **do not force-kill**. Only a separate, explicit, heavily warned recovery action (never part of normal stop) may intervene if a process is genuinely wedged.
5. **Re-attachment & Stale PID Guard:**
   - PIDs are recycled by Windows. Never trust a saved PID alone: always validate **(PID, process creation timestamp, executable full path)** via Win32 before signalling or marking `Healthy`.
6. **Health Probes (Real Readiness):**
   - **Apache:** TCP connect to `127.0.0.1:<port>` + lightweight HTTP `GET /__localdev_health` (internal vhost/status handler returning `200 OK` with expected header) — verifies Apache actually accepts and serves HTTP, and optionally tests a minimal PHP FastCGI ping when requested.
   - **MySQL:** Real protocol connection + `SELECT 1` (plus reading `@@version` and `@@datadir` to prove we are connected to the *expected* LocalDev instance and not a rogue server!).
   - **Crash detection:** Async background task awaiting process exit handle (or lightweight 1–2 s poll when re-attached) + periodic health probe (e.g., 5 s backoff while healthy, 500 ms during startup).

---

## 8. Apache + PHP Multi-Version Integration

```mermaid
flowchart LR
    Req["HTTP Request\nhttp://app83.test/"] --> Apache["httpd.exe (mpm_winnt)\nListen 127.0.0.1:80"]
    Apache --> VH1["VirtualHost app83.test\nPHPRC=C:/LocalDev/config/php/8.3.x\nFcgidWrapper php-cgi.exe (8.3 NTS)"]
    Apache --> VH2["VirtualHost app84.test\nPHPRC=C:/LocalDev/config/php/8.4.x\nFcgidWrapper php-cgi.exe (8.4 NTS)"]
    VH1 -->|"Windows Named Pipe\n(mod_fcgid)"| CGI83["php-cgi.exe 8.3 (NTS)"]
    VH2 -->|"Windows Named Pipe\n(mod_fcgid)"| CGI84["php-cgi.exe 8.4 (NTS)"]
```

- **Why `mod_fcgid` + NTS PHP?** See [ADR-004](./TECHNICAL-DECISIONS.md#adr-004) and [RUNTIME-DISTRIBUTIONS.md](./RUNTIME-DISTRIBUTIONS.md).
- **Critical setting parity:** Always configure `FcgidMaxRequestsPerProcess <= PHP_FCGI_MAX_REQUESTS` (e.g., both `1000`) to avoid `500 Internal Server Error` / premature end of script headers.
- **Directory slashes:** Always emit forward slashes (`C:/LocalDev/...`) inside Apache config directives and properly quote paths containing spaces.
- **Per-project `php.ini` isolation:** Set `PHPRC` to `<DataRoot>/config/php/<version-id>/` so upgrading a PHP minor/patch binary never destroys customized `php.ini` settings or leaves stale DLL paths.

---

## 9. Concurrency, Cancellation & Event Streaming

- **Single shared `tokio` runtime** owned by Tauri.
- **Blocking work isolation:** SQLite calls, Zip extraction, NTFS ACL checks, and large file hashing run on `tokio::task::spawn_blocking`, never stalling async worker threads.
- **Mutex discipline:** Never hold a `std::sync::Mutex` or `rusqlite` lock across an `.await`. Use per-service async `tokio::sync::Mutex` Operation Locks so users cannot double-start or concurrently stop/reconfigure the same service.
- **Task Manager:** Long-running jobs (runtime download, extraction, Composer `create-project`, DB backup/restore) register a `task_id` and `CancellationToken`, emit throttled progress events (max ~10–15 events/sec so WebView2 stays silky-smooth), and write full output to `<DataRoot>\logs\tasks\<task_id>.log`.
- **Bounded log streaming:** Log tailers emit batched lines with a capped in-memory ring buffer in the frontend (e.g., 2,000 lines max per tab) so large Apache/MySQL logs never bloat RAM.

---

## 10. Local Domain & UAC Helper Architecture

1. The main app validates the requested domain (RFC 2606 `.test`, strict label regex `^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.test$`, no newlines/spaces/shell chars).
2. `localdev-domains` computes the exact managed block diff against `%WINDIR%\System32\drivers\etc\hosts`.
3. The UI displays a clear **diff preview** and asks for explicit confirmation.
4. Only on user approval, LocalDev Studio writes a tiny, validated JSON operation payload (with nonce + expiry) to a temp file in `<DataRoot>\cache\ipc\` with owner-only ACLs, then launches `localdev-helper.exe --request <path>` via `ShellExecuteW` with verb `"runas"`.
5. `localdev-helper.exe` independently **re-validates everything** (never trusts the caller!), backs up `hosts` to `<DataRoot>\backups\hosts\`, verifies only the managed marker block changes, writes atomically (preserving encoding & line endings), flushes DNS (`DnsFlushResolverCache`), and exits with a structured status code.

---

## 11. Tauri 2 IPC Contract Design

Every command follows the same pattern:
- Explicit input DTO with strict serde validation (`#[serde(deny_unknown_fields)]`).
- Returns `Result<T, ApiError>` where `ApiError` contains `{ code: ErrorCode, message: String, detail?: String, remediation?: String, retryable: bool }`.
- Never returns raw Rust panics, stack traces, or unredacted secrets.
- Long-running commands immediately return `{ task_id }` and report progress via `localdev://task-progress` events.

Example command groups:
- `system_get_doctor`, `system_get_port_owners`, `settings_get`, `settings_update`
- `service_get_statuses`, `service_start`, `service_stop`, `service_restart`
- `php_list_versions`, `php_get_ini`, `php_update_ini`, `php_toggle_extension`, `php_set_default`, `php_verify`, `php_install_from_catalog`, `php_import_zip`
- `mysql_list_instances`, `mysql_init_instance`, `mysql_list_databases`, `mysql_create_database`, `mysql_drop_database`, `mysql_create_user`, `mysql_backup`, `mysql_restore`
- `apache_validate_config`, `apache_list_vhosts`, `apache_update_settings`
- `composer_status`, `composer_install`, `composer_run_action`
- `project_list`, `project_create`, `project_import`, `project_unregister`, `project_env_read`, `project_env_update`, `project_artisan_run`, `project_provision_db`, `project_serve_start`, `project_serve_stop`
- `domain_preview_hosts_diff`, `domain_apply_hosts_diff`, `domain_remove`
- `logs_list_sources`, `logs_read_tail`, `logs_subscribe`, `logs_unsubscribe`, `logs_export_bundle`
- `task_cancel`, `task_list`

---

## 12. Key Risks & Mitigations

| Risk | Severity | Mitigation |
| :--- | :--- | :--- |
| Windows `gnu` vs `msvc` Rust toolchain on dev machine | High | Require `x86_64-pc-windows-msvc` via `rust-toolchain.toml` before Phase 1 |
| `mod_fcgid` named-pipe deadlock on Windows reload | Medium | Default to validated stop+start on config change; monitor `php-cgi.exe` via Job Object |
| Orphaned/corrupted MySQL data dir on crash | Critical | Never force-kill on normal stop; strict non-empty guard; `SELECT 1` + `@@datadir` check; no `KILL_ON_JOB_CLOSE` on `mysqld.exe` |
| Existing Laragon/XAMPP port conflicts | High | Real port inspection (`GetExtendedTcpTable`), alternate port defaults/prompts, non-interference |
| `composer install` slowed by Windows Defender | Medium | Educate user with opt-in Defender exclusion guide (never alter Defender settings automatically) |
| Missing CA bundle breaking Composer/Laravel HTTPS | High | Ship/download verified Mozilla CA bundle and auto-configure `curl.cainfo` & `openssl.cafile` in managed `php.ini` |
| Path-with-spaces / Windows 260-char MAX_PATH | Medium | Default to `C:\LocalDev\`; warn on spaces or long paths; always pass argv arrays (never shell strings) |
| GPLv2 / Apache Lounge redistribution limits | High | Download-on-demand architecture + legal review gate before bundling any binaries |

---

## 13. Phase 3F Stack Readiness & Cross-Service Integration (Implemented)

- **Managed CA Bundle (`crates/localdev-php/src/ca_bundle.rs`):** Local `cacert.pem` import validated strictly for X.509 PEM certificate blocks (refuses private keys and null bytes), optional SHA-256 verification, staging + backup + atomic replace into `<DataRoot>\runtimes\ca\cacert.pem`, wired into managed `php.ini` (`curl.cainfo` and `openssl.cafile`) via backup/real-`php.exe`-validate/rollback. Windows system certificate store is never modified.
- **Guarded `ComposerAction::CreateProject` (`crates/localdev-composer`):** Direct argv invocation with package/version/stability allow-lists, parent-traversal rejection, OS-directory and `<DataRoot>` blocking, and strict empty-target enforcement so existing project files are never overwritten.
- **Apache VirtualHost Engine (`crates/localdev-apache/src/vhost.rs` & `config.rs`):** Emits an explicit default `<VirtualHost *:{port}>` ahead of `IncludeOptional "{vhosts_dir}/*.conf"` so user VirtualHosts never hijack `localhost` or `/__localdev_health`. Independent `<DataRoot>\config\apache\vhosts\<id>.conf` files (disabled as `.conf.disabled`), strict `ServerName`/`id`/`DocumentRoot` checks, per-vhost logs, `Options -Indexes`, strict PHP NTS x64 FastCGI gate (refuses TS builds), backup, atomic write, real `httpd.exe -t`/`-S` validation with automatic rollback, persisted to SQLite `virtual_hosts` (`hosts_synced = false` — Windows `hosts` untouched until Phase 4). Verified live with `Apache 2.4.71 VS18 → mod_fcgid 2.3.10 VS18 → PHP 8.4.29 NTS VS17`.
- **Process Identity Persistence & Recovery (`localdev-core` Migration V3 + `crates/localdev-process/src/recovery.rs`):** Persists `(last_pid, last_pid_start_time, exe_path, runtime_id, config_path, data_dir)` in `services` (and `exe_path`, `config_path` in `mysql_instances`). On recovery, verifies PID liveness, creation timestamp, normalized exe path, runtime ID, and (for MySQL) live `SELECT 1, @@version, @@datadir`. Mismatched or incomplete identities report `IdentityMismatch`/`OrphanedUnknown` and are never attached to or killed.
- **Cross-Service Orchestrator & Exit Safety (`src-tauri/src/orchestrator.rs`):** Async operation lock (`tokio::sync::Mutex<()>`) prevents concurrent Start/Stop races. Start order: `MySQL -> verify SQL/datadir -> Apache -> verify HTTP /__localdev_health`. Stop order: `Apache graceful -> verify exit/port -> MySQL graceful -> verify exit/port` (**never force-kills MySQL**). `WindowEvent::CloseRequested` intercepts closing when managed services are active and emits `localdev://exit-requested` offering **Stop All & Quit**, **Leave Running & Quit**, or **Cancel**.

---

## 14. Phase 4 Local Domain Manager & Elevated UAC Helper (Implemented; Real `hosts` Test Gated)

- **`crates/localdev-domains` (unelevated library):** Strict RFC 2606 `.test`-only domain validator, loopback-only IP allow-list (`127.0.0.1`/`::1`), lossless byte-preserving `hosts` parser & managed-block codec, external conflict detector, diff preview, SHA-256 indexed backup catalog (`<DataRoot>\backups\hosts\`), DNS/HTTP loopback probe, and `ShellExecuteExW("runas")` client using `SecureTempFile` (`D:P(A;;FA;;;<SID>)`).
- **`crates/localdev-helper` (standalone minimal elevated binary, `1.98 MB`):** Zero Tauri, WebView2, Tokio, SQLite, or network dependencies. Accepts only `--version` or `--request <abs-json> --sha256 <64-hex>`; never accepts caller-supplied target or backup paths; re-validates request SHA-256, expiry, reparse points, and live `hosts` TOCTOU hash; saves sibling `hosts.localdev.last.bak`; writes same-dir `.tmp` + `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)` with bounded retries; flushes DNS via `%SystemRoot%\System32\ipconfig.exe /flushdns`.
- **SQLite Migration V4:** Extends `virtual_hosts` (`include_ipv6`, `desired_hosts_sync`, `last_hosts_hash`, `last_synced_at`, `last_error`) after `VACUUM INTO` backup; adds `ErrorCode::{PermissionDenied, ElevationCancelled, Conflict}`.
- **IPC & UI:** 9 typed Tauri commands in `src-tauri/src/domains_ipc.rs` / `lib.rs` (82 total IPC commands), compact `DomainsPanel.tsx` with mandatory UAC checkbox diff modal, effective Apache port display, conflict blocking, optional hosts removal on disable (`OQ-4.3`), and backup restore preview. Real Windows `hosts` smoke test remains gated under `OQ-4.4`.
