# Phase 3D Verification Report — Apache Manager

**Date:** 2026-12-28  
**Branch:** `main`  
**Status:** Core & Real-Apache HTTP Verified — Real PHP NTS FastCGI HTTP Execution Pending User-Approved NTS PHP Download (awaiting explicit user approval before Phase 3E)

---

## 1. Distribution Research & Licensing Findings

| Item | Reference | Status / License Note |
| :--- | :--- | :--- |
| Official ASF Apache HTTP Server | `https://httpd.apache.org/` | Source code only; **ASF does NOT provide official compiled Windows binaries.** Apache License 2.0. |
| Official Windows Platform Docs | `https://httpd.apache.org/docs/2.4/platform/windows.html` | Documents `mpm_winnt`, service/event semantics, and community Windows binary providers. |
| Official `mod_fcgid` Docs | `https://httpd.apache.org/docs/2.4/mod/mod_fcgid.html` | Apache License 2.0; stable release 2.3.9/2.3.10 branch compatible with Apache 2.4. |
| Apache License 2.0 | `https://www.apache.org/licenses/LICENSE-2.0` | Permissive; copyright/NOTICE retention required. |
| Apache Lounge (Win64 binaries) | `https://www.apachelounge.com/download/` | **Third-party community Windows build — explicitly NOT an official ASF binary.** Latest stable builds use **VS18** (2.4.72) and **VS17** (older 2.4.x). Requires **VC++ Redistributable x64 (2015–2026)**. `mod_fcgid-2.3.10` compiled per toolset (`VS17`/`VS18`). |

- **Third-party dependencies:** Bundled libraries inside Windows Apache ZIPs (APR, APR-Util, PCRE2, OpenSSL, zlib/brotli/nghttp2) retain their own upstream licenses. No Apache binary, module, or archive was downloaded or committed to Git.
- **Recommended distribution:** Guided local import of **Apache Lounge Apache 2.4 Win64 (VS18)** paired with the matching **`mod_fcgid-2.3.10-win64-VS18.so`**.

---

## 2. Implemented Features

Added `crates/localdev-apache` plus core extensions, typed Tauri IPC commands, and a compact Apache Manager UI inside the **Runtimes** tab:

- **Core extensions (`localdev-core`):**
  - Added `default_apache_runtime_id`, `apache_fastcgi_enabled`, `apache_php_runtime_id`, and `apache_document_root` to `AppSettings` (`#[serde(default)]`).
  - Added `config_apache_dir()`, `apache_htdocs_dir()` (`<DataRoot>\www`), and `apache_run_dir()` (`<DataRoot>\cache\apache`) to `StoragePaths::ensure_layout()`.
- **Models & detection (`src/model.rs`, `src/error.rs`, `src/detect.rs`):**
  - Explicit 14-state `ApacheState` enum (`NotInstalled`, `DetectedExternal`, `Importing`, `Verifying`, `Installed`, `Configured`, `Starting`, `Running`, `Healthy`, `Degraded`, `Stopping`, `Stopped`, `Crashed`, `Failed`).
  - `strip_verbatim_path` removes Windows `\\?\` extended-length prefixes before passing paths to `httpd.exe` or config files.
  - PE binary header validation (`inspect_pe_arch`), `parse_apache_version`, `parse_apache_build_info` (`httpd -V`), `parse_loaded_modules` (`httpd -M`), `discover_modules` (`modules\*.so` PE check), `check_apache_dlls` (`libhttpd.dll`, `libapr-1.dll`, `libaprutil-1.dll`, `pcre*.dll`), and `validate_apache_installation`.
  - Read-only `detect_external_apache_installations` (Laragon, XAMPP, `PATH`) and managed registry discovery (`discover_managed_apache_installations`).
- **Configuration manager (`src/config.rs`):**
  - Isolated `<DataRoot>\config\apache\httpd.conf` and `fcgid.conf` — never modifies external `httpd.conf`.
  - `validate_document_root` rejects relative paths, `..`, drive roots, `C:\Windows`, `C:\Program Files`, `C:\ProgramData`, `<DataRoot>` itself, and all internal LocalDev directories (`data/`, `config/`, `backups/`, `logs/`, `cache/`, `runtimes/`).
  - Default managed web root disables directory listing (`Options -Indexes`), sets `ServerTokens Prod` / `ServerSignature Off`, denies `.ht*`, creates a static `index.html` without overwriting existing files, and exposes `/__localdev_health` (`OK`, `Require local`, **no `phpinfo()`**).
  - `run_httpd_check` supports `-t`, `-S`, `-M`, and `-V` via direct argv with `CREATE_NO_WINDOW`.
  - `apply_managed_apache_config` validates candidate files with **real `httpd.exe -t`**, backs up existing configs into `<DataRoot>\backups\config\apache\` (retains 20), promotes atomically (`sync_all()` + `fs::rename`), and restores backups on failure.
  - `update_directive_preserving` keeps comments, unrelated directives, and CRLF/LF endings while blocking CRLF/null injection.
- **PHP NTS FastCGI integration (`src/fastcgi.rs`):**
  - `validate_fastcgi_integration` strictly enforces: `mod_fcgid.so` exists & passes PE x64 check, `php.exe` exists, PHP is `x64`, PHP is **Non-Thread-Safe (NTS)** (**refuses TS builds!**), `php-cgi.exe` exists in the exact same install directory and passes PE x64 check, `ext\` exists, and no quote/newline injection.
  - `render_fcgid_conf` emits forward-slash quoted paths, explicit `FcgidInitialEnv PHPRC`, `FcgidMaxProcesses`, `FcgidMaxProcessesPerClass`, `FcgidMaxRequestLen`, `FcgidIOTimeout`, `FcgidConnectTimeout`, and maintains `FcgidMaxRequestsPerProcess == PHP_FCGI_MAX_REQUESTS` parity (`1000` default).
- **Process supervision & health (`src/supervision.rs`):**
  - Reuses `localdev-process::ProcessManager` with `APACHE_PROCESS_ID = "apache-httpd"`.
  - Uses `ShutdownStrategy::NamedEvent { name_template: "ap{pid}_shutdown" }` for Apache `mpm_winnt` native graceful shutdown and `kill_on_job_close: true` to contain child workers inside an owned Win32 Job Object.
  - Health probe runs real `HealthCheckKind::HttpGet` against `/__localdev_health` expecting HTTP `200` (process enters `Running`, NEVER `Healthy`, until HTTP probe succeeds).
  - `reload_managed_apache` runs `httpd.exe -t` preflight first, then performs graceful stop + start to avoid Windows `mpm_winnt` + `mod_fcgid` named-pipe reload deadlock.
  - `set_default_apache` provides reversible SQLite version selection (Windows `PATH` untouched).
- **Safe log diagnostics (`src/logs.rs`):**
  - Strictly allow-listed `"error"` / `"access"` log tail reader with path-boundary guard, 256 KiB tail cap, 4096-byte line cap, invalid-UTF-8 tolerance (`from_utf8_lossy`), and `SecretRedactor` scrubbing.
- **Tauri IPC & compact UI:**
  - Added 11 typed IPC commands in [lib.rs](file:///d:/local-dev/src-tauri/src/lib.rs): `apache_list_installations`, `apache_get_diagnostics`, `apache_set_active_version`, `apache_validate_config`, `apache_update_config`, `apache_validate_fastcgi`, `apache_start`, `apache_stop`, `apache_restart`, `apache_reload`, `apache_get_logs`.
  - Allow-listed `OFFICIAL_APACHE_HOME_URL`, `OFFICIAL_APACHE_WIN_DOCS_URL`, `OFFICIAL_APACHE_MOD_FCGID_DOCS_URL`, `OFFICIAL_APACHE_LICENSE_URL`, and `APACHE_LOUNGE_DOWNLOAD_URL`.
  - Added [ApacheManagerSection.tsx](file:///d:/local-dev/src/features/runtimes/ApacheManagerSection.tsx) inside the **Runtimes** tab with live state/port/PID/health/FastCGI status, confirmation dialog before config apply, read-only external badges, diagnostics viewer, and error/access log viewer.

---

## 3. Architecture Decisions

- **ASF vs. Apache Lounge distinction:** Documented explicitly in both Rust constants and UI copy so third-party Windows builds are never represented as official ASF binaries.
- **Isolated `httpd.conf` rather than mutating vendor configs:** Guarantees clean rollback, preserves external Laragon/XAMPP installs, and keeps `config/apache/custom/*.conf` untouched across updates.
- **Reload via preflight `-t` → graceful stop → start:** Chosen over `ap<pid>_restart` because Windows `mpm_winnt` + `mod_fcgid` can deadlock on named pipes during in-place restart.
- **Static `/__localdev_health` probe:** Keeps readiness checks lightweight and never exposes `phpinfo()`.

---

## 4. Actual Verification Results

### Rust Workspace (`stable-x86_64-pc-windows-msvc`)
- `cargo fmt --all -- --check`: **PASS**
- `cargo test --workspace`: **88 passed, 0 failed, 0 ignored**
  - `localdev-apache`: **9 passed, 0 failed** (`tests/apache_manager.rs`)
  - `localdev-composer`: **12 passed, 0 failed** (`tests/composer_manager.rs`)
  - `localdev-core`: **18 passed, 0 failed**
  - `localdev-php`: **6 passed, 0 failed** (`tests/php_manager.rs`)
  - `localdev-process`: **9 unit + 11 real-process integration = 20 passed, 0 failed**
  - `localdev-runtime`: **3 unit + 10 real-archive integration = 13 passed, 0 failed**
  - `localdev-win`: **10 passed, 0 failed**
  - `localdev-studio`: **0 tests** (compiles cleanly)
- `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 warnings)**
- `cargo build --release -p localdev-studio`: **PASS** (1m 50s)

### Frontend
- `npm run typecheck` (`tsc --noEmit`): **PASS (0 errors)**
- `npm test -- --run` (`vitest run`): **8 passed, 0 failed** (`src/test/App.test.tsx`)
- `npm run build` (`vite build`): **PASS** (`dist/assets/index-k_Q9RBoi.js` 317.25 kB, `dist/assets/index-Bv9B7UXf.css` 24.71 kB)

### Real Apache Executable & HTTP Test Results (Strictly Read-Only on Host Installs)
Verified in [apache_manager.rs](file:///d:/local-dev/crates/localdev-apache/tests/apache_manager.rs) using isolated temporary `<DataRoot>` and ephemeral loopback ports:
- **Detected host installs (read-only):**
  - `C:\laragon\bin\apache\httpd-2.4.71-261112-Win64-VS18` (Apache `2.4.71`, Win64, Apache Lounge VS18, 123 PE-x64 modules, core DLLs & `mime.types` verified).
  - `C:\xampp\apache` (Apache `2.4.58`, Win64, Apache Lounge VS17).
  - Noted `C:\laragon\etc\apache2\modules\mod_fcgid-2.3.10-win64-VS18.so` exists (72,704 bytes, Apache License 2.0) outside `modules\`.
- **Real `httpd.exe` checks:** `-V`, `-t` (`Syntax OK`), `-S`, `-M` passed; invalid syntax directive rejected by `-t`.
- **Config safety:** Timestamped `.bak` created on update; document-root guards blocked `<DataRoot>`, `data/mysql`, `config`, `backups`, `logs`, `cache`, `C:\`, `C:\Windows`, relative paths, and `..`.
- **Port conflict:** Bound dummy `TcpListener` on ephemeral port → `start_managed_apache` returned `PortConflict` without killing the listener.
- **Real HTTP lifecycle:**
  1. Started real `httpd.exe` → transitioned `Starting` → `Running` (not `Healthy` prematurely).
  2. Real `HealthCheckKind::HttpGet` probe to `GET /__localdev_health` returned `200 OK` → promoted to `Healthy`.
  3. Real `GET /` returned `HTTP/1.1 200`, body contained `"LocalDev Studio Apache Ready"`, and did NOT contain `"phpinfo"`.
  4. Safe `reload_managed_apache` returned to `Healthy`.
  5. Graceful stop via Win32 `ap<pid>_shutdown` event reached `Stopped` with **0 surviving child processes** inside the Job Object and immediately released the ephemeral TCP port.
  6. Real `access.log` contained `/__localdev_health`.
  7. Windows `PATH` remained identical before and after all tests.

### Real PHP FastCGI HTTP Execution Status — **PENDING USER APPROVAL**
- **Verified:** `validate_fastcgi_integration` **strictly refused** host PHP `8.2.12` (XAMPP) and `8.3.37` (Laragon) because both are **Thread Safe (TS)** builds, matching our mandatory NTS-only policy.
- **Not yet verified end-to-end:** Real Apache + `mod_fcgid` + **PHP x64 NTS** serving an HTTP `.php` request returning PHP version & `php.ini` path. **No PHP NTS binary exists on this host**, and no downloads were performed without explicit user approval.

---

## 5. Git Commits (Phase 3D)

1. `d8addfa` `feat: add apache settings and isolated storage paths to core`
2. `6fa1941` `feat: add localdev-apache models, detection, and module checks`
3. `fbe8a1a` `feat: add safe apache configuration manager and php fastcgi`
4. `81a065e` `feat: add apache process supervision, health, and log reader`
5. `5c91d00` `test: add unit and real-apache integration tests`
6. `0589acf` `chore: update Cargo.lock for localdev-apache`
7. `288d206` `feat: wire apache manager IPC and compact UI section`
8. *(followed by `docs: document Phase 3D architecture and verification report`)*

---

## 6. Security Review Summary

- **Path traversal & web root exposure:** Blocked by `StoragePaths::ensure_within` and `validate_document_root` (rejects `<DataRoot>`, private subdirs, OS dirs, drive roots, `..`).
- **Config injection:** Rejected CRLF, null bytes, and quotes in paths, `ServerName`, `AllowOverride`, `DirectoryIndex`, and directive edits; real `httpd.exe -t` validates before promotion.
- **DLL / module safety:** PE header x64 check enforced on `httpd.exe`, `php-cgi.exe`, and `mod_fcgid.so`; never loads arbitrary DLLs or mixes builds.
- **Shell & command injection:** Zero `cmd.exe /c` or PowerShell interpolation; all `httpd.exe` calls pass direct argv arrays with `CREATE_NO_WINDOW`.
- **PID reuse & orphan prevention:** `ProcessIdentity` verified by `localdev-win`, graceful `ap<pid>_shutdown` event, and Job Object (`kill_on_close: true`) verified at 0 surviving processes.
- **Network & info exposure:** Defaults to `127.0.0.1`, `Options -Indexes`, `ServerTokens Prod`, `ServerSignature Off`, `Require local` on `/__localdev_health`, no `phpinfo()`.
- **Log exposure:** Bounded 256 KiB tail read, lossy UTF-8 decode, strict allow-list (`error`/`access`), `SecretRedactor` applied.

---

## 7. Known Limitations & Remaining Work

- **Real PHP NTS FastCGI HTTP test deferred:** Requires explicit user approval to download/import a Windows x64 **NTS** PHP archive (plus matching `mod_fcgid.so`).
- **System-wide orphan `php-cgi.exe` scan:** Currently tracks active processes inside our owned Win32 Job Object (`job_active_processes`); a global Toolhelp32 snapshot across restarts is deferred (requires adding `Win32_System_Diagnostics_ToolHelp` to `windows-sys`).
- **No MySQL, Laravel, `.test` domains, or HTTPS yet:** Strictly deferred to Phases 3E, 4, and 5.
- **No automatic Apache downloads or updates:** Guided local import only.

---

## 8. Gate Before Phase 3E

Phase 3D is complete, tested, committed, and clean. **Stopping here and awaiting explicit user approval before starting Phase 3E (`localdev-mysql`).**
