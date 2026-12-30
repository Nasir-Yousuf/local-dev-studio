# LocalDev Studio — Phase 5 M1 Verification Report
## Project Metadata, SQLite Migration V5 & Task Registry

**Date:** 2026-12-29  
**Branch:** `main`  
**Base Commit (M0):** `106a709` (`PHASE-5-M0-VERIFICATION.md`)  
**Toolchain:** `stable-x86_64-pc-windows-msvc` (`rustc 1.99.1`), Visual Studio 2026 MSVC (`14.52.37025`), Windows 11 SDK (`10.0.26100.0`)  
**Scope:** Phase 5 M1 only. No `localdev-laravel` crate, no Laravel discovery/creation UI, no Artisan runner, no Packagist downloads, and no Phase 4 real Windows `hosts`/UAC smoke test were executed.

---

## 1. SQLite Migration V5 (`crates/localdev-core/src/db.rs`)

- **Pre-migration backup:** `MetadataDb::run_migrations()` automatically snapshots V4 databases via `VACUUM INTO` (`metadata.sqlite.v4.bak`) before running V5.
- **Additive extension of existing `projects` table (schema V5):**
  - `canonical_root_key TEXT` (backfilled via `normalize_path_key`)
  - `project_type TEXT NOT NULL DEFAULT 'laravel'`
  - `laravel_version TEXT`
  - `php_requirement TEXT`
  - `composer_runtime_id TEXT REFERENCES runtimes(id)`
  - `vhost_id TEXT REFERENCES virtual_hosts(id) ON DELETE SET NULL`
  - `db_credential_ref TEXT` (Windows Credential Manager key `LocalDevStudio/...` only — never plaintext passwords)
  - `health_status TEXT NOT NULL DEFAULT 'unknown'`
  - `last_health_check_at TEXT`
  - `last_error TEXT`
  - `updated_at TEXT` (backfilled from `created_at`)
- **Indexes added:**
  - `idx_projects_canonical_root_key` (`UNIQUE` partial index where `NOT NULL`)
  - `idx_projects_php_runtime_id`
  - `idx_projects_composer_runtime_id`
  - `idx_projects_mysql_instance_id`
  - `idx_projects_vhost_id`
- **Transactional duplicate safety:** Backfills and checks for Windows case-insensitive duplicate `canonical_root_key` values *before* creating the unique index. Legacy duplicates abort with `CoreError::Conflict` and roll back cleanly, leaving the database intact at V4.
- **Runtime reference protection:** `MetadataDb::is_runtime_referenced()` now covers `projects.composer_runtime_id` in addition to `projects.php_runtime_id`, `virtual_hosts.php_runtime_id`, and `mysql_instances.runtime_id`.
- **Error mapping:** Added `CoreError::Conflict(String)` mapping to `ErrorCode::Conflict`.

---

## 2. Typed Project Models & CRUD (`localdev-core`)

- Types exported: `ProjectServeMode`, `ProjectHealthStatus`, `ProjectDbRow`, `ProjectUpdate`.
- Methods on `MetadataDb`:
  - `register_project(&mut self, row: &ProjectDbRow)` — transactional `INSERT` (never silent overwrite), rejects duplicate `id` and case-insensitive duplicate `canonical_root_key` with `CoreError::Conflict`, validates `db_credential_ref` prefix (`LocalDevStudio/`).
  - `get_project(&self, id: &str)`
  - `get_project_by_canonical_key(&self, root_path: &Path)`
  - `list_projects(&self)`
  - `update_project(&mut self, id: &str, update: &ProjectUpdate)` — transactional explicit-field update, checks target `canonical_root_key` uniqueness on relocation.
  - `update_project_health(&self, id: &str, status: ProjectHealthStatus, last_error: Option<&str>)`
  - `unregister_project(&mut self, id: &str)` — removes **only** the SQLite row inside a transaction; linked `virtual_hosts.project_id` resets to `NULL`; never touches project files or MySQL databases.

---

## 3. Reusable `TaskRegistry` & Typed IPC (`src-tauri/src/tasks.rs`)

- Concurrency-safe `TaskRegistry` owning:
  - Unique task IDs (`<kind>-<seq>` or validated caller ID; rejects duplicate active IDs with `ErrorCode::Conflict`).
  - `TaskSnapshot` (`id`, `kind`, `project_id`, `status`, `summary`, `progress`, `progress_message`, `log_path`, `error_message`, `started_at`, `finished_at`, `cancellable`).
  - Redaction via `SecretRedactor` on all summaries, progress messages, and errors.
  - Active `CancellationToken` ownership (dropped automatically upon terminal status).
  - Per-project async locks (`project_lock(&self, project_id)`).
  - Retention pruning of completed tasks (`max_retained_completed = 100`) while never pruning `Running` tasks.
  - `RegisteredTaskGuard` RAII drop guard cancelling and marking abandoned/panicked tasks `Failed` so tasks never become unmanaged or stuck in `Running`.
- Replaced M0.3's ad-hoc `active_composer_tasks` map in `AppState` with `TaskRegistry`.
- **New IPC commands:** `task_list(limit?)` and `task_cancel(task_id)` (plus `composer_cancel_action` delegating to `TaskRegistry`).
- **Frontend types/client:** `TaskSnapshot` in `src/types/ipc.ts`; `listTasks()` and `cancelTask()` in `src/api/client.ts`.

---

## 4. Commits Created

| Commit | Summary |
| :--- | :--- |
| `5183185` | `feat(m1.1): add SQLite Migration V5 and ProjectDbRow CRUD` |
| `4e0a886` | `feat(m1.2): add reusable TaskRegistry and typed task_list/task_cancel IPC` |

---

## 5. Verification Results

| Check | Result |
| :--- | :--- |
| `cargo fmt --all -- --check` | **Passed** |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed (0 warnings across all 11 crates)** |
| `cargo test -p localdev-core` | **24/24 passed** (incl. V4→V5 upgrade backup, duplicate-path rollback, CRUD, case-insensitive uniqueness, cred-ref guard, safe unregister) |
| `cargo test -p localdev-studio` | **14 passed, 0 failed, 1 ignored (`OQ-4.4`)** (incl. 4 new `TaskRegistry` tests: lifecycle/redaction/JSON round-trip, cancellation/conflict/pruning, abandoned-guard cleanup, 16-way concurrent registration + project lock) |
| `npm run typecheck` (`tsc --noEmit`) | **Passed (0 errors)** |
| `npm test -- --run` (Vitest) | **12/12 passed** |
| `npm run build` (Vite production) | **Passed** (`dist/assets/index-CU__dVm-.js` `368.22 kB`, `index-Db2E3g_R.css` `26.83 kB`) |

---

## 6. Limitations & Deferred Items
- `TaskRegistry` keeps live/recent task history in memory; persisting task records into the existing SQLite `tasks` table will be wired when long-running project workflows (`create-project`, `artisan`) land in M3/M4.
- Throttled `localdev://task-progress` Tauri event emission will be attached to `TaskRegistry` when M3/M4 wires streaming progress.
- `OQ-4.4` real Windows `hosts`/UAC smoke test remains gated and unexecuted.
