# LocalDev Studio — Phase 6 Production Readiness Assessment

**Document Status:** Assessment Only (No Application Source Code Modified)  
**Date:** 2026-12-29  
**Repository Baseline:** Branch `main`, HEAD `125b3c8ff59cf7b1cd859a606194636c5ca90b57` (working tree clean)  
**Toolchain:** `stable-x86_64-pc-windows-msvc` (`rustc 1.99.1`), Visual Studio 2026 MSVC (`14.52.37025`), Windows 11 SDK (`10.0.26100.0`), Node/Vite `6.4.6`/React `19`/TypeScript `5.7.2`/Vitest `5.1.2`  
**Audit Scope:** Full read-only source-code inspection of all 12 Cargo workspace crates, `src-tauri`, `src/`, `Cargo.toml`/`Cargo.lock`, `package.json`, `tauri.conf.json`, `capabilities/default.json`, and project documentation.  
**Verdict:** **NOT YET PRODUCTION-READY.** Automated foundations are strong (clean workspace architecture, 161 passing Rust tests, 18 passing Vitest tests, 0 `npm audit` vulnerabilities, 0 Clippy warnings), **but this audit uncovered 2 Critical defects and 20+ High-severity defects** across elevated-helper writes, MySQL privilege isolation, Windows FFI soundness, Apache PHP/`.env` disclosure vectors, secret redaction, TOCTOU archive verification, process lifecycle recovery, and frontend `.env` editing that must be resolved before public distribution.

---

## 1. Established Baseline & Factual Verification

| Item | Verified Value |
| :--- | :--- |
| **Git State** | `main` @ `125b3c8` (clean tree) — Phases 0–5 (incl. M0–M6) committed |
| **Cargo Workspace** | **12 crates**: `localdev-core`, `localdev-win`, `localdev-process`, `localdev-runtime`, `localdev-php`, `localdev-composer`, `localdev-apache`, `localdev-mysql`, `localdev-domains`, `localdev-laravel`, `localdev-helper`, `src-tauri` |
| **Tauri IPC Surface** | **107 registered commands** (`src-tauri/src/lib.rs`); minimal capabilities (`core:default`, `dialog:allow-open`) |
| **SQLite Schema** | Version **V5** (`projects`, `runtimes`, `virtual_hosts`, `mysql_instances`, `backups`, `tasks`, `settings`) |
| **Rust Crate Separation** | **Confirmed clean:** Zero `tauri`/`webview`/`wry` dependencies in any of the 11 library/helper crates |
| **Production Panics / Markers** | **Confirmed clean in libs:** Zero `TODO`/`FIXME`/`HACK`/`XXX`/`todo!`/`unimplemented!`/`panic!` across `src/`; `.expect()` exists only at startup in `src-tauri/src/lib.rs:3378-3548` (plus 3 `.unwrap()` in `apache/config.rs:477` and `mysql/backup.rs:236-237`) |
| **Frontend Static Scan** | **Clean:** Zero `any`, `dangerouslySetInnerHTML`, `eval`, `console.*`, `setInterval`, `localStorage`, or `sessionStorage` in `src/`; `tsconfig.json` has `strict: true` |
| **Baseline Test Results** *(from M6 `125b3c8`)* | `cargo test --workspace`: **161 passed, 0 failed, 1 ignored (`OQ-4.4`)**; `npm test -- --run`: **18/18 passed**; `clippy`: **0 warnings** |
| **Local Security Audits** | `npm audit`: **0 vulnerabilities** (`prod: 8, dev: 232, total: 239`); `cargo-audit`: **not installed locally** (Cargo CVEs unverified) |
| **Measured Release Binaries** | `localdev-studio.exe`: **24,069,120 bytes (22.95 MiB)**; `localdev-helper.exe`: **2,074,624 bytes (1.98 MiB)** (both unsigned) |
| **Measured Frontend Bundle** | `dist/index.html` `0.49 kB`, `index-CRjIgAnT.css` `29.11 kB` (gzip `6.14 kB`), `index-LbiDQoZC.js` `424.43 kB` (gzip `106.94 kB`) |
| **Real Windows `hosts` Integrity** | `C:\WINDOWS\System32\drivers\etc\hosts`: **880 bytes**, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (**untouched**) |

### Documentation Accuracy Corrections Discovered During Audit
Previous verification reports claimed the following statements that **direct code inspection contradicted**:
1. **`localdev-helper.exe` "zero SQLite deps":** **False.** `cargo tree -p localdev-helper -e normal --depth 4` proves `localdev-helper → localdev-domains → localdev-core → rusqlite v0.32.1 → libsqlite3-sys v0.30.1`, plus `tracing-appender`/`tracing-subscriber`. That explains its `1.98 MiB` release size and contradicts the file header comment (`crates/localdev-helper/src/main.rs:4`) and `PHASE-5-VERIFICATION.md`.
2. **`SECURITY.md` "`#[serde(deny_unknown_fields)]` on all IPC DTOs":** **Partial.** Only 17 structs use `deny_unknown_fields`; `VirtualHostSpec`, `ApacheConfigSettings`, `MysqlConfigSettings`, and several loose-argument commands do not.
3. **`ARCHITECTURE.md` `localdev://task-progress` & `<DataRoot>\logs\tasks\<task_id>.log`:** **Designed but not implemented.** `task_registry.update_progress()` is never called in `src-tauri/src/*.rs`, no task log files are written, and `localdev://task-progress` is never emitted or listened to.
4. **`DATA-SAFETY.md` automatic pre-restore backup, `hosts` helper strictness, and "Rescan Data Root":** Pre-restore backup is optional (`Option<&str>`), `localdev-helper` accepts any absolute `--request` path, and "Rescan Data Root" is not implemented.
5. **`THIRD-PARTY-LICENSES.md`:** Still marks `cacert.pem` as "planned Phase 3", lists transitive `reqwest` as direct, and omits `mysql_async`/`rustls`/`ring`/`tokio-util`/`tempfile`/npm dev deps.

*(Note: Full capability classification table is in [PHASE-6-PRODUCTION-READINESS-MATRIX.md](./PHASE-6-PRODUCTION-READINESS-MATRIX.md).)*

---

## 2. Critical Blockers (Must Fix Before Any Public Distribution)

### CRIT-1: Elevated Helper Arbitrary File Overwrite / Symlink Follow
- **Location:** `crates/localdev-helper/src/main.rs:46-51, 62-94` (`write_response_best_effort`, `run`)
- **Type:** Confirmed security defect (Privilege Escalation / Arbitrary File Write)
- **Evidence:** `localdev-helper.exe` accepts **any** absolute `--request <abs-json-path>` (no allow-list restricting it to `<DataRoot>\cache\ipc\`). Even when request validation or SHA-256 verification fails (lines 82, 94), `write_response_best_effort` writes `<req_path>.resp` via plain `std::fs::write(&resp_path, json)` with no reparse-point check, no `FILE_FLAG_OPEN_REPARSE_POINT`, and no `CREATE_NEW`. Running elevated as Administrator, this can follow symlinks/junctions or overwrite arbitrary files.
- **Remediation:** Restrict `--request` strictly to an expected non-reparse directory (or pass request via inherited/validated pipe or owner-only file), reject reparse points across ancestors, open/create `.resp` via Win32 `CreateFileW` with `CREATE_NEW | FILE_FLAG_OPEN_REPARSE_POINT`, and cap response size. Add real CLI/negative tests (`localdev-helper` currently has **0 tests**).

### CRIT-2: MySQL Cross-Database Privilege Bleed via Unescaped `_` Wildcard in `GRANT`
- **Location:** `crates/localdev-mysql/src/admin.rs:14-27, 214-216` (`grant_database_privileges`); triggered automatically by `crates/localdev-laravel/src/provision.rs:31-39` (`suggest_project_db_identifiers`)
- **Type:** Confirmed security defect (Cross-Tenant / Cross-Project Privilege Escalation)
- **Evidence:** `validate_sql_identifier` permits `_`, and line 215 executes:
  ```sql
  GRANT SELECT, INSERT, UPDATE, DELETE, CREATE, DROP, ALTER, INDEX, REFERENCES, CREATE TEMPORARY TABLES, LOCK TABLES ON `{clean_db}`.* TO '{clean_user}'@'{clean_host}'
  ```
  In MySQL database-level `GRANT` statements (without `partial_revokes`/escaping), unescaped `_` is a single-character `LIKE` wildcard. Because `suggest_project_db_identifiers` generates `laravel_{base}` (guaranteed to contain `_`), granting rights on `laravel_app` or `app_1` also grants full DML/DDL privileges on `laravelXapp` or `app21`. Additionally, `grant_database_privileges` and `update_user_password` lack the `root`/`mysql.*` protection present in `delete_user` (`admin.rs:240`).
- **Remediation:** Escape `_` → `\_` (and `%` → `\%`, already blocked by validator) in the `GRANT` database pattern per MySQL 8.4 syntax (or quote/verify exact schema matching via `information_schema` and tests proving `app_1` cannot read/write `app21`!). Block `root` and system accounts in `grant_database_privileges` and `update_user_password`.

---

## 3. High-Severity Findings

| ID | Area | Location | Evidence & Impact |
| :--- | :--- | :--- | :--- |
| **HIGH-1** | **Win32 UB (Alignment)** | `crates/localdev-win/src/ports.rs:67,83,114,130` | Casts 1-byte-aligned `Vec<u8>` directly to `&MIB_TCPTABLE_OWNER_PID` / `MIB_TCP6TABLE_OWNER_PID` (requires 4-byte alignment) — Undefined Behavior. Also lacks retry loop if listeners grow between calls. |
| **HIGH-2** | **Win32 UB (Null Ptr)** | `crates/localdev-win/src/credentials.rs:66-71` | `std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize)` without checking `CredentialBlob.is_null()` — UB even when size is `0`. |
| **HIGH-3** | **Boundary Bypass (Dangling Symlink)** | `crates/localdev-core/src/paths.rs:144-156, 444-472` | `resolve_candidate_path` and `StoragePaths::ensure_within` loop `while !ancestor.exists()`. `Path::exists()` returns `false` for dangling symlinks, climbing past them to a safe parent and returning `Ok(norm_target)` pointing to the symlink. `ensure_within` also skips `ensure_no_reparse_point_below`. |
| **HIGH-4** | **TOCTOU (Elevated `hosts` Write)** | `crates/localdev-domains/src/apply.rs:66-108, 224-239, 309-335, 394-405`; `secure_file.rs:215-231` | Checks `symlink_metadata`, then re-opens with `File::open`/`fs::read`/`fs::write`/`fs::copy` without `FILE_FLAG_OPEN_REPARSE_POINT` or `CREATE_NEW`. |
| **HIGH-5** | **Helper Links Bundled SQLite** | `crates/localdev-helper/Cargo.toml:10` → `localdev-domains` → `localdev-core` | `localdev-helper.exe` links `rusqlite v0.32.1`/`libsqlite3-sys` and `tracing-appender`/`tracing-subscriber` solely for shared DTOs/errors — bloated elevated attack surface (`1.98 MiB`) contradicting header docs. |
| **HIGH-6** | **Unmonitored Live MySQL on Timeout** | `crates/localdev-process/src/manager.rs:621-635`; `state.rs:21-31` | When `allow_force_kill_on_timeout == false` (MySQL), `stop_locked` cancels `monitor_loop`, sets state to `Failed` (`is_active() == false`), and returns `Err(ShutdownTimeout)` **while `mysqld.exe` is still running** — permitting duplicate `start()` or `unregister()` dropping the handle. |
| **HIGH-7** | **Force-Kill Failure Reports `Stopped`** | `crates/localdev-process/src/manager.rs:638-666` | Ignores errors from `j.terminate(1)` and `terminate_verified_process(id, 1)`; after 5 s wait timeout, marks state `Stopped` and drops handles unconditionally. |
| **HIGH-8** | **SQLite `backup_to` Destroys Prior Backup First** | `crates/localdev-core/src/db.rs:505-520` | Calls `fs::remove_file(dest)` **before** `VACUUM INTO`. Disk-full/error destroys the previous backup. No temp file, rename, or `PRAGMA integrity_check`. |
| **HIGH-9** | **`mysql_instances` Drops Identity Columns** | `crates/localdev-core/src/db.rs:118-119, 370-382, 870-962, 1271-1313` | `MIGRATION_V3` added `exe_path`/`config_path`; `update_mysql_process_identity` writes them, but `MysqlInstanceDbRow`, `upsert_mysql_instance`, `get_mysql_instance`, and `list_mysql_instances` omit both columns. |
| **HIGH-10** | **Secret Redaction Bypasses** | `crates/localdev-core/src/redaction.rs:35, 51-66, 79-174` | `tracing_subscriber::fmt().json()` escapes `\"` so `"password":` fails to match; embedded `\"` truncates redaction; case-sensitive keys miss `Password=`, `app_key=`, `db_password=`, `MYSQL_PWD=`, `PRIVATE_KEY=`, `TOKEN=`, `bearer `, URL userinfo (`mysql://u:p@host/`); tab after `:` leaks; CLI misses `--password <val>` & `-p<val>`; poisoned `RwLock` silently disables redaction. |
| **HIGH-11** | **TOCTOU in Runtime/Composer/CA Imports** | `localdev-runtime/src/registry.rs:155-232`; `localdev-composer/src/install.rs:92-127`; `localdev-php/src/ca_bundle.rs:229-265` | All three verify magic/checksum/signature in one open, then re-open by path to stage/extract/execute (CA imports content, re-hashes path, writes first-read content). File swap installs unverified binaries marked `Verified`. |
| **HIGH-12** | **Apache PHP/`.env` Source Disclosure Vectors** | `localdev-apache/src/fastcgi.rs:13-17, 323-328`; `config.rs:296-337`; `vhost.rs:260-335` | (1) `DOTENV_FILES_PATTERN` is case-sensitive (`/.ENV` bypasses deny on NTFS); (2) missing `.user.ini` deny; (3) `$`-anchored `<FilesMatch>` bypassed by NTFS trailing `.`/space/`::$DATA`; (4) `AllowOverride All` allows `.htaccess` to undo denies; (5) `Options +FollowSymLinks` allows `public/` symlinks to escape; (6) `FcgidWrapper` maps only `.php`/`.phtml`, omitting `.php0`-`.php9`/`.PHP`. |
| **HIGH-13** | **Composer `COMPOSER_HOME/config.json` Schema Collision** | `localdev-composer/src/config.rs:88-90`; `execution.rs:411`; `model.rs:157-165` | Writes LocalDev's proprietary JSON schema directly to `COMPOSER_HOME/config.json`; Composer expects `{"config":{...},"repositories":[...]}` and silently ignores `preferred_install`, `cache_ttl_secs`, and `extra_repositories`. |
| **HIGH-14** | **MySQL TLS Validation Disabled & Auth Before Identity Check** | `crates/localdev-mysql/src/connection.rs:52-68` | Unconditionally sets `.with_danger_accept_invalid_certs(true)` and `.with_danger_skip_domain_validation(true)`; sends root password before `verify_instance_identity` confirms `@@datadir`. |
| **HIGH-15** | **MySQL Backup & Restore Gaps** | `crates/localdev-mysql/src/backup.rs:129, 146-499` | Plaintext `.sql` dumps with default ACLs (incl. `mysql.user` hashes on `--all-databases`), zero retention, no timeouts, unbounded stderr/stdout reads, ignored `sync_all()`, `--single-transaction` unsafe for non-InnoDB/DDL; restore has no staging DB/rollback, optional-only pre-restore backup, no `@@datadir` check, and ignores cancel once started. |
| **HIGH-16** | **`.env` Backup Path Traversal (`project_id`)** | `localdev-laravel/src/create.rs:110-115`; `env_file.rs:435-446` | Caller-supplied `req.id` is unvalidated and interpolated into `{project_id}.env.{stamp}.bak` without `ensure_within`. |
| **HIGH-17** | **`.env` Multiline Corruption, Leakage & Key Gaps** | `crates/localdev-laravel/src/env_file.rs:30-45, 100-127, 173-206` | Splits on `\n` so multiline quoted values leave lines 2..N unmasked as `Raw`/`Entry` and corrupt on edit; double-escapes `\"`/`\\` on round-trip; misses `APP_PREVIOUS_KEYS`, `*_SECRET_KEY`, `*_PASS`/`*_PWD`, `*_DSN`, `DB_URL`. |
| **HIGH-18** | **`settings_update` Accepts Arbitrary `data_root`** | `src-tauri/src/lib.rs:369`; `localdev-core/src/config.rs:76-119` | Only checks `is_absolute()`; does not reject OS dirs, `%LOCALAPPDATA%\LocalDevStudio`, `..`, `\0`, or CR/LF, and immediately calls `ensure_layout()` creating 28 directories. |
| **HIGH-19** | **Inconsistent Locking Across Mutating IPCs** | `src-tauri/src/lib.rs:466, 1421, 2293-2356, 2604-2632, 2867-2909, 3201` | `apache_upsert_vhost`/`set_vhost_enabled`/`remove_vhost`/`start`/`stop`/`restart`/`reload`, `mysql_start`/`stop`, `process_start`/`stop`/`restart` skip `stack_op_lock`; `project_env_apply_update`/`rename`/`update_runtimes`/`sync_vhost`/`set_enabled`/`unregister` skip `project_lock`; `domain_apply_hosts_diff`/`remove_managed_hosts` have no lock. |
| **HIGH-20** | **`stack_get_status` Runs Active Probes & SQLite Writes** | `src-tauri/src/lib.rs:2415-2446`; `orchestrator.rs:321-416` | Read endpoint calls `recover_persisted_services` (opens TCP/TLS MySQL connections + clears SQLite rows) on every `refreshAll()`. |
| **HIGH-21** | **Stack Target Mismatch & Missed Services on Quit** | `src-tauri/src/lib.rs:2387-2446, 2532-2559` | `resolve_stack_targets` ignores `settings.active_mysql_instance_id`; `stack_get_status` uses a different initialized predicate; `app_quit_with_mode("stop_all")` stops only Apache + 1 MySQL instance and exits even if a second MySQL instance is running. |
| **HIGH-22** | **Individual Service Starts Skip PID Persistence** | `src-tauri/src/orchestrator.rs:456-530` vs `lib.rs` `apache_start`/`mysql_start` | `persist_service_identity` runs only inside `execute_stack_start_all`; individually started services cannot be recovered after an app crash. |
| **HIGH-23** | **Broken `Preview APP_KEY` / Empty `pendingEdits` Bug** | `ProjectsContainer.tsx:269-273`; `ProjectDetailView.tsx:419-425`; `ProjectEnvEditor.tsx:192-198` | `Preview APP_KEY` on Artisan tab sets `envPreview` rendered only on `.env` tab; applying it passes `pendingEdits = []` (confirmed in `Projects.test.tsx:319`), making it a silent no-op. |

---

## 4. Medium & Low Findings Summary (Grouped by Domain)

### Architecture, Code Quality & Maintainability
- **Oversized files (refactoring candidates — incremental, not rewrites):** `src-tauri/src/lib.rs` (**3,549 lines**), `crates/localdev-core/src/db.rs` (**2,040 lines**), `src/App.tsx` (**1,661 lines**), `src-tauri/src/orchestrator.rs` (**925 lines**).
- **Significant helper duplication across crates:**
  - `to_wide_null` (6 copies), `strip_verbatim_path` (5 copies, `artisan.rs` dead stub + missing `\\?\UNC\`), Windows path normalization (4 drifting copies), PE arch parser (3 copies), config backup/retention (7 copies), atomic write + rollback with **fixed temp filenames** (6 copies — race risk), log tail reader (3 copies — Apache/MySQL missing `.take()`), `push_bounded` (2 copies), loopback normalization (5 copies), sensitive env key lists (3 inconsistent copies), hex encoding (4 copies), zero-wipe + unlink (2 copies), stale file sweep (2 copies).
- **Duplicate `Cargo.lock` majors (510 packages):** `windows-sys` ×5 (`0.45.0`, `0.52.0`, `0.59.0`, `0.61.2`, `0.101.0`), `sha2` ×2 (`0.10.9`, `0.11.3`), `thiserror` ×2 (`1.0.69`, `2.0.27`).

### Process Supervision & Windows Lifecycle
- `is_pid_alive` treats `ERROR_ACCESS_DENIED` as dead (`win/src/process.rs:115-123`) — risks false `StalePid` if an elevated process reuses a PID.
- Fixed 1024-`u16` buffer for `QueryFullProcessImageNameW` (`win/src/process.rs:91`, `ports.rs:161`) — breaks on long paths.
- `GracefulCommand` in `manager.rs:581-591` is fire-and-forget (unawaited, stderr discarded); `JobObject` failure logs warn and proceeds uncontained (`manager.rs:326-333`, `composer/execution.rs:527`, `laravel/artisan.rs:265`) without `CREATE_SUSPENDED` before assign.
- `manager.rs:359-380` `.lines().next_line()` allocates unbounded line before truncation; `unregister` skips `op_lock`; `shutdown_all` relies on alphabetical `BTreeMap` order; port conflict preflight ignores bind address.
- `WindowEvent::CloseRequested` runs `tauri::async_runtime::block_on` on Win32 UI thread (`lib.rs:3424-3436`).
- `apache_restart` (`lib.rs:1421`) and `reload_managed_apache` (`apache/supervision.rs:149`) ignore stop errors with no rollback/preflight port check.
- `mysqladmin shutdown` and `rotate_expired_root_password` lack execution timeouts (`mysql/supervision.rs:246-350`, `connection.rs:159-245`); failed `store_secret` after `ALTER USER` locks root out.

### Security, Runtime & Laravel Edge Cases
- **Logging & Secrets:** `EnvFilter::new("info,localdev_studio=debug")` doesn't match `localdev_studio_lib` (`logging.rs:77`); startup logs emitted *before* `init_logging()` and *before* `single_instance` guard (`lib.rs:3386-3407`); daily rolling logs have **no retention cap, no max size, inherited ACLs**, and chunk-split redaction gaps; `store_secret`/MySQL/`provision.rs` use non-volatile `.fill(0)` instead of `zeroize`.
- **Helper & UAC:** `SystemRoot`/`WINDIR` env lookup instead of `GetSystemDirectoryW`; no Authenticode/hash check on `localdev-helper.exe` before `ShellExecuteExW("runas")`; no nonce replay ledger; `RemoveManagedHosts` skips prefix/suffix check (`apply.rs:299-306`); UTF-8 BOM on line 1 breaks marker detection (`hosts_parser.rs:75`); `SecureTempFile` owner-only DACL breaks Over-The-Shoulder admin UAC elevation and only zeros first 64 KiB.
- **PHP/Composer/Apache/MySQL/Laravel:**
  - `php`: discovery/`resolve_and_verify_cli_php` ignore `-c <managed_ini>`; `apply_ini_edits` ignores `[sections]` and duplicates extension lines; PE check checks arch only (not TS/NTS/Zend API/VC); `wire_ca_bundle_into_php_ini` lacks boundary/reparse/size checks; `import_ca_bundle` X.509 not parsed.
  - `composer`: `env_clear()` omits `git`/`ssh`/`SSL_CERT_FILE`/`NO_PROXY`; `validate_project_dir` misses reparse points and `Program Files (x86)`/`Users`; `detect_external_composers` executes `PATH` PHARs after magic-only check; no `--no-scripts`/`--no-plugins` option; DB failure orphans `final_dir`.
  - `apache`: `detect_fcgid_phprc_collision` misses global `fcgid.conf`; `vhost.rs` hardcodes `1000` instead of configured `fcgid_max_requests_per_process`; writes live `vhosts/*.conf` before `-t`; no DB-failure rollback; `settings.server_name` weaker than `vhost.rs`; `logs.rs` lacks `.take()`.
  - `mysql`: failed `--initialize` can leak temp root password before redactor registration; `read_instance_marker` swallows JSON errors (bypasses LTS series guard!); `apply_managed_my_ini` creates dirs before `validate_instance_id` and doesn't reject `"`/`\` in `sql_mode`.
  - `laravel`: `artisan.rs` doesn't register `.env` secrets with `redactor`; `logs.rs:170-189` infinite pagination loop on `> 1 MiB` files; `check_artisan_signature` accepts any `#!` shebang; `discover_laravel_project` with `data_root: None` bypasses internal-dir check; `compat.rs` misses stricter `composer.lock` `platform.php` and `composer_runtime_requirement`.
  - `runtime`: zip-bomb ratio checks header `compressed_size` instead of actual archive size; Unicode bidi/case-folding/long-path/`staging_dir` reparse checks missing; GPG `.asc`/OpenSSL `.sig` verification unimplemented (honestly reported).

### Frontend, IPC & UX
- `project_open_terminal` adds `composer.phar` dir to `PATH` with no `composer.bat`/`composer.cmd` shim and no `COMPOSER_HOME`/`COMPOSER_CACHE_DIR` (`projects_ipc.rs:647-706`).
- `project_create` blocks inline (no live `TaskDrawer` visibility/cancel during run) and skips pre-run `request.id` uniqueness check; `project_artisan_run` passes `project_id: None` to `TaskRegistry`; `task_registry.update_progress()` is never called.
- `ProjectEnvEditor` switches masked fields to `type="text"` as soon as user types; `NEW_KEY` value input is always plaintext.
- `App.tsx:1131-1143` auto-passes `confirm_name = dbName` on `mysql_drop_database` instead of typed confirmation.
- Frontend `confirmed: bool` is the sole non-UAC gate on `.env`, `key:generate`, `db:seed`, and DB provisioning IPCs; `project_update_runtimes` doesn't verify runtime ID exists/kind matches; `domain_apply_hosts_diff` doesn't reconcile caller entries vs DB vhosts.
- Stale React state in `ProjectCreateWizard`, `ProjectImportModal`, `ProjectDetailView`, and `MysqlManagerSection` (not keyed by `instance_id`).
- `refreshAll()` uses one all-or-nothing 18-call `Promise.all`; blank `Doctor`/`Settings` when `null`; `MysqlManagerSection` hides "Create DB" until data exists; `AppSettings` (`theme`, `auto_start_apache`, `auto_start_mysql`) unexposed and unused; no `Escape`/focus-trap on modals; `localdev://exit-requested` listener unmount race; `CreateLaravelProjectResult` TS omits `composer`.
- `src-tauri/tauri.conf.json`: bundle ID still `com.localdevstudio.app` (not `.desktop`), no NSIS custom data-preservation notice hook.

---

## 5. Answering Core Service-Lifecycle Questions (Evidence-Based)

1. **Can LocalDev Studio distinguish its processes from unrelated processes?** **Mostly — with gaps.** `ProcessIdentity` checks PID + creation timestamp + normalized exe path, **but** `is_pid_alive` treats `ERROR_ACCESS_DENIED` as dead, `execute_stack_stop_all` checks PID alone, and individual `apache_start`/`mysql_start` skip persisting identity.
2. **Can it safely recover after a crash?** **Partially.** `recovery.rs` exists, **but** `ProcessManager` lacks a `reattach()` API, individual starts don't persist identity, and `stack_get_status` mixes reads with active recovery probes.
3. **Can it avoid killing unrelated processes?** **Yes in normal paths** (PID + creation time + exe path verified before `TerminateProcess`), **subject to** fixing `is_pid_alive` (`ERROR_ACCESS_DENIED`) and `localdev-helper` arbitrary `--request` write.
4. **Can it detect alive-but-unhealthy processes?** **Yes** (`HealthEvaluator` supports `ProcessAlive`, `TcpPort`, `HttpGet`), **except** `stop_locked` leaves timed-out MySQL unmonitored and marked `Failed`.
5. **Can it safely handle partial startup?** **Mostly** (ordered start surfaces `partial_failure: true`), **except** if `mysql_verify` fails on datadir mismatch the started MySQL instance stays running until manually stopped.
6. **Can it stop Apache without damaging MySQL?** **Yes** (independent `ProcessManager` entries, `stack_stop_all` stops Apache first), **except** missing `stack_op_lock` on individual IPC commands allows racing ops.
7. **Can MySQL data remain safe during abnormal shutdown?** **Mostly** (`kill_on_job_close: false`, `allow_force_kill_on_timeout: false`, InnoDB recovery on next start), **except** HIGH-6 (timed-out stop allows duplicate `start()`!), un-timed `mysqladmin shutdown`, and non-atomic backup/restore gaps.
8. **Can concurrent service operations cause inconsistent states?** **Yes** — confirmed HIGH-19 (missing `stack_op_lock` / `project_lock` / hosts lock) and fixed temp filenames across 6 config writers.

---

## 6. Windows Compatibility, Performance & Testing Gap Highlights

- **Windows Compatibility (Single-Machine Verification Warning):** Tested only on one Windows dev machine (Win11-era host with Laragon/XAMPP). **Not yet tested on:** clean Windows 10 22H2 VM, clean Windows 11 VM without dev tools, standard non-admin accounts, Over-The-Shoulder UAC prompts, Unicode usernames/paths, paths with spaces >260 chars (`MAX_PATH`), Windows Defender real-time scan overhead on `composer install`, or Windows restart/sleep recovery.
- **Performance & Scalability Risks:** `stack_get_status` opens MySQL TCP/TLS connections on every refresh; `refreshAll()` fires 18 IPCs in `Promise.all`; missing SQLite indexes on `backups(kind,target_id,created_at)`, `tasks(started_at)`, `virtual_hosts(project_id,php_runtime_id)`, `mysql_instances(runtime_id)`; unbounded line allocation in `ProcessManager`; unbounded log growth; `std::sync::Mutex` + blocking subprocess spawns in synchronous IPC handlers (`php_import_ca_bundle`, `php_wire_ca_bundle`, `project_open_terminal`). No synthetic benchmarks were invented.
- **Highest-Value Missing Tests:**
  - `localdev-helper`: **0 tests** (CLI, invalid argv, hash mismatch, reparse refusal, `.resp` symlink).
  - `elevation.rs`: **0 tests** (`ERROR_CANCELLED`, timeout, OTS DACL).
  - `secure_file.rs`: **DACL never inspected**.
  - MySQL: `_` wildcard `GRANT` isolation (`laravel_app` vs `laravelXapp`), TLS pinning/rogue listener, mid-way restore failure/cancel, failed `--initialize` secret redaction, corrupted `.localdev-instance.json`.
  - Apache: `/.ENV`, `.user.ini`, `/index.php.`, `/index.php `, `/index.php::$DATA`, `.htaccess` override, symlink inside `DocumentRoot`, `.php8`/`.PHP` FastCGI mapping, `fcgid.conf` collision.
  - Core/Runtime: dangling symlink `ensure_within`, JSON-escaped/tab/case-insensitive/`-p`/URL-userinfo redaction, `backup_to` failure, V2/V3→V5 migrations, TOCTOU archive swap, zip-bomb actual-size ratio, Unicode/long-path extraction.
  - Process: `allow_force_kill_on_timeout == false` follow-up `start()`/`unregister()`, concurrent `unregister`/`start`/`stop`, oversized no-newline stdout.
  - Gated external tests: Phase 4 `OQ-4.4` interactive `hosts`/UAC smoke test and live Packagist `composer create-project laravel/laravel`.

---

## 7. Production Acceptance Criteria (Measurable Gate Before Beta/v1.0)

| # | Criterion | Verification Method |
| :--- | :--- | :--- |
| **AC-1** | **0 Critical and 0 High unresolved security defects** (incl. CRIT-1, CRIT-2, HIGH-1..4, 10..18) | Source fix + negative/regression tests + `cargo audit` & `npm audit` = 0 critical/high |
| **AC-2** | **0 known user-data-loss defects** (incl. HIGH-6, HIGH-8, HIGH-15, HIGH-17, HIGH-21) | Failure-injection tests (disk-full backup, mid-way restore, timeout shutdown, multi-instance quit) |
| **AC-3** | **0 known PHP/`.`env source disclosure paths** | Live Apache HTTP tests: `/.ENV`, `/.env.`, `/.user.ini`, `/index.php.`, `/index.php `, `/index.php::$DATA`, `.htaccess`, `public/` symlink, `.php8`/`.PHP` |
| **AC-4** | **0 secrets leaked** across JSON tracing, Artisan, Composer, logs, SQLite, diagnostic bundle | Automated canary test covering JSON-escaped, tab, mixed-case, `-p`, URL userinfo, multiline `.env`, and chunk-split buffers |
| **AC-5** | **Strict backend IPC validation & lock discipline** | Automated tests for invalid `data_root`, invalid runtime IDs, concurrent vhost/`.env`/hosts/stack ops, non-bypassable `mysql_drop_database` confirm |
| **AC-6** | **Crash/restart recovery & zero orphan processes** | Tests verifying `reattach()`, individual-start PID persistence, `allow_force_kill_on_timeout == false` duplicate-start refusal, clean `CloseRequested` |
| **AC-7** | **`localdev-helper.exe` truly minimal & verified** | `cargo tree -p localdev-helper` shows zero `rusqlite`/`libsqlite3-sys`/`tracing`; helper negative/CLI test suite passes; `OQ-4.4` passed with approval |
| **AC-8** | **Cross-machine Windows matrix green** | Clean Windows 10 22H2 + Windows 11 x64 VMs (non-admin user, spaces/Unicode/long paths, fresh install, upgrade, uninstall data preservation) |
| **AC-9** | **Full workspace CI green** | `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace`, `tsc --noEmit`, Vitest, Vite build, release builds |
| **AC-10** | **Supply-chain & docs truthful** | `THIRD-PARTY-LICENSES.md`, `SECURITY.md`, `ARCHITECTURE.md` match actual code; Authenticode signing plan ready for Phase 7 |

---

## 8. Proposed Phase 6 Milestone Roadmap (M0–M7)

| Milestone | Objective | Key Confirmed Issues | Primary Crates / Files | Complexity | Dependencies |
| :--- | :--- | :--- | :--- | :---: | :--- |
| **M0 — Critical Security & UB Blockers** | Eliminate Critical & FFI/boundary UB immediately | CRIT-1, CRIT-2, HIGH-1, HIGH-2, HIGH-3, HIGH-16, HIGH-18 | `localdev-helper`, `localdev-mysql/admin.rs`, `localdev-win/{ports,credentials}.rs`, `localdev-core/{paths,config}.rs`, `localdev-laravel/{create,env_file}.rs` | **M** | None |
| **M1 — Process Lifecycle, Locking & Recovery** | Safe timeouts, locking, PID persistence & clean quit | HIGH-6, HIGH-7, HIGH-19, HIGH-20, HIGH-21, HIGH-22, `CloseRequested`, `GracefulCommand`, `is_pid_alive`, `apache_restart` | `localdev-process`, `localdev-win/process.rs`, `localdev-apache/supervision.rs`, `src-tauri/src/{lib,orchestrator}.rs` | **L** | M0 |
| **M2 — Security Hardening: Apache, Secrets, TOCTOU & Helper** | Close disclosure, redaction, TOCTOU & helper bloat | HIGH-4, HIGH-5, HIGH-10, HIGH-11, HIGH-12, HIGH-13, HIGH-14, `zeroize`, `GetSystemDirectoryW`, BOM/nonce/`RemoveManagedHosts`, `composer --no-scripts` | `localdev-helper` (split pure types crate), `localdev-domains`, `localdev-apache`, `localdev-core/redaction.rs`, `localdev-runtime`, `localdev-composer`, `localdev-php`, `localdev-mysql/connection.rs` | **L** | M0 |
| **M3 — Data Integrity, Backups & Disaster Recovery** | Guarantee recoverable SQLite, MySQL, `.env`, configs | HIGH-8, HIGH-9, HIGH-15, HIGH-17, shared atomic-write + unique temp helper, `ini.rs` sections/dedup, interrupted init/import recovery, **Rescan Data Root** | `localdev-core/db.rs`, `localdev-mysql/{backup,config,instance}.rs`, `localdev-laravel/env_file.rs`, `localdev-php/ini.rs`, `localdev-runtime/registry.rs` | **L** | M0, M1 |
| **M4 — Frontend Correctness, UX & Performance** | Fix broken flows, stale state, live tasks & bottlenecks | HIGH-23, `ProjectEnvEditor` masking, `mysql_drop_database` typed confirm, `project_open_terminal` Composer shim, `logs.rs` pagination, `refreshAll()`, `TaskDrawer` events, SQLite indexes, modal a11y, targeted split of `lib.rs`/`App.tsx` | `src/features/projects/*`, `src/features/runtimes/*`, `src/App.tsx`, `src-tauri/src/{lib,projects_ipc,tasks}.rs`, `localdev-laravel/logs.rs`, `localdev-core/db.rs` | **M–L** | M1, M2, M3 |
| **M5 — Logging, Diagnostics & Error Handling** | Reliable logs, native startup error dialog & redacted bundle | `init_logging` timing, `localdev_studio_lib=debug`, log retention/size/DACL, chunk-split redaction, startup `.expect()` → Win32 error dialog, diagnostic `.zip` export, error-code fidelity | `localdev-core/logging.rs`, `src-tauri/src/lib.rs`, `localdev-win`, `localdev-apache/logs.rs`, `localdev-mysql/logs.rs` | **M** | M2 |
| **M6 — Windows Compatibility, Real-Binary & Failure Testing** | Close real-Windows test matrix & failure-injection gaps | Helper/elevation/DACL/wildcard/NTFS/TOCTOU/zip-bomb/migration tests; Win10 22H2 + Win11 VM tests; non-admin/Unicode/long-path; separately gated `OQ-4.4` & live Packagist | `crates/*/tests/*`, `src-tauri/tests/*`, VM test checklist | **L** | M0–M5 |
| **M7 — Production Acceptance & Release Hygiene** | Final gate, bundle ID, NSIS hook, dependency & doc sync | `com.localdevstudio.desktop`, NSIS data-preservation notice, `cargo audit`/`deny` (with approval), `windows-sys`/`sha2` dedup, reconcile docs & `THIRD-PARTY-LICENSES.md`, Authenticode handoff to Phase 7 | `tauri.conf.json`, `Cargo.toml`, `THIRD-PARTY-LICENSES.md`, `SECURITY.md`, `ARCHITECTURE.md`, `PHASE-6-VERIFICATION.md` | **S–M** | M6 |

### Per-Milestone Notes & Key Risks
- **Out of Scope for Phase 6:** New end-user features (HTTPS/Root CA, Nginx/Caddy, PostgreSQL/MongoDB, Docker/WSL2, Mailpit, cloud sync, scheduled backups, `php artisan serve`, project deletion, auto-downloads, auto-upgrades, public beta installer distribution/signing — Phase 7).
- **Biggest Architectural Risk:** Splitting shared helper types out of `localdev-core` for `localdev-helper` (M2) touches `localdev-domains` and `localdev-helper` — keep it strictly additive (a tiny zero-SQLite `localdev-domain-types` or moving pure validators into `localdev-domains` with `localdev-core` feature-gated as `optional = true`).
- **Second Biggest Risk:** Modifying Apache `<FilesMatch>` / `AllowOverride` defaults (M2) can break Laravel's `public/.htaccess` front-controller rewriting if applied blindly — **keep `mod_rewrite` working while denying overrides of security directives** (`AllowOverride FileInfo` + server-level `<LocationMatch>` / Apache `<FilesMatch>` protection).
- **Third Biggest Risk:** Enabling full MySQL TLS cert verification (M2) must work cleanly with MySQL 8.4's auto-generated self-signed `ca.pem` in `datadir` (pinning `ca.pem` from the verified instance `datadir`, not blindly trusting system roots or disabling TLS!).
- **Rollback Strategy:** Every milestone M0–M7 lands in small, independently tested Conventional Commits with zero history rewriting and zero modifications to user data.

---

## 9. Files Inspected & Tests Executed

- **Files inspected:** All `src/*.rs` files across all 12 workspace crates (`localdev-core`, `localdev-win`, `localdev-process`, `localdev-runtime`, `localdev-php`, `localdev-composer`, `localdev-apache`, `localdev-mysql`, `localdev-domains`, `localdev-laravel`, `localdev-helper`, `src-tauri`), `src/` React/TS frontend (`App.tsx`, `api/*`, `types/*`, `features/*`, `components/*`, `test/*`), `Cargo.toml`, `Cargo.lock`, `package.json`, `tauri.conf.json`, `capabilities/default.json`, `ARCHITECTURE.md`, `SECURITY.md`, `DATA-SAFETY.md`, `THIRD-PARTY-LICENSES.md`, `PHASE-5-M0..M5-VERIFICATION.md`, `PHASE-5-VERIFICATION.md`.
- **Commands executed (strictly read-only):** `git status/branch/log`, static line-count/unsafe/unwrap/command/frontend scans, `npm audit --json`, `cargo tree -p localdev-helper -e normal --depth 4`, targeted `Select-String` cross-checks, `cargo-audit` presence check (`CARGO_AUDIT_NOT_INSTALLED`).
- **Not executed (by design / safety boundary):** Application code edits, migrations, `cargo audit` install/run, `hosts`/UAC (`OQ-4.4`), live Packagist `create-project`, `PATH`/certificate/Laragon/XAMPP changes, destructive recovery tests, or clean VM compatibility runs.

---

**STOP:** Phase 6 assessment is complete. Awaiting your review and explicit approval before starting **Phase 6 M0**.
