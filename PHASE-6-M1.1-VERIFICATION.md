# LocalDev Studio — Phase 6 M1.1 Verification Report

**Date:** 2026-12-29  
**Branch:** `main`  
**Base Commit:** `5bae8fd` (`PHASE-6-M1-INDEPENDENT-REVIEW.md`)  
**Code Commits:**
- `3405cbd` — `fix(p6-m1.1): guard stale monitor loop, wait error ownership, and started_at`
- `2aa6eb0` — `fix(p6-m1.1): preserve multi-instance MySQL identity, locks, restart preflight, and async close`

**Scope:** **Phase 6 M1.1 only** (targeted security and reliability remediation for all findings from [PHASE-6-M1-INDEPENDENT-REVIEW.md](file:///d:/local-dev/PHASE-6-M1-INDEPENDENT-REVIEW.md)). Phase 6 M2, Phase 7, Named Pipe IPC (`PHASE-6-M0-HELPER-IPC-ADR.md`), and the gated Phase 4 real Windows `hosts`/UAC smoke test (`OQ-4.4`) were **not** started or executed.

---

## 1. Findings Investigated & Dispositions

All **4 High**, **6 Medium**, and **1 Low** findings from the independent review were audited against actual source code and addressed in M1.1 (no silent deferrals):

| ID | Severity | Status | Root Cause | Fix Summary & Files |
| :--- | :---: | :---: | :--- | :--- |
| **M1-R1** | High | **Fixed** (`2aa6eb0`) | `mysql_stop` unconditionally cleared the single `services["mysql"]` row, erasing another running MySQL instance's crash-recovery entry. | Added `clear_mysql_service_identity()` in `src-tauri/src/orchestrator.rs`: always clears `mysql_instances[instance_id]`, and clears legacy singleton `services["mysql"]` **only** when `runtime_id == Some(instance_id)`. Added `db.list_mysql_process_identities()` in `crates/localdev-core/src/db.rs` so `recover_persisted_services()` recovers all active MySQL instances without altering V1's `CHECK (name IN ('apache', 'mysql'))` constraint or requiring a migration. |
| **M1-R2** | High | **Fixed** (`3405cbd`) | A cancelled `monitor_loop` awaiting `run_health_probe()` could continue after `stop_locked` respawned a new monitor and flip stop-timed-out `Degraded` back to `Healthy`. | Added `monitor_gen: u64` and `stop_timeout_degraded: bool` on `ManagedEntry` in `crates/localdev-process/src/manager.rs`. `monitor_loop` takes `generation`, checks `cancel.is_cancelled()` before/after probing, verifies `guard.monitor_gen == generation && !cancel.is_cancelled()` under lock, and never flips `Degraded -> Healthy` while `stop_timeout_degraded` is true. |
| **M1-R3** | High | **Fixed** (`2aa6eb0`) | `persist_service_identity` silently dropped `capture_process_identity` and DB write errors, and starting a second MySQL instance overwrote the single `services["mysql"]` row. | Changed `persist_service_identity` to return `Result<(), String>` with `tracing::warn!` on capture/DB failures; callers (`apache_start_inner`, `apache_reload`, `mysql_start`, `execute_stack_start_all`) log failures explicitly. For MySQL, canonical per-instance identity is always persisted in `mysql_instances`, and legacy `services["mysql"]` is updated only when unoccupied, already owned by `runtime_id`, or its recorded PID is dead (`!is_pid_alive`). Removed unused `mysql_service_key` helper. `recover_persisted_services` avoids masking a live `mysql_instances` PID with a cleared `services["mysql"]` row (`s.last_pid.is_some()`), and only calls `clear_service_process_identity` for non-synthetic (`!svc_name.starts_with("mysql:")`) rows. |
| **M1-R4** | High | **Fixed** (`2aa6eb0`) | Stray `#[tauri::command]` remained on internal helper `apache_start_inner`. | Removed `#[tauri::command]` from `apache_start_inner` in `src-tauri/src/lib.rs` (public IPC contract `apache_start` unchanged). |
| **M1-R5** | Medium | **Fixed (partial caveat noted)** (`3405cbd`) | `GracefulCommand` reaper hardcoded a `15 s` timeout, shorter than MySQL's `60 s` shutdown timeout. | Scaled reaper timeout to `Duration::from_millis(spec.shutdown_timeout_ms)` in `crates/localdev-process/src/manager.rs`. Note: dropping the wait future on timeout preserves `kill_on_drop(false)` so `mysqladmin` is never force-killed; hung-handle tracking remains a documented minor limitation (see §5). |
| **M1-R6** | Medium | **Fixed** (`2aa6eb0`) | Mutating Apache/MySQL config, init, and restore commands omitted `stack_op_lock`. | Added `let _op_guard = state.stack_op_lock.lock().await;` to `apache_set_active_version`, `apache_update_config`, `mysql_create_instance`, `mysql_initialize_instance`, `mysql_update_config`, and `mysql_restore_backup` in `src-tauri/src/lib.rs`, preserving `stack_op_lock -> project_lock -> brief db.lock()`. |
| **M1-R7** | Medium | **Fixed** (`3405cbd`) | Wait-error arm in `stop_locked` dropped `child` and transitioned to `Failed` (`is_active() == false`) even if the OS process remained alive. | Extracted `ManagedEntry::prepare_monitor_respawn(...)` and reused it across all 4 non-exit `stop_locked` arms (cancel, wait error, non-force-kill timeout, force-kill failure/timeout) so `child` and `job` remain owned, state stays `Degraded`, and a fresh-generation monitor resumes. |
| **M1-R8** | Medium | **Fixed** (`2aa6eb0`) | `CloseRequested` released any guard before checking active services and closing; `project_env_apply_update` performed blocking file I/O directly on a Tokio worker. | `WindowEvent::CloseRequested` async task now holds `st.stack_op_lock.lock().await` across `active_managed_services()` check and `allow_exit.store(true)` (dropping guard before `win.close()` / `win.emit()`). Moved `project_env_apply_update` body onto `tokio::task::spawn_blocking`. |
| **M1-R9** | Medium | **Fixed** (`3405cbd`) | Respawned `monitor_loop` reset `started_at` to `stop_start`, re-arming `startup_grace_ms` after a failed stop. | Stored `started_at: Option<Instant>` on `ManagedEntry` and passed the original `started_at` via `prepare_monitor_respawn(...)` so the health grace window is never reset. |
| **M1-R10** | Medium | **Fixed** (`2aa6eb0`) | `apache_restart` stopped Apache before checking `httpd.conf` existence or running `httpd.exe -t`. | Added `preflight_apache_restart(httpd_exe, conf_path)` invoked via `spawn_blocking` in `apache_restart` **before** stopping a healthy Apache instance. |
| **M1-R11** | Low | **Fixed** (`2aa6eb0`) | Unused `let _ = &paths;` in `stack_get_status`; `apache_stop` / `mysql_stop` locked `state.db` on Tokio workers and silently discarded clear errors. | Removed unused `paths` binding in `stack_get_status`; moved `apache_stop` and `mysql_stop` identity clearing onto `tokio::task::spawn_blocking` with `tracing::warn!` on errors. |

---

## 2. Files Modified

- [crates/localdev-core/src/db.rs](file:///d:/local-dev/crates/localdev-core/src/db.rs) — Added `list_mysql_process_identities()` reading `mysql_instances WHERE last_pid IS NOT NULL`.
- [crates/localdev-process/src/manager.rs](file:///d:/local-dev/crates/localdev-process/src/manager.rs) — Added `stop_timeout_degraded`, `started_at`, `monitor_gen`, `prepare_monitor_respawn(...)`, stale-probe cancellation/generation guards in `monitor_loop`, wait-error ownership preservation, and full `shutdown_timeout_ms` reaper window.
- [crates/localdev-process/tests/real_process.rs](file:///d:/local-dev/crates/localdev-process/tests/real_process.rs) — Added `passing_health_probe_cannot_overwrite_stop_timeout_degraded_state`.
- [src-tauri/src/orchestrator.rs](file:///d:/local-dev/src-tauri/src/orchestrator.rs) — Multi-instance MySQL identity persistence/clearing, explicit `Result` propagation from `persist_service_identity`, `recover_persisted_services` integration with `list_mysql_process_identities()`, removed dead `mysql_service_key` helper.
- [src-tauri/src/lib.rs](file:///d:/local-dev/src-tauri/src/lib.rs) — Removed stray `#[tauri::command]`, added `stack_op_lock` to 6 mutating handlers, added `preflight_apache_restart`, moved identity clear & `project_env_apply_update` to `spawn_blocking`, locked `CloseRequested` check, surfaced persistence/clear warnings, cleaned up `stack_get_status`, and added 2 unit tests in `m1_stack_tests`.

---

## 3. Regression Tests Added

1. `localdev-process/tests/real_process.rs`: `passing_health_probe_cannot_overwrite_stop_timeout_degraded_state` — verifies a passing TCP health probe cannot overwrite a stop-timed-out `Degraded` state back to `Healthy`.
2. `src-tauri/src/lib.rs` (`m1_stack_tests`): `multi_instance_mysql_identity_persist_and_clear_preserves_other_instance` — verifies starting `mysql-a` and `mysql-b` tracks both cleanly (with no V1 `CHECK` constraint failure), stopping `mysql-b` preserves `mysql-a` and the legacy singleton `services["mysql"]` row, and `persist_service_identity` returns `Err` for an uncapturable PID.
3. `src-tauri/src/lib.rs` (`m1_stack_tests`): `preflight_apache_restart_rejects_missing_conf_before_stop` — verifies missing `httpd.conf` returns `ErrorCode::NotFound` before Apache stop is invoked.

*(Note: during initial testing, `multi_instance_mysql_identity_persist_and_clear_preserves_other_instance` caught a real V1 schema constraint defect — `CHECK (name IN ('apache', 'mysql'))` forbade `"mysql:<id>"` rows in `services`. This was corrected via `mysql_instances` + `list_mysql_process_identities()` without requiring any schema migration.)*

---

## 4. Full Verification Results

All checks executed on Windows after final edits (`task-970`, exit code `0`):

| Check | Result | Notes |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | 0 diffs |
| `cargo clippy --workspace --all-targets -- -D warnings` | **PASS** | 0 warnings (26.78s) |
| `cargo test --workspace` | **PASS** | **177 passed, 0 failed, 1 ignored** (`gated_real_windows_hosts_uac_smoke_test`, OQ-4.4) |
| `cargo build --release -p localdev-helper -p localdev-studio` | **PASS** | `localdev-helper.exe`: `2,119,168` bytes; `localdev-studio.exe`: `24,504,320` bytes (3m 11s) |
| `npm run typecheck` | **PASS** | `tsc --noEmit` exit 0 |
| `npm test -- --run` | **PASS** | **18 passed (2 files)** (`Projects.test.tsx`: 6, `App.test.tsx`: 12) |
| `npm run build` | **PASS** | `dist/index.html` 0.49 kB, `index-DQOrRXxQ.css` 29.13 kB, `index-EHEsPEUy.js` 424.43 kB |
| Real Windows `hosts` integrity check | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (unchanged) |

---

## 5. Remaining Limitations & Deferred Items

- **`GracefulCommand` hung-handle tracking (minor):** On timeout, dropping `wait_with_output()` does not kill `mysqladmin` (`kill_on_drop(false)`), which is safe, though an unusually hung `mysqladmin` process is not retained in a dedicated handle list for later logging.
- **Not independently exercised in automated tests:**
  - Interactive Win32 desktop verification of `WindowEvent::CloseRequested` async guard behavior under real window close clicks.
  - Direct mocked `ERROR_ACCESS_DENIED` (`5`) unit test for `is_pid_alive` (existing tests verify self/`0`/`u32::MAX-1`).
  - Remaining Phase 6 M1 review test ideas (concurrent `ProcessManager` `op_lock` stress, simulated failed force-kill returning `Err(Internal)`, `GracefulCommand` stderr redaction).
- **Explicitly deferred beyond M1.1:**
  - **Phase 6 M2** (including the approved **Option B** authenticated local Named Pipe IPC per [PHASE-6-M0-HELPER-IPC-ADR.md](file:///d:/local-dev/PHASE-6-M0-HELPER-IPC-ADR.md)).
  - **Phase 7** packaging and release engineering.
  - **OQ-4.4** gated real Windows `hosts`/UAC smoke test.

---

## 6. Safety Boundaries Confirmed

- Real Windows `hosts` file untouched (verified by size & SHA-256).
- Zero UAC prompts triggered; M0 helper security boundaries untouched.
- Zero changes to Windows `PATH`, certificate store, Laragon, or XAMPP.
- Zero MySQL force-kills, zero `datadir` deletions/reinitializations, zero user project deletions/overwrites.
- Zero Git history rewrites; all prior commits preserved on `main`.
