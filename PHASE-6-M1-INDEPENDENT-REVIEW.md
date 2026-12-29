# LocalDev Studio — Phase 6 M1 Independent Code Review

**Date:** 2026-12-29  
**Reviewed Range:** `021fd43..34a6b27` (branch `main`, HEAD `34a6b27`)  
**Mode:** **Review Only** — zero application source or test changes made.  
**Diff Stats:** `7 files changed, 602 insertions(+), 102 deletions(-)` (`localdev-win/src/process.rs`, `localdev-process/src/{state,manager}.rs`, `localdev-process/tests/real_process.rs`, `localdev-apache/src/supervision.rs`, `src-tauri/src/lib.rs`, `PHASE-6-M1-VERIFICATION.md`).  
**Verdict:** **PASS WITH TARGETED FOLLOW-UPS** — Zero Critical defects, zero deadlocks, zero MySQL force-kill regressions, and zero M0 security regressions. **4 High** and **6 Medium** concrete findings (plus missing regression tests) should be cleaned up in a brief M1.1 polish commit (or tracked at the top of M2 if approved).

---

## 1. Findings Verified Against Actual Diff

| Claim in `PHASE-6-M1-VERIFICATION.md` | Verified in Diff? | Notes |
| :--- | :---: | :--- |
| `Stopping → Degraded` keeps timed-out MySQL & cancelled stop active (`is_active() == true`) and respawns `monitor_loop` | **Yes — with race** | Confirmed in `manager.rs:732-878`; see **M1-R2** for stale `monitor_loop` health-probe overwrite race. |
| Force-kill failure / wait timeout never falsely reports `Stopped` | **Yes** | Confirmed in `manager.rs:811-879`; keeps `child`+`job`, transitions to `Degraded`, returns `Err(ProcessError::Internal)`. |
| `GracefulCommand` reaped asynchronously with bounded timeout & redacted stderr | **Yes — minor caveat** | Confirmed in `manager.rs:658-697`; see **M1-R5**. |
| `unregister` acquires `op_lock` and checks `Arc::ptr_eq` | **Yes** | Confirmed in `manager.rs:210-227`. |
| `is_pid_alive` treats `ERROR_ACCESS_DENIED` (`5`) as alive | **Yes** | Confirmed in `win/src/process.rs:120-126`; lacks direct `ACCESS_DENIED` unit test (**M1-R10**). |
| `apache_reload` & `apache_restart` propagate stop errors (ignoring only `NotRegistered`) | **Yes** | Confirmed in `apache/src/supervision.rs:178-182` and `lib.rs:1458-1465`. |
| `stack_op_lock` → `project_lock` → `db.lock()` ordering respected with zero `std::sync::Mutex` across `.await` | **Yes — partial coverage** | Verified on all M1-modified handlers; several config/init/restore handlers still omit `stack_op_lock` (**M1-R6**). |
| `stack_get_status` strictly read-only | **Yes** | `recover_persisted_services()` removed; see minor unused `let _ = &paths;` (**M1-R11**). |
| `app_quit_with_mode("stop_all")` refuses exit while any managed service remains active | **Yes** | Checks `active_managed_services()` before `allow_exit.store(true)` + `app.exit(0)`. |
| `CloseRequested` no longer calls `block_on` on Win32 UI thread | **Yes — tiny TOCTOU** | Uses `api.prevent_close()` + `tauri::async_runtime::spawn()`; see **M1-R8**. |

---

## 2. Potential Defects Identified (Prioritized)

### High Severity

- **M1-R1 [High] — `mysql_stop` unconditionally clears singleton `services["mysql"]` identity**
  - **Location:** `src-tauri/src/lib.rs:1814-1817` (`mysql_stop`)
  - **Root cause:** `db.clear_service_process_identity("mysql", true)` clears the single `"mysql"` row in `services` regardless of which `instance_id` owns it. Stopping `mysql-b` while `mysql-a` is still running wipes `mysql-a`'s crash-recovery entry in `services` (even though `mysql_instances` tracks per-instance `last_pid`, `recover_persisted_services()` reads `services`).
  - **Fix:** Check `services["mysql"].runtime_id == Some(row.id)` before clearing, or key `services` per instance (`mysql:<id>`).

- **M1-R2 [High] — Old `monitor_loop` can race with respawned `monitor_loop` and overwrite `Degraded → Healthy`**
  - **Location:** `crates/localdev-process/src/manager.rs:502-520` (`monitor_loop`), `732-878` (`stop_locked`)
  - **Root cause:** When `stop_locked` cancels the old `run_cancel` token, an old `monitor_loop` currently awaiting `run_health_probe(cfg, Some(&identity)).await` does **not** check `cancel.is_cancelled()` before writing `guard.last_health` and transitioning state (`guard.state.is_active() && guard.state != ProcessState::Stopping` is still `true` for `Degraded`!). It can briefly coexist with the respawned `monitor_loop` and **flip a stop-timed-out `Degraded` MySQL back to `Healthy`**, hiding the shutdown failure!
  - **Fix:** Immediately after `run_health_probe().await`, re-check `if cancel.is_cancelled() { return; }` (and verify `Arc::ptr_eq` / matching `cancel` token inside the `arc.write()` guard!).

- **M1-R3 [High] — `persist_service_identity` silently drops errors & `services["mysql"]` overwrites multi-instance identity**
  - **Location:** `src-tauri/src/lib.rs:1428-1434`, `1745-1770`, `orchestrator.rs:313-355`
  - **Root cause:** `capture_process_identity(pid)` failures silently store `None` for `creation_time_100ns` (leaving `OrphanedUnknown` on restart), and `db.upsert_service` / `update_mysql_process_identity` errors are discarded (`let _ =`). Starting a second MySQL instance overwrites the single `services["mysql"]` row.
  - **Fix:** Log `tracing::warn!` on persistence errors and track MySQL identities per `instance_id` inside `recover_persisted_services()`.

- **M1-R4 [High] — Stray `#[tauri::command]` attribute left on helper `apache_start_inner`**
  - **Location:** `src-tauri/src/lib.rs:1375-1376` (`apache_start_inner`)
  - **Root cause:** Renaming `apache_start` to `apache_start_inner(&AppState)` left `#[tauri::command]` attached. It is unregistered in `generate_handler![]` (no IPC exposure), but is dead macro code and risks accidental registration/build confusion.
  - **Fix:** Remove `#[tauri::command]` from `apache_start_inner`.

### Medium Severity

- **M1-R5 [Medium] — `GracefulCommand` reaper drops hung handle & caps timeout at `15 s`**
  - **Location:** `crates/localdev-process/src/manager.rs:664-697` (`stop_locked`)
  - **Root cause:** `tokio::time::timeout(15_000 ms, graceful_child.wait_with_output())` drops the future on timeout (safe: `kill_on_drop(false)` doesn't kill `mysqladmin`), leaving an untracked child if it hangs; also `15 s` is shorter than MySQL's `60 s` shutdown timeout.
- **M1-R6 [Medium] — Remaining mutating Apache/MySQL commands omit `stack_op_lock`**
  - **Location:** `src-tauri/src/lib.rs:1200, 1270, 1610, 1645, 1669, 2226` (`apache_set_active_version`, `apache_update_config`, `mysql_create_instance`, `mysql_initialize_instance`, `mysql_update_config`, `mysql_restore_backup`)
  - **Impact:** Can race against concurrent `apache_start`/`apache_restart`/`mysql_start`/`stack_stop_all` on config files or runtime selection.
- **M1-R7 [Medium] — `Wait error` arm in `stop_locked` drops `child` and marks `Failed` (`is_active() == false`)**
  - **Location:** `crates/localdev-process/src/manager.rs:762-768`
  - **Impact:** If `c.wait()` ever returns `Err(io_err)` while the OS child is still alive, handle tracking is lost and `is_active()` becomes `false`.
- **M1-R8 [Medium] — `CloseRequested` check-then-close window & async commands running blocking I/O on Tokio workers**
  - **Location:** `src-tauri/src/lib.rs:3567-3576` (`CloseRequested`), `2991, 3014, 3334` (`project_rename`, `project_update_runtimes`, `project_env_apply_update`)
  - **Impact:** A concurrent `apache_start`/`mysql_start` between `active_managed_services()` returning empty and `win.close()` firing would be missed; `apply_env_updates` runs `fs::copy`/`sync_all`/`rename` directly on a Tokio worker instead of `spawn_blocking`.
- **M1-R9 [Medium] — Respawned `monitor_loop` resets `started_at` to `stop_start` (re-arming health grace period)**
  - **Location:** `crates/localdev-process/src/manager.rs:759, 801, 874`
  - **Impact:** Masks unhealthy probes immediately after a failed stop timeout for the duration of `startup_grace_period_ms`.
- **M1-R10 [Medium] — `apache_restart` stops Apache before checking `httpd.conf` / `-t`**
  - **Location:** `src-tauri/src/lib.rs:1458-1465`
  - **Impact:** Unlike `apache_reload` (which runs `httpd.exe -t` first), `apache_restart` can stop a healthy Apache only to fail starting on a broken/missing config.

### Low Severity

- **M1-R11 [Low] — Minor cleanup items**
  - `src-tauri/src/lib.rs`: unused `let _ = &paths;` in `stack_get_status`; `apache_stop`/`mysql_stop` run `state.db.lock()` directly on Tokio worker and discard clear errors (`if let Ok(db)`).

---

## 3. Deadlock & Concurrency Analysis

- **Lock graph verified:** `stack_op_lock` (tokio Mutex) → `project_lock` (tokio Mutex per project) → brief `state.db.lock()` (`std::sync::Mutex`, never held across `.await`).
- **In `ProcessManager`:** `entries.read()` (brief) → drop → `op_lock.lock()` → `entry.read()/write()` (`unregister` now matches this exact order).
- **Cycles found:** **None.** Zero lock-order inversions and zero `std::sync::Mutex` guards held across `.await` points.
- **Confirmed races (non-deadlocking):** **M1-R2** (stale `monitor_loop` overwriting `Degraded`), **M1-R6** (config/init/restore vs start/stop), **M1-R8** (tiny `CloseRequested` vs start window).

---

## 4. MySQL Safety & Crash Recovery Assessment

- **MySQL no-force-kill invariant:** **Preserved.** `allow_force_kill_on_timeout == false` never calls `TerminateProcess` or `JobObject::terminate`, keeps `child` alive, blocks duplicate `start()` (`InvalidTransition`) and `unregister()` (`StillActive`), and `app_quit_with_mode("stop_all")` refuses to exit while any other managed service remains active.
- **Crash recovery:** PID + creation timestamp + normalized exe path + (for MySQL) `@@datadir` remain intact; `ERROR_ACCESS_DENIED` is correctly treated as alive. **Gap:** **M1-R1** / **M1-R3** (singleton `services["mysql"]` collision in multi-instance setups).

---

## 5. Missing Regression Tests

1. Concurrent `start` / `stop` / `unregister` contention test on `ProcessManager` (`op_lock` stress).
2. Stale `monitor_loop` probe completion right after stop-timeout **not** overwriting `Degraded → Healthy` (**M1-R2**).
3. Simulated failed force-kill returning `Err(Internal)` and keeping state `Degraded` (`HIGH-7` negative path).
4. `GracefulCommand` non-zero exit + redacted stderr logging test.
5. `app_quit_with_mode("stop_all")` refusal when a second MySQL instance is active (**HIGH-21**).
6. `apache_restart` failing on stop without calling `apache_start_inner` (and preflight `-t` check).
7. `HIGH-22` individual `apache_start`/`mysql_start` persisting identity and multi-instance `mysql_stop` preserving the other instance's entry (**M1-R1**).
8. `is_pid_alive` `ERROR_ACCESS_DENIED` behavior (mocked/injected or elevated-PID check — currently only self/`0`/`u32::MAX-1` tested).
9. `stack_op_lock` / `project_lock` contention test.

---

## 6. Security & Data-Safety Confirmation

- **M0 helper protections:** **Untouched** (`localdev-helper`, `localdev-domains`, `localdev-mysql`, `localdev-laravel`, `localdev-core` have zero changes in `021fd43..34a6b27`).
- **Real Windows `hosts`:** Untouched (`880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65`).
- **Data safety:** Zero MySQL `datadir` init/delete, zero project deletion/overwrite, zero unsafe force-kills introduced.

---

## 7. Release-Blocking Issues & Final Recommendation

- **Release blockers before public v1.0:** **M1-R1**, **M1-R2**, **M1-R3**, **M1-R4** (plus previously tracked Phase 6 M2–M7 items).
- **Recommendation:** Before (or as step 0 of) **Phase 6 M2**, land a tiny **M1.1 fix commit** addressing **M1-R1** (guard `services["mysql"]` clear by `runtime_id`), **M1-R2** (`cancel.is_cancelled()` check in `monitor_loop` after `run_health_probe().await`), **M1-R4** (remove stray `#[tauri::command]` on `apache_start_inner`), **M1-R6** (lock remaining Apache/MySQL config/init/restore commands), **M1-R8** (`spawn_blocking` on `project_env_apply_update`), and **M1-R10** (preflight `-t` in `apache_restart`), paired with targeted tests for **M1-R2** and **M1-R1**. After M1.1, proceed directly to **Phase 6 M2** (incl. approved Option B Named Pipe IPC).

---

**STOP:** Independent review complete. Zero source or test files modified. Awaiting your approval before implementing M1.1 or proceeding to Phase 6 M2.
