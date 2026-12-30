# LocalDev Studio — Phase 6 M1.2 Verification Report

**Date:** 2026-12-29  
**Branch:** `main`  
**Starting HEAD:** `f3a1917` ([PHASE-6-M1.1-INDEPENDENT-REVIEW.md](file:///d:/local-dev/PHASE-6-M1.1-INDEPENDENT-REVIEW.md))  
**Code Commits:**
- `52f39fd` — `fix(p6-m1.2): make MySQL identity persist/clear transactional with row-count checks`
- `76f59bc` — `fix(p6-m1.2): propagate identity/recovery errors, hold quit lock, and complete lock coverage`

**Scope:** **Phase 6 M1.2 only** — targeted security and reliability remediation of every finding in [PHASE-6-M1.1-INDEPENDENT-REVIEW.md](file:///d:/local-dev/PHASE-6-M1.1-INDEPENDENT-REVIEW.md). Phase 6 M2, Named Pipe IPC, Phase 7, and the gated Phase 4 real Windows `hosts`/UAC smoke test (`OQ-4.4`) were **not** started or executed.

---

## 1. Starting Baseline & Scope

- Confirmed `main` at `f3a1917`, clean working tree.
- Read [PHASE-6-M1.1-INDEPENDENT-REVIEW.md](file:///d:/local-dev/PHASE-6-M1.1-INDEPENDENT-REVIEW.md), [PHASE-6-M1.1-VERIFICATION.md](file:///d:/local-dev/PHASE-6-M1.1-VERIFICATION.md), and inspected every affected function and caller in `db.rs`, `orchestrator.rs`, `lib.rs`, `recovery.rs`, `error.rs`, and `cross_service.rs`.
- Unmodified crates (`localdev-helper`, `localdev-domains`, `localdev-mysql`, `localdev-apache`, `localdev-laravel`, `localdev-php`, `localdev-composer`, `localdev-runtime`, `localdev-win`, `localdev-process`) remain completely untouched.

---

## 2. M1.1 Review Findings & Dispositions

| ID | Severity | Status | Fix Summary & Evidence |
| :--- | :---: | :---: | :--- |
| **M1.1-R1** | High | **Fixed** (`52f39fd`, `76f59bc`) | Made MySQL identity persistence transactional (`persist_mysql_process_identity_tx`), stopped swallowing `services` read errors, enforced affected-row check (`CoreError::NotFound` if `updated == 0`), and propagated persistence errors out of **all 4 callers** (`apache_start_inner`, `apache_reload`, `mysql_start`, `execute_stack_start_all`) with clear messages stating the service remains running while crash-recovery metadata is incomplete. |
| **M1.1-R2** | High | **Fixed** (`52f39fd`, `76f59bc`) | Made MySQL identity clearing transactional (`clear_mysql_process_identity_tx`), stopped swallowing `services` read errors, enforced affected-row check (`CoreError::NotFound`), and propagated both Apache and MySQL cleanup errors out of `apache_stop`, `mysql_stop`, and `execute_stack_stop_all` (producing `succeeded: false, partial_failure: true` on cleanup failure). |
| **M1.1-R3** | Medium | **Fixed** (`76f59bc`) | Extracted `stack_stop_all_locked` and `execute_quit_stop_all_with_guard`; `app_quit_with_mode("stop_all")` now holds `stack_op_lock` continuously from stopping services through `active_managed_services()` and `allow_exit.store(true)`, dropping `_guard` **before** `app.exit(0)`. |
| **M1.1-R4** | Medium | **Fixed** (`76f59bc`) | Added `stack_op_lock` to `mysql_set_active_runtime`, `stack_recover_processes`, and `project_provision_db_apply` (acquired **before** `project_lock`). Moved `project_rename` and `project_update_runtimes` SQLite updates onto `tokio::task::spawn_blocking`. Documented why `project_register` / `project_create` intentionally stay outside `stack_op_lock` (§7). |
| **M1.1-R5** | Low | **Fixed** (`76f59bc`) | Replaced PID-only `is_pid_alive(old_pid)` singleton overwrite guard with `should_update_mysql_singleton()` backed by full `verify_persisted_identity()` (creation time + exe path + runtime ID). Reclaims `Stopped`/`StalePid`/`IdentityMismatch` (including PID reuse); remains fail-safe on `Reattached` and `OrphanedUnknown`. |
| **M1.1-R6** | Low | **Documented & Retained** | Kept `kill_on_drop(false)` and full `shutdown_timeout_ms` reaper timeout for `GracefulCommand` (`manager.rs:747-783`). Retaining a hung `mysqladmin` handle offers no safety gain without risking force-kill; MySQL no-force-kill invariant takes priority. |
| **M1.1-R7** | Low | **Fixed** (`76f59bc`) | Changed `recover_persisted_services()` to return `Result<Vec<RecoveryOutcome>, String>`, propagating DB open, `list_services`, `list_mysql_process_identities`, and `JoinError`. Empty DB cleanly returns `Ok(vec![])`. Stale-PID cleanup errors are appended to `outcome.detail` as explicit warnings instead of silently ignored. |

---

## 3. Exact Files & Functions Modified

- [crates/localdev-core/src/db.rs](file:///d:/local-dev/crates/localdev-core/src/db.rs)
  - `update_mysql_process_identity`, `clear_mysql_process_identity` — check `updated == 0` and return `CoreError::NotFound`.
  - `persist_mysql_process_identity_tx` — single-transaction read of `services["mysql"]`, update of `mysql_instances` (with `updated == 0` rollback), and conditional upsert of `services["mysql"]`.
  - `clear_mysql_process_identity_tx` — single-transaction read of `services["mysql"].runtime_id`, clear of `mysql_instances` (with `updated == 0` rollback), and conditional clear of `services["mysql"]` only when `runtime_id == Some(instance_id)`.
  - Unit test `mysql_identity_tx_rolls_back_on_write_error_read_error_and_missing_row`.
- [src-tauri/src/orchestrator.rs](file:///d:/local-dev/src-tauri/src/orchestrator.rs)
  - `should_update_mysql_singleton` — full identity verification via `verify_persisted_identity`.
  - `clear_mysql_service_identity`, `persist_service_identity` — take `&mut MetadataDb` and delegate to transactional DB methods.
  - `recover_persisted_services` — returns `Result<Vec<RecoveryOutcome>, String>`, appends stale-cleanup warning to `outcome.detail`.
  - `execute_stack_start_all`, `execute_stack_stop_all` — propagate DB open / persistence / clearing / `JoinError` directly into step results instead of swallowing them.
- [src-tauri/src/lib.rs](file:///d:/local-dev/src-tauri/src/lib.rs)
  - `apache_start_inner`, `apache_reload`, `mysql_start`, `apache_stop`, `mysql_stop` — propagate identity persistence and clearing failures as `ErrorCode::InternalError` with accurate process-state messages.
  - `stack_recover_processes`, `mysql_set_active_runtime`, `project_provision_db_apply` — acquire `stack_op_lock` (preserving lock order).
  - `project_rename`, `project_update_runtimes` — move SQLite updates onto `spawn_blocking`.
  - `stack_stop_all_locked`, `execute_quit_stop_all_with_guard`, `app_quit_with_mode` — hold `stack_op_lock` across stop + active check + `allow_exit.store(true)`, dropping before `app.exit(0)`.
  - 4 new/updated tests in `m1_stack_tests`.
- [src-tauri/tests/cross_service.rs](file:///d:/local-dev/src-tauri/tests/cross_service.rs) — updated `recover_persisted_services` call with `.expect(...)`.

---

## 4. Persistence Error Propagation Behavior

- When an OS process starts/reloads cleanly but identity capture, DB open, SQLite write, or `spawn_blocking` fails:
  - The process is **never** falsely reported as stopped and is **never** killed.
  - `apache_start`, `apache_reload`, and `mysql_start` return `Err(ApiError::new(ErrorCode::InternalError, ...))` explicitly stating the process PID remains running while crash-recovery identity persistence failed.
  - `execute_stack_start_all` returns `Err(String)` from `mysql_start` / `apache_start`, causing `run_ordered_start` to record `succeeded: false` (aborting Apache launch if MySQL persistence failed, or reporting `partial_failure: true` if Apache persistence failed).
  - No secrets are included in any persistence error message.

---

## 5. MySQL Transaction & Identity-Clearing Analysis

- Both `persist_mysql_process_identity_tx` and `clear_mysql_process_identity_tx` wrap the `services["mysql"]` read, `mysql_instances` update (checked `updated == 0 -> CoreError::NotFound`), and conditional `services["mysql"]` write in a single SQLite transaction (`self.conn.transaction()?`).
- Dropping the transaction on any read error, `NotFound`, or write error rolls back all partial changes automatically.
- Synthetic `"mysql:<id>"` rows are never passed to `clear_service_process_identity` (`!svc_name.starts_with("mysql:")`).
- V1 `services` `CHECK (name IN ('apache', 'mysql'))` constraint remains fully respected with zero schema migrations required.
- Both `apache_verify_stopped` and `mysql_verify_stopped` in `execute_stack_stop_all` propagate cleanup errors so `stop_all` reports `succeeded: false, partial_failure: true` if cleanup fails.

---

## 6. Shutdown Synchronization Analysis

- `app_quit_with_mode("stop_all")` and `CloseRequested` now share the exact same `stack_op_lock` synchronization boundary:
  1. Acquire `stack_op_lock`.
  2. Stop primary stack (`stack_stop_all_locked`) — only for `app_quit_with_mode("stop_all")`.
  3. Check `active_managed_services()`.
  4. Only if stop succeeded AND zero managed services remain active, set `allow_exit = true`.
  5. **Drop `_guard` before calling `app.exit(0)` / `win.close()` / `win.emit(...)`.**
- No `std::sync::Mutex` is held across any `.await` point.

---

## 7. Operation Lock Coverage

- Established order strictly maintained: `stack_op_lock -> project_lock -> brief db.lock()`. `hosts_op_lock` remains independent.
- Protected under `stack_op_lock`: `process_start`, `process_stop`, `process_restart`, `apache_set_active_version`, `apache_update_config`, `apache_start`, `apache_stop`, `apache_restart`, `apache_reload`, `apache_upsert_vhost`, `apache_set_vhost_enabled`, `apache_remove_vhost`, `mysql_set_active_runtime`, `mysql_create_instance`, `mysql_initialize_instance`, `mysql_update_config`, `mysql_start`, `mysql_stop`, `mysql_restore_backup`, `stack_recover_processes`, `stack_start_all`, `stack_stop_all`, `app_quit_with_mode("stop_all")`, `CloseRequested`, `project_sync_vhost`, `project_set_enabled`, `project_unregister`, `project_provision_db_apply`.
- Intentionally **not** serialized behind `stack_op_lock`:
  - `project_register`, `project_create` (filesystem/project metadata only; do not touch Apache/MySQL runtime configs or processes).
  - `project_rename`, `project_update_runtimes`, `project_env_apply_update`, `project_artisan_run` (per-project `project_lock`; DB updates on `spawn_blocking`).
  - Read-only queries (`stack_get_status`, `*_list*`, `*_get_*`, `*_preview_*`).

---

## 8. Recovery Error Handling

- `recover_persisted_services` returns `Result<Vec<RecoveryOutcome>, String>`:
  - Empty DB -> `Ok(vec![])`.
  - Unopenable/corrupt DB or SQL query error -> `Err(...)` (returned by `stack_recover_processes` as `ErrorCode::InternalError`).
  - Never attaches to an unverified PID and never uses PID alone to establish process identity.
  - Stale-PID cleanup failures append a visible warning note to `outcome.detail`.

---

## 9. Child, Job Object & MySQL No-Force-Kill Guarantees

- `localdev-process` and `localdev-mysql` were untouched in M1.2; all M1/M1.1 invariants remain intact:
  - `child` and `job` ownership preserved across all non-exit `stop_locked` arms.
  - `stop_timeout_degraded` and `monitor_gen` prevent stale monitors from overwriting `Degraded -> Healthy`.
  - `allow_force_kill_on_timeout == false` for MySQL; `GracefulCommand` retains `kill_on_drop(false)` with full `shutdown_timeout_ms` budget.

---

## 10. Tests Added & Coverage

1. `localdev_core::db::tests::mysql_identity_tx_rolls_back_on_write_error_read_error_and_missing_row` — real SQLite `BEFORE INSERT`/`BEFORE UPDATE` `RAISE(ABORT, ...)` triggers verify atomic rollback of `mysql_instances` on both persist and clear; verifies `CoreError::NotFound` on missing instance ID; verifies dropped `services` table causes `Err` (never swallowed) without mutating `mysql_instances`.
2. `localdev_studio_lib::m1_stack_tests::multi_instance_mysql_identity_persist_and_clear_preserves_other_instance` — verifies `mysql-b` cannot hijack live `mysql-a` singleton, clearing `mysql-b` preserves `mysql-a` & singleton, missing instance ID returns `Err`, invalid PID returns `Err`.
3. `localdev_studio_lib::m1_stack_tests::should_update_mysql_singleton_handles_pid_reuse_and_orphan_safely` — verifies `None`, same `runtime_id`, live `Reattached` (`false`), simulated PID reuse via mismatched creation time (`true`), `OrphanedUnknown` (`false`, fail-safe), and `StalePid` (`true`).
4. `localdev_studio_lib::m1_stack_tests::recover_persisted_services_distinguishes_empty_open_error_and_corrupt_db` — verifies empty DB returns `Ok(vec![])`, directory-as-DB returns `Err`, and corrupt non-SQLite file returns `Err`.
5. `localdev_studio_lib::m1_stack_tests::stack_stop_all_reports_partial_failure_when_apache_cleanup_fails` — verifies `execute_stack_stop_all` returns `succeeded: false, partial_failure: true` with explicit `"clearing crash-recovery identity failed"` detail on DB failure.
6. `localdev_studio_lib::m1_stack_tests::execute_quit_stop_all_with_guard_blocks_concurrent_start_and_refuses_partial` — verifies failed `stop_all` keeps `allow_exit == false` and a concurrent `stack_op_lock` waiter is blocked until `allow_exit` is set.

---

## 11. Full Verification Results

Executed on Windows (`task-1085`, exit code `0`):

| Check | Result | Notes |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | 0 diffs |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | 0 warnings (25.85s) |
| `cargo test --workspace` | **PASS** | **182 passed, 0 failed, 1 ignored** (`gated_real_windows_hosts_uac_smoke_test`, OQ-4.4) |
| `cargo build --release -p localdev-helper` | **PASS** | `2,116,096` bytes (1m 06s) |
| `cargo build --release -p localdev-studio` | **PASS** | `24,527,872` bytes (3m 51s) |
| `npm run typecheck` | **PASS** | `tsc --noEmit` exit 0 |
| `npm test -- --run` | **PASS** | **18 passed (2 files)** (`Projects.test.tsx`: 6, `App.test.tsx`: 12) |
| `npm run build` | **PASS** | `dist/index.html` 0.49 kB, `index-DQOrRXxQ.css` 29.13 kB, `index-EHEsPEUy.js` 424.43 kB |
| Real Windows `hosts` integrity | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (unchanged) |

---

## 12. Remaining Limitations & Deferred Items

- **`GracefulCommand` hung-handle tracking (M1.1-R6):** Intentionally retained (`kill_on_drop(false)`) to protect MySQL shutdown safety.
- **Not independently exercised in automated tests:**
  - Interactive Win32 desktop close-button test for `CloseRequested`.
  - Direct mocked `ERROR_ACCESS_DENIED` (`5`) test for `is_pid_alive`.
  - Live `apache_restart` invalid-`-t` syntax test while a real `httpd.exe` stays running (missing `httpd.conf` preflight is unit-tested).
  - Deterministically paused *in-flight* pre-stop `monitor_loop` probe test (post-timeout passing probe regression test passes, and code double-checks `cancel` + `monitor_gen`).
- **M0 security regression check:** Zero changes to `localdev-helper` or `localdev-domains`. All M0 protections (no arbitrary file deletion, no response overwrite, no reparse/hardlink regression, no MySQL force-kill, no project/datadir deletion) remain intact.
- **Explicitly deferred:** Phase 6 M2 (including approved **Option B** authenticated local Named Pipe IPC), Phase 7 packaging, and `OQ-4.4` real Windows `hosts`/UAC smoke test.
