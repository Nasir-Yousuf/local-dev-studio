# LocalDev Studio — Phase 6 M1.1 Final Independent Code Review

**Date:** 2026-12-29  
**Reviewed Range:** `5bae8fd..0a07158` (branch `main`, HEAD `0a07158`)  
**Commits Reviewed:**
- `3405cbd` — `fix(p6-m1.1): guard stale monitor loop, wait error ownership, and started_at`
- `2aa6eb0` — `fix(p6-m1.1): preserve multi-instance MySQL identity, locks, restart preflight, and async close`
- `0a07158` — `docs: add Phase 6 M1.1 verification report`

**Mode:** **Review Only** — zero application source code or test files modified.  
**Diff Stats:** `6 files changed, 743 insertions(+), 154 deletions(-)` (`crates/localdev-core/src/db.rs`, `crates/localdev-process/src/manager.rs`, `crates/localdev-process/tests/real_process.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/orchestrator.rs`, `PHASE-6-M1.1-VERIFICATION.md`).  
**Verdict:** **PASS WITH 2 HIGH / 2 MEDIUM / 3 LOW FOLLOW-UPS** — Zero Critical defects, zero deadlocks, zero MySQL force-kill regressions, and zero M0 helper/security regressions. The core process-supervision race (**M1-R2**), stray `#[tauri::command]` (**M1-R4**), wait-error ownership (**M1-R7**), `started_at` preservation (**M1-R9**), `apache_restart` preflight (**M1-R10**), and `CloseRequested` locking (**M1-R8**) are genuinely fixed. However, **persistence error propagation to callers** and **transactional / non-swallowing MySQL identity read/write paths** remain incomplete (**M1.1-R1**, **M1.1-R2**), and **`app_quit_with_mode("stop_all")`** has a lock-release TOCTOU gap (**M1.1-R3**).

---

## 1. Review Scope & Git Diff

All source hunks across `5bae8fd..0a07158` were inspected directly and cross-checked against [PHASE-6-M1.1-VERIFICATION.md](file:///d:/local-dev/PHASE-6-M1.1-VERIFICATION.md) and [PHASE-6-M1-INDEPENDENT-REVIEW.md](file:///d:/local-dev/PHASE-6-M1-INDEPENDENT-REVIEW.md). Unmodified crates (`localdev-helper`, `localdev-domains`, `localdev-mysql`, `localdev-apache`, `localdev-laravel`, `localdev-php`, `localdev-composer`, `localdev-runtime`, `localdev-win`) had **zero** changes in this range.

---

## 2. Findings Verified Against Actual Code

| M1-R ID | Claim in `PHASE-6-M1.1-VERIFICATION.md` | Verified in Code? | Assessment |
| :--- | :--- | :---: | :--- |
| **M1-R1** | `mysql_stop` preserves other MySQL instance's recovery identity; `list_mysql_process_identities()` avoids V1 `CHECK` constraint conflict | **Yes — with error-swallowing caveat** | Core logic is sound and schema-safe; see **M1.1-R2** for swallowed `get_service("mysql")` error and non-transactional writes. |
| **M1-R2** | `monitor_gen` + `stop_timeout_degraded` prevent stale `monitor_loop` from overwriting `Degraded -> Healthy` | **Yes** | Confirmed in `manager.rs:536-592`. Checks `cancel.is_cancelled()` before and after `run_health_probe().await`, checks `guard.monitor_gen != generation \|\| cancel.is_cancelled()` under lock, and never flips `Degraded -> Healthy` while `stop_timeout_degraded` is `true`. |
| **M1-R3** | `persist_service_identity` returns `Result<(), String>` and callers log warnings; multi-instance MySQL identity tracked | **Partial — callers still return `Ok`** | `persist_service_identity` itself returns `Err`, **but every caller catches `Err` and only logs `tracing::warn!`** while returning `Ok(summary)` to the UI. Also swallows `get_service` read error and omits transaction/row-count checks (**M1.1-R1**). |
| **M1-R4** | Stray `#[tauri::command]` removed from `apache_start_inner` | **Yes** | Confirmed in `src-tauri/src/lib.rs:1377`. |
| **M1-R5** | `GracefulCommand` reaper uses full `spec.shutdown_timeout_ms` | **Yes** | Confirmed in `manager.rs:747-783`. Keeps `kill_on_drop(false)`. Acceptable tradeoff (see §6). |
| **M1-R6** | Added `stack_op_lock` to 6 mutating Apache/MySQL commands | **Yes — additional gaps remain** | Verified on all 6 listed commands; see **M1.1-R4** for remaining mutating commands (`mysql_set_active_runtime`, `stack_recover_processes`, `project_provision_db_apply`, `project_create`, `project_register`). |
| **M1-R7** | Wait-error arm in `stop_locked` keeps `child`/`job`, stays `Degraded`, respawns monitor | **Yes** | Confirmed via shared `ManagedEntry::prepare_monitor_respawn` (`manager.rs:89-123`, `844-863`). |
| **M1-R8** | `CloseRequested` holds `stack_op_lock`; `project_env_apply_update` uses `spawn_blocking` | **Yes — `app_quit_with_mode` gap** | `CloseRequested` (`lib.rs:3657-3667`) and `project_env_apply_update` (`lib.rs:3410-3440`) verified. **However**, `app_quit_with_mode("stop_all")` drops `stack_op_lock` before checking active services and calling `app.exit(0)` (**M1.1-R3**). |
| **M1-R9** | `started_at` preserved across `monitor_loop` respawns | **Yes** | Confirmed in `manager.rs:51, 111, 472`. |
| **M1-R10** | `apache_restart` runs `preflight_apache_restart` (`httpd.conf` + `-t`) before stopping Apache | **Yes** | Confirmed in `lib.rs:1449-1461`, `1500-1527`. |
| **M1-R11** | Removed unused `paths` in `stack_get_status`; `apache_stop`/`mysql_stop` clear identity via `spawn_blocking` with `tracing::warn!` | **Yes — minor gap** | Verified in `lib.rs:1485-1495`, `1887-1897`, `2611-2633`. Note `execute_stack_stop_all` (`orchestrator.rs:780`) still discards `clear_service_process_identity("apache", true)` errors (`let _ =`). |

---

## 3. Potential Defects Identified (Prioritized)

### High Severity

- **M1.1-R1 [High] — `persist_service_identity` errors never reach command callers; non-transactional writes & swallowed read error**
  - **Locations:**
    - `src-tauri/src/orchestrator.rs:344-415` (`persist_service_identity`)
    - `src-tauri/src/lib.rs:1434-1442` (`apache_start_inner`), `1580-1584` (`apache_reload`), `1837-1841` (`mysql_start`)
    - `src-tauri/src/orchestrator.rs:635-640`, `706-711` (`execute_stack_start_all`)
    - `crates/localdev-core/src/db.rs:1292-1315` (`update_mysql_process_identity`)
  - **Root cause & impact:**
    1. **Warn-only propagation:** All 4 callers catch `Err(e)` from `persist_service_identity` and only emit `tracing::warn!`, returning `Ok(summary)` (or `succeeded: true` in `execute_stack_start_all`) with **no warning field, diagnostic banner, or IPC signal**. The UI and user have no indication that crash-recovery identity was not persisted (e.g., after DB lock/disk-full or `capture_process_identity` failure).
    2. **Swallowed read error:** Line `375` uses `match db.get_service("mysql").ok().flatten()`. If SQLite returns an error on `get_service`, `.ok().flatten()` converts it into `None`, which takes the `None => true` branch and **overwrites another live MySQL instance's legacy `services["mysql"]` row**.
    3. **Non-transactional partial persistence:** `db.update_mysql_process_identity(...)` and `db.upsert_service(...)` run as two separate autocommit statements. If the second fails, `mysql_instances` is updated while `services["mysql"]` remains stale/empty.
    4. **Unchecked row count:** `update_mysql_process_identity` ignores `execute()`'s return count, so a missing `instance_id` silently returns `Ok(())`.
  - **Recommended fix (before release / M2):** Propagate a typed warning (e.g., `persistence_warning: Option<String>` or an explicit event/step in `StackOperationReport`) to the caller rather than silently returning clean `Ok`, return `Err` on `db.get_service("mysql")?` instead of `.ok().flatten()`, wrap both MySQL identity writes in a SQLite transaction, and assert `updated == 1` in `update_mysql_process_identity`.

- **M1.1-R2 [High] — `clear_mysql_service_identity` silently swallows `get_service("mysql")` error, is non-transactional, and `execute_stack_stop_all` still drops Apache clear error**
  - **Locations:**
    - `src-tauri/src/orchestrator.rs:320-335` (`clear_mysql_service_identity`)
    - `src-tauri/src/orchestrator.rs:779-783` (`execute_stack_stop_all`)
    - `crates/localdev-core/src/db.rs:1273-1290` (`clear_service_process_identity`), `1352-1369` (`clear_mysql_process_identity`)
  - **Root cause & impact:** `if let Ok(Some(legacy)) = db.get_service("mysql")` ignores SQLite read errors. If reading `services["mysql"]` fails transiently while stopping the instance that owns it, `mysql_instances[instance_id]` is cleared while `services["mysql"]` remains pointing at the stopped PID, and the function returns `Ok(())`. The two statements are not transactional, and neither clear method checks affected rows. Separately, `execute_stack_stop_all` line `780` still does `let _ = db.clear_service_process_identity("apache", true);`.
  - **Recommended fix:** Use `if let Some(legacy) = db.get_service("mysql").map_err(...)?`, wrap both clears in a single SQLite transaction, and log/surface the Apache clear error in `execute_stack_stop_all`.

### Medium Severity

- **M1.1-R3 [Medium] — `app_quit_with_mode("stop_all")` drops `stack_op_lock` before checking active services and setting `allow_exit`**
  - **Location:** `src-tauri/src/lib.rs:2726-2758` (`app_quit_with_mode`)
  - **Root cause & impact:** `app_quit_with_mode("stop_all")` invokes `stack_stop_all(state.clone())`, which acquires and **releases** `stack_op_lock` before returning. The subsequent `active_managed_services(&state.process_manager).await`, `state.allow_exit.store(true, Ordering::SeqCst)`, and `app.exit(0)` run **outside** `stack_op_lock`. A concurrent `apache_start` or `mysql_start` can slip in between `stack_stop_all` returning and `app.exit(0)`. (By contrast, `CloseRequested` at `lib.rs:3657-3667` correctly holds `stack_op_lock` across the empty check and `allow_exit.store(true)`.)
  - **Recommended fix:** Extract an inner `stack_stop_all_locked(&state)` helper and hold `state.stack_op_lock` continuously from stopping services through `active_managed_services()` and `allow_exit.store(true)`.

- **M1.1-R4 [Medium] — Remaining mutating commands outside `stack_op_lock`**
  - **Locations:**
    - `src-tauri/src/lib.rs:1654` (`mysql_set_active_runtime`) — mutates default MySQL runtime setting without `stack_op_lock`.
    - `src-tauri/src/lib.rs:2643` (`stack_recover_processes`) — runs active MySQL recovery probes and clears stale DB identities without `stack_op_lock` (could race with `stack_start_all` / `apache_start` / `mysql_start`).
    - `src-tauri/src/lib.rs:3478` (`project_provision_db_apply`) — holds `project_lock` only; can race with `mysql_stop`, `mysql_update_config`, or `mysql_restore_backup` on the same MySQL instance.
    - `src-tauri/src/lib.rs:2953` (`project_register`), `3012` (`project_create`) — no `stack_op_lock` (acceptable for filesystem/project creation, though `project_create` writes inside `DataRoot/projects`).
    - `src-tauri/src/lib.rs:3066` (`project_rename`), `3088` (`project_update_runtimes`) — hold `project_lock` then call synchronous `state.db.lock()` directly on a Tokio worker (fast single-row write, low practical impact, inconsistent with `spawn_blocking` style).

### Low Severity

- **M1.1-R5 [Low] — Singleton MySQL ownership fallback uses PID-only `is_pid_alive(old_pid)`**
  - **Location:** `src-tauri/src/orchestrator.rs:384-386` (`persist_service_identity`)
  - **Impact:** Does not compare `last_pid_start_time` / `exe_path` when checking whether the existing singleton PID is alive. If the OS reused a dead MySQL PID for an unrelated process, `is_pid_alive` returns `true` and leaves the legacy singleton untouched. **Fail-safe** (never kills any process; `mysql_instances` still tracks the new instance and `recover_persisted_services` still loads it).

- **M1.1-R6 [Low] — `GracefulCommand` hung-handle tracking not retained on timeout**
  - **Location:** `crates/localdev-process/src/manager.rs:747-783` (`stop_locked`)
  - **Impact:** On timeout after full `shutdown_timeout_ms`, dropping `wait_with_output()` safely leaves `kill_on_drop(false)` (never kills `mysqladmin`), though an unusually hung `mysqladmin` process is not retained in a tracking handle for later logging. **Acceptable** for M1.1.

- **M1.1-R7 [Low] — `recover_persisted_services` silently returns empty list on DB errors**
  - **Location:** `src-tauri/src/orchestrator.rs:433-453` (`recover_persisted_services`)
  - **Impact:** `let Ok(db) = MetadataDb::open(&db_path_buf) else { return Vec::new(); };` and `.unwrap_or_default()` on `list_services()` / `list_mysql_process_identities()` silently mask database errors as "nothing to recover" with no warning log or error outcome.

---

## 4. MySQL Multi-Instance Recovery Analysis

- **Normal happy path verified:**
  1. Starting `mysql-a` writes `mysql_instances["mysql-a"]` and claims empty `services["mysql"]`.
  2. Starting `mysql-b` writes `mysql_instances["mysql-b"]` and leaves `services["mysql"]` pointing to `mysql-a` (as long as `mysql-a`'s PID is alive).
  3. Stopping `mysql-b` via `clear_mysql_service_identity(&db, "mysql-b", true)` clears `mysql_instances["mysql-b"]` only; `mysql_instances["mysql-a"]` and `services["mysql"]` stay intact.
  4. `recover_persisted_services()` reads `services` plus `db.list_mysql_process_identities()` filtered by `m.runtime_id != covered_mysql_id` (where `covered_mysql_id` requires `s.name == "mysql" && s.last_pid.is_some()`), so both live instances are recovered without duplicate probing.
  5. Synthetic `"mysql:<id>"` rows are skipped during `db.clear_service_process_identity` (`!svc_name.starts_with("mysql:")`), preventing unintended SQL updates against `services`.
  6. V1 `CHECK (name IN ('apache', 'mysql'))` compatibility is preserved with zero schema migration required.
- **Residual edge case:** See **M1.1-R1** / **M1.1-R2** (swallowed `get_service("mysql")` errors + non-transactional pair of writes/clears) and **M1.1-R7** (swallowed DB open/list errors in `recover_persisted_services`).

---

## 5. Persistence Failure Analysis

- `capture_process_identity(pid)` failure now returns `Err` from `persist_service_identity` instead of storing `creation_time_100ns = None` (genuine improvement over M1).
- However, **none** of the 4 runtime callers (`apache_start_inner`, `apache_reload`, `mysql_start`, `execute_stack_start_all`) propagate that failure to IPC callers; all return `Ok` with only a `tracing::warn!`. Per review criteria, logging alone does not guarantee the UI/user knows crash recovery is degraded for the running process.

---

## 6. Process Supervision & Race Analysis

- **Stale `monitor_loop` (M1-R2):** Properly closed. `monitor_gen` increments on every `start_locked` and `prepare_monitor_respawn`; `monitor_loop` checks cancellation before and after `run_health_probe().await`, checks both `guard.monitor_gen != generation` and `cancel.is_cancelled()` under the write lock, and never flips `Degraded -> Healthy` while `stop_timeout_degraded == true`.
- **Child & Job Object ownership:** Preserved across all 4 non-exit `stop_locked` arms (`None` cancel, `Ok(Err)` wait error, `Err` non-force-kill timeout, force-kill failure/timeout).
- **No-force-kill invariant for MySQL:** Intact. `allow_force_kill_on_timeout == false` never terminates the process or Job Object.
- **`started_at` preservation (M1-R9):** Intact; `HealthEvaluator`'s startup grace period is never re-armed on monitor respawn.
- **`GracefulCommand` (M1-R5):** Timeout matches full `shutdown_timeout_ms` with redacted stderr logging; acceptable.

---

## 7. Locking & Deadlock Analysis

- **Lock order observed:** `stack_op_lock` (tokio Mutex) → `project_lock` (per-project tokio Mutex) → brief `state.db.lock()` (`std::sync::Mutex`, never held across `.await`). `hosts_op_lock` is independent.
- **Cycles / inversions found:** **None.** Zero `std::sync::Mutex` guards are held across `.await` points.
- **Missing lock coverage:** **M1.1-R3** (`app_quit_with_mode("stop_all")`) and **M1.1-R4** (`mysql_set_active_runtime`, `stack_recover_processes`, `project_provision_db_apply`).

---

## 8. Shutdown Analysis

- `CloseRequested` (`src-tauri/src/lib.rs:3657-3667`): **Correct.** Calls `api.prevent_close()`, spawns async task, acquires `stack_op_lock`, checks `active_managed_services()`, sets `allow_exit = true` while holding the lock, **drops `_op_guard`**, then calls `win.close()` or `win.emit(...)`. No UI-thread `block_on`, no lock held across window calls.
- `app_quit_with_mode("stop_all")` (`lib.rs:2726-2758`): **Gap — M1.1-R3** (releases `stack_op_lock` between `stack_stop_all` and `active_managed_services` / `allow_exit` / `app.exit(0)`).
- `project_env_apply_update` (`lib.rs:3410-3440`): **Correct.** File I/O moved onto `spawn_blocking`.

---

## 9. Test Coverage Assessment

| Scenario | Covered? | Actual Test & Gap Notes |
| :--- | :---: | :--- |
| Multi-instance MySQL persist & clear | **Partial** | `multi_instance_mysql_identity_persist_and_clear_preserves_other_instance` (`lib.rs:3828`) verifies clearing `mysql-b` preserves `mysql-a` & singleton, **but** uses the same `self_pid` for both, manually overwrites `services["mysql"]` after both persists, does **not** call `recover_persisted_services()`, and does **not** test `get_service` / DB write errors. |
| Stale health probe after stop timeout | **Partial** | `passing_health_probe_cannot_overwrite_stop_timeout_degraded_state` (`real_process.rs:488`) proves post-timeout probes cannot flip `Degraded -> Healthy`, **but** does not deterministically pause an *in-flight* pre-stop probe to complete after `prepare_monitor_respawn`. |
| Persistence failure propagation | **Partial** | Tests `persist_service_identity` returning `Err` on invalid PID, **but** does not test caller-level propagation (`apache_start`, `mysql_start`, `execute_stack_start_all`). |
| Apache preflight before stop | **Partial** | `preflight_apache_restart_rejects_missing_conf_before_stop` (`lib.rs:3944`) covers missing `httpd.conf` only — not invalid `-t` syntax while a real Apache stays alive. |
| Concurrent service start/stop/unregister | **Not covered** | No `op_lock` / `stack_op_lock` contention test. |
| Application shutdown concurrency (`CloseRequested` / `app_quit_with_mode`) | **Not covered** | No automated test (also manual desktop check pending). |
| `ERROR_ACCESS_DENIED` PID check | **Not covered** | No mocked/injected test for Win32 error `5`. |
| PID reuse | **Not covered** | Creation-time check exists and is verified for self, no dedicated reuse simulation. |
| Failed force-kill returning `Err(Internal)` | **Not covered** | Code path verified statically (`manager.rs:936-955`). |
| Existing M0 helper protections | **Untouched** | Zero changes in `localdev-helper` / `localdev-domains` in `5bae8fd..0a07158`; existing `helper_cli` & `domains_*` tests unchanged. |

---

## 10. Security & Data Safety Verification

- **M0 helper protections:** **Unchanged** (zero files touched in `localdev-helper`, `localdev-domains`). No arbitrary file deletion, response-file overwrite, reparse-point, or hardlink regression.
- **No MySQL force-kill:** Confirmed (`allow_force_kill_on_timeout == false` preserved; `GracefulCommand` uses `kill_on_drop(false)`).
- **No PID-only kill/recovery:** Confirmed for termination and recovery (`verify_persisted_identity` checks creation time, exe path, and MySQL `@@datadir`); only the fail-safe singleton-overwrite guard uses `is_pid_alive` (**M1.1-R5**).
- **No MySQL `datadir` deletion/reinit or user project deletion/overwrite:** Confirmed.
- **Real Windows `hosts` file:** Verified read-only — `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (unchanged).

---

## 11. Release-Blocking Issues & Final Recommendation

- **Release-blocking before v1.0 (not blocking M2 kickoff if folded into M2 / M1.2):** **M1.1-R1** (caller-visible persistence warnings + transactional writes + stop swallowing `get_service` error), **M1.1-R2** (transactional clear + stop swallowing `get_service` error + `execute_stack_stop_all` Apache clear error), and **M1.1-R3** (`app_quit_with_mode("stop_all")` holding `stack_op_lock`).
- **Recommendation:** **Approve moving forward** with either:
  1. A very small **M1.2 polish commit** (~60 lines) fixing **M1.1-R1**, **M1.1-R2**, **M1.1-R3**, **M1.1-R4** (`stack_recover_processes` / `mysql_set_active_runtime`), and **M1.1-R7**, **or**
  2. Carrying **M1.1-R1–R4** explicitly as the top hardening ticket alongside **Phase 6 M2** (which includes the approved **Option B** authenticated local Named Pipe IPC per [PHASE-6-M0-HELPER-IPC-ADR.md](file:///d:/local-dev/PHASE-6-M0-HELPER-IPC-ADR.md)).

---

**STOP:** Independent review complete. Zero application source or test files modified. Awaiting your explicit approval before implementing any fixes or proceeding to Phase 6 M2.
