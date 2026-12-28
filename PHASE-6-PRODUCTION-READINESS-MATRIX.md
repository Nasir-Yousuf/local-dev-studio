# LocalDev Studio — Phase 6 Production Readiness Matrix

**Date:** 2026-12-29  
**Baseline:** `main` @ `125b3c8` (clean tree) — Assessment only, zero source changes.  
**Full Findings & Roadmap:** [PHASE-6-ROADMAP-ASSESSMENT.md](./PHASE-6-ROADMAP-ASSESSMENT.md)

**Legend — Status:**  
- **I+T** = Implemented and tested (unit/integration)  
- **I+PT** = Implemented, partially tested  
- **I+KL** = Implemented with known limitations/defects  
- **D-NI** = Designed in docs, not implemented  
- **NI** = Not implemented  

**Legend — Production Importance:** `Blocker` | `Critical` | `High` | `Medium` | `Low`

| Capability | Status | Test Evidence | Remaining Production Gaps | Importance |
| :--- | :---: | :--- | :--- | :---: |
| **Core storage layout & `<DataRoot>\projects` boundary** | **I+KL** | `localdev-core` 24/24 incl. `mklink /J` junction test | `resolve_candidate_path`/`ensure_within` dangling-symlink bypass (**HIGH-3**); `settings_update` accepts arbitrary `data_root` (**HIGH-18**) | **Critical** |
| **SQLite metadata & Migrations V1–V5** | **I+KL** | V1→V5 & V4→V5 rollback tests in `db.rs` | `backup_to` deletes old backup before `VACUUM INTO` (**HIGH-8**); `mysql_instances` omits `exe_path`/`config_path` (**HIGH-9**); no corruption/relocation recovery; missing indexes; no V2/V3→V5 tests | **High** |
| **Windows Credential Manager** | **I+KL** | Real Win32 round-trip (`credentials.rs:104`) | `from_raw_parts` null-pointer UB (**HIGH-2**); non-volatile `.fill(0)`; missing 2,560-byte limit check | **High** |
| **Secret redaction engine** | **I+KL** | Unit tests in `redaction.rs` & M6 canary scan | JSON-escaped `\"` bypass, tab after `:`, case-sensitivity, `-p`/`--password <val>`, URL userinfo, poisoned `RwLock`, chunk-split buffers (**HIGH-10**) | **High** |
| **Structured logging & diagnostics** | **I+KL** | `logging.rs` unit tests | `localdev_studio_lib=debug` target mismatch; logs before `init_logging()` & `single_instance`; no retention/size cap/ACL; no diagnostic `.zip` bundle | **Medium** |
| **Port conflict detection** | **I+KL** | Live `TcpListener` test (`ports.rs:292`) | Unaligned `Vec<u8>` cast UB (**HIGH-1**); no retry loop; preflight ignores bind address; no IPv6/long-path test | **High** |
| **`SecureTempFile` (owner-only DACL)** | **I+PT** | Creation/byte/cleanup test | DACL **never inspected** in tests; TOCTOU on `Drop` reopen (**HIGH-4**); breaks OTS admin UAC; zeros only first 64 KiB | **High** |
| **Process supervision & Job Objects** | **I+KL** | 22 tests (`real_process.rs` 11, `recovery.rs` 2, `process.rs` `ping.exe`) | Timed-out MySQL left unmonitored & `Failed` allowing duplicate `start()` (**HIGH-6**); force-kill failure reports `Stopped` (**HIGH-7**); `GracefulCommand` unawaited; `JobObject` warn-only; `is_pid_alive` treats `ACCESS_DENIED` as dead; unbounded line read; no `reattach()` | **Critical** |
| **Cross-service stack orchestrator & quit** | **I+KL** | `cross_service.rs` 3/3 | `stack_get_status` runs active TCP/TLS probes & DB writes (**HIGH-20**); ignores `active_mysql_instance_id` & misses 2nd MySQL on quit (**HIGH-21**); individual starts skip PID persistence (**HIGH-22**); `CloseRequested` calls `block_on` on UI thread | **High** |
| **Runtime archive import & staging** | **I+KL** | `localdev-runtime` 13/13 (Zip Slip/bomb fixtures) | Verify→stage TOCTOU (**HIGH-11**); header-based zip-bomb ratio; no Unicode/long-path/staging reparse checks; GPG/OpenSSL signatures unimplemented | **High** |
| **PHP manager & CA bundle** | **I+KL** | `localdev-php` 9/9 | CA import TOCTOU (**HIGH-11**); `wire_ca_bundle` skips boundary/reparse/size; discovery/CLI skip `-c <managed_ini>`; `ini.rs` section/dedup & fixed `.tmp`; PE checks arch only | **High** |
| **Composer manager & `create-project`** | **I+KL** | `localdev-composer` 15/15 (incl. Job Object grandchild cancel) | PHAR verify→stage TOCTOU (**HIGH-11**); `COMPOSER_HOME/config.json` schema collision (**HIGH-13**); `env_clear()` omits `git`/certs; `validate_project_dir` skips reparse/`Users`; no `--no-scripts` opt-in | **High** |
| **Apache manager, VirtualHosts & FastCGI** | **I+KL** | 14/14 + M6 E2E (real `2.4.71 VS18` `200`/`403`) | Case-sensitive `/.ENV`, missing `.user.ini`, trailing-`.`/space/`::$DATA`, `AllowOverride All`, `FollowSymLinks`, missing `.php0`-`.php9`/`.PHP` `FcgidWrapper` (**HIGH-12**); `PHPRC` collision vs `fcgid.conf`; hardcoded `1000`; `apache_restart` ignores stop error | **Critical** |
| **MySQL 8.4 manager, users & privileges** | **I+KL** | `localdev-mysql` 10/10 + M3 real `8.4.3` | **Unescaped `_` wildcard in `GRANT ON db.*` causes cross-DB bleed (CRIT-2)**; missing `root` guard in `grant`/`update_password`; TLS validation disabled & auth before `@@datadir` (**HIGH-14**); failed init secret leak; corrupted marker bypassed | **Blocker** |
| **MySQL backup & restore** | **I+KL** | Real `8.4.3` round-trip in `mysql_manager.rs` | Plaintext `.sql` ACLs, zero retention, no timeouts, unbounded stderr/stdout, non-InnoDB consistency, mid-way restore corruption, optional pre-restore backup, no `@@datadir` or cancel during restore (**HIGH-15**) | **High** |
| **Elevated helper (`localdev-helper`)** | **I+KL** | **0 unit/CLI tests in crate** | **Unvalidated `--request` & unsafe `fs::write` `.resp` as Admin (CRIT-1)**; transitively links bundled `rusqlite`/SQLite (**HIGH-5**); `SystemRoot` env lookup; no Authenticode check; no nonce ledger; `RemoveManagedHosts` skips safety self-check; BOM line-1 bug | **Blocker** |
| **Local domains & `hosts` diff/apply** | **I+PT** | `localdev-domains` 12/12 + `domains_integration` 3/3 (`OQ-4.4` ignored) | No IPC lock on `domain_apply`/`remove`; caller entries not reconciled vs DB; TOCTOU in `apply.rs` (**HIGH-4**); **`OQ-4.4` real UAC/`hosts` smoke test unexecuted** | **High** |
| **Laravel discovery, compat & logs** | **I+KL** | `localdev-laravel` 11/11 + M6 E2E | `check_artisan_signature` accepts any `#!`; `data_root: None` boundary bypass; `compat.rs` lock/runtime gaps; `logs.rs` `>1 MiB` pagination loop bug | **Medium** |
| **Laravel project creation & Artisan** | **I+PT** | Local fake-composer + real PHP `artisan` | `project_create` blocks inline (no live `TaskDrawer` cancel); unvalidated `req.id` traversal (**HIGH-16**); `artisan` doesn't register `.env` secrets; **live Packagist `create-project` gated** | **High** |
| **Laravel `.env` editor & DB provisioning** | **I+KL** | Unit + M3 real MySQL `8.4.3` | `backup_env_file` path traversal (**HIGH-16**); multiline corruption/leakage, double-escaping, missed `APP_PREVIOUS_KEYS`/`*_PASS`/`DB_URL` (**HIGH-17**); inherits MySQL `_` wildcard (**CRIT-2**); UI `Preview APP_KEY` / `pendingEdits = []` (**HIGH-23**); typing unmasks secrets | **Critical** |
| **Open Folder & Open Terminal helpers** | **I+PT** | Plan, env & junction tests (`projects_integration`) | `project_open_terminal` puts `composer.phar` dir on `PATH` with no shim/`COMPOSER_HOME`; no interactive GUI click-through test | **Medium** |
| **Tauri IPC locks & validation** | **I+KL** | `projects_integration` 3/3, `domains_integration` 3/3 | Missing `stack_op_lock`/`project_lock`/hosts lock (**HIGH-19**); `settings_update` `data_root` (**HIGH-18**); `project_update_runtimes` unvalidated IDs; `confirmed: bool` only gate on non-UAC ops; sync blocking subprocesses | **High** |
| **React UI & accessibility** | **I+KL** | Vitest `18/18`, `tsc --noEmit` 0 errors | `Preview APP_KEY` bug (**HIGH-23**); stale modal/tab state; `mysql_drop_database` skips typed confirm; `refreshAll()` 18-call `Promise.all`; blank `Doctor`/`Settings` when `null`; unexposed `AppSettings`; no `Escape`/focus trap; exit listener race | **High** |
| **Task progress streaming & task logs** | **D-NI** | `TaskRegistry` unit tests | `update_progress()` never called; `localdev://task-progress` never emitted/listened; `<DataRoot>\logs\tasks\` not written | **Medium** |
| **"Rescan Data Root" metadata recovery** | **NI** | None | Documented in `DATA-SAFETY.md`, not yet implemented | **High** |
| **Bundle ID, NSIS hook & Authenticode** | **I+KL / NI** | Release binaries built (unsigned) | Bundle ID still `com.localdevstudio.app`; no NSIS data-preservation hook; no Authenticode signing (Phase 7) | **High** |
| **Dependency / supply-chain hygiene** | **I+PT** | `npm audit`: 0 vulns | `cargo-audit` not installed locally; `windows-sys` ×5, `sha2` ×2, `thiserror` ×2; `THIRD-PARTY-LICENSES.md` drift | **Medium** |
| **Windows 10 22H2 / Win11 clean VM matrix** | **NI** | Single dev machine only | Non-admin, OTS UAC, Unicode/spaces/long paths, Defender/Firewall, sleep/reboot, upgrade/uninstall unverified | **High** |
