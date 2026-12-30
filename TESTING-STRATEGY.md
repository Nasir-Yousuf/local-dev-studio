# LocalDev Studio — Testing Strategy

**Document Status:** Draft v1.0 (Initial Planning Phase — Pending Review)  
**Date:** 2026-12-28

> **Guiding Rule:** Mocks are valuable for fast unit tests, **but they never replace real-binary integration tests on Windows**. LocalDev Studio cannot ship a release until real PHP, MySQL, Apache, Composer, and Laravel tests pass end-to-end.

---

## 1. Test Pyramid

```mermaid
flowchart TB
    E2E["Upgrade, Uninstall & Data-Preservation QA\n(Windows Sandbox / Clean VM Matrix)"]
    INT["Real-Binary Integration Tests\n(Real PHP, Apache+mod_fcgid, MySQL, Composer, Laravel\non Ephemeral Loopback Ports)"]
    CONTRACT["Tauri IPC Contract & Security Negative Tests\n(deny_unknown_fields, Validation, Redaction, Helper Fuzzing)"]
    UNIT["Fast Rust & Frontend Unit Tests\n(Parsers, Config Generators, State Machines, SQLite, Zip Slip)"]

    UNIT --> CONTRACT --> INT --> E2E
```

---

## 2. Test Layers & Coverage Plan

### Layer 1: Rust Unit Tests (Run on Every Commit)
Located alongside each crate (`#[cfg(test)]`) — zero external binaries or network required:
- **`localdev-core`:** SQLite migrations (fresh + upgrade from previous schema), `VACUUM INTO` pre-migration backup, secret redaction regexes + registered-secret scrubbing, path boundary guards.
- **`localdev-php`:** `php.ini` parser/editor preserving comments/ordering/blank lines, extension toggling (missing `.dll` rejected cleanly), Laravel 12/13 extension matrix validation.
- **`localdev-apache`:** VirtualHost template rendering (spaces in path, forward slashes, `FcgidMaxRequestsPerProcess <= PHP_FCGI_MAX_REQUESTS`), error log diagnostic parser (`AH00526`, `AH00072`, missing DLL, `ExecCGI`).
- **`localdev-mysql`:** `my.ini` generator/merger, initialization guard (rejects non-empty directory, hidden file, existing `ibdata1`, existing `.localdev-instance.json`), LTS version-mismatch & stepping-stone guard (`8.0 → 9.7` blocked), `--defaults-extra-file` writer & RAII cleanup.
- **`localdev-domains`:** Strict `.test` domain validator (accepts `app.test`, `my-app.test`; rejects `app.dev`, `app.com`, `localhost`, wildcards, CRLF, spaces), `hosts` file parser preserving arbitrary user entries/encoding/line endings, malformed marker refusal, exact diff builder.
- **`localdev-runtime`:** SHA-256/SHA-384 verifier, Zip Slip (`..\`, absolute path, symlink, NTFS ADS `:`, reserved names `CON`/`NUL`), zip-bomb limit enforcement, atomic staging promotion rollback.
- **`localdev-laravel`:** `.env` line-preserving reader/writer (quoted values, comments, duplicate keys, empty values), Composer/Artisan typed arg builders rejecting injection strings.
- **`localdev-helper`:** Negative/fuzz tests on JSON request validation (unknown fields, expired nonce, > 64 KB payload, non-loopback IP, non-`.test` domain, > 500 entries).

### Layer 2: Process Management & Win32 Tests
Can run in CI/dev using small deterministic Rust test-fixture executables (`tests/fixtures/`):
- `CREATE_NO_WINDOW` spawning without console flash.
- Graceful shutdown path vs timeout transition (`StopTimeout`) without force-kill.
- Crash detection within 2 s when child exits unexpectedly with non-zero code.
- Cancellation token cancels a multi-process task tree via Job Object (`KILL_ON_JOB_CLOSE`).
- Stale PID recycling protection (mismatched process start time / image path refuses to signal).
- Port conflict detection using a real bound `TcpListener` on an ephemeral port (and testing `ExternalConflict` state transition).
- Owner-only NTFS DACL verification on temporary `.cnf` files.
- Single-instance lock prevents two LocalDev Studio controllers from racing.

### Layer 3: Tauri 2 IPC Contract & Frontend Tests
- Verify every Tauri command rejects malformed/unknown JSON fields with typed `ApiError` (no panics, no secret leaks).
- Verify TypeScript API client types stay synchronized with Rust DTOs.
- Vitest + React Testing Library for critical UI safety flows:
  - Hosts diff confirmation modal (apply disabled until confirmed).
  - MySQL drop DB typed confirmation.
  - Service status indicator rendering for all 8 states.
  - Secret masking in `.env` editor and log viewer.
  - Error remediation display.

### Layer 4: Real-Binary Integration Tests (`cargo test --features real-integration`)
Run on a developer workstation or dedicated Windows CI runner using **real extracted runtimes** placed in an isolated temp `<DataRoot>` (e.g., `D:\localdev-test-root\<uuid>\`) and **ephemeral non-conflicting ports** (e.g., `18080`, `13306`):

| Test Scenario | Real Binaries Used | Key Assertions |
| :--- | :--- | :--- |
| **PHP Verification** | Real PHP 8.3 & 8.4 NTS | `php -v`, `php-cgi -v`, toggle `ext-intl` on/off, verify `php -m`, test CA bundle HTTPS fetch |
| **Apache + Multi-PHP** | Real Apache 2.4 + `mod_fcgid` + PHP 8.3 & 8.4 NTS | `httpd -t` passes; start via LocalDev; serve two vhosts concurrently; verify response returns `8.3.x` and `8.4.x` respectively; graceful `ap<pid>_shutdown` leaves zero orphaned `php-cgi.exe` |
| **Apache Preflight Rollback** | Real Apache 2.4 | Inject invalid directive → apply fails `httpd -t` → previous valid config restored automatically & service stays healthy |
| **MySQL Lifecycle & Safety** | Real MySQL 8.4 LTS | Init into empty dir succeeds; **re-init same dir fails hard**; start waits for `SELECT 1` + `@@datadir` match; graceful `mysqladmin shutdown` exits 0 with zero crash recovery lines in `mysqld.err` |
| **MySQL Backup & Restore** | Real MySQL 8.4 LTS + `mysqldump` | Seed tables, UTF-8 `utf8mb4` emojis, triggers, routines → backup → verify SHA-256 → drop/alter table → restore (assert auto pre-restore backup created!) → verify byte-exact data match |
| **MySQL Crash Recovery** | Real MySQL 8.4 LTS (disposable test dir!) | Start → insert committed rows → simulate abrupt crash → relaunch LocalDev → verify InnoDB auto-recovery completes & committed rows intact |
| **Composer Isolation** | Real Composer PHAR + PHP 8.4 NTS | Install/verify PHAR via SHA-384 + `.sig`; confirm Composer runs under *managed* PHP, **not** ambient `c:\xampp\php\php.exe` |
| **Laravel E2E** | Real PHP 8.4 + Composer + MySQL 8.4 + Apache | `create-project` Laravel → provision DB + least-privilege user → update `.env` → `key:generate` → `migrate` → hit Apache vhost URL → confirm `HTTP 200` + DB connectivity |
| **Port Conflict Coexistence** | Real Apache/MySQL or dummy listeners on `80`/`3306` | Matches current dev workstation (Laragon on `80`/`3306`!): detect conflicts accurately, switch LocalDev to alternate ports, serve successfully without touching external processes |
| **Credential Non-Leakage** | All above | Run full lifecycle with a unique canary password (`CANARY_SECRET_98765`), then scan ALL logs, task logs, SQLite DB, and diagnostic export ZIP → assert **0 occurrences** |

### Layer 5: Windows Permissions, UAC & Hosts Tests
Executed interactively or on a dedicated Windows Sandbox / VM checklist:
- Standard (unelevated) user can install runtimes, start/stop Apache & MySQL, create Laravel projects, and back up/restore DBs with **zero UAC prompts**.
- `hosts` apply triggers **exactly one** UAC prompt for `localdev-helper.exe`, updates only the managed block, preserves custom entries above/below, creates a backup, and flushes DNS (`ping myapp.test` resolves to `127.0.0.1`).
- Cancelling the UAC prompt leaves `hosts` untouched and surfaces a clean non-fatal error.
- Running `localdev-helper.exe` with tampered payload fails closed without modifying `hosts`.
- Path containing spaces (e.g., `C:\Users\Test User\Projects\My App`) works end-to-end with Apache vhost, Composer, and Artisan.

### Layer 6: Upgrade, Uninstall & Data-Preservation Tests (Release Gate!)
Executed in **Windows Sandbox** or clean Windows 10/11 VM before every beta/stable release:
1. Install LocalDev Studio `vN`.
2. Install PHP, Apache, MySQL, Composer; create a Laravel project with sample DB rows; create a backup; add a custom `config\apache\custom\user.conf`.
3. **Upgrade test:** Install `v(N+1)` directly over `vN`. Verify:
   - App opens cleanly; SQLite backup `metadata.sqlite.vN.bak` exists.
   - All projects, DB rows, custom configs, and backups are intact.
   - Apache and MySQL start and serve the existing Laravel project immediately.
4. **Uninstall test (unchecked app data):** Uninstall via Windows Settings. Verify `<DataRoot>` (projects, DBs, configs, backups, runtimes) is **100% intact**.
5. **Uninstall test (CHECKED *"Delete application data"*):** Reinstall, then uninstall checking *"Delete application data"*. Verify `%LOCALAPPDATA%\LocalDevStudio\` may be removed, while **`<DataRoot>` is still 100% intact!**
6. **Metadata loss recovery test:** Delete `metadata.sqlite` and run **Rescan Data Root** — confirm runtimes, MySQL instances, and backups are safely rediscovered.

---

## 3. Continuous Integration (CI) Matrix

| Pipeline | Trigger | OS | Checks |
| :--- | :--- | :--- | :--- |
| **Fast PR CI** | Every PR / push | `windows-latest` (MSVC) | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, Rust unit tests, `npm run typecheck`, `npm run lint`, Vitest, `npm run build` |
| **Security CI** | Weekly + PR touching `Cargo.toml` | `windows-latest` | `cargo audit`, `cargo deny check`, npm audit |
| **Integration CI** | Nightly / Release branch | `windows-latest` | Real-binary integration suite (cached test runtimes or official download in CI cache) |
| **Installer & QA Gate** | Pre-release tags | Windows 10 + 11 VM / Sandbox | Signed NSIS build, upgrade/uninstall matrix, UAC hosts test, manual Laragon-coexistence smoke test |

---

## 4. Test Data Safety Rules

- Integration tests **never** touch `C:\laragon\`, `C:\xampp\`, `C:\LocalDev\`, or `%WINDIR%\System32\drivers\etc\hosts` (except explicit VM/Sandbox Layer 5 tests).
- All automated tests use unique temporary directories under the system temp folder (or configured `LOCALDEV_TEST_ROOT`) and high ephemeral loopback ports.
- Any test verifying crash recovery runs strictly on a disposable test-created MySQL data directory.

## 5. Toolchain Verification Policy (GNU vs. MSVC)

- Initial pure-crate unit and Win32 tests for `localdev-core` and `localdev-win` were run on `stable-x86_64-pc-windows-gnu` while Visual Studio C++ Build Tools were absent on the workstation. **GNU-only runs are historical/logic verification only.**
- **Native Tauri 2 build, launch, single-instance, CSP, and live IPC verification MUST run on `stable-x86_64-pc-windows-msvc`** (now active and verified — see [PHASE-1-VERIFICATION.md](./docs/archive/PHASE-1-VERIFICATION.md) and [PHASE-2-VERIFICATION.md](./docs/archive/PHASE-2-VERIFICATION.md)).
- **Real child-process integration tests** in `crates/localdev-process/tests/real_process.rs` (using `tests/fixture/main.rs`) verify startup, redaction, graceful shutdown, timeout force-kill vs MySQL-safe preserve, crash detection, bounded restarts, TCP/HTTP probes, port conflicts, Job Object grandchild cleanup, and cancellation — all 11 passing under MSVC.
- **Real archive security & import integration tests** in `crates/localdev-runtime/tests/runtime_import.rs` verify valid ZIP/PHAR import, magic bytes, SHA-256/SHA-384 match & mismatch refusal, unverified opt-in gate, Zip Slip / absolute / drive / NTFS ADS / reserved device / real POSIX symlink / case-duplicate rejection, zip-bomb & size/count limits, cancellation cleanup, interrupted-import recovery, disk marker rediscovery, safe removal refusal for external/unmarked dirs, and read-only Downloads detection — all 10 passing under MSVC.
- **Real PHP integration tests** in `crates/localdev-php/tests/php_manager.rs` verify line-preserving `php.ini` editing (comments/CRLF/allow-list/CRLF injection rejection), template non-overwrite, external `php.ini` refusal, `PATH` preservation, real `php.exe` probing (version, TS vs NTS, arch, Laravel extensions), PE DLL architecture & directory boundary checks, backup creation, and automatic rollback on invalid extension (which caught a real `-n` ignoring `-c` bug!). All 6 passing under MSVC.
- **Real Composer integration tests** in `crates/localdev-composer/tests/composer_manager.rs` verify version parsing, PHAR magic validation, SHA-384 verification (match/mismatch/unverified), honest signature reporting (no invented keys), package/project-dir validation, shell-free argv/env isolation, managed config validation & backup, read-only external detection (`ComposerSetup` `2.8.12`, `Laragon` `2.10.3`), probing across real host PHP `8.2.12` & `8.3.37`, isolated install/duplicate rejection/version switching, real `composer --version`, `composer validate` on a disposable project, `composer diagnose`, cancellation, `PATH` preservation, and real OpenSSL SHA-384 `SIG_OK`/`SIG_INVALID` verification using an ephemeral test key. All 12 passing under MSVC (caught a real Windows `\\?\` verbatim-path rejection in `php.exe`!).
- **Real Apache integration tests** in `crates/localdev-apache/tests/apache_manager.rs` verify version/`-V`/`-M` parsing, line-preserving directive edits, document-root boundary guards (blocking `<DataRoot>`, internal dirs, drive roots, OS dirs), `fcgid.conf` parity (`FcgidMaxRequestsPerProcess == PHP_FCGI_MAX_REQUESTS`) & `PHPRC`, secret-redacted invalid-UTF-8-safe bounded log tailing, read-only host detection (Laragon Apache `2.4.71` VS18 & XAMPP Apache `2.4.58` VS17), PE x64 module checks, **strict refusal of host Thread-Safe (TS) PHP for FastCGI**, real `httpd.exe -t/-S/-M` validation, invalid-syntax rejection, timestamped config backups, non-destructive port conflict detection, real startup → HTTP `GET /__localdev_health` (`Healthy`) → static `GET /` (`200 OK`, no `phpinfo`) → safe reload → graceful Win32 `ap<pid>_shutdown` event stop (`0` surviving child processes, port released) → real `access.log` capture → `PATH` untouched. All 9 passing under MSVC. *(End-to-end HTTP PHP FastCGI execution remains pending user-approved PHP NTS x64 download.)*
- **Real MySQL 8.4.3 integration tests** in `crates/localdev-mysql/tests/mysql_manager.rs` verify read-only host classification (Laragon MySQL `8.4.3` LTS vs XAMPP `10.4.32-MariaDB`), minimal init config (`basedir`/`datadir`/`tmpdir` only), isolated `my.ini` + real `mysqld.exe --validate-config` + backup + invalid-option rejection, safe one-time `--initialize`, non-empty & interrupted-init guards, LTS series mismatch guard, non-force-kill `ProcessSpec`, owner-only NTFS `SecureTempFile` (`--defaults-extra-file`), expired root password rotation via stdin, auth failure handling, real **`mysql_async 0.37.1` TLS** connection + `SELECT 1, @@version, @@datadir` identity check, DB/table/user creation, restricted-user privilege-boundary check (`app_user` can query granted DB, cannot read `mysql.user` or `CREATE DATABASE`), password rotation check, system DB drop refusal, real `mysqldump.exe` logical backup (SHA-256 + `-- Dump completed on`), drop + restore of UTF-8 emoji (`🚀`) data, tampered-backup SHA-256 rejection, graceful `mysqladmin.exe shutdown` (`Stopped`, port released — caught real `Healthy -> Stopped` transition bug in `localdev-process`!), zero canary password leakage, and `PATH` invariance. All 9 passing under MSVC.
- **Phase 3F cross-service integration & security tests** (`crates/localdev-php/tests/ca_bundle.rs`, `crates/localdev-composer/tests/composer_manager.rs`, `crates/localdev-apache/tests/vhost.rs`, `crates/localdev-process/tests/recovery.rs`, and `src-tauri/tests/cross_service.rs`) verify CA bundle PEM/SHA-256 import & real `php.exe -c` wiring with rollback, `create-project` non-empty/`<DataRoot>` refusal, multi-VirtualHost `httpd.exe -t/-S` & HTTP `Host:` routing & rollback, process identity recovery & PID-reuse rejection & MySQL `@@datadir` checks, ordered stack orchestration (`MySQL -> Apache` start, `Apache -> MySQL` graceful stop), canary password scan across ALL log directories (0 leaks), **live `Apache 2.4.71 VS18 → mod_fcgid 2.3.10 VS18 → PHP 8.4.29 NTS → HTTP` execution** (repeated requests without restart, VirtualHost routing, controlled `500` on syntax error + recovery, zero orphaned `php-cgi.exe`), 6 FastCGI failure/safety checks, Laragon SHA-256 integrity invariance, and `PATH` invariance (**117 total Rust tests passed, 0 failed, 0 ignored**).
- **Phase 4 Local Domain Manager & Helper automated tests** (`crates/localdev-domains/tests/{domains_m1.rs, apply_m3.rs, m4_client.rs}`, `src-tauri/tests/domains_integration.rs`) verify strict RFC 2606 `.test` validation, loopback IP allow-list, lossless BOM/CRLF/LF/legacy-ANSI `hosts` parsing & idempotency, malformed-marker refusal, external conflict detection, `HelperRequest` schema/expiry/unknown-field/cap rejection, TOCTOU hash mismatch refusal, sibling backup + atomic temp-file apply/removal, DNS flush warning tolerance, stale helper IPC cleanup, backup SHA-256 tampering rejection, full domain state machine (`Active`/`VhostOnly`/`Disabled`/`Conflict`/`Drifted`/`Error`), unconfirmed apply refusal, real `localdev-helper.exe --version` & invalid-argv rejection, and untouched real `hosts` file (**131 total Rust tests passed, 0 failed, 1 explicitly gated under `OQ-4.4`; 11/11 Vitest**).
- Do not mark a desktop phase complete based solely on mocked tests or GNU-only compilation.
