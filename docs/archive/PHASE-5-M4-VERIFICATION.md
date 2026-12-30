# LocalDev Studio — Phase 5 M4 Verification Report
## Project IPC, Apache VirtualHost & Local Domain Integration

**Date:** 2026-12-29  
**Branch:** `main`  
**Base Commit (M3):** `f282bf5`  
**Toolchain:** `stable-x86_64-pc-windows-msvc` (`rustc 1.99.1`), Visual Studio 2026 MSVC (`14.52.37025`), Windows 11 SDK (`10.0.26100.0`)  
**Scope:** Phase 5 M4 only. Zero React UI changes (M5), zero Packagist downloads, zero real Windows `hosts` modifications, and Phase 4 `OQ-4.4` remains gated and unexecuted.

---

## 1. Architecture & Module (`src-tauri/src/projects_ipc.rs`)

Integrated `localdev-laravel` into `src-tauri` via thin IPC handlers delegating to pure testable `*_impl` helpers in `src-tauri/src/projects_ipc.rs` (mirroring `domains_ipc.rs`). Capabilities in `src-tauri/capabilities/default.json` remain minimal (`core:default`, `dialog:allow-open`).

### 22 New Typed Project IPC Commands (Total Registered Commands: 107)
- `project_list`, `project_discover`, `project_register`, `project_get_detail`
- `project_create` *(uses `TaskRegistry` + `create_laravel_project`)*
- `project_rename`, `project_update_runtimes` *(never modifies global `default_php_runtime_id`)*
- `project_sync_vhost`, `project_set_enabled`, `project_check_health`, `project_unregister`
- `project_artisan_preview_key_generate`, `project_artisan_run` *(uses `TaskRegistry` + per-project lock)*
- `project_list_logs`, `project_read_logs`
- `project_env_read`, `project_env_preview_update`, `project_env_apply_update`
- `project_provision_db_preview`, `project_provision_db_apply` *(uses per-project lock + Credential Manager)*
- `project_open_folder` *(Rust-only `opener().open_path` after ID lookup & reparse-point check)*
- `project_open_terminal` *(direct argv `powershell.exe -NoExit -NoProfile`, validated `working_dir`, allow-listed child-only env prepending selected PHP & Composer dirs; global `PATH` untouched)*

*(Existing `task_list`, `task_cancel`, `composer_cancel_action`, and all 9 Phase 4 `domain_*` commands remain reused directly — zero duplicated hosts or VirtualHost code.)*

---

## 2. Apache VirtualHost & Domain Integration Guarantees
- Shared managed Apache instance only (`php artisan serve` not implemented).
- One primary RFC 2606 `.test` domain per project (no aliases).
- Uses project's validated `public/` directory as `DocumentRoot` (`AllowOverride All`, `Options -Indexes`).
- Rejects duplicate `.test` domains across projects with `ErrorCode::Conflict`.
- Requires validated PHP NTS x64 runtime + M0 fail-closed `fcgid.conf`.
- Never modifies Windows `hosts`; Phase 4's diff preview + UAC modal remains the sole path for `hosts` writes.
- Unregister optionally backs up & removes the managed VirtualHost and/or Credential Manager ref while **never** deleting project files or MySQL databases.

---

## 3. Verification Results

| Check | Result |
| :--- | :--- |
| `cargo fmt --all -- --check` | **Passed** |
| `cargo clippy -p localdev-studio --all-targets -- -D warnings` | **Passed (0 warnings)** |
| `cargo test -p localdev-studio --test projects_integration` | **3/3 passed** |

### M4 Tests (`src-tauri/tests/projects_integration.rs`)
1. `project_ipc_registration_detail_redaction_conflicts_and_safe_unregister` — strict `deny_unknown_fields`, read-only discovery, duplicate casing conflict, zero `.env` secrets in detail JSON, `DomainState::{VhostOnly, Conflict}` integration, safe unregister leaving files intact, real Windows `hosts` SHA-256 unchanged.
2. `vhost_sync_rejects_non_test_domain_duplicate_and_missing_fastcgi` — real host Apache `httpd.exe -t` config baseline; rejects `evil.com`, duplicate `shared.test`, and missing PHP/FastCGI runtime fail-closed.
3. `open_folder_and_terminal_plan_enforce_strict_paths_and_isolated_env` — rejects unknown project ID and Windows junction; verifies `powershell.exe -NoExit -NoProfile`, child-only `PATH` prepending PHP & Composer dirs, and `PHPRC`.

---

## 4. Limitations
- Frontend Project Manager UI (`src/features/projects/`) belongs to M5.
- `project_composer_run` IPC (project-scoped Composer convenience wrapper) can be called through existing `composer_run_action` with explicit `working_dir`, `explicit_composer_id`, and `explicit_php_runtime_id`.
- Phase 4 `OQ-4.4` and live Packagist `create-project` remain gated and unexecuted.
