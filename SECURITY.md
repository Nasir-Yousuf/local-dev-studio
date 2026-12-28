# LocalDev Studio — Security Architecture & Controls

**Document Status:** Draft v1.0 (Initial Planning Phase — Pending Review)  
**Date:** 2026-12-28

---

## 1. Security Posture & Threat Model

LocalDev Studio manages local executables, network servers, credentials, configuration files, and occasional privileged OS edits (`hosts`). Even though it targets local developer machines, a compromised dependency, malicious project name, or loose IPC command can lead to **local privilege escalation, arbitrary command execution, credential theft, or network exposure**.

### Key Assets Protected
1. Developer source code and Laravel `.env` secrets.
2. MySQL databases and credentials.
3. Windows `hosts` file and system privileges (Administrator token).
4. Developer's local network surface (preventing unintended LAN/public Wi-Fi exposure).
5. Runtime binary integrity (supply-chain protection against tampered PHP/MySQL/Apache/Composer archives).

### Threat Summary (STRIDE)

| Threat | Example Attack / Failure | Mitigation |
| :--- | :--- | :--- |
| **Command Injection** | Project name `foo; calc.exe` or crafted Composer package arg passed via `cmd.exe /c` | Never spawn a shell (`cmd.exe` / `powershell.exe`). Pass explicit `Command::new(exe).args([...])` arrays with strict allow-lists and regex validation. |
| **Arbitrary IPC / XSS-to-RCE** | Malicious content rendered in WebView2 invokes `shell:execute` or writes arbitrary files | Strict Tauri 2 capability ACLs; disable shell/fs wildcard plugins; escape/sanitize all log output rendered in React; strict CSP. |
| **Privilege Escalation** | Main app runs as Admin, so a bug in PHP/Laravel/Composer/WebView2 executes as Admin | Main app and all dev servers run **unelevated**. Only `localdev-helper.exe` elevates via `runas` for a single validated `hosts` operation. |
| **Credential Leakage** | MySQL password visible in `Win32_Process.CommandLine` (`-psecret`), SQLite, or logs | Store passwords in Windows Credential Manager; pass via short-lived owner-only `--defaults-extra-file`; redact secrets in `tracing` layer and UI exports. |
| **Supply-Chain Tampering** | Compromised download mirror, MITM, or MD5 collision on runtime archive | TLS via `rustls-tls-native-roots`; verify SHA-256/SHA-384 + detached GPG/OpenSSL signatures; never rely on MD5 alone. |
| **Zip Slip / Path Traversal** | Crafted ZIP with `..\..\Windows\...` or symlink escaping runtime directory | Reject `..`, drive letters, absolute paths, and unsafe symlinks during extraction; validate canonical destination prefix per entry. |
| **Network Exposure** | Dev app or MySQL listening on `0.0.0.0` on café/office Wi-Fi | Bind Apache and MySQL strictly to `127.0.0.1` by default. Explicit warning + confirmation required to change bind address. |
| **Hosts File Abuse** | Helper tricked into hijacking `google.com` or wiping user `hosts` entries | Helper enforces `*.test` TLD regex, `127.0.0.1`/`::1` IP allow-list, managed marker block isolation, and independent re-validation. |

---

## 2. Tauri 2 IPC & Capability Lockdown

1. **Minimal Capabilities (`src-tauri/capabilities/default.json`):**
   - Do **not** enable `tauri-plugin-shell` with open execution rights.
   - Do **not** grant broad `fs:allow-*` permissions to the frontend. All file reads/writes happen through narrow, validated Rust commands.
   - Allow `dialog:allow-open` only for picking folders/ZIP files and `opener:allow-open-url` strictly validated to `http://` / `https://` URLs matching registered local projects or official docs (and `open-path` restricted to validated project/log directories).
2. **Content Security Policy (CSP):**
   - Strict CSP in `tauri.conf.json`: `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src ipc: http://ipc.localhost;` (no remote scripts, no `eval`, no external tracking/analytics CDNs).
3. **Input Validation on Every Command:**
   - Enable `#[serde(deny_unknown_fields)]` on command input structs.
   - Validate identifiers (UUIDs, version strings, project names, domain labels, DB names, usernames) with strict allow-list regexes in Rust — never rely on frontend validation.
   - Canonicalize file paths and check they fall inside expected boundaries (e.g., `php.ini` editor only writes inside `<DataRoot>\config\php\<id>\`).

---

## 3. Zero Unrestricted Shell Execution Policy

- **Rule:** LocalDev Studio **never** exposes a generic `run_command(cmd_string)` IPC command and **never** invokes `cmd.exe /c` or `powershell.exe -Command` with interpolated user input.
- Every external tool invocation uses a **typed Rust command builder**:
  - **Composer:** Only curated subcommands (`create-project`, `install`, `update`, `require`, `remove`, `dump-autoload`, `validate`, `diagnose`, `self-update`). Package names validated against Composer regex (`^[a-z0-9]([_.-]?[a-z0-9]+)*/[a-z0-9](([_.]|-{1,2})?[a-z0-9]+)*$`).
  - **Artisan:** Only curated subcommands (`key:generate`, `migrate`, `migrate:status`, `db:seed`, `config:clear`, `cache:clear`, `route:list`, `storage:link`, `about`, `serve`) with typed flags (e.g., `--force`, `--seed`).
  - **MySQL CLI / `mysqldump`:** Fixed argument vectors constructed from validated DB identifiers (`^[a-zA-Z0-9_]{1,64}$`). Note: never interpolate SQL identifiers unescaped; use backtick-escaping *after* strict allow-list validation or parameterized statements where applicable.
  - **Apache `httpd.exe`:** Fixed flags only (`-t`, `-f`, `-d`, `-v`, `-V`).

---

## 4. Credential & Secret Protection

1. **Storage:**
   - Store MySQL root password and LocalDev-managed project DB passwords in **Windows Credential Manager** (`CredWriteW` / `CredReadW` / `CredDeleteW`) under namespaced targets like `LocalDevStudio/mysql/<instance-id>/root`.
   - SQLite stores only the **credential reference key**, never the password itself.
   - Laravel `.env` files naturally contain `DB_PASSWORD` because Laravel reads them at runtime; in LocalDev Studio's UI, mask secret values by default (`APP_KEY`, `*_PASSWORD`, `*_SECRET`, `*_TOKEN`, `*_KEY`).
2. **Process Invocation Without Password Leakage:**
   - **Never** pass `-p<password>` on the command line.
   - Write a temporary `.cnf` file into `<DataRoot>\cache\ipc\<uuid>.cnf` with:
     - **Explicit owner-only NTFS DACL** (granting full control solely to the current user SID, inheritance removed).
     - Pass `--defaults-extra-file=<path>` to `mysqladmin.exe` / `mysqldump.exe` / `mysql.exe`.
     - Zero/remove the file immediately in a RAII drop guard (even on error or cancellation).
     - Sweep and delete any orphaned `*.cnf` files inside `<DataRoot>\cache\ipc\` on app startup.
3. **Structured Log Redaction:**
   - Implement a centralized `redact_secrets(input: &str)` layer used by `tracing` formatters, task log writers, error DTOs, and diagnostic bundle exporters.
   - Redact:
     - Known registered passwords (in-memory redaction set synchronized on load/update).
     - Patterns matching `DB_PASSWORD=...`, `APP_KEY=...`, `--password=...`, `Authorization: Bearer ...`, `password="..."`.
   - Exclude raw `.env` files, `*.cnf` files, and Credential Manager exports from diagnostic `.zip` bundles.

---

## 5. Elevated Helper (`localdev-helper.exe`) Security Contract

Because `hosts` edits require Administrator privileges, `localdev-helper.exe` is treated as a **high-security boundary**:

1. **Single Purpose:** Only two operations: `apply-managed-hosts` and `remove-managed-hosts` (followed by `DnsFlushResolverCache`). Zero arbitrary file writes, zero arbitrary command execution.
2. **Independent Validation:** The helper **never** trusts the request JSON produced by the unelevated app:
   - Request file must be small (< 64 KB), valid JSON with `deny_unknown_fields`, matching schema version and recent timestamp (< 60 s expiry).
   - Every entry IP must be strictly `127.0.0.1` or `::1`.
   - Every hostname must strictly match `^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.test$` (no wildcards, no public TLDs, no `localhost`, no whitespace/CR/LF).
   - Maximum entry count cap (e.g., 500 entries).
3. **No Symlink / Junction Following:** Verify the target path resolves strictly to `%WINDIR%\System32\drivers\etc\hosts` without reparse-point redirection.
4. **Backup & Managed-Block Isolation:** Read existing `hosts`, write timestamped backup, replace **only** content between `# >>> LocalDev Studio Managed Start` and `# <<< LocalDev Studio Managed End`, write atomically, flush DNS, delete request file.
5. **Binary Protection:** In release builds, **Authenticode-sign** `localdev-helper.exe` and keep it in the NSIS-installed binary directory alongside the main app. Verify the helper's path is inside the current executable's directory before invoking `ShellExecuteW`.

---

## 6. Runtime Download & Extraction Safety

1. **Transport:** HTTPS only (`rustls-tls-native-roots`). Reject HTTP downgrades and unexpected redirects to non-allow-listed domains.
2. **Verification (before extraction!):**
   - **PHP:** Match SHA-256 against official `windows.php.net` `releases.json` metadata.
   - **MySQL:** Verify detached **GPG signature (`.asc`)** against pinned Oracle MySQL Release Engineering key (do **not** rely solely on MD5!).
   - **Apache Lounge:** Verify detached **PGP signature (`.asc`)** (and SHA-256 from signed catalog manifest if applicable).
   - **Composer:** Verify installer SHA-384 + official OpenSSL `.sig` verification on `composer.phar`.
   - **Local ZIP Import:** Compute and log SHA-256; display warning if no detached signature is supplied; still enforce Zip Slip & executable sanity checks.
3. **Safe Zip Extraction:**
   - Extract into a fresh staging directory `<DataRoot>\cache\staging\<uuid>\`.
   - Enforce maximum extracted file count and total decompressed byte limit (zip-bomb protection, e.g., 2 GB max for MySQL, 500 MB for PHP/Apache).
   - For every entry: reject absolute paths, `..` traversal components, NTFS alternate data streams (`:`), reserved Windows device names (`CON`, `PRN`, `NUL`, etc.), and symlinks/reparse points.
   - Only after extraction + smoke test (`php -v` / `httpd -v` / `mysqld --version`) succeeds, atomically rename into `<DataRoot>\runtimes\<kind>\<version-id>\`.

---

## 7. Windows Defender, SmartScreen & Code Signing

- **Production Releases:** Budget for **Authenticode code signing** (e.g., EV or trusted cloud signing like Azure Trusted Signing) for:
  - `LocalDev Studio.exe`
  - `localdev-helper.exe`
  - NSIS installer (`LocalDev-Studio-Setup.exe`)
  - Without signing, Windows SmartScreen warns users and UAC prompts for `localdev-helper.exe` display an intimidating *"Unknown Publisher"* dialog.
- **Windows Defender Performance:** Running `composer install` creates thousands of small files in `vendor/`, which real-time scanning slows dramatically. **Never** programmatically disable Defender or add exclusions silently. Instead, provide a clear optional guide in Doctor/Settings explaining how the developer can manually exclude `<DataRoot>\projects\` and `<DataRoot>\runtimes\` if they choose.

---

## 8. Security Checklist Before Public Beta

- [ ] No unrestricted shell execution commands exist anywhere in `src-tauri/src/commands/`.
- [ ] All IPC DTOs use `#[serde(deny_unknown_fields)]` and Rust-side validation.
- [ ] Zero passwords appear in SQLite, command-line args, task logs, or diagnostic exports (verified by automated test!).
- [ ] `localdev-helper.exe` fuzz/negative tests reject `.com`, `192.168.1.1`, CRLF injection, oversized payloads, and expired nonces.
- [ ] Zip-slip & zip-bomb unit tests pass.
- [ ] Apache and MySQL bind strictly to `127.0.0.1` by default (verified via `Get-NetTCPConnection`).
- [ ] CSP verified active in production build.
- [ ] `cargo audit` / `cargo deny` clean of critical vulnerabilities.
- [ ] Authenticode signing configured for installer, main exe, and elevated helper.
