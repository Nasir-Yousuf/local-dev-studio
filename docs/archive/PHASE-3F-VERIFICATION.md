# LocalDev Studio — Phase 3F Verification Report

**Date:** 2026-12-28  
**Branch:** `main`  
**Scope:** Stack Readiness, VirtualHost Engine & Cross-Service Integration  
**Toolchain:** `stable-x86_64-pc-windows-msvc` (`rustc 1.99.1`), Visual Studio 2026 MSVC (`14.52.37025`), Windows 11 SDK (`10.0.26100.0`)

---

## 1. Summary of Implemented Milestones

| Milestone | Commit | Summary |
| :--- | :--- | :--- |
| **1. CA Bundle Manager** | `66dbc0a` | `crates/localdev-php/src/ca_bundle.rs`: guided local `cacert.pem` import (size cap 10 MiB, strict X.509 PEM block validation, refuses private keys, optional SHA-256 verification, staging + backup + atomic replace), `curl.cainfo` / `openssl.cafile` wiring into managed `php.ini` with real `php.exe` validation & rollback. Never modifies Windows certificate store. |
| **2. Composer `create-project`** | `dc1dde2` | `ComposerAction::CreateProject` with `ALLOWED_STABILITIES`, version constraint validation, strict target boundary checks (absolute path, no `..`, refuses OS dirs, drive roots, LocalDev internal `<DataRoot>`, and **non-empty** directories), direct shell-free argv generation, `run_composer_action_with_root`. |
| **3. Apache VirtualHost Engine** | `87f1831` | `crates/localdev-apache/src/vhost.rs` + `localdev-core` `VirtualHostDbRow` CRUD (existing V1 `virtual_hosts` table). Strict `ServerName` / `id` / `DocumentRoot` / TS-PHP FastCGI validation, per-vhost logs, `Options -Indexes`, backup, atomic write, real `httpd.exe -t` & `-S` validation with automatic rollback, enable/disable/remove without deleting project files. Zero Windows `hosts` modifications, zero UAC elevation. |
| **4. MySQL User Management IPC & UI** | `f0ea0f6` | Wired `mysql_create_user`, `mysql_grant_database`, `mysql_update_user_password`, `mysql_delete_user` in `src-tauri/src/lib.rs` (loopback-only hosts, DB-scoped privileges without `SUPER`/`FILE`/`*.*`, system accounts/schemas protected, passwords registered with `SecretRedactor` before DDL). Added compact UI controls + confirmation modal in `MysqlManagerSection.tsx`. |
| **5. Process Identity Persistence & Recovery** | `74c10a6` | SQLite Migration V3 (`VACUUM INTO` backup before upgrade) adding `exe_path`, `runtime_id`, `config_path`, `data_dir` on `services` and `exe_path`, `config_path` on `mysql_instances`. Added `ServiceDbRow` CRUD + `crates/localdev-process/src/recovery.rs` (`verify_persisted_identity`, `verify_mysql_recovery_server`). Never trusts PID alone; never attaches to or kills unrelated processes. |
| **6. Cross-Service Orchestrator & Exit Safety** | `89a9ba3` | `src-tauri/src/orchestrator.rs` with operation lock (`tokio::sync::Mutex<()>`), ordered Start All (`MySQL -> verify SQL/datadir -> Apache -> verify HTTP /__localdev_health`), ordered Stop All (`Apache graceful -> verify -> MySQL graceful -> verify port release`; **never force-kills MySQL**), window-close `CloseRequested` interception emitting `localdev://exit-requested` with **Stop All & Quit**, **Leave Running & Quit**, or **Cancel**. |
| **7. Frontend Integration** | `e7fde75` | Removed stale `"v0.1.0 · Phase 1 Foundation"` and `"Phase 3"` labels in `src/App.tsx`. Added compact Dashboard **Managed Stack Status** card (`Start All`/`Stop All`, live states/ports/PIDs, step report), Exit Safety modal, CA Bundle UI in `PhpManagerSection.tsx`, VirtualHost UI in `ApacheManagerSection.tsx`, and Create Project UI in `ComposerManagerSection.tsx`. |
| **8. Cross-Service Integration & Security Test** | `f062f11` | `src-tauri/tests/cross_service.rs`: isolated temp `DataRoot`, free ephemeral loopback ports, end-to-end CA bundle + PHP wiring, Composer `create-project` guardrails, Apache VirtualHost HTTP serving, real MySQL 8.4.3 + Apache 2.4.71 ordered Start/Stop, live identity recovery & PID-reuse rejection, canary password scan across ALL logs (0 leaks), and Windows `PATH` invariance. |

---

## 2. Verification Results

| Check | Result |
| :--- | :--- |
| `cargo fmt --all -- --check` | **Passed** |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed (0 warnings)** |
| `cargo test --workspace` | **117 passed, 0 failed, 0 ignored** |
| `npm run typecheck` (`tsc --noEmit`) | **Passed (0 errors)** |
| `npm test -- --run` (Vitest) | **9/9 passed** |
| `npm run build` (Vite production) | **Passed** (`dist/assets/index-g4RF_B5p.js` 356.15 kB, `index-icaYwH5g.css` 26.38 kB) |
| `cargo build --release -p localdev-studio` | **Passed** (2m 11s, `target\release\localdev-studio.exe` — 21.06 MB / 22,086,144 bytes) |

### Per-Suite Rust Test Breakdown (117 Passed, 0 Failed, 0 Ignored)

- `localdev-core`: **18 passed** (incl. V1→V3 migration with `VACUUM INTO` backup, `VirtualHostDbRow` & `ServiceDbRow` CRUD)
- `localdev-win`: **13 passed**
- `localdev-process`: **9 unit + 11 `real_process` + 2 `recovery` = 22 passed**
- `localdev-runtime`: **3 unit + 10 `runtime_import` = 13 passed**
- `localdev-php`: **3 `ca_bundle` + 6 `php_manager` = 9 passed** (incl. real `php.exe -c` reading `curl.cainfo`/`openssl.cafile` + invalid extension rollback)
- `localdev-composer`: **14 passed** (incl. `create-project` guardrails & real host Composer `2.8.12`/`2.10.3`)
- `localdev-apache`: **9 `apache_manager` + 3 `vhost` = 12 passed** (incl. real Apache `2.4.71` multi-vhost `httpd.exe -t/-S`, `Host:` HTTP routing, disable/rollback, safe removal)
- `localdev-mysql`: **9 passed** (incl. real MySQL `8.4.3` restricted-user connection proving access to granted DB & denial on `mysql.user` / global `CREATE DATABASE`, plus password rotation & UTF-8 backup/restore)
- `localdev-studio`: **4 `orchestrator` unit + 3 `cross_service` = 7 passed, 0 ignored** (incl. live `Apache 2.4.71 VS18 → mod_fcgid 2.3.10 VS18 → PHP 8.4.29 NTS → HTTP` + 6 FastCGI failure/safety checks)

---

## 3. Bugs Caught & Fixed During Verification

1. **CA bundle minimal `php.ini` test (`crates/localdev-php/tests/ca_bundle.rs`):** `ini_get('curl.cainfo')` returns empty when `extension=curl` / `extension=openssl` are not loaded; updated test to load those extensions when DLLs exist and assert both `get_cfg_var` and `ini_get`.
2. **MySQL 8.4 loopback TLS socket reset on `COM_QUIT`:** `app_conn.disconnect().await.unwrap()` panicked with WinError `10054` (`ConnectionReset`) after all privilege-boundary assertions passed; updated test disconnects to `let _ = ...disconnect().await;` matching `src-tauri/src/lib.rs`.
3. **Orchestrator `ProcessSummary` / `ProcessManager` / `list_listening_tcp_ports` API mismatches:** Fixed `summary.identity.as_ref().map(|i| i.pid)`, `list_summaries()`, and closure borrow splitting before committing Milestone 6.

4. **Default `<VirtualHost>` hijack under Apache 2.4 (`crates/localdev-apache/src/config.rs`, commit `fbbe6b8`):** Caught during the first live FastCGI run — adding a user `<VirtualHost>` caused Apache to route `Host: localhost` to the first user vhost (`404 Not Found` on `/fcgi_check.php`). Fixed by emitting an explicit default `<VirtualHost *:{port}>` ahead of `IncludeOptional "{vhosts_dir}/*.conf"`.

---

## 4. Verified Live PHP 8.4.29 NTS x64 + `mod_fcgid` FastCGI HTTP Test (PASSED)

Commit **`c26681a`** replaced the pending `#[ignore]` stub in `src-tauri/tests/cross_service.rs` with two real tests: **`real_apache_mod_fcgid_php_nts_http_execution`** and **`fastcgi_failure_and_safety_checks`**.

### Approved Binaries Used

| Component | Source / Path | Version / Integrity | License & Notes |
| :--- | :--- | :--- | :--- |
| **PHP 8.4.29 NTS x64** | `https://windows.php.net/downloads/releases/php-8.4.29-nts-Win32-vs17-x64.zip` (retained in `C:\LocalDev\cache\`) | `35,367,230` bytes, SHA-256 `ed349675f2a8d34dd19867285465ee594e24157c4969c1fe7538366892f0eaa6` (verified match) | **PHP License v3.01**, VS17 NTS x64 |
| **Apache 2.4.71 VS18 x64** | `C:\laragon\bin\apache\httpd-2.4.71-261112-Win64-VS18\bin\httpd.exe` (strictly read-only) | SHA-256 `4708BC74F2B394CCC16E8BE65DB9557197F2256ACF96F2405839AAE6DEA992FE` (identical before & after) | **Apache License 2.0** (Apache Lounge VS18) |
| **`mod_fcgid` 2.3.10 VS18 x64** | `C:\laragon\etc\apache2\modules\mod_fcgid-2.3.10-win64-VS18.so` (strictly read-only) | `72,704` bytes, PE `0x8664`, SHA-256 `AD5197F7D20E9D89CE0CBE3D1EEA37A75453B0836CFE5527E17B4B06696EE398` (identical before & after) | **Apache License 2.0** (VS18) |
| **VC++ Redistributable x64** | Host system (`HKLM:\...\VC\Runtimes\X64`) | `v14.52.37029.00` | Satisfies VS17 & VS18 |

### Verified Assertions
- `localdev-runtime::import_runtime_archive` verified SHA-256 and extracted PHP `8.4.29` NTS x64 into an isolated temp `<DataRoot>`.
- `httpd.exe -t`, `-S`, and `-M` passed with `fcgid_module` loaded (`mod_fcgid/2.3.10-dev`).
- `GET /fcgi_check.php?n=1` returned **`200 OK`**, `SAPI=cgi-fcgi`, `VER=8.4.29`, `ZTS=0`, `MBSTRING=1`, `N=1`, and `INI=` matching the isolated managed `php.ini`.
- Repeated `GET /fcgi_check.php?n=2` succeeded without restarting Apache with live temp-owned `php-cgi.exe` worker confirmed.
- Named VirtualHost `Host: fcgi-vhost.test` (`GET /vhost_check.php`) returned **`200 OK`**, `VHOST_PHP=8.4.29`, `SAPI=cgi-fcgi`.
- Invalid PHP syntax (`GET /syntax_err.php`) returned controlled **`500`** without crashing Apache; follow-up `GET /fcgi_check.php?n=3` returned **`200 OK`**.
- Graceful Win32 `ap<pid>_shutdown` stop exited cleanly with **0 surviving `httpd.exe` or `php-cgi.exe` orphans**.
- Failure & safety checks passed: TS PHP rejection, missing `php-cgi.exe`, invalid PHP exe, missing/non-PE `mod_fcgid.so`, invalid FastCGI directive rejected by `httpd.exe -t`, and port conflict leaving external listener intact.
- Windows `PATH` and both Laragon binaries remained untouched byte-for-byte.

### Known Limitations
- Multi-PHP concurrent routing (two different NTS PHP versions on two VirtualHosts simultaneously) was not tested because only PHP `8.4.29` NTS was approved.
- Only `mod_fcgid 2.3.10` VS18 with Apache `2.4.71` VS18 and PHP `8.4.29` NTS VS17 was tested in this live chain (no claim made for untested combinations).
- On Windows `mpm_winnt` graceful exit, `mod_fcgid` logs a shutdown timeout notice before forcefully ending its own `php-cgi.exe` child after ~8s — clean exit completes with 0 orphans.

---

## 5. Known Limitations & Safety Confirmations

- **No unapproved downloads/installs:** Zero PHP, Apache, MySQL, Composer, or certificate binaries were downloaded.
- **Host environment untouched:** XAMPP, Laragon, Windows `PATH`, Windows `hosts` file, Windows certificate store, and real user projects were never modified.
- **No UAC elevation:** All Phase 3F operations run unelevated as a standard user. Elevated `hosts` management is deferred to **Phase 4**.
- **Laravel project orchestration (`.env` editor, Artisan runner, DB-link wizard):** Deferred to **Phase 5**.
- **Local HTTPS / self-signed Root CA:** Deferred beyond v1.0.
