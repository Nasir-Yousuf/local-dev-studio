# LocalDev Studio — Phase 7 M0.2: Batch 1 Core Safety Remediation Report
## `HIGH-8` (SQLite Metadata Backup Safety) & `HIGH-10` (Secret Redaction Security)

**Date:** 2026-12-29  
**Branch:** `main`  
**Starting HEAD:** `a89fb85dcadf371f7658456b6b6df4f262faed61` (`a89fb85` — `PHASE-7-M0.1`)  
**Code Commits:**
- `f6f7de7` — `fix(db): preserve existing metadata backup during replacement` (`HIGH-8`)
- `793ff30` — `fix(logging): harden secret redaction across input formats` (`HIGH-10`)
- `a42633e` — `fix(logging): make redaction UTF-8 safe and satisfy fmt/clippy` (real-workspace-test catch + `Cargo.lock` sync + `fmt`/`clippy`)

**Scope:** **Batch 1 (`HIGH-8`, `HIGH-10`) ONLY.** Batch 2–4 (`HIGH-9`, `HIGH-11`–`HIGH-15`, `HIGH-17`, `HIGH-23`), Phase 7 M1, NSIS installer, Authenticode signing, and gated UAC tests (`OQ-4.4` / OTS UAC) were **not** started or executed.

> **Important Governance Notice:** Neither `HIGH-8` nor `HIGH-10` is marked **Independently Reviewed** or **Windows VM Verified** in this report. Implementation and independent verification are separate activities.

---

## 1. Initial Repository State

Verified prior to editing:
- Root: `D:/local-dev` · Branch: `main` · HEAD: `a89fb85` (clean tree, zero staged/unstaged/untracked changes)
- Both M0.1 deliverables confirmed present (`PHASE-7-M0.1-UNRESOLVED-HIGH-FINDINGS-ASSESSMENT.md`, `PHASE-7-M0.1-REMEDIATION-MATRIX.md`)
- Real Windows `hosts` baseline: `C:\WINDOWS\System32\drivers\etc\hosts`, `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65`

---

## 2. `HIGH-8` — SQLite Metadata Backup Replacement Safety

### Root Cause
In [crates/localdev-core/src/db.rs](file:///d:/local-dev/crates/localdev-core/src/db.rs#L543-L561) (`MetadataDb::backup_to`, called by `run_migrations()` before schema upgrades — **SQLite metadata backup, NOT MySQL backup**), the old implementation:
1. Called `if dest.exists() { std::fs::remove_file(dest)?; }` **before** `VACUUM INTO`, destroying the previous valid backup if `VACUUM INTO` subsequently failed (disk-full, permission error, locked target, crash).
2. Used `dest.exists()` (follows dangling symlinks) with zero reparse-point, hardlink, or parent-junction checks.
3. Performed no temporary staging, no `PRAGMA integrity_check`, no `sync_all()`, and no durable atomic publication.

### Implementation Details (`f6f7de7`, `a42633e`)
Public signature `MetadataDb::backup_to(&self, dest: &Path) -> Result<(), CoreError>` is **unchanged**.
1. **Parent & target validation (no `Path::exists()`):**
   - `ensure_backup_parent_safe()` verifies existing or newly created parent directory is a real directory and not a symlink/junction.
   - `inspect_backup_target_no_reparse()` uses `symlink_metadata()` + `is_reparse_point()` + Windows open-handle `FILE_FLAG_OPEN_REPARSE_POINT` / `GetFileInformationByHandle` rejecting symlinks, dangling symlinks, junctions, directories, and hardlinks (`nNumberOfLinks != 1`).
2. **Unique same-directory staging:** `allocate_unique_backup_tmp()` creates `.<filename>.<pid>.<nanos>.<seq>.tmp` in the same directory/volume, confirming `NotFound` via `symlink_metadata` before invoking `VACUUM INTO` (existing `dest` is **never** deleted beforehand).
3. **Integrity validation & durability (`validate_sqlite_backup_file`):**
   - Verifies staged file is regular, non-reparse, single-link, and non-empty.
   - Opens read-only (`SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX`), executes `PRAGMA integrity_check;` requiring strictly `["ok"]`, and queries `SELECT COUNT(*) FROM sqlite_master;` to confirm schema readability (closes handle before flush/move).
   - Opens staged file with `FILE_FLAG_OPEN_REPARSE_POINT` and calls `sync_all()?` (errors abort publication and trigger cleanup).
4. **Durable atomic publication (`publish_sqlite_backup_atomic`):**
   - Re-validates `dest` immediately prior to replace (narrows swap races).
   - On Windows, calls `MoveFileExW` with `MOVEFILE_WRITE_THROUGH` (adds `MOVEFILE_REPLACE_EXISTING` **only** when `existed_initially && exists_now` — if a file appeared concurrently when `existed_initially == false`, publication fails closed without clobbering it!).
   - Reuses existing workspace dependency `windows-sys` (`0.59.0`) under `[target.'cfg(windows)'.dependencies]` in [crates/localdev-core/Cargo.toml](file:///d:/local-dev/crates/localdev-core/Cargo.toml) — **zero** new external crates added to `Cargo.lock`.
5. **Safe cleanup & error preservation:** `cleanup_backup_tmp_safely()` inspects `symlink_metadata` before removing only our regular non-reparse staging file. `attach_cleanup_error()` preserves the original error and appends a warning without exposing DB contents or secrets if cleanup fails.
6. Testability hook `backup_to_with_hooks(...)` enables deterministic failure injection without modifying production behavior.

### Regression Tests Added (`crates/localdev-core/src/db.rs`)
1. `high8_backup_creates_replaces_and_leaves_no_tmp_files` — create + replace + readability + zero `.tmp`.
2. `high8_backup_preserves_existing_on_create_validation_and_publish_errors` — simulated disk-full/partial staging write, corrupt staged file rejected by `PRAGMA integrity_check`, and simulated permission-denied publish failure; prior backup verified readable with `t1` intact and zero `.tmp`.
3. `high8_backup_refuses_concurrent_new_file_without_clobber` — unrelated file appearing mid-staging is preserved (`MOVEFILE_WRITE_THROUGH` without replace).
4. `high8_concurrent_backups_use_unique_tmp_and_stay_valid` — 2 concurrent backup threads to same `dest`; valid readable SQLite DB and zero `.tmp`.
5. `high8_windows_preserves_readonly_locked_and_refuses_junction_and_hardlink` (`#[cfg(windows)]`) — real Windows read-only attribute, exclusive `share_mode(0)` lock, NTFS hardlink, and real `mklink /J` junction parent directory.

### Remaining Limitations (`HIGH-8`)
- Live **dangling file symlink** test requires Developer Mode / Admin (`ERROR_PRIVILEGE_NOT_HELD (1314)` on this host) — VM verification item.
- True physical disk-full condition (0 bytes free on volume) is simulated via failing staging closure rather than exhausting a real volume — VM/quota verification item.
- `MoveFileExW` remains path-based (standard Win32 limitation, minimized via pre-replace re-validation).

---

## 3. `HIGH-10` — Secret Redaction Security

### Root Cause
In [crates/localdev-core/src/redaction.rs](file:///d:/local-dev/crates/localdev-core/src/redaction.rs) and [crates/localdev-core/src/logging.rs](file:///d:/local-dev/crates/localdev-core/src/logging.rs):
1. `redact_assignment()` missed **JSON-escaped** `\"key\":\"val\"` emitted by `tracing_subscriber::fmt().json()`.
2. `SENSITIVE_KEYS` and `"Bearer "` were **case-sensitive** and omitted `MYSQL_PWD`, `CLIENT_SECRET`, `REFRESH_TOKEN`, `PRIVATE_KEY`, `API-KEY`, `APP_PREVIOUS_KEYS`, `DB_URL`, `*_PASS`, `*_PWD`, `*_DSN`, `Authorization: Basic`.
3. Whitespace trimming only skipped `' '`, leaking `\t<secret>`.
4. Embedded escaped quotes (`\"`, `\\\"`) truncated redaction early.
5. No **URL userinfo** (`scheme://user:pass@host`) redaction.
6. CLI flag scrubber matched `--password=` only (missed `--password <val>`, `-p <val>`, `-p<val>`, `--token`, `--api-key`).
7. Poisoned `RwLock` (`if let Ok(list) = ...`) **silently skipped** all registered-secret redaction.
8. `RedactingWriter::write()` redacted each chunk independently, allowing secrets split across `write()` boundaries to leak.

### Implementation Details (`793ff30`, `a42633e`)
Public API (`SecretRedactor::new`, `register_secret`, `redact`, `init_logging`, `read_latest_app_log_tail`) is **unchanged**.
1. **Poisoned `RwLock` fails closed:** If `self.registered.read()` returns `Err(_)`, `redact()` returns `POISONED_LOCK_REDACTED_MARKER` (`"[REDACTED: redactor lock poisoned]"`) without panicking or emitting potentially unredacted input. `register_secret()` does **not** clear poisoning so the fail-closed state stays active.
2. **URL userinfo scrubbing (`redact_url_userinfo`):** Matches RFC 3986 `scheme://userinfo@host`, splits on the **last** `@` (handles URL-encoded and raw `@` in passwords), preserves username/host/port/path, redacts password (or entire token if no `:`).
3. **Single-pass case-insensitive key/value, query-string, JSON & double-encoded JSON scanner (`redact_key_value_and_json`):**
   - Exact + sensitive-suffix matching (preserves non-sensitive words like `password_count`, `token_ttl`, `127.0.0.1:8080`, `C:\Users\dev\app`).
   - Handles plain `"`, `'`, and JSON-escaped `\"` delimiters (including backslash-run math for double-encoded JSON strings: `run % 4 == 1` closes inner string, `run % 4 == 3` skips escaped inner quote `\\\"`, `run % 2 == 0` stops cleanly at outer JSON boundary).
   - Handles horizontal whitespace (`' '`, `'\t'`, and JSON-escaped `\t`), nested objects, and JSON arrays (incl. `Authorization: ["Bearer ...", "Basic ..."]`).
   - Supports `Authorization` / `Proxy-Authorization` schemes (`Bearer`, `Basic`, `Digest`, `Token`) case-insensitively while preserving the scheme label.
4. **Standalone `Bearer` / `Basic` scrubber & CLI flag scrubber:** Case-insensitive, word-boundary-checked. Covers `--password`, `--passwd`, `--pwd`, `--token`, `--access-token`, `--refresh-token`, `--api-key`, `--secret`, `--client-secret`, `--mysql-pwd`, `--auth-token`, `--private-key` (`=` and space forms) plus lowercase `-p <val>` / `-p<val>` (never touches uppercase `-P 3306` MySQL port or `-p --help`).
5. **UTF-8 safety catch (`a42633e`):** Full workspace testing caught a char-boundary panic in `read_apache_log_tail_redacts_handles_invalid_utf8_and_blocks_traversal` caused by slicing `input[i..i + len].eq_ignore_ascii_case(...)` across a multi-byte `` replacement char. Fixed both sites to compare raw byte slices (`bytes[i..i + len].eq_ignore_ascii_case(s.as_bytes())`) and added a dedicated multi-byte UTF-8 regression test.
6. **Bounded line-buffered streaming `RedactingWriter` (`logging.rs`):**
   - Buffers incomplete lines up to `REDACTING_WRITER_MAX_BUF` (`64 KiB`), redacting complete `\n`-terminated lines immediately.
   - `flush()` deliberately does **not** emit incomplete trailing lines so secrets split across `write()` + `flush()` + `write()` cannot leak.
   - `Drop` (and test-visible `finish()`) redacts and flushes the final buffered tail via `write_all()`.
   - When a single unbroken line exceeds `64 KiB`, flushes up to the latest safe delimiter while retaining at least `max(4096, max_registered_secret_len)` bytes (capped at `32 KiB`). If no safe delimiter exists (single >64 KiB unbroken token), fails closed with `[REDACTED_OVERSIZED_SEGMENT]` rather than leaking a partial prefix.

### Regression Tests Added
- **`crates/localdev-core/src/redaction.rs` (+7 tests, total 9/9):** mixed-case keys & `Bearer`/`Basic` headers; double-encoded JSON-escaped nested objects/arrays & inner `\\\"quote\\\"`; URL userinfo / URL-encoded / query params; CLI long & `-p` flags preserving `-P 3306`; tabs/CRLF/multiple secrets; multi-byte UTF-8 / `` safety; poisoned `RwLock` fail-closed.
- **`crates/localdev-core/src/logging.rs` (+5 tests, total 8/8):** byte-by-byte split test across **every** byte index (`1..len`) including mid-line `flush()`; partial inner writes (`ShortWriter`) & unterminated final line; bounded oversized buffer & fail-closed huge unbroken token; real `tracing_subscriber::fmt().json()` end-to-end test; inner write-error propagation (`BrokenPipe`).
- All tests use synthetic credentials only (`SYNTHETIC_TEST_SECRET_123`, `BEFORE_PANIC_SECRET`).

### Remaining Limitations (`HIGH-10`)
- Pattern-based redaction covers defined formats (URLs, JSON/escaped JSON, key/value, query strings, `Authorization`, listed CLI flags, and registered secrets); it cannot magically detect arbitrary unlabeled free-form secrets that were never passed to `register_secret()`.
- Unbroken single tokens exceeding `64 KiB` with zero whitespace/delimiters are replaced with `[REDACTED_OVERSIZED_SEGMENT]` to preserve fail-closed bounded memory.
- `logging.rs` `init_logging()` still uses `"info,localdev_studio=debug"` filter target (pre-existing Phase 6 M5 item, out of Batch 1 scope).
- Non-sensitive log lines emitted after `RwLock` poisoning are intentionally replaced with `POISONED_LOCK_REDACTED_MARKER` to guarantee fail-closed behavior.

---

## 4. Files Modified

- [crates/localdev-core/Cargo.toml](file:///d:/local-dev/crates/localdev-core/Cargo.toml) (+3 target `windows-sys`, +1 dev-dep `tracing`)
- [Cargo.lock](file:///d:/local-dev/Cargo.lock) (+2 internal edge lines; **0** new external crates)
- [crates/localdev-core/src/db.rs](file:///d:/local-dev/crates/localdev-core/src/db.rs) (`HIGH-8` safe staging, validation, atomic Windows publication, 5 regression tests)
- [crates/localdev-core/src/redaction.rs](file:///d:/local-dev/crates/localdev-core/src/redaction.rs) (`HIGH-10` fail-closed lock, URL/JSON/escaped/CLI/whitespace/UTF-8 redaction, 7 regression tests)
- [crates/localdev-core/src/logging.rs](file:///d:/local-dev/crates/localdev-core/src/logging.rs) (`HIGH-10` bounded line-buffered `RedactingWriter`, 5 regression tests)
- [PHASE-7-M0.1-REMEDIATION-MATRIX.md](file:///d:/local-dev/PHASE-7-M0.1-REMEDIATION-MATRIX.md) (status tracking updated for `HIGH-8` & `HIGH-10` only)
- `PHASE-7-M0.2-BATCH-1-REMEDIATION-REPORT.md` (this report)

---

## 5. Verification & Build Results

| Check | Result | Exact Details |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | Exit `0` (verified after formatting 1 wrapped `assert!` line in `redaction.rs`) |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | Exit `0`, 0 warnings (`15.99s`) |
| `cargo test --workspace` | **PASS** | **216 passed, 0 failed, 1 ignored** (`+17` vs `199` M0/M0.1 baseline; exit `0`) |
| Focused `HIGH-8` tests (`db::tests::high8*` + `tracks_tasks_and_creates_vacuum_backup`) | **PASS** | **6 passed, 0 failed** |
| Focused `HIGH-10` tests (`redaction::tests` + `logging::tests`) | **PASS** | **17 passed, 0 failed** (including multi-byte UTF-8 test + `apache_manager` UTF-8 regression) |
| `cargo build --release -p localdev-helper` | **PASS** | `2,113,536` bytes (`2.02 MiB` — unchanged size vs baseline), `16.92s` |
| `cargo build --release -p localdev-studio` | **PASS** | `24,642,048` bytes (`23.50 MiB`, +50,176 B vs `24,591,872` B baseline), `2m 41s` |
| Frontend checks (`typecheck`, `vitest`, `build`) | **Not re-run (unaffected)** | Zero frontend or IPC contract changes (verified green in M0.1: `tsc` exit `0`, `18/18` Vitest) |
| Ignored test (`OQ-4.4`) | **NOT RUN** | `gated_real_windows_hosts_uac_smoke_test` remains `#[ignore]` |
| `M2-SEC-3` live UAC tests | **NOT RUN** | Same-user `OQ-4.4` & cross-user OTS UAC untouched |
| Real Windows `hosts` integrity | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (unchanged) |

---

## 6. Security Status Matrix (Five-Column Tracking)

| Finding | Implemented | Automated Tests Passed | Independently Reviewed | Windows VM Verified | Public-Release Gate Satisfied |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **`HIGH-8`** | **Yes** (`f6f7de7`, `a42633e`) | **Yes** (6/6 focused; 216/216 workspace) | **NO — Pending** | **NO** *(dangling symlink + real disk-full)* | **Pending independent review** |
| **`HIGH-10`** | **Yes** (`793ff30`, `a42633e`) | **Yes** (17/17 focused; 216/216 workspace) | **NO — Pending** | N/A *(dev-host verified)* | **Pending independent review** |

**What Independent Review Must Verify Next:**
1. **`HIGH-8`:** Confirm zero deletion-before-replace paths remain, `MoveFileExW` flags prevent concurrent overwrite when `!existed_initially`, `PRAGMA integrity_check` + `sync_all()` errors fail closed with guaranteed `.tmp` cleanup, and no unrelated files can be deleted by `cleanup_backup_tmp_safely`.
2. **`HIGH-10`:** Audit `scan_quoted_value()` double-encoded JSON backslash edge cases (`run % 4`), check ReDoS/worst-case CPU complexity on adversarial inputs, verify zero remaining UTF-8 char-boundary slices, verify fail-closed `RwLock` poisoning, verify `RedactingWriter` oversized-line overlap cannot leak secrets split across the 64 KiB boundary, and check for false positives on Windows paths or normal log text.

**STOP:** Batch 1 (`HIGH-8` + `HIGH-10`) implementation is complete and ready for independent security review. Do **not** begin Batch 2 until authorized.
