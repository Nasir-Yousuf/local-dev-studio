# LocalDev Studio — Phase 5 M0 Verification Report
## Prerequisite Security & Architecture Hardening

**Date:** 2026-12-29  
**Branch:** `main`  
**Base Commit (Assessment):** `e998210` (`PHASE-5-ROADMAP-ASSESSMENT.md`)  
**Toolchain:** `stable-x86_64-pc-windows-msvc` (`rustc 1.99.1`), Visual Studio 2026 MSVC (`14.52.37025`), Windows 11 SDK (`10.0.26100.0`)  
**Scope:** Phase 5 M0 only (`M0.1`–`M0.5`). No SQLite Migration V5, no project metadata CRUD, no `localdev-laravel` crate, no Laravel UI, no Artisan runner, no Packagist downloads, and no Phase 4 real Windows `hosts`/UAC smoke test were executed.

---

## 1. Approved Phase 5 Architectural Decisions Applied

1. New Laravel projects are permitted only inside `<DataRoot>\projects\<app>` (including nested folders like `<DataRoot>\projects\team\app`), while all internal LocalDev directories and `%LOCALAPPDATA%\LocalDevStudio` remain strictly protected.
2. Shared managed Apache instance with VirtualHosts is the primary architecture (`php artisan serve` deferred).
3. Narrow argv-only project terminal integration with child-process-only env planned for later milestones (not implemented in M0).
4. `artisan db:seed` planned with explicit confirmation (not implemented in M0).
5. Shared `php.ini` per PHP runtime (no per-project `php.ini` copies).
6. Live Packagist `composer create-project laravel/laravel` E2E test remains gated behind separate explicit approval.
7. Phase 4 real Windows `hosts`/UAC smoke test (`OQ-4.4`) remains independent and unexecuted.

---

## 2. Findings Confirmed & Corrected

| Submilestone | Finding Confirmed in Live Source | Correction Implemented |
| :--- | :--- | :--- |
| **M0.1** | `validate_create_project_target()` blocked **everything** inside `data_root`, contradicting `StoragePaths::default_projects_dir()` (`<DataRoot>\projects`) and Apache's `validate_document_root()`. | Added shared boundary helpers in `crates/localdev-core/src/paths.rs` (`PROTECTED_DATA_SUBDIRS`, `normalize_path_key`, `is_within_normalized`, `is_protected_system_path`, `is_protected_internal_data_path`, `is_reparse_point`, `ensure_no_reparse_point_below`, `resolve_candidate_path`, `validate_new_project_dir_in_data_root`). Reused by both `localdev-composer::validate_create_project_target()` (strictly permitting `<DataRoot>\projects\<...>`, rejecting `<DataRoot>`, `projects` root itself, `data`/`config`/`backups`/`logs`/`cache`/`runtimes`/`www`, `%LOCALAPPDATA%\LocalDevStudio`, OS dirs, traversal, reparse points, and non-empty dirs) and `localdev-apache::validate_document_root()` (allowing `<DataRoot>\www` and `<DataRoot>\projects\...\public` with identical internal/system/reparse guards). |
| **M0.2** | `httpd.conf` only included `fcgid.conf` when global `apache_fastcgi_enabled` was `true`, while `vhost.rs` wrapped PHP directives in `<IfModule fcgid_module>` (risking silent PHP-as-plaintext exposure) and emitted incomplete `FcgidCmdOptions`. | Removed `<IfModule fcgid_module>` wrappers from `fcgid.conf` and `vhost.rs` so missing `mod_fcgid` fails closed during `httpd.exe -t`. Added unconditional `Require all denied` blocks for `\.(?i:php[0-9]?|phtml|phps|pht|phar)$` when FastCGI is off and on static-only vhosts, `\.(?i:phps|pht|phar)$` even when FastCGI is on, and `^\.env(\..*)?$` across `httpd.conf` and all vhosts. Added `render_fcgid_cmd_options()` emitting complete Windows env (`PATH`, `SystemRoot`, `SystemDrive`, `TEMP`, `TMP`, `windir`, `PHPRC`, `PHP_FCGI_MAX_REQUESTS`) and `detect_fcgid_phprc_collision()`. Added fail-closed guards in `apply_managed_apache_config()`, `upsert_virtual_host()`, `set_virtual_host_enabled()`, and `start_managed_apache()`. |
| **M0.3** | `composer_run_action` used an unstored `CancellationToken`, lacked `JobObject` grandchild termination, and inherited the entire ambient Windows environment (`cmd.envs(&env)` without `env_clear()`). | Added `ALLOWED_AMBIENT_WINDOWS_ENV` and `build_composer_env_with_ambient()` paired with `Command::env_clear()`, minimal controlled `PATH` starting with `<selected php_exe dir>`, explicit `PHPRC` when managed `php.ini` exists, and `build_composer_args_with_root()`. Wrapped spawned Composer processes in `localdev_win::JobObject::new(true)` (`kill_on_close: true`) terminating the entire owned process tree on timeout or cancel (handling fast-exit race via `child.try_wait()`). Added `active_composer_tasks` + `composer_task_seq` + `ComposerTaskGuard` + `composer_cancel_action` IPC command in `src-tauri/src/lib.rs`, and `cancelComposerAction()` in `src/api/client.ts`. |
| **M0.4** | `validate_sql_identifier()` allowed 1–64 chars for MySQL usernames, exceeding MySQL 8.4's `char(32)` limit (`mysql.user.User`). | Added `MAX_MYSQL_DB_NAME_LEN = 64`, `MAX_MYSQL_USERNAME_LEN = 32`, and `validate_mysql_username()` in `crates/localdev-mysql/src/admin.rs`; applied to `create_user`, `grant_database_privileges`, `update_user_password`, and `delete_user` while keeping DB names at 1–64 chars. Matched `maxLength={32}` and regex validation in `src/features/runtimes/MysqlManagerSection.tsx`. |
| **M0.5** | `src/types/ipc.ts` `ErrorCode` omitted `PERMISSION_DENIED`, `ELEVATION_CANCELLED`, and `CONFLICT` added in Phase 4 M2. | Synchronized all 13 variants in `src/types/ipc.ts` (`ErrorCode` + `ALL_ERROR_CODES`), added Rust serde round-trip test in `crates/localdev-core/src/error.rs`, and added Vitest contract test in `src/test/App.test.tsx`. |

---

## 3. Commits Created (Logical Submilestones)

| Commit | Submilestone | Summary |
| :--- | :--- | :--- |
| `e4d9368` | **M0.1** | `fix(m0.1): unify project directory validation under DataRoot/projects` |
| `c062053` | **M0.2** | `fix(m0.2): enforce fail-closed Apache FastCGI and PHP/.env denial` |
| `df25e8d` | **M0.3** | `fix(m0.3): isolate Composer env, contain process tree with Job Object, and register cancel tokens` |
| `9530a4b` | **M0.4** | `fix(m0.4): enforce MySQL 8.4 32-character username limit` |
| `e246d44` | **M0.5** | `fix(m0.5): synchronize all 13 Rust ErrorCode variants in TypeScript IPC` |
| `b023bb0` | **Style** | `style: apply rustfmt across Phase 5 M0 changes` |
| `a0abadf` | **Clippy** | `fix(m0.3): collapse nested if for clippy clean build` |

---

## 4. Verification Results

| Check | Result |
| :--- | :--- |
| `cargo fmt --all -- --check` | **Passed** |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed (0 warnings across all 11 crates)** |
| `cargo test --workspace` | **139 passed, 0 failed, 1 ignored (`OQ-4.4` gated)** |
| `cargo build --release -p localdev-studio` | **Passed** (`target\release\localdev-studio.exe`: `22,458,880` bytes / `21.42 MiB`) |
| `npm run typecheck` (`tsc --noEmit`) | **Passed (0 errors)** |
| `npm test -- --run` (Vitest) | **12/12 passed** |
| `npm run build` (Vite production) | **Passed** (`dist/assets/index-D_3w2ncX.js` `368.22 kB`, `index-tz7HsnUn.css` `26.80 kB`) |

### Test Breakdown (`cargo test --workspace`)
- `localdev-apache`: **14 passed** (`apache_manager.rs`: 9, `vhost.rs`: 5)
- `localdev-composer`: **15 passed**
- `localdev-core`: **21 passed**
- `localdev-domains`: **12 passed**
- `localdev-mysql`: **10 passed**
- `localdev-php`: **9 passed**
- `localdev-process`: **22 passed**
- `localdev-runtime`: **13 passed**
- `localdev-studio`: **10 passed, 1 ignored (`OQ-4.4`)**
- `localdev-win`: **13 passed**

### Real Windows Tests Performed (Isolated Temp Dirs, Ephemeral Ports, Read-Only Host Binaries)
- **Windows junction escape test** (`paths::tests::rejects_windows_junction_escaping_projects_root`): created real `mklink /J` junction inside temp `<DataRoot>\projects\` pointing outside; confirmed rejected and outside dir untouched.
- **Apache fail-closed live HTTP test** (`real_apache_fail_closed_denies_php_and_env_plaintext_without_fastcgi`): real host `Apache 2.4.71 VS18` returned `200 OK` on `/index.html`, `403 Forbidden` on `/secret.php` (no `<?php`, no canary), and `403 Forbidden` on `/.env` (no canary). Also verified refusing to disable FastCGI or start Apache when an enabled PHP vhost exists without `fcgid.conf`.
- **Apache + `mod_fcgid` + PHP NTS cross-service tests** (`cross_service.rs`): all 3 tests passed.
- **Composer `env_clear()` + Job Object grandchild cancellation test** (`cancellation_terminates_composer_process_and_grandchild_via_job_object`): real PHP script spawned a real `ping.exe` grandchild; `CancellationToken::cancel()` returned `Cancelled` and tore down the grandchild PID via Win32 Job Object.
- **Real Composer execution & `create-project` guards** under `env_clear()`: passed against host PHP + Composer PHAR.
- **Real MySQL 8.4.3 lifecycle, admin, backup & restore**: passed.

### Real Windows `hosts` Integrity Check (Read-Only)
- `C:\WINDOWS\System32\drivers\etc\hosts`: **`880` bytes**, last modified **`2026-12-14T09:14:19`**, SHA-256 **`73ee88852e5e134a5a2b5836170f0bd244bda6b48b011377a96575be331e9f65`** — **completely untouched**.

---

## 5. Tests Not Performed & Remaining Limitations
- **Gated (`OQ-4.4`):** `gated_real_windows_hosts_uac_smoke_test` remains `#[ignore]`d and unexecuted.
- **Gated (M6):** Live Packagist `composer create-project laravel/laravel` E2E test was not executed.
- **Minimal Composer `PATH`:** Because ambient `PATH` is excluded under `env_clear()`, `--prefer-dist` ZIP installs work directly via PHP extensions, whereas `--prefer-source` requiring an external `git.exe` would need an explicit opt-in path in a future milestone.
- **Single-version live PHP NTS:** Host has one PHP NTS build verified in Phase 3F; multi-version concurrent `PHPRC` execution across two distinct PHP NTS builds will be verified when a second NTS runtime is approved/imported.
- **Unsigned binaries:** Release executable and helper remain unsigned until Phase 7 Authenticode signing.
