# Phase 3E Verification Report — MySQL Community Server Manager

**Date:** 2026-12-28  
**Branch:** `main`  
**Status:** Complete & Real-MySQL-8.4.3 Verified (awaiting explicit user approval before Phase 3F)

---

## 1. Distribution Research & Licensing Findings

| Item | Official Source | Details |
| :--- | :--- | :--- |
| MySQL Community Server Downloads | `https://dev.mysql.com/downloads/mysql/` | Approved format: **Windows (x86, 64-bit) ZIP Archive** (`mysql-8.4.x-winx64.zip`). No MSI, no Windows service, no automatic downloads/bundling. |
| Reference Manual (8.4 LTS) | `https://dev.mysql.com/doc/refman/8.4/en/` | Premier support until Apr 2029; extended support Apr 2032. `mysqlpump.exe` removed in 8.4; `innodb_redo_log_capacity` replaces deprecated `innodb_log_file_size`. |
| Windows Installation Docs | `https://dev.mysql.com/doc/refman/8.4/en/windows-installation.html` | `mysqld_safe` is Unix-only; Windows uses `mysqld.exe --defaults-file=... --validate-config`, `--initialize --console`, and `mysqladmin.exe --defaults-extra-file=... shutdown`. |
| Licensing | `https://www.mysql.com/about/legal/licensing/` | **GPLv2** (Oracle dual-licensed). Guided local import only — never bundled into non-GPL installers. |
| Verification | Detached GPG `.asc` + MD5 | MD5 alone is insufficient for authenticity; Oracle Release Engineering GPG signatures remain required for authenticity verification (no fake verification). |

- **Driver Decision (Option A — verified before adding):** Selected **`mysql_async` v0.37.1** (MIT OR Apache-2.0, Tokio-native, minimal features: `minimal-rust`, `rustls-tls`, `tls12`, `ring`). Zero C/OpenSSL DLL dependencies, zero `aws-lc-rs`/CMake build burden on Windows, native MySQL 8.4 `caching_sha2_password` support over TLS, and true parameterized prepared queries. Kept `mysqldump.exe`, `mysql.exe`, and `mysqladmin.exe` for logical backup/restore, expired-root rotation, and graceful shutdown.

---

## 2. Architecture Decisions & Bugs Caught by Real Testing

- **Owner-only NTFS credential files (`crates/localdev-win/src/secure_file.rs`):** Queries the current process token user SID via `GetTokenInformation(TokenUser)` and creates temp files with protected DACL `D:P(A;;FA;;;<USER_SID>)`, `CREATE_NEW`, `FILE_FLAG_OPEN_REPARSE_POINT`, no inheritance, and zero-overwrite + unlink in `Drop`. Prevents passwords from ever appearing on command lines or being read by other accounts.
- **Minimal dedicated initialization config:** `render_minimal_init_ini` emits **only** `basedir`, `datadir`, and `tmpdir` during `mysqld --initialize --console` — zero ordinary server options.
- **MariaDB distinction (`DatabaseEngine` boundary):** Prepared clean `DatabaseEngine` (`MySql` / `MariaDbUnsupported`) and `DatabaseCapabilities` structs. Real host XAMPP `10.4.32-MariaDB` is accurately detected read-only and refused as unsupported in v1.0.
- **Reusing existing SQLite schema safely:** Reused `mysql_instances` and `backups` tables from `MIGRATION_V1` with zero destructive schema changes.
- **Non-force-kill supervision:** Configured `ProcessSpec` with `kill_on_job_close: false` and `allow_force_kill_on_timeout: false` so MySQL is never abruptly killed on supervisor crash or shutdown timeout.
- **Real bugs caught & fixed during end-to-end testing:**
  1. **`mysql_async` + `rustls` SAN mismatch (`e94a994`):** MySQL 8.4's auto-generated self-signed TLS certs lack `subjectAltName` for `127.0.0.1`, causing `rustls` to reject even when loading `ca.pem`. Fixed by accepting the loopback cert for TLS encryption **and** immediately verifying `SELECT @@datadir` matches our managed instance directory.
  2. **`Healthy -> Stopped` transition missing (`2dce00b`):** When a healthy `mysqld.exe` exited cleanly with code `0` after `mysqladmin shutdown`, `localdev-process` silently ignored the transition because `(Healthy, Stopped)` wasn't listed in `can_transition_to`. Fixed and covered by unit test.
  3. **`MetadataDb` across `.await` (`64d4575`):** Refactored `create_mysql_backup` / `restore_mysql_backup` to accept `db_path: &Path` and open SQLite strictly inside `spawn_blocking` so all Tauri async IPC handlers are `Send`.

---

## 3. Implemented Features

- **`localdev-win`:** `SecureTempFile`, `ensure_not_reparse_point`, `cleanup_stale_secure_files` (explicit user-SID protected DACL, no symlink/reparse traversal, zero-overwrite `Drop`).
- **`localdev-core`:** Added `default_mysql_runtime_id` / `active_mysql_instance_id` to `AppSettings`; added `MysqlInstanceDbRow` / `BackupDbRow` CRUD helpers over existing `mysql_instances` & `backups` tables.
- **`localdev-mysql`:**
  - `model.rs` / `error.rs`: `DatabaseEngine`, `DatabaseVersion`, `DatabaseCapabilities`, 16-state `MysqlState`, `MysqlConfigSettings`, `MysqlError` → `ApiError`.
  - `detect.rs`: `strip_verbatim_path`, PE x64 check, MySQL-vs-MariaDB version parsing, checks `mysqld.exe`/`mysql.exe`/`mysqladmin.exe`/`mysqldump.exe` (`--version`), `share\english\errmsg.sys`, read-only external discovery (Laragon, XAMPP, `PATH`), managed SQLite discovery.
  - `config.rs`: `render_minimal_init_ini`, version-aware `render_my_ini` (`innodb_redo_log_capacity` for 8.4+), real `mysqld.exe --defaults-file=... --validate-config`, timestamped backups (retains 20), atomic promote/rollback, line-preserving key updates.
  - `instance.rs`: strict one-time init guard (refuses non-empty dirs, OS/DataRoot paths, reparse points, `.localdev-initializing` recovery markers, existing `ibdata1`/`.localdev-instance.json`), Credential Manager root password storage, zero plaintext logging.
  - `supervision.rs` / `logs.rs`: non-force-kill `ProcessSpec`, LTS series mismatch refusal, graceful `mysqladmin.exe --defaults-extra-file=<SecureTempFile> shutdown`, bounded 256 KiB lossy-UTF-8 secret-redacted `error.log` tail reader.
  - `connection.rs` / `admin.rs`: `mysql_async 0.37.1` TLS loopback connection, `verify_instance_identity` (`SELECT 1, @@version, @@datadir`), expired root password rotation via stdin + `SecureTempFile`, parameterized DB/table queries, strict identifier & loopback host validation, system DB protection (`mysql`, `information_schema`, `performance_schema`, `sys`), scoped privilege grants, account management.
  - `backup.rs`: `mysqldump.exe` logical backup (`--single-transaction --quick --routines --triggers --events --hex-blob --default-character-set=utf8mb4 --set-gtid-purged=OFF`), `.tmp` staging, `-- Dump completed on` check, SHA-256 verification, SQLite catalog, cancellation, SHA-256-checked restore with optional automatic pre-restore safety backup.
- **Tauri IPC & UI:** Added 16 typed IPC commands in [lib.rs](file:///d:/local-dev/src-tauri/src/lib.rs) and compact [MysqlManagerSection.tsx](file:///d:/local-dev/src/features/runtimes/MysqlManagerSection.tsx) inside the **Runtimes** tab (confirmation dialogs for Initialize, Drop DB, and Restore; system DBs never expose a Drop button).

---

## 4. Exact Verification Results

### Rust Workspace (`stable-x86_64-pc-windows-msvc`)
- `cargo fmt --all -- --check`: **PASS**
- `cargo test --workspace`: **100 passed, 0 failed, 0 ignored**
  - `localdev-apache`: **9 passed, 0 failed**
  - `localdev-composer`: **12 passed, 0 failed**
  - `localdev-core`: **18 passed, 0 failed**
  - `localdev-mysql`: **9 passed, 0 failed** (`tests/mysql_manager.rs` — real MySQL 8.4.3 suite ran in **10.69s**)
  - `localdev-php`: **6 passed, 0 failed**
  - `localdev-process`: **9 unit + 11 real-process integration = 20 passed, 0 failed**
  - `localdev-runtime`: **3 unit + 10 real-archive integration = 13 passed, 0 failed**
  - `localdev-win`: **13 passed, 0 failed** (including real `SecureTempFile` DACL/SID/Drop tests)
  - `localdev-studio`: **0 tests** (compiles cleanly)
- `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 warnings)**
- `cargo build --release -p localdev-studio`: **PASS** (4m 07s)

### Frontend
- `npm run typecheck` (`tsc --noEmit`): **PASS (0 errors)**
- `npm test -- --run` (`vitest run`): **9 passed, 0 failed**
- `npm run build` (`vite build`): **PASS** (`dist/assets/index-DBCp1o8s.js` 336.03 kB, `dist/assets/index-CWqiKw2-.css` 25.25 kB)

### Real MySQL 8.4.3 End-to-End Verification (Strictly Isolated)
Executed against read-only **`C:\laragon\bin\mysql\mysql-8.4.3-winx64\bin\`** executables with a 100% disposable temp `DataRoot`, minimal dedicated init config, isolated `my.ini`, and free ephemeral loopback port (never touched Laragon's `data\`, `my.ini`, services, or XAMPP MariaDB):
- Read-only external classification: **MySQL 8.4.3 LTS** (`is_valid: true`) vs **XAMPP MariaDB 10.4.32** (`MariaDbUnsupported`, `is_valid: false`).
- Real `mysqld.exe --defaults-file=... --validate-config` passed for valid config, created backup `.bak` on re-apply, and rejected invalid option.
- Real `mysqld.exe --initialize --console` with minimal init config created `.localdev-instance.json`, captured temporary root password in memory into Windows Credential Manager, and cleared `.localdev-initializing`.
- Re-initialization refused (`DataDirNotEmpty`); interrupted-init marker refused (`InterruptedInitialization`); mismatched LTS series `9.7` refused (`UnsafeDataDir`).
- Started real `mysqld.exe` → TCP `Healthy` → rotated expired temp root password via stdin + owner-only `SecureTempFile` → wrong password returned `AuthError`.
- Connected via real **`mysql_async 0.37.1` TLS** → `SELECT 1, @@version, @@datadir` verified `8.4.3` and exact `datadir` match.
- Created `localdev_test_app` (`utf8mb4`), inserted UTF-8 emoji row `hello utf8mb4 🚀`, created `app_user@127.0.0.1` with scoped DB privileges, confirmed `mysql` system schema drop refused.
- Created real `mysqldump.exe` backup (verified size > 0, SHA-256, `-- Dump completed on`), dropped DB with confirmation, restored backup, confirmed `hello utf8mb4 🚀` intact!
- Appended 1 byte to backup → restore refused with SHA-256 mismatch!
- Deleted `app_user`, gracefully shut down via `mysqladmin.exe --defaults-extra-file=<SecureTempFile> shutdown` → `ProcessState::Stopped`, port released, 0 occurrences of root password in `error.log`, Windows `PATH` untouched, test Credential Manager secret deleted.

---

## 5. Git Commits (Phase 3E)

1. `bfdb663` `feat: add owner-only NTFS temp file helper to localdev-win`
2. `ed83d32` `feat: add mysql settings and instance/backup DB helpers to core`
3. `592e880` `feat: add localdev-mysql models, detection, and mariadb distinction`
4. `ec1e32c` `feat: add safe mysql config manager and initialization`
5. `6918124` `feat: add mysql process supervision, graceful shutdown, and logs`
6. `46cf8fd` `feat: add secure mysql connection, database, and user managers`
7. `b6ff4e8` `feat: add verified mysql backup and restore manager`
8. `2dce00b` `fix: allow clean Healthy to Stopped transition in process state machine`
9. `e94a994` `fix: handle MySQL 8.4 SAN-less loopback TLS cert in connection builder`
10. `53eff51` `feat: add graceful shutdown diagnostics to mysql supervisor`
11. `e796d27` `test: add unit and real MySQL 8.4.3 lifecycle and backup tests`
12. `4e23086` `chore: update Cargo.lock for localdev-mysql and mysql_async`
13. `64d4575` `refactor: avoid holding MetadataDb across await in mysql backup`
14. `3bae3b8` `feat: wire mysql manager IPC and compact UI section`
15. *(followed by `docs: document Phase 3E architecture and verification report`)*

---

## 6. Security Review Summary

- **Data dir safety:** Strict path boundary inside `<DataRoot>\data\mysql\<instance-id>\`, no reparse points, emptiness check, `.localdev-initializing` recovery marker blocks auto-reinit, LTS series mismatch blocks auto-upgrade.
- **Credential protection:** Windows Credential Manager storage (zero plaintext in SQLite), explicit user-SID protected NTFS DACL `SecureTempFile` (`CREATE_NEW`, `FILE_FLAG_OPEN_REPARSE_POINT`, zero-overwrite `Drop`), zero passwords on argv or logs, `SecretRedactor` applied across errors & log tails.
- **SQL & identifier safety:** Strict `[A-Za-z0-9_]{1,64}` identifiers, loopback-only hosts (`127.0.0.1`/`localhost`/`::1`), parameterized `mysql_async` queries where supported, hard system-DB deny-list, no arbitrary SQL IPC.
- **Shutdown & corruption safety:** `kill_on_job_close: false`, `allow_force_kill_on_timeout: false`, `mysqladmin shutdown` over owner-only `.cnf`.
- **Backup/restore safety:** `.tmp` staging, completion marker check, SHA-256 verification (tampered backups refused), path-boundary guard, optional automatic pre-restore safety backup, cancellation cleanup.

---

## 7. Known Limitations & Deferred Work

- **No remote MySQL downloads or GPG signature auto-fetch:** Guided local import only; Oracle Release Engineering GPG `.asc` verification awaits pinned key/verifier tooling.
- **User create/edit UI & full `my.ini` editor drawer:** Rust backend functions (`create_user`, `grant_database_privileges`, `update_user_password`, `delete_user`, `mysql_update_config`) are implemented and real-tested; adding rich forms in the UI is deferred to Phase 6 polish to keep this view compact.
- **In-flight UI cancellation button:** `create_mysql_backup` / `restore_mysql_backup` support `CancellationToken`, ready to wire into the task-manager event stream.
- **MariaDB, PostgreSQL, Redis, phpMyAdmin, Laravel, `.test` domains, HTTPS:** Strictly out of scope for Phase 3E.

---

## 8. Gate Before Phase 3F

Phase 3E is complete, real-MySQL-8.4.3 verified, committed, and clean. **Stopping here and awaiting explicit user approval before starting Phase 3F.**
