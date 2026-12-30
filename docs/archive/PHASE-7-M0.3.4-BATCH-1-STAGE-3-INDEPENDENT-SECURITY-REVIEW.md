# LocalDev Studio — Phase 7 M0.3.4: Batch 1 Stage 3 Independent Security Review
## `HIGH-10` (Secret Redaction Security) & `HIGH-8` (SQLite Metadata Backup Safety)

**Document Status:** Independent Read-Only Stage 3 Security Review (Zero Application Source, Test, or Config Changes Made)  
**Date:** 2026-12-29  
**Branch:** `main`  
**Reviewed HEAD:** `49fae2fabb1d680ace9f96a64cdc3c881ba63914` (`49fae2f`)  
**Diff Reviewed:** `25a3931..49fae2f` (`e4f32f1`, `f09e7b4`, `0d268b3`, `49fae2f`)  
**Independent Reviewers:** Fresh read-only subagent (`8874303c-ff35-4abc-8d8e-0514188481fe`) + isolated outside-repo adversarial Rust harness (`m034_probe`) + parent cross-verification directly against live source and full verification suite at `49fae2f`.

---

## A. Repository Integrity

- **Repository root:** `D:/local-dev`
- **Branch:** `main`
- **Initial HEAD:** `49fae2fabb1d680ace9f96a64cdc3c881ba63914` (`49fae2f`)
- **Working tree at start:** Clean (`## main`, zero staged/unstaged/untracked files)
- **Implementation commits verified present:** `e4f32f1`, `f09e7b4`, `0d268b3`, `49fae2f`
- **Prior review files preserved:** Unmodified (`PHASE-7-M0.3-*`, `PHASE-7-M0.3.1-*`, `PHASE-7-M0.3.2-*`, `PHASE-7-M0.3.3-*`)
- **Real Windows `hosts` integrity:** `C:\WINDOWS\System32\drivers\etc\hosts` — `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched)
- **Source/test/config modifications in M0.3.4:** **Zero** (documentation-only review commit).

---

## B. Review Methodology

1. **Mandatory initial audit** of Git state, commits, diff stat (`25a3931..49fae2f`: 5 files, +1,395 / -416), and real Windows `hosts` hash.
2. **Independent hostile static source audit** by fresh read-only subagent (`8874303c-ff35-4abc-8d8e-0514188481fe`) covering full live source of [redaction.rs](./crates/localdev-core/src/redaction.rs), [logging.rs](./crates/localdev-core/src/logging.rs), [db.rs](./crates/localdev-core/src/db.rs) (`HIGH-8` + `run_migrations` + tests), and [error.rs](./crates/localdev-core/src/error.rs).
3. **Direct parent source cross-verification** of key confirmed defects (`redaction.rs:1026-1031`, `1164-1245`, `1245-1330`; `logging.rs:60-90`; `error.rs:95-112`).
4. **Executed outside-repo adversarial probe (`m034_probe`)** compiled in `<appDataDir>/brain/.../scratch/m034_probe` (separate `Cargo.lock` and `target/`, zero tracked files modified) against real compiled `localdev-core` at `49fae2f` — testing UTF-8 panics, backslash scaling at 100k & 500k, CLI parsing, escaped whitespace, nested arrays, `SecretRegistry` encoding & overflow, log tail reading, and `MetadataDb::backup_to` junction/traversal handling.
5. **Full verification suite at HEAD `49fae2f`:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace` (45 suites), and release builds of `localdev-helper` and `localdev-studio`.

---

## C. `HIGH-10` Individual Verdicts

| Finding | Verdict | Key Evidence (Verified Live at `49fae2f`) |
| :--- | :---: | :--- |
| **`S2-H10-PANIC`** | **`PASS`** | `write_redacted_cli_arg()` (`redaction.rs:1295-1305`) uses raw byte comparison `bytes[..wrap_len] == bytes[bytes.len() - wrap_len..]`. **Executed `m034_probe`:** 10/10 Unicode/Euro/emoji/CJK/empty/short tests passed with zero panics. *(Minor static guard note: `split_bisects_registered_secret` at `redaction.rs:160-163` assumes `split_idx < buf.len()`.)* |
| **`S2-H10-DOS`** | **`FAIL`** | All 4 original Stage 2 `match_escaped_quote()` O(n²) sites in `redaction.rs` **are fixed** (`m034_probe` scaling: 100k backslashes `0.24–1.02 ms`, 500k `0.87–5.59 ms` — exact ~5× linear scaling!). **However, NEW High O(n²) CPU DoS introduced in `logging.rs:63-81` (`is_inside_url_authority`)** plus Medium-High amplification in `find_safe_oversized_split()` + `split_bisects_registered_secret()` (`S3-H10-SPLIT-AMPLIFY`). |
| **`S2-H10-CLI`** | **`FAIL`** | `-p"SECRET"`, `-p'SECRET'`, and `-p --password SECRET` are fixed (`m034_probe` PASS). **3 bypasses confirmed:** (1) `S3-H10-CLI-CASE` (`redaction.rs:1158-1161`: case-sensitive `is_known_cli_flag_name()` leaks `mysql -p --PASSWORD SECRET`); (2) `S3-H10-CLI-COLON` (`redaction.rs:1236-1237`: missing opening-quote check leaks `mysql -p":SECRET"` and `mysql -p':SECRET'`); (3) **`S3-H10-CLI-DELIM`** (**executed in `m034_probe`**): `mysql --password=ab;cdSECRET` → `mysql --password=[REDACTED]];cdSECRET` and `mysql --password=ab,cdSECRET` → `mysql --password=[REDACTED]],cdSECRET` (suffix leak + stray `]` from cross-pass interaction!). |
| **`S2-H10-WS`** | **`FAIL`** | `\\r\\n`, `\\t`, `\\\\t`, mixed `\\r\n`, and triple-JSON ws **are fixed** (`m034_probe` 12/13 PASS). **High bypass reproduced live in `m034_probe` (`S3-H10-WS-UNI`):** `{"password":\u0020"SYNTHETIC_TEST_SECRET_123"}` → `{"password":[REDACTED]"SYNTHETIC_TEST_SECRET_123"}` (`redaction.rs:801-829`). Also `skip_post_separator_ws()` skips `\\r`/`\r` even in unquoted values. |
| **`S2-H10-ARR`** | **`FAIL`** | `{"password":[{"b":"SECRET"}]}` and deep nested arrays/depth-40/depth-100/triple-encoded **are fixed** (`m034_probe` 14/14 PASS). **High bypass (`S3-H10-OBJ`):** direct nested object under sensitive key (`{"password":{"b":"SECRET"}}`, `{"Authorization":{"header":"Digest SECRET"}}`) still calls non-forced `redact_key_value_and_json_depth()` at `redaction.rs:1026-1031` and leaks `SECRET`. |
| **`S2-H10-SPLIT`** | **`FAIL`** | Delimited registered secrets, CLI flag sync, `\\"` desync, URL `&`, `Authorization:Bearer`, and `run == 3` are fixed. **New High O(n²) DoS (`S3-H10-DOS-AMP`)** in `is_inside_url_authority()` AND **High split bypass (`S3-H10-SPLIT-EQ`)** on `Authorization=Bearer SECRET` (`logging.rs:131-145` splits on `:` only, not `=`). Also `DB_PASSWORD=\\r\\n SECRET` splits after escaped newline and `logging.rs:177` omits `run >= esc_run`. |
| **`S2-H10-ENC`** | **`FAIL`** | Lowercase percent-encoding, `+`-space form encoding, double JSON-escape, and bounded `SecretRegistry` implemented (`m034_probe` 7/8 encoding tests PASS). **3 Medium defects:** (1) `S3-H10-ENC-BLACKOUT` (**executed in `m034_probe`**: permanently bricks all logging into `REGISTRY_LIMIT_REDACTED_MARKER` at **103** secrets with symbols/spaces — as low as ~74 with 7 distinct variants!); (2) `S3-H10-ORDER` (registered-secret pass runs before structural pass, so common short passwords like `"password"`/`"token"`/`"bearer"` break structural redaction of other secrets); (3) `S3-H10-ENC-MIX` (**executed in `m034_probe`**: mixed-case `%3ab%2Fc%20d` leaks!). |
| **`S2-H10-LOG`** | **`PASS WITH TARGETED FOLLOW-UPS`** | `pending <= 64 KiB` strictly enforced; `find_latest_log_file()` reuses `meta.modified()` + `metadata_is_reparse_point()`; Windows `open_regular_log_file()` verifies `!REPARSE_POINT && !DIRECTORY` on the exact `FILE_FLAG_OPEN_REPARSE_POINT` handle. Follow-ups: `init_logging()` lacks reparse-point checks on `logs_dir` (`S3-H10-INIT-REPARSE`); `read_file_tail()` uses unbounded `read_to_end()` instead of `take(MAX_TAIL_BYTES)`. |
| **`H10-7` *(reassessed)*** | **`PASS`** | `redaction.rs:1116-1126` stops standalone Bearer/Basic scan before any odd backslash run + `"` (incl. `run == 5`); even `\\"` handled cleanly. |
| **`H10-9` *(reassessed)*** | **`PASS WITH TARGETED FOLLOW-UPS`** | Same follow-ups as `S2-H10-LOG`. `EnvFilter` (`localdev_studio` vs `localdev_studio_lib`) remains a non-security debug-verbosity item deferred to Phase 6 M5. |

---

## D. `HIGH-8` Individual Verdicts

| Finding | Verdict | Key Evidence (Verified Live at `49fae2f`) |
| :--- | :---: | :--- |
| **`S2-H8-TOCTOU`** | **`PASS WITH TARGETED FOLLOW-UPS`** | Atomic `std::fs::create_dir(&stage_dir)` + `FILE_FLAG_OPEN_REPARSE_POINT` + `share_mode(0)` + `verify_open_handle_regular_single_link()` + `SetFileInformationByHandle(..., FileDispositionInfo, ...)` (`FILE_DISPOSITION_INFO { DeleteFile: 1 }`) cleanly eliminates post-validation handle-close-then-unlink. Real SQLite `SQLITE_NOTADB` and `"output file already exists"` collision checks verified. Residual: (1) unconditional `ErrorCode::NotADatabase` match could orphan a partial temp file on source DB corruption; (2) `validate_sqlite_backup_file()` opens `tmp_path` 3× (`Connection::open_with_flags` lacks `FILE_FLAG_OPEN_REPARSE_POINT`); (3) `stage_dir` doubles `fname` + ~50 bytes (`MAX_PATH = 260` edge case). |
| **`S2-H8-DIR`** | **`PASS WITH TARGETED FOLLOW-UPS`** | Relative path CWD resolution, single `symlink_metadata()` per segment, `idx == 0` guaranteed non-empty, and post-`create_dir_all()` full re-walk verified sound. **Executed `m034_probe`:** `junc\sub\..\meta.bak` properly refused with `PathBoundary`. Minor edge case: drive-relative Windows paths (`C:foo.bak`). |
| **`S2-H8-DBWARN`** | **`PASS WITH TARGETED FOLLOW-UPS`** | Exhaustive match with no catch-all preserves `cleanup_msg` on `CoreError::Database` (keeping original FFI code on `SqliteFailure`) and all other variants. Minor semantic note: wrapping `CoreError::Serialization` into `CoreError::Io` changes the frontend IPC `ErrorCode` from `CONFIG_ERROR` to `IO_ERROR` and puts `tmp_path` in `ApiError.message` ([error.rs:95-112](./crates/localdev-core/src/error.rs#L95-L112)). |

---

## E. New & Confirmed Findings Register

| ID | Severity | File:Line & Function | Evidence | Root Cause / Minimal Repro | Recommended Fix |
| :--- | :---: | :--- | :--- | :--- | :--- |
| **`S3-H10-DOS-AMP`** *(NEW in M0.3.3)* | **High** | `logging.rs:63-81, 129` (`is_inside_url_authority`) | Static (verified live source) | Backward `rposition` + forward `windows(3)` per `&` → **O(n²) CPU DoS** on `"a".repeat(16_384) + "&".repeat(45_000)` (~3.4B byte ops in 64 KiB) | Track URL-authority state incrementally in `find_safe_oversized_split()` forward loop |
| **`S3-H10-CLI-CASE`** | **High** | `redaction.rs:1158-1161, 1225` (`is_known_cli_flag_name`) | Static (verified live source) | Case-sensitive `.contains(&base)` lets `mysql -p --PASSWORD SECRET` leak `SECRET` | Compare with `eq_ignore_ascii_case` and reuse `CLI_SENSITIVE_LONG_FLAGS` |
| **`S3-H10-CLI-COLON`** | **High** | `redaction.rs:1236-1237` (`redact_cli_sensitive_flags`) | Static (verified live source) | `is_json_key` misses opening-quote check → `mysql -p":SECRET"` and `-p':SECRET'` leak `SECRET` | Require `i > 0 && bytes[i - 1] == bytes[after]` |
| **`S3-H10-CLI-DELIM`** | **High** | `redaction.rs` (`redact_key_value_and_json` + `redact_cli_sensitive_flags` interaction) | **Live executed (`m034_probe`)** | `mysql --password=ab;cdSECRET` → `mysql --password=[REDACTED]];cdSECRET` (and `,`) — suffix leak + stray `]` from KV-pass stopping at `;`/`,` followed by CLI-pass stopping at `]` | Have CLI pass run before KV pass or avoid re-redacting `[REDACTED]` and honor quoted/CLI arg span across `;`/`,` |
| **`S3-H10-OBJ`** | **High** | `redaction.rs:1026-1031` (`process_candidate_key` Value case 4) | Static (verified live source) | Direct nested object `{"password":{"b":"SECRET"}}` calls non-forced recursion and leaks `SECRET` | Route Value case 4 to `redact_object_values_forced()` |
| **`S3-H10-WS-UNI`** | **High** | `redaction.rs:801-829` (`skip_post_separator_ws`) | **Live executed (`m034_probe`)** | `{"password":\u0020"SECRET"}` → `{"password":[REDACTED]"SECRET"}` | Handle `\u0020`/`\u0009`/`\u000a`/`\u000d` (case-insensitive, backslash-run-aware), `\f`/`\v`, and Unicode ws |
| **`S3-H10-SPLIT-EQ`** | **High** | `logging.rs:131-145` (`find_safe_oversized_split`) | Static (verified live source) | `auth_tok` splits on `:` only, not `=` → `Authorization=Bearer SECRET` splits after `Bearer` | Split `auth_tok` on both `b':'` and `b'='` |
| **`S3-H10-ENC-BLACKOUT`** | **Medium** | `redaction.rs:10-11, 91-125` (`SecretRegistry`) | **Live executed (`m034_probe`: overflow at 103 secrets)** | Up to 7 variants per secret permanently set `overflowed = true`, blacking out **all** logging into `REGISTRY_LIMIT_REDACTED_MARKER` | Decouple logical-secret cap from variants; avoid storing 4 redundant upper/lower pct/form copies |
| **`S3-H10-ORDER`** | **Medium** | `redaction.rs:185-194` (`SecretRedactor::redact`) | Static | Registered-secret replacement runs *before* structural pass — common words (`"password"`, `"token"`, `"bearer"`) break structural redaction of *other* secrets | Run structural redaction before registered-secret replacement (or guard keys/flags/schemes) |
| **`S3-H10-ENC-MIX`** | **Medium** | `redaction.rs:28-75` (`percent_encode_secret`, `json_escape_secret`) | **Live executed (`m034_probe`)** | Mixed-case `a%3ab%2Fc%20d` leaks; PHP `\/` and `\uXXXX` escapes missed | Case-insensitive percent-decode/match; add `\/` variant |
| **`S3-H10-SPLIT-AMPLIFY`** | **Medium** | `logging.rs:195-198`, `redaction.rs:143-167` | Static | `find()` can call `split_bisects_registered_secret()` up to ~45k times against 256 KiB / re-lock when overflowed | Short-circuit overflow/poison once in `drain_oversized_if_needed()`; linear substring scan or precomputed blocked spans |
| **`S3-H10-INIT-REPARSE`** | **Medium** | `logging.rs:370-377` (`init_logging`) | Static | Calls `create_dir_all(logs_dir)` + `rolling::daily()` without reparse-point check | Reuse `metadata_is_reparse_point()` check before creating/opening `logs_dir` |
| **Low / Minor items** | **Low** | `redaction.rs`, `logging.rs`, `db.rs` | Static + `m034_probe` | `--password"SECRET"` (no sep, reproduced in `m034_probe`); `read_file_tail()` `read_to_end()` instead of `take(MAX_TAIL_BYTES)`; `run ∈ {1,3,7}` vs `{1,3,7,15}` & missing `run >= esc_run` at `logging.rs:177`; `DB_PASSWORD=\\r\\n SECRET` split; RFC 3986 `,`/`;` in URL userinfo; `split_bisects_registered_secret()` out-of-bounds guard; `is_sqlite_preexisting_target_error()` unconditional `NotADatabase`; `Serialization`→`Io` IPC code coercion; Windows drive-relative `C:foo.bak`; `stage_dir` `MAX_PATH` length | Address alongside Stage 3b polish where low-risk |

*Note on `m034_probe` cases `cli_p_then_unknown` and `cli_p_then_x`:* Expected tradeoff of `-p -secret` support (since `-x` / `--unknown-flag` are indistinguishable from passwords starting with `-`). Not counted as new defects.

---

## F. Full Verification Results (Executed at HEAD `49fae2f`)

| Check | Status | Exact Result |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | Exit `0` |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | Exit `0` (0 warnings) |
| `cargo test --workspace` *(45 suites)* | **PASS** | **239 passed, 0 failed, 1 ignored** (`OQ-4.4` remained ignored; matches M0.3.3 claim) |
| `cargo build --release -p localdev-helper` | **PASS** | Exit `0` (`1.04s`) |
| `cargo build --release -p localdev-studio` | **PASS** | Exit `0` (`2.10s`) |
| Outside-repo `m034_probe` (`release`) | **EXECUTED** | Confirmed `S2-H10-PANIC` (10/10 PASS), `S2-H10-DOS` linear scaling (100k `0.24–1.02 ms`, 500k `0.87–5.59 ms`), `S2-H10-ARR` (14/14 PASS), `h8_dotdot_through_junction` refused; **reproduced** `S3-H10-CLI-DELIM` (×2), `S3-H10-WS-UNI`, `S3-H10-ENC-MIX`, `S3-H10-ENC-BLACKOUT` (`overflow_at=103`), and `--password"SECRET"` |
| Real Windows `hosts` integrity | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched) |
| Gated `OQ-4.4` & cross-user OTS UAC tests | **NOT RUN** | Strictly prohibited in M0.3.4 |

---

## G. Security Assessment & H. Remaining Risks

M0.3.3 genuinely fixed the original Stage 2 reproducers for `S2-H10-PANIC`, `H10-7`, all 4 original `match_escaped_quote()` O(n²) sites, `{"password":[{"b":"SECRET"}]}`, double-escaped `\\r\\n`, `-p"SECRET"`, `-p --password SECRET`, and all 3 `HIGH-8` items (`S2-H8-TOCTOU`, `S2-H8-DIR`, `S2-H8-DBWARN`).

However, **`HIGH-10` still fails independent sign-off** because of **7 confirmed High defects** (including a newly introduced O(n²) CPU DoS in `is_inside_url_authority()` and 6 deterministic plaintext leaks) plus **5 Medium defects** (notably permanent log blackout at ~74–103 complex secrets and redaction-order corruption).

### Windows-Specific / Environment-Dependent Items (Still Unverified)
1. **Dangling file symlink at `dest` (`HIGH-8`):** `ERROR_PRIVILEGE_NOT_HELD (1314)` without Admin/Developer Mode — requires Windows VM test.
2. **Physical near-full VHDX disk-full test (`HIGH-8`):** Simulated via hook — requires Windows VM test.
3. **Concurrent `tracing_appender::non_blocking` shutdown flush ordering (`HIGH-10`):** Requires Windows VM verification.
4. **Inherent Win32 `MoveFileExW` & SQLite path-based `VACUUM INTO` swap windows (`HIGH-8`):** Documented architectural limitations.

---

## I. Final Verdict

| Scope | Verdict | Safe to Close? |
| :--- | :---: | :---: |
| **`HIGH-10` (Secret Redaction Security)** | **`FAIL`** | **NO** *(7 High + 5 Medium defects confirmed)* |
| **`HIGH-8` (SQLite Metadata Backup Safety)** | **`PASS WITH TARGETED FOLLOW-UPS`** | **Safe with documented follow-ups + VM items** |
| **Phase 7 M0.3.3 Batch 1 Overall** | **`FAIL`** | **NO — Do NOT close Batch 1 or start Batch 2** |

---

## J. Next Recommendation

**Perform one consolidated remediation milestone (`Phase 7 M0.3.5 — Stage 3b Targeted Fix`) before reassessment**, strictly fixing:
1. `S3-H10-DOS-AMP` (incremental URL-authority state in `find_safe_oversized_split()`)
2. `S3-H10-CLI-CASE` (case-insensitive `is_known_cli_flag_name()`)
3. `S3-H10-CLI-COLON` (require matching opening quote before `-p`)
4. `S3-H10-CLI-DELIM` (fix KV/CLI double-pass `[REDACTED]]` corruption & `;`/`,` suffix leak)
5. `S3-H10-OBJ` (route Value case 4 to `redact_object_values_forced()`)
6. `S3-H10-WS-UNI` (handle `\u0020`/`\u0009`/`\u000a`/`\u000d`/`\f`/`\v` in `skip_post_separator_ws()`)
7. `S3-H10-SPLIT-EQ` (split `auth_tok` on both `:` and `=`)
8. `S3-H10-ENC-BLACKOUT`, `S3-H10-ORDER`, `S3-H10-ENC-MIX`, `S3-H10-SPLIT-AMPLIFY`, `S3-H10-INIT-REPARSE` + `read_file_tail()` `take(MAX_TAIL_BYTES)` + optional minor `HIGH-8` polish (`NotADatabase` message/source guard, avoid `Serialization`→`Io` IPC code coercion).

**STOP:** Stage 3 independent review complete. Zero application code modified. Waiting for explicit user authorization before implementing fixes or starting Batch 2.
