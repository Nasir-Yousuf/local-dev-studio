# LocalDev Studio — Phase 7 M0.3.2: Batch 1 Stage 2 Independent Security Review
## `HIGH-10` (Secret Redaction Security) & `HIGH-8` (SQLite Metadata Backup Safety)

**Document Status:** Independent Read-Only Stage 2 Security Review (Zero Source, Test, or Config Changes Made)  
**Date:** 2026-12-29  
**Reviewed HEAD:** `b16e87eaa8a56164587cc01c5171e4e610233cca` (`b16e87e`)  
**Branch:** `main`  
**Independent Reviewer:** Separate fresh read-only subagent `08443f00-dd0f-4ad2-8c81-a651d3da271b`, key defects cross-verified directly against live source by parent agent.

---

## 1. Executive Summary

Stage 2 hostile review of M0.3.1 (`b16e87e`) confirms that several M0.3 flaws (`H10-1` multi-write discard state, original `H10-3` `to_ascii_lowercase()` DoS, `H10-4` single-backslash spacing, `H10-5` `period = 2*(R+1)` parity math, `H8-1`/`H8-2` fail-closed `PermissionDenied` & ancestor junction checks) **were** properly implemented.

**However, Stage 2 uncovered 6 High-severity defects in `HIGH-10`** — including a **reproducible UTF-8 slice panic** in `write_redacted_cli_arg()`, **4 newly introduced O(n²) backslash-run CPU DoS sites** via `match_escaped_quote()`, and **multiple deterministic plaintext secret leaks** (attached quoted `-p"secret"`, `-p --password SECRET`, double-encoded `\\r\\n\"SECRET\"`, object-in-sensitive-array, registered secrets with delimiters across oversized splits, missing CLI flags in `find_safe_oversized_split()`, `\\"` quote desync, and `&` inside oversized URLs) — plus **1 Medium (`CoreError::Database` cleanup-warning drop)** and minor Low items in `HIGH-8`.

### Overall Verdicts

| Scope | Verdict | Safe to Close? |
| :--- | :---: | :---: |
| **`HIGH-10` (Secret Redaction Security)** | **`FAIL`** | **NO — Not safe to close** |
| **`HIGH-8` (SQLite Metadata Backup Safety)** | **`PASS WITH TARGETED FOLLOW-UPS`** | **Safe with documented follow-ups** *(fix `H8-3` `CoreError::Database` warning drop recommended)* |
| **Phase 7 M0.3.1 Batch 1 Overall** | **`FAIL`** | **NO — Do NOT close Batch 1 or start Batch 2** |

**Findings Summary:** **0 Critical · 6 High · 3 Medium · 2 Low · 1 Informational**

---

## 2. Authorization & Scope

Strictly read-only independent security review of M0.3.1 (`fa42a4c`, `ceab8d2`, `2eda8a4`, `b60e01c`, `b16e87e`). Zero application source, test, config, dependency, IPC, `hosts`, UAC, or user-data modifications performed.

---

## 3. Repository State

- **Root:** `D:/local-dev` · **Branch:** `main` · **Initial HEAD:** `b16e87e` (clean tree, zero staged/unstaged/untracked changes)
- **Commits confirmed present:** `b16e87e`, `b60e01c`, `2eda8a4`, `ceab8d2`, `fa42a4c`, `9eaabe3`, `57531d9`, `a42633e`, `793ff30`, `f6f7de7`
- **Docs confirmed present:** `PHASE-7-M0.3-BATCH-1-INDEPENDENT-SECURITY-REVIEW.md`, `PHASE-7-M0.3.1-BATCH-1-SECURITY-REMEDIATION-REPORT.md`
- **Real Windows `hosts` integrity:** `C:\WINDOWS\System32\drivers\etc\hosts` — `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched)

---

## 4. Documents, Commits & Files Reviewed

- Documents: `PHASE-7-M0.3-BATCH-1-INDEPENDENT-SECURITY-REVIEW.md`, `PHASE-7-M0.3.1-BATCH-1-SECURITY-REMEDIATION-REPORT.md`, `PHASE-7-M0.1-REMEDIATION-MATRIX.md`, `PHASE-7-M0.1-UNRESOLVED-HIGH-FINDINGS-ASSESSMENT.md`, `PHASE-6-ROADMAP-ASSESSMENT.md`, `PHASE-6-PRODUCTION-READINESS-MATRIX.md`, `PHASE-7-ROADMAP-ASSESSMENT.md`, `PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md`.
- Source (inspected in full): [crates/localdev-core/src/logging.rs](./crates/localdev-core/src/logging.rs), [crates/localdev-core/src/redaction.rs](./crates/localdev-core/src/redaction.rs), [crates/localdev-core/src/db.rs](./crates/localdev-core/src/db.rs) (`HIGH-8` + `run_migrations` + all tests), and workspace callers.

---

## 5. Review Methodology

1. Mandatory Git & `hosts` audit.
2. Fresh independent adversarial code audit by separate read-only subagent (`08443f00-dd0f-4ad2-8c81-a651d3da271b`).
3. Direct parent cross-verification of key defects (`redaction.rs:975`, `redaction.rs:1027`, `db.rs:2127`).
4. Full baseline verification suite (`cargo fmt --check`, `clippy -D warnings`, focused `HIGH-8`/`HIGH-10` tests, full `cargo test --workspace`).

---

## 6. `HIGH-10` Individual Verdicts

| Finding | Verdict | Key Evidence |
| :--- | :---: | :--- |
| **`H10-1`** | **`PASS`** | `enter_oversized_discard()` sets `discarding_oversized_line = true` and clears `pending` **before** `write_all(REDACTED_OVERSIZED_SEGMENT)` (`logging.rs:198-203`). Transient I/O error keeps discard state. `flush()` holds partial lines; `Drop`/`drain_final()` emit nothing while discarding. CRLF split safely transitions on `\n`. |
| **`H10-2`** | **`FAIL`** | **(High)** Multiple leaks: (1) Registered secret `<32 KiB` containing a space/delimiter splits across `idx` (`logging.rs:212-227`); (2) 9 CLI flags missing from `find_safe_oversized_split()` (`logging.rs:94-117`: `--passphrase`, `--access_token`, `--refresh_token`, `--api_key`, `--secret-key`, `--client_secret`, `--mysql_pwd`, `--auth_token`, `--private_key`); (3) `SplitQuoteState::None` mis-parses `\\"` as `JsonEscaped`, causing premature close (`logging.rs:68-73`); (4) `&` splits URL userinfo (`https://user:p&ss@host`); (5) `Authorization:Bearer SECRET` (no space after `:`) allows split. False fail-closed on `run == 3` in `JsonEscaped` and unpaired prose apostrophe `'`. |
| **`H10-3`** | **`FAIL`** | Original `to_ascii_lowercase()` DoS IS fixed (`redaction.rs:782-811`), **BUT 4 NEW O(n²) backslash-run DoS sites** introduced via `match_escaped_quote()` returning `None` while callers advance by 1 byte: `redaction.rs:542`, `627`, `869`, `1019` (`"\\".repeat(100_000)` → ~5B iterations). |
| **`H10-4`** | **`FAIL`** | Spaced `=`/`:`, plain newlines, and single-backslash `\t ` fixed. **Bypass:** `skip_post_separator_ws()` (`redaction.rs:574-579`) skips single-backslash `\t`/`\r`/`\n` only — double-/triple-encoded `r#"\"password\":\\r\\n\"SYNTHETIC_TEST_SECRET_123\""#` leaks plaintext! |
| **`H10-5`** | **`FAIL`** | `period = 2*(R+1)` parity math & `MAX_JSON_NESTING_DEPTH = 32` verified sound. **2 High bugs:** (1) **`write_redacted_cli_arg()` (`redaction.rs:1027`) slices `raw_arg[bytes.len() - wrap_len..]` without char-boundary check → instant UTF-8 panic** on `mysql --password=\"€`, `mysql --password=\"🔒`, `-p\"€`; (2) **`redact_array_value()` (`redaction.rs:466-472`)** recurses into object elements without force-redacting values → `{"password":[{"b":"SECRET"}]}` leaks plaintext! |
| **`H10-6`** | **`FAIL`** | **(1)** `redaction.rs:973-984` has `&& !matches!(bytes[after], b'"' | b'\'')`, completely skipping **`mysql -p"SYNTHETIC_TEST_SECRET_123"`** and `mysql -p'SECRET'`; **(2)** `--password` missing from `CLI_KNOWN_NON_SECRET_FLAGS` (`redaction.rs:961-971`), so **`mysql -p --password SECRET`** consumes `--password` and leaks `SECRET`; **(3)** UTF-8 panic on unclosed JSON-escaped `-p\"€` (`redaction.rs:1027`). |
| **`H10-7`** | **`PASS WITH TARGETED FOLLOW-UPS`** | Standalone `Bearer SECRET\"` stops cleanly before `\"`; `looks_like_basic_credential()` prevents `"Apache basic auth enabled"`. Minor: `Bearer SECRET\\\\\"` (`run == 5`) not matched; line 869 O(n²) tracked under `H10-3`. |
| **`H10-8`** | **`FAIL`** *(Medium)* | Lowercase percent-encoding (`%3a`/`%2f`) bypasses uppercase-only `percent_encode_secret()`; form-encoded `+`-for-space missed; double-encoded registered secrets missed; `registered` list has unbounded count/bytes and O(m²) insert cost. |
| **`H10-9`** | **`PASS WITH TARGETED FOLLOW-UPS`** | `write()` chunk-feeds `64 KiB` slices (peak `pending` `128 KiB`, not strictly `64 KiB`). `find_latest_log_file()` checks `symlink_metadata`, but line 397 calls `entry.metadata()` and `read_file_tail()` omits `FILE_FLAG_OPEN_REPARSE_POINT`. `1https://` URL fix verified. **`EnvFilter` (`localdev_studio` vs `localdev_studio_lib`):** non-security debug-verbosity issue; legitimately deferred to Phase 6 M5. |

---

## 7. `HIGH-8` Individual Verdicts

| Finding | Verdict | Key Evidence |
| :--- | :---: | :--- |
| **`H8-1`** | **`PASS WITH TARGETED FOLLOW-UPS`** | `is_sqlite_output_already_exists()` matches SQLite's `"output file already exists"`. Residual theoretical TOCTOU: if a file appears at `tmp_path` AND `VACUUM INTO` fails with a *different* error (`SQLITE_FULL`/`SQLITE_IOERR`), `cleanup_backup_tmp_safely()` may unlink it; path-based `remove_file()` follows handle close (mitigable via `FILE_FLAG_DELETE_ON_CLOSE` / `SetFileInformationByHandle`). Test `h8_1` mocks the error string rather than testing a real SQLite collision. |
| **`H8-2`** | **`PASS WITH TARGETED FOLLOW-UPS`** | Non-`NotFound` errors on ancestors propagate cleanly without `create_dir_all()`. Minor: duplicate `symlink_metadata(&parent)` stat; relative paths don't walk CWD/ancestors above CWD; post-`create_dir_all()` only re-checks `&parent` (not ancestors). |
| **`H8-3`** | **`PASS WITH TARGETED FOLLOW-UPS`** *(Medium)* | `verify_open_handle_regular_single_link(&file, path)` properly validates the exact `sync_all()` handle; 0-table DBs rejected. **Confirmed gap (`db.rs:2118-2129`):** `attach_cleanup_error()` uses `other => other`, silently dropping `cleanup_msg` for **`CoreError::Database`** (the exact variant from `VACUUM INTO`!) and `CoreError::Serialization`. Also opens `tmp_path` 3× (`Connection::open_with_flags` lacks `FILE_FLAG_OPEN_REPARSE_POINT`). |
| **`H8-I1`** | **`INFORMATIONAL`** | Unchanged pre-existing behavior (`run_migrations()` snapshots once before V2..V5; `to_string_lossy()` fails safely on unpaired UTF-16). Tracked for Phase 7 M4. |

---

## 8. Newly Discovered & Confirmed Vulnerabilities (Consolidated Register)

| ID | Severity | File:Line & Function | Root Cause / Repro | Recommended Fix |
| :--- | :---: | :--- | :--- | :--- |
| **`S2-H10-PANIC`** | **High** | `redaction.rs:1027` (`write_redacted_cli_arg`) | Byte-slices `raw_arg[bytes.len() - wrap_len..]` without UTF-8 boundary check. Repro: `mysql --password=\"€` → **panic** | Compare `bytes[..wrap_len] == bytes[bytes.len() - wrap_len..]` |
| **`S2-H10-DOS`** | **High** | `redaction.rs:542, 627, 869, 1019` (`match_escaped_quote` callers) | Re-scans full contiguous `\` run advancing 1 byte on mismatch → **O(n²) CPU DoS** on `"\\".repeat(100_000)` | Advance past the entire non-matching backslash run in one step |
| **`S2-H10-CLI`** | **High** | `redaction.rs:961-984` (`redact_cli_sensitive_flags`) | Skips attached quoted `-p"SECRET"` / `-p'SECRET'`; `--password` missing from `CLI_KNOWN_NON_SECRET_FLAGS` (`-p --password SECRET` leaks `SECRET`) | Remove `!matches!(bytes[after], b'"' \| b'\'')` (guard JSON `"-p":` via `:`); expand non-secret allowlist & `--flag=` prefix check |
| **`S2-H10-WS`** | **High** | `redaction.rs:574-579` (`skip_post_separator_ws`) | Only skips single-backslash `\t`/`\r`/`\n` — `\"password\":\\r\\n\"SECRET\"` leaks `SECRET` | Skip multi-backslash encoded `\t`/`\r`/`\n` runs |
| **`S2-H10-ARR`** | **High** | `redaction.rs:466-472` (`redact_array_value`) | Recurses into object elements without force-redacting values (`{"password":[{"b":"SECRET"}]}` leaks `SECRET`) | Pass `force_redact` mode for objects directly inside a sensitive key's array |
| **`S2-H10-SPLIT`** | **High** | `logging.rs:58-174, 212-227` (`find_safe_oversized_split`, `drain_oversized_if_needed`) | Registered secret `<32 KiB` with delimiter splits across `idx`; 9 CLI flags missing; `\\"` desync in `None`; `&` splits URL userinfo; `Authorization:Bearer` splits; `run == 3` false discard | Never split inside registered-secret span; sync CLI flag list; skip `\\` pairs; don't split inside URL userinfo / after `Authorization:Bearer`; handle `run == 3` |
| **`S2-H10-ENC`** | **Medium** | `redaction.rs:18-75` (`register_secret`) | Uppercase-only percent encoding (`%3a` missed); `+`-for-space form encoding missed; double-encoded variants missed; unbounded count/memory | Case-insensitive or lowercase+uppercase percent-encoding, `+` space variant, double-escape, and size/count cap |
| **`S2-H8-DBWARN`** | **Medium** | `db.rs:2118-2129` (`attach_cleanup_error`) | `other => other` drops `cleanup_msg` on `CoreError::Database` (returned by `VACUUM INTO`) & `CoreError::Serialization` | Log/preserve cleanup warning for `Database` and `Serialization` variants |
| **`S2-H8-TOCTOU`** | **Medium** | `db.rs:2062-2107` (`cleanup_backup_tmp_safely`) | Path-based unlink after handle close; unrelated file at `tmp_path` could be deleted if `VACUUM INTO` fails with non-`already exists` error | Handle-based delete (`FILE_FLAG_DELETE_ON_CLOSE` / `SetFileInformationByHandle`) |
| **`S2-H10-LOG`** | **Low** | `logging.rs:270, 397, 407-415` | Peak `pending` reaches `128 KiB`; `entry.metadata()` & `read_file_tail()` omit `FILE_FLAG_OPEN_REPARSE_POINT` | Reuse `meta.modified()`; open log tail with `FILE_FLAG_OPEN_REPARSE_POINT`; document `128 KiB` cap |
| **`S2-H8-DIR`** | **Low** | `db.rs:1977-2035, 2133-2201` | Relative paths skip CWD/ancestors; post-`create_dir_all` doesn't re-walk ancestors; 3× opens on `tmp_path` | Resolve relative paths against CWD for walk; re-walk after `create_dir_all`; reduce redundant opens |
| **`H8-I1`** | **Info** | `db.rs:559, 572-584` | Pre-existing single snapshot before V2..V5; `to_string_lossy` on unpaired UTF-16 | Track in Phase 7 M4 upgrade flow |

---

## 9. Full Verification Results (Executed on `main` @ `b16e87e`)

| Check | Status | Exact Result |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | Exit `0` |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | Exit `0` (0 warnings) |
| Focused `HIGH-8` tests (`h8_*` 3 + `high8*` 5 + `tracks_tasks` 1) | **PASS** | **9 passed, 0 failed** |
| Focused `HIGH-10` tests (`redaction::tests` 15 + `logging::tests` 11) | **PASS** | **26 passed, 0 failed** |
| `cargo test --workspace` | **PASS** | **227 passed, 0 failed, 1 ignored** (`OQ-4.4` — matches M0.3.1 baseline exactly) |
| Real Windows `hosts` integrity | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched) |
| Gated `OQ-4.4` & OTS UAC tests | **NOT RUN** | Strictly prohibited in M0.3.2 |

*(Adversarial probes in M0.3.2 were performed by direct static/trace analysis rather than mutating tracked source; exact minimal reproducers are recorded in §6 and §8 to become regression tests in the follow-up fix.)*

---

## 10. Windows-Specific Limitations (Reassessed)

1. **Dangling file symlink at `dest` (`HIGH-8`):** Still unexecutable on this non-Admin/non-Developer-Mode host (`ERROR_PRIVILEGE_NOT_HELD (1314)`). Required VM test: Win10/11 VM with Developer Mode enabled, `mklink` dangling target at `dest`, confirm refusal without target creation or leftover `.tmp`.
2. **Real physical disk-full volume (`HIGH-8`):** Still simulated via hook. Required VM test: near-full small VHDX confirming `VACUUM INTO` / `sync_all()` preserve prior valid backup intact.
3. **Junction behavior (`HIGH-8`):** Junction parent, ancestor junction, and junction **at `dest`** are all verified on this host (`mklink /J` works without Admin).
4. **Path-based `MoveFileExW` swap window (`HIGH-8`):** Inherent Win32 limitation (same-volume rename cannot be made FD-relative on standard NTFS without handle-based `SetFileInformationByHandle` / `FILE_RENAME_INFO`).
5. **Concurrent `tracing_appender::non_blocking` exit-flush ordering (`HIGH-10`):** Verify under real Windows app shutdown that `LoggingGuard` drops last and flushes all trailing `RedactingWriter::drop()` events redacted.

---

## 11. Security Status & Release Gate

| Finding | Implemented | Automated Tests Passed | Independently Reviewed | Windows VM Verified | Public-Release Gate Satisfied |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **`HIGH-8`** (`H8-1`–`H8-3`) | Yes (`2eda8a4`) | Yes (9/9 focused; 227/227 workspace) | **Stage 2: `PASS WITH TARGETED FOLLOW-UPS`** | **NO** *(dangling symlink + real disk-full)* | **NO** |
| **`HIGH-10`** (`H10-1`–`H10-9`) | Partial (needs M0.3.3 fix) | Yes (26/26 existing; missing new repros) | **Stage 2: `FAIL`** | **NO** *(exit-flush check)* | **NO** |

---

## 12. Recommended Next Milestone

- **Can Batch 1 close?** **NO** (6 confirmed High defects remain in `HIGH-10`).
- **Should Batch 2 start?** **NO.**
- **Recommended next milestone:** **Phase 7 M0.3.3 — Targeted Batch 1 Stage 3 Remediation** fixing strictly:
  1. `S2-H10-PANIC` (1-line byte comparison in `write_redacted_cli_arg`)
  2. `S2-H10-DOS` (skip non-matching `\` runs across all 4 call sites)
  3. `S2-H10-CLI` (`-p"secret"`, `-p --password SECRET`)
  4. `S2-H10-WS` (multi-backslash encoded `\t`/`\r`/`\n`)
  5. `S2-H10-ARR` (`force_redact` inside sensitive arrays)
  6. `S2-H10-SPLIT` (registered-secret delimiter check, CLI flag sync, `\\"` desync, URL `&`, `Authorization:Bearer`, `run == 3`)
  7. `S2-H10-ENC` (case-insensitive percent-encoding, `+` space, `registered` cap)
  8. `S2-H8-DBWARN` (preserve `cleanup_msg` on `CoreError::Database` / `Serialization`)
  9. Add regression tests for every reproducer above, followed by a focused Stage 3 independent sign-off before Batch 2!

**STOP:** Stage 2 independent review complete. Zero application code modified. Waiting for explicit user authorization before implementing any fix or starting Batch 2.
