# LocalDev Studio — Phase 6 M1.3 Independent Security & Concurrency Review

**Date:** 2026-12-29  
**Starting HEAD:** `4a4b651`  
**Implementation HEAD:** `159673c`  
**Commits Reviewed:**
- `bf994b3` — `fix(p6-m1.3): report partial_failure when MySQL starts before persistence error`
- `9bb250d` — `fix(p6-m1.3): reject service starts after shutdown authorization and lock MySQL backups`
- `159673c` — `docs: add Phase 6 M1.3 verification report`

**Mode:** **Read-Only Review** — zero application source code or test files modified.  
**Diff Stats:** `3 files changed, 271 insertions(+), 2 deletions(-)` (`src-tauri/src/lib.rs`, `src-tauri/src/orchestrator.rs`, `PHASE-6-M1.3-VERIFICATION.md`).  
**Finding Counts:** **0 Critical · 0 High · 0 Medium · 2 Low · 2 Informational**  
**Final Verdict:** **A. PASS — Safe to proceed to Phase 6 M2.** All M1.3 hardening objectives are verified against actual source code, zero regressions were introduced into M0/M1/M1.1/M1.2, and no hidden bypass paths exist.

---

## 1. Objective-by-Objective Status

| M1.2 ID | Objective | Status | Evidence |
| :--- | :--- | :---: | :--- |
| **M1.2-R1** | Reject queued service starts/restarts/reloads after `allow_exit == true` under `stack_op_lock` | **Verified fixed** | All 7 entry points (`process_start` `lib.rs:483`, `process_restart` `510`, `apache_start` `1491`, `apache_restart` `1540`, `apache_reload` `1571`, `mysql_start` `1831`, `stack_start_all` `2760`) acquire `stack_op_lock` first, then immediately call `ensure_not_shutting_down(&state.allow_exit, ...)` before any DB read, config check, Job Object creation, or spawn. Confirmed zero hidden bypass paths across `src-tauri/src/*.rs`. |
| **M1.2-R2** | Set `partial_failure = true` when MySQL spawns before a persistence error | **Verified fixed** | `mysql_spawned` (`orchestrator.rs:616, 635, 765-767`) flips `true` strictly after `start_managed_mysql(...)` returns `Ok`; pre-spawn failures leave `partial_failure = false`; post-spawn persistence failures set `partial_failure = true`. |
| **M1.2-R3** | Orphaned legacy `services["mysql"]` referencing deleted `mysql_instances` row | **Verified fixed (fail-safe retained)** | Strict `CoreError::NotFound` rollback preserved in `clear_mysql_process_identity_tx` (`db.rs:1510-1522`); `recover_persisted_services` warns in `outcome.detail` without PID-only attachment or unsafe deletion; `should_update_mysql_singleton` (`orchestrator.rs:322-345`) safely reclaims `StalePid`/`IdentityMismatch` while remaining fail-safe on `OrphanedUnknown` (incl. `ERROR_ACCESS_DENIED`). |
| **M1.2-R4** | Live MySQL SQL & backup lock classification | **Verified fixed** | `mysql_create_backup` (`lib.rs:2365`) now acquires `stack_op_lock`. Confirmed `restore_mysql_backup` (`crates/localdev-mysql/src/backup.rs:429`) calls `localdev_mysql::create_mysql_backup` directly (no recursive IPC deadlock). No other code path invokes `mysqldump.exe`. Short atomic DDL/DCL and read-only MySQL commands correctly omit global locking. |
| **M1.2-R5** | `GracefulCommand` hung-handle limitation | **Verified (retained safely)** | `crates/localdev-process/src/manager.rs` untouched in `4a4b651..159673c`. `kill_on_drop(false)`, full `shutdown_timeout_ms` budget, Job Object ownership, and MySQL no-force-kill invariant remain intact. |

---

## 2. Service-Start & Call-Path Verification (`M1.2-R1`)

Searched `src-tauri/src/*.rs` for all references to `start_managed_apache`, `reload_managed_apache`, `start_managed_mysql`, `execute_stack_start_all`, `apache_start_inner`, `process_manager.start`, `process_manager.restart`, and `spawn(`.

- **Every managed-service start/restart/reload path goes through `stack_op_lock` → `ensure_not_shutting_down`:**
  - `apache_start_inner` (`lib.rs:1392`) is private and invoked only by `apache_start` (`1494`) and `apache_restart` (`1567`).
  - `reload_managed_apache` (`lib.rs:1599`) is invoked only by `apache_reload` (`1571`).
  - `start_managed_mysql` (`lib.rs:1856`, `orchestrator.rs:621`) is invoked only by `mysql_start` (`1831`) and `stack_start_all` (`2760`).
  - `projects_ipc.rs:724` `spawn()` launches an explicit user terminal window (not a managed background service).
- **No lock-order inversion, nested lock, or `std::sync::Mutex` across `.await` introduced.**
- **Normal startup (`allow_exit == false`) and repeated quit requests remain safe.**

---

## 3. Findings (Low & Informational Only)

### Low Severity

- **M1.3-R1 [Low] — `queued_service_start_rejected_after_quit_authorizes_exit` signals before blocking on `Mutex::lock()` and tests helper sequence rather than IPC wrappers**
  - **File / Lines:** `src-tauri/src/lib.rs:4344-4360` (`queued_service_start_rejected_after_quit_authorizes_exit`).
  - **Failure / Limitation:** `starter_queued_c.notify_one()` fires right before `let _g = lock_s.lock().await`, relying on a single `tokio::task::yield_now().await` for `queued_start` to park on the mutex before `release_quit.notify_one()`. Also, both M1.3 tests exercise `ensure_not_shutting_down` directly rather than full Tauri IPC handlers.
  - **Why it matters:** On a multi-threaded Tokio scheduler the task could theoretically be slightly delayed before parking; checking via `lock.try_lock()` wait or wrapping `start_service_guarded` would make the test strictly race-free.
  - **Recommended remediation:** Non-blocking polish (if touched later, use a `tokio::sync::Barrier` or a tiny `run_guarded_start` helper shared with the command handlers).

- **M1.3-R2 [Low] — No dedicated test exercises `mysql_spawned` flipping `partial_failure = true` in `execute_stack_start_all`**
  - **File / Lines:** `src-tauri/src/orchestrator.rs:616, 635, 765-767`.
  - **Failure / Limitation:** The `mysql_spawned` logic is clean and verified statically, but no automated test currently injects a post-spawn persistence error inside `execute_stack_start_all` to assert `report.succeeded == false && report.partial_failure == true`.
  - **Why it matters:** Low risk because the implementation is 5 straightforward lines using `AtomicBool`.
  - **Recommended remediation:** Optional coverage when expanding `orchestrator.rs` tests in future milestones.

### Informational

- **M1.3-I1 [Informational] — `mysql_create_backup` and `mysql_restore_backup` do not check `ensure_not_shutting_down` under `stack_op_lock`**
  - **File / Lines:** `src-tauri/src/lib.rs:2365, 2404`.
  - **Detail:** These spawn short-lived CLI helpers (`mysqldump.exe` / `mysql.exe`) rather than background services. If queued behind `app_quit_with_mode("stop_all")`, they would wake after MySQL is stopped and fail cleanly before exit. Checking `ensure_not_shutting_down` in both is optional polish.

- **M1.3-I2 [Informational] — Pre-existing local `CancellationToken::new()` in `mysql_create_backup` / `mysql_restore_backup` is not wired to `TaskRegistry`**
  - **File / Lines:** `src-tauri/src/lib.rs:2383, 2428`.
  - **Detail:** Unrelated to M1.3; noted for future Phase 6 UX/task-cancellation completeness.

---

## 4. Regression, Security & Data-Safety Assessment

- **M0 / M1 / M1.1 / M1.2 regressions:** **None found.** Zero changes in `localdev-helper`, `localdev-domains`, `localdev-core`, `localdev-process`, `localdev-win`, `localdev-apache`, `localdev-mysql`, `localdev-php`, `localdev-composer`, `localdev-laravel`, or `localdev-runtime`.
- **Real Windows `hosts` file verified read-only:** `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (unchanged).
- **MySQL safety:** No force-kill paths, no PID-only attachment, no `datadir` deletion/reinit, no backup/restore deadlock.

---

## 5. Final Verdict

**A. PASS — Safe to proceed to Phase 6 M2** (including the approved **Option B** authenticated local Named Pipe IPC per [PHASE-6-M0-HELPER-IPC-ADR.md](file:///d:/local-dev/PHASE-6-M0-HELPER-IPC-ADR.md)).

---

**STOP:** Independent review complete. Zero application source or test files modified. Awaiting your explicit authorization before beginning Phase 6 M2.
