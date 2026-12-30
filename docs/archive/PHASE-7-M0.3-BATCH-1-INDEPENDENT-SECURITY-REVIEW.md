# LocalDev Studio — Phase 7 M0.3: Independent Security Review (Batch 1)
## `HIGH-8` (SQLite Metadata Backup Safety) & `HIGH-10` (Secret Redaction Security)

**Document Status:** Independent Read-Only Security Review (Zero Source, Test, or Config Changes Made)  
**Date:** 2026-12-29  
**Reviewed HEAD:** `57531d9b560b14ac1fadde6b91d76724a06c7dc4` (`57531d9`)  
**Branch:** `main`  
**Independent Reviewer:** Separate read-only subagent `e7ae6d4e-c4f6-4b81-86dc-0a107f49a1c5`, findings cross-verified directly against live source by parent agent.

---

## Executive Verdicts

| Finding | Independent Verdict | Summary |
| :--- | :---: | :--- |
| **`HIGH-8`** *(SQLite metadata backup safety)* | **`PASS WITH TARGETED FOLLOW-UPS`** | Delete-before-replace is completely eliminated; `MoveFileExW` flags fail closed when `!existed_initially`; `PRAGMA integrity_check` + `sync_all()` validate before publication. Targeted follow-ups remain for staging cleanup ownership/TOCTOU (`H8-1`), parent `symlink_metadata`/ancestor checks (`H8-2`), and handle re-verification / error-variant preservation (`H8-3`). |
| **`HIGH-10`** *(Secret redaction security)* | **`FAIL`** | **6 High-severity flaws** remain verified in committed code: multi-write >64 KiB tail leak (`H10-1`), delimiter-splitting inside >64 KiB secrets (`H10-2`), O(n²) CPU/heap DoS on `authorization:` (`H10-3`), missed `key = value` / newline-after-sep / `\t ` (`H10-4`), nested-array / triple-encoded JSON leaks (`H10-5`), and `-p -secret` / JSON-escaped CLI leaks (`H10-6`), plus 2 Medium (`H10-7`, `H10-8`) and 1 Low (`H10-9`). |

**Findings Count:** **0 Critical · 6 High · 4 Medium · 2 Low · 1 Informational**

---

## A. Repository State

- **Repository root:** `D:/local-dev`
- **Branch:** `main`
- **Initial HEAD:** `57531d9b560b14ac1fadde6b91d76724a06c7dc4` (`57531d9`)
- **Working-tree status (prior to this doc):** Clean (`## main`, zero staged, zero unstaged, zero untracked/unrelated user changes)
- **Batch 1 commits confirmed present:**
  - `f6f7de7` — `fix(db): preserve existing metadata backup during replacement`
  - `793ff30` — `fix(logging): harden secret redaction across input formats`
  - `a42633e` — `fix(logging): make redaction UTF-8 safe and satisfy fmt/clippy`
  - `57531d9` — `docs(p7-m0.2): add Batch 1 remediation report and update matrix`
- **Source / test / configuration files modified:** **None.**
- **Commits created:** Zero source/test/config commits created. Single documentation-only review commit created per §14 (`PHASE-7-M0.3-BATCH-1-INDEPENDENT-SECURITY-REVIEW.md` only).
- **Real Windows `hosts` integrity:** `C:\WINDOWS\System32\drivers\etc\hosts` — `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched).

---

## B. Review Methodology

- **Files inspected in full:**
  - [PHASE-7-M0.2-BATCH-1-REMEDIATION-REPORT.md](./PHASE-7-M0.2-BATCH-1-REMEDIATION-REPORT.md)
  - [crates/localdev-core/Cargo.toml](./crates/localdev-core/Cargo.toml)
  - [crates/localdev-core/src/db.rs](./crates/localdev-core/src/db.rs) (all `HIGH-8` helpers, `backup_to`, `run_migrations`, all 6 focused backup tests)
  - [crates/localdev-core/src/redaction.rs](./crates/localdev-core/src/redaction.rs) (all functions + all 9 unit tests)
  - [crates/localdev-core/src/logging.rs](./crates/localdev-core/src/logging.rs) (`RedactingWriter`, `RedactingMakeWriter`, `init_logging`, `read_file_tail`, all 8 unit tests)
  - Callers across `crates/` and `src-tauri/` (`MetadataDb::backup_to`, `SecretRedactor`, `register_secret`, `init_logging`, `read_latest_app_log_tail`).
- **Commands executed (strictly read-only):** `git rev-parse`, `git status`, `git diff`, `git log`, `git show --stat`, `Get-FileHash` on `hosts`, plus full code reading by independent subagent `e7ae6d4e-c4f6-4b81-86dc-0a107f49a1c5` and direct parent cross-verification of cited lines.
- **Not executed (by design / prohibition):** Code modifications, test edits, gated `OQ-4.4`, live same-user or cross-user OTS UAC tests, installer builds, signing, or destructive disk-full tests.

---

## C. `HIGH-8` Review (SQLite Metadata Backup Safety)

- **Original defect:** `MetadataDb::backup_to()` deleted `dest` via `dest.exists()` + `remove_file()` before `VACUUM INTO`.
- **Verified positive properties:**
  - Zero `remove_file(dest)` calls remain; only `cleanup_backup_tmp_safely(tmp_path)` calls `remove_file`.
  - Staging uses unique same-directory filename `.<fname>.<pid>.<nanos>.<seq>.tmp`.
  - `validate_sqlite_backup_file()` opens staged DB read-only (`SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX`), collects the **complete** `PRAGMA integrity_check;` result requiring strictly `["ok"]`, closes the read-only handle cleanly before flushing, and treats `sync_all()` errors as fatal.
  - `publish_sqlite_backup_atomic()` re-validates `dest` and calls `MoveFileExW` with `MOVEFILE_WRITE_THROUGH`, adding `MOVEFILE_REPLACE_EXISTING` **only** when `existed_initially && exists_now` — preventing clobbering of concurrently created files.
  - `crates/localdev-core/Cargo.toml` adds only `windows-sys.workspace = true` (target Windows) and `tracing.workspace = true` (dev-dep); zero new external crates.
- **Confirmed weaknesses (non-blocking for delete-before-replace elimination, recommended follow-ups):**
  - **`H8-1` (Medium):** Staging TOCTOU — `allocate_unique_backup_tmp()` checks `NotFound` without claiming the file, and if another process places a regular file/hardlink there before `VACUUM INTO` fails with "output file already exists", `cleanup_backup_tmp_safely()` deletes it (and omits `nNumberOfLinks == 1`).
  - **`H8-2` (Medium):** `ensure_backup_parent_safe()` treats `PermissionDenied`/I/O errors from `symlink_metadata()` as "does not exist" (`if parent.symlink_metadata().is_ok()`), calls `parent.is_dir()` (follows reparse point on second syscall), and skips ancestor reparse walks.
  - **`H8-3` (Low):** `validate_sqlite_backup_file()` does not re-check handle attributes on the `sync_all()` handle, discards `sqlite_master` count (accepting a 0-table DB), and `attach_cleanup_error()` flattens original `CoreError` variants into `CoreError::Validation(...)`.
  - **`H8-I1` (Informational):** `run_migrations()` snapshots only once before V2..V5; if V5 fails/rolls back, V2–V4 remain committed while `.v1.bak` holds V1 (pre-existing). `tmp.to_string_lossy()` would alter unpaired UTF-16 surrogates (fails safely).
- **Test-quality critique:** Six focused tests genuinely prove create, replace, failed `VACUUM INTO` preservation, corrupt DB rejection, simulated publish denial, no-clobber, read-only, exclusive `share_mode(0)` lock, hardlink, and `mklink /J` parent junction. **Missing adversarial tests:** `sync_all()` error, 0-byte staged file, `attach_cleanup_error()` path, pre-existing file at `tmp_path` on `VACUUM INTO` failure, distinct DB state across concurrent backup threads, directory/junction **at `dest`**, and `run_migrations()` failure preserving `.v4.bak`.
- **Verdict:** **`PASS WITH TARGETED FOLLOW-UPS`**

---

## D. `HIGH-10` Review (Secret Redaction Security)

- **Original defect:** Missed JSON-escaped keys, case-sensitive keys/`Bearer `, `\t` whitespace, embedded `\"` truncation, URL userinfo, `--password <val>`/`-p`, silent poisoned `RwLock`, per-chunk `RedactingWriter` leakage.
- **Verified positive properties:**
  - UTF-8 char-boundary safety verified across all `.unwrap()` / slice sites (`bytes[i..i+len].eq_ignore_ascii_case(...)`).
  - No infinite loops in `redaction.rs` or `drain_oversized_if_needed()`.
  - `scan_quoted_value()` double-encoded JSON backslash parity (`run % 4 == 1` / `run % 4 == 3` / `run % 2 == 0`) is mathematically correct for double-encoded JSON.
  - Poisoned `RwLock` fails closed (`POISONED_LOCK_REDACTED_MARKER`) without clearing poisoning or panicking.
  - `RedactingMakeWriter` instantiates a fresh `RedactingWriter` per tracing event (isolated `pending` buffers across threads).
  - Byte-by-byte split test (`1..len`) genuinely checks mid-line `flush()` safety.
- **Confirmed defects (6 High, 2 Medium, 1 Low — requiring remediation before closing `HIGH-10`):**
  1. **`H10-1` (High) — Multi-write >64 KiB unbroken secret tail leak** ([logging.rs:85-89](./crates/localdev-core/src/logging.rs#L85-L89)): `self.pending.clear()` has no `discarding_oversized_line: bool` state, so chunk 2 (`FINAL_SECRET_TAIL\n`) is emitted in plaintext!
  2. **`H10-2` (High) — >64 KiB line delimiter split inside secret** ([logging.rs:70-84](./crates/localdev-core/src/logging.rs#L70-L84)): `rposition` splits at a space/delimiter *inside* `password="... <space> SECRET_TAIL..."` (or registered secrets >32 KiB because `overlap` is capped at `32 KiB`), leaking `SECRET_TAIL` in chunk 2!
  3. **`H10-3` (High) — O(n²) CPU/heap-allocation DoS** ([redaction.rs:565](./crates/localdev-core/src/redaction.rs#L565)): `input[val_start..].to_ascii_lowercase()` allocates and lowercases the entire remainder on **every** `authorization:` occurrence (~800 MB for a 160 KB repeated payload, ~33 GB for 1 MB).
  4. **`H10-4` (High) — Missed `key = value`, newline after sep, and `\t ` after sep** ([redaction.rs:403-427](./crates/localdev-core/src/redaction.rs#L403-L427)):
     - `password = SECRET`, `DB_PASSWORD = "SECRET"`, `api_key : SECRET`, `Authorization : Digest SECRET` unredacted (`sep_pos == after_key`).
     - `"password":\n  "SECRET"` and `password:\r\n  SECRET` unredacted (newlines not skipped despite comment).
     - `r#"\"password\":\t \"SECRET\""#` and `r#"DB_PASSWORD=\t SECRET"#` unredacted (sequential loops, not combined).
  5. **`H10-5` (High) — Nested arrays, object+raw/Digest array elements, and triple-encoded JSON** ([redaction.rs:336-341, 376-388, 438-489](./crates/localdev-core/src/redaction.rs#L438-L489)):
     - `{"password":[["S1"],"S2"]}` leaks `S2`.
     - `{"Authorization":[{"token":"S1"},"Digest S2"]}` and `{"password":[{"a":1},"S2"]}` leak `S2`.
     - Triple-encoded JSON (`\\\"password\\\":\\\"SECRET\\\"`) leaks `SECRET`.
  6. **`H10-6` (High) — CLI `-p -secret` & JSON-escaped `--password=\"my secret\"` leaks** ([redaction.rs:686-776](./crates/localdev-core/src/redaction.rs#L686-L776)):
     - `mysql -p -secret123 -u root` skipped due to `bytes[p] != b'-'`.
     - `{"cmd":"mysql --password=\"my secret pass\" -u root"}` leaks `secret pass\"` and corrupts JSON escaping (`consume_cli_arg_value` doesn't handle `\"`).
     - `mysql -pSec,ret123`, `mysql --password=Sec;ret123`, `mysql --password=Sec)ret123` stop at `,`/`;`/`)` leaking `ret123`.
  7. **`H10-7` (Medium) — Standalone `Bearer`/`Basic` JSON-escaped quote corruption, missing standalone `Digest`/`Token`, English `"basic "` false positive** ([redaction.rs:616-664](./crates/localdev-core/src/redaction.rs#L616-L664)).
  8. **`H10-8` (Medium) — Missing sensitive keys/CLI flags & JSON-escaped/URL-encoded `register_secret` values** ([redaction.rs:24-36, 59-63, 72-154](./crates/localdev-core/src/redaction.rs#L24-L36)) (e.g. exact `dsn`, `passphrase`, `cookie`, `set-cookie`, `session_id`, `--pass`, `--db-password`, `--root-password`).
  9. **`H10-9` (Low) — Full oversized `extend_from_slice` before draining** ([logging.rs:109-114](./crates/localdev-core/src/logging.rs#L109-L114)); pre-existing `init_logging()` filter mismatch (`localdev_studio` vs `localdev_studio_lib`, [logging.rs:160](./crates/localdev-core/src/logging.rs#L160)); `find_latest_log_file()` follows symlinks; `1https://user:SECRET@host` scheme edge case.
- **Test-quality critique:** The 17 passing tests cover baseline patterns well, but missed multi-write >64 KiB lines, delimiters inside oversized secrets, O(n²) latency, `password = secret`, newline/`\t ` after sep, nested arrays, triple-encoded JSON, `-p -secret`, JSON-escaped CLI args, standalone `Bearer` before `\"`, and encoded registered secrets.
- **Verdict:** **`FAIL`**

---

## E. Cross-Module Review

- **Public API compatibility:** Confirmed intact for `MetadataDb::backup_to`, `SecretRedactor`, `init_logging`, and `read_latest_app_log_tail`. Zero frontend/IPC contract changes.
- **Call-path verification:** Only `run_migrations()` calls `backup_to()`; `src-tauri/src/lib.rs` wires `init_logging` and `read_latest_app_log_tail`; `register_secret` is called in `localdev-composer`, `localdev-laravel`, `localdev-mysql`, `localdev-process`, and `src-tauri`.
- **Regression evidence reviewed (M0.2 `57531d9`):** `cargo fmt --check` exit `0`, `clippy -D warnings` exit `0`, `cargo test --workspace` **216 passed, 0 failed, 1 ignored** (`OQ-4.4`), release builds passed (`localdev-helper.exe` `2,113,536` B unchanged; `localdev-studio.exe` `24,642,048` B). Evidence matches the committed code and test suite, with the gaps documented above.

---

## F. Consolidated Findings Register

| ID | Severity | File & Function | Summary | Recommended Fix |
| :--- | :---: | :--- | :--- | :--- |
| **`H10-1`** | **High** | `logging.rs:85-89` (`drain_oversized_if_needed`) | Multi-write >64 KiB unbroken secret leaks chunk 2 tail | Add `discarding_oversized_line: bool` until `\n` |
| **`H10-2`** | **High** | `logging.rs:70-84` (`drain_oversized_if_needed`) | Delimiter inside >64 KiB secret (or >32 KiB registered secret) splits and leaks tail | Refuse splitting inside open quote/`key=`; fail closed |
| **`H10-3`** | **High** | `redaction.rs:565` (`redact_key_value_and_json`) | O(n²) alloc/CPU DoS via `input[val_start..].to_ascii_lowercase()` | Zero-alloc `bytes[..].eq_ignore_ascii_case(...)` |
| **`H10-4`** | **High** | `redaction.rs:403-427` (`redact_key_value_and_json`) | Misses `key = val`, newline after sep, and `\t ` after sep | Allow horiz ws around `=`/`:`; unify ws/`\t`/`\r`/`\n` loop |
| **`H10-5`** | **High** | `redaction.rs:438-489` (`redact_key_value_and_json`) | Leaks nested arrays, object+raw/Digest array items, triple-encoded JSON | Track depth / recurse on `[`/`{`; generalize odd backslash runs |
| **`H10-6`** | **High** | `redaction.rs:686-776` (`redact_cli_sensitive_flags`) | Leaks `-p -secret`, JSON-escaped `--password=\"my secret\"`, and `,`/`;`/`)` tails | Support `\"` quoting; skip only known flags after `-p`; tighten stops |
| **`H8-1`** | **Medium** | `db.rs:1970-2012` (`allocate_unique_backup_tmp` / `cleanup_backup_tmp_safely`) | Staging TOCTOU may delete pre-existing file on `VACUUM INTO` collision; skips hardlink check | Check single-link handle before unlink; skip delete on already-exists error |
| **`H8-2`** | **Medium** | `db.rs:1937-1968` (`ensure_backup_parent_safe`) | Swallows `symlink_metadata()` errors; second `is_dir()` stat; no ancestor reparse walk | Match `NotFound` explicitly; reuse `Metadata`; walk ancestors |
| **`H10-7`** | **Medium** | `redaction.rs:616-664` (`redact_bearer_and_basic_tokens`) | Corrupts `Bearer SECRET\"`, misses standalone `Digest`/`Token`, false-positives `"basic auth"` | Stop before `\"`; tighten `Basic` heuristic |
| **`H10-8`** | **Medium** | `redaction.rs:24-36, 59-63, 72-154` | Missing `dsn`/`passphrase`/`cookie`/`set-cookie`/CLI flags & encoded registered secrets | Add keys/flags; consider registering escaped/encoded variants |
| **`H8-3`** | **Low** | `db.rs:2014-2022, 2069-2083` (`validate_sqlite_backup_file` / `attach_cleanup_error`) | No handle re-check before `sync_all()`; discards `sqlite_master` count; flattens error variant | Re-check handle attrs; preserve original `CoreError` variant |
| **`H10-9`** | **Low** | `logging.rs:109-114, 160, 195`; `redaction.rs:199` | Buffers full oversized chunk pre-drain; filter target mismatch; `find_latest_log_file` symlinks; `1https://` edge | Chunk-feed writer; track filter mismatch in M5; fix scheme check |
| **`H8-I1`** | **Info** | `db.rs:559, 572-584` (`run_migrations`) | Single backup before V2..V5; `to_string_lossy` on unpaired UTF-16 | Pre-existing; note for Phase 7 M4 upgrade design |

---

## G. Final Independent Verdict

- **`HIGH-8`:** **`PASS WITH TARGETED FOLLOW-UPS`** *(fix `H8-1`, `H8-2`, `H8-3` in follow-up pass)*
- **`HIGH-10`:** **`FAIL`** *(must fix `H10-1`–`H10-6` — and recommended `H10-7`/`H10-8` — with adversarial tests and follow-up review)*

---

## H. Release Status (Strict Separation)

| Finding | Implementation Complete | Automated Tests Passed | Independent Review Passed | Windows VM Verification Completed | Public-Release Gate Satisfied |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **`HIGH-8`** | Yes | Yes (6/6 focused; 216/216 workspace) | **Partial** (`PASS WITH TARGETED FOLLOW-UPS`) | **NO** *(dangling symlink, real disk-full, junction at `dest`)* | **NO** |
| **`HIGH-10`** | Yes (needs follow-up) | Yes (17/17 existing; missing adversarial cases) | **NO (`FAIL`)** | **NO** *(concurrent exit-flush check)* | **NO** |

*(Pre-existing Phase 6 public-release gates remain unchanged: `M2-SEC-3` `OQ-4.4` + OTS UAC = `NOT RUN`; `M2.1-R1` deferred to Phase 7 M6; `HIGH-5` deferred technical debt; `HIGH4-R3` dangling-symlink VM check pending.)*

---

## I. Next Recommendation

- **Ready for independent-review closure?** **NO.**
- **Ready for Batch 2 authorization?** **NOT yet** — recommend a small, targeted **Batch 1.1 follow-up remediation** fixing **`H10-1`–`H10-6`** (plus `H10-7`, `H10-8`, `H8-1`, `H8-2`, `H8-3`) with all missing adversarial tests, followed by a focused Stage 2 independent re-review before proceeding to Batch 2.

**STOP:** Read-only independent review complete. Awaiting user authorization before implementing any follow-up fixes or starting Batch 2.
