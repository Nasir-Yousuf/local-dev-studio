# LocalDev Studio — Phase 6 M1.3 Verification Report

**Date:** 2026-12-29  
**Branch:** `main`  
**Starting HEAD:** `4a4b651` ([PHASE-6-M1.2-INDEPENDENT-REVIEW.md](file:///d:/local-dev/PHASE-6-M1.2-INDEPENDENT-REVIEW.md))  
**Code Commits:**
- `bf994b3` — `fix(p6-m1.3): report partial_failure when MySQL starts before persistence error`
- `9bb250d` — `fix(p6-m1.3): reject service starts after shutdown authorization and lock MySQL backups`

**Scope:** **Phase 6 M1.3 only** — narrowly scoped shutdown-authorization and MySQL operation-lock hardening. Named Pipe IPC, Phase 6 M2, Phase 7, and the gated Phase 4 real Windows `hosts`/UAC smoke test (`OQ-4.4`) were **not** started or executed.

---

## 1. Starting Baseline & M1.2 Finding Mapping

- Confirmed `main` at `4a4b651`, clean working tree.
- Note on ID numbering in [PHASE-6-M1.2-INDEPENDENT-REVIEW.md](file:///d:/local-dev/PHASE-6-M1.2-INDEPENDENT-REVIEW.md):

| Doc ID | Severity | Topic | M1.3 Disposition |
| :--- | :---: | :--- | :--- |
| **M1.2-R1** | Medium | Queued service-start IPC lacks `allow_exit` check under `stack_op_lock` | **Fixed** (`9bb250d`) |
| **M1.2-R2** | Low | `execute_stack_start_all` reports `partial_failure: false` on post-spawn MySQL persistence error | **Fixed** (`bf994b3`) |
| **M1.2-R3** | Low | Orphaned legacy `services["mysql"]` referencing deleted `mysql_instances` row cannot auto-clear on `StalePid` | **Retained fail-safe & documented** (§7) |
| **M1.2-R4** | Low | Live MySQL SQL/backup commands omit `stack_op_lock` | **Classified; `mysql_create_backup` locked** (`9bb250d`, §5) |
| **M1.2-R5** | Low | `GracefulCommand` hung-handle tracking not retained after timeout | **Retained fail-safe & documented** (§8) |

---

## 2. Shutdown Race Root Cause & Fix (`M1.2-R1`)

- **Root cause:** `execute_quit_stop_all_with_guard` (`app_quit_with_mode("stop_all")`) and `CloseRequested` set `allow_exit = true` under `stack_op_lock` and then drop `_guard` before calling `app.exit(0)` / `win.close()`. A service-start command already queued waiting on `stack_op_lock` could wake up in that window and spawn a new process right as the application exited.
- **Fix:** Added `ensure_not_shutting_down(allow_exit: &AtomicBool, action: &str) -> Result<(), ApiError>` in [lib.rs](file:///d:/local-dev/src-tauri/src/lib.rs) returning `ErrorCode::Cancelled` (`"Cannot {action}: LocalDev Studio shutdown has already been authorized."`), invoked immediately after acquiring `stack_op_lock` before any process spawn, Job Object creation, or state mutation.
- **Zero lock changes / zero nested locks:** Checked under the existing `stack_op_lock`; no `std::sync::Mutex` is held across `.await`.

---

## 3. Complete Service-Start IPC Audit

Every IPC command capable of starting, restarting, or reloading a managed service was audited (verified via `reload_managed_apache` in `crates/localdev-apache/src/supervision.rs:165-183` that `apache_reload` calls `stop` + `start_managed_apache`):

| Command | Holds `stack_op_lock`? | Calls `ensure_not_shutting_down`? |
| :--- | :---: | :---: |
| `process_start` | Yes | **Yes** (`"start process"`) |
| `process_restart` | Yes | **Yes** (`"restart process"`) |
| `apache_start` | Yes | **Yes** (`"start Apache"`) |
| `apache_restart` | Yes | **Yes** (`"restart Apache"`) |
| `apache_reload` | Yes | **Yes** (`"reload Apache"`) |
| `mysql_start` | Yes | **Yes** (`"start MySQL"`) |
| `stack_start_all` | Yes | **Yes** (`"start stack"`) |

`apache_start_inner` is internal-only and called exclusively by `apache_start` and `apache_restart` while holding `stack_op_lock` after checking `allow_exit`.

---

## 4. `execute_stack_start_all` Partial-Failure Accuracy (`M1.2-R2`)

- Added `mysql_spawned: Arc<AtomicBool>` in `execute_stack_start_all` ([orchestrator.rs](file:///d:/local-dev/src-tauri/src/orchestrator.rs)), set to `true` immediately after `start_managed_mysql(...)` returns `Ok`.
- If `run_ordered_start` finishes with `!report.succeeded` and `mysql_spawned` is `true`, `report.partial_failure` is set to `true` — accurately reflecting a live running MySQL process even when post-spawn identity persistence failed (no string matching and no signature change to `run_ordered_start`).

---

## 5. Live MySQL Command-Lock Classification (`M1.2-R4`)

| Command | Classification | Reasoning |
| :--- | :---: | :--- |
| `mysql_create_backup` | **A — Added `stack_op_lock`** (`9bb250d`) | Spawns long-running `mysqldump.exe` and writes backup artifacts/metadata; running concurrently with `mysql_stop`, `mysql_restore_backup`, or `mysql_update_config` can corrupt snapshot consistency or abort mid-stream. |
| `mysql_set_active_runtime`, `mysql_create_instance`, `mysql_initialize_instance`, `mysql_update_config`, `mysql_start`, `mysql_stop`, `mysql_restore_backup`, `project_provision_db_apply` | **A — Already holds `stack_op_lock`** | Lifecycle, config, init, restore, or provisioning operations that mutate instance config/data or runtime state. |
| `mysql_create_database`, `mysql_drop_database`, `mysql_create_user`, `mysql_grant_database`, `mysql_update_user_password`, `mysql_delete_user` | **C — No additional lock needed** | Short, atomic DDL/DCL statements over a live MySQL connection. MySQL 8.4 enforces its own transactional data dictionary and metadata locks; none touch local configs, `datadir` files, backups, or process identity. Concurrent shutdown fails the statement cleanly at the TCP/MySQL layer. |
| `mysql_list_installations`, `mysql_list_databases`, `mysql_list_users`, `mysql_list_backups`, `mysql_test_connection` | **C — Read-only** | Strictly read-only inspection; no global serialization justified. |

*(No speculative per-instance lock layer was introduced; `stack_op_lock -> project_lock -> brief db.lock()` remains unchanged.)*

---

## 6. Orphaned Legacy MySQL Identity Analysis (`M1.2-R3`)

- When a legacy `services["mysql"]` row holds a dead PID and references a `mysql_instances` row that has already been deleted, `clear_mysql_process_identity_tx` sees `updated == 0`, returns `CoreError::NotFound`, and rolls back clearing `services["mysql"]`.
- **Decision: Retain fail-safe behavior.** Relaxing `updated == 0` in `clear_mysql_process_identity_tx` would weaken mismatch detection during `mysql_stop`, and auto-clearing legacy metadata solely because an instance row is absent is unsafe during automated recovery.
- **Actual recovery behavior:**
  1. `recover_persisted_services` never attaches to or kills the dead PID and appends an explicit warning to `outcome.detail`.
  2. When the next managed MySQL instance starts, `should_update_mysql_singleton()` sees `RecoveryStatus::StalePid` (or `IdentityMismatch`) and safely reclaims the legacy `services["mysql"]` slot inside the atomic persistence transaction.

---

## 7. `GracefulCommand` Limitation (`M1.2-R5`)

- `crates/localdev-process/src/manager.rs` was **not** modified.
- `kill_on_drop(false)` and full `shutdown_timeout_ms` reaper timeout remain intact, preserving the MySQL no-force-kill guarantee and existing Job Object ownership.

---

## 8. Tests Added & Coverage

1. `localdev_studio_lib::m1_stack_tests::ensure_not_shutting_down_rejects_after_exit_authorized_and_allows_normal_start` — verifies all 7 action labels succeed when `allow_exit == false` and fail with `ErrorCode::Cancelled` when `allow_exit == true`.
2. `localdev_studio_lib::m1_stack_tests::queued_service_start_rejected_after_quit_authorizes_exit` — uses deterministic `tokio::sync::Notify` (no sleeps) to queue a starter behind `execute_quit_stop_all_with_guard`, verifies the queued starter wakes after guard drop and is rejected with `ErrorCode::Cancelled`, and verifies repeated quit requests leave `allow_exit == true` consistently.

---

## 9. Security & Data-Safety Checks

- Zero changes to `localdev-helper`, `localdev-domains`, `localdev-mysql`, `localdev-apache`, `localdev-process`, `localdev-win`, or `localdev-core`.
- Real Windows `hosts` untouched: **`880` bytes**, SHA-256 **`73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65`**.
- No MySQL force-kill, no PID-only process identity, no `datadir` deletion/reinit, no user project deletion/overwrite, no helper IPC changes.

---

## 10. Full Verification Results

Executed on Windows (`task-1146`, exit code `0`):

| Check | Result | Notes |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | 0 diffs |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | 0 warnings (13.92s) |
| `cargo test --workspace` | **PASS** | **184 passed, 0 failed, 1 ignored** (`gated_real_windows_hosts_uac_smoke_test`, OQ-4.4) |
| `cargo build --release -p localdev-helper` | **PASS** | `2,116,096` bytes (1.23s cached) |
| `cargo build --release -p localdev-studio` | **PASS** | `24,519,680` bytes (2m 31s) |
| `npm run typecheck` | **PASS** | `tsc --noEmit` exit 0 |
| `npm test -- --run` | **PASS** | **18 passed (2 files)** (`Projects.test.tsx`: 6, `App.test.tsx`: 12) |
| `npm run build` | **PASS** | `dist/index.html` 0.49 kB, `index-DQOrRXxQ.css` 29.13 kB, `index-EHEsPEUy.js` 424.43 kB |
| Real Windows `hosts` integrity | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` |

---

## 11. Remaining Limitations & Stop Condition

- Retained fail-safe limitations: `M1.2-R3` (orphaned legacy `services["mysql"]` referencing deleted `mysql_instances` row — reclaimed safely on next MySQL start) and `M1.2-R5` (`GracefulCommand` hung-handle retention deferred to protect MySQL no-force-kill).
- Previously noted test gaps unchanged: desktop `CloseRequested` manual click test, mocked `ERROR_ACCESS_DENIED` PID check, live invalid-`-t` `apache_restart` test, deterministically paused pre-stop probe test, and IPC-level `mysql_create_backup` vs `mysql_stop` race test.
- **Explicitly deferred:** Phase 6 M2 (including approved **Option B** authenticated local Named Pipe IPC), Phase 7 packaging, and `OQ-4.4` real Windows `hosts`/UAC smoke test.
