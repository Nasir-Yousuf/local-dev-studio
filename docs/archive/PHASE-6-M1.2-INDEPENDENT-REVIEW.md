# LocalDev Studio — Phase 6 M1.2 Final Independent Code Review

**Date:** 2026-12-29  
**Reviewed Range:** `f3a1917..7d197d1` (branch `main`, HEAD `7d197d1`)  
**Commits Reviewed:**
- `52f39fd` — `fix(p6-m1.2): make MySQL identity persist/clear transactional with row-count checks`
- `76f59bc` — `fix(p6-m1.2): propagate identity/recovery errors, hold quit lock, and complete lock coverage`
- `7d197d1` — `docs: add Phase 6 M1.2 verification report`

**Mode:** **Review Only** — zero application source code or test files modified.  
**Diff Stats:** `5 files changed, 1080 insertions(+), 246 deletions(-)` (`crates/localdev-core/src/db.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/orchestrator.rs`, `src-tauri/tests/cross_service.rs`, `PHASE-6-M1.2-VERIFICATION.md`).  
**Finding Counts:** **0 Critical · 0 High · 1 Medium · 4 Low**  
**Verdict:** **APPROVED TO PROCEED TO PHASE 6 M2.** Every High finding from [PHASE-6-M1.1-INDEPENDENT-REVIEW.md](file:///d:/local-dev/PHASE-6-M1.1-INDEPENDENT-REVIEW.md) (**M1.1-R1**, **M1.1-R2**) plus **M1.1-R3**, **M1.1-R4**, **M1.1-R5**, and **M1.1-R7** are genuinely resolved in code and backed by real SQLite/async tests. Only minor non-blocking follow-ups remain (tracked below for M2 or pre-release polish).

---

## 1. Review Scope & Git Diff

All hunks across `f3a1917..7d197d1` were audited directly against actual code, callers, and tests. Unmodified crates (`localdev-helper`, `localdev-domains`, `localdev-mysql`, `localdev-apache`, `localdev-laravel`, `localdev-php`, `localdev-composer`, `localdev-runtime`, `localdev-win`, `localdev-process`) had **zero** changes in this range.

---

## 2. Findings Verified as Fixed

| M1.1 ID | Verified Fixed? | Source Evidence |
| :--- | :---: | :--- |
| **M1.1-R1** (High) | **Yes** | `persist_mysql_process_identity_tx` (`db.rs:1330-1444`) executes `SELECT services`, `UPDATE mysql_instances` (checking `updated == 0 -> CoreError::NotFound`), and conditional `INSERT ... ON CONFLICT DO UPDATE services` inside one SQLite transaction. All 4 callers (`apache_start_inner` `lib.rs:1427-1455`, `apache_reload` `lib.rs:1597-1625`, `mysql_start` `lib.rs:1863-1900`, `execute_stack_start_all` `orchestrator.rs:640-666`, `710-738`) propagate errors explicitly with messages noting the OS process remains running. |
| **M1.1-R2** (High) | **Yes** | `clear_mysql_process_identity_tx` (`db.rs:1490-1540`) runs `SELECT runtime_id`, `UPDATE mysql_instances` (`updated == 0 -> CoreError::NotFound`), and conditional `UPDATE services` in one transaction with zero error swallowing. `apache_stop` (`lib.rs:1503-1520`), `mysql_stop` (`lib.rs:1952-1975`), and `execute_stack_stop_all` (`orchestrator.rs:801-815`, `859-872`) all propagate cleanup errors accurately. |
| **M1.1-R3** (Medium) | **Yes — minor post-drop caveat (`M1.2-R1`)** | `execute_quit_stop_all_with_guard` (`lib.rs:2812-2848`) holds `stack_op_lock` continuously across `stack_stop_all_locked`, `active_managed_services()`, and `allow_exit.store(true)`, dropping `_guard` before `app.exit(0)`. |
| **M1.1-R4** (Medium) | **Yes** | `stack_op_lock` verified on `mysql_set_active_runtime` (`lib.rs:1698`), `stack_recover_processes` (`lib.rs:2723`), and `project_provision_db_apply` (`lib.rs:3616`, before `project_lock`). `project_rename` and `project_update_runtimes` execute SQLite updates via `spawn_blocking`. |
| **M1.1-R5** (Low) | **Yes** | `should_update_mysql_singleton` (`orchestrator.rs:322-345`) uses full `verify_persisted_identity(&rec)`. Confirmed against `recovery.rs:105-145`: `capture_process_identity` failure (`ERROR_ACCESS_DENIED`) returns `OrphanedUnknown`, keeping the guard strictly fail-safe (`false`). |
| **M1.1-R6** (Low) | **Accepted & Documented** | `GracefulCommand` (`manager.rs:747-783`) untouched; `kill_on_drop(false)` and full `shutdown_timeout_ms` budget preserved. |
| **M1.1-R7** (Low) | **Yes** | `recover_persisted_services` (`orchestrator.rs:428-553`) returns `Result<Vec<RecoveryOutcome>, String>`. Empty DB returns `Ok(vec![])`; open/query/join errors return `Err`; stale-cleanup failures append a warning note to `outcome.detail`. |

---

## 3. Remaining Defects & Limitations

### Medium Severity

- **M1.2-R1 [Medium] — Queued service-start IPC does not check `allow_exit` after `stack_op_lock` is released prior to `app.exit(0)` / `win.close()`**
  - **File / Functions:** `src-tauri/src/lib.rs:2845-2868` (`execute_quit_stop_all_with_guard`, `app_quit_with_mode`), `3793-3798` (`CloseRequested`), and service-start handlers (`process_start` `470`, `apache_start` `1476`, `apache_restart` `1524`, `mysql_start` `1816`, `stack_start_all` `2739`).
  - **Defect:** After `allow_exit.store(true, Ordering::SeqCst)` executes under `stack_op_lock`, the lock is dropped so `app.exit(0)` / `win.close()` can run cleanly. If a service-start IPC call was already queued waiting on `stack_op_lock`, it can acquire the lock in the narrow window before process teardown and spawn a new process.
  - **Consequence:** Rare race could launch a managed service right as the app is exiting.
  - **Remediation:** Add `if state.allow_exit.load(Ordering::SeqCst) { return Err(ApiError::new(ErrorCode::Cancelled, "Application is shutting down.")); }` immediately after acquiring `stack_op_lock` in `process_start`, `process_restart`, `apache_start`, `apache_restart`, `mysql_start`, and `stack_start_all`.
  - **Blocks M2?** **No** (trivial ~10-line hardening for M2 / pre-release).

### Low Severity

- **M1.2-R2 [Low] — `execute_stack_start_all` reports `partial_failure: false` when MySQL starts cleanly but identity persistence fails**
  - **File / Functions:** `src-tauri/src/orchestrator.rs:85-98` (`run_ordered_start`), `640-666` (`execute_stack_start_all`).
  - **Defect:** Returning `Err` from the `mysql_start` closure causes `run_ordered_start` to abort before Apache (good) and return `succeeded: false, partial_failure: false`. Because the OS `mysqld.exe` **is** running, `partial_failure: false` slightly understates the partial state (even though `message` accurately states MySQL started and remains running).
  - **Remediation:** Optional minor polish: detect post-spawn persistence error in `run_ordered_start` or include a typed `partial_failure` indicator.
  - **Blocks M2?** **No.**

- **M1.2-R3 [Low] — Orphaned legacy `services["mysql"]` referencing a deleted `mysql_instances` row cannot auto-clear during `StalePid` recovery**
  - **File / Functions:** `crates/localdev-core/src/db.rs:1510-1522` (`clear_mysql_process_identity_tx`), `src-tauri/src/orchestrator.rs:475-499` (`recover_persisted_services`).
  - **Defect / Scenario:** If a row in `mysql_instances` was removed while legacy `services["mysql"]` still referenced it with a dead PID, `clear_mysql_process_identity_tx` sees `updated == 0`, returns `CoreError::NotFound`, and rolls back clearing `services["mysql"]`.
  - **Consequence:** Safe and honest (`recover_persisted_services` appends a warning to `outcome.detail`), though that dead legacy row won't auto-clear until replaced by `should_update_mysql_singleton` on the next MySQL start.
  - **Remediation:** Only if needed in future DB maintenance, add an explicit legacy-orphan clear path when the instance row is confirmed absent.
  - **Blocks M2?** **No.**

- **M1.2-R4 [Low] — Live MySQL SQL/backup commands omit `stack_op_lock`**
  - **File / Functions:** `src-tauri/src/lib.rs:1976-2262` (`mysql_create_database`, `mysql_drop_database`, `mysql_create_user`, `mysql_grant_database`, `mysql_update_user_password`, `mysql_delete_user`, `mysql_create_backup`).
  - **Defect / Consequence:** These commands operate over a live MySQL connection (do not modify local config files or PID identity), so omitting `stack_op_lock` does not corrupt metadata, though they could fail mid-flight if run concurrently with `mysql_stop` or `mysql_restore_backup`.
  - **Remediation:** Keep unserialized for ordinary SQL UX, or serialize only `mysql_create_backup` if backup/stop races become relevant in production testing.
  - **Blocks M2?** **No.**

- **M1.2-R5 [Low] — `GracefulCommand` hung-handle tracking not retained after timeout**
  - **File / Function:** `crates/localdev-process/src/manager.rs:747-783` (`stop_locked`).
  - **Assessment:** **Acceptable.** `kill_on_drop(false)` and full `shutdown_timeout_ms` budget strictly preserve the MySQL no-force-kill invariant. Retaining a hung `mysqladmin` handle offers no safety improvement without risking unsafe termination.
  - **Blocks M2?** **No.**

---

## 4. MySQL Transaction & Identity Analysis

- Both `persist_mysql_process_identity_tx` and `clear_mysql_process_identity_tx` execute all reads and writes inside `self.conn.transaction()?` and commit only after every check succeeds.
- Missing `mysql_instances` rows return `CoreError::NotFound`, automatically rolling back the transaction.
- Read errors on `services["mysql"]` propagate via `?` (never converted to `None`).
- Synthetic `"mysql:<id>"` names are skipped before calling `clear_service_process_identity` (`!svc_name.starts_with("mysql:")`).
- V1 `CHECK (name IN ('apache', 'mysql'))` compatibility is preserved with zero schema migration.
- `should_update_mysql_singleton` uses full identity verification (`PID + creation_time_100ns + normalized exe path + runtime_id`) and treats `OrphanedUnknown` (including `ERROR_ACCESS_DENIED`) as fail-safe (`false`).

---

## 5. Persistence Error Propagation Analysis

- All 4 persistence callers (`apache_start_inner`, `apache_reload`, `mysql_start`, `execute_stack_start_all`) propagate `MetadataDb::open`, `persist_service_identity`, and `spawn_blocking` `JoinError` directly to the caller/report.
- Zero callers return clean `Ok` / `succeeded: true` when required persistence fails.
- Error messages explicitly clarify that the OS process remains running (never claiming it stopped) and contain zero secrets.

---

## 6. Shutdown Synchronization Analysis

- Both `app_quit_with_mode("stop_all")` and `CloseRequested` acquire `stack_op_lock`, check `active_managed_services()`, set `allow_exit = true` only when safe, and drop `_guard` **before** `app.exit(0)` / `win.close()` / `win.emit(...)`.
- Zero `std::sync::Mutex` guards are held across `.await`.
- Only residual race is `M1.2-R1` (queued start waking between guard drop and process teardown).

---

## 7. Lock Coverage & Deadlock Analysis

- Strict global order verified: `stack_op_lock` → `project_lock` → brief `state.db.lock()` (`hosts_op_lock` independent).
- Zero lock-order inversions and zero deadlock cycles found.
- `project_provision_db_apply` properly acquires `stack_op_lock` **before** `project_lock`.
- `project_rename` and `project_update_runtimes` properly use `spawn_blocking` (no blocking DB writes on Tokio workers).
- `project_register` / `project_create` intentionally stay outside `stack_op_lock` (do not touch service processes or configs).

---

## 8. Recovery Safety Analysis

- `recover_persisted_services` cleanly separates empty DB (`Ok(vec![])`) from DB open, SQL query, and task join failures (`Err`).
- Never attaches to a PID alone, never terminates unverified processes, and appends stale-cleanup warnings directly into `outcome.detail`.

---

## 9. Process Ownership & MySQL Shutdown Guarantees

- `localdev-process` and `localdev-mysql` were untouched in M1.2.
- All M1/M1.1 guarantees remain intact: `stop_timeout_degraded`, `monitor_gen`, `started_at` preservation, child/Job Object ownership across all non-exit `stop_locked` arms, and `allow_force_kill_on_timeout == false` for MySQL.

---

## 10. M0 Security Regression Assessment

- **Zero changes** in `localdev-helper` and `localdev-domains`.
- Real Windows `hosts` file verified read-only: **`880` bytes**, SHA-256 **`73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65`** (unchanged).
- No arbitrary file deletion, response-file overwrite, reparse/hardlink regression, MySQL `datadir` deletion/reinit, or user project overwrite introduced.

---

## 11. Test Coverage Assessment

| Area | Layer | Quality & Gap Notes |
| :--- | :--- | :--- |
| MySQL tx rollback (`INSERT`/`UPDATE` trigger), `NotFound`, dropped `services` read error | Real SQLite unit test (`db.rs:2245`) | **Strong.** Exercises genuine SQLite transaction rollback, row-count errors, and read errors. |
| Multi-instance MySQL persist & clear preserving other instance | Unit test (`lib.rs`) | **Good.** Covers hijacking prevention & `NotFound`; minor gap: uses same `self_pid` for both instances and does not call `recover_persisted_services()` on the multi-instance DB. |
| PID reuse & `OrphanedUnknown` singleton guard | Unit test (`lib.rs`) | **Strong.** Uses real `capture_process_identity` and tests `None`, same owner, live owner, creation-time mismatch, missing timestamp, and stale PID. |
| Recovery empty vs open error vs corrupt DB | Async integration test (`lib.rs`) | **Good.** Covers empty, dir-as-DB, and corrupt bytes; minor gap: does not test partial-schema dropped table in `recover_persisted_services` (already covered at DB layer). |
| Apache identity-clearing failure during `execute_stack_stop_all` | Async integration test (`lib.rs`) | **Good.** Proves `succeeded: false, partial_failure: true` with explicit detail. |
| Quit lock blocking concurrent starter & failed stop refusal | Extracted helper test (`lib.rs:4188`) | **Partial.** Proves lock serialization & failed stop refusal, **but** part 1 injects `succeeded: false` instead of starting an active secondary process in `ProcessManager` to hit the `still_active` branch (`lib.rs:2831`). |
| Command-level persistence failure (`apache_start`, `mysql_start`, `execute_stack_start_all`) | Not tested at IPC layer | Only helper-level error paths tested; acceptable given existing Tauri harness scope. |
| Real Windows cross-service stack + recovery | Real binary integration (`cross_service.rs`) | **Strong.** Passes with real `mysqld.exe` + `httpd.exe` + `recover_persisted_services().expect(...)`. |
| Uncovered pre-existing items | Noted | Desktop `CloseRequested` click test, mocked `ERROR_ACCESS_DENIED` PID test, live invalid-`-t` `apache_restart`, paused pre-stop probe race. |

---

## 12. Release-Blocking Findings

- **Blocking Phase 6 M2?** **None.**
- **Recommended pre-v1.0 polish:** **M1.2-R1** (`allow_exit` check under `stack_op_lock` at service-start entry points) and **M1.2-R2** (`partial_failure: true` when MySQL starts but persistence fails).

---

## 13. Final Recommendation

**Approve closing Phase 6 M1 / M1.1 / M1.2 and proceeding to Phase 6 M2** (including the approved **Option B** authenticated local Named Pipe IPC per [PHASE-6-M0-HELPER-IPC-ADR.md](file:///d:/local-dev/PHASE-6-M0-HELPER-IPC-ADR.md)), carrying **M1.2-R1** as a tiny ~10-line hardening task in M2 or before release.

---

**STOP:** Independent review complete. Zero application source or test files modified. Awaiting your explicit approval before proceeding to Phase 6 M2.
