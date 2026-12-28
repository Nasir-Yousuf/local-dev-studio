# LocalDev Studio — Phase 5 M3 Verification Report
## Laravel Project Creation, Curated Artisan Runner & Scoped MySQL Provisioning

**Date:** 2026-12-29  
**Branch:** `main`  
**Base Commit (M2):** `29cf36a`  
**Toolchain:** `stable-x86_64-pc-windows-msvc` (`rustc 1.99.1`), Visual Studio 2026 MSVC (`14.52.37025`), Windows 11 SDK (`10.0.26100.0`)  
**Scope:** Phase 5 M3 only inside `crates/localdev-laravel`. Zero Packagist downloads, zero global `PATH` or `hosts` changes, zero Phase 4 `OQ-4.4` execution.

---

## 1. Modules Added (`crates/localdev-laravel`)

| Module | Public APIs | Key Guarantees |
| :--- | :--- | :--- |
| `src/create.rs` | `CreateLaravelProjectRequest`, `CreateLaravelProjectResult`, `validate_project_folder_name()`, `plan_create_project_target()`, `create_laravel_project()`, `create_laravel_project_with_context()` | Reuses `localdev-composer::{validate_create_project_target, build_execution_context, run_composer_action_with_root}` (M0.1 + M0.3 JobObject & `env_clear()`). Targets strictly `<DataRoot>\projects\...`. Rejects non-empty dirs, reserved Windows device names, leading/trailing spaces/dots, traversal, and internal dirs. Registers project row in SQLite **only after** Composer exits `0` AND read-only `discover_laravel_project()` confirms `is_laravel_project == true`. Never overwrites or auto-deletes files. |
| `src/artisan.rs` | `ArtisanAction`, `ArtisanExecutionResult`, `build_artisan_args()`, `build_artisan_env()`, `preview_key_generate_env_diff()`, `run_artisan_action()` | Strictly allow-listed enum: `about`, `route:list` (optional `--json`), `migrate:status`, `config:clear`, `cache:clear`, `route:clear`, `view:clear`, `optimize:clear`, `key:generate` (requires `confirmed: true` + `.env` preview), `db:seed` (requires `confirmed: true`). Zero custom/shell commands. Direct `php.exe` argv execution, `env_clear()` allow-list, `JobObject` (`kill_on_close: true`), timeouts, `CancellationToken`, bounded redacted stdout/stderr. |
| `src/provision.rs` | `project_db_credential_target()`, `suggest_project_db_identifiers()`, `DbProvisionPreview`, `DbProvisionResult`, `ProvisionMysqlParams`, `preview_project_db_provisioning()`, `provision_project_mysql_db()` | Reuses `localdev-mysql` (`validate_sql_identifier`, `validate_mysql_username` ≤ 32 chars, `validate_mysql_host`, `generate_strong_password`, `connect_instance`, `verify_instance_identity`, `create_database`, `create_user`, `grant_database_privileges`). Scoped `<db_name>.*` loopback-only grants (never `*.*`). Stores password **only** in Windows Credential Manager (`LocalDevStudio/project/<id>/db`); zero plaintext in SQLite/logs/argv. Requires `confirmed: true` + SHA-256 TOCTOU hash for `.env` updates (backup + atomic replace). Reports exact partial state without silently dropping databases. |

---

## 2. Verification Results

| Check | Result |
| :--- | :--- |
| `cargo fmt --all -- --check` | **Passed** |
| `cargo clippy -p localdev-laravel --all-targets -- -D warnings` | **Passed (0 warnings)** |
| `cargo test -p localdev-laravel` | **11/11 passed** (`m2_discovery_env_logs`: 6, `m3_create_artisan_mysql`: 5) |

### M3 Tests (`crates/localdev-laravel/tests/m3_create_artisan_mysql.rs`)
1. `folder_name_and_create_target_validation_block_unsafe_paths` — caught & fixed raw trailing-space check in `validate_project_folder_name`.
2. `create_project_registers_only_after_success_and_validation` — local fake-composer PHP script (zero Packagist); verified SQLite insert on success and **no** insert on failure.
3. `artisan_allowlist_confirmation_gates_redaction_and_real_execution` — rejects `migrate:fresh`/`tinker`/`custom`, enforces `confirmed: true` for `db:seed` & `key:generate`, masks `APP_KEY` preview, runs real host PHP and scrubs `CANARY_ART_PW`.
4. `db_identifier_suggestions_and_preview_enforce_mysql_84_limits` — ≤ 64 DB, ≤ 32 user, blocks `mysql`/`root`/33-char user, masks password in preview.
5. `real_mysql_84_scoped_project_provisioning_and_env_update` — real isolated MySQL 8.4.3 instance; verified scoped user can `CREATE TABLE` on its own DB and is **denied** `SELECT mysql.user` and `CREATE DATABASE`; verified password stored in Credential Manager (cleaned up) and absent from SQLite bytes; verified `.env` backup created; verified graceful stop.

---

## 3. Limitations & Gated Tests
- Live Packagist `composer create-project laravel/laravel` E2E test remains gated behind separate explicit approval.
- Phase 4 `OQ-4.4` real Windows `hosts`/UAC test remains gated and unexecuted.
- Tauri IPC wiring (`projects_ipc.rs`), Apache VirtualHost sync, and React Project Manager UI belong to M4 and M5.
