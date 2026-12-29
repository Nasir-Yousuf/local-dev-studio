# LocalDev Studio — Phase 7: Targeted `HIGH-10` Security Remediation Report
## M0.3.6 High Findings (`NEW-1`, `NEW-2`, `NEW-3`) + Coupled `M036-LIVE-3`

**Date:** 2026-12-30  
**Branch:** `main`  
**Starting HEAD:** `462797ff9bbd041ab7c0245b5001aa3bb783c71b` (`462797f`)  
**Implementation Commits:** `0c7cfae`, `b0d406d`  
**Source Review:** [PHASE-7-M0.3.6-HIGH-10-INDEPENDENT-SECURITY-REASSESSMENT.md](./PHASE-7-M0.3.6-HIGH-10-INDEPENDENT-SECURITY-REASSESSMENT.md) (`bf83e55`)

---

## 1. Summary

Implemented targeted root-cause fixes for all **3 High-severity `HIGH-10` findings** identified in the M0.3.6 independent reassessment — plus the trivial 3-line directly coupled Medium bug `M036-LIVE-3` (and hoisted `has_bs`/`has_pct` checks outside the per-secret loop, reducing `NEW-6` amplification):

| Finding | Severity | Status | Commit |
| :--- | :---: | :---: | :---: |
| **`NEW-1`** | **High** | **Fixed & tested** *(independent re-review pending)* | `0c7cfae` |
| **`NEW-2`** | **High** | **Fixed & tested** *(independent re-review pending)* | `b0d406d` |
| **`NEW-3`** | **High/Med** | **Fixed & tested** *(independent re-review pending)* | `0c7cfae` |
| **`M036-LIVE-3`** | **Medium** *(coupled)* | **Fixed & tested** *(independent re-review pending)* | `b0d406d` |
| **`M036-LIVE-1`, `M036-LIVE-2`, `NEW-4`, `NEW-5`** | **Medium** | **Unchanged — explicitly deferred follow-ups** | — |

Zero new dependencies added. Zero changes to `HIGH-8`, M1 packaging, M7 CI/CD, frontend, or IPC contracts.

---

## 2. Exact Findings, Root Causes, Fixes & Regression Tests

### 2.1 `NEW-1` (High — O(n²) CPU DoS in `find_safe_oversized_split()`)
- **File / Function:** [crates/localdev-core/src/logging.rs](./crates/localdev-core/src/logging.rs) — `find_safe_oversized_split()`.
- **Original defect:** Calling `buf[..i].trim_ascii_end()` and `prev_slice.iter().rposition(...)` on every delimiter in `search_start..search_end` walked backward across contiguous trailing spaces/tabs (`"a" + " ".repeat(64_000)`, `"password=" + " ".repeat(64_000)`, `"a" + " \t".repeat(32_000)` → ~1.67B byte checks per 64 KiB line).
- **Fix:** Replaced all backward scans (`trim_ascii_end`, `rposition`, `rsplit`) with incremental **O(1)-per-byte** state (`last_non_ws_byte`, `tok_start`, `tok_end`, `auth_tok_start`, `prev_was_ws`, `cur_tok_has_eq`).
- **Regression test:** `logging::tests::m036_new1_whitespace_flood_linear_and_new3_cli_unquoted_delimiters` (64k spaces, `password=` + 64k spaces asserting `None` fail-closed, 32k `" \t"` — completes strictly linearly in `< 1s`).

### 2.2 `NEW-2` (High — `S3-H10-ORDER` Suffix-Leak Regression)
- **File / Function:** [crates/localdev-core/src/redaction.rs](./crates/localdev-core/src/redaction.rs) — `SecretRedactor::redact()`, `secret_has_structural_stop()`, `apply_registered_secret()`.
- **Original defect:** Moving all registered-secret matching to Pass 5 (after structural Passes 1–4) caused unquoted KV/Bearer/URL passes to truncate values at stop characters (`' '`, `;`, `,`, `&`, `)`, `]`, `}`), destroying the full literal match for Pass 5 and leaking trailing suffixes (e.g., registered `"foo barbaz"` in `"password=foo barbaz ok"` → `"password=[REDACTED] barbaz ok"`).
- **Fix:** Split registered-secret replacement cleanly:
  - **Pre-pass (before Passes 1–4):** Scrubs registered secrets containing any structural stop/delimiter char (`secret_has_structural_stop()` — such secrets cannot collide with keys/flags/auth schemes).
  - **Post-pass (Pass 5, after Passes 1–4):** Scrubs single-token registered secrets (`"password"`, `"token"`, `"bearer"`, etc.) so they still cannot break structural redaction of unrelated secrets.
  - Also hoisted `has_backslash_in` / `has_pct_or_plus_in` outside the per-secret loop (partially mitigating `NEW-6`).
- **Regression test:** `redaction::tests::m036_new2_stop_char_registered_secrets_and_live3_literal_percent` (`password=foo barbaz ok`, `password=abc;def ok`, `Authorization: Bearer foo;bar ok`, `https://u:sec;ret@host/path`, `token=p,q&r ok`, plus single-word keyword preservation checks).

### 2.3 `NEW-3` (High/Medium — >64 KiB Unquoted CLI Password Split Leak)
- **File / Function:** [crates/localdev-core/src/logging.rs](./crates/localdev-core/src/logging.rs) — `find_safe_oversized_split()`, `is_sensitive_cli_flag_token()`.
- **Original defect:** `find_safe_oversized_split()` had no `in_cli_unquoted_value` state; on >64 KiB lines, `;`/`,`/`&` inside unquoted CLI passwords (`--password=ab;cdSECRET`, `--password ab;cdSECRET`, `-pab;cdSECRET`, `-p ab;cdSECRET`) were accepted as split points, leaking the trailing suffix.
- **Fix:** Added incremental `cli_expects_value` and `in_cli_unquoted_value` state (handling `--flag=val`, `--flag val`, `-pval`, and `-p val`, keeping exact lowercase `-p` distinct from `-P` port). Suppresses `,`/`;`/`&` as split candidates until whitespace, container closers `}`/`]`, or quotes.
- **Regression test:** `logging::tests::m036_new1_whitespace_flood_linear_and_new3_cli_unquoted_delimiters` (direct delimiter-boundary assertions + real `RedactingWriter` >64 KiB chunked writes across all 6 CLI variants + `-P 3306;ok` negative check).

### 2.4 `M036-LIVE-3` (Medium, Directly Coupled — Literal `%` Failing `%25`)
- **File / Function:** [crates/localdev-core/src/redaction.rs](./crates/localdev-core/src/redaction.rs) — `match_encoded_secret_byte()`.
- **Original defect:** `if hay[pos] == sb { return Some(1); }` executed before the `%XX` check, so a registered secret containing literal `%` (`r"p%q+r\s"`) failed to match `%25` (`x=p%25q%2Br%5Cs`).
- **Fix:** Moved the `%XX` check (when `allow_percent` is true) ahead of the literal `hay[pos] == sb` check.
- **Regression test:** `redaction::tests::m036_new2_stop_char_registered_secrets_and_live3_literal_percent`.

---

## 3. Verification Results

| Check | Status | Exact Result |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` (`b0d406d`) | **PASS** | Exit `0` |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` (`b0d406d`) | **PASS** | Exit `0` (0 warnings) |
| Focused `HIGH-10` tests (`redaction::tests` + `logging::tests`) | **PASS** | **44 passed, 0 failed, 0 ignored** (`0.39s`) |
| Full `cargo test --workspace` (single uninterrupted run at `b0d406d`) | **PASS** | **248 passed, 0 failed, 1 ignored** across 45 suites (`+2` vs M0.3.5 `246/0/1`; `OQ-4.4` remained ignored) |
| Isolated `m034_probe` live re-run (`release` against `b0d406d`) | **EXECUTED** | `ord_space_secret_in_kv` (**PASS**, was FAIL), `enc_pct_plus_bs` (**PASS**, was FAIL), `dos_spaces_64k` (`2.83 ms`), `dos_amp_64k` (`2.67 ms`), `dos_bs_u_64k_500sec` (`158.75 ms`, down from `268.68 ms`), `dos_pct_64k_500sec` (`371.72 ms`, down from `439.13 ms`); **10 remaining failures match deferred Medium/Low items exactly** |
| Real Windows `hosts` integrity | **PASS** | `SHA-256 = 73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched) |
| Gated `OQ-4.4` & OTS UAC tests | **NOT RUN** | Strictly prohibited |

---

## 4. Remaining Medium & Low Follow-Ups (NOT Resolved Here)

All 4 remaining Medium findings and Low items from M0.3.6 remain explicitly open and unmasked:
- **`M036-LIVE-1` (Medium):** Concatenated `[REDACTED]SECRET` spoofing (`cli_spoof_marker_cat`, `cli_spoof_cli_cat`, `cli_spoof_auth_cat`).
- **`M036-LIVE-2` (Medium):** `token=Bearer SECRET` → `token=[REDACTED] SECRET`.
- **`NEW-4` (Medium):** Non-`0x00XX` Unicode whitespace (`\u2028`, `\u2029`, `\u3000`, `\uFEFF`, `\u{00A0}`) and `password:\n\u0020"SECRET"`.
- **`NEW-5` (Medium):** Unquoted `]`/`'`/`"` inside CLI password values (`ab]cdSECRET`, `ab'cdSECRET`, `ab"cdSECRET`) and duplicate `mysql -p -p SECRET` (`"-p"` absent from `CLI_KNOWN_FLAG_NAMES`).
- **Low:** `NEW-6` naive O(n·m) loops under indicator floods (per-secret `out.contains` hoisting already improved latency by ~15–41%), `NEW-7` (`\\/` double-escaped PHP slash & mixed JSON+`%XX`), `NEW-8` (Windows drive-relative `C:logs`), `NEW-9` (minor notes).
- **VM & Release Gates:** `HIGH-10` remains **not independently re-reviewed** post-`b0d406d`; `HIGH-8`, `M2-SEC-3` (`OQ-4.4` + OTS UAC), `M2.1-R1`, `HIGH-5`, `HIGH4-R3`, `H8-I1`, `OD-7.1`, `OD-7.2`, and remaining Phase 6 `HIGH` items remain open.
