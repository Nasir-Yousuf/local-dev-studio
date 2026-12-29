# LocalDev Studio — Phase 7 M0.3.3: Batch 1 Stage 3 Security Remediation Report
## `HIGH-10` (Secret Redaction Security) & `HIGH-8` (SQLite Metadata Backup Safety)

**Date:** 2026-12-29  
**Branch:** `main`  
**Starting HEAD:** `25a3931e07bc69883e790decc1987ab85be478e3` (`25a3931` — M0.3.2 Stage 2 independent review)  
**Implementation HEAD:** `0d268b30a81c24cebd7fbe8787d70a7b0579d2eb` (`0d268b3`)  
**Status:** Implemented & self-reviewed — **NOT yet independently reviewed (Stage 3 independent review pending)**

---

## 1. Executive Summary

Phase 7 M0.3.3 remediates all **11 actionable findings** raised by the Stage 2 independent security review ([PHASE-7-M0.3.2-BATCH-1-STAGE-2-INDEPENDENT-SECURITY-REVIEW.md](./PHASE-7-M0.3.2-BATCH-1-STAGE-2-INDEPENDENT-SECURITY-REVIEW.md)):

- **`HIGH-10` (`crates/localdev-core/src/redaction.rs`, `crates/localdev-core/src/logging.rs`):** `S2-H10-PANIC`, `S2-H10-DOS`, `S2-H10-CLI`, `S2-H10-WS`, `S2-H10-ARR`, `S2-H10-SPLIT`, `S2-H10-ENC`, `S2-H10-LOG` (plus `H10-7` `run == 5` backslash polish).
- **`HIGH-8` (`crates/localdev-core/src/db.rs`):** `S2-H8-TOCTOU`, `S2-H8-DIR`, `S2-H8-DBWARN`.

During implementation, writing the **real SQLite `VACUUM INTO` collision test** (`s2_h8_toctou_real_sqlite_vacuum_collision_preserves_existing_file_and_backup`) uncovered a **real defect** beyond the original mock-based test: bundled SQLite returns `SQLITE_NOTADB` (`"file is not a database"`) rather than `"output file already exists"` when a pre-existing non-SQLite file occupies the staging target, causing the previous string-only check to delete the unrelated file. This was fixed by matching `ErrorCode::NotADatabase` alongside `"output file already exists"` and introducing atomic per-backup staging directories (`CreateDirectoryW`).

No new external dependencies were added. No prior independent review reports were modified. No Batch 2/3/4 or Phase 7 M1 work was started.

---

## 2. Repository State & Commits

| Commit | Summary | Files Touched |
| :--- | :--- | :--- |
| `e4f32f1` | `fix(logging): remediate Stage 2 redaction and streaming split findings` | `crates/localdev-core/src/redaction.rs`, `crates/localdev-core/src/logging.rs` (+1,011 / -349) |
| `f09e7b4` | `fix(db): harden backup staging, handle cleanup, relative paths, and DB error warnings` | `crates/localdev-core/src/db.rs` (+263 / -64) |
| `0d268b3` | `style(logging): satisfy clippy manual_is_multiple_of lint` | `crates/localdev-core/src/logging.rs` (+1 / -1) |

*(Note: `e4f32f1` bundles `redaction.rs` and `logging.rs` so the commit compiles cleanly with zero dead-code warnings because `logging.rs` consumes `pub(crate)` exports `CLI_SENSITIVE_LONG_FLAGS`, `count_backslash_run`, and `split_bisects_registered_secret`.)*

---

## 3. Finding-by-Finding Remediation Details

### Part A: `HIGH-10` — Secret Redaction Security

| Finding | File & Line Reference | Root Cause | Implemented Fix | Regression Test(s) |
| :--- | :--- | :--- | :--- | :--- |
| **`S2-H10-PANIC`** *(High)* | `redaction.rs:1295` (`write_redacted_cli_arg`) | Byte-sliced `raw_arg[bytes.len() - wrap_len..]` without checking UTF-8 char boundary on unclosed JSON-escaped Unicode args (`mysql --password=\"€`). | Replaced string slice comparison with raw byte comparison `bytes[..wrap_len] == bytes[bytes.len() - wrap_len..]`. | `s2_h10_panic_unclosed_utf8_json_escaped_cli_never_panics_or_leaks` |
| **`S2-H10-DOS`** *(High)* | `redaction.rs:394, 649, 757, 1097, 1164` (`count_backslash_run` + callers) | Repeatedly called `match_escaped_quote()` while advancing 1 byte on mismatch across contiguous backslash runs (`O(n²)` CPU). | Added `pub(crate) fn count_backslash_run()` and advanced past entire non-matching backslash runs in one step across `find_matching_brace`, `redact_array_value`, `redact_bearer_and_basic_tokens`, `redact_cli_sensitive_flags`, and key/value JSON scanning. | `s2_h10_dos_long_backslash_runs_complete_linearly` (100,000 backslashes × 4 cases) |
| **`S2-H10-CLI`** *(High)* | `redaction.rs:283, 314, 1164` (`CLI_SENSITIVE_LONG_FLAGS`, `CLI_KNOWN_FLAG_NAMES`, `redact_cli_sensitive_flags`) | Short `-p` skipped attached quoted passwords (`-p"SECRET"`, `-p'SECRET'`); `--password` missing from non-secret flag allowlist so `-p --password SECRET` leaked `SECRET`. | Removed `!matches!(bytes[after], b'"' \| b'\'')` on short `-p` (guarding JSON `"-p":` via trailing `:`). Expanded `CLI_KNOWN_FLAG_NAMES` (incl. `--password`, `--passwd`, `--pwd`, `--pass`, `--token`, `--api-key`, `--api_key`, `--secret`, `--database`, `-D`, `-B`, `-N`, `--ssl-mode`) and stripped `=value` before lookup. Exported shared `CLI_SENSITIVE_LONG_FLAGS`. | `s2_h10_cli_redacts_attached_quotes_and_adjacent_password_flag` |
| **`S2-H10-WS`** *(High)* | `redaction.rs:801` (`skip_post_separator_ws`) | Skipped single-backslash `\t`/`\r`/`\n` only; double-/multi-escaped `\"password\":\\r\\n\"SECRET\"` bypassed key redaction. | Used `count_backslash_run()` to skip single- or multi-backslash encoded `\t`, `\r`, `\n` sequences (e.g., `\\r\\n`, `\\t`, `\\\\t`). | `s2_h10_ws_redacts_double_escaped_whitespace_variants` |
| **`S2-H10-ARR`** *(High)* | `redaction.rs:565, 649` (`redact_object_values_forced`, `redact_array_value`) | Array recursion entered object elements without propagating sensitive-key context (`{"password":[{"b":"SECRET"}]}` leaked). | Added `redact_object_values_forced()` so objects directly inside a sensitive key's array force-redact all values while enforcing `MAX_JSON_NESTING_DEPTH = 32`. | `s2_h10_arr_force_redacts_objects_inside_sensitive_arrays` |
| **`S2-H10-SPLIT`** *(High)* | `logging.rs:51, 63, 90` (`SplitQuoteState::JsonEscaped(usize)`, `is_inside_url_authority`, `find_safe_oversized_split`) | Delimited registered secrets `<32 KiB` bisected at split index; 9 CLI flags missing; `\\"` desynced `SplitQuoteState::None`; `&` split URL userinfo; `Authorization:Bearer` split; `run == 3` caused false discard. | Reused `redaction::CLI_SENSITIVE_LONG_FLAGS`, `redaction::count_backslash_run`, and `SecretRedactor::split_bisects_registered_secret` (evaluated backward over candidates so common case executes once). Tracked `JsonEscaped(esc_run)` with `period = 2 * (esc_run + 1)` (`run` in `1, 3, 7, 15`); skipped even `\\` runs before `"`. Checked suffix after `:` for `Authorization:Bearer`. Added `is_inside_url_authority()` blocking splits on `&` before `/`, `?`, or `#`. | `s2_h10_split_protects_registered_delimited_secret_cli_flags_url_auth_and_json` |
| **`S2-H10-ENC`** *(Medium)* | `redaction.rs:9, 13, 143` (`SecretRegistry`, `MAX_REGISTERED_SECRETS`, `MAX_REGISTERED_SECRET_BYTES`) | Uppercase-only percent encoding; `+`-space form encoding missed; double-escaped JSON secrets missed; unbounded registered-secret list. | Replaced raw `Vec<String>` with bounded `SecretRegistry` (`512` entries, `256 KiB` total) failing closed via `REGISTRY_LIMIT_REDACTED_MARKER` on overflow. Registers raw, single/double JSON-escaped, uppercase/lowercase percent-encoded, and uppercase/lowercase form-encoded (`+` space) variants without duplicating entries. | `s2_h10_enc_lowercase_percent_form_plus_double_escape_and_registry_limit` |
| **`S2-H10-LOG`** *(Low)* | `logging.rs:17, 418, 433, 483, 541` | Peak `pending` could reach `128 KiB`; `entry.metadata()` and `read_file_tail()` did not use `FILE_FLAG_OPEN_REPARSE_POINT`. | Enforced `pending.len() <= REDACTING_WRITER_MAX_BUF` (64 KiB) strictly before appending (handling exact-64 KiB `\n`-terminated lines cleanly). Reused `meta.modified()` and `metadata_is_reparse_point(&meta)` in `find_latest_log_file()`. Added Windows `open_regular_log_file()` opening with `FILE_FLAG_OPEN_REPARSE_POINT` and verifying `!FILE_ATTRIBUTE_REPARSE_POINT && !FILE_ATTRIBUTE_DIRECTORY` on the exact handle. | `s2_h10_log_pending_never_exceeds_max_buf_and_exact_64k_line_preserves_data`, `s2_h10_log_refuses_junction_logs_dir_and_reads_regular_file` |
| **`H10-7` polish** | `redaction.rs:1097` | `Bearer SECRET\\\\\"` (`run == 5`) not matched. | Stopped standalone Bearer/Basic token scan before any odd backslash run + `"`. | `h10_7_standalone_bearer_preserves_json_escaped_quote` |

*Note on `EnvFilter` (`localdev_studio` vs `localdev_studio_lib`):* Remains deferred as a non-security debug-verbosity item for Phase 6 M5, matching Stage 2 guidance.

### Part B: `HIGH-8` — SQLite Metadata Backup Safety

| Finding | File & Line Reference | Root Cause | Implemented Fix | Regression Test(s) |
| :--- | :--- | :--- | :--- | :--- |
| **`S2-H8-TOCTOU`** *(Medium)* | `db.rs:2045, 2060, 2091, 2323` (`is_sqlite_preexisting_target_error`, `allocate_unique_backup_tmp`, `cleanup_backup_tmp_safely`, `backup_to_with_hooks`) | Path-based `remove_file()` occurred after handle close; **and real SQLite `VACUUM INTO` returns `SQLITE_NOTADB` (`"file is not a database"`)** on pre-existing non-SQLite files, bypassing the old `"output file already exists"` check and deleting the unrelated file. | Atomically created a per-attempt same-volume staging dir via `std::fs::create_dir(&stage_dir)` (`CreateDirectoryW` rejects existing entries atomically). Matched both `ErrorCode::NotADatabase` and `"output file already exists"` in `is_sqlite_preexisting_target_error()`. On Windows cleanup, opened once with `DELETE \| FILE_READ_ATTRIBUTES`, `share_mode(0)`, and `FILE_FLAG_OPEN_REPARSE_POINT`, verified single-link non-reparse handle, and deleted via `SetFileInformationByHandle(..., FileDispositionInfo, ...)` with no handle-close before unlink. Removed `stage_dir` only via `std::fs::remove_dir()` (only deletes if empty). | `s2_h8_toctou_real_sqlite_vacuum_collision_preserves_existing_file_and_backup` (both non-SQLite and valid-SQLite real collisions) |
| **`S2-H8-DIR`** *(Low)* | `db.rs:1859, 1972, 2008` (`inspect_backup_target_no_reparse`, `ensure_no_reparse_in_dir_hierarchy`, `ensure_backup_parent_safe`) | Relative paths skipped CWD/ancestors; duplicate `symlink_metadata` stats; post-`create_dir_all()` did not re-walk ancestors. | Resolved relative paths against `std::env::current_dir()` solely for hierarchy validation; returned `Option<Metadata>` from `ensure_no_reparse_in_dir_hierarchy()` to eliminate duplicate stat; re-walked full resolved ancestor hierarchy after `create_dir_all()`. Switched `inspect_backup_target_no_reparse()` to reuse `metadata_is_reparse_point(&meta)`. | `s2_h8_dir_validates_relative_path_and_nested_creation` |
| **`S2-H8-DBWARN`** *(Medium)* | `db.rs:2150` (`attach_cleanup_error`) | Catch-all `other => other` silently dropped `cleanup_msg` for `CoreError::Database` (the `VACUUM INTO` error variant) and `CoreError::Serialization`. | Explicitly preserved `cleanup_msg` on `CoreError::Database` (`SqliteFailure` preserves original FFI error code + message; other DB errors wrap into `SQLITE_ERROR` with text) and `CoreError::Serialization` (wrapped in `CoreError::Io`). Removed catch-all so the compiler enforces exhaustive handling of all `CoreError` variants. | `s2_h8_dbwarn_preserves_cleanup_warning_on_database_and_serialization_errors` |

---

## 4. Verification Results

### 4.1 Automated Checks & Builds

| Command / Check | Commit State | Status | Exact Result |
| :--- | :--- | :---: | :--- |
| `cargo fmt --all -- --check` | `0d268b3` | **PASS** | Exit `0` |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | `0d268b3` | **PASS** | Exit `0` (0 warnings; fixed `clippy::manual_is_multiple_of` at `logging.rs:186`) |
| `cargo test -p localdev-core` (incl. all `HIGH-8` & `HIGH-10` focused tests) | `0d268b3` | **PASS** | **67 passed, 0 failed, 0 ignored** (0.72s) |
| `cargo test --workspace` *(45 suites)* | `e4f32f1` + `f09e7b4` *(pre-1-line `is_multiple_of` refactor)* | **PASS** | **239 passed, 0 failed, 1 ignored** (`+12` over M0.3.2 baseline `227 passed, 0 failed, 1 ignored`; `OQ-4.4` remained ignored) |
| `cargo build --release -p localdev-helper` | `0d268b3` | **PASS** | Exit `0` (20.34s) |
| `cargo build --release -p localdev-studio` | `0d268b3` | **PASS** | Exit `0` (2m 54s) |
| Real Windows `hosts` integrity | `0d268b3` | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched) |
| Gated `OQ-4.4` & cross-user OTS UAC tests | — | **NOT RUN** | Strictly prohibited in M0.3.3 |

### 4.2 Focused Test Counts

- **`redaction::tests`:** `21` passed (baseline `15`, `+6`).
- **`logging::tests`:** `14` passed (baseline `11`, `+3`).
- **`HIGH-8` (`db::tests`):** `12` passed (baseline `9`, `+3`).

---

## 5. Self-Review Checklist

- **UTF-8 safety:** Checked `write_redacted_cli_arg` raw byte comparison and `count_backslash_run` ASCII-only byte indexing (`b'\\'`, `b'"'`); zero unsafe UTF-8 string slicing introduced.
- **Integer overflow:** Used `saturating_add` / `saturating_sub` in `SecretRegistry` byte accounting, `split_bisects_registered_secret`, and `RedactingWriter` buffer cap math.
- **O(n²) loops:** All backslash-run scanning sites advance past full contiguous runs in one step; `find_safe_oversized_split` walks backward over candidate splits so `split_bisects_registered_secret` normally runs once.
- **Memory & recursion bounds:** `pending <= 64 KiB`; `SecretRegistry <= 512 entries / 256 KiB` (fails closed on overflow); `MAX_JSON_NESTING_DEPTH = 32`.
- **Error paths & lock poisoning:** `attach_cleanup_error` is exhaustive across all `CoreError` variants; `SecretRedactor` fails closed on poisoned `RwLock` and overflowed registry.
- **Handle lifetimes:** `cleanup_backup_tmp_safely` opens with `share_mode(0)` + `FILE_FLAG_OPEN_REPARSE_POINT` and marks the verified open handle via `FileDispositionInfo`; `open_regular_log_file` verifies `!FILE_ATTRIBUTE_REPARSE_POINT && !FILE_ATTRIBUTE_DIRECTORY` on the open handle before reading.

---

## 6. Documented Limitations & Windows VM Items

1. **Pre-open racing file + non-collision SQLite error (`HIGH-8`):** SQLite `VACUUM INTO` cannot accept a pre-opened Win32 handle. The new atomic `stage_dir` eliminates sibling filename collisions in `parent`, and `is_sqlite_preexisting_target_error()` catches both `"output file already exists"` and `SQLITE_NOTADB`. A theoretical race creating a valid-looking unrelated file inside the freshly created `stage_dir` while `VACUUM INTO` simultaneously fails with a *different* error (e.g., `SQLITE_FULL`/`SQLITE_IOERR`) remains inherent to SQLite's path-based `VACUUM INTO` interface.
2. **Path-based `MoveFileExW` swap window (`HIGH-8`):** Standard NTFS publication remains subject to the Win32 path-based rename limitation unless refactored to handle-based `SetFileInformationByHandle` / `FILE_RENAME_INFO`.
3. **Dangling file symlink at `dest` (`HIGH-8`):** Cannot run on this non-Admin/non-Developer-Mode host (`ERROR_PRIVILEGE_NOT_HELD (1314)`); remains a Windows VM test item.
4. **Physical disk-full volume (`HIGH-8`):** Simulated via hook; real near-full VHDX verification remains a Windows VM item.
5. **Streaming writer scope (`HIGH-10`):** Redaction covers documented formats (URLs, env/KV, auth headers, CLI flags, JSON through quadruple encoding with nesting depth ≤ 32, and registered secrets ≤ 512 entries / 256 KiB total). Unstructured arbitrary secrets not registered and not matching supported syntax are not claimed to be universally detectable.
6. **App shutdown flush ordering (`HIGH-10`):** Concurrent `tracing_appender::non_blocking` drop ordering should be verified during Windows VM end-to-end testing.
7. **Carry-forward Phase 6 items:** `M2-SEC-3` (`OQ-4.4` + cross-user OTS UAC — hard v1.0 blocker), `M2.1-R1` (Phase 7 M6), `HIGH-5` (Phase 7 M7), `HIGH4-R3` (dangling-symlink VM item), and `H8-I1` (Phase 7 M4) remain unchanged.

---

## 7. Status Breakdown & Next Step

| Finding | Implemented | Automated Tests Passed | Self-Reviewed | Independently Reviewed | Windows VM Verified | Public-Release Gate Satisfied |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`HIGH-8`** (`S2-H8-TOCTOU`, `DIR`, `DBWARN`) | **Yes** (`f09e7b4`) | **Yes** (12/12 focused; 239/239 workspace) | **Yes** | **Pending Stage 3 review** *(Stage 2 was `PASS WITH TARGETED FOLLOW-UPS`)* | **NO** *(dangling symlink + disk-full)* | **NO** |
| **`HIGH-10`** (`S2-H10-*` + `H10-7`) | **Yes** (`e4f32f1`, `0d268b3`) | **Yes** (35/35 focused; 239/239 workspace) | **Yes** | **Pending Stage 3 review** *(Stage 2 was `FAIL`)* | **NO** *(exit-flush check)* | **NO** |

**Recommended next step:** Authorize a **Stage 3 independent read-only security review** of `0d268b3` (`e4f32f1`, `f09e7b4`, `0d268b3`) covering `HIGH-8` and `HIGH-10`. Do **not** close Batch 1 or begin Batch 2 until Stage 3 independent review passes.
