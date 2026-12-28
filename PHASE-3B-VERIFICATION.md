# Phase 3B Verification Report — PHP Runtime Manager

**Date:** 2026-12-28  
**Branch:** `main`  
**Toolchain:** `stable-x86_64-pc-windows-msvc` (`rustc 1.99.1`), Visual Studio Community 2026 (`14.52.37025`), Windows 11 SDK (`10.0.26100.0`)  
**Phase 3B Status:** **COMPLETE & VERIFIED — Pending Approval for Phase 3C**

---

## 1. Implemented Functionality (`crates/localdev-php`)

- **PHP Detection & Validation (`detect.rs`):**
  - Direct argv `php.exe` probing (`CREATE_NO_WINDOW`, zero shell) reading `PHP_VERSION`, `PHP_ZTS` (TS vs NTS), `PHP_INT_SIZE` (x64/x86), VC++ compiler tag (`vs16`/`vs17`/`vs18`), `php-cgi.exe` presence, loaded `php.ini`, `extension_dir`, `php -m` enabled extensions, and available `.dll` files.
  - Validation against LocalDev Studio policy (x64, NTS preferred for Apache `mod_fcgid`, PHP 8.4+ target with explicit 8.2 EOL / 8.3 security-only warnings, VC++ Redistributable x64 check, and all 15 Laravel extensions: `openssl`, `pdo`, `pdo_mysql`, `mbstring`, `tokenizer`, `xml`, `ctype`, `json`, `bcmath`, `fileinfo`, `curl`, `gd`, `intl`, `zip`, `sodium`).
  - **PE header extension compatibility check (`validate_extension_dll_compatibility`):** Ensures DLL resides strictly inside that PHP build's `extension_dir` (prevents mixing DLLs across PHP versions) and validates PE `MZ` / `PE\0\0` / COFF machine architecture (`0x8664` x64 / `0x014C` x86) without executing the DLL.
  - **Read-only external detection (`detect_external_php_installations`):** Discovers XAMPP, Laragon, and `PATH` PHP installations strictly read-only. Never modifies or removes them.
- **Safe Line-Preserving `php.ini` Manager (`ini.rs`):**
  - Preserves comments, blank lines, section headers, CRLF/LF endings, and all unrelated directives.
  - Allow-listed editable keys (`EDITABLE_INI_KEYS`) with newline/null-byte injection rejection.
  - Strict boundary guard refusing any `php.ini` outside `<DataRoot>\config\php\` or `<DataRoot>\runtimes\php\` (never touches XAMPP/Laragon/system `php.ini`).
  - Timestamped backup into `<DataRoot>\backups\config\php\` (retaining latest 20), atomic temp write (`sync_all()`), real `php.exe -c <tmp_ini> -d display_startup_errors=1` validation checking **both stdout and stderr**, and automatic rollback on failure.
  - `ensure_managed_ini_from_template()` copies `php.ini-development` / `php.ini-production` only when missing — never overwrites an existing user `php.ini`.
- **Reversible CLI Selection & Phase 3C Composer Contract (`selection.rs`):**
  - Stores app-scoped `default_php_runtime_id` in SQLite — **never modifies Windows `PATH`**.
  - `resolve_and_verify_cli_php()` and `get_composer_php_context()` execute `<php_exe> --version` and expose `PhpCliSelection` (`php_exe`, `php_cgi_exe`, `php_ini`, `version`, `is_nts`, `arch`, `verified`) for Phase 3C Composer without relying on ambient `PATH`.
- **Tauri IPC & React UI:**
  - Typed commands in [lib.rs](file:///d:/local-dev/src-tauri/src/lib.rs): `php_list_installations`, `php_set_default_cli`, `php_read_managed_ini`, `php_update_managed_ini`.
  - Dedicated compact **PHP Installations** section ([PhpManagerSection.tsx](file:///d:/local-dev/src/features/runtimes/PhpManagerSection.tsx)) inside the **Runtimes** tab showing managed & read-only external PHP builds, NTS/TS badge, arch, VC tag, executable & `ini` paths, warnings/errors, expandable 15-extension Laravel matrix, and app-scoped CLI selection.

---

## 2. Real Bug Caught by Live PHP Testing

During `tests/php_manager.rs`, running against the real `php.exe` binary caught a critical bug immediately: `validate_ini_with_php` originally passed `-n -c <ini_path>`, and in PHP CLI `-n` **causes `-c` to be completely ignored**, masking a broken extension! Fixed in `5aea3b1` by removing `-n` and passing `-d display_startup_errors=1`, checking both stdout and stderr.

---

## 3. Verification Results

| Check | Result | Details |
| :--- | :--- | :--- |
| `cargo test --workspace` (MSVC) | **PASS** | **67/67 passed** |
| — `localdev-core` | **PASS** | 18/18 |
| — `localdev-win` | **PASS** | 10/10 |
| — `localdev-process` (unit + real-child) | **PASS** | 9/9 + 11/11 |
| — `localdev-runtime` (unit + real-archive) | **PASS** | 3/3 + 10/10 |
| — `localdev-php` (`tests/php_manager.rs`) | **PASS** | **6/6 in 1.33 s** (including real `php.exe` probe, PE DLL arch check, backup, and rollback) |
| `cargo clippy --workspace --all-targets -- -D warnings` | **PASS** | **0 warnings** |
| `npm run typecheck` | **PASS** | 0 errors |
| `npm test` (Vitest `v5.1.2`) | **PASS** | 6/6 passed |
| `npm run build` (Vite `v6.4.6`) | **PASS** | `dist/assets/index-*.js` 279.37 kB, CSS 23.41 kB |

### Real External PHP Binaries Inspected (Read-Only — Untouched)
- `C:\xampp\php\php.exe` — PHP `8.2.12`, `ZTS=1` (TS), `x64`, `Visual C++ 2019 (vs16)` → flagged EOL warning & TS warning
- `C:\laragon\bin\php\php-8.3.37-Win32-vs16-x64\php.exe` — PHP `8.3.37`, `ZTS=1` (TS), `x64`, `Visual C++ 2019 (vs16)` → flagged security-only & TS warning

---

## 4. Git Commits (Phase 3B)

- `a7a37bb` `feat: add localdev-php models, probe, and extension compatibility checks`
- `82dff3f` `feat: implement safe php.ini manager and reversible CLI selection`
- `5aea3b1` `fix: load candidate php.ini without -n and add real-PHP tests`
- `749ab8d` `feat: wire PHP Manager IPC and dedicated UI section`
- *(Docs commit follows immediately)*

---

## 5. Known Limitations & Remaining Work

1. **No PHP 8.4+ NTS Binary Downloaded Yet:** Per explicit instructions, no PHP distributions were downloaded or installed without approval. Real binary verification ran read-only against the host's existing XAMPP PHP 8.2.12 and Laragon PHP 8.3.37 (both TS). Importing and verifying an official PHP 8.4/8.5 **NTS** x64 ZIP via the Runtimes UI can be tested whenever you approve downloading it.
2. **CA Bundle Provisioning (`cacert.pem`):** Needed for Composer/Laravel HTTPS calls; planned alongside Composer in Phase 3C.
3. **Structured Directive Editor Form:** Backend `php_read_managed_ini` / `php_update_managed_ini` are fully implemented and wired; the UI currently exposes extension toggling and active CLI selection (a compact directive edit modal/drawer for `memory_limit`, `upload_max_filesize`, `date.timezone`, etc. can be added cleanly alongside Phase 3C/Polish).
4. **No Composer, Apache, MySQL, or Laravel Managers Yet:** Strictly deferred to Phases 3C–5.

**Stopped here — waiting for approval before beginning Phase 3C (`localdev-composer`).**
