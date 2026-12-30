# LocalDev Studio — Phase 6 M0 Verification Report
## Production Baseline & Critical Blocker Remediation

**Date:** 2026-12-29  
**Branch:** `main`  
**Base Commit:** `f594fa123d2184cf25e4beaa6f952dd7fb290fa3` (`PHASE-6-7-PLANNING-REPORT.md`)  
**Toolchain:** `stable-x86_64-pc-windows-msvc` (`rustc 1.99.1`), Visual Studio 2026 MSVC (`14.52.37025`), Windows 11 SDK (`10.0.26100.0`), Node/Vite `6.4.6`/React `19`/TypeScript `5.7.2`/Vitest `5.1.2`  
**Scope:** Strictly **Phase 6 M0** (`CRIT-1`, `CRIT-2`, `HIGH-1`, `HIGH-2`, `HIGH-3`, `HIGH-16`, `HIGH-18`) per [PHASE-6-ROADMAP-ASSESSMENT.md](./PHASE-6-ROADMAP-ASSESSMENT.md). Zero M1–M7 or Phase 7 features started. Zero real `hosts`/UAC/`PATH`/certificate/Laragon/XAMPP changes.

---

## 1. Confirmed Findings, Root Causes & Fixes Implemented

| ID | Severity | Root Cause Confirmed in Source | Fix Implemented | Files Changed |
| :--- | :---: | :--- | :--- | :--- |
| **CRIT-1** | **Critical** | `localdev-helper.exe` accepted any absolute `--request <path>` and `write_response_best_effort()` wrote `<req_path>.resp` via plain `fs::write` (even on validation/hash failure), followed by `secure_unlink_file(&req_path)` — allowing an unprivileged caller to abuse the elevated helper to write `.resp` through symlinks/reparse points or delete arbitrary files outside `<DataRoot>\cache\ipc\`. `read_capped_no_reparse` and `secure_unlink_file` also lacked `FILE_FLAG_OPEN_REPARSE_POINT` on handle open. | Added `validate_helper_request_path()` requiring absolute non-traversal `localdev-hosts-*.json` directly inside non-reparse `cache\ipc\` (blocking protected OS dirs & checking every ancestor). In `localdev-helper/src/main.rs`, enforced both `validate_helper_request_path` and `validate_sha256_hex` **before** any file read, `.resp` write, or unlink. Replaced `fs::write` with `write_response_no_reparse()` (`CreateFileW` with `CREATE_NEW \| FILE_FLAG_OPEN_REPARSE_POINT`, capped at `16 KiB`). Hardened `read_capped_no_reparse` and `secure_unlink_file` with `OpenOptionsExt::custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)` and open-handle attribute verification. | `crates/localdev-domains/src/apply.rs`, `crates/localdev-domains/src/lib.rs`, `crates/localdev-helper/src/main.rs`, `crates/localdev-helper/Cargo.toml`, `crates/localdev-helper/tests/helper_cli.rs` |
| **CRIT-2** | **Critical** | `grant_database_privileges()` emitted ``GRANT ... ON `{clean_db}`.*`` without escaping `_` (which `validate_sql_identifier` permits and MySQL treats as a single-character wildcard). Auto-suggested Laravel DB names (`laravel_{base}`) always contain `_`, allowing cross-DB bleed (e.g., `laravel_app` matching `laravelXapp`). `grant_database_privileges` and `update_user_password` also lacked the `root`/`mysql.*` account protection present in `delete_user`. | Added `escape_mysql_grant_db_name()` (`\` → `\\`, `%` → `\%`, `_` → `\_`), applied inside `grant_database_privileges()` and mirrored in `localdev-laravel::provision::preview_project_db_provisioning()`. Added shared `ensure_not_protected_account()` blocking `root` and `mysql.*` in `grant_database_privileges`, `update_user_password`, and `delete_user`. | `crates/localdev-mysql/src/admin.rs`, `crates/localdev-mysql/src/lib.rs`, `crates/localdev-laravel/src/provision.rs`, `crates/localdev-laravel/tests/m3_create_artisan_mysql.rs` |
| **HIGH-1** | **High** | `list_tcp_v4()` / `list_tcp_v6()` cast 1-byte-aligned `Vec<u8>` buffers directly to `&MIB_TCPTABLE_OWNER_PID` / `&MIB_TCP6TABLE_OWNER_PID` (4-byte alignment required — UB) without retry loop or `dwNumEntries` bounds check against `call_size`. | Replaced with shared `fetch_tcp_table()` allocating `Vec<u64>` (>= 8-byte alignment), retrying up to 4 times on `ERROR_INSUFFICIENT_BUFFER`, and bounding `dwNumEntries` against `valid_bytes` via `offset_of!`. | `crates/localdev-win/src/ports.rs` |
| **HIGH-2** | **High** | `read_secret()` called `std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize)` without checking `pcred.is_null()`, `len == 0`, or `CredentialBlob.is_null()` (UB). `store_secret()` cast `len() as u32` without checking `CRED_MAX_CREDENTIAL_BLOB_SIZE` (`2560`). | Added null/zero-length guards in `read_secret()` and `CRED_MAX_CREDENTIAL_BLOB_SIZE` validation in `store_secret()`. | `crates/localdev-win/src/credentials.rs` |
| **HIGH-3** | **High** | `resolve_candidate_path()` and `StoragePaths::ensure_within()` looped `while !ancestor.exists()`. Because `exists()` follows symlinks and returns `false` for dangling symlinks/junctions, it climbed past them to a safe parent and returned `Ok(...)` pointing at the dangling link. `ensure_within()` also lacked reparse-point checks below `base`. | Switched ancestor walks to `symlink_metadata().is_err()` so loops stop at dangling links, rejected reparse points / dangling links explicitly, and added segment-by-segment reparse checks inside `ensure_within()`. | `crates/localdev-core/src/paths.rs` |
| **HIGH-16** | **High** | `generate_project_id()` returned caller-supplied `req.id` verbatim, and `backup_env_file()` joined `{project_id}.env.{stamp}.bak` without validation or `ensure_within()` (path traversal risk). | Added `validate_project_id()` (1–64 ASCII `[a-zA-Z0-9_-]`, rejects reserved Windows device names), invoked in `create_laravel_project_with_context()` **before** Composer runs and inside `backup_env_file()` paired with `StoragePaths::ensure_within(&backup_dir, &dest)`. | `crates/localdev-laravel/src/create.rs`, `crates/localdev-laravel/src/env_file.rs`, `crates/localdev-laravel/src/lib.rs`, `crates/localdev-laravel/tests/m3_create_artisan_mysql.rs` |
| **HIGH-18** | **High** | `AppSettings::validate()` checked only `is_absolute()` on `data_root`, and `settings_update` called `paths.ensure_layout()` **before** `db.save_settings()` ran `validate()`, allowing arbitrary OS/protected/AppData/traversal paths to create 28 directories. | Hardened `AppSettings::validate()` to reject `\0`/`\r`/`\n`, `..` traversal, dangling links (`resolve_candidate_path`), drive roots & OS dirs (`is_protected_system_path`), `%LOCALAPPDATA%\LocalDevStudio`, and existing reparse-point `data_root`. Called `settings.validate()` **first** in `settings_update` before `ensure_layout()`. | `crates/localdev-core/src/config.rs`, `src-tauri/src/lib.rs` |

---

## 2. Commits Created

| Commit | Summary |
| :--- | :--- |
| `9bf7c91` | `fix(p6-m0): harden localdev-helper request path and non-overwriting responses` |
| `74b09f3` | `fix(p6-m0): fix alignment and null-pointer UB in localdev-win` |
| `3edd2b2` | `fix(p6-m0): escape MySQL GRANT wildcards and enforce path/data_root/id guards` |
| *(next)* | `docs: add Phase 6 M0 verification report` |

---

## 3. Targeted Regression Tests Added

- **`crates/localdev-helper/tests/helper_cli.rs` (5 new real-binary tests using `CARGO_BIN_EXE_localdev-helper`):**
  1. `version_flag_exits_zero_and_bad_argv_rejected`
  2. `rejects_arbitrary_request_path_without_writing_resp_or_deleting_target`
  3. `rejects_bad_sha_and_wrong_prefix_inside_ipc_without_deleting_or_writing`
  4. `refuses_to_overwrite_existing_resp_file_and_handles_hash_mismatch_safely`
  5. `rejects_windows_junction_ipc_directory_without_writing_outside`
- **`crates/localdev-mysql/src/admin.rs` (+1):** `escapes_mysql_grant_wildcards_and_blocks_protected_accounts`
- **`crates/localdev-laravel/tests/m3_create_artisan_mysql.rs` (expanded real MySQL 8.4.3 & HIGH-16 tests):**
  - Created sibling DB `laravelXm3shop` with table `secrets` alongside `laravel_m3shop`; verified `SHOW GRANTS` contains literal `` `laravel\_m3shop`.* `` and `m3shop_usr` is **denied** `SELECT` and `CREATE TABLE` on `laravelXm3shop`.
  - Verified `validate_project_id` and `apply_env_updates` reject `..\escape`, `../escape`, `a/b`, `a:b`, `CON`, `bad.id`, and empty IDs.
- **`crates/localdev-win/src/credentials.rs` (+1):** `handles_empty_secret_and_rejects_oversized_secret`
- **`crates/localdev-core/src/paths.rs` (+1):** `rejects_dangling_junction_in_ensure_within_and_resolve_candidate_path` (real `mklink /J` junction with deleted target)
- **`crates/localdev-core/src/config.rs` (+1):** `rejects_protected_traversal_control_char_and_metadata_data_roots`

---

## 4. Full Verification Suite Results

| Check | Result |
| :--- | :--- |
| `cargo fmt --all -- --check` | **Passed** |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed (`0` warnings across all 12 crates)** |
| `cargo test --workspace` | **170 passed, 0 failed, 1 ignored (`OQ-4.4`)** *(up from 161)* |
| `npm run typecheck` (`tsc --noEmit`) | **Passed (`0` errors)** |
| `npm test -- --run` (Vitest) | **18/18 passed** (`App.test.tsx`: 12, `Projects.test.tsx`: 6) |
| `npm run build` (Vite production) | **Passed** (`dist/assets/index-EHEsPEUy.js` `424.43 kB`, `index-DQOrRXxQ.css` `29.13 kB`) |
| `cargo build --release -p localdev-helper -p localdev-studio` | **Passed** (`localdev-helper.exe`: `2,087,424` B / `1.99 MiB`; `localdev-studio.exe`: `24,083,456` B / `22.97 MiB`) |

### Exact `cargo test --workspace` Breakdown
- `localdev-apache`: 14 passed (`apache_manager.rs`: 9, `vhost.rs`: 5)
- `localdev-composer`: 15 passed
- `localdev-core`: **26 passed** *(+2)*
- `localdev-domains`: 12 passed (`apply_m3.rs`: 2, `domains_m1.rs`: 7, `m4_client.rs`: 3)
- `localdev-helper`: **5 passed** (`helper_cli.rs`: 5) *(+5)*
- `localdev-laravel`: 11 passed (`m2_discovery_env_logs.rs`: 6, `m3_create_artisan_mysql.rs`: 5 incl. expanded real MySQL wildcard & HIGH-16 checks)
- `localdev-mysql`: **11 passed** (unit: 2 *(+1)*, `mysql_manager.rs`: 9)
- `localdev-php`: 9 passed (`ca_bundle.rs`: 3, `php_manager.rs`: 6)
- `localdev-process`: 22 passed (unit: 9, `real_process.rs`: 11, `recovery.rs`: 2)
- `localdev-runtime`: 13 passed (unit: 3, `runtime_import.rs`: 10)
- `localdev-studio`: 18 passed, 0 failed, 1 ignored (unit: 8, `cross_service.rs`: 3, `domains_integration.rs`: 3 + 1 ignored `OQ-4.4`, `projects_integration.rs`: 3, `projects_e2e.rs`: 1)
- `localdev-win`: **14 passed** *(+1)*
- **Total:** **170 passed, 0 failed, 1 ignored (`OQ-4.4`)**

### Real Windows `hosts` Integrity Check (Read-Only)
- `C:\WINDOWS\System32\drivers\etc\hosts`: **`880` bytes**, SHA-256 **`73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65`** (**completely untouched**).

---

## 5. Remaining Limitations & Findings Deferred to Later Milestones

Strictly left out of M0 (assigned to M1–M7 per [PHASE-6-ROADMAP-ASSESSMENT.md](./PHASE-6-ROADMAP-ASSESSMENT.md)):
- **M1:** `HIGH-6`, `HIGH-7`, `HIGH-19`, `HIGH-20`, `HIGH-21`, `HIGH-22`, `GracefulCommand`, `is_pid_alive` `ERROR_ACCESS_DENIED`, `CloseRequested` UI-thread `block_on`, `apache_restart` error handling.
- **M2:** `HIGH-4` (remaining `apply.rs` `hosts_path` / `sibling_bak` / `secure_file.rs` handle-level TOCTOU), `HIGH-5` (decoupling `localdev-helper` from transitive `rusqlite`/`tracing`), `HIGH-10` (redaction bypasses), `HIGH-11` (runtime/Composer/CA import TOCTOU), `HIGH-12` (Apache `/.ENV`/`.user.ini`/trailing-dot/`AllowOverride`/`FollowSymLinks`/`FcgidWrapper`), `HIGH-13` (`COMPOSER_HOME/config.json`), `HIGH-14` (MySQL TLS validation), `zeroize`, `GetSystemDirectoryW`, BOM/nonce/`RemoveManagedHosts`.
- **M3:** `HIGH-8` (`backup_to` order), `HIGH-9` (`mysql_instances` columns), `HIGH-15` (MySQL backup/restore), `HIGH-17` (`.env` multiline/escaping/key gaps), *Rescan Data Root*.
- **M4:** `HIGH-23` (`Preview APP_KEY` / `pendingEdits = []`), `ProjectEnvEditor` masking, `mysql_drop_database` typed confirm, `project_open_terminal` Composer shim, `logs.rs` pagination, `refreshAll()`, `TaskDrawer` events, SQLite indexes, modal a11y.
- **M5:** Logging init/target/retention/DACL, startup error dialog, redacted diagnostic `.zip`.
- **M6–M7:** Clean Win10 22H2 / Win11 VM matrix, gated `OQ-4.4` & live Packagist `create-project`, `cargo-audit`/`cargo-deny`, bundle ID / NSIS hook / Authenticode signing (Phase 7).

---

## 6. CRIT-1 Security Follow-Up — Privileged File Deletion & Data Root Boundary (`cbfef3c`)

### Investigation Findings (Confirmed Against Prior HEAD `514013c`)
Tracing `localdev-helper/src/main.rs` → `localdev-domains/src/apply.rs` → `elevation.rs` confirmed three real weaknesses remaining after initial M0:
1. **Unconditional privileged deletion:** `localdev-helper/src/main.rs` called `secure_unlink_file(&req_path)` on **every** exit path (invalid JSON, expired TTL, hash mismatch, or hosts error), even though `invoke_elevated_helper()` already owns `secure_req: SecureTempFile` whose `Drop` deletes the file unelevated.
2. **Permissive filename & hardlink gap:** `validate_helper_request_path()` accepted arbitrary `localdev-hosts-*.json` names (not strict UUID v4), and `read_capped_no_reparse()` did not check NTFS link count (`nNumberOfLinks == 1`) on the open handle — allowing a hardlinked request filename to alias another file.
3. **Unvalidated `.resp` creation:** `write_response_no_reparse()` ran even on hash mismatch, invalid JSON, expired TTL, or `system_hosts_path()` errors.

### Remediation Implemented (`cbfef3c`)
- **Zero elevated file deletion:** Removed `secure_unlink_file(&req_path)` completely from `crates/localdev-helper/src/main.rs`. Request cleanup is owned solely by the unelevated caller's RAII `SecureTempFile::drop`.
- **Strict UUID v4 filename validation:** `validate_helper_request_path()` now requires lowercase hyphenated UUID v4 (`localdev-hosts--<uuid-v4>.json` from `SecureTempFile::create`, or `localdev-hosts-<uuid-v4>.json`).
- **NTFS hardlink refusal:** `read_capped_no_reparse()` calls `GetFileInformationByHandle` on the already-open `FILE_FLAG_OPEN_REPARSE_POINT` handle and rejects any file with `nNumberOfLinks != 1`.
- **Gated `.resp` creation:** Added `verify_helper_request_file()` (`localdev-domains/src/apply.rs`) verifying SHA-256, open-handle reparse/hardlink/size, JSON parse, schema, TTL, `*.test` domains, and loopback IPs. `localdev-helper.exe` writes `.resp` (via `CREATE_NEW | FILE_FLAG_OPEN_REPARSE_POINT`, capped at `16 KiB`) **only after** `verify_helper_request_file()` succeeds; `system_hosts_path()` failure also emits zero disk writes.
- **OS exit code fallback:** `invoke_elevated_helper()` (`elevation.rs`) now reads `GetExitCodeProcess` before `CloseHandle` so early rejections without `.resp` still return exact deterministic codes (`10`, `11`, `14`).

### Regression Tests (`crates/localdev-helper/tests/helper_cli.rs` — 7/7 Passed)
1. `version_flag_exits_zero_and_bad_argv_rejected`
2. `rejects_arbitrary_request_path_without_writing_resp_or_deleting_target` (even with matching SHA-256)
3. `attacker_cache_ipc_cannot_trigger_privileged_deletion_or_unvalidated_resp` (non-UUID, valid UUID + matching SHA + invalid JSON, valid UUID + hash mismatch)
4. `rejects_hardlinked_request_file_without_deleting_or_writing_resp` (real NTFS hardlink `nNumberOfLinks == 2`)
5. `refuses_to_overwrite_existing_resp_file` (`CREATE_NEW` preserves sentinel)
6. `rejects_windows_junction_ipc_directory_without_writing_outside` (real `mklink /J` junction)
7. `legitimate_secure_temp_file_request_passes_validation_and_applies_to_temp_hosts` (real `SecureTempFile` round-trip against temp `hosts`, caller `drop` cleanup)

### Follow-Up Verification Results
| Check | Result |
| :--- | :--- |
| `cargo fmt --all -- --check` | **Passed** |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed (`0` warnings across 12 crates)** |
| `cargo test --workspace` | **172 passed, 0 failed, 1 ignored (`OQ-4.4`)** (`helper_cli.rs`: `7/7`) |
| `cargo build --release -p localdev-helper -p localdev-studio` | **Passed** (`localdev-helper.exe`: `2,119,168` B; `localdev-studio.exe`: `24,082,944` B) |
| `npm run typecheck` | **Passed (`0` errors)** |
| `npm test -- --run` | **18/18 passed** |
| `npm run build` | **Passed** (`dist/assets/index-EHEsPEUy.js` `424.43 kB`, `index-DQOrRXxQ.css` `29.13 kB`) |
| Real Windows `hosts` | **`880` bytes**, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (**untouched**) |

### Remaining Architectural Limitation (Requires Review Before M2)
- With a file-based `--request <path>` protocol, **no pure path check can cryptographically prove** that `<anything>\cache\ipc\` belongs to the configured `DataRoot` without either (a) pinning to `%LOCALAPPDATA%\LocalDevStudio\ipc\` (which breaks Over-The-Shoulder cross-user admin UAC) or (b) adding SQLite/config parsing into the elevated helper (violating minimal-helper isolation).
- Privileged **file deletion** and **unvalidated `.resp` creation** are now **completely eliminated**. The sole remaining residual case is that an attacker who already holds a user-approved UAC click on a schema-valid, unexpired, matching-SHA-256 `HelperRequest` JSON inside an attacker-created `cache\ipc\` could cause one `CREATE_NEW` `.resp` write beside it.
- **Recommended architectural resolution (awaiting approval — proposed for Phase 6 M2 alongside `HIGH-5`):** Replace file-based `--request`/`--sha256`/`.resp` IPC with an **authenticated local Named Pipe** (`\\.\pipe\localdev-hosts-<csprng-uuid>`, `PIPE_REJECT_REMOTE_CLIENTS`, scoped DACL), eliminating **all** disk IPC files and non-`hosts` writes while supporting both same-user and OTS UAC.

---

**STOP:** Phase 6 M0 and the CRIT-1 security follow-up are complete and verified. Awaiting your review and explicit approval before starting **Phase 6 M1**.
