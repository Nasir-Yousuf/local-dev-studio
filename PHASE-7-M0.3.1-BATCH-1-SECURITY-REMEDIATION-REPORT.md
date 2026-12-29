# LocalDev Studio — Phase 7 M0.3.1: Batch 1 Security Remediation Report
## Addressing All M0.3 Independent Review Findings (`H10-1`–`H10-9`, `H8-1`–`H8-3`)

**Date:** 2026-12-29  
**Branch:** `main`  
**Starting HEAD:** `9eaabe3aefa88349e40fc9201c8db1c4e0d034e5` (`9eaabe3` — `PHASE-7-M0.3`)  
**Implementation Commits:**
- `fa42a4c` — `fix(logging): prevent oversized streaming secret leakage` (`H10-1`, `H10-2`, `H10-9`)
- `ceab8d2` — `fix(logging): harden auth, JSON, CLI, and encoded secret redaction` (`H10-3`–`H10-8`, `H10-9`)
- `2eda8a4` — `fix(db): secure metadata backup staging and directory validation` (`H8-1`, `H8-2`, `H8-3`)
- `b60e01c` — `style(logging): apply cargo fmt to Batch 1.1 remediation files`

**Scope:** Strictly the authorized **M0.3.1** remediation for `HIGH-10` and `HIGH-8` findings from [PHASE-7-M0.3-BATCH-1-INDEPENDENT-SECURITY-REVIEW.md](./PHASE-7-M0.3-BATCH-1-INDEPENDENT-SECURITY-REVIEW.md). Zero Batch 2–4, Phase 7 M1, NSIS, signing, or UAC work started.

> **Governance Notice:** No finding is marked **Independently Reviewed** or **Windows VM Verified** in this report. A fresh Stage 2 independent security review is required before closing Batch 1.

---

## 1. Initial Repository State

- Root: `D:/local-dev` · Branch: `main` · HEAD: `9eaabe3` (clean tree, zero staged/unstaged/untracked changes)
- Both `PHASE-7-M0.3-BATCH-1-INDEPENDENT-SECURITY-REVIEW.md` and `PHASE-7-M0.2-BATCH-1-REMEDIATION-REPORT.md` confirmed present
- Real Windows `hosts` baseline: `C:\WINDOWS\System32\drivers\etc\hosts` (`880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65`)

---

## 2. Independent Review Findings Addressed

### `HIGH-10` (`crates/localdev-core/src/logging.rs`, `crates/localdev-core/src/redaction.rs`)

| ID | Original Defect | Correction Implemented | Regression Test(s) |
| :--- | :--- | :--- | :--- |
| **`H10-1`** | Multi-write `>64 KiB` unbroken line cleared `pending` without discard flag, leaking subsequent chunks | Added `discarding_oversized_line: bool` and `enter_oversized_discard()`, setting state **before** calling `write_all(REDACTED_OVERSIZED_SEGMENT)`. Discards all bytes until `\n` (emitting `\n` on recovery), emits nothing on `flush()`/`Drop` while discarding, and preserves discard state on transient inner I/O error. | `h10_1_multi_write_oversized_unbroken_secret_discards_until_newline`, `h10_1_writer_error_during_oversized_transition_stays_discarding` |
| **`H10-2`** | `rposition` split inside open quoted/JSON/CLI secrets on `>64 KiB` lines (and registered secrets `>32 KiB`) | Added `find_safe_oversized_split()` tracking `SplitQuoteState` (`None`, `Single`, `Double`, `JsonEscaped`) and forbidding splits immediately after `=`, `:`, auth schemes, or sensitive CLI flags. Fails closed via `enter_oversized_discard()` when no safe unquoted split exists **or** `max_registered_secret_len() >= REDACTING_WRITER_MAX_BUF / 2` (`32 KiB`). | `h10_2_oversized_quoted_secret_with_delimiter_and_long_registered_secret_never_leak` |
| **`H10-3`** | O(n²) heap/CPU DoS via `input[val_start..].to_ascii_lowercase()` on repeated `authorization:` | Replaced with zero-allocation byte prefix comparison `bytes[val_start..val_start + scheme.len()].eq_ignore_ascii_case(scheme.as_bytes())`. | `h10_3_repeated_authorization_headers_run_linearly` (160 KB / 10,000 repeats, completes `< 2s`) |
| **`H10-4`** | Missed `password = secret`, newline after sep (`"password":\n"secret"`), and `\t ` after sep (`\"password\":\t "secret"`) | Allowed horizontal whitespace before `=`/`:` on sensitive keys; unified `' '`, `'\t'`, JSON-escaped `\t`/`\r`/`\n`, and newline+indentation/quote lookahead into `skip_post_separator_ws()`. | `h10_4_redacts_spaced_equals_newlines_and_json_escaped_tab_space` |
| **`H10-5`** | Nested arrays (`[["S1"],"S2"]`), object+raw/`Digest` array items, and triple-encoded JSON leaked secrets | Added recursive `redact_array_value()` + `find_matching_brace()` with explicit `MAX_JSON_NESTING_DEPTH = 32` (failing closed with `[REDACTED_DEPTH_LIMIT]`). Generalized `match_escaped_quote()` / `scan_quoted_value_run()` to handle `run ∈ {1, 3, 7}` (double-, triple-, and quadruple-encoded JSON) using `period = 2 * (R + 1)`. | `h10_5_redacts_nested_arrays_object_plus_raw_digest_and_triple_encoded_json` |
| **`H10-6`** | `-p -secret` skipped, JSON-escaped `--password=\"my secret\"` leaked, `,`/`;`/`)` truncated unquoted CLI values | Updated `consume_cli_arg_value()` and `write_redacted_cli_arg()` to handle JSON-escaped `\"`/`\\\"` quoting; replaced `bytes[p] != b'-'` with explicit `CLI_KNOWN_NON_SECRET_FLAGS` allowlist; removed `,`/`;`/`)` from unquoted CLI stop characters while preserving `-P` port and `-p -u root`. | `h10_6_redacts_hyphen_secret_json_escaped_cli_and_delimiter_values` |
| **`H10-7`** | Standalone `Bearer SECRET\"` corrupted JSON escape; `"Apache basic auth enabled"` false-positive | Stopped standalone token scanning before `match_escaped_quote()` so `\"` stays intact; added `looks_like_basic_credential()` (len ≥ 8 with digit/upper/symbol) for standalone `basic ` outside `Authorization:` headers. | `h10_7_standalone_bearer_preserves_json_escaped_quote`, `leaves_unrelated_log_lines_intact` |
| **`H10-8`** | Missing sensitive keys/CLI flags and JSON-escaped/percent-encoded `register_secret` values | Added `passphrase`, `dsn`, `cookie`, `set-cookie`, `session_id`, `db_uri`, `database_uri`, `_passphrase`/`-passphrase`/`-apikey`/`_secretkey`/`_uri` suffixes, and `--pass`, `--db-password`, `--db-pass`, `--root-password`, `--passphrase`, snake_case CLI flags. `register_secret()` now also registers `json_escape_secret()` and `percent_encode_secret()` variants when distinct. | `h10_8_redacts_encoded_registered_secrets_and_new_keys_flags` |
| **`H10-9`** | Oversized `extend_from_slice` before draining; `find_latest_log_file()` followed symlinks; `1https://` scheme edge case | `RedactingWriter::write()` now feeds input in bounded `<= 64 KiB` chunks; `find_latest_log_file()` uses `symlink_metadata()` + `is_reparse_point()`; `redact_url_userinfo()` strips leading digits when validating scheme. *(Note: `EnvFilter::new("info,localdev_studio=debug")` vs `localdev_studio_lib` intentionally left for Phase 6 M5 logging milestone so debug log verbosity isn't altered unexpectedly.)* | `high10_redacts_url_userinfo_encoded_and_query_params` (`1https://...`), `tail_reader_returns_bounded_redacted_lines` |

### `HIGH-8` (`crates/localdev-core/src/db.rs`)

| ID | Original Defect | Correction Implemented | Regression Test(s) |
| :--- | :--- | :--- | :--- |
| **`H8-1`** | Staging TOCTOU could unlink a pre-existing file if `VACUUM INTO` failed with `"output file already exists"`; cleanup omitted hardlink check | Added `is_sqlite_output_already_exists()` — skips `cleanup_backup_tmp_safely()` when `VACUUM INTO` fails because an entry already existed! Hardened `cleanup_backup_tmp_safely()` to reuse a single `symlink_metadata()` result and call `verify_regular_single_link_handle()` before unlinking. | `h8_1_collision_does_not_delete_preexisting_file_and_hardlink_cleanup_refused` |
| **`H8-2`** | `ensure_backup_parent_safe()` swallowed non-`NotFound` `symlink_metadata()` errors, issued a second `is_dir()` stat, and skipped ancestor reparse walk | Added `metadata_is_reparse_point(&meta)` and `ensure_no_reparse_in_dir_hierarchy(&parent)` walking every existing ancestor via single `symlink_metadata()` per segment; matched `symlink_metadata(&parent)` explicitly propagating `PermissionDenied`/I/O errors without calling `create_dir_all()`. | `h8_2_refuses_ancestor_junction_and_junction_at_dest` (ancestor junction, junction at `dest`, dir at `dest`, file at parent) |
| **`H8-3`** | `validate_sqlite_backup_file()` did not re-check handle attributes on the `sync_all()` handle, discarded `sqlite_master` count, and `attach_cleanup_error()` flattened `CoreError` variants | Extracted `verify_open_handle_regular_single_link(&file, path)` and called it directly on the `File` opened for `sync_all()`; rejected 0-table empty SQLite DBs (`WHERE type = 'table'`); preserved original `CoreError` variant (`Io`, `PathBoundary`, `Validation`, `Conflict`, `NotFound`) inside `attach_cleanup_error()`. | `h8_3_rejects_empty_and_zero_table_sqlite_and_preserves_error_variant` |
| **`H8-I1`** | Informational: `run_migrations()` backs up once before V2..V5; `to_string_lossy()` on unpaired UTF-16 | **Not changed (remains Informational)** — pre-existing migration design belongs to Phase 7 M4 upgrade flow; unpaired UTF-16 fails safely. | N/A |

---

## 3. Files Modified

- [crates/localdev-core/src/logging.rs](file:///d:/local-dev/crates/localdev-core/src/logging.rs) (`H10-1`, `H10-2`, `H10-9` + 3 new tests)
- [crates/localdev-core/src/redaction.rs](file:///d:/local-dev/crates/localdev-core/src/redaction.rs) (`H10-3`–`H10-8`, `H10-9` + 6 new tests)
- [crates/localdev-core/src/db.rs](file:///d:/local-dev/crates/localdev-core/src/db.rs) (`H8-1`, `H8-2`, `H8-3` + 3 new tests)
- [PHASE-7-M0.1-REMEDIATION-MATRIX.md](file:///d:/local-dev/PHASE-7-M0.1-REMEDIATION-MATRIX.md) (status updated to reflect M0.3.1 pending Stage 2 independent review)
- `PHASE-7-M0.3.1-BATCH-1-SECURITY-REMEDIATION-REPORT.md` (this report)

Zero new dependencies added (`Cargo.toml` and `Cargo.lock` untouched). Zero frontend/IPC contract changes.

---

## 4. Verification & Build Results

| Check | Result | Exact Details |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | Exit `0` |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | Exit `0` (0 warnings, `26.62s`) |
| `cargo test --workspace` | **PASS** | **227 passed, 0 failed, 1 ignored** (`+11` vs M0.2 `216`; `+28` vs M0 `199`) |
| Focused `HIGH-8` tests (`db::tests::h8_*`, `high8*`, `tracks_tasks_and_creates_vacuum_backup`) | **PASS** | **9 passed, 0 failed** |
| Focused `HIGH-10` tests (`redaction::tests` 15/15 + `logging::tests` 11/11) | **PASS** | **26 passed, 0 failed** |
| `cargo build --release -p localdev-helper` | **PASS** | `2,113,536` bytes (`2.02 MiB` — unchanged), `18.68s` |
| `cargo build --release -p localdev-studio` | **PASS** | `24,665,600` bytes (`23.52 MiB`), `2m 45s` |
| Frontend checks | **Not re-run (unaffected)** | Zero frontend or IPC contract changes |
| Ignored test (`OQ-4.4`) | **NOT RUN** | `gated_real_windows_hosts_uac_smoke_test` remains `#[ignore]` |
| Real Windows `hosts` integrity | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (unchanged) |

---

## 5. Remaining Limitations & Windows VM Items

- **Defined-format redaction only (`HIGH-10`):** Unlabeled free-form secrets require `register_secret()`. Standalone `Digest`/`Token` words outside `Authorization:` headers remain unredacted to avoid mangling ordinary English prose.
- **Unbroken / open-quote lines `>64 KiB` (`HIGH-10`):** Replaced with `[REDACTED_OVERSIZED_SEGMENT]` and discarded until `\n` to maintain bounded memory and fail-closed security.
- **`EnvFilter` target mismatch (`H10-9`):** `"info,localdev_studio=debug"` vs `localdev_studio_lib` intentionally deferred to Phase 6 M5 logging work.
- **Windows VM items (`HIGH-8`):** Dangling file symlink at `dest` (`ERROR_PRIVILEGE_NOT_HELD (1314)` on dev host), real physical disk-full volume test, and path-based `MoveFileExW` parent-swap OS caveat remain documented.
- **Pre-existing `HIGH-8` note (`H8-I1`):** `run_migrations()` single snapshot before V2..V5 remains Informational for Phase 7 M4.

---

## 6. Security Status Matrix (Five-Column Tracking)

| Finding | Implemented | Automated Tests Passed | Independently Reviewed | Windows VM Verified | Public-Release Gate Satisfied |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **`HIGH-8`** (`H8-1`, `H8-2`, `H8-3`) | **Yes** (`2eda8a4`) | **Yes** (9/9 focused; 227/227 workspace) | **NO — Pending Stage 2** | **NO** *(dangling symlink + real disk-full)* | **NO — Pending Stage 2 review** |
| **`HIGH-10`** (`H10-1`–`H10-9`*) | **Yes** (`fa42a4c`, `ceab8d2`, `b60e01c`) | **Yes** (26/26 focused; 227/227 workspace) | **NO — Pending Stage 2** | **NO** *(concurrent exit-flush check)* | **NO — Pending Stage 2 review** |

*(Note: `*` `H10-9` security items fixed; `EnvFilter` target name deferred to M5.)*

**What Next Independent Review Must Verify:**
1. `RedactingWriter::find_safe_oversized_split()` quote/escape tracking & `discarding_oversized_line` state transitions (including `write()` errors and CRLF splitting across calls).
2. Zero-alloc `auth_mode`, `skip_post_separator_ws()` multiline lookahead (false-positive check), `redact_array_value()` + `find_matching_brace()` + `MAX_JSON_NESTING_DEPTH = 32`, triple/quadruple-encoded backslash parity math (`period = 2*(R+1)`), CLI `-p` allowlist, and standalone `Bearer`/`Basic` heuristic.
3. `is_sqlite_output_already_exists()` error-matching reliability across SQLite versions, `cleanup_backup_tmp_safely()` single-link handle check, `ensure_no_reparse_in_dir_hierarchy()`, `verify_open_handle_regular_single_link()` on `sync_all()` handle, and `attach_cleanup_error()` variant preservation.

**STOP:** M0.3.1 remediation is complete and ready for Stage 2 independent security review. **Batch 2 has NOT been started.**
