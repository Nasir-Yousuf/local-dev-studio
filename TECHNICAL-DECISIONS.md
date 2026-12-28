# LocalDev Studio — Technical Decisions (ADRs)

**Document Status:** Draft v1.0 (Initial Planning Phase — Pending Review)  
**Date:** 2026-12-28

Each Architecture Decision Record documents the **context**, **decision**, **trade-offs**, and **rejected alternatives**.

---

## ADR-001: Rust Edition 2024 + Tauri 2 on MSVC Toolchain {#adr-001}

- **Status:** Accepted (Action Required on Dev Machine)
- **Context:** The workstation currently defaults to `stable-x86_64-pc-windows-gnu` (llvm-mingw). `stable-x86_64-pc-windows-msvc` is installed in `rustup`, and Visual Studio / Windows Kits directories exist, but `vswhere.exe`, `cl.exe`, and `link.exe` are not on `PATH`.
- **Decision:** Target **`x86_64-pc-windows-msvc`** with `rust-toolchain.toml` and `edition = "2024"` (`resolver = "3"`).
- **Rationale:**
  - Tauri 2 treats MSVC as a first-class Windows target. Under MSVC, `WebView2LoaderStatic.lib` is linked statically into the `.exe`.
  - Under GNU/MinGW, `WebView2Loader.dll` must be dynamically shipped alongside every build and frequently causes startup crashes during development and packaging.
  - Native Windows crate linking (`windows-sys`, `rusqlite` bundled C build, NSIS) is far more reliable on MSVC.
- **Consequence:** Before Phase 1 native Tauri compilation can succeed, install Visual Studio Build Tools 2022 with the **Desktop development with C++** workload and Windows 10/11 SDK, then switch default toolchain to `stable-x86_64-pc-windows-msvc`. Reinspection on 2026-12-28 confirmed `link.exe` is still absent (`cargo +stable-x86_64-pc-windows-msvc check -p localdev-core` failed with `error: linker 'link.exe' not found`). GNU-only crate tests (`localdev-core`, `localdev-win`) are retained as logic/Win32 verification only — not native Tauri verification.

---

## ADR-002: `rusqlite` (Bundled) Over `sqlx` for Local Metadata SQLite {#adr-002}

- **Status:** Accepted
- **Context:** LocalDev Studio only needs a single-user local SQLite database for metadata, settings, project registry, and backup catalog.
- **Decision:** Use **`rusqlite` with `bundled`** executed on `tokio::task::spawn_blocking` (or a dedicated lightweight DB worker actor), with WAL mode and explicit integer schema migrations.
- **Alternatives Considered:**
  - `sqlx`: Great for networked servers (Postgres/MySQL) with async queries and compile-time checks, but adds unnecessary async pool overhead, macro/DATABASE_URL build friction, and larger compile times for a local desktop metadata store.
- **Consequence:** Zero external `sqlite3.dll` dependency, fast compile, deterministic transactions, full access to SQLite `VACUUM INTO` / Backup API.

---

## ADR-003: `reqwest` with `rustls` (Native Roots) Over `native-tls` {#adr-003}

- **Status:** Accepted
- **Context:** Runtime downloading needs reliable HTTPS on Windows 10/11 (including corporate proxies/antivirus roots that inject into Windows Certificate Store).
- **Decision:** Use `reqwest` with `default-features = false` and `rustls-tls-native-roots` (plus `stream`, `json`).
- **Rationale:**
  - Avoids OpenSSL DLL bundling issues.
  - Uses the Windows native root certificate store so enterprise/AV-trusted certificates continue working.
  - Modern TLS 1.2/1.3 defaults.
- **Risk Note:** If a specific corporate proxy uses unusual Schannel quirks not handled by `rustls-tls-native-roots`, we can evaluate fallback configuration later; document proxy env var support (`HTTPS_PROXY`, `HTTP_PROXY`).

---

## ADR-004: Apache + `mod_fcgid` + NTS PHP Over `mod_php` (TS) and `mod_proxy_fcgi` {#adr-004}

- **Status:** Accepted (with Known Caveat)
- **Context:** Laravel developers routinely maintain projects spanning PHP 8.2, 8.3, 8.4, and 8.5 simultaneously.
- **Decision:** Use **Apache 2.4 + `mod_fcgid` + Non-Thread-Safe (NTS) PHP (`php-cgi.exe`)**.
- **Comparison:**
  - **`mod_php` (TS):** *Rejected.* Loads a single `php8apache2_4.dll` in-process; cannot run different PHP versions on different VirtualHosts simultaneously; changing PHP requires rewriting config and restarting Apache; lower stability when extensions are not thread-safe.
  - **`mod_fcgid` (NTS):** *Selected.* Apache directly spawns and manages `php-cgi.exe` workers per VirtualHost via `FcgidWrapper` + `PHPRC`. Enables concurrent multi-PHP sites with minimal moving parts.
  - **`mod_proxy_fcgi` + External Spawner (NTS):** *Deferred fallback.* Modern standard on Linux (with PHP-FPM), but Windows lacks native PHP-FPM daemon ergonomics; requires us to build and supervise a dedicated FastCGI TCP/pipe process pool per PHP version plus handle `PATH_TRANSLATED` / `"No input file specified"` quirks.
- **Known Caveat:** Under Windows `mpm_winnt`, `mod_fcgid` can deadlock on graceful reload (`-k restart`) when pipes are busy. **Mitigation:** Perform `httpd.exe -t` preflight, then graceful stop + clean start on config/PHP changes, with `FcgidMaxRequestsPerProcess <= PHP_FCGI_MAX_REQUESTS`.

---

## ADR-005: Separate User Data Root (`C:\LocalDev\`) Over `%LOCALAPPDATA%` {#adr-005}

- **Status:** Accepted
- **Context:** Tauri 2 NSIS uninstallers include a *"Delete the application data"* option that removes `$APPDATA` / `$LOCALAPPDATA` if checked. Additionally, Apache/PHP/MySQL tooling works best with short, space-free paths.
- **Decision:** Store **only** LocalDev Studio's replaceable metadata (`metadata.sqlite`, app logs, UI cache) in `%LOCALAPPDATA%\LocalDevStudio\`. Store **all** runtimes, MySQL data, configs, backups, task logs, and default projects in a user-selectable Data Root defaulting to `C:\LocalDev\`.
- **Consequence:** Even if a user checks "Delete application data" on uninstall, **zero databases, configs, backups, or projects are deleted**. Paths remain short and human-readable for developers (like Laragon's `C:\laragon\`).

---

## ADR-006: Verified Download-on-Demand Over Bundling Runtime Binaries {#adr-006}

- **Status:** Accepted
- **Context:** MySQL Community Server is GPLv2 (copyleft; dual-licensed for proprietary bundling), and Apache Lounge discourages hotlinking/re-hosting while relying on donations.
- **Decision:** Ship a **lean LocalDev Studio installer** with **no bundled third-party runtime binaries**. For v1.0, use a **guided official installation workflow**: open the official upstream download page → user downloads the archive → detect or select the downloaded ZIP → safe import & extraction → verify checksum/signature where available → validate before marking ready. **No automated scraping or unauthorized hotlinking.**
- **Consequence:**
  - Tiny app installer (~10–15 MB instead of ~400+ MB).
  - Cleanly complies with MySQL GPLv2, Apache Lounge policies, and LocalDev Studio's MIT license (see [THIRD-PARTY-LICENSES.md](./THIRD-PARTY-LICENSES.md)).
  - Users always get current patched PHP/MySQL/Apache versions rather than stale bundled snapshots.
  - Detailed breakdown in [RUNTIME-DISTRIBUTIONS.md](./RUNTIME-DISTRIBUTIONS.md).

---

## ADR-007: Console-Mode Supervised Processes Over Mandatory Windows Services {#adr-007}

- **Status:** Accepted
- **Context:** XAMPP/Laragon let users run Apache/MySQL either as console apps or Windows Services. Registering Windows Services requires UAC elevation, pollutes `services.msc`, complicates multi-instance portability, and breaks standard-user workflows.
- **Decision:** Run Apache and MySQL as **unelevated supervised child processes** (`CREATE_NO_WINDOW`) in v1.0, using Win32 named events (`ap<pid>_shutdown`) for Apache and `mysqladmin shutdown` for MySQL.
- **Consequence:**
  - Zero UAC prompt needed to start/stop Apache or MySQL!
  - Cleanly isolates LocalDev Studio from any existing Windows Services (`MySQL80`, `Apache2.4`, `W3SVC`).
  - *Trade-off:* Services stop on user logoff and do not run pre-login (acceptable and desirable for a local *desktop* dev tool). Auto-start with LocalDev Studio + Windows login startup option covers developer ergonomics.

---

## ADR-008: MySQL 8.4 LTS Default, 9.7 LTS Optional (No MySQL 8.0) {#adr-008}

- **Status:** Accepted
- **Context:** Verified as of Dec 2026: MySQL 8.0 reached community End-of-Life in **April 2026**. MySQL **8.4 LTS** (Premier Apr 2029, Extended Apr 2032) and **9.7 LTS** (GA Apr 2026; Premier Apr 2031, Extended Apr 2034) are the supported LTS branches.
- **Decision:** Offer **MySQL 8.4 LTS** as the default recommended version (broadest Laravel ecosystem compatibility) and **MySQL 9.7 LTS** as an optional newer LTS. Do **not** offer MySQL 8.0 in the managed catalog (if a user imports a legacy 8.0 ZIP manually, warn prominently about EOL status and never auto-upgrade data dirs across LTS generations without explicit backup + stepping-stone flow).

---

## ADR-009: Cryptographic Signature Verification Over MD5-Only Checks {#adr-009}

- **Status:** Accepted
- **Context:** Oracle publishes MD5 checksums alongside GPG `.asc` signatures for MySQL; Apache Lounge publishes PGP `.asc` signatures; PHP publishes SHA-256 via `releases.json`; Composer uses SHA-384 + OpenSSL `.sig`. MD5 is cryptographically broken against chosen-prefix collisions.
- **Decision:** Require **SHA-256/SHA-384 AND detached cryptographic signature verification (GPG/OpenSSL)** wherever upstream provides signatures. Never accept MD5 alone as authenticity proof.
- **Implementation Note:** Evaluate pure-Rust `pgp` (rPGP) crate vs embedded OpenSSL/sig verification in Phase 3 to avoid requiring users to install Gpg4win.

---

## ADR-010: Minimal Single-Purpose UAC Helper Binary {#adr-010}

- **Status:** Accepted
- **Context:** Editing `%WINDIR%\System32\drivers\etc\hosts` requires Administrator privileges. Running the entire Tauri WebView2 app elevated is a severe security anti-pattern (breaks drag-and-drop, exposes WebView2 to Admin context, and creates elevated child processes for PHP/Laravel code!).
- **Decision:** Keep the main app and **all** PHP/Apache/MySQL/Laravel processes **unelevated**. Bundle a tiny Rust binary `localdev-helper.exe` invoked via `ShellExecuteW` (`runas`) **only** to apply/remove the managed `.test` block in `hosts` and flush DNS.
- **Consequence:** Minimal attack surface; helper independently re-validates every input, writes a backup, enforces marker-block integrity, and exits immediately.

---

## ADR-011: Windows Credential Manager + Owner-Only `--defaults-extra-file` {#adr-011}

- **Status:** Accepted
- **Context:** Passing MySQL passwords via `-p<password>` CLI arguments exposes them to every local process inspecting `Win32_Process.CommandLine`. Storing plaintext passwords in SQLite exposes them to backups/exfiltration.
- **Decision:** Store MySQL root and managed-account passwords in **Windows Credential Manager** (DPAPI-protected per user). When invoking `mysqladmin`, `mysqldump`, or `mysql`, write a short-lived temp `.cnf` file with **owner-only NTFS ACL** inside `<DataRoot>\cache\ipc\`, pass `--defaults-extra-file=<path>`, and securely delete it immediately on completion (plus sweep stale files on startup).

---

## ADR-012: Loopback-Only Binding (`127.0.0.1`) and `.test` TLD {#adr-012}

- **Status:** Accepted
- **Context:** Binding dev Apache/MySQL to `0.0.0.0` exposes unhardened local apps and dev DBs to public Wi-Fi / LANs and triggers Windows Firewall popups. Using `.dev` fails in modern browsers due to preloaded HSTS forcing HTTPS.
- **Decision:** Bind Apache and MySQL to **`127.0.0.1`** by default (never `0.0.0.0` unless the user explicitly overrides with a clear security warning). Use RFC 2606 **`.test`** as the default local domain TLD.

---

## Open Questions & Unresolved Decisions

These must be resolved during planning review or before the indicated phase:

| # | Question | Status | Decision / Notes |
| :--- | :--- | :--- | :--- |
| OQ-1 | **What will LocalDev Studio's own license be?** | **Resolved (2026-12-28)** | **MIT License** for LocalDev Studio's own code ([LICENSE](./LICENSE)). All third-party runtime and dependency licenses documented separately in [THIRD-PARTY-LICENSES.md](./THIRD-PARTY-LICENSES.md); MIT grants no redistribution rights for PHP, MySQL, Apache, or other components. |
| OQ-2 | **Exact download UX for runtime installation?** | **Resolved (2026-12-28)** | **Guided official installation workflow for v1.0:** (1) open official upstream download page, (2) user downloads runtime, (3) detect or select ZIP, (4) safe import & extract, (5) verify checksum/signature where available, (6) validate before marking ready. **No automated scraping or unauthorized hotlinking.** |
| OQ-3 | **MySQL client library for queries/health checks?** (`mysql_async` pure Rust vs short-lived `mysql.exe` via `--defaults-extra-file`) | Open (Phase 3) | `mysql_async` is faster & cleaner for health checks/DB list; `mysqldump.exe` stays for backups. |
| OQ-4 | **Local HTTPS (self-signed CA / mkcert-style) in v1.x or v2.0?** | Open (Post-v1.0) | Many developers love `https://app.test`, but managing a Root CA in Windows Trust Store introduces real security & UAC complexity. Deferring keeps v1.0 crisp. |
| OQ-5 | **Default ports when `80`/`3306` are occupied on first launch?** | **Resolved (2026-12-28)** | Automatically detect conflicting process and **suggest** `8080` (Apache) / `3307` (MySQL). **Never** silently modify ports, **never** terminate/modify another app's process; explain conflict and require explicit user confirmation. |
| OQ-6 | **Auto-update mechanism for LocalDev Studio itself?** (Tauri updater plugin + signed releases) | Open (Phase 7) | Strongly recommended for v1.0+, requires Ed25519 updater key + Windows Authenticode certificate. |
| OQ-7 | **Multi-MySQL-version simultaneous running?** | Open (Phase 3) | Architecture supports named instances on distinct ports (`3306`, `3307`); confirm whether UI exposes multiple instances in v1.0 or focuses on 1 active instance + safe version migration. |
| OQ-8 | **Visual Studio Build Tools setup on current dev machine?** | **Resolved (2026-12-28)** | Implement prerequisite detection for Rust MSVC toolchain & VS C++ Build Tools. Display clear instructions + official Microsoft download link; allow opening installer only after confirmation. **Never silently install or bundle VS Build Tools.** |
