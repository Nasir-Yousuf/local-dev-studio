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
| **M7** | `017ca00` | `src-tauri/tests/domains_integration.rs` (state machine across `Active`/`VhostOnly`/`Disabled`/`Conflict`/`Drifted`/`Error`, unconfirmed refusal, temp-file backup/restore round-trip, real `localdev-helper.exe --version` & `--target` rejection, real `hosts` untouched check; `gated_real_windows_hosts_uac_smoke_test` kept `#[ignore]`d behind `OQ-4.4`). |
| **Pre-flight fix 1** | `02e34b7` | Fixed `render_hosts_bytes` in `crates/localdev-domains/src/hosts_parser.rs` to strip the single blank separator line inserted by LocalDev when removing a trailing managed block (`suffix_bytes.is_empty()` and `prefix_bytes.ends_with(eol + eol)`). Added regression tests across the 880-byte CRLF baseline, CRLF/LF single & double trailing newlines, UTF-8 BOM + legacy non-UTF-8 byte, empty file, no-trailing-newline behavior, non-trailing managed block, and trailing managed block without separator (`12/12` `localdev-domains` tests passing; `apply_m3` asserts full byte-for-byte round-trip). |
| **Pre-flight fix 2** | `40f813f` | Implemented `gated_real_windows_hosts_uac_smoke_test` in `src-tauri/tests/domains_integration.rs` (still `#[ignore]`d under `OQ-4.4`). Covers timestamped backup + SHA-256 verification outside `System32`, UAC cancellation (`ElevationCancelled` + unchanged SHA-256), elevated add of `127.0.0.1 localdev-phase4-smoke.test`, exact entry/IP/prefix checks, live DNS check (asserted after removal so `hosts` is never left dirty), elevated removal, `FINAL_SHA256 == ORIGINAL_SHA256`, IPC cleanup verification, and backup retention on failure. **NOT YET EXECUTED.** |

---

## 3. Full Verification Results

| Check | Result |
| :--- | :--- |
| `cargo fmt --all -- --check` | **Passed** |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed (0 warnings across all 11 crates)** |
| `cargo test --workspace` | **132 passed, 0 failed, 1 ignored (`OQ-4.4` gated)** |
| `cargo build --release -p localdev-helper -p localdev-studio` | **Passed** (`localdev-helper.exe`: `2,074,624` bytes / `1.98 MiB`; `localdev-studio.exe`: `22,446,592` bytes / `21.41 MiB`) |
| `npm run typecheck` (`tsc --noEmit`) | **Passed (0 errors)** |
| `npm test -- --run` (Vitest) | **11/11 passed** |
| `npm run build` (Vite production) | **Passed** (`dist/assets/index-ChzIOYt8.js` `368.11 kB`, `index-CfYZ0dvb.css` `26.77 kB`) |

### Real Windows `hosts` Integrity Check (Read-Only)
- `C:\WINDOWS\System32\drivers\etc\hosts`: **`880` bytes**, last modified **`2026-12-14T09:14:19`**, SHA-256 **`73ee88852e5e134a5a2b5836170f0bd244bda6b48b011377a96575be331e9f65`** — **completely untouched**.

---

## 4. Bugs Caught & Fixed During Phase 4
1. **Brand-new marker-block separator check in `apply.rs`:** When inserting the managed marker block into a `hosts` file that previously had no markers, `render_hosts_bytes` appends one blank separator line (`eol`). Our strict post-render self-check initially rejected that extra separator; fixed to allow only that exact separator while still guaranteeing all existing bytes remain byte-for-byte identical.
2. **Trailing blank separator left behind on removal (`02e34b7`):** When removing a managed block that LocalDev appended to the end of a file without markers, `render_hosts_bytes` left the added blank separator line behind (e.g., `882` bytes vs `880`-byte baseline). Fixed to strip one trailing `eol` only when `suffix_bytes.is_empty()` and `prefix_bytes.ends_with(eol + eol)`. *(Note: for files originally lacking any trailing newline, adding a valid managed block requires a line terminator, so removing leaves one `eol` terminator because `0` vs `1` original trailing newline cannot be distinguished from file bytes alone.)*

---

## 5. Pending Separate Approval Gate (`OQ-4.4`) & Limitations
- **Gated test status: `NOT TESTED` (NOT yet executed).** `gated_real_windows_hosts_uac_smoke_test` in `src-tauri/tests/domains_integration.rs` is fully implemented (`40f813f`) and remains `#[ignore]`d until separate approval is given to execute it interactively (Cancel UAC → Approve Add → Approve Remove).
- **Unsigned `localdev-helper.exe`:** Until Phase 7 Authenticode code signing, Windows UAC prompts show *"Unknown Publisher"*.
- **Packaging note:** Before Phase 7 NSIS bundling, configure `localdev-helper.exe` sidecar copying so it always sits beside `localdev-studio.exe`.
- **Single primary domain per VirtualHost** per `OQ-4.1` (`ServerAlias` deferred post-v1.0).
