# LocalDev Studio — Phase 6 M1 Verification Report
## Process Supervision, Locking & Crash Recovery

**Date:** 2026-12-29  
**Branch:** `main`  
**Base Commit:** `021fd43` (`PHASE-6-M0-HELPER-IPC-ADR.md`)  
**Toolchain:** `stable-x86_64-pc-windows-msvc` (`rustc 1.99.1`), Visual Studio 2026 MSVC (`14.52.37025`), Windows 11 SDK (`10.0.26100.0`), Node/Vite `6.4.6`/React `19`/TypeScript `5.7.2`/Vitest `5.1.2`  
**Scope:** Strictly **Phase 6 M1** per [PHASE-6-ROADMAP-ASSESSMENT.md](./PHASE-6-ROADMAP-ASSESSMENT.md). Zero Named Pipe IPC implementation (approved for **Phase 6 M2**), zero M2–M7 or Phase 7 work, zero real `hosts`/UAC/`PATH`/certificate/Laragon/XAMPP modifications.

---

## 1. Findings Addressed, Root Causes & Fixes

| Finding | Root Cause Confirmed in Source | Fix Implemented | Files Changed |
| :--- | :--- | :--- | :--- |
| **HIGH-6** | `stop_locked()` cancelled `monitor_loop`, restored `child`, and set `ProcessState::Failed` (`is_active() == false`) on timeout when `allow_force_kill_on_timeout == false` (MySQL), permitting duplicate `start()` or `unregister()` while `mysqld.exe` was still alive. Same gap existed on cancelled `stop()` wait. | Permitted `Stopping → Degraded` in `state.rs`. Kept state `Degraded` (`is_active() == true`), cleared `stop_requested`, restored `child`, and **respawned `monitor_loop`** on both non-force-kill timeout and cancelled stop wait. | `crates/localdev-process/src/state.rs`, `crates/localdev-process/src/manager.rs` |
| **HIGH-7** | `stop_locked()` discarded errors from `j.terminate(1)` / `terminate_verified_process(id, 1)` and unconditionally transitioned to `Stopped` after the 5 s wait timeout. | Captures termination error, checks `c.wait()` outcome strictly, transitions to `Stopped` **only** when exit is confirmed; otherwise keeps `child`/`job`, transitions to `Degraded`, respawns `monitor_loop`, and returns `Err(ProcessError::Internal(...))`. | `crates/localdev-process/src/manager.rs` |
| **`GracefulCommand`** | Spawned without reaping handle or inspecting exit status/stderr; spawn error was only logged. | Reaps `GracefulCommand` asynchronously with bounded timeout (`<= 15 s`) and logs redacted non-zero stderr via `SecretRedactor`. Records spawn failure message and surfaces it inside `ShutdownTimeout` diagnostics. | `crates/localdev-process/src/manager.rs` |
| **`unregister` race** | `ProcessManager::unregister()` checked `state.is_active()` without acquiring `op_lock`, racing with `start`/`stop`/`restart`. | Acquires `op_lock` first, re-checks `state.is_active()`, and removes only if `Arc::ptr_eq` matches. | `crates/localdev-process/src/manager.rs` |
| **`is_pid_alive` `ERROR_ACCESS_DENIED`** | `OpenProcess` returning `null` always returned `false`, treating elevated PID reuse as dead (`StalePid` in recovery / silent `Ok(())` in `terminate_verified_process`). | Inspects `last_os_error().raw_os_error() == Some(5)` (`ERROR_ACCESS_DENIED`) and returns `true` so callers escalate to `OrphanedUnknown` / `Err(AccessDenied)` instead of assuming dead. | `crates/localdev-win/src/process.rs` |
| **`apache_restart` & `reload_managed_apache`** | Both ignored `manager.stop(APACHE_PROCESS_ID)` errors before calling start/unregister; `apache_restart` lacked `stack_op_lock`. | Propagates stop errors (ignoring only `ProcessError::NotRegistered(_)`), runs `apache_restart` under `stack_op_lock` via shared `apache_start_inner()`. | `crates/localdev-apache/src/supervision.rs`, `src-tauri/src/lib.rs` |
| **HIGH-19** | Mutating Apache/MySQL/Process/VHost/Project/Hosts IPC commands inconsistently acquired `stack_op_lock` / `project_lock` / hosts lock (plus redundant double `state.db.lock()` in domain handlers). | Added `hosts_op_lock` to `AppState`. Enforced consistent lock ordering (`stack_op_lock` → `project_lock` → brief `state.db.lock()`): `stack_op_lock` on `apache_{start,stop,restart,reload,upsert_vhost,set_vhost_enabled,remove_vhost}`, `mysql_{start,stop}`, `process_{start,stop,restart}`; `hosts_op_lock` on `domain_{apply_hosts_diff,remove_managed_hosts}` (deduping DB lock); `project_lock` on `project_{rename,update_runtimes,sync_vhost,set_enabled,unregister,env_apply_update}`. | `src-tauri/src/lib.rs` |
| **HIGH-20** | `stack_get_status()` invoked `recover_persisted_services()`, triggering active MySQL TCP/TLS probes and SQLite writes on every UI refresh. | Removed `recover_persisted_services()` from `stack_get_status()`; recovery runs explicitly via `stack_recover_processes`. | `src-tauri/src/lib.rs` |
| **HIGH-21** | `resolve_stack_targets()` ignored `settings.active_mysql_instance_id`; `stack_get_status()` used a different initialized predicate; `app_quit_with_mode("stop_all")` exited even if a second MySQL instance stayed running. | Added shared `select_active_mysql_row()` preferring `settings.active_mysql_instance_id` (falling back safely to first initialized). `app_quit_with_mode("stop_all")` now checks `active_managed_services()` and refuses to exit (`partial_failure: true`) if any other managed service remains active. | `src-tauri/src/lib.rs` |
| **HIGH-22** | Individual `apache_start` / `mysql_start` / `apache_reload` skipped `persist_service_identity()` (and stops skipped clearing it). | Calls `persist_service_identity()` after `apache_start`, `apache_reload`, and `mysql_start`; clears persisted identity on clean `apache_stop` and `mysql_stop`. | `src-tauri/src/lib.rs` |
| **`CloseRequested` UI-thread `block_on`** | `on_window_event` called `tauri::async_runtime::block_on(active_managed_services(...))` directly on the Win32 UI thread. | Calls `api.prevent_close()` and checks `active_managed_services` inside `tauri::async_runtime::spawn()`, setting `allow_exit` + calling `win.close()` if empty or emitting `localdev://exit-requested` if active. | `src-tauri/src/lib.rs` |

---

## 2. Commits Created

| Commit | Summary |
| :--- | :--- |
| `f4c48da` | `fix(p6-m1): keep timed-out/unkillable processes active and handle ACCESS_DENIED` |
| `39cf7da` | `fix(p6-m1): propagate stop errors during Apache reload` |
| `2daf5bb` | `fix(p6-m1): unify locking, read-only status, PID persistence, quit guard, and async close` |
| *(next)* | `docs: add Phase 6 M1 verification report` |

---

## 3. Regression Tests Added / Updated

- `crates/localdev-win/src/process.rs`: checks `is_pid_alive(self_pid) == true`, `is_pid_alive(0) == false`, `is_pid_alive(u32::MAX - 1) == false`.
- `crates/localdev-process/src/state.rs`: checks `Stopping → Degraded`, `Degraded.is_active() == true`, `Failed.is_active() == false`.
- `crates/localdev-process/tests/real_process.rs`:
  - `shutdown_timeout_preserves_process_when_force_kill_disabled`: updated to assert `Degraded` (`is_active() == true`), verifies duplicate `start()` fails (`InvalidTransition`), `unregister()` fails (`StillActive`), and respawned `monitor_loop` detects exit → `Stopped`.
  - `cancel_interrupts_graceful_shutdown_wait`: asserts `Degraded` (`is_active() == true`), `unregister()` refused, and respawned `monitor_loop` detects exit → `Stopped`.
  - `graceful_command_spawn_failure_surfaces_reason_and_keeps_process_degraded` *(new)*: registers a temp executable, removes it before `stop()`, verifies `ShutdownTimeout`, `Degraded`, failure reason text, and monitor cleanup.
- `src-tauri/src/lib.rs`:
  - `m1_stack_tests::select_active_mysql_row_prefers_configured_active_instance` *(new)*.

---

## 4. Full Verification Suite Results

| Check | Result |
| :--- | :--- |
| `cargo fmt --all -- --check` | **Passed** |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed (`0` warnings across 12 crates)** |
| `cargo test --workspace` | **174 passed, 0 failed, 1 ignored (`OQ-4.4`)** *(up from 172)* |
| `cargo build --release -p localdev-helper -p localdev-studio` | **Passed** (`localdev-helper.exe`: `2,119,168` B; `localdev-studio.exe`: `24,347,648` B) |
| `npm run typecheck` (`tsc --noEmit`) | **Passed (`0` errors)** |
| `npm test -- --run` (Vitest) | **18/18 passed** (`App.test.tsx`: 12, `Projects.test.tsx`: 6) |
| `npm run build` (Vite production) | **Passed** (`dist/assets/index-EHEsPEUy.js` `424.43 kB`, `index-DQOrRXxQ.css` `29.13 kB`) |
| Real Windows `hosts` | **`880` bytes**, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (**untouched**) |

---

## 5. Remaining Limitations & Deferred Items
- **Approved for Phase 6 M2:** Option B **Authenticated Local Named Pipe IPC** (`PHASE-6-M0-HELPER-IPC-ADR.md`), `HIGH-4` (remaining `apply.rs` / `secure_file.rs` handle checks), `HIGH-5` (decoupling `localdev-helper` from transitive `rusqlite`/`tracing`), `HIGH-10` (redaction bypasses), `HIGH-11` (runtime/Composer/CA import TOCTOU), `HIGH-12` (Apache disclosure vectors), `HIGH-13` (`COMPOSER_HOME/config.json`), `HIGH-14` (MySQL TLS validation), `GetSystemDirectoryW`, `zeroize`, BOM/nonce/`RemoveManagedHosts`.
- **Minor M1 follow-ups (deferred cleanly):**
  - `ProcessManager::reattach()` API, bounded non-newline stdout reading, `JobObject` `CREATE_SUSPENDED` / fail-closed assign, and explicit non-alphabetical `shutdown_all` ordering (currently `execute_stack_stop_all` already enforces Apache → MySQL ordering).
  - Live Tauri event push / manual test of `CloseRequested` UI close under an active second MySQL instance (covered via build & static check; interactive desktop click-through remains for M6).
  - `OQ-4.4` real Windows `hosts`/UAC test and live Packagist `create-project` remain gated.

---

**STOP:** Phase 6 M1 is complete and verified. Awaiting your review and explicit approval before starting **Phase 6 M2**.
