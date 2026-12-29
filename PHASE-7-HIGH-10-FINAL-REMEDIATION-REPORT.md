# LocalDev Studio — Phase 7: Final `HIGH-10` Remediation Report
## Remaining Four M0.3.6 Medium Findings (`M036-LIVE-1`, `M036-LIVE-2`, `NEW-4`, `NEW-5`)

**Date:** 2026-12-30  
**Branch:** `main`  
**Starting HEAD:** `43d2340a533c2c886a620b5f90d03e4c4a042fce` (`43d2340`)  
**Implementation Commit:** `b7ae8d8`  
**Source Review:** [PHASE-7-M0.3.6-HIGH-10-INDEPENDENT-SECURITY-REASSESSMENT.md](./PHASE-7-M0.3.6-HIGH-10-INDEPENDENT-SECURITY-REASSESSMENT.md) (`bf83e55`)  
**Prior High Fixes:** [PHASE-7-HIGH-10-TARGETED-REMEDIATION-REPORT.md](./PHASE-7-HIGH-10-TARGETED-REMEDIATION-REPORT.md) (`43d2340`)

---

## 1. Summary

Implemented root-cause fixes and regression tests for all **4 remaining Medium-severity `HIGH-10` findings** from the M0.3.6 independent reassessment, with zero new dependencies and zero changes outside `crates/localdev-core/src/redaction.rs` (+ documentation):

| Finding | Severity | Status | Commit |
| :--- | :---: | :---: | :---: |
| **`M036-LIVE-1`** | **Medium** | **Fixed & tested** *(independent re-review pending)* | `b7ae8d8` |
| **`M036-LIVE-2`** | **Medium** | **Fixed & tested** *(independent re-review pending)* | `b7ae8d8` |
| **`NEW-4`** | **Medium** | **Fixed & tested** *(independent re-review pending)* | `b7ae8d8` |
| **`NEW-5`** | **Medium** | **Fixed & tested** *(independent re-review pending)* | `b7ae8d8` |

Combined with `0c7cfae` and `b0d406d`, all **3 High** (`NEW-1`, `NEW-2`, `NEW-3`) and all **5 Medium** (`M036-LIVE-1`, `M036-LIVE-2`, `M036-LIVE-3`, `NEW-4`, `NEW-5`) M0.3.6 findings are now fixed and covered by regression tests. Zero changes were made to `HIGH-8`, M1 packaging, M7 CI/CD, frontend, IPC contracts, or real Windows configuration.

---

## 2. Exact Findings, Root Causes, Fixes & Regression Tests

### 2.1 `M036-LIVE-1` (Medium — `[REDACTED]SECRET` Concatenation Spoofing)
- **File / Functions:** [crates/localdev-core/src/redaction.rs](./crates/localdev-core/src/redaction.rs) — `redact_object_values_forced()`, `process_candidate_key()`, `redact_unquoted_value()`, `redact_bearer_and_basic_tokens()`, `consume_cli_arg_value()`.
- **Original reproductions:**
  - `password=[REDACTED]SYNTHETIC_TEST_SECRET_123` → `password=[[REDACTED]]SYNTHETIC_TEST_SECRET_123`
  - `password=[REDACTED]baz` → `password=[[REDACTED]]baz`
  - `mysql --password=[REDACTED]SYNTHETIC_TEST_SECRET_123` → `mysql --password=[REDACTED]]SYNTHETIC_TEST_SECRET_123`
  - `Authorization: Bearer [REDACTED]SYNTHETIC_TEST_SECRET_123` → `Authorization: Bearer [REDACTED]]SYNTHETIC_TEST_SECRET_123`
- **Root cause:** Each `[REDACTED]` preservation guard only matched standalone markers ending at EOF or a stop delimiter. When followed immediately by trailing characters (e.g., `SECRET`), execution fell through to the unquoted scanner (or array case `[`), stopping at the `]` inside `[REDACTED]` and leaving the suffix exposed with a doubled/stray bracket.
- **Fix:** When `input[pos..]` starts with `REDACTED_MARKER` and `after_marker` is **not** at EOF or a stop delimiter, scanning now resumes from `after_marker` through the next stop delimiter and emits a single `[REDACTED]` (while standalone `[REDACTED]` remains preserved verbatim and idempotent). Handled before Value case 1 (`[`) in both `process_candidate_key()` and `redact_object_values_forced()`, and in `redact_unquoted_value()`, `redact_bearer_and_basic_tokens()`, and `consume_cli_arg_value()`.
- **Regression assertions:** Covered in `redaction::tests::m036_medium_live1_live2_new4_new5` (KV, `baz` suffix, CLI `--password=`, `Authorization: Bearer`, JSON object, nested wrapper object, plus idempotency checks).

### 2.2 `M036-LIVE-2` (Medium — `token=Bearer SECRET` Auth Scheme on Non-`Authorization` Keys)
- **File / Functions:** [crates/localdev-core/src/redaction.rs](./crates/localdev-core/src/redaction.rs) — `starts_with_auth_scheme()`, `redact_unquoted_value()`, `process_candidate_key()`, `redact_object_values_forced()`.
- **Original reproduction:** `token=Bearer SYNTHETIC_TEST_SECRET_123` → `token=[REDACTED] SYNTHETIC_TEST_SECRET_123`.
- **Root cause:** Because `token` (and other generic sensitive keys like `api_key`) is not in `is_auth_key()`, Value case 5 treated `Bearer` as the entire unquoted value, replaced it with `[REDACTED]`, and left `SECRET` intact while erasing the scheme that Pass 4 (`redact_bearer_and_basic_tokens()`) looked for.
- **Fix:** Extracted shared `starts_with_auth_scheme()` and `redact_unquoted_value()`. For any unquoted sensitive value (including inside nested forced-redacted objects), `effective_auth_mode = auth_mode || starts_with_auth_scheme(bytes, val_start).is_some()`. Schemes followed by horizontal whitespace and a token are preserved (`token=Bearer [REDACTED]`, `api_key=Basic [REDACTED]`), including concatenated `[REDACTED]SECRET` spoofs.
- **Regression assertions:** Covered in `redaction::tests::m036_medium_live1_live2_new4_new5` (`token=Bearer SECRET`, `api_key=Basic SECRET`, `token=Bearer [REDACTED]SECRET`, `token=Bearer SECRET;next=ok`, and nested `{"wrapper":{"token":Bearer SECRET}}`).

### 2.3 `NEW-4` (Medium — Unicode Whitespace Escapes & `\n` + `\u0020`)
- **File / Functions:** [crates/localdev-core/src/redaction.rs](./crates/localdev-core/src/redaction.rs) — `is_unicode_ws_codepoint()`, `match_raw_unicode_ws()`, `match_escaped_ws()`, `skip_post_separator_ws()`.
- **Original reproductions:** `{"password":\u2028"SECRET"}`, `{"password":\u3000"SECRET"}`; also `\u2029`, `\uFEFF`, `\u{00A0}`, and `password:\n\u0020"SECRET"`.
- **Root cause:**
  - `match_escaped_ws()` only recognized `\u00XX` (`0x09/0x0a/0x0b/0x0c/0x0d/0x20/0xA0`) and did not handle 4-hex non-`0x00XX` escapes or Rust-style `\u{HEX}` escapes.
  - `skip_post_separator_ws()` only skipped raw UTF-8 `U+00A0` (`0xC2 0xA0`) and its `\r`/`\n` lookahead only checked `is_ascii_whitespace()`, failing to skip `\u0020` after `\n`.
- **Fix:**
  - Extended `match_escaped_ws()` to match any 4-hex `\uXXXX` (case-insensitive) and bounded 1..=6 hex-digit `\u{HEX}` code point where `char::is_whitespace() || c == '\u{FEFF}'`.
  - Added `match_raw_unicode_ws()` for raw UTF-8 `U+00A0`, `U+0085`, `U+2028`, `U+2029`, `U+3000`, and `U+FEFF`, used across all branches of `skip_post_separator_ws()`.
  - Updated the `\r`/`\n` lookahead loop in `skip_post_separator_ws()` to advance past raw and escaped Unicode whitespace while keeping bare unindented newlines (`password:\nhello`) unredacted.
- **Regression assertions:** Covered in `redaction::tests::m036_medium_live1_live2_new4_new5` (`\u2028`, `\u2029`, `\u3000`, `\uFEFF`, `\u{00A0}`, `\u{2028}`, `password:\n\u0020"SECRET"`, raw UTF-8 `U+2028`/`U+3000`, plus `password:\nhello` negative check).

### 2.4 `NEW-5` (Medium — Duplicate `mysql -p -p SECRET` & Unquoted `]`/`'`/`"` in CLI Passwords)
- **File / Functions:** [crates/localdev-core/src/redaction.rs](./crates/localdev-core/src/redaction.rs) — `CLI_KNOWN_FLAG_NAMES`, `CliStopCtx`, `redact_cli_sensitive_flags()`, `consume_cli_arg_value()`.
- **Original reproductions:**
  - `mysql -p -p SECRET` → `mysql -p [REDACTED] SECRET` (static; `"-p"` missing from `CLI_KNOWN_FLAG_NAMES`).
  - `mysql --password=ab]cdSECRET` → `mysql --password=[REDACTED]]cdSECRET`
  - `mysql --password=ab'cdSECRET` → `mysql --password=[REDACTED]'cdSECRET`
  - `mysql --password=ab"cdSECRET` → `mysql --password=[REDACTED]"cdSECRET`
- **Root cause:**
  - `"-p"` was absent from `CLI_KNOWN_FLAG_NAMES`, so the first `-p` consumed the second `-p` as its password and left `SECRET` unredacted.
  - `consume_cli_arg_value()` unconditionally stopped at `]`, `}`, `'`, and `"` even when no corresponding container/quote was open before the flag.
- **Fix:**
  - Added exact lowercase `"-p"` to `CLI_KNOWN_FLAG_NAMES` (short flags remain case-sensitive so `-P` stays port).
  - Added `CliStopCtx` computed from incremental O(1)-per-byte `open_brackets`, `open_braces`, `in_dq`, and `in_sq` state in `redact_cli_sensitive_flags()` (advancing backslash runs in O(1) to avoid mis-toggling quote state or O(n²) scans, and ignoring word-internal apostrophes). `]`/`}` stop only when an unmatched container is open outside quotes; `"`/`'` stop only when inside a matching open quote.
- **Regression assertions:** Covered in `redaction::tests::m036_medium_live1_live2_new4_new5` (`mysql -p -p SECRET`, `mysql --password=ab]cdSECRET`, `[INFO] mysql --password=ab]cdSECRET`, `mysql --password=ab'cdSECRET`, `mysql --password=ab"cdSECRET`, JSON-embedded `{"cmd":"mysql --password=SECRET","user":"alice"}`, JSON-embedded `ab]cdSECRET`, plus `-P 3306 -u root` preservation check).

---

## 3. Verification Results

All checks were executed sequentially against the final implementation commit `b7ae8d8` (no frontend files changed; frontend checks not applicable):

| Check | Status | Exact Result |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | Exit `0` |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | Exit `0` (0 warnings) |
| Focused `HIGH-10` tests (`cargo test -p localdev-core -- redaction::tests logging::tests`) | **PASS** | **45 passed, 0 failed, 0 ignored** (`0.29s`) |
| Full `cargo test --workspace` (single clean run) | **PASS** | **249 passed, 0 failed, 1 ignored** across **45 suites** (`+1` vs `43d2340`'s `248/0/1`; `OQ-4.4` remained ignored) |
| Isolated `m034_probe` live re-run (`release` against `b7ae8d8`) | **EXECUTED** | **All 9 previously failing Medium checks flipped to PASS** (`cli_rbracket_in_pw`, `cli_spoof_marker_cat`, `cli_spoof_cli_cat`, `cli_spoof_auth_cat`, `cli_pw_single_quote_in_val`, `cli_pw_double_quote_in_val`, `ws_u2028`, `ws_u3000`, `auth_eq_token_key`). `SUMMARY fails=1` — down from `10` total prior failures; **only `enc_php_slash_dbl` (Low `NEW-7`) remains**. Perf: `dos_spaces_64k` `4.19 ms`, `dos_amp_64k` `3.69 ms`, `dos_bs_u_64k_500sec` `164.53 ms`, `dos_pct_64k_500sec` `467.86 ms`. |
| Real Windows `hosts` integrity | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched) |
| Gated `OQ-4.4` & OTS UAC tests | **NOT RUN** | Strictly prohibited |

---

## 4. Remaining `HIGH-10` Limitations & Release Status

No High or Medium M0.3.6 `HIGH-10` reproduction remains failing. The following Low/informational, architectural, and environment-dependent items remain open:

- **`NEW-6` (Low–Medium — Perf Amplification):** Naive O(n·m) matching in `replace_encoded_secret()` / `collect_secret_blocked_spans()` under extreme indicator floods with 500 registered secrets (`164.53 ms`–`467.86 ms` per 64 KiB line in release mode).
- **`NEW-7` (Low — Double-Escaped PHP Slash / Mixed Encoding):** `m034_probe` `enc_php_slash_dbl` (`x=a:b\\/c d` unchanged) and JSON-escaped `\\`/`\"`/`\n`/`\r`/`\t` mixed with `%XX`/`\u00XX`. Explicitly out of scope for this Medium batch.
- **`NEW-8` (Low — Drive-Relative Path):** Windows `C:logs` bypasses ancestor walk in `ensure_logs_dir_safe()`; not reachable from current `StoragePaths`-derived absolute-path callers.
- **`NEW-9` (Low/Info):** `\"-p\":\"VAL\"` / `{"-p" : "VAL"}` over-redacted (fail-closed); `escaped_quote_from_run` `{1,3,7}` vs `logging.rs` `{1,3,7,15}`; inherent `tracing_appender::rolling::daily` path-based TOCTOU; `find_latest_log_file()` leaf-only directory check.
- **Independent review & Windows VM verification pending:** `HIGH-10` fixes at `0c7cfae`, `b0d406d`, and `b7ae8d8` have **not** yet undergone independent security re-review, and `tracing_appender::non_blocking` shutdown/exit-flush ordering and dangling-symlink refusal remain unverified on a Windows VM.
- **Unchanged unrelated release gates:** `HIGH-8` follow-ups/VM items, `M2-SEC-3` (`OQ-4.4` + cross-user OTS UAC), `M2.1-R1`, `HIGH-5`, `HIGH4-R3`, `H8-I1`, `OD-7.1`, `OD-7.2`, and remaining Phase 6 `HIGH` findings remain open.
