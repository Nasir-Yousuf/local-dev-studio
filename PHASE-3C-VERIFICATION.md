# Phase 3C Verification Report — Composer Manager

**Date:** 2026-12-28  
**Branch:** `main`  
**Status:** Complete & Verified (awaiting explicit user approval before Phase 3D)

---

## 1. Implemented Features

Phase 3C introduces `crates/localdev-composer` plus typed Tauri IPC commands and a compact Composer Manager section inside the **Runtimes** view:

- **Core integration (`localdev-core`):**
  - Added `default_composer_runtime_id: Option<String>` to `AppSettings` (defaulted via `#[serde(default)]`).
  - Added `config_composer_dir()` (`<DataRoot>\config\composer\`) and `cache_composer_dir()` (`<DataRoot>\cache\composer\`) to `StoragePaths::ensure_layout()`.
- **Models & official references (`src/model.rs`, `src/error.rs`):**
  - Explicit `ComposerState` enum: `NotInstalled`, `DetectedExternal`, `Downloading`, `Verifying`, `Installed`, `Failed`, `UpdateAvailable`.
  - Typed `ComposerInstallation`, `ComposerExecutionContext`, `ComposerAction` (`version`, `diagnose`, `validate`, `install`, `update`, `require`, `remove`, `dump_autoload`, `clear_cache`), `ComposerExecutionResult`, `ComposerUpdateCheck`, and `ComposerConfigSettings`.
  - Mapped `ComposerError` cleanly to `localdev_core::ApiError` with remediation text and zero secret leakage.
- **Detection & validation (`src/detect.rs`):**
  - `parse_composer_version` for standard Composer 2.x banners.
  - `validate_phar_file` reusing `localdev_runtime::validate_archive_magic` (rejects ZIP, garbage, missing files without executing).
  - `probe_composer_with_php` using an explicit `php.exe` (and optional `-c <php_ini>`) with `CREATE_NO_WINDOW`.
  - Strictly read-only `detect_external_composers` (ComposerSetup, Laragon, `PATH`) and `discover_managed_composers` (SQLite registry).
  - **Bug caught & fixed by real integration test:** `strip_verbatim_path` removes Windows `\\?\` extended-length prefixes before passing paths to `php.exe`, because PHP CLI on Windows fails with `Could not open input file: \\?\C:\...`.
- **Verification (`src/verify.rs`):**
  - `verify_composer_sha384` reusing `localdev_runtime::verify_archive_checksum` (streaming SHA-384, cancellable).
  - `verify_composer_signature` invoking a static inline PHP script (`openssl_verify(..., OPENSSL_ALGO_SHA384)`) with argv paths when a user supplies both `.sig` and an official PEM public key from `https://composer.github.io/pubkeys.html`. Honestly reports `verified: false` when `.sig` or public key is absent — **no invented or embedded keys**.
- **Isolated installation & version selection (`src/install.rs`, `src/selection.rs`):**
  - `install_composer_from_phar`: validates ID, 50 MiB limit, non-existence (never overwrites), PHAR magic, SHA-384 (refuses unverified unless `allow_unverified: true`; always refuses mismatch), optional OpenSSL `.sig`, cancellable staging, real `php.exe --version` probe, `.localdev-runtime.json` marker, atomic `fs::rename`, SQLite `runtimes` row, and staging cleanup on error/cancel.
  - `set_default_composer`: reversible app-scoped selection (Windows `PATH` untouched; previous versions remain intact).
  - `build_execution_context`: reuses Phase 3B's `localdev_php::get_composer_php_context()` / `resolve_and_verify_cli_php()`, refusing execution with `ComposerError::NoPhpSelected` if no PHP runtime is selected.
- **Safe managed configuration (`src/config.rs`):**
  - Isolated `<DataRoot>\config\composer\config.json` (never touches `%APPDATA%\Composer\`).
  - Validates timeout (`10..=1800` s), `preferred_install` (`dist`/`source`/`auto`), rejects embedded credentials (`user:pass@host`), and requires `https://` for extra repositories.
  - Creates timestamped backups in `<DataRoot>\backups\config\composer\` (retains 20), writes atomically via temp file + `sync_all()` + `fs::rename`, and rolls back on failure.
- **Shell-free execution engine (`src/execution.rs`):**
  - Direct argv invocation (`php.exe [-c <ini>] <phar> <args> --no-interaction --no-ansi`) — zero `cmd.exe /c`, zero PowerShell interpolation.
  - `validate_package_spec` rejects leading flags, shell metacharacters, uppercase names, and malformed constraints.
  - `validate_project_dir` blocks relative paths, Windows drive roots, `C:\Windows`, `C:\Program Files`, and `C:\ProgramData`, and requires `composer.json` for project-scoped commands.
  - Controlled environment (`COMPOSER_HOME`, `COMPOSER_CACHE_DIR`, `COMPOSER_NO_INTERACTION=1`, `COMPOSER_ALLOW_SUPERUSER=0`, `COMPOSER_PROCESS_TIMEOUT`).
  - Timeout enforcement, `CancellationToken` abort, bounded capture (500 lines / 4096 bytes per line), and `SecretRedactor` scrubbing.
- **Tauri IPC & compact UI:**
  - Added typed IPC commands in `src-tauri/src/lib.rs`: `composer_list_installations`, `composer_install_phar`, `composer_set_default`, `composer_read_config`, `composer_update_config`, `composer_run_action`.
  - Allow-listed `OFFICIAL_COMPOSER_HOME_URL`, `OFFICIAL_COMPOSER_DOWNLOAD_URL`, and `OFFICIAL_COMPOSER_PUBKEYS_URL` in `ALLOWED_EXTERNAL_URLS`.
  - Added `src/features/runtimes/ComposerManagerSection.tsx` inside the **Runtimes** tab with status/version/verification/active badges, read-only external Composer badges, local PHAR import form, managed config drawer, global checks (`--version`, `diagnose`, `clear-cache`), explicit project folder picker (`@tauri-apps/plugin-dialog`), confirmation dialog gating for all project-modifying commands (`install`, `update`, `dump-autoload`, `require`, `remove`), and bounded execution output viewer.

---

## 2. Official Sources & Licensing Findings

| Item | Official Reference | License / Note |
| :--- | :--- | :--- |
| Composer Home | `https://getcomposer.org/` | MIT License (separate from LocalDev Studio's MIT license) |
| Official Downloads | `https://getcomposer.org/download/` | Standalone `composer.phar` (no scraping/hotlinking implemented) |
| Installer SHA-384 | `https://composer.github.io/installer.sig` | Distinct from cryptographic signature verification |
| Official Public Keys | `https://composer.github.io/pubkeys.html` | User-supplied PEM keys (`keys.dev.pub` / `keys.tags.pub`); none invented or hardcoded |

No Composer binary or PHAR was downloaded from the internet during Phase 3C.

---

## 3. Checksum vs. Signature Verification Status

- **SHA-384 checksum verification:** Fully implemented and verified against real PHAR files (accepts match, rejects mismatch even when `allow_unverified: true`, refuses missing digest unless user explicitly opts in).
- **OpenSSL detached `.sig` verification:** Fully implemented via `openssl_verify(..., OPENSSL_ALGO_SHA384)` using the selected `php.exe` and a user-supplied official PEM public key. Tested end-to-end against real host PHP OpenSSL with an **ephemeral synthetic RSA keypair** (proving both `SIG_OK` and `SIG_INVALID` paths). **Limitation:** Because no network download was performed without approval, verification against Composer's live official key (`composer.github.io/pubkeys.html`) has not yet been executed.

---

## 4. Actual Verification Results

### Rust Workspace (`stable-x86_64-pc-windows-msvc`)
- `cargo fmt --all -- --check`: **PASS**
- `cargo test --workspace`: **79 passed, 0 failed, 0 ignored**
  - `localdev-composer`: **12 passed, 0 failed** (`tests/composer_manager.rs`)
  - `localdev-core`: **18 passed, 0 failed**
  - `localdev-php`: **6 passed, 0 failed** (`tests/php_manager.rs`)
  - `localdev-process`: **9 unit + 11 real-process integration = 20 passed, 0 failed**
  - `localdev-runtime`: **3 unit + 10 real-archive integration = 13 passed, 0 failed**
  - `localdev-win`: **10 passed, 0 failed**
  - `localdev-studio`: **0 tests** (compiles cleanly)
- `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 warnings)**
- `cargo build --release -p localdev-studio`: **PASS** (4m 18s)

### Real Executable Integration Coverage (Strictly Read-Only on Host Installs)
Verified in `crates/localdev-composer/tests/composer_manager.rs` using disposable temporary directories (`DataRoot`, `COMPOSER_HOME`, `COMPOSER_CACHE_DIR`, and temp project with `composer.json`):
- Detected host external PHARs read-only:
  - `C:\ProgramData\ComposerSetup\bin\composer.phar` (Composer `2.8.12`)
  - `C:\laragon\bin\composer\composer.phar` (Composer `2.10.3`)
- Probed both PHARs across real host PHP binaries:
  - `C:\xampp\php\php.exe` (PHP `8.2.12`)
  - `C:\laragon\bin\php\php-8.3.37-Win32-vs16-x64\php.exe` (PHP `8.3.37`)
- Executed real isolated install, SHA-384 verification, duplicate refusal, reversible version switching (`comp-a` ↔ `comp-b`), PHP binding switch, `composer --version`, `composer validate` (exit 0 on disposable `composer.json`), `composer diagnose`, package validation refusal before spawn, cancellation abort, and Windows `PATH` invariance.
- Executed real host PHP OpenSSL RSA-2048/SHA-384 signature validation (`SIG_OK`) and tampered signature rejection (`SIG_INVALID`) using an ephemeral test keypair (explicitly not Composer's official key; `extras\ssl\openssl.cnf` passed only for test key generation).

### Frontend
- `npm run typecheck` (`tsc --noEmit`): **PASS (0 errors)**
- `npm test -- --run` (`vitest run`): **7 passed, 0 failed** (`src/test/App.test.tsx`)
- `npm run build` (`vite build`): **PASS** (`dist/assets/index-Co1LRDwV.js` 300.75 kB, `dist/assets/index-D13eLdk0.css` 24.38 kB)

---

## 5. Git Commits (Phase 3C)

1. `752d473` `feat: add default composer setting and storage paths to core`
2. `2194fbf` `feat: add composer models, detection, and verification`
3. `bcbd833` `feat: add isolated composer installation, selection, and PHP binding`
4. `667642c` `feat: add safe composer configuration and execution engine`
5. `7d8baf3` `fix: strip Windows verbatim prefix before invoking PHP CLI`
6. `c8157bb` `test: add unit and real-composer integration tests`
7. `f9a36b7` `style: apply cargo fmt to localdev-composer`
8. `baf2da9` `feat: wire composer manager IPC and compact UI section`
9. *(followed by `chore: update Cargo.lock for localdev-composer` and `docs: document Phase 3C architecture and verification report`)*

---

## 6. Known Limitations & Remaining Work

- **No automatic remote downloads or self-updates:** Per policy and user approval boundary, users import locally downloaded official `composer.phar` files via the guided workflow. Remote downloading and live update-check HTTP calls remain unimplemented until explicitly approved.
- **Live official Composer public key not bundled:** Users must supply the official `.pub`/`.pem` key from `composer.github.io/pubkeys.html` to complete cryptographic `.sig` verification.
- **Cancellation of in-flight IPC actions:** `composer_run_action` accepts a `CancellationToken` internally, while exposing a UI cancel button for active long-running tasks will pair cleanly with the Phase 3D/5 task manager event stream.
- **No Apache / MySQL / Laravel / local domain managers yet:** Strictly deferred to Phases 3D, 3E, 4, and 5.
- **Non-blocking polish deferred from earlier phases:** Bundle ID `com.localdevstudio.app` rename, moving startup log into `.setup()`, and owner-only NTFS DACL temp-file helper (Phase 3E).

---

## 7. Ready for Phase 3D Gate

Phase 3C is verified, committed, and clean. **Stopping here and awaiting explicit user approval before starting Phase 3D (`localdev-apache`).**
