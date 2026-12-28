# LocalDev Studio — Phase 4 Verification Report

**Date:** 2026-12-29  
**Branch:** `main`  
**Scope:** Local Domain Manager & Elevated UAC Helper (`M1`–`M7`, automated verification complete; real Windows `hosts` UAC smoke test **GATED** under `OQ-4.4`)  
**Toolchain:** `stable-x86_64-pc-windows-msvc` (`rustc 1.99.1`), Visual Studio 2026 MSVC (`14.52.37025`), Windows 11 SDK (`10.0.26100.0`)

---

## 1. Approved Decisions Applied

| ID | Choice |
| :--- | :--- |
| **OQ-4.1** | One primary domain per VirtualHost (reuses `virtual_hosts.domain UNIQUE`). |
| **OQ-4.2** | DNS flush via official `%SystemRoot%\System32\ipconfig.exe /flushdns` (`CREATE_NO_WINDOW`). |
| **OQ-4.3** | Disable domain toggles Apache VirtualHost immediately (unelevated) with optional *"Preview hosts removal on disable (UAC)"* checkbox. |
| **OQ-4.4** | Real Windows `hosts`-file UAC smoke test **gated behind separate explicit user approval**. |
| **OQ-4.5** | Added `PermissionDenied`, `ElevationCancelled`, and `Conflict` to `localdev_core::ErrorCode`. |

---

## 2. Incremental Milestones Committed

| Milestone | Commit | Summary |
| :--- | :--- | :--- |
| **Assessment** | `a2d404a` | `docs/PHASE-4-ROADMAP-ASSESSMENT.md` (architecture audit, helper protocol, threat model, recorded decisions). |
| **M1** | `ab75de1` | `crates/localdev-domains`: strict RFC 2606 `.test` validator, loopback IP allow-list (`127.0.0.1` / `::1`), lossless byte/BOM/CRLF/LF/legacy-ANSI `hosts` parser & managed-block codec, malformed-marker refusal, external conflict detector, deterministic diff preview, `HelperRequest` validator (`6/6` tests). |
| **M2** | `d6471bc` | SQLite Migration V4 (`VACUUM INTO` backup before upgrade) adding `include_ipv6`, `desired_hosts_sync`, `last_hosts_hash`, `last_synced_at`, `last_error` on `virtual_hosts`; added `PermissionDenied`, `ElevationCancelled`, `Conflict` to `localdev_core::ErrorCode`. |
| **M3** | `fd5161e` | Shared `crates/localdev-domains/src/apply.rs` atomic pipeline + standalone minimal `crates/localdev-helper` (`1.98 MB` release — zero Tauri/WebView2/Tokio/SQLite/network). Accepts ONLY `--version` or `--request <abs-json> --sha256 <64-hex>`; zero caller-supplied target/backup paths; reparse-point guards; TOCTOU hash check; sibling `hosts.localdev.last.bak`; same-dir `.tmp` + `MoveFileExW` retries; post-write SHA-256 verification; `ipconfig.exe /flushdns`. |
| **M4** | `0842b5b` | `backup.rs` (SHA-256 indexed `<DataRoot>\backups\hosts\`, 30-file retention), `resolve.rs` (loopback DNS + HTTP status probe), `elevation.rs` (`SecureTempFile` owner-only DACL, helper resolved beside `current_exe()`, `ShellExecuteExW("runas")`, `ERROR_CANCELLED` handling, 60 s wait, stale IPC sweep). |
| **M5** | `6934621` | `src-tauri/src/domains_ipc.rs` + 9 typed IPC commands (`domain_list`, `domain_validate_name`, `domain_preview_hosts_diff`, `domain_preview_backup_restore`, `domain_apply_hosts_diff`, `domain_remove_managed_hosts`, `domain_list_hosts_backups`, `domain_check_resolution`, `domain_set_ipv6`). Enforces `confirmed: true` in Rust; startup stale helper IPC cleanup. |
| **M6** | `b722140` | `src/features/domains/DomainsPanel.tsx` promoted to active sidebar (`Local Domains`), effective Apache port display (e.g. `http://myapp.test:8080/`), IPv6 `::1` opt-in toggle, DNS/HTTP check button, optional hosts-removal checkbox on disable, Hosts Diff Confirmation Modal requiring explicit UAC checkbox and blocking apply on external conflicts, backups restore preview, 2 new Vitest tests. |
| **M7** | *(this commit)* | `src-tauri/tests/domains_integration.rs` (state machine across `Active`/`VhostOnly`/`Disabled`/`Conflict`/`Drifted`/`Error`, unconfirmed refusal, temp-file backup/restore round-trip, real `localdev-helper.exe --version` & `--target` rejection, real `hosts` untouched check; `gated_real_windows_hosts_uac_smoke_test` kept `#[ignore]`d behind `OQ-4.4`). |

---

## 3. Full Verification Results

| Check | Result |
| :--- | :--- |
| `cargo fmt --all -- --check` | **Passed** |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed (0 warnings across all 11 crates)** |
| `cargo test --workspace` | **131 passed, 0 failed, 1 ignored (`OQ-4.4` gated)** |
| `cargo build --release -p localdev-helper -p localdev-studio` | **Passed** (`localdev-helper.exe`: `1.98 MB` / `2,073,600` bytes; `localdev-studio.exe`: `21.41 MB` / `22,446,080` bytes) |
| `npm run typecheck` (`tsc --noEmit`) | **Passed (0 errors)** |
| `npm test -- --run` (Vitest) | **11/11 passed** |
| `npm run build` (Vite production) | **Passed** (`dist/assets/index-ChzIOYt8.js` `368.11 kB`, `index-CfYZ0dvb.css` `26.77 kB`) |

### Real Windows `hosts` Integrity Check
- `C:\Windows\System32\drivers\etc\hosts`: **`880` bytes**, last modified **`2026-12-14 09:14:19`** — **completely untouched** during all Phase 4 implementation and testing.

---

## 4. Bugs Caught & Fixed During Phase 4
1. **Brand-new marker-block separator check in `apply.rs`:** When inserting the managed marker block into a `hosts` file that previously had no markers, `render_hosts_bytes` appends one blank separator line (`eol`). Our strict post-render self-check initially rejected that extra separator; fixed to allow only that exact separator while still guaranteeing all existing bytes remain byte-for-byte identical.

---

## 5. Pending Separate Approval Gate (`OQ-4.4`) & Limitations
- **Gated test:** `gated_real_windows_hosts_uac_smoke_test` in `src-tauri/tests/domains_integration.rs` is explicitly `#[ignore]`d until you separately approve testing a real UAC elevation adding and removing `localdev-phase4-smoke.test` in `C:\Windows\System32\drivers\etc\hosts` (with full backup and SHA-256 restore verification).
- **Unsigned `localdev-helper.exe`:** Until Phase 7 Authenticode code signing, Windows UAC prompts show *"Unknown Publisher"*.
- **Packaging note:** Before Phase 7 NSIS bundling, configure `localdev-helper.exe` sidecar copying so it always sits beside `localdev-studio.exe`.
- **Single primary domain per VirtualHost** per `OQ-4.1` (`ServerAlias` deferred post-v1.0).
