# LocalDev Studio — Phase 7 M0.3.6: Independent Security Reassessment
## Consolidated `HIGH-10` Remediation (`d46a55f` / `4481a35`)

**Document Status:** Independent Read-Only Security Reassessment (Zero Application Source, Test, or Config Changes Made)  
**Date:** 2026-12-29  
**Branch:** `main`  
**Reviewed HEAD:** `4481a35649911d52bd4d59d440943fa482fdd3a8` (`4481a35`)  
**Implementation Commit:** `d46a55f` (diff `5a91a5c..d46a55f`: 2 source files, +1,017 / -174)  
**Independent Reviewers:** Fresh read-only subagent (`b61e3321-6a0b-40a9-92be-0fc5400b9906`) + expanded outside-repo adversarial probe (`m034_probe`, `release`) + direct parent source cross-verification + independent re-run of focused `HIGH-10` tests (`42/42` at `4481a35`).

---

## 1. Repository State

- **Repository root:** `D:/local-dev`
- **Branch:** `main`
- **HEAD at start:** `4481a35649911d52bd4d59d440943fa482fdd3a8` (`4481a35`) — clean working tree (`## main`)
- **Commits verified present:** `4481a35`, `83fe8ff`, `d46a55f`, `5a91a5c`, `49fae2f`
- **Prior review & implementation reports preserved:** Unmodified
- **Real Windows `hosts` integrity:** `C:\WINDOWS\System32\drivers\etc\hosts` — `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched)
- **Source/test/config modifications in M0.3.6:** **Zero** (single review document added)

---

## 2. Review Scope & Methodology

1. **Initial audit** of Git state, commit chain, diff stat (`5a91a5c..d46a55f`), and Windows `hosts` hash.
2. **Independent hostile static source audit** by fresh read-only subagent (`b61e3321-6a0b-40a9-92be-0fc5400b9906`) covering full live source of [redaction.rs](./crates/localdev-core/src/redaction.rs) (2,301 lines), [logging.rs](./crates/localdev-core/src/logging.rs) (1,345 lines), and downstream callers across `localdev-process`, `localdev-composer`, `localdev-mysql`, `localdev-apache`, `localdev-laravel`, and `src-tauri`.
3. **Independent execution of focused `HIGH-10` tests** at `4481a35`: `cargo test -p localdev-core -- redaction::tests logging::tests` (`42 passed, 0 failed, 0 ignored` in `0.23s`).
4. **Expanded outside-repo adversarial probe (`m034_probe`, `release`)** run against compiled `localdev-core` at `4481a35`, exercising new M0.3.5 attack surfaces (`[REDACTED]` marker spoofing, cross-boundary registered secrets, Unicode escapes `\u2028`/`\u3000`, `token=Bearer`, `%25` literal-percent encoding, `\/` double-escaped PHP slash, 512 concurrent registrations, 64 KiB indicator floods, and `init_logging()` junction/file refusal).
5. **Direct parent source verification** of key defects (`logging.rs:143`, `redaction.rs:91-115`, `155-200`, `450-485`).

*(Full workspace tests were NOT re-run in M0.3.6 per §7; M0.3.5's combined 246/0/1 result, `fmt`, `clippy`, and release builds remain inspected report evidence, not re-executed here.)*

---

## 3. Previous Review Findings & 4. Independent Analysis of All Twelve Findings

| # | Finding | M0.3.6 Verdict | Independent Evidence & Remaining Basis |
| :---: | :--- | :---: | :--- |
| 1 | **`S3-H10-DOS-AMP`** | **`FAIL`** | Incremental `in_url_authority` removes the `&` rescan (`m034_probe` `dos_amp_64k`: `16.19 ms`), **but** `buf[..i].trim_ascii_end()` at `logging.rs:143` retains/introduces an exact **O(n²)** CPU DoS on contiguous spaces/tabs (**`NEW-1`**, High). |
| 2 | **`S3-H10-CLI-CASE`** | **`PASS WITH TARGETED FOLLOW-UP`** | Long `--` flags match case-insensitively (`--PASSWORD`, `--Password`, `--HOST=...`); short flags remain case-sensitive (`-P` vs `-p`). Live `m034_probe`: 4/4 PASS. Follow-up: duplicate `mysql -p -p SECRET` leaks `SECRET` (`"-p"` missing from `CLI_KNOWN_FLAG_NAMES` — **`NEW-5`**). |
| 3 | **`S3-H10-CLI-COLON`** | **`PASS WITH TARGETED FOLLOW-UP`** | `mysql -p":SECRET"` and `mysql -p':SECRET'` redact cleanly; `{"-p":"PUBLIC_VAL"}` and `{'-p':'PUBLIC_VAL'}` stay intact (`m034_probe`: PASS). Minor fail-closed over-redaction on `\"-p\":\"VAL\"` and `{"-p" : "VAL"}` (**`NEW-9`**). |
| 4 | **`S3-H10-CLI-DELIM`** | **`FAIL`** | Single-line `mysql --password=ab;cdSECRET` and `ab,cdSECRET` pass (`m034_probe`: PASS), **but**: (a) `find_safe_oversized_split()` (`logging.rs:141-170`) lacks `in_cli_unquoted_value` state and splits at `;`/`,`/`&` inside unquoted CLI passwords on >64 KiB lines (**`NEW-3`**, High/Medium); (b) `consume_cli_arg_value()` stops at `]`/`}`/`'`/`"`, **live-reproduced leaks** on `ab]cdSECRET`, `ab'cdSECRET`, `ab"cdSECRET` (**`NEW-5`**); (c) **live-reproduced** `[REDACTED]SECRET` concatenation spoofing (**`M036-LIVE-1`**). |
| 5 | **`S3-H10-OBJ`** | **`PASS`** | `redact_object_values_forced()` (`redaction.rs:854-965`) handles direct nested objects, arrays of objects, `auth_mode`, quoted keys with `:`/`=`, `null`/numeric leaves, escaped inner quotes, unclosed `{`/`[`, `}` inside quoted strings, and depth cap `32` (`m034_probe`: 12/12 PASS). |
| 6 | **`S3-H10-WS-UNI`** | **`PASS WITH TARGETED FOLLOW-UP`** | `\u0009/0a/0b/0c/0d/20/a0`, `\f`, `\v`, `\\u0020`, UTF-8 NBSP, double-encoded, and `DB_PASSWORD=\\root` all pass (`m034_probe`: 13/15 PASS). Follow-up: non-`0x00XX` Unicode whitespace (`\u2028`, `\u2029`, `\u3000`, `\uFEFF`, `\u{00A0}`) **live-reproduced** (`\u2028`, `\u3000`) and `password:\n\u0020"SECRET"` leak (**`NEW-4`**). |
| 7 | **`S3-H10-SPLIT-EQ`** | **`PASS WITH TARGETED FOLLOW-UP`** | `auth_tok` (`logging.rs:154-166`) splits on `:` and `=` and blocks `bearer`/`basic`/`digest`/`token` case-insensitively (`m034_probe`: 8/9 PASS). **Note:** `token=Bearer SECRET` leaks `SECRET` because `token` is not in `is_auth_key()` (**`M036-LIVE-2`**), and shares `logging.rs:143` O(n²) tracked under `S3-H10-DOS-AMP`. |
| 8 | **`S3-H10-ENC-BLACKOUT`** | **`PASS`** | 1 slot per unique logical secret (512 / 256 KiB), dedup before overflow, fail-closed on overflow & lock poisoning (`m034_probe` concurrent 4×128 = 512 exact, dup ok, #513 fails closed: 3/3 PASS). *Operational note:* `secret_max_encoded_len()`'s `6×` factor means a ~5,462-byte symbol-heavy secret triggers oversized-line (>64 KiB) discard while lines ≤64 KiB remain unaffected. |
| 9 | **`S3-H10-ORDER`** | **`FAIL`** | Structural-before-registered fixes `"password"`/`"token"`/`"bearer"` breaking keys (`m034_probe`: 3/3 PASS), **but regresses** registered secrets containing unquoted stop chars (`' '`, `;`, `,`, `&`, `)`, `]`, `}`) in KV/Bearer/URL contexts (**`NEW-2`**, High — **live-reproduced**: `"foo barbaz"` in `password=foo barbaz ok` → `password=[REDACTED] barbaz ok`). |
| 10 | **`S3-H10-ENC-MIX`** | **`PASS WITH TARGETED FOLLOW-UP`** | Mixed-case `%3ab%2Fc%20d`, form `+`, PHP `\/`, `\u00XX`, `\\u003A`, UTF-8 `%C3%A9%3a%e2%82%ac`, and UTF-8 slicing safety all pass (`m034_probe`: 7/9 PASS). **Live-reproduced defects:** (a) literal `%` in registered secret fails to match `%25` (**`M036-LIVE-3`**, `redaction.rs:101-110`); (b) double-escaped PHP `\\/` (`run == 2`) missed; (c) mixed JSON escape + `%XX`/`\u00XX` missed (**`NEW-7`**); (d) redundant `out.contains` scans + naive O(n·m) matching (**`NEW-6`**). |
| 11 | **`S3-H10-SPLIT-AMPLIFY`** | **`PASS`** | Single `RwLock` read in `streaming_state()` and single read in `pick_last_safe_split()` (`redaction.rs:324-403`), early fail-closed exit, and mathematically sound merged-interval binary search. Shares O(n·m) caveat in `collect_secret_blocked_spans()` (**`NEW-6`**). |
| 12 | **`S3-H10-INIT-REPARSE`** | **`PASS WITH TARGETED FOLLOW-UP`** | Full ancestor `symlink_metadata()` walk, dangling symlink refusal, non-dir rejection, post-`create_dir_all` re-walk, `read_file_tail()` `file.take(MAX_TAIL_BYTES)` (`m034_probe`: junction/file/1 MB tail 3/3 PASS), and Windows `FILE_FLAG_OPEN_REPARSE_POINT` + `GetFileInformationByHandle`. Follow-ups: Windows drive-relative `C:logs` (**`NEW-8`**), inherent `rolling::daily` TOCTOU, leaf-only check in `find_latest_log_file()`. |

---

## 5. Original Vulnerability Reproduction & 6. New Adversarial Findings

### High Severity

1. **`NEW-1` (High — CPU DoS) — Quadratic `trim_ascii_end()` in `find_safe_oversized_split()`**
   - **Location:** [logging.rs:143](./crates/localdev-core/src/logging.rs#L143)
   - **Root cause:** Calls `buf[..i].trim_ascii_end()` on every delimiter in `search_start..search_end`, walking backward across all contiguous trailing spaces/tabs.
   - **Minimal repros:** `"a" + " ".repeat(64_000)`, `"password=" + " ".repeat(64_000)`, `"a" + " \t".repeat(32_000)` (~1.67B byte checks per 64 KiB line). *(Static proof verified directly against live source.)*
   - **Recommended fix:** Track `last_non_ws` / `prev_tok` bounds incrementally in O(1) per byte.

2. **`NEW-2` (High — Regression Secret Leak) — `S3-H10-ORDER` leaks suffixes of registered secrets containing stop chars**
   - **Location:** [redaction.rs:433-479](./crates/localdev-core/src/redaction.rs#L433-L479) (and `redact_url_userinfo`)
   - **Root cause:** Running structural Passes 1–4 before Pass 5 truncates unquoted values at stop chars (`' '`, `;`, `,`, `&`, `)`, `]`, `}`), destroying the full match for Pass 5 and leaving the secret suffix unredacted.
   - **Live repro (`m034_probe`):** Registered `"foo barbaz"` + `"password=foo barbaz ok"` → `"password=[REDACTED] barbaz ok"` (leaks `barbaz`). Also affects `"password=abc;def"`, `"Authorization: Bearer foo;bar"`, `"https://u:sec;ret@host"`.
   - **Recommended fix:** Compute registered-secret spans against original `input` (excluding short common keywords or merging spans with structural redaction spans) so no suffix survives truncation.

3. **`NEW-3` (High/Medium — Streaming Split Leak) — `find_safe_oversized_split()` splits inside unquoted CLI passwords**
   - **Location:** [logging.rs:141-170](./crates/localdev-core/src/logging.rs#L141-L170)
   - **Root cause:** No `in_cli_unquoted_value` state; checks only whether `prev_tok` equals `-p` or a `CLI_SENSITIVE_LONG_FLAGS` entry. On >64 KiB lines, `;`/`,`/`&` inside unquoted CLI passwords split and leak the suffix.
   - **Minimal repro:** >64 KiB line with `mysql --password=ab;cdSECRET` straddling `search_start..search_end`.
   - **Recommended fix:** Track `in_cli_unquoted_value` until whitespace/quote container boundary.

### Medium Severity

4. **`M036-LIVE-1` (Medium — Marker Spoofing & Bracket Leak) — Concatenated `[REDACTED]SECRET`**
   - **Live repro (`m034_probe`):**
     - `password=[REDACTED]SECRET` → `password=[[REDACTED]]SECRET`
     - `mysql --password=[REDACTED]SECRET` → `mysql --password=[REDACTED]]SECRET`
     - `Authorization: Bearer [REDACTED]SECRET` → `Authorization: Bearer [REDACTED]]SECRET`
   - **Recommended fix:** Require full marker boundary (not just prefix) before preserving `[REDACTED]`, or stop trusting literal `[REDACTED]` from untrusted input (preserve only via span-tracking inside a single pass!).

5. **`M036-LIVE-2` (Medium — Secret Leak) — `token=Bearer SECRET` leaks `SECRET`**
   - **Live repro (`m034_probe`):** `token=Bearer SYNTHETIC_TEST_SECRET_123` → `token=[REDACTED] SYNTHETIC_TEST_SECRET_123` (`token` is not in `is_auth_key()`, so KV pass redacts `Bearer` and hides the scheme from Pass 4).
   - **Recommended fix:** Check `auth_mode` whenever an unquoted value begins with `Bearer`/`Basic`/`Digest`/`Token` + whitespace (or add `token` handling carefully when followed by a scheme).

6. **`M036-LIVE-3` (Medium — Encoding Bug) — Literal `%` in registered secret never matches `%25`**
   - **Location:** [redaction.rs:101-110](./crates/localdev-core/src/redaction.rs#L101-L110) (`match_encoded_secret_byte`)
   - **Root cause:** `if hay[pos] == sb { return Some(1); }` runs **before** `if allow_percent && hay[pos] == b'%' ...`, so when `sb == b'%'` and `hay` has `%25`, it consumes only `%` and fails on `'2'`.
   - **Live repro (`m034_probe`):** Registered `r"p%q+r\s"` + `"x=p%25q%2Br%5Cs"` → unchanged plaintext!
   - **Recommended fix:** Check `%XX` (when `allow_percent`) *before* literal `hay[pos] == sb` (and similarly handle double-escaped `\\/` if needed).

7. **`NEW-4` (Medium — Unicode Whitespace) — `\u2028`/`\u2029`/`\u3000`/`\uFEFF`/`\u{00A0}` & `\n`+`\u0020`**
   - **Live repro (`m034_probe`):** `{"password":\u2028"SECRET"}` and `{"password":\u3000"SECRET"}` leak `SECRET`. Also `password:\n\u0020"SECRET"` leaks (static).

8. **`NEW-5` (Medium — CLI Edge Cases) — Duplicate `-p -p SECRET` & unquoted `]`/`}`/`'`/`"`**
   - **Live repro (`m034_probe`):** `mysql --password=ab]cdSECRET` → `[REDACTED]]cdSECRET`; `ab'cdSECRET` → `[REDACTED]'cdSECRET`; `ab"cdSECRET` → `[REDACTED]"cdSECRET`. Static: `mysql -p -p SECRET` leaks `SECRET` (`"-p"` absent from `CLI_KNOWN_FLAG_NAMES`).

### Low / Informational

- **`NEW-6` (Low–Medium — Perf Amplification):** Redundant `out.contains` rescans inside per-secret loop (`redaction.rs:458, 474, 476`); naive O(n·m) loops in `replace_encoded_secret()` / `collect_secret_blocked_spans()` (`m034_probe`: `dos_pct_64k_500sec` `439.13 ms`, `dos_bs_u_64k_500sec` `268.68 ms`).
- **`NEW-7` (Low — Mixed Encoding):** JSON-escaped `\\`/`\"`/`\n`/`\r`/`\t` mixed with `%XX`/`\u00XX`, plus double-escaped PHP `\\/` (**live-reproduced**: `x=a:b\\/c d` unchanged).
- **`NEW-8` (Low — Drive-Relative Path):** Windows `C:logs` bypasses ancestor walk in `ensure_logs_dir_safe()` (`logging.rs:430-439`). Not reachable from current `StoragePaths`-derived absolute-path callers.
- **`NEW-9` (Low/Info):** `\"-p\":\"VAL\"` / `{"-p" : "VAL"}` over-redacted (fail-closed); `escaped_quote_from_run` `{1,3,7}` vs `logging.rs` `{1,3,7,15}`; registering `"REDACT"` is cosmetic; inherent `rolling::daily` path-based TOCTOU; `find_latest_log_file()` leaf-only dir check.

### Assessment of the 3 M0.3.5 Edge Cases

Workspace grep across `localdev-process`, `localdev-composer`, `localdev-mysql`, `localdev-apache`, `localdev-laravel`, and `src-tauri` confirms **zero production callers** emit `-p` or `--password` CLI arguments (`localdev-mysql` uses `--defaults-extra-file=<owner-only-cnf>` and stdin). Therefore `cli_p_then_unknown`, `cli_p_then_x`, and `cli_pw_no_sep_dq` remain **non-reachable documented syntax tradeoffs / malformed input** rather than active application vulnerabilities.

---

## 7. Cross-Pipeline Analysis & 8. Performance Assessment

- **Span interaction root cause:** Several issues (`NEW-2`, `M036-LIVE-1`, `M036-LIVE-2`) stem from sequential string-rewriting passes communicating only through literal `"[REDACTED]"` text rather than merged byte spans over the original input. Moving to span-based redaction (or keeping targeted fixes for `NEW-2`/`M036-LIVE-1`/`M036-LIVE-2`) eliminates cross-pass corruption cleanly.
- **Performance:** Incremental `in_url_authority` (`dos_amp_64k`: `16.19 ms`) and single-lock `pick_last_safe_split()` are major improvements, **but** `logging.rs:143` `trim_ascii_end()` leaves an exact O(n²) space-flood DoS (`NEW-1`), and indicator floods with 500 secrets take `269–439 ms` per 64 KiB line (`NEW-6`).

---

## 9. Windows-Specific Limitations (Still Unverified)

1. `tracing_appender::non_blocking` shutdown/exit flush ordering (`HIGH-10`) — requires Windows VM verification.
2. Dangling file symlink refusal in `init_logging()` and `backup_to()` (`ERROR_PRIVILEGE_NOT_HELD (1314)` without Admin/Developer Mode).
3. Inherent path-based TOCTOU window between `ensure_logs_dir_safe()` and `tracing_appender::rolling::daily()`.
4. `HIGH-8` VM items unchanged (dangling symlink at `dest`, physical near-full VHDX disk-full test).

---

## 10. Verification Evidence Summary

| Category | Status | Details |
| :--- | :---: | :--- |
| **Code reviewed (static)** | **Done** | Full `redaction.rs`, `logging.rs`, downstream callers across 6 crates |
| **Focused `HIGH-10` tests (independently executed at `4481a35`)** | **PASS** | `cargo test -p localdev-core -- redaction::tests logging::tests` — **42 passed, 0 failed, 0 ignored** (`0.23s`) |
| **Expanded `m034_probe` (independently executed at `4481a35`)** | **EXECUTED** | Confirmed `S3-H10-OBJ` (12/12), `CLI-CASE` (4/4), `ENC-BLACKOUT` (512 exact/dup/#513), `INIT-REPARSE` (3/3), `dos_amp_64k` (`16.19 ms`); **reproduced 12 failures** (`NEW-2`, `NEW-4`, `NEW-5`, `M036-LIVE-1`, `M036-LIVE-2`, `M036-LIVE-3`, `enc_php_slash_dbl`) |
| **M0.3.5 report evidence (inspected, NOT re-run here)** | Inspected | `fmt` 0, `clippy` 0, combined workspace `246/0/1` (`OQ-4.4` ignored), helper & studio release builds 0 |
| **Real Windows `hosts` integrity** | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched) |
| **Windows VM verified** | **NO** | Exit-flush ordering & dangling symlink pending |
| **Public-release gates satisfied** | **NO** | `M2-SEC-3` (`OQ-4.4` + OTS UAC) and `HIGH-10` remain open |

---

## 11. Remaining Risks & 12. Recommended Corrections

**Minimum surgical corrections before closing `HIGH-10`:**
1. **`NEW-1` (High):** Replace `buf[..i].trim_ascii_end()` at `logging.rs:143` with incremental `last_non_ws` / `prev_tok` bounds tracking.
2. **`NEW-2` (High):** Prevent structural truncation from leaking suffixes of registered secrets containing stop characters (match registered secrets on original input or pre-redact non-keyword multi-char secrets).
3. **`NEW-3` (High/Med):** Track `in_cli_unquoted_value` in `find_safe_oversized_split()` so `;`/`,`/`&` inside unquoted CLI passwords cannot split on >64 KiB lines.
4. **`M036-LIVE-3` (Medium):** In `match_encoded_secret_byte()` (`redaction.rs:101-110`), match `%XX` (when `allow_percent`) **before** literal `hay[pos] == sb`.
5. **`M036-LIVE-1` & `M036-LIVE-2` (Medium):** Prevent `[REDACTED]SECRET` concatenation spoofing (exact token-boundary preservation, or single-pass span merging) and handle `token=Bearer SECRET`.
6. **`NEW-4` & `NEW-5` (Medium):** Add `\u2028`/`\u2029`/`\u3000`/`\uFEFF` + `\n`+`\u0020` in `skip_post_separator_ws()`; add `"-p"` to `CLI_KNOWN_FLAG_NAMES`; review `consume_cli_arg_value()` delimiter tradeoffs.
7. **Low follow-ups (`NEW-6`–`NEW-9`):** Hoist `has_backslash_in` / `has_pct_or_plus_in` outside loop; handle double-escaped `\\/` & `C:logs` drive-relative paths if low-risk.

---

## 13. Final Security Verdict

**Overall Verdict: `FAIL`**

- **`HIGH-10`:** **`FAIL`** — 3 High defects (`NEW-1` O(n²) `trim_ascii_end()` DoS, `NEW-2` `S3-H10-ORDER` suffix-leak regression, `NEW-3` >64 KiB CLI split leak) + 5 Medium defects (`M036-LIVE-1`, `M036-LIVE-2`, `M036-LIVE-3`, `NEW-4`, `NEW-5`) remain unresolved.
- **`HIGH-8`:** Unchanged (`PASS WITH TARGETED FOLLOW-UPS` from M0.3.4).
- **Phase 7 status:** **Not complete.** Do **not** close Batch 1 or start Batch 2 until these targeted `HIGH-10` defects are resolved and verified.

**STOP:** Read-only M0.3.6 independent reassessment complete. Zero application code, tests, or config modified. Waiting for explicit user authorization.
