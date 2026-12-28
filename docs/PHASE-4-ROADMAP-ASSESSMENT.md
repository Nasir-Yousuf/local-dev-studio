# LocalDev Studio — Phase 4 Technical Roadmap Assessment

**Document Status:** Assessment & Roadmap Proposal ONLY (Pending Review & Approval)  
**Date:** 2026-12-29  
**Verified Repository HEAD:** `bcaf00c` (`main`, clean working tree)  
**Scope:** Phase 4 — Local Domain Manager & Elevated UAC Helper  
**Implementation Status:** **Not implemented. Zero production files modified. Zero commits created. Windows `hosts` untouched.**

---

## 1. Existing Architecture Findings

All findings below are verified against the actual repository at commit `bcaf00c`.

### 1.1 Current Workspace & Baseline
- **Workspace crates (9):** `localdev-core`, `localdev-win`, `localdev-process`, `localdev-runtime`, `localdev-php`, `localdev-composer`, `localdev-apache`, `localdev-mysql`, and `src-tauri` (`localdev-studio`).
- **Tauri IPC surface:** **73** typed `#[tauri::command]` handlers in [src-tauri/src/lib.rs](file:///d:/local-dev/src-tauri/src/lib.rs).
- **Capabilities:** [src-tauri/capabilities/default.json](file:///d:/local-dev/src-tauri/capabilities/default.json) grants only `core:default` and `dialog:allow-open` (zero shell or wildcard filesystem plugins).
- **Execution model:** [src-tauri/tauri.conf.json](file:///d:/local-dev/src-tauri/tauri.conf.json) uses `"installMode": "currentUser"` and runs completely unelevated.
- **Host baseline (read-only metadata check):** `C:\Windows\System32\drivers\etc\hosts` (`880` bytes, `Archive`, last modified `2026-12-14 09:14:19`). Not modified or overwritten.
- **Verified stack baseline:** Real `Apache 2.4.71 VS18 → mod_fcgid 2.3.10 VS18 → PHP 8.4.29 NTS → HTTP` chain passing (`117/117` Rust tests, `0` ignored, `0` Clippy warnings, `9/9` Vitest).

### 1.2 Existing Components Reusable Directly in Phase 4

| Existing Component | Location | How Phase 4 Reuses It |
| :--- | :--- | :--- |
| **`backups_hosts_dir()` & `cache_ipc_dir()`** | [paths.rs](file:///d:/local-dev/crates/localdev-core/src/paths.rs#L139-L176) | `<DataRoot>\backups\hosts\` and `<DataRoot>\cache\ipc\` already exist and are created by `ensure_layout()`. |
| **`virtual_hosts` table & CRUD** | [db.rs](file:///d:/local-dev/crates/localdev-core/src/db.rs) | Table already stores `id, project_id, domain (UNIQUE), document_root, php_runtime_id, enabled, config_path, hosts_synced`. `VirtualHostDbRow` CRUD (`upsert_virtual_host`, `get_virtual_host`, `list_virtual_hosts`, `delete_virtual_host`) is already implemented. |
| **`backups` table (`kind = 'hosts'`)** | [db.rs](file:///d:/local-dev/crates/localdev-core/src/db.rs) | `CHECK (kind IN ('mysql', 'config', 'hosts'))` already supports recording `hosts` backups with SHA-256 and file size via `insert_backup` / `list_backups`. |
| **`projects` table (schema only)** | [db.rs](file:///d:/local-dev/crates/localdev-core/src/db.rs) | Exists for Phase 5 foreign keys (`virtual_hosts.project_id REFERENCES projects(id) ON DELETE SET NULL`). No `ProjectDbRow` CRUD yet — Phase 4 must keep `project_id` optional (`NULL`) so domains work before Phase 5. |
| **Apache VirtualHost engine** | [vhost.rs](file:///d:/local-dev/crates/localdev-apache/src/vhost.rs) | Handles `<VirtualHost>` generation, `httpd.exe -t`/`-S` validation, backup, atomic write, rollback, enable/disable, and safe removal. |
| **Default `<VirtualHost>` fix (`fbbe6b8`)** | [config.rs](file:///d:/local-dev/crates/localdev-apache/src/config.rs#L286-L295) | Already guarantees user VirtualHosts never hijack `Host: localhost` or `/__localdev_health`. |
| **`SecureTempFile` & `ensure_not_reparse_point`** | [secure_file.rs](file:///d:/local-dev/crates/localdev-win/src/secure_file.rs) | Protected owner-only NTFS DACL (`D:P(A;;FA;;;<current-user-SID>)`), `CREATE_NEW`, `FILE_FLAG_OPEN_REPARSE_POINT`, zero-overwrite `Drop`. Directly reusable for elevated helper request files. |
| **Secret redaction & structured logging** | `localdev-core` | Audit logging for every hosts apply/restore/rollback operation without leaking sensitive paths or tokens. |
| **`ConfirmDialog` & Sidebar slot** | [src/App.tsx](file:///d:/local-dev/src/App.tsx) | Sidebar already lists `Local Domains · Phase 4`. |

### 1.3 Gaps & Subtleties Identified
1. **`validate_server_name` in `vhost.rs` is too permissive for `hosts`:** It accepts `localhost` and arbitrary TLDs (e.g. `foo.com`, `foo.local`). Phase 4 **must** enforce a stricter RFC 2606 `.test`-only validator in `localdev-domains` **and independently** in `localdev-helper.exe`.
2. **`hosts_synced: false` is currently hardcoded** inside `localdev-apache::vhost::upsert_virtual_host`. Phase 4 needs a clean reconciliation helper (`sync_domain_hosts_status`) without tightly coupling `localdev-apache` to UAC elevation.
3. **Missing `windows-sys` feature flag in root [Cargo.toml](file:///d:/local-dev/Cargo.toml):** `Win32_UI_Shell` (`ShellExecuteExW`, `SHELLEXECUTEINFOW`, `SEE_MASK_NOCLOSEPROCESS`) is not yet enabled. (For DNS cache flushing, trade-offs between `dnsapi.dll`'s `DnsFlushResolverCache` and `ipconfig.exe /flushdns` are evaluated in Section 3.6.)
4. **No `localdev-helper` binary or packaging config yet:** [src-tauri/tauri.conf.json](file:///d:/local-dev/src-tauri/tauri.conf.json) has no `externalBin` / helper bundling entry yet.
5. **ErrorCode refinement:** [error.rs](file:///d:/local-dev/crates/localdev-core/src/error.rs) has `Cancelled` and `ValidationFailed`, but no dedicated `PermissionDenied` / `ElevationCancelled` / `Conflict` code to distinguish UAC cancellation from generic task cancellation or concurrent `hosts` modification.
6. **Note on `localdev-apache::vhost::render_vhost_conf`:** `VirtualHostSpec.php_runtime_id` currently writes `FcgidWrapper` + `FcgidCmdOptions`. Verified live with PHP `8.4.29` NTS, **but** when Apache listens on port `8080` (alternate conflict port), the browser URL is `http://myapp.test:8080/` — domain management must display the **effective port** alongside the domain name so users never assume port `80` when Laragon holds `80`.

---

## 2. Proposed Local Domain Manager Architecture

### 2.1 New Workspace Crates
Follow existing crate separation:

```text
crates/
├── localdev-domains/          # Pure Rust domain logic (NO elevation, NO Tauri)
│   └── src/
│       ├── lib.rs
│       ├── error.rs           # DomainError -> ApiError
│       ├── model.rs           # LocalDomain, DomainState, HostsEntry, HostsDiff, HelperRequest/Response
│       ├── validate.rs        # Strict RFC 2606 *.test validator & IPv4/IPv6 loopback allow-list
│       ├── hosts_parser.rs    # Lossless byte/EOL/encoding-preserving parser & managed-block codec
│       ├── hosts_diff.rs      # Deterministic diff builder, duplicate & conflict detector
│       ├── backup.rs          # Timestamped backup catalog & SHA-256 verification
│       ├── resolve.rs         # Hostname resolution probe (loopback check) + HTTP VirtualHost check
│       └── elevation.rs       # Unelevated client: builds SecureTempFile request + ShellExecuteExW(runas)
│
└── localdev-helper/           # Standalone minimal elevated binary (NO Tauri, NO Tokio, NO SQLite, NO network)
    └── src/
        └── main.rs            # Single-purpose: validate -> backup -> atomic write -> flush DNS -> exit JSON
```

**Why share `validate.rs` + `hosts_parser.rs` + `model.rs` between `localdev-domains` and `localdev-helper`?**
- Zero logic drift between the diff previewed in React and the bytes written by the elevated helper.
- `localdev-helper` stays tiny (pure sync Rust + `serde_json` + `sha2` + `windows-sys`, zero webview/async/SQLite/TLS surface!) while **independently re-validating every single rule**.

### 2.2 Domain Lifecycle & Explicit States
Every domain does **not** require a Phase 5 project, and **not** every project requires a domain. A domain record links optionally to `project_id` and directly to a `virtual_hosts` row (`vhost_id`).

| State | Meaning |
| :--- | :--- |
| `Draft` | Saved in metadata; neither VirtualHost nor `hosts` entry applied yet. |
| `VhostOnly` | Apache VirtualHost exists & passes `httpd.exe -t/-S`, but `hosts` file has no managed entry yet (still testable via `Host:` header). |
| `Active` | VirtualHost enabled **and** managed `hosts` entry confirmed synced (`hosts_synced = true`). |
| `Disabled` | User disabled the domain (VirtualHost disabled as `.conf.disabled`; managed `hosts` entry optionally removed or kept off). |
| `Conflict` | Domain clashes with an **unmanaged** (user/Laragon/XAMPP) `hosts` entry or a duplicate managed entry / mismatched IP. |
| `Drifted` | SQLite expects the domain synced, but live `hosts` file no longer contains the matching managed entry (external edit detected). |
| `Error` | Validation, VirtualHost, or resolution check failed. |

### 2.3 Core Domain Operations
- **Create domain:** Validate `*.test` name → check duplicate in SQLite & conflict against live `hosts` (read-only!) → optionally link to existing `project_id` and/or existing `virtual_host_id` (or create VirtualHost via `localdev-apache::vhost::upsert_virtual_host`) → mark `VhostOnly` until user explicitly confirms `hosts` sync.
- **Edit domain:** Change linked VirtualHost / document root / PHP NTS runtime / IPv6 `::1` opt-in / enabled state. If hostname changes, compute a diff removing the old managed entry and adding the new one (single UAC prompt!).
- **Enable / Disable:** Toggle VirtualHost (`set_virtual_host_enabled`) and update the desired managed `hosts` set. **Stopping Apache never disables or deletes a domain.**
- **Delete domain:** Remove **only** LocalDev-managed domain metadata (and optionally VirtualHost config with backup, never touching project files!) and preview removing **only** its managed `hosts` entry.
- **Diagnostics & Status:** Check (1) strict `*.test` validity, (2) VirtualHost file presence & `DocumentRoot` existence, (3) `hosts` sync/drift/conflict status (read-only), (4) live OS DNS resolution (`std::net::ToSocketAddrs`), (5) live HTTP response through Apache when running.

### 2.4 Strict `.test` Validation Rules
- Lowercase ASCII only; trim surrounding whitespace.
- Must end with `.test` (RFC 2606 reserved TLD — can never collide with real public domains!).
- Rejects bare `test`, `.test`, `localhost`, `*.test` (wildcards), IP literals, ports (`:8080`), schemes (`http://`), paths (`/`), whitespace, underscores, quotes, `#`, null bytes, and CR/LF.
- Total length `<= 253` chars; each label `1..=63` chars matching `^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$`.
- Optional maximum managed entries cap: **500** entries.
- Allowed IP mappings: strictly **`127.0.0.1`** (default) and optional **`::1`** (opt-in IPv6 loopback). Never arbitrary LAN or public IPs.

---

## 3. Windows `hosts` File Management Design

Target path (resolved dynamically via `%SystemRoot%` / `GetWindowsDirectoryW`, **never** hardcoded blindly):
`%WINDIR%\System32\drivers\etc\hosts`

### 3.1 Lossless Parsing & Managed-Block Isolation
Preserve **everything outside the managed marker block byte-for-byte** (comments, tabs, inline comments, trailing whitespace, UTF-8/UTF-8-BOM/ASCII bytes, and original `CRLF` vs `LF` line endings):

```text
# ... all existing user, Laragon, XAMPP, Docker, or OS entries untouched ...

# >>> LocalDev Studio Managed Start (do not edit inside this block)
127.0.0.1 myapp.test
127.0.0.1 laravel-app.test
# <<< LocalDev Studio Managed End
```

Parser invariants:
1. **Exact single pair of markers** (or zero markers when first installed). If duplicate start markers, duplicate end markers, inverted order, or unclosed marker are found → **HARD REFUSE** (`HostsMalformedMarkers`) and never touch the file.
2. **UTF-8 BOM handling:** Detect and preserve leading `\xEF\xBB\xBF` if present; detect dominant line ending (`\r\n` vs `\n`) and reuse it for inserted lines.
3. **Non-UTF-8 resilience:** Validate only lines inside the managed block as ASCII/UTF-8; preserve arbitrary valid legacy Windows-1252/ANSI bytes outside the block unmodified by working on raw `&[u8]` slices segmented around the byte offsets of the markers!
4. **Conflict & duplicate detection (outside managed block):**
   - Parse active (non-comment) lines outside the managed block to extract `(ip, hostnames[])`.
   - If a requested `*.test` domain already maps to `127.0.0.1` / `::1` outside the block (e.g., Laragon entry), report **`Conflict (ExternalLoopback)`** — do **not** remove or duplicate it.
   - If it maps to a *different* IP outside the block (e.g. `192.168.1.50`), report **`Conflict (ExternalNonLoopback)`** and block adding a conflicting managed entry unless the user resolves it manually.
   - If duplicate entries exist *inside* the managed block, deduplicate deterministically on next apply.
5. **Clean removal:** When the desired managed entry list becomes empty, remove the entire managed block (including marker lines and the single separator blank line added by LocalDev) so `hosts` returns clean!

### 3.2 Atomic, Recoverable Write Algorithm (Inside `localdev-helper.exe`)
1. Resolve `%WINDIR%\System32\drivers\etc\hosts` and confirm neither `drivers\`, `etc\`, nor `hosts` is a Windows reparse point (`ensure_not_reparse_point`).
2. Read raw bytes of existing `hosts` and compute **SHA-256 (`live_hash`)**.
3. **TOCTOU check:** Assert `live_hash == request.expected_hosts_sha256` (exact hash captured when the user approved the diff!). If mismatch → abort with `ConcurrentModification` so user re-previews fresh diff.
4. Compute exact candidate bytes in memory and re-parse candidate to confirm:
   - Bytes **before** the managed block are identical to original.
   - Bytes **after** the managed block are identical to original.
   - Only valid `*.test` → `127.0.0.1`/`::1` lines appear inside the block.
5. **Pre-write backup:** Copy original `hosts` to a helper-validated backup path inside `<DataRoot>\backups\hosts\hosts.<YYYYMMDD-HHMMSS-mmm>.bak` (or helper writes a primary fallback backup in `etc\hosts.localdev.bak` if `<DataRoot>` path isn't safely writable — see Section 5 on cross-privilege path risks!). **Recommended:** Let the **unelevated** parent store the verified backup copy from the read-only snapshot *and* have the elevated helper write a single sibling `hosts.localdev.last.bak` (no user-controlled backup path passed to the elevated helper!). Wait — that completely eliminates arbitrary-file-write risk via a spoofed `backup_path`!
6. **Same-directory atomic write:** Create `etc\hosts.localdev.<uuid>.tmp` with `CREATE_NEW` + `FILE_FLAG_OPEN_REPARSE_POINT`, write bytes, call `sync_all()`, close handle.
7. **Replace target:** Call `MoveFileExW(tmp, hosts, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` with bounded retries (e.g., 5 attempts × 150 ms) for transient `ERROR_SHARING_VIOLATION` from antivirus/DNS Client. On final failure, unlink `.tmp` and return structured error leaving original `hosts` intact.
8. **Post-write verification:** Re-read `hosts`, compute SHA-256, confirm it matches candidate hash; if mismatch (rare), immediately restore from `hosts.localdev.last.bak`.
9. **Read-only attribute handling:** If `hosts` has `FILE_ATTRIBUTE_READONLY`, do **not** silently strip attributes without reporting clearly — surface `PermissionDenied` / `ReadOnlyHostsFile` with clear remediation.

### 3.3 IPv4 & IPv6 Behavior
- Default: write `127.0.0.1 <domain>` (matches Apache default `Listen 127.0.0.1:<port>`).
- Optional per-domain `include_ipv6`: also write `::1 <domain>` **only** when Apache is also bound to `::1` or dual-stack, otherwise browsers trying IPv6 first may stall ~1–2 s waiting for RST before falling back to IPv4!
- Document this clearly in the UI tooltip so developers avoid mysterious `localhost` latency.

### 3.4 DNS Cache Flush & Resolution Verification
- **DNS cache flush options:**
  - Option A: Dynamically call `DnsFlushResolverCache()` from `dnsapi.dll` (zero child process flash, instant, standard Windows mechanism used by tools for decades, though note it is not in Microsoft's public SDK headers).
  - Option B: Invoke `%WINDIR%\System32\ipconfig.exe /flushdns` via direct argv (`CREATE_NO_WINDOW`, zero shell). Fully documented Microsoft CLI, ~100 ms overhead.
  - **Recommendation:** Use `%WINDIR%\System32\ipconfig.exe /flushdns` directly (Option B) for maximum long-term OS compatibility and clean auditability, with graceful non-fatal warning if the DNS Client service is disabled.
- **Hostname resolution verification (unelevated, after helper succeeds):**
  - Resolve `(domain, port)` via `std::net::ToSocketAddrs` (with timeout via `spawn_blocking` / short poll).
  - Confirm resolved IP(s) are strictly loopback (`127.0.0.1` or `::1`).
  - Note: Do **not** declare failure solely because Apache is stopped — report DNS status (`Resolves to 127.0.0.1`) separately from HTTP status (`Apache stopped` vs `HTTP 200 OK`).

---

## 4. Elevated UAC Helper Architecture

### 4.1 Architecture Options Evaluated

| Option | Pros | Cons | Verdict |
| :--- | :--- | :--- | :--- |
| **A. Separate minimal binary `localdev-helper.exe`** | Tiny attack surface (~1 MB, no WebView2/Tokio/SQLite/TLS); clean UAC publisher prompt; independent re-validation; zero risk of main app retaining admin token. | Requires bundling one extra binary alongside `localdev-studio.exe` and code-signing both in Phase 7. | **RECOMMENDED** |
| **B. Re-launch `localdev-studio.exe --elevated-hosts`** | Single binary. | Large elevated attack surface (links WebView2, Tauri, SQLite, MySQL, Reqwest); harder to audit; higher risk of accidental UI init or single-instance conflict. | Rejected |
| **C. Persistent elevated Windows service** | No repeated UAC prompts. | Violates "no Windows services", "no persistent admin privileges", huge local privilege escalation surface if IPC is flawed. | Rejected |
| **D. Run entire app as Administrator** | Trivial `hosts` writes. | Violates core security posture; PHP/Laravel/Composer/WebView2 bugs become Admin RCE; breaks drag-drop & user env isolation. | Rejected |

### 4.2 Elevation & Parent-Child IPC Flow

```mermaid
sequenceDiagram
    participant UI as React UI (Unelevated)
    participant App as Tauri Rust Host (Unelevated)
    participant IPC as SecureTempFile (cache\ipc\*.json)
    participant UAC as Windows UAC (runas)
    participant Helper as localdev-helper.exe (Elevated)
    participant Hosts as System32\drivers\etc\hosts

    UI->>App: domain_preview_hosts_diff()
    App->>Hosts: Read-only parse + SHA-256 snapshot
    App-->>UI: HostsDiffPreview (before, after, expected_sha256, conflicts)
    UI->>UI: User reviews diff & clicks Confirm
    UI->>App: domain_apply_hosts_diff(approved_sha256, entries)
    App->>App: Back up current hosts -> backups\hosts\hosts.<ts>.bak
    App->>IPC: Write request JSON (owner-only DACL, nonce, 60s expiry)
    App->>IPC: Write empty response path stub? NO -> pass response file path inside cache\ipc\
    App->>UAC: ShellExecuteExW("runas", helper_exe, "--request <req> --sha256 <hex>")
    alt User cancels UAC (ERROR_CANCELLED = 1223)
        UAC-->>App: ElevationCancelled
        App->>IPC: Drop/zero-wipe request file
        App-->>UI: ApiError(ElevationCancelled) — hosts untouched
    else User approves UAC
        UAC->>Helper: Spawn elevated (standard user token -> Admin token)
        Helper->>Helper: Validate own exe path, no reparse point on req file
        Helper->>IPC: Open req (OPEN_REPARSE_POINT), cap 64KB, verify SHA-256 == argv!
        Helper->>Helper: Strict schema (deny_unknown_fields), expiry, *.test, loopback IPs
        Helper->>Hosts: Open, verify NOT reparse point, verify SHA-256 == expected_hosts_sha256
        Helper->>Hosts: Save sibling hosts.localdev.last.bak, atomic write, verify post-hash
        Helper->>Helper: Flush DNS (ipconfig.exe /flushdns, CREATE_NO_WINDOW)
        Helper->>IPC: Write structured JSON response (status, new_hash, error)
        Helper-->>App: Exit code (0=OK, non-zero=typed code)
    end
    App->>App: WaitForSingleObject(hProcess, 60s), read response, zero-wipe req/resp
    App->>App: Update SQLite hosts_synced & backups row
    App-->>UI: HostsApplyResult + audit log entry
```

### 4.3 Helper CLI & Contract (Zero Unrestricted Execution)
`localdev-helper.exe` accepts **only two** tightly constrained flag forms:
- `--request <abs-path-to-json> --sha256 <64-hex>`
- `--version` (prints version for unelevated diagnostics)

Request JSON schema (`#[serde(deny_unknown_fields)]`):
```json
{
  "schema": 1,
  "nonce": "<uuid-v4>",
  "created_at": "2026-12-29T01:00:00Z",
  "expires_at": "2026-12-29T01:01:00Z",
  "operation": "apply_managed_hosts",
  "expected_hosts_sha256": "<64-hex>",
  "entries": [
    { "ip": "127.0.0.1", "domain": "myapp.test" }
  ]
}
```
Supported `operation` values:
1. `"apply_managed_hosts"` — replaces ONLY the managed block with `entries` (empty list removes managed block cleanly).
2. `"remove_managed_hosts"` — removes ONLY the managed block (ignores `entries`, must be empty).
3. `"restore_backup"` *(optional, Phase 4 milestone or deferred)* — Wait: restoring arbitrary paths passed by unelevated callers introduces risk! Safer approach: to restore a previous backup, the unelevated app parses the selected backup's managed entries, previews the diff, and submits a normal `"apply_managed_hosts"` request (so the helper **never** accepts arbitrary filesystem source paths for `hosts`!).

### 4.4 Timeout, Cancellation, Audit Logging & Interruption Recovery
- **Timeout:** Parent waits on `SHELLEXECUTEINFOW.hProcess` via `WaitForSingleObject` bounded to **60 s** (after UAC spawns the process). Note: UAC prompt wait itself is interactive until the user accepts or cancels (`ERROR_CANCELLED = 1223`). Never force-kill an elevated helper mid-write.
- **Helper path verification:** Before calling `ShellExecuteExW`, confirm `helper_exe` resolves to `<dir-of-current-exe>\localdev-helper.exe` (or configured sidecar path) and is **not** a reparse point. In release builds (Phase 7), Authenticode-sign both executables.
- **Response channel:** Helper writes structured JSON to `<request>.resp` (using `CREATE_NEW` + `FILE_FLAG_OPEN_REPARSE_POINT` inside the same owner-only directory, inheriting owner read access or explicit DACL granting read to the original user SID — wait: if elevated Admin writes `<request>.resp`, verify the unelevated user SID has read access, or use an explicit SDDL granting `SYSTEM`/`Admins`/`<caller-SID>`!). *Simpler alternative:* pass exit codes for the exact outcome (`0` = ok, `10` = validation failed, `11` = request hash mismatch, `12` = hosts hash/TOCTOU mismatch, `13` = malformed markers, `14` = reparse point refused, `15` = io/sharing error, `16` = dns flush warning) + optional response file, so even if response file ACL fails, the exit code is deterministic and safe!
- **Audit log:** Unelevated app writes structured `tracing::info!` / `warn!` record (`operation`, `nonce`, `entry_count`, `hosts_hash_before`, `hosts_hash_after`, `backup_id`, `outcome`, `duration_ms`) — zero secrets logged.
- **Crash/interruption recovery:** On startup, sweep stale `localdev-hosts-*.json` / `.resp` files in `<DataRoot>\cache\ipc\` (reusing `cleanup_stale_secure_files` pattern!). Next Domain panel open compares live `hosts` hash & entries against SQLite and surfaces any `Drifted` state clearly.

---

## 5. Security Threat Model

| # | Threat | Risk | Concrete Mitigation |
| :--- | :--- | :--- | :--- |
| 1 | **Malformed / malicious domain names** (`google.com`, `*.test`, `a.test\r\n1.2.3.4 bank.com`) | Critical | Strict RFC 2606 `.test`-only validator enforced independently in UI, `localdev-domains`, **and** `localdev-helper.exe`. Rejects CR/LF, spaces, wildcards, non-`.test`, IP literals, and `localhost`. |
| 2 | **Path traversal / arbitrary file write via helper** | Critical | Helper accepts **no** target path and **no** backup source path in request JSON. Target is always dynamically resolved `%WINDIR%\System32\drivers\etc\hosts`; sibling backup is fixed `hosts.localdev.last.bak`. |
| 3 | **Argument injection via `ShellExecuteExW`** | High | Never pass domain names on argv. Pass only `--request <validated-path> --sha256 <64-hex>` with strict formatting; no shell invocation. |
| 4 | **Request file tampering / IPC spoofing (between diff preview & UAC)** | High | `SecureTempFile` owner-only DACL (`D:P(A;;FA;;;<SID>)`) + parent passes `--sha256 <request-sha256>` + helper re-verifies SHA-256 **before** parsing + `nonce` + 60 s `expires_at` + `#[serde(deny_unknown_fields)]` + `< 64 KB` cap. |
| 5 | **Unauthorized helper invocation by another local process** | Medium | Helper still enforces `*.test`-only + `127.0.0.1`/`::1`-only + managed-block isolation + valid `expected_hosts_sha256` + Windows UAC consent prompt on every run. |
| 6 | **TOCTOU & concurrent `hosts` modification** | High | Request carries `expected_hosts_sha256` from preview snapshot. Helper re-hashes live `hosts` immediately before replacement and aborts with exit `12` (`ConcurrentModification`) on mismatch. |
| 7 | **Symlink / junction / reparse-point attacks** | Critical | Check `FILE_ATTRIBUTE_REPARSE_POINT` on `request`, `drivers\`, `etc\`, `hosts`, `hosts.localdev.last.bak`, and temp file. Open with `FILE_FLAG_OPEN_REPARSE_POINT` and refuse any reparse point. |
| 8 | **Hosts-file corruption / wiping user entries** | Critical | Byte-preserving segmented parser; pre-write assertion that prefix and suffix bytes outside markers are 100% identical; malformed markers cause hard abort. |
| 9 | **Partial write / crash mid-replace** | High | Same-directory `.tmp` + `sync_all()` + `MoveFileExW(REPLACE_EXISTING \| WRITE_THROUGH)` + post-write SHA-256 verification + `hosts.localdev.last.bak` fallback restore. |
| 10 | **Unexpected helper termination / UAC cancel** | Medium | Cancel (`ERROR_CANCELLED = 1223`) returns clean non-fatal error, leaves `hosts` untouched, wipes request file. Never force-kill helper during write. |
| 11 | **Third-party / Laragon / XAMPP `hosts` entries** | High | Read-only conflict detector flags existing external entries for the same `*.test` name. Never removes or overwrites entries outside LocalDev's marker block. |
| 12 | **Unintended helper binary hijacking** | High | Load helper strictly from `current_exe().parent().join("localdev-helper.exe")`, reject reparse points, and Authenticode-sign in Phase 7. |

---

## 6. SQLite Schema & Migration Proposal (Additive V4)

**Check against existing V3 schema:** [db.rs](file:///d:/local-dev/crates/localdev-core/src/db.rs) already has `virtual_hosts` and `backups` (`kind = 'hosts'`). To keep `virtual_hosts` as the single source of truth for Apache configs **without** duplicating domain metadata, **Migration V4** adds minimal columns to `virtual_hosts` (automatic `VACUUM INTO` backup to `metadata.sqlite.v3.bak` before migrating!):

```sql
-- Proposed additive Migration V4 (NOT applied yet)
ALTER TABLE virtual_hosts ADD COLUMN include_ipv6 INTEGER NOT NULL DEFAULT 0;
ALTER TABLE virtual_hosts ADD COLUMN desired_hosts_sync INTEGER NOT NULL DEFAULT 0;
ALTER TABLE virtual_hosts ADD COLUMN last_hosts_hash TEXT;
ALTER TABLE virtual_hosts ADD COLUMN last_synced_at TEXT;
ALTER TABLE virtual_hosts ADD COLUMN last_error TEXT;
```

**Why extend `virtual_hosts` instead of creating a duplicate `domains` table?**
- Existing `virtual_hosts.domain` already has `UNIQUE NOT NULL`, `project_id` FK (`ON DELETE SET NULL`), `php_runtime_id` FK, `enabled`, `config_path`, and `hosts_synced`.
- Eliminates dual-table drift between VirtualHosts and domains.
- Note on projects: `project_id` remains `NULL`-able until Phase 5 adds `ProjectDbRow` CRUD — domains work standalone today and attach to projects seamlessly in Phase 5.
- Note on backups: reuse existing `backups` table with `kind = 'hosts'` and `target_id = 'windows-hosts'`.
- *Alternative considered:* Separate `domains` table allowing multiple alias domains (`ServerAlias`) per VirtualHost. Deferred unless explicitly requested (OQ-4.1 below).

---

## 7. Integration With Existing Services & Expected Lifecycle

```mermaid
flowchart LR
    P["Project\n(Optional, Phase 5)"] --> VH["Apache VirtualHost\n(localdev-apache/vhost.rs)"]
    VH --> DOM["Local Domain Entry\n(*.test, virtual_hosts row)"]
    DOM --> DIFF["Diff Preview & Confirm\n(localdev-domains, unelevated)"]
    DIFF --> UAC["localdev-helper.exe\n(UAC runas, single-op)"]
    UAC --> HOSTS["Windows hosts\n+ ipconfig /flushdns"]
    HOSTS --> RES["DNS Probe\n(127.0.0.1 / ::1)"]
    RES --> HTTP["Apache HTTP Check\n(http://<domain>:<port>/)"]
```

- **Create project (Phase 5) → Create VirtualHost (Phase 3F) → Register local domain (Phase 4) → Preview & apply `hosts` diff (UAC) → Verify hostname resolution → Verify Apache HTTP response.**
- **Apache stopped:** Domain stays `Active` in SQLite and keeps its managed `hosts` entry; UI shows `DNS: 127.0.0.1` + `HTTP: Apache stopped` (never deletes a domain just because Apache is stopped).
- **Domain disabled:** VirtualHost renamed to `.conf.disabled` (re-validated via `httpd.exe -t/-S`); user chooses whether to remove the managed `hosts` entry (diff preview + UAC) or leave VirtualHost disabled only.
- **Domain deleted:** Confirms deletion → backs up & removes VirtualHost config (never touches project files!) → previews & removes only that domain's managed `hosts` entry via helper → deletes SQLite row.
- **Recovery on startup:** Re-runs read-only `hosts` drift detection comparing SQLite `virtual_hosts` (`hosts_synced = 1`) against live managed block in `hosts`. Marks mismatched entries `Drifted` with a one-click **Re-sync Hosts…** button (never silently elevates!).

---

## 8. Tauri IPC Design (Unelevated, Typed)

New proposed commands in `src-tauri/src/lib.rs` (all DTOs use `#[serde(deny_unknown_fields)]`):

| Command | Input | Output | Elevation |
| :--- | :--- | :--- | :--- |
| `domain_list` | `()` | `Vec<DomainStatusView>` | None (read-only) |
| `domain_validate_name` | `{ domain: String }` | `DomainValidationResult` | None |
| `domain_preview_hosts_diff` | `{ desired_entries?: Vec<DomainEntryInput> }` | `HostsDiffPreview` (diff lines, conflicts, `expected_hosts_sha256`, `request_sha256`) | None (read-only) |
| `domain_apply_hosts_diff` | `{ expected_hosts_sha256: String, entries: Vec<DomainEntryInput>, confirmed: bool }` | `HostsApplyResult` | **UAC via `localdev-helper.exe`** |
| `domain_remove_managed_hosts` | `{ expected_hosts_sha256: String, confirmed: bool }` | `HostsApplyResult` | **UAC via `localdev-helper.exe`** |
| `domain_list_hosts_backups` | `()` | `Vec<BackupDbRow>` | None |
| `domain_check_resolution` | `{ id: String }` | `DomainCheckResult` (DNS IPs + optional HTTP status/port) | None |
| `domain_set_ipv6` | `{ id: String, include_ipv6: bool }` | `VirtualHostDbRow` | None |

Safety invariants:
- `domain_apply_hosts_diff` and `domain_remove_managed_hosts` refuse `confirmed: false` in Rust (never trust frontend modal state alone).
- Zero unrestricted command/file-write IPC commands.
- New `ErrorCode` variants recommended: `PermissionDenied`, `ElevationCancelled`, `Conflict`.

---

## 9. Frontend Integration Proposal

Keep the existing compact Laragon-inspired layout in [src/App.tsx](file:///d:/local-dev/src/App.tsx):
- Promote **Local Domains** from `Upcoming Modules` into the active sidebar navigation (replacing the static `Phase 4` label once implemented).
- Compact **Local Domains** view showing:
  1. **Status banner:** Managed `hosts` block state (`Synced`, `Drifted`, `Conflict`, `Not initialized`), effective Apache port (e.g. `:8080` or `:80`), read-only **Refresh & Check DNS** button, **Preview Hosts Sync…** button, and **Remove All Managed Entries…** button.
  2. **Domain table:** Domain (`myapp.test`), Effective URL (`http://myapp.test:8080/` — clickable via allow-listed opener only for validated `*.test` loopback URLs!), Linked VirtualHost/DocRoot, PHP version, `hosts` badge, DNS/HTTP check badge, Enable/Disable, Check, Remove.
  3. **Hosts Diff Confirmation Modal:** Exact unified before/after preview (showing **only** LocalDev's managed block changes + warning that a single Windows UAC prompt will appear), conflicts highlighted, Apply disabled until checkbox/confirmation clicked.
  4. **Backups drawer/list:** Read-only list of `<DataRoot>\backups\hosts\` snapshots with **Preview Restore…** (reuses `domain_apply_hosts_diff` — zero arbitrary source-path writes).
- Re-use existing `ApacheManagerSection.tsx` VirtualHost list so both views share the same `virtual_hosts` state.

---

## 10. Testing & Recovery Strategy

### 10.1 Automated Unit & Temp-File Integration Tests (Zero UAC, Zero Real `hosts` Touched!)
Every test below runs safely inside `tempfile::tempdir()` on every commit:
- **Domain validator:** accepts `myapp.test`, `laravel-app.test`, `api.client.test`; rejects `localhost`, `test`, `.test`, `*.test`, `evil.com`, `app.dev`, `app.local`, `app.test:8080`, `a..test`, `-a.test`, `a-.test`, `a.test\r\n1.2.3.4 x`, `a_b.test`, unicode homographs, >253 chars, >63-char label.
- **Lossless `hosts` parser & codec:** empty file, default Windows hosts, comments, inline comments, tabs, mixed/CRLF/LF endings, UTF-8 BOM, non-UTF-8 bytes outside markers, repeated idempotent apply, clean full removal, duplicate/inverted/unclosed marker refusal.
- **Conflict & duplicate detection:** detects external `127.0.0.1 myapp.test`, external `192.168.1.50 myapp.test`, internal duplicates; confirms external lines remain untouched byte-for-byte.
- **Atomic write & rollback (on temp file):** verifies temp-file write + replace + SHA-256 post-check, rollback on simulated failure, read-only attribute error handling, TOCTOU hash mismatch refusal.
- **`localdev-helper` CLI validation tests (unelevated `--dry-run` or temp-target feature? NO — keep target fixed in release, factor core `process_request(req_path, expected_sha, hosts_path)` so unit/integration tests run the EXACT helper logic on temp files without a backdoor flag in the shipped binary!):**
  - Rejects unknown JSON fields, >64 KB payload, expired nonce (>60 s), request SHA-256 mismatch, non-`.test` domain, non-loopback IP, >500 entries, reparse point/symlink request file, stale `expected_hosts_sha256`.
- **VirtualHost + Domain integration:** real Apache `2.4.71` + `mod_fcgid 2.3.10` + `PHP 8.4.29 NTS` serving `Host: myproject.test` while `hosts` remains untouched (isolated verification).

### 10.2 Controlled Real Windows UAC & `hosts` Tests (Explicitly Approved Only!)
Executed interactively (or in Windows Sandbox / dedicated VM) **only after explicit user approval**:
1. Capture baseline SHA-256 & backup of `C:\Windows\System32\drivers\etc\hosts`.
2. **UAC cancel test:** Click Apply → click **No** on UAC → confirm clean `ElevationCancelled`, zero file change (hash identical).
3. **UAC approve test:** Apply `localdev-phase4-smoke.test` → confirm **exactly one** UAC prompt → confirm user entries unchanged byte-for-byte → confirm DNS resolves to `127.0.0.1` → confirm live HTTP `200` from Apache VirtualHost.
4. **Concurrent modification test:** Verify modified `hosts` between preview and apply aborts with `ConcurrentModification`.
5. **Clean removal test:** Remove managed entry → confirm `hosts` restored byte-for-byte to baseline SHA-256!

---

## 11. Implementation Milestones & Acceptance Criteria

| # | Milestone | Crates / Files | Dependencies | Security & Tests | Acceptance Criteria | Est. Complexity |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **M1** | **`localdev-domains` core models, strict `.test` validator & lossless `hosts` parser/diff** | New `crates/localdev-domains` (`model.rs`, `validate.rs`, `hosts_parser.rs`, `hosts_diff.rs`, `error.rs`) | `localdev-core`, `serde`, `serde_json`, `sha2`, `chrono`, `uuid`, `thiserror` | Strict RFC 2606 regex, byte-preserving codec, malformed-marker refusal, conflict detection. Unit tests on fixtures. | All validation/parsing/diff/conflict unit tests pass; 0 Clippy warnings; zero `hosts` writes. | Medium |
| **M2** | **SQLite Migration V4 & `virtual_hosts` domain metadata** | `crates/localdev-core/src/db.rs`, `error.rs` (new `ErrorCode`s) | M1 | `VACUUM INTO` backup before V3→V4 migration; additive columns only; non-breaking for existing rows. | V3→V4 migration test passes with backup verified; CRUD round-trips cleanly. | Low |
| **M3** | **Standalone `localdev-helper.exe` (sync, minimal, atomic)** | New `crates/localdev-helper` (`Cargo.toml`, `src/main.rs`), `localdev-domains` (`apply.rs` pure target-parameterized helper core) | M1, `localdev-win` (`ensure_not_reparse_point`) | **No** path args for target/backup in shipped binary; re-checks request SHA-256, expiry, reparse points, `hosts` TOCTOU hash, atomic write + sibling `.bak`, `ipconfig.exe /flushdns`. Negative tests via core fn on temp files. | Release `localdev-helper.exe` compiles cleanly; 100% negative/fuzz/rollback/reparse tests pass on temp files. | High |
| **M4** | **Unelevated UAC elevation client, backup catalog & resolution probe** | `crates/localdev-domains` (`elevation.rs`, `backup.rs`, `resolve.rs`), root `Cargo.toml` (`Win32_UI_Shell`) | M1, M2, M3 | `SecureTempFile` request, helper path strictly beside `current_exe()`, `ShellExecuteExW("runas")`, `ERROR_CANCELLED` handling, 60 s wait, stale IPC cleanup, DNS/HTTP check. | Compiles cleanly; unit tests cover backup catalog, stale cleanup, helper path check, DNS loopback probe. | Medium |
| **M5** | **Tauri IPC commands & Apache VirtualHost sync** | `src-tauri/src/lib.rs`, `src-tauri/tauri.conf.json` (helper packaging note), `crates/localdev-apache` (optional sync hook) | M2, M4 | `deny_unknown_fields`, `confirmed: bool` enforced in Rust, audit logging, drift check on startup. Zero shell plugins added. | `cargo clippy --workspace --all-targets -- -D warnings` clean; all IPC handlers typed & validated. | Medium |
| **M6** | **Compact Local Domains UI & Diff Confirmation Modal** | `src/types/ipc.ts`, `src/api/client.ts`, `src/features/domains/DomainsPanel.tsx`, `src/App.tsx`, `src/test/App.test.tsx` | M5 | Diff modal requires explicit confirmation; effective port displayed; conflicts clearly highlighted; no silent UAC. | `tsc --noEmit`, Vitest (new DomainsPanel tests), and Vite build pass. | Medium |
| **M7** | **Isolated Integration Tests, Controlled UAC Verification & Docs** | `src-tauri/tests/domains_integration.rs`, `PHASE-4-VERIFICATION.md`, `ROADMAP.md`, `TESTING-STRATEGY.md`, `ARCHITECTURE.md` | M6 | Full automated suite on temp files + **user-approved** interactive UAC cancel/apply/restore smoke test. | All automated checks green + approved real UAC test evidence documented; clean working tree. | Medium |

**Recommended Implementation Order:** `M1 → M2 → M3 → M4 → M5 → M6 → M7` (commit and verify each milestone incrementally; **never** bundle M3 + M5 + M6 into one commit).

---

## 12. Risks, Dependencies & Unresolved Questions

### Key Risks
1. **Unsigned `localdev-helper.exe` UAC prompt:** Until Authenticode code signing is configured in Phase 7, Windows UAC displays *"Unknown Publisher"* (normal during dev/alpha, must be documented honestly and fixed before public beta).
2. **Antivirus / DNS Client file locking on `hosts`:** Security tools occasionally monitor or briefly lock `hosts`. Bounded retry on `MoveFileExW` + clear error message (never loop forever or disable Defender!) handles this gracefully.
3. **IPv6 `::1` fallback delays:** Opt-in IPv6 mapping must warn users if Apache is bound solely to `127.0.0.1`.
4. **Effective port visibility:** When Laragon occupies port `80` (as on this workstation!), LocalDev Apache listens on `8080`, so URLs are `http://myapp.test:8080/`. UI must clearly display the active port.
5. **Tauri 2 NSIS sidecar packaging:** Verify `localdev-helper.exe` lands cleanly alongside `localdev-studio.exe` (or check `externalBin` naming convention `<name>-x86_64-pc-windows-msvc.exe` vs `resources`) before Phase 7 bundling.

### Open Questions — Approved Decisions (2026-12-29)

| ID | Decision | Approved Choice | Reason |
| :--- | :--- | :--- | :--- |
| **OQ-4.1** | Domains per VirtualHost | **One primary domain** | Simpler implementation; reuses existing `virtual_hosts.domain UNIQUE` constraint. |
| **OQ-4.2** | DNS flushing | **`%WINDIR%\System32\ipconfig.exe /flushdns`** | Uses the official Windows utility (`CREATE_NO_WINDOW`). |
| **OQ-4.3** | Disable domain | **Disable Apache VirtualHost; optional `hosts` removal** | Avoids unnecessary UAC prompts. |
| **OQ-4.4** | Real `hosts`-file test | **Deferred to separate approval gate at M7** | System-wide `hosts` edits require separate explicit approval. |
| **OQ-4.5** | `ErrorCode` additions | **Approved all three** (`PermissionDenied`, `ElevationCancelled`, `Conflict`) | Better typed error handling across IPC. |

**Mandatory Invariants Reaffirmed:**
1. Elevated helper remains minimal (no Tauri, WebView, database access, or unrestricted command execution).
2. `hosts`-file modifications must be reversible (backups, conflict detection, and preservation of unrelated entries mandatory).
3. No automatic elevation (explicit user approval via Windows UAC required).

---

*Assessment complete. Stopping here — zero production code modified, zero commits created, Windows `hosts` untouched. Awaiting your review and explicit approval before starting Phase 4.*
