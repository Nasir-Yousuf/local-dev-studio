# LocalDev Studio — Phase 5 Technical Roadmap Assessment
## Laravel Project Manager

**Document Status:** Assessment Only — Pending Review & Explicit Approval  
**Date:** 2026-12-29  
**Repository Branch:** `main`  
**Audited Commit (HEAD before):** `7936e829c64bc11d45daa606270ce6862e56511e` (`7936e82`)  
**Toolchain Context:** `stable-x86_64-pc-windows-msvc` (`rustc 1.99.1`), Visual Studio 2026 MSVC (`14.52.37025`), Windows 11 SDK (`10.0.26100.0`)  
**Scope Boundary:** Assessment and design only. No source code, migrations, crates, frontend components, databases, Windows `hosts`, `PATH`, or user services were modified or executed. Phase 4's real Windows `hosts`/UAC smoke test (`OQ-4.4`) remains gated and unexecuted.

---

## 1. Executive Summary

LocalDev Studio now has a verified, layered foundation spanning Phases 0–4: 11 Cargo workspace members (`crates/*` + `src-tauri`), 82 typed Tauri 2 IPC commands, SQLite schema V4, an unelevated process supervisor, managed runtime importers, PHP/Composer/Apache/MySQL managers, a VirtualHost engine, ordered cross-service orchestration, and an isolated `.test` domain + elevated UAC helper architecture.

**Readiness Verdict:** The repository is **architecturally ready** for Phase 5 (`crates/localdev-laravel`), **with four targeted prerequisite fixes** uncovered by auditing the actual source code rather than relying solely on prior reports:

1. **Default projects directory contradiction (`localdev-composer` vs `localdev-core`):** `StoragePaths::default_projects_dir()` returns `<DataRoot>\projects`, and Apache's `validate_document_root()` allows it — yet `validate_create_project_target()` in `crates/localdev-composer/src/execution.rs` refuses *everything* inside `data_root`, including `<DataRoot>\projects\`. This must be narrowed to allow `<DataRoot>\projects\<app>` while continuing to block `data`, `config`, `backups`, `logs`, `cache`, `runtimes`, and `<DataRoot>` itself.
2. **Per-VirtualHost PHP FastCGI safety gap (`localdev-apache`):** `httpd.conf` only includes `fcgid.conf` (which loads `mod_fcgid.so`) when global `apache_fastcgi_enabled` is `true`, while `render_vhost_conf()` wraps per-vhost PHP directives inside `<IfModule fcgid_module>`. If global FastCGI is disabled, a per-project PHP VirtualHost passes `httpd.exe -t` yet silently skips `mod_fcgid` — risking serving `.php` files as raw source code. In addition, `FcgidCmdOptions` in `render_vhost_conf()` omits baseline env vars (`PATH`, `SystemRoot`, `TEMP`, `TMP`, `windir`, `PHP_FCGI_MAX_REQUESTS`) and can collide if two vhosts reference the same `php-cgi.exe` path with different `PHPRC` directories.
3. **Missing task cancellation & grandchild containment in Composer execution:** `composer_run_action` creates a local `CancellationToken::new()` that is never registered in `AppState`, and `run_composer_action_with_root()` kills only the immediate `php.exe` child (`child.start_kill()`) without a `localdev_win::JobObject` (`kill_on_job_close: true`). Long-running `create-project` / `install` workflows need cancellable task tracking, throttled progress events, Job Object containment, and `env_clear()` allow-listing.
4. **SQLite `projects` table gap & minor TS IPC drift:** `MIGRATION_V1` already defines `projects`, and `virtual_hosts.project_id` references it, but `MetadataDb` has zero `ProjectDbRow` CRUD methods and enforces case-sensitive `UNIQUE(root_path)` (unsafe for Windows case-insensitive paths). Separately, `src/types/ipc.ts` is missing the three `ErrorCode` variants added in Phase 4 (`PERMISSION_DENIED`, `ELEVATION_CANCELLED`, `CONFLICT`).

**Core Architectural Recommendation:**
- Create one new focused domain crate: **`crates/localdev-laravel`**.
- Use the **shared managed Apache instance** with per-project `<VirtualHost>` configs (one primary `httpd.exe` process, not per-project Apache daemons). Keep `php artisan serve` strictly deferred or opt-in secondary only (recommended: **defer `artisan serve` in v1 or isolate as an explicit fallback behind user confirmation**, with Apache as primary).
- Reuse `localdev-composer`, `localdev-php`, `localdev-apache`, `localdev-mysql`, `localdev-domains`, `localdev-win`, and `localdev-core` directly — **zero duplicated execution, VirtualHost, hosts, or MySQL admin code**.
- Keep **project deletion** and **automatic modification of existing project files** strictly out of scope for Phase 5.

---

## 2. Verified Current Architecture

Inspected directly against repository HEAD `7936e82` (not inferred from docs alone).

### 2.1 Cargo Workspace (11 Members)

| Member | Current Responsibility | Key Verified Modules |
| :--- | :--- | :--- |
| `crates/localdev-core` | Errors (`ErrorCode`, `ApiError`, `CoreError`), `StoragePaths`, `AppSettings`, `SecretRedactor`, `MetadataDb` (SQLite schema V4), `tracing` JSONL logger | `error.rs`, `paths.rs`, `config.rs`, `redaction.rs`, `db.rs`, `logging.rs` |
| `crates/localdev-win` | Win32 prerequisites, `GetExtendedTcpTable` ports, Credential Manager (`CredReadW`/`CredWriteW`/`CredDeleteW`), `ProcessIdentity`/`JobObject`/`CREATE_NO_WINDOW`, `SecureTempFile` (owner-only DACL, reparse-point check) | `prerequisites.rs`, `ports.rs`, `credentials.rs`, `process.rs`, `secure_file.rs` |
| `crates/localdev-process` | 9-state supervisor (`ProcessManager`), `HealthEvaluator` (`ProcessAlive`/`TcpPort`/`HttpGet`), bounded redacted output, PID+creation-time+exe recovery verification | `state.rs`, `config.rs`, `manager.rs`, `health.rs`, `diagnostics.rs`, `recovery.rs` |
| `crates/localdev-runtime` | Vendor guides, archive magic/hash verification, Zip Slip/bomb-proof extraction, atomic staging, `.localdev-runtime.json` rediscovery | `model.rs`, `verify.rs`, `extract.rs`, `registry.rs` |
| `crates/localdev-php` | Read-only external & managed PHP probing, 15-extension `LARAVEL_EXTENSIONS` matrix, PE DLL checks, line-preserving `php.ini` backup/validate/rollback, CA bundle import/wiring, `PhpCliSelection` | `model.rs`, `detect.rs`, `ini.rs`, `selection.rs`, `ca_bundle.rs` |
| `crates/localdev-composer` | PHAR validation, SHA-384 + optional OpenSSL `.sig`, isolated config, shell-free `ComposerAction` runner (including guarded `CreateProject`), `build_execution_context()` | `model.rs`, `detect.rs`, `verify.rs`, `install.rs`, `config.rs`, `selection.rs`, `execution.rs` |
| `crates/localdev-apache` | External/managed Apache 2.4 probing, PE module checks, isolated `httpd.conf` + `fcgid.conf`, default `<VirtualHost>` + `IncludeOptional vhosts/*.conf`, `vhost.rs` CRUD with `httpd -t/-S` rollback, `ap<pid>_shutdown` graceful stop | `model.rs`, `detect.rs`, `config.rs`, `fastcgi.rs`, `supervision.rs`, `vhost.rs`, `logs.rs` |
| `crates/localdev-mysql` | MySQL 8.4 LTS vs MariaDB boundary, isolated `my.ini` + `--validate-config`, non-empty & LTS guards, Credential Manager root secret, non-force-kill supervision, `mysql_async 0.37` TLS + `@@datadir` identity probe, DB/user admin, verified `mysqldump` backup/restore | `model.rs`, `detect.rs`, `config.rs`, `instance.rs`, `connection.rs`, `supervision.rs`, `admin.rs`, `backup.rs`, `logs.rs` |
| `crates/localdev-domains` | RFC 2606 `.test` validator, loopback IP allow-list, lossless byte-preserving `hosts` parser & managed-block codec, conflict detector, diff preview, SHA-256 backup catalog, DNS/HTTP probe, `ShellExecuteExW("runas")` client | `validate.rs`, `hosts_parser.rs`, `hosts_diff.rs`, `apply.rs`, `backup.rs`, `resolve.rs`, `elevation.rs` |
| `crates/localdev-helper` | Standalone elevated binary (`1.98 MiB` release; zero Tauri/Tokio/SQLite/network). Only `--version` or `--request <abs-json> --sha256 <64-hex>` | `main.rs` |
| `src-tauri` | Tauri 2 desktop shell, `AppState`, `orchestrator.rs` (MySQL→Apache start, Apache→MySQL graceful stop, exit safety), `domains_ipc.rs`, 82 typed IPC commands | `main.rs`, `lib.rs`, `orchestrator.rs`, `domains_ipc.rs` |

### 2.2 SQLite Schema (Version 4, Verified in `crates/localdev-core/src/db.rs`)

Existing tables:
- `schema_migrations` (`version`, `applied_at`) — currently `LATEST_SCHEMA_VERSION = 4`.
- `settings` (`key`, `value_json`, `updated_at`) — stores `AppSettings` (`deny_unknown_fields`).
- `runtimes` (extended in V2 with `metadata_json`, `install_status`, `verification_status`, `arch`).
- `mysql_instances` (extended in V3 with `exe_path`, `config_path`; **note:** `MysqlInstanceDbRow` omits those two fields).
- `services` (extended in V3 with `exe_path`, `runtime_id`, `config_path`, `data_dir`).
- **`projects` (already created in V1, unused):**
  - `id TEXT PRIMARY KEY`
  - `name TEXT NOT NULL`
  - `root_path TEXT NOT NULL UNIQUE`
  - `php_runtime_id TEXT REFERENCES runtimes(id)`
  - `domain TEXT`
  - `serve_mode TEXT NOT NULL CHECK (serve_mode IN ('apache', 'artisan'))`
  - `mysql_instance_id TEXT REFERENCES mysql_instances(id)`
  - `db_name TEXT`
  - `db_user TEXT`
  - `created_at TEXT NOT NULL`
- `virtual_hosts` (`project_id REFERENCES projects(id) ON DELETE SET NULL`, `domain UNIQUE`, extended in V4 with `include_ipv6`, `desired_hosts_sync`, `last_hosts_hash`, `last_synced_at`, `last_error`).
- `backups` (`kind CHECK IN ('mysql', 'config', 'hosts')`, `target_id`, `file_path`, `size_bytes`, `sha256`, `created_at`, `notes`).
- `tasks` (`id`, `kind`, `status`, `summary`, `log_path`, `error_message`, `started_at`, `finished_at`).

### 2.3 Tauri IPC, Capabilities & Security Boundaries

- **Capabilities (`src-tauri/capabilities/default.json`):** Only `core:default` and `dialog:allow-open`. No `shell` plugin, no broad `fs` permissions, no unrestricted `opener`.
- **CSP (`src-tauri/tauri.conf.json`):** `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src ipc: http://ipc.localhost;`.
- **External URLs:** `system_open_official_url` checks strict `ALLOWED_EXTERNAL_URLS` allow-list in Rust before calling `app.opener().open_url(...)`.
- **`AppState` (`src-tauri/src/lib.rs`):** `db: Mutex<MetadataDb>`, `redactor: SecretRedactor`, `process_manager: ProcessManager`, `stack_op_lock: tokio::sync::Mutex<()>`, `allow_exit: AtomicBool`, `_logging_guard: LoggingGuard`.
- **Total IPC commands:** **82** (`#[tauri::command]` count verified in `src-tauri/src/lib.rs`), including 9 domain commands delegating to `src-tauri/src/domains_ipc.rs`.
- **Note on `AppSettings`:** `default_php_runtime_id`, `default_composer_runtime_id`, `default_apache_runtime_id`, `apache_fastcgi_enabled`, `apache_php_runtime_id`, `apache_document_root`, `default_mysql_runtime_id`, `active_mysql_instance_id`.

### 2.4 Frontend Architecture (Verified in `src/`)

- **Framework:** React 19 + TypeScript + Vite + Tailwind v4 + `lucide-react` (no Zustand/TanStack Query yet).
- **State management:** Centralized inside `src/App.tsx` (1,649 lines, ~30 `useState` hooks).
- **Navigation:** Compact `w-48` sidebar with active sections: `System Doctor`, `Runtimes`, `Local Domains`, `Processes`, `App Logs`, `Settings`. `plannedModules` already contains a placeholder for `"Laravel Projects" (Phase 5)`.
- **Typed IPC layer:** `src/api/client.ts` (531 lines) and `src/types/ipc.ts` (893 lines).
- **Feature components:** `src/features/domains/DomainsPanel.tsx`, `src/features/processes/ProcessDiagnosticsPanel.tsx`, `src/features/runtimes/{RuntimeManagerPanel,PhpManagerSection,ComposerManagerSection,ApacheManagerSection,MysqlManagerSection}.tsx`, `src/components/ConfirmDialog.tsx`.

### 2.5 Code-vs-Docs Discrepancies Found During Audit

| # | Area | Finding | Impact on Phase 5 |
| :--- | :--- | :--- | :--- |
| 1 | `crates/localdev-composer/src/execution.rs` vs `crates/localdev-core/src/paths.rs` | `StoragePaths::default_projects_dir()` returns `<DataRoot>\projects`, which `validate_document_root()` allows — but `validate_create_project_target()` blocks *everything* inside `data_root` (including `<DataRoot>\projects`). | Must fix in Phase 5 M0/M1 so default project creation under `C:\LocalDev\projects\<name>` works without weakening internal-dir protections. |
| 2 | `crates/localdev-apache/src/config.rs` & `vhost.rs` | `fcgid.conf` (`LoadModule fcgid_module`) is only included when global `apache_fastcgi_enabled` is `true`, yet vhost PHP blocks use `<IfModule fcgid_module>`. Also `FcgidCmdOptions` in vhosts omits base Windows/recycling env vars and keys by `php-cgi.exe` path. | Must fix before enabling per-project PHP VirtualHosts to prevent silent PHP-as-plaintext exposure or `PHPRC` cross-talk between projects. |
| 3 | `crates/localdev-composer/src/execution.rs` & `src-tauri/src/lib.rs` | `composer_run_action` creates an unstored `CancellationToken::new()`; no `task_cancel` IPC exists; `child.start_kill()` lacks Job Object grandchild cleanup; `cmd.envs(&env)` merges ambient env instead of `env_clear()` allow-listing. | Must add task registry/cancellation, progress events, and Job Object wrapping for reliable `create-project` / `install` / Artisan tasks. |
| 4 | `crates/localdev-core/src/db.rs` | `projects` exists in V1 with case-sensitive `UNIQUE(root_path)`, lacks CRUD methods, and lacks Laravel/health/updated columns. `MysqlInstanceDbRow` omits V3 columns `exe_path`/`config_path`. | Requires Migration V5 (additive, `VACUUM INTO` backup) + `ProjectDbRow` CRUD methods. |
| 5 | `src/types/ipc.ts` vs `crates/localdev-core/src/error.rs` | Frontend `ErrorCode` union omits `PERMISSION_DENIED`, `ELEVATION_CANCELLED`, and `CONFLICT` added in Phase 4 M2. | Sync immediately during Phase 5 frontend prep. |
| 6 | `crates/localdev-core/src/db.rs` vs `crates/localdev-mysql/src/admin.rs` | `validate_sql_identifier` allows 1–64 chars for both DB names and usernames. MySQL 8.4 limits **usernames** to **32 characters** (DB names up to 64). | Enforce `<= 32` chars when generating or validating project MySQL usernames. |
| 7 | `crates/localdev-win/src/secure_file.rs` vs `localdev-core` | `MetadataDb::is_runtime_referenced()` already checks `projects.php_runtime_id`, which protects per-project PHP runtimes from deletion once rows are inserted! (Good — verify Composer runtime IDs are also added to that check.) | Extend `is_runtime_referenced()` to cover `projects.composer_runtime_id`. |

---

## 3. Existing Functionality That Can Be Reused

| Phase 5 Need | Existing Reusable API (Verified) | Crate / File | Notes |
| :--- | :--- | :--- | :--- |
| Storage layout & boundary checks | `StoragePaths::default_projects_dir()`, `StoragePaths::ensure_within()`, `StoragePaths::inspect_path_warnings()` | `localdev-core/src/paths.rs` | Reuse for path checks and space/length warnings. |
| Secret scrubbing | `SecretRedactor::register_secret()`, `SecretRedactor::redact()` | `localdev-core/src/redaction.rs` | Already redacts `DB_PASSWORD`, `APP_KEY`, `REDIS_PASSWORD`, `MAIL_PASSWORD`, `AWS_SECRET_ACCESS_KEY`, `Bearer`, `--password=`. Register generated DB passwords immediately. |
| Pre-migration backup & metadata DB | `MetadataDb::open()`, `MetadataDb::backup_to()` (`VACUUM INTO`), `record_task_start()`, `finish_task()`, `is_runtime_referenced()` | `localdev-core/src/db.rs` | Add V5 migration + `ProjectDbRow` CRUD methods only. |
| Credential storage | `store_secret()`, `read_secret()`, `delete_secret()` | `localdev-win/src/credentials.rs` | Reuse namespaced target `LocalDevStudio/project/<project-id>/db`. |
| Reparse-point & temp-file safety | `ensure_not_reparse_point()`, `SecureTempFile` | `localdev-win/src/secure_file.rs` | Reuse for project directory, `.env` staging, and log safety checks. |
| Child process isolation | `CREATE_NO_WINDOW`, `JobObject` | `localdev-win/src/process.rs` | Reuse `JobObject` (`kill_on_close: true`) for Composer & Artisan tasks. |
| Port inspection | `inspect_service_ports()`, `list_listening_tcp_ports()` | `localdev-win/src/ports.rs` | Reuse for Apache/MySQL port conflict diagnostics. |
| Per-project PHP resolution | `resolve_and_verify_cli_php()`, `discover_managed_php_installations()`, `LARAVEL_EXTENSIONS`, `PhpBuildInfo`, `PhpCliSelection` | `localdev-php/src/{selection,detect,model}.rs` | **Do not call `set_default_cli_php()`** for project PHP changes — `resolve_and_verify_cli_php()` never mutates global settings. |
| Composer execution & `create-project` | `build_execution_context(paths, db, explicit_php_runtime_id, explicit_composer_id)`, `run_composer_action_with_root()`, `ComposerAction::{CreateProject, Install, Update, Require, Remove, Validate, DumpAutoload}`, `validate_create_project_target()`, `validate_package_spec()`, `validate_stability()`, `validate_version_constraint()` | `localdev-composer/src/{selection,execution,model}.rs` | **Reuse directly.** Enhance with optional `JobObject`, cancellation token, and `<DataRoot>\projects` allow-rule. |
| Apache VirtualHosts | `VirtualHostSpec`, `upsert_virtual_host()`, `set_virtual_host_enabled()`, `remove_virtual_host()`, `list_virtual_hosts()`, `validate_server_name()`, `validate_vhost_id()`, `reload_managed_apache()`, `validate_fastcgi_integration()` | `localdev-apache/src/{vhost,fastcgi,supervision}.rs` | **Reuse directly.** Fix `mod_fcgid` inclusion & `FcgidCmdOptions` scoping first. |
| Local `.test` domains & UAC helper | `validate_local_domain()`, `build_hosts_diff_preview()`, `detect_external_conflicts()`, `check_domain_resolution()`, `compute_desired_entries_from_db()`, `preview_hosts_diff_impl()`, `apply_hosts_diff_impl()` | `localdev-domains` & `src-tauri/src/domains_ipc.rs` | Automatically picks up enabled `virtual_hosts` rows linked via `project_id`. Zero duplicated hosts code. |
| MySQL DB/user provisioning & backups | `connect_instance()`, `verify_instance_identity()`, `create_database()`, `list_databases()`, `list_tables()`, `create_user()`, `grant_database_privileges()`, `update_user_password()`, `delete_user()`, `list_users()`, `generate_strong_password()`, `validate_sql_identifier()`, `validate_mysql_host()`, `create_mysql_backup()`, `restore_mysql_backup()`, `list_mysql_backups()` | `localdev-mysql/src/{connection,admin,backup}.rs` | **Reuse directly.** Enforce 32-char max on generated MySQL usernames. |
| Stack orchestration | `stack_op_lock`, `execute_stack_start_all()`, `execute_stack_stop_all()`, `build_stack_status()` | `src-tauri/src/orchestrator.rs` | Reuse for "Start All / Stop All" and Apache reload locking. |
| UI confirmation primitives | `ConfirmDialog`, `DomainsPanel`, `HostsDiffPreview` modal pattern | `src/components/`, `src/features/domains/` | Follow the same explicit-approval confirmation UX. |

---

## 4. Proposed Phase 5 Functional Scope

### A. Laravel Project Discovery (Read-Only)
- **Manual folder picker** (Tauri `dialog:allow-open` directory mode) + optional read-only scan of `<DataRoot>\projects\` (one level deep, skipping symlinks/junctions).
- **Strict validation:** reject relative paths, `..` traversal, drive roots, OS directories (`Windows`, `Program Files`, `ProgramData`), LocalDev internal dirs (`data`, `config`, `backups`, `logs`, `cache`, `runtimes`), and Windows reparse points (`ensure_not_reparse_point`).
- **Laravel structure detection (pure read-only parsing, zero PHP execution required):**
  - Check `composer.json` (must be valid JSON <= 2 MB) and `artisan` file presence.
  - Detect `laravel/framework` requirement in `composer.json` (`require["laravel/framework"]`) and installed exact version from `composer.lock` (`packages[]` where `name == "laravel/framework"`), falling back to `vendor/laravel/framework` presence check.
  - Detect PHP constraint (`require["php"]`) and required PHP extensions (`require["ext-*"]`).
  - Detect `vendor/autoload.php`, `public/index.php`, `.env`, `.env.example`, `storage/`, `bootstrap/cache/`.
  - Compute structured `ProjectHealthReport`: `Healthy`, `IncompleteInstall` (missing `vendor/autoload.php`), `MissingEnv` (no `.env`), `MissingAppKey` (blank `APP_KEY`), `PhpIncompatible`, `MissingExtensions`, `DirectoryMissing`, `InvalidProject`, `UntrustedPath`.
- **Multi-version handling:** support Laravel 10.x, 11.x, 12.x, 13.x metadata parsing cleanly without assuming a single Laravel layout (e.g., detect presence of `bootstrap/app.php` vs legacy `app/Http/Kernel.php` purely for informational display).
- **Invariant:** Discovering or inspecting an existing project **never writes, creates, or modifies any file** inside that project directory.

### B. Create Laravel Project (Guided Wizard)
- **Inputs:** project name (validated slug + human display name), parent location (default `<DataRoot>\projects`, selectable), Laravel version selector (`latest stable`, `12.*`, `13.*`, or custom validated constraint), managed PHP runtime ID, managed Composer runtime ID, optional `.test` domain & VirtualHost auto-creation toggle, optional DB provisioning toggle (off or explicit preview).
- **Pre-flight checks (before invoking Composer):**
  - Validate target path with fixed `validate_create_project_target(target, Some(data_root))` — **refuse any non-empty directory**.
  - Validate selected PHP runtime exists, passes `resolve_and_verify_cli_php()`, meets selected Laravel major version's PHP requirement (e.g., Laravel 12 → PHP >= 8.2, Laravel 13 → PHP >= 8.3; verify dynamically or via curated table), and has required `LARAVEL_EXTENSIONS` enabled.
  - Check CA bundle presence (`inspect_managed_ca_bundle()`) and warn clearly if HTTPS downloads may fail.
  - Validate Composer execution context via `build_execution_context(paths, db, Some(php_id), Some(composer_id))`.
- **Execution:** **reuse `localdev-composer::run_composer_action_with_root()`** with `ComposerAction::CreateProject { package: "laravel/laravel", target_dir, version, stability: Some("stable"), prefer_dist: true }`.
  - Add cancellable task registry (`task_id` + `CancellationToken` stored in `AppState`), throttled progress events (`localdev://task-progress`), `JobObject` (`kill_on_job_close: true`), and full redacted task log in `<DataRoot>\logs\tasks\<task_id>.log`.
- **Failure recovery & cancellation:**
  - Never auto-delete user-chosen pre-existing directories; if LocalDev created the directory *freshly* for this task and Composer failed/was cancelled, report exact partial state and offer explicit user-confirmed *"Clean up incomplete folder"* (or leave intact for inspection).
- **Post-creation validation:** run the exact same read-only discovery/health scanner from Section A, register the project in SQLite, and optionally trigger VirtualHost creation + DB provisioning preview.

### C. Project Management
- **Register existing project:** validates structure (read-only), normalizes canonical path key (lowercase, stripped `\\?\`), rejects duplicate physical directories (even with different casing or trailing slashes), inserts into `projects`.
- **Unregister project (distinct from deletion!):**
  - Removes the SQLite `projects` row and project credential ref (if any — wait, prompt user if they want credential removed from Credential Manager; never drop the MySQL database or DB user silently!).
  - Offers optional checkbox: *"Disable & remove managed Apache VirtualHost (keeps project files)"* and separate link to preview `hosts` removal via Phase 4 UAC diff modal.
  - **Never deletes project files, `.env`, `vendor/`, or MySQL databases.** UI labels must clearly say **"Unregister Project (Keep Files)"**.
- **Rename display name:** updates `projects.name` only (never renames the directory on disk, never alters `ServerName` or DB name automatically).
- **Open project folder:** narrow Rust-validated command `project_open_folder(project_id)` — looks up `root_path` in SQLite, validates `ensure_not_reparse_point` + `is_dir()`, launches Explorer via `app.opener().open_path(...)` (never accepts raw arbitrary path strings from frontend!).
- **Open terminal in project directory (conditional/opt-in):**
  - Spawn `powershell.exe -NoExit` or `pwsh.exe` directly via `std::process::Command` with `.current_dir(validated_root)` (NO interpolated command string!). Optionally inject project-scoped `PATH` **solely inside that child terminal process** (prepending selected PHP dir & Composer shim/dir, never touching Windows user/system `PATH`!). Recommend `powershell.exe` or Windows Terminal (`wt.exe -d <dir>`) strictly using argv arrays after validating directory exists and is not a reparse point.
- **View metadata, health, and errors:** structured project detail panel showing Laravel version, PHP constraint vs assigned PHP, installed packages summary, VirtualHost/domain status, DB status, recent task logs, and project-specific `last_error`.

### D. Per-Project PHP Runtime
- **Per-project binding:** stored in `projects.php_runtime_id` (and mirrored to `virtual_hosts.php_runtime_id`). Changing a project's PHP runtime **never** modifies `AppSettings::default_php_runtime_id` or `AppSettings::apache_php_runtime_id`.
- **Compatibility validator (new module in `localdev-laravel`):**
  - Parse `composer.json` `require.php` (support `^`, `~`, `>=`, `>`, `<=`, `<`, `=`, `*`, `||` / `|`, AND ranges separated by space/comma) and compare against `PhpBuildInfo::{major, minor, patch}`.
  - Parse `composer.json` `require.ext-*` and cross-check against `PhpBuildInfo::enabled_extensions` and `available_extension_dlls` (distinguishing *"enabled"*, *"DLL present but disabled in php.ini"*, and *"DLL missing"*).
  - Check NTS x64 + `php-cgi.exe` presence when `serve_mode == 'apache'`.
- **PHP configuration isolation:** each managed PHP runtime already has isolated `<DataRoot>\config\php\<runtime-id>\php.ini` (`PHPRC`). Phase 5 does *not* generate per-project `php.ini` copies in v1 (avoids config sprawl); instead it clearly flags if toggling an extension affects other projects sharing that PHP version.
- **Interaction with Composer & Artisan:** always pass `Some(project.php_runtime_id)` into `build_execution_context()` and Artisan runner; never fall back silently to global PHP if the project has a pinned runtime.
- **Missing/removed runtime handling:**
  - `MetadataDb::is_runtime_referenced()` already blocks removing a PHP runtime referenced by `projects` or `virtual_hosts` (extend to check `composer_runtime_id` too).
  - If a runtime folder disappears on disk externally, mark the project health as `RuntimeMissing`, refuse Composer/Artisan/VirtualHost updates for that project with clear remediation (*"Re-select an installed PHP runtime"*), and **never silently switch** to another PHP version.

### E. Apache Integration (Reuse `localdev-apache`)
- **Document root detection:** default `<project_root>\public` if present and valid; refuse exposing `<project_root>` itself unless the user explicitly overrides with a clear security warning (Laravel root contains `.env` and `storage/`!).
- **Automatic VirtualHost creation:** reuse `upsert_virtual_host()` with `VirtualHostSpec { id: "proj-<short-id>", project_id: Some(id), server_name, document_root, port: settings.apache_port, php_runtime_id, allow_override: "All", enable_directory_listing: false, enabled: true }`.
  - Note: Laravel `public/.htaccess` requires `AllowOverride All` and `mod_rewrite` (already in `BASE_MODULES` in `localdev-apache/src/config.rs`).
- **Required prerequisite fix in `localdev-apache`:**
  1. Load `mod_fcgid.so` in `httpd.conf` whenever **either** global `apache_fastcgi_enabled` is `true` **or** any enabled managed VirtualHost specifies a `php_runtime_id` (otherwise `<IfModule fcgid_module>` silently skips PHP execution!).
  2. Emit complete `FcgidInitialEnv` / `FcgidCmdOptions` parity or isolate per-PHP-runtime `fcgid` wrapper definitions so `PHPRC`, `PATH`, `SystemRoot`, `TEMP`, `TMP`, `windir`, and `PHP_FCGI_MAX_REQUESTS == FcgidMaxRequestsPerProcess` remain accurate across multiple PHP versions! (Verify live with two distinct PHP NTS runtimes — e.g. 8.3 & 8.4 — serving concurrently from the same Apache process!)
  3. Validate `mod_fcgid` + PHP NTS x64 strictly before writing; refuse TS builds with clear remediation.
- **Enable/disable, port conflicts, validation, HTTP health check:** reuse `set_virtual_host_enabled()`, `httpd.exe -t/-S` auto-rollback, `inspect_service_ports()`, and `localdev-domains::check_domain_resolution()`.
- **Safe cleanup on unregister:** backup + `remove_virtual_host()` (touches only `<DataRoot>\config\apache\vhosts\<id>.conf`, never project files), followed by `reload_managed_apache()` if Apache is running.

### F. Local Domain Integration (Reuse `localdev-domains`)
- **Domain suggestion:** slugify project name → `<slug>.test` (lowercase ASCII `[a-z0-9-]`, max 63 chars, no leading/trailing hyphen), validated by `validate_local_domain()`.
- **Availability & conflict checks:** check uniqueness against SQLite `virtual_hosts.domain` (case-insensitive) AND external entries in live `hosts` via `detect_external_conflicts()`.
- **Synchronization:** because `domains_ipc::compute_desired_entries_from_db()` reads enabled `virtual_hosts`, Phase 5 links seamlessly to Phase 4's diff preview modal, `hosts` backup catalog, and elevated `localdev-helper.exe`.
- **Drift/inconsistency recovery:** reuse `DomainState` (`Active`, `VhostOnly`, `Disabled`, `Conflict`, `Drifted`, `Error`) computed in `domains_ipc::build_domain_status_list()`.
- **Strict invariant:** Phase 5 **never** modifies Windows `hosts` automatically during project create/import/start/unregister. Every `hosts` edit requires explicit user confirmation in the diff modal + UAC approval.

### G. Project Lifecycle — Shared Apache vs Dedicated Apache Decision

| Criterion | Shared Managed Apache (`httpd.exe` + VirtualHosts) *(Recommended)* | Dedicated Apache Process per Project |
| :--- | :--- | :--- |
| **Port ergonomics** | All projects share port `80` (or `8080`) with clean `http://app.test/` URLs | Requires unique port per project (`:8081`, `:8082`, …), ugly URLs |
| **Resource usage** | Single `httpd.exe` parent/child + pooled `php-cgi.exe` workers per PHP version | Multiplies RAM, handles, and socket overhead by N projects |
| **Reliability & complexity** | Reuses verified Phase 3D/3F `APACHE_PROCESS_ID`, `ap<pid>_shutdown`, `orchestrator.rs`, and `VirtualHost` engine | Duplicates supervisor specs, PID recovery, port allocation, and graceful stop for every project |
| **Isolation** | Per-vhost `DocumentRoot`, logs, `AllowOverride`, and PHP NTS version via `mod_fcgid` | Stronger crash isolation per project, rarely needed for local dev |
| **Parity with Laragon** | Matches Laragon's proven Windows workflow | Diverges from Laragon |

**Recommendation:** Use a **single shared managed Apache instance** for all Apache-served projects.
- **What "Start / Stop / Restart Project" means under shared Apache:**
  - **Start Project:** verify project health → ensure its VirtualHost is enabled → ensure shared Apache is running (or reload safely if vhost changed) → ensure linked MySQL instance is running (if project uses MySQL) → probe `http://<domain>:<port>/` health.
  - **Stop Project:** disable the project's VirtualHost (or pause route) + safe Apache reload (`-t` → graceful stop → start). **Does NOT stop shared Apache or MySQL** if other projects depend on them (displays clear message if Apache has 0 remaining enabled projects).
  - **Restart Project:** safe Apache reload + optional re-run health probe (and recycle any project background worker if later added).
  - **Start All / Stop All:** delegates directly to `orchestrator::execute_stack_start_all()` / `execute_stack_stop_all()` (respecting `stack_op_lock`, MySQL→Apache start order, Apache→MySQL graceful non-force-kill stop order).
- **Status & HTTP health monitoring:** poll lightweight loopback HTTP probe (`HEAD /` with `Host: <domain>` header, 2 s timeout, never following external redirects) plus filesystem/config checks. Distinguish *"Apache running, hosts not synced"* from *"HTTP 200 healthy"* vs *"HTTP 500 error"* (with quick link to project vhost error log + `storage/logs/laravel.log`).
- **`php artisan serve`:** **NOT the primary web server.** Keep deferred or behind explicit opt-in if approved in Open Questions (`OQ-5.2`), noting Windows PHP built-in server is single-threaded and unsuitable for concurrent asset/API requests.

### H. Database Integration (Reuse `localdev-mysql`)
- **One-click project database provisioning (explicit user action + preview):**
  1. Generate safe defaults: DB name `laravel_<slug>` (validated `^[a-zA-Z0-9_]{1,64}$`), DB user `<slug>_usr` (**capped at 32 chars** for MySQL 8.4 compatibility), host `127.0.0.1` (loopback only).
  2. Generate strong random password via `generate_strong_password()` and register immediately with `SecretRedactor`.
  3. Store password **only** in Windows Credential Manager under `LocalDevStudio/project/<project-id>/db` (never plaintext in SQLite!).
  4. Execute `create_database()`, `create_user()`, and `grant_database_privileges()` on the selected MySQL instance (scoped strictly to `<db_name>.*`, never `*.*`).
  5. Record `mysql_instance_id`, `db_name`, `db_user`, `db_credential_ref` in SQLite `projects`.
- **Safe `.env` handling:**
  - Read/parse `.env` with a **line-preserving parser** (preserving comments, blank lines, quoting, key ordering, CRLF/LF, and unknown keys).
  - **Mask secrets in UI** by default (`APP_KEY`, `DB_PASSWORD`, `*_SECRET`, `*_TOKEN`, `*_PASSWORD`, `*_KEY`).
  - **Never overwrite an existing `.env` silently:** always show a redacted before/after diff preview, create a timestamped backup in `<DataRoot>\backups\config\env\<project-id>.env.<timestamp>.bak`, write atomically (same-dir `.tmp` + `sync_all` + replace), and require explicit confirmation.
  - Note: `.env` on disk holds `DB_PASSWORD` because Laravel reads it at runtime; never echo it in IPC logs, `tracing`, task logs, or error DTOs.
  - **Test DB connection:** connect directly via `mysql_async` (reading password from Credential Manager or `.env` in Rust, zero CLI args) + `SELECT 1` + verify `DATABASE()` matches expected schema.
- **Backup & restore:** reuse `create_mysql_backup()`, `list_mysql_backups()`, and `restore_mysql_backup()` filtered to the project's `(mysql_instance_id, db_name)`.

### I. Laravel Development Utilities — Phase 5 vs Deferred

| Utility | Phase 5 Status | Execution Model & Safety Boundary | Cancellation / Error Handling |
| :--- | :--- | :--- | :--- |
| **Composer `install` / `update` / `dump-autoload`** | **Include (P5)** | Reuse `localdev-composer` with project PHP + `JobObject` + `env_clear()` allow-list | `CancellationToken` + timeout; redacted bounded output |
| **`artisan key:generate`** | **Include (P5)** | Typed allow-listed argv `[php_exe, -c, ini, artisan, key:generate, --no-interaction]`; refuses overwrite if `APP_KEY` already set unless explicit `force` confirmed | Backup `.env` before running; short timeout (30 s) |
| **`artisan migrate:status`** | **Include (P5)** | Read-only allow-listed argv (`migrate:status --no-interaction`) | Timeout 30 s; surface DB connection errors cleanly |
| **`artisan migrate`** | **Include (P5)** | Explicit user click + warning preview; runs `migrate --no-interaction` (no `--force` unless confirmed; never `migrate:fresh` / `migrate:reset` in default UX!) | Timeout 120 s; full redacted task log |
| **`artisan optimize:clear` / `cache:clear` / `config:clear` / `route:clear` / `view:clear`** | **Include (P5)** | Safe allow-listed cache-clearing commands | Timeout 30 s |
| **`artisan config:cache` / `route:cache` / `view:cache`** | **Include (P5)** | Allow-listed cache-building commands (note warning: `config:cache` freezes `.env` until cleared) | Timeout 30 s; clear error output |
| **`artisan storage:link`** | **Include (P5)** | Allow-listed command creating `public/storage` link | Timeout 30 s; detect existing link cleanly |
| **`artisan about` / `route:list --json`** | **Include (P5)** | Read-only structured diagnostic inspection | Timeout 30 s; bounded output |
| **Laravel logs (`storage/logs/*.log`)** | **Include (P5)** | Bounded, invalid-UTF-8-safe, secret-redacted Rust tail reader (mirroring `localdev-apache/src/logs.rs`) | Never loads multi-GB logs into RAM |
| **`.env` editor (line-preserving)** | **Include (P5)** | Structured read/preview/backup/atomic-write with secret masking | Explicit confirmation on save |
| **`artisan db:seed`** | **Optional / Confirm** | High-impact data mutation; require typed/explicit confirmation modal if included, or defer | Timeout 120 s |
| **`artisan queue:work`** | **Defer (Post-P5)** | Long-running daemon requiring dedicated supervisor entry, graceful `queue:restart`, memory cap, and exit-safety integration | Defer to avoid bloating Phase 5 |
| **`artisan schedule:work` / `schedule:run`** | **Defer (Post-P5)** | Recurring background task daemon; belongs with future worker/tray phase | Defer |
| **Arbitrary Artisan / shell commands** | **NEVER** | Violates zero-unrestricted-shell security policy | Permanently excluded |

---

## 5. Proposed Architecture and Data Model

### 5.1 New Crate: `crates/localdev-laravel`

Keep responsibilities crisp and pure-Rust (zero Tauri/WebView2 dependencies, testable standalone):

```text
crates/localdev-laravel/
├── Cargo.toml
├── src/
│   ├── lib.rs          # Public exports
│   ├── error.rs        # LaravelError -> localdev_core::ApiError mapping
│   ├── model.rs        # ProjectInfo, ProjectHealthReport, EnvDocument, ArtisanAction, etc.
│   ├── discover.rs     # Read-only validation, composer.json/composer.lock parser, health scanner
│   ├── compat.rs       # Semver matcher for require.php + ext-* matrix vs PhpBuildInfo
│   ├── env_file.rs     # Line-preserving .env parser, diff builder, secret masking, backup + atomic write
│   ├── artisan.rs      # Curated ArtisanAction enum -> shell-free argv runner (JobObject, timeout, cancel)
│   ├── provision.rs    # Orchestrates MySQL DB/user creation + Credential Manager + .env diff preview
│   ├── logs.rs         # Bounded redacted reader for storage/logs/*.log
│   └── registry.rs     # Registration, unregister, rename, duplicate canonical-path check, staleness handling
└── tests/
    ├── discovery_and_compat.rs
    ├── env_and_logs.rs
    └── laravel_integration.rs   # Real PHP + Composer + Apache + MySQL E2E (isolated temp dir)
```

### 5.2 SQLite Migration V5 Design (`crates/localdev-core/src/db.rs`)

Because `projects` already exists in V1, **Migration V5 is strictly additive** (backed up via `VACUUM INTO` to `metadata.sqlite.v4.bak` automatically by `MetadataDb::run_migrations()`):

```sql
-- Migration V5: Phase 5 Laravel Project Manager columns
ALTER TABLE projects ADD COLUMN canonical_root_key TEXT;
ALTER TABLE projects ADD COLUMN laravel_version TEXT;
ALTER TABLE projects ADD COLUMN php_requirement TEXT;
ALTER TABLE projects ADD COLUMN composer_runtime_id TEXT REFERENCES runtimes(id);
ALTER TABLE projects ADD COLUMN vhost_id TEXT REFERENCES virtual_hosts(id) ON DELETE SET NULL;
ALTER TABLE projects ADD COLUMN db_credential_ref TEXT;
ALTER TABLE projects ADD COLUMN health_status TEXT NOT NULL DEFAULT 'unknown';
ALTER TABLE projects ADD COLUMN last_health_check_at TEXT;
ALTER TABLE projects ADD COLUMN last_error TEXT;
ALTER TABLE projects ADD COLUMN updated_at TEXT;

-- Prevent duplicate registration of the same physical Windows directory regardless of case.
CREATE UNIQUE INDEX IF NOT EXISTS idx_projects_canonical_root_key
    ON projects(canonical_root_key)
    WHERE canonical_root_key IS NOT NULL;
```

**Why `canonical_root_key`?**
- SQLite's existing `UNIQUE(root_path)` is binary case-sensitive. On Windows, `D:\Apps\Shop` and `d:\apps\shop` are the same physical directory.
- Compute `canonical_root_key = strip_verbatim_path(canonical_path).replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase()`.
- On migration, backfill any existing rows (currently 0 in production) and enforce `UNIQUE` via `idx_projects_canonical_root_key`.
- Also extend `MetadataDb::is_runtime_referenced()` to include `SELECT COUNT(*) FROM projects WHERE composer_runtime_id = ?1`.
- **Note on `db_credential_ref`:** stores **only** the Windows Credential Manager target string (e.g. `LocalDevStudio/project/<id>/db`), **never** the password itself.

### 5.3 Handling Directory Moves, Missing Directories & Stale Metadata
- **Moved or deleted externally:** never auto-delete the SQLite row. Mark `health_status = 'directory_missing'`, disable Start/Artisan/Composer actions, display exact last-known path, and offer **Relocate Folder…** (re-validates canonical path & updates `root_path` + `canonical_root_key` + offers vhost update) or **Unregister Project**.
- **Renamed externally:** same as moved — never blindly follow symlinks or guess paths.
- **Database dropped externally:** connection health probe detects unknown database; project shows `db_missing` diagnostic without auto-recreating anything.

### 5.4 Task Registry & Cancellation Infrastructure (`src-tauri/src/tasks.rs`)
Add a small shared `TaskRegistry` in `AppState`:
- `active: tokio::sync::Mutex<HashMap<String, CancellationToken>>`
- `project_locks: tokio::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>` (prevents concurrent Composer/Artisan/DB/`.env`/vhost mutations on the same project!)
- Emits throttled `localdev://task-progress` events (capped at ~10 events/sec) while streaming full redacted output to `<DataRoot>\logs\tasks\<task_id>.log`.
- Exposes `task_cancel(task_id)` and `task_list(limit)`.

---

## 6. Typed IPC Design

All request structs use `#[serde(deny_unknown_fields)]`. All commands return `Result<T, ApiError>` and never accept raw shell strings, raw passwords in logs, or unvalidated arbitrary paths.

| Command | Input DTO / Params | Return Type | Notes |
| :--- | :--- | :--- | :--- |
| `project_list` | `()` | `Vec<ProjectSummaryView>` | Combines SQLite row + live vhost/domain/health summary |
| `project_inspect_directory` | `{ path: String }` | `ProjectInspectionReport` | Strictly read-only scan before import |
| `project_register` | `{ name, root_path, php_runtime_id?, composer_runtime_id? }` | `ProjectSummaryView` | Validates Laravel dir, rejects duplicate `canonical_root_key` |
| `project_create` | `{ name, parent_dir, folder_name, laravel_version?, php_runtime_id, composer_runtime_id, create_vhost, domain?, provision_db }` | `{ task_id: String }` | Async task; reuses `ComposerAction::CreateProject`; emits `localdev://task-progress` |
| `project_unregister` | `{ project_id, remove_vhost: bool, remove_credential_ref: bool }` | `UnregisterResult` | Never deletes files or MySQL DB! |
| `project_rename` | `{ project_id, name }` | `ProjectSummaryView` | Updates display name only |
| `project_relocate` | `{ project_id, new_root_path }` | `ProjectSummaryView` | Re-validates structure & canonical uniqueness |
| `project_update_runtimes` | `{ project_id, php_runtime_id?, composer_runtime_id? }` | `ProjectCompatReport` | Never alters global `default_php_runtime_id` |
| `project_check_health` | `{ project_id }` | `ProjectHealthReport` | Read-only fs + PHP compat + HTTP + DB ping |
| `project_start` | `{ project_id }` | `ProjectLifecycleResult` | Enables vhost, ensures Apache/MySQL running, probes HTTP |
| `project_stop` | `{ project_id }` | `ProjectLifecycleResult` | Disables vhost + safe Apache reload (leaves shared stack intact) |
| `project_restart` | `{ project_id }` | `ProjectLifecycleResult` | Safe Apache reload + health probe |
| `project_sync_vhost` | `{ project_id, domain, document_root_subdir?, enabled }` | `VirtualHostApplyResult` | Reuses `localdev-apache::upsert_virtual_host`; never touches `hosts` |
| `project_open_folder` | `{ project_id }` | `()` | Narrow Rust lookup + reparse check |
| `project_open_terminal` | `{ project_id }` | `()` | Narrow Rust argv launch in project dir with optional child-only PHP env |
| `project_provision_db_preview` | `{ project_id, mysql_instance_id, db_name, db_user }` | `DbProvisionPreview` | Validates identifiers (user <= 32 chars), checks collisions |
| `project_provision_db_apply` | `{ project_id, mysql_instance_id, db_name, db_user, update_env: bool, confirmed: bool }` | `DbProvisionResult` | Requires `confirmed: true`; CredMan storage; optional `.env` preview |
| `project_test_db_connection` | `{ project_id }` | `DbConnectionCheck` | Uses `mysql_async` + CredMan/env (zero CLI args) |
| `project_env_read` | `{ project_id, reveal_keys?: Vec<String> }` | `EnvView` | Masks secrets by default |
| `project_env_preview_update` | `{ project_id, updates: Vec<EnvEdit> }` | `EnvDiffPreview` | Redacted diff preview + SHA-256 TOCTOU hash |
| `project_env_apply_update` | `{ project_id, expected_sha256, updates, confirmed: bool }` | `EnvApplyResult` | Requires `confirmed: true`; timestamped backup + atomic replace |
| `project_artisan_run` | `{ project_id, action: ArtisanAction, confirmed_destructive?: bool }` | `{ task_id: String }` | Curated enum only; zero shell strings |
| `project_composer_run` | `{ project_id, action: ComposerAction }` | `{ task_id: String }` | Reuses `localdev-composer` with project PHP/Composer |
| `project_read_logs` | `{ project_id, filename?, max_lines }` | `LogTailResult` | Bounded redacted reader under `storage/logs/` |
| `task_cancel` | `{ task_id: String }` | `bool` | Signals stored `CancellationToken` |
| `task_list` | `{ limit?: usize }` | `Vec<TaskRecord>` | Recent task history from SQLite |

Also sync `src/types/ipc.ts` `ErrorCode` with `PERMISSION_DENIED`, `ELEVATION_CANCELLED`, and `CONFLICT`.

---

## 7. Frontend UX Plan

Promote **Laravel Projects** from `plannedModules` in `src/App.tsx` to an active sidebar item right below `System Doctor` (or between `System Doctor` and `Runtimes`). Put all new UI in `src/features/projects/` so `src/App.tsx` stays lean:

```text
src/features/projects/
├── ProjectsPanel.tsx         # Dashboard table/cards + search + Start/Stop All + actions
├── ProjectCreateWizard.tsx   # Multi-step guided create-project modal with live preflight checks
├── ProjectImportModal.tsx    # Folder picker + read-only inspection preview before register
├── ProjectDetailView.tsx     # Tabbed detail view: Overview | Runtime | Domain | Database | Tools | .env | Logs
├── ProjectEnvEditor.tsx      # Line-preserving .env table with masked secrets & diff confirmation modal
└── ProjectTaskDrawer.tsx     # Compact live/recent task status with Cancel button & redacted log view
```

**UX Principles:**
- Match existing compact desktop density (`text-xs`, slate/sky/emerald/amber/red semantic badges, `lucide-react`, dark/light mode).
- **Dashboard:** compact table/card list showing Project Name, Laravel Version, PHP Runtime badge (with warning icon if incompatible), Domain link (effective URL incl. port, e.g. `http://shop.test:8080/`), DB name, Health status pill, and quick Start / Stop / Open / Details buttons.
- **Create Wizard (3 compact steps):** (1) Name & Location + Laravel Version → (2) PHP & Composer Runtimes with live compatibility checklist → (3) Optional `.test` VirtualHost & MySQL DB preview (clearly noting `hosts` sync still requires Phase 4 UAC diff modal) → Review & Create.
- **Safety UX:**
  - Unregister dialog clearly states *"Your project files and MySQL database will NOT be deleted."*
  - `.env` changes show a masked before/after diff preview requiring explicit confirmation.
  - Database provisioning preview shows scoped privileges (`<db_name>.*`, loopback only).
  - Running tasks show a prominent **Cancel** button and redacted streaming output.
- Do not redesign unrelated panels (`System Doctor`, `Runtimes`, `Local Domains`, `Processes`, `App Logs`, `Settings`).

---

## 8. Security Threat Model

| # | Threat | Attack / Failure Scenario | Required Phase 5 Mitigation |
| :--- | :--- | :--- | :--- |
| 1 | **Path Traversal** | `project_dir` or `.env` or `log` path contains `..`, absolute escape, or null byte | `StoragePaths::ensure_within()`, canonical boundary checks, reject `..`/control chars/drive roots/OS dirs/internal LocalDev dirs |
| 2 | **Symlinks / Reparse Points** | Junction inside `<DataRoot>\projects\` or `storage/logs/laravel.log` pointing to `C:\Windows\` or user SSH keys | Call `localdev_win::ensure_not_reparse_point()` before reading `.env`, tailing logs, opening Explorer/terminal, or creating/modifying VirtualHosts |
| 3 | **Malicious Project Directory** | Imported repo has crafted `composer.json` scripts or fake `artisan` | **Discovery is strictly read-only (zero PHP/Composer execution on import!)**; clearly warn before running `composer install` or `artisan` in newly imported untrusted projects |
| 4 | **Composer Package / Script Execution** | Arbitrary flags (`--working-dir=...`) or malicious package name | Reuse `validate_package_spec()`, `validate_stability()`, `validate_version_constraint()`, `env_clear()` allow-list, `JobObject` containment, `--no-interaction --no-ansi` |
| 5 | **Untrusted Artisan Commands** | IPC accepts raw string `"tinker --execute=..."` or `"env"` | Curated Rust `ArtisanAction` enum only; fixed argv vectors; zero `cmd.exe` / `powershell.exe -Command` |
| 6 | **`.env` Secret Exposure** | `APP_KEY`, `DB_PASSWORD`, API tokens leak into logs, task output, UI screenshots, or diagnostic bundles | Mask secrets by default in UI; pass `.env` diffs redacted; register secrets with `SecretRedactor`; exclude `.env` from diagnostic exports |
| 7 | **Database Credential Leakage** | Passwords passed as `-psecret`, stored in SQLite, or logged in errors | Windows Credential Manager (`LocalDevStudio/project/<id>/db`); `mysql_async` in-memory TLS or owner-only `SecureTempFile`; `SecretRedactor`; zero plaintext in SQLite |
| 8 | **Concurrent Project Operations** | User clicks `Create` / `Install` / `Migrate` / `.env Save` simultaneously on same project | Per-project `tokio::sync::Mutex<()>` in `TaskRegistry` + existing `stack_op_lock` for Apache reloads + SHA-256 TOCTOU guard on `.env` writes |
| 9 | **Accidental Project Deletion** | Bug or misclick deletes developer source code or MySQL DB | No file-deletion IPC in Phase 5; `project_unregister` removes metadata row (and optional vhost config only) |
| 10 | **Runtime Removal While in Use** | User deletes PHP 8.3 while a project pins PHP 8.3 | `MetadataDb::is_runtime_referenced()` covers `projects.php_runtime_id`, `virtual_hosts.php_runtime_id`, and (V5) `projects.composer_runtime_id`; refuse silent fallback |
| 11 | **Apache Config Injection / PHP Exposure** | Crafted `ServerName`, path quotes, CRLF, or disabled `mod_fcgid` serving `.php` as plaintext | Strict `validate_server_name()`, `format_apache_path()`, `httpd.exe -t/-S` auto-rollback, AND ensure `mod_fcgid` is loaded whenever any enabled vhost uses PHP |
| 12 | **Local Domain Conflicts** | Registering `app.test` colliding with existing vhost or unmanaged `hosts` entry | Case-insensitive uniqueness in SQLite + `detect_external_conflicts()` from `localdev-domains`; never auto-edit `hosts` |
| 13 | **Process Identity & Orphan Recovery** | Cancelled `composer create-project` or crashed Apache leaves orphaned `php.exe` / `php-cgi.exe` | Attach `JobObject` (`kill_on_job_close: true`) to Composer & Artisan child processes; keep Phase 3F identity checks (`PID + creation_time + exe_path`) for Apache/MySQL |

**Preserved Global Invariants:** never overwrite user projects; never silently delete user data; never expose secrets in logs; never modify Windows `PATH`; never modify external Laragon/XAMPP installations; never modify Windows `hosts` without explicit confirmation + UAC; never force-kill MySQL; never trust PID alone; never claim functionality without real tests.

---

## 9. Testing Strategy

### 9.1 Unit & Component Tests (Isolated Temp Dirs — Run on Every Commit)
- **`localdev-core`:** Migration V4 → V5 upgrade with `VACUUM INTO` backup; `ProjectDbRow` CRUD; `idx_projects_canonical_root_key` Windows case-insensitive duplicate rejection; `is_runtime_referenced()` with `php_runtime_id` and `composer_runtime_id`.
- **`localdev-composer`:** `validate_create_project_target()` allows `<DataRoot>\projects\<new-app>` while still refusing `<DataRoot>` root, `data`, `config`, `backups`, `logs`, `cache`, `runtimes`, OS dirs, and non-empty dirs; `env_clear()` allow-list test.
- **`localdev-apache`:** `httpd.conf` loads `mod_fcgid.so` when a vhost pins PHP even if global `apache_fastcgi_enabled` is `false`; multi-PHP vhost rendering (`PHPRC` + `FcgidMaxRequestsPerProcess == PHP_FCGI_MAX_REQUESTS` parity); injection/CRLF rejection.
- **`localdev-laravel`:**
  - Discovery tests (valid Laravel 10/11/12/13 fixtures, missing `artisan`, missing `vendor/`, missing `.env`, malformed `composer.json`, oversized `composer.json`, non-Laravel PHP project).
  - Path traversal & Windows junction/reparse-point refusal tests.
  - PHP semver & `ext-*` compatibility tests (`^8.2`, `>=8.2 <8.4`, `^8.2|^8.3`, missing DLL vs disabled DLL).
  - `.env` round-trip preservation tests (comments, blank lines, quotes, CRLF/LF, duplicate keys, empty values, TOCTOU hash mismatch, secret masking, backup creation, atomic replace).
  - `ArtisanAction` argv tests (zero shell, injection refusal, destructive confirmation gate).
  - Redacted Laravel log tail tests (invalid UTF-8, huge file truncation, `APP_KEY`/`DB_PASSWORD` scrubbing).
  - Unregister tests (metadata removed, optional vhost removed, project files untouched).
- **Frontend (Vitest + RTL):**
  - Projects dashboard empty/loaded/incompatible/missing-dir states.
  - Create wizard preflight blocking on non-empty dir or incompatible PHP.
  - `.env` editor secret masking + apply disabled until diff confirmed.
  - Unregister confirmation wording (*"Keep Files"*).
  - `ErrorCode` sync check (`PERMISSION_DENIED`, `ELEVATION_CANCELLED`, `CONFLICT`).

### 9.2 Integration Tests (Isolated Temp `<DataRoot>`, Ephemeral Loopback Ports)
- **Project Registration & Duplicate Guard:** register `App`, reject lowercase duplicate `app`, rename display name (disk path unchanged), unregister (assert project files SHA-256 intact).
- **Composer Cancellation & Failure Recovery:** mock/fixture slow PHP script spawning a grandchild process → trigger `task_cancel` → assert grandchild terminated via `JobObject` and task marked `Cancelled`.
- **VirtualHost + Multi-PHP Isolation:** real Apache 2.4 + `mod_fcgid` + two distinct PHP NTS runtimes (if available locally) serving two separate projects simultaneously, verifying each returns its own PHP version and `php.ini` (`PHPRC`) without cross-talk, and verifying zero `.php` source leak when global FastCGI is off.
- **MySQL Provisioning & `.env` Safety:** real isolated MySQL 8.4 LTS instance → provision DB + 32-char-capped user → verify scoped privileges (`SELECT` on project DB succeeds, `CREATE DATABASE` / `mysql.user` fails) → update `.env` with backup → verify canary password appears **0 times** across all logs, SQLite DB, and task logs!
- **Concurrent Operation Lock:** dispatch two concurrent mutations on the same project ID → verify second fails cleanly with `ErrorCode::Conflict` or serializes safely without corrupting `.env` or vhost config.
- **Process Recovery & Identity Safety:** verify Apache/MySQL restart/recovery preserves Phase 3F identity checks (`PID + creation_time + exe_path`).
- **End-to-End Laravel Flow *(requires explicit user approval if downloading Laravel packages / accessing Packagist)*:**
  - Create real Laravel project in isolated temp `<DataRoot>\projects\smoke-app` → provision DB → update `.env` → `key:generate` → `migrate` → configure `smoke-app.test` VirtualHost → probe Apache with `Host: smoke-app.test` on ephemeral port (NO real Windows `hosts` edit!) → assert `HTTP 200` + live DB query succeeds + `PATH` unchanged + Laragon untouched + zero canary password leaks.

### 9.3 Explicitly Gated Tests (Require Separate User Approval)
- Any real Packagist / internet download during `composer create-project laravel/laravel`.
- Any real Windows `hosts` / UAC test (Phase 4 `OQ-4.4` remains separately gated).

---

## 10. Milestone-by-Milestone Implementation Roadmap

Recommended implementation order minimizes rework by clearing prerequisite bugs and data foundations before building discovery, lifecycle, database, and UI layers:

### M0 — Prerequisite Hardening & IPC Drift Sync
- **Objective:** Close the 4 real-code gaps discovered during the Phase 5 audit.
- **Files/crates:** `crates/localdev-composer/src/execution.rs`, `crates/localdev-apache/src/{config,vhost,fastcgi}.rs`, `crates/localdev-mysql/src/admin.rs`, `src/types/ipc.ts`.
- **Dependencies:** None.
- **Implementation:**
  - Allow `<DataRoot>\projects\<subdir>` in `validate_create_project_target()` while keeping internal dirs blocked.
  - Ensure `env_clear()` allow-list + optional `JobObject` (`kill_on_job_close: true`) + `CancellationToken` in `run_composer_action_with_root()`.
  - Ensure `httpd.conf` includes `mod_fcgid.so` whenever any enabled vhost specifies `php_runtime_id`, and fix `FcgidCmdOptions` env completeness / PHP-version collision safety.
  - Enforce `<= 32` chars for MySQL usernames (`validate_mysql_username`).
  - Add `PERMISSION_DENIED`, `ELEVATION_CANCELLED`, `CONFLICT` to `src/types/ipc.ts`.
- **Security:** Eliminates PHP-as-plaintext exposure risk and Composer grandchild orphans.
- **Tests:** Targeted unit & Apache/Composer regression tests.
- **Acceptance Criteria:** All existing 132 Rust + 11 Vitest tests pass plus new regression tests for `<DataRoot>\projects\`, `mod_fcgid` inclusion, Job Object cancel, and 32-char usernames.
- **Expected Commit:** `fix: harden Composer target/env/cancel, Apache vhost FastCGI, and MySQL username limits`
- **Risks & Rollback:** Low risk; isolated surgical fixes, easily reverted per crate.

### M1 — SQLite Migration V5, `ProjectDbRow` CRUD & `TaskRegistry`
- **Objective:** Establish persistent project metadata storage and cancellable per-project task locking.
- **Files/crates:** `crates/localdev-core/src/db.rs`, `src-tauri/src/{lib,tasks}.rs`.
- **Dependencies:** M0.
- **Implementation:** Add Migration V5 (Section 5.2), `ProjectDbRow` CRUD (`upsert_project`, `get_project`, `get_project_by_canonical_key`, `list_projects`, `delete_project`, `update_project_health`), extend `is_runtime_referenced()` for `composer_runtime_id`, add `TaskRegistry` (`CancellationToken` map + per-project async mutex + throttled `localdev://task-progress` emitter) and `task_cancel` / `task_list` IPC.
- **Security:** Case-insensitive `idx_projects_canonical_root_key`, `VACUUM INTO` backup before V5, no passwords stored in SQLite.
- **Tests:** V4→V5 migration backup test, CRUD tests, duplicate casing test, runtime reference block test, `task_cancel` test.
- **Acceptance Criteria:** Clean upgrade from V4 DB preserves all rows; duplicate Windows paths rejected; concurrent tasks locked per project.
- **Expected Commit:** `feat: add SQLite Migration V5, project CRUD, and cancellable task registry`
- **Risks & Rollback:** Additive schema with automatic `metadata.sqlite.v4.bak`.

### M2 — `crates/localdev-laravel`: Discovery, Compatibility & `.env` Engine
- **Objective:** Create pure-Rust Laravel inspection, PHP requirement matching, line-preserving `.env` editing, and redacted log reader.
- **Files/crates:** `Cargo.toml`, `crates/localdev-laravel/{Cargo.toml, src/{lib,error,model,discover,compat,env_file,logs,registry}.rs}`.
- **Dependencies:** M1.
- **Implementation:** Read-only `composer.json`/`composer.lock` parser, health report, semver + `ext-*` compatibility checker against `PhpBuildInfo`, line-preserving `.env` editor with secret masking/diff/backup/atomic replace, bounded redacted `storage/logs/*.log` tailer, registration/unregister/rename/relocate logic.
- **Security:** Reparse-point checks, path boundary validation, zero execution during discovery, 2 MB JSON cap.
- **Tests:** Unit test suite covering fixtures, invalid/malicious paths, PHP ranges, `.env` round-trips, TOCTOU hash mismatch, secret masking, unregister file preservation.
- **Acceptance Criteria:** Zero files modified on discovery/import; all unit tests & clippy clean.
- **Expected Commit:** `feat: add localdev-laravel discovery, PHP compat, .env editor, and log reader`
- **Risks & Rollback:** New isolated crate; zero impact on existing runtime crates.

### M3 — Project Creation, Curated Artisan Runner & MySQL Provisioning
- **Objective:** Wire Composer `create-project`, allow-listed Artisan execution, and scoped MySQL DB/user provisioning with Credential Manager.
- **Files/crates:** `crates/localdev-laravel/src/{artisan,provision}.rs`.
- **Dependencies:** M0, M2.
- **Implementation:** Curated `ArtisanAction` enum (`key:generate`, `migrate:status`, `migrate`, cache clears/caches, `storage:link`, `about`, `route:list`), `JobObject` + `CancellationToken` + `env_clear()` execution, DB provisioning orchestrating `localdev-mysql` + `LocalDevStudio/project/<id>/db` + `.env` diff preview.
- **Security:** Zero shell strings, `confirmed: true` gate for destructive migrations/overwrites, canary-secret non-leakage, loopback-only DB grants.
- **Tests:** Artisan argv injection tests, real PHP Artisan fixture tests, real isolated MySQL 8.4 DB provisioning + privilege boundary + canary scan test.
- **Acceptance Criteria:** Provisioned user accesses only its own DB; zero canary leaks across logs/SQLite; cancellation kills subprocess tree.
- **Expected Commit:** `feat: add typed Artisan runner and scoped MySQL project provisioning`
- **Risks & Rollback:** Moderate complexity; keep `artisan` fixture-testable offline and live E2E gated.

### M4 — Project Lifecycle, Apache VirtualHost & Local Domain Integration
- **Objective:** Connect projects to shared Apache VirtualHosts, Phase 4 `.test` domain views, and safe Open Folder / Open Terminal helpers.
- **Files/crates:** `src-tauri/src/projects_ipc.rs`, `src-tauri/src/lib.rs`, `src-tauri/capabilities/default.json` (if needed — prefer Rust-only `opener` calls).
- **Dependencies:** M1, M2, M3.
- **Implementation:** Wire all `project_*` IPC commands (Section 6), reuse `upsert_virtual_host`/`set_virtual_host_enabled`/`remove_virtual_host`, reload shared Apache safely under `stack_op_lock`, surface Phase 4 `DomainStatusView`, implement narrow Rust-validated `project_open_folder` & `project_open_terminal`.
- **Security:** `#[serde(deny_unknown_fields)]`, `confirmed: true` enforced in Rust for `.env`/DB/hosts actions, zero automatic `hosts` edits, reparse-point checks on open.
- **Tests:** IPC contract tests, concurrent lock tests, multi-project VirtualHost + PHP version isolation test, unregister cleanup test (files intact).
- **Acceptance Criteria:** All `project_*` commands registered, clippy clean, zero regressions in existing 82 commands.
- **Expected Commit:** `feat: wire typed Laravel project IPC, Apache VirtualHost sync, and lifecycle`
- **Risks & Rollback:** Keep isolated in `src-tauri/src/projects_ipc.rs` mirroring `domains_ipc.rs`.

### M5 — Compact Frontend Project Manager UI
- **Objective:** Build the polished Laravel Project Manager UI in `src/features/projects/` and promote it from `plannedModules`.
- **Files/crates:** `src/types/ipc.ts`, `src/api/client.ts` (or `src/api/projects.ts`), `src/features/projects/*`, `src/App.tsx`.
- **Dependencies:** M4.
- **Implementation:** Dashboard table/cards, Create Wizard (3 steps), Import modal, tabbed Detail View, `.env` masked diff editor, live Task Drawer with Cancel button, clear Unregister (*Keep Files*) modal, link to Phase 4 Local Domains for UAC `hosts` sync.
- **Security:** Secrets masked by default; explicit confirmation checkboxes for `.env` save, DB provision, `migrate`, and `hosts` sync; safe plain-text rendering of logs.
- **Tests:** Vitest + RTL tests for key safety flows, `npm run typecheck`, `npm run build`.
- **Acceptance Criteria:** Complete UI workflow works cleanly in dark/light mode with crisp loading, success, and error states.
- **Expected Commit:** `feat: add Laravel Project Manager UI, wizard, and .env diff editor`
- **Risks & Rollback:** Modular components under `src/features/projects/` limit blast radius on `App.tsx`.

### M6 — Real-Binary End-to-End Verification & Phase 5 Report
- **Objective:** Execute full automated + approved live E2E verification and record `PHASE-5-VERIFICATION.md`.
- **Files/crates:** `src-tauri/tests/projects_integration.rs`, `PHASE-5-VERIFICATION.md`, `ROADMAP.md`, `ARCHITECTURE.md`, `TESTING-STRATEGY.md`.
- **Dependencies:** M5.
- **Implementation:** Automated integration tests (isolated temp dirs, ephemeral ports, canary password scan, Laragon integrity check, `PATH` invariance); gated live Packagist `create-project` E2E test executed only with explicit approval.
- **Acceptance Criteria:** `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm run typecheck`, `npm test -- --run`, `npm run build`, and `cargo build --release` all pass.
- **Expected Commit:** `test: add Phase 5 Laravel project integration tests and verification report`

---

## 11. Dependencies and Key Risks

| Risk | Severity | Likelihood | Mitigation |
| :--- | :--- | :--- | :--- |
| **`mod_fcgid` `PHPRC` collision across two projects using same PHP version or `fcgid` disabled** | High | High | Fix in M0; verify live with 2 PHP NTS builds serving concurrently in M4/M6. |
| **Packagist / network / Windows Defender slowness during `create-project`** | Medium | High | Long configurable timeout, `JobObject` cancel, CA bundle pre-check, Defender exclusion guide (never auto-edit Defender). |
| **MySQL username > 32 chars failure** | Medium | Medium | Enforce 32-char limit in M0 + slug truncation helper with uniqueness suffix. |
| **`.env` corruption on crash or concurrent edit** | High | Low | Timestamped backup + SHA-256 TOCTOU check + same-dir `.tmp` + `sync_all` + atomic replace + per-project mutex. |
| **Unsigned `localdev-helper.exe` shows "Unknown Publisher" UAC** | Low | Certain | Already documented in Phase 4; resolved by Authenticode signing in Phase 7. |
| **External PHP NTS runtime availability for multi-PHP tests** | Medium | Medium | Host already verified with PHP 8.4.29 NTS in Phase 3F; additional NTS version tests require explicit download approval. |
| **`src/App.tsx` growing too large (currently 1,649 lines)** | Medium | High | Encapsulate all Phase 5 UI in `src/features/projects/` and `src/api/projects.ts` (avoiding unrelated refactor churn). |

---

## 12. Explicit Out-of-Scope Decisions (Excluded from Phase 5 v1)

| Feature | Decision | Rationale |
| :--- | :--- | :--- |
| **Docker & WSL2** | Excluded | Contradicts lightweight native Windows mission. |
| **Remote deployment / production hosting** | Excluded | Local dev environment only. |
| **Nginx & Caddy** | Excluded | Apache 2.4 + `mod_fcgid` is verified; multi-server abstraction deferred post-v1.0. |
| **PostgreSQL, MongoDB, SQLite-as-server, multi-DB engines** | Excluded | MySQL 8.4 LTS is the Phase 3E/v1 engine. |
| **Team collaboration / cloud sync** | Excluded | Local single-developer desktop tool. |
| **Automatic runtime downloads** | Excluded | Controlled import/approval policy remains active. |
| **Automatic Laravel upgrades** | Excluded | High risk of breaking user code; developers upgrade intentionally. |
| **Project file deletion** | Excluded | Violates core data-safety posture; only safe unregister is supported. |
| **Automatic modification of existing project files** | Excluded | Discovery/import is strictly read-only. |
| **Queue workers & scheduler daemons** | Deferred (Post-P5) | Needs long-running worker supervision UX beyond core project management. |
| **Local HTTPS (`https://*.test`) & Root CA management** | Deferred (Post-v1.0) | Tracked in `ROADMAP.md` post-v1.0. |
| **Arbitrary shell / Artisan command execution** | Permanently Excluded | Security boundary invariant. |

---

## 13. Acceptance Criteria for Phase 5 Completion

Phase 5 is complete when **all** of the following hold:

1. All 4 audit-discovered prerequisite issues (M0) are fixed and covered by regression tests.
2. SQLite Migration V5 upgrades cleanly from V4 with automatic `VACUUM INTO` backup and case-insensitive Windows duplicate-project prevention.
3. Users can discover, inspect (read-only), register, rename, relocate, and unregister Laravel projects **without modifying or deleting project files or databases**.
4. Guided project creation reuses `localdev-composer`'s `CreateProject` with preflight validation, progress reporting, Job Object cancellation, and post-create health checks.
5. Per-project PHP runtime selection validates `composer.json` constraints and extensions without silently altering global PHP selection, and runtime deletion is blocked while referenced.
6. Shared Apache VirtualHost integration validates with `httpd.exe -t/-S`, loads `mod_fcgid.so` safely for PHP vhosts, and integrates seamlessly with Phase 4 `.test` domains (zero unapproved `hosts` writes).
7. Scoped MySQL database & loopback user (<= 32 chars) provisioning stores credentials strictly in Windows Credential Manager, with zero canary password leakage in logs, SQLite, or CLI arguments.
8. `.env` editor preserves comments/ordering/line endings, masks secrets, backs up before atomic write, and requires explicit confirmation on a diff preview.
9. Curated Artisan commands run shell-free via typed enums with timeouts and cancellation.
10. Full checks pass under `stable-x86_64-pc-windows-msvc`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm run typecheck`, `npm test -- --run`, `npm run build`, and release build.
11. `PHASE-5-VERIFICATION.md` records all test outputs, limitations, and any gated tests.

---

## 14. Open Questions Requiring Approval

Please decide these before Phase 5 implementation begins:

| ID | Question | Recommended Default |
| :--- | :--- | :--- |
| **OQ-5.1** | **Default project creation root:** Should `validate_create_project_target()` be updated to allow `<DataRoot>\projects\<app>` (matching `StoragePaths::default_projects_dir()` and docs), while keeping all other `<DataRoot>` subdirectories blocked? | **Yes (Recommended)** — matches `ARCHITECTURE.md`, `DATA-SAFETY.md`, and `paths.rs`. |
| **OQ-5.2** | **`php artisan serve` mode:** Should Phase 5 keep **Apache VirtualHost as the sole serve mode in v1** (deferring `artisan serve`), or expose `artisan serve` as an explicit secondary fallback option? | **Apache only in Phase 5 v1 (Recommended)** — avoids duplicate server supervision and single-threaded Windows issues. |
| **OQ-5.3** | **Open Terminal feature:** Should Phase 5 include a narrow `project_open_terminal` button (launching `powershell.exe` / `wt.exe` in the validated project folder with child-process-only PHP/Composer env)? | **Yes (Recommended)** — high Laragon-parity developer value with strict argv-only safety. |
| **OQ-5.4** | **Artisan `db:seed`:** Include behind an explicit warning confirmation dialog, or defer completely? | **Include with explicit confirmation dialog** (keep `migrate:fresh`/`migrate:reset` excluded). |
| **OQ-5.5** | **Per-project `php.ini`:** Keep shared per-PHP-runtime `<DataRoot>\config\php\<runtime-id>\php.ini` (with shared-impact warning), or introduce per-project `php.ini` copies? | **Shared per-runtime `php.ini` in Phase 5 (Recommended)** — far simpler and cleaner with `mod_fcgid`. |
| **OQ-5.6** | **Live Packagist `create-project` E2E test:** May M6 run one isolated `composer create-project laravel/laravel` test against Packagist in a temp directory (never touching real `hosts`, Laragon, or `PATH`)? | **Gate behind separate explicit approval during M6** (mirroring `OQ-4.4`). |
| **OQ-5.7** | **Phase 4 `OQ-4.4` smoke test timing:** Execute the gated real Windows `hosts`/UAC smoke test *before* Phase 5 M0, or continue keeping it separate? | **Keep independent** — Phase 5 M0–M5 need zero real `hosts` edits; `OQ-4.4` can run whenever you approve it. |
