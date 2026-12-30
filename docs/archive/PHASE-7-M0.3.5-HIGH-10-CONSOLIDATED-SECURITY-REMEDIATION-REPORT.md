# LocalDev Studio — Phase 7 M0.3.5: Consolidated `HIGH-10` Security Remediation Report
## Stage 3b: Secret Redaction, Streaming Logging & Registry Hardening

**Date:** 2026-12-29  
**Branch:** `main`  
**Starting HEAD:** `5a91a5c8c9446c67a2ab9e936e0261dead710d79` (`5a91a5c` — M0.3.4 Stage 3 independent review)  
**Implementation HEAD:** `d46a55f`  
**Status:** Implemented & self-reviewed — **NOT yet independently reviewed (Stage 3b independent reassessment pending)**

---

## 1. Executive Summary

Phase 7 M0.3.5 remediates all **12 `HIGH-10` findings** (7 High + 5 Medium) confirmed by the Stage 3 independent security review ([PHASE-7-M0.3.4-BATCH-1-STAGE-3-INDEPENDENT-SECURITY-REVIEW.md](./PHASE-7-M0.3.4-BATCH-1-STAGE-3-INDEPENDENT-SECURITY-REVIEW.md)):

- **High severity (7):** `S3-H10-DOS-AMP`, `S3-H10-CLI-CASE`, `S3-H10-CLI-COLON`, `S3-H10-CLI-DELIM`, `S3-H10-OBJ`, `S3-H10-WS-UNI`, `S3-H10-SPLIT-EQ`.
- **Medium severity (5):** `S3-H10-ENC-BLACKOUT`, `S3-H10-ORDER`, `S3-H10-ENC-MIX`, `S3-H10-SPLIT-AMPLIFY`, `S3-H10-INIT-REPARSE`.

Also completed during this milestone:
- `read_file_tail()` bounded with `file.take(MAX_TAIL_BYTES)`.
- `JsonEscaped(esc_run)` closing check aligned with `redaction.rs` (`run >= esc_run`).
- Exact `[REDACTED]` marker preservation across CLI, KV, nested object, and `auth_mode` passes so repeated redaction stays idempotent (zero `[REDACTED]]` / `[[REDACTED]]` corruption).
- Zero new external dependencies added; zero changes to `HIGH-8` (`db.rs`), IPC contracts, or frontend code; zero modifications to prior independent-review documents.

---

## 2. Repository State & Commits

| Commit | Summary | Files Touched |
| :--- | :--- | :--- |
| `d46a55f` | `fix(logging): remediate Stage 3 HIGH-10 redaction, registry, split, and init findings` | `crates/localdev-core/src/redaction.rs`, `crates/localdev-core/src/logging.rs` (+1,017 / -174) |

*(Bundled into one implementation commit so `logging.rs` and `redaction.rs`'s new `pub(crate)` interface `streaming_state()` / `pick_last_safe_split()` compile cleanly with zero warnings at every commit.)*

---

## 3. Finding-by-Finding Remediation Details

### Part A: High-Severity Findings (7)

| Finding | File & Line Reference | Root Cause | Implemented Fix | Regression Test(s) |
| :--- | :--- | :--- | :--- | :--- |
| **`S3-H10-DOS-AMP`** | `logging.rs:67` (`find_safe_oversized_split`) | Per-`&` backward `rposition` + forward `windows(3)` rescan in `is_inside_url_authority()` caused `O(n²)` CPU DoS. | Removed `is_inside_url_authority()` and replaced it with incremental `O(1)`-per-byte `in_url_authority: bool` state in `find_safe_oversized_split()`. | `s3_h10_dos_amp_linear_and_split_eq_authorization` (`16k a + 45k &`, `100k &` URL) |
| **`S3-H10-CLI-CASE`** | `redaction.rs:1570` (`is_known_cli_flag_name`) | Case-sensitive `.contains(&base)` caused `mysql -p --PASSWORD SECRET` to treat `--PASSWORD` as `-p`'s value. | Case-insensitive comparison for long `--` flags across both `CLI_KNOWN_FLAG_NAMES` and `CLI_SENSITIVE_LONG_FLAGS` (short single-dash flags remain case-sensitive so `-P` port vs `-p` password stay exact). | `s3_h10_cli_case_colon_and_delim_no_leak_or_stray_bracket` |
| **`S3-H10-CLI-COLON`** | `redaction.rs` (`redact_cli_sensitive_flags`) | `is_json_key` did not require a matching opening quote before `-p`, so `mysql -p":SECRET"` and `mysql -p':SECRET'` bypassed redaction. | Required `i > 0 && bytes[i - 1] == bytes[after]` in `is_json_key` while preserving valid JSON keys (`{"-p":"PUBLIC_VAL"}`, `{'-p':'PUBLIC_VAL'}`). | `s3_h10_cli_case_colon_and_delim_no_leak_or_stray_bracket` |
| **`S3-H10-CLI-DELIM`** | `redaction.rs` (`SecretRedactor::redact`, `process_candidate_key`, `consume_cli_arg_value`, `redact_bearer_and_basic_tokens`) | KV pass ran before CLI pass and split `--password=ab;cdSECRET` at `;`/`,`; then CLI pass stopped at `]`, leaking suffix and emitting `[REDACTED]]`. | Reordered passes to `URL -> CLI -> KV/JSON -> Bearer/Basic -> Registered` AND added exact `[REDACTED]` marker preservation before Value case 1 (`[`), in `redact_object_values_forced()`, in `auth_mode`, and in `consume_cli_arg_value()`. | `s3_h10_cli_case_colon_and_delim_no_leak_or_stray_bracket`, `s3_h10_dos_amp_linear_and_split_eq_authorization` (real `RedactingWriter`) |
| **`S3-H10-OBJ`** | `redaction.rs:854` (`redact_object_values_forced`, `process_candidate_key` Value case 4) | Direct nested object under sensitive key (`{"password":{"b":"SECRET"}}`) used non-forced recursion and leaked `SECRET`. | Routed Value case 4 to `redact_object_values_forced()` (matching `redact_array_value()`) and added quoted-key skipping in `redact_object_values_forced()` so keys like `{"a:b":"SECRET"}` stay clean. | `s3_h10_obj_force_redacts_direct_nested_object_and_preserves_siblings` |
| **`S3-H10-WS-UNI`** | `redaction.rs:1122, 1154` (`match_escaped_ws`, `skip_post_separator_ws`) | Skipped `\t`/`\r`/`\n` only; `\u0020`/`\u0009`/`\u000a`/`\u000d`/`\f`/`\v`/`\u00a0` leaked quoted secrets. | Added `match_escaped_ws()` handling single-/multi-backslash `\t`/`\r`/`\n`/`\f`/`\v` and case-insensitive `\u0009`/`\u000a`/`\u000b`/`\u000c`/`\u000d`/`\u0020`/`\u00a0` plus UTF-8 NBSP (`0xC2 0xA0`). For unquoted keys, escaped ws is skipped only when followed by whitespace or a quote/escaped-quote (so `DB_PASSWORD=\\root` never leaks `\\r`). | `s3_h10_ws_uni_redacts_unicode_and_control_escaped_whitespace` |
| **`S3-H10-SPLIT-EQ`** | `logging.rs:67` (`find_safe_oversized_split`) | `auth_tok` split on `:` only, not `=`, so `Authorization=Bearer SECRET` allowed splitting after `Bearer`. | Split `auth_tok` on both `b':'` and `b'='` (`Authorization=Bearer`, `authorization=bearer`, `AUTHORIZATION=Basic`, `token=Bearer`). | `s3_h10_dos_amp_linear_and_split_eq_authorization` (unit + real `RedactingWriter`) |

### Part B: Medium-Severity Findings (5)

| Finding | File & Line Reference | Root Cause | Implemented Fix | Regression Test(s) |
| :--- | :--- | :--- | :--- | :--- |
| **`S3-H10-ENC-BLACKOUT`** | `redaction.rs:11, 41` (`SecretRegistry`, `MAX_REGISTERED_SECRETS = 512`) | Storing up to 7 encoded variants per secret caused ~74–103 complex secrets to overflow and permanently brick all logging. | Stored **1 slot per unique logical secret** (512 full unique logical secrets / 256 KiB raw bytes). Encoded variants are matched dynamically without inflating registry slot counts; duplicate registrations at exact capacity do not overflow. Overflow still fails closed (`REGISTRY_LIMIT_REDACTED_MARKER`) rather than dropping secrets. | `s3_h10_enc_blackout_order_and_mixed_encodings` (512 symbol-bearing secrets + dup + #513 overflow); `m034_probe` (`overflow_at=None` for 200 complex secrets) |
| **`S3-H10-ORDER`** | `redaction.rs` (`SecretRedactor::redact`) | Registered-secret replacement ran before structural passes, allowing short common passwords (`"password"`, `"token"`, `"bearer"`) to break structural redaction of unrelated secrets. | Reordered to run all 4 structural passes FIRST (`URL -> CLI -> KV/JSON -> Bearer/Basic`), then Pass 5 (registered secrets), after an upfront lock-health/overflow fail-closed check. | `s3_h10_enc_blackout_order_and_mixed_encodings` |
| **`S3-H10-ENC-MIX`** | `redaction.rs:35, 56, 91, 155` (`match_encoded_secret_byte`, `replace_encoded_secret`, `json_escape_secret`) | Stored all-upper or all-lower percent/form encoding only, missing mixed-case `%3ab%2Fc%20d`, PHP `\/`, and `\u00XX`. | Added byte-level dynamic matching accepting literal, case-insensitive `%XX`, `+` space, PHP `\/`, and single-/multi-backslash case-insensitive `\u00XX` (no extra registry slots; skips cleanly when indicator bytes absent). | `s3_h10_enc_blackout_order_and_mixed_encodings`, `m034_probe` `enc_pct_mixed` PASS |
| **`S3-H10-SPLIT-AMPLIFY`** | `redaction.rs:204` (`collect_secret_blocked_spans`, `streaming_state`, `pick_last_safe_split`), `logging.rs` (`drain_oversized_if_needed`) | `find()` acquired `RwLock` and scanned up to 256 KiB of secrets per candidate split (up to ~45k times when blocked or overflowed). | Added `streaming_state()` (1 lock read) to short-circuit poisoned/overflowed state immediately in `drain_oversized_if_needed()`, and `pick_last_safe_split()` (1 lock read) computing merged blocked intervals once over the candidate window with `O(log K)` binary search per candidate. | `s3_h10_split_amplify_overflow_and_large_registry` (overflow + 500 secrets on 64 KiB line) |
| **`S3-H10-INIT-REPARSE`** | `logging.rs:385, 423, 462` (`ensure_no_reparse_in_logs_hierarchy`, `ensure_logs_dir_safe`, `init_logging`) | `init_logging()` called `create_dir_all(logs_dir)` and `rolling::daily()` without reparse-point checks. | Validated `logs_dir` and all existing ancestors (resolving relative paths against CWD solely for hierarchy walk) using single `symlink_metadata()` per segment, propagating non-`NotFound` errors, rejecting reparse points (`PathBoundary`) and non-dirs (`Validation`), and re-walking after `create_dir_all()`. | `s3_h10_init_reparse_refuses_junction_file_and_invalid_paths` |

---

## 4. Algorithmic Complexity & Resource Policy

| Stage | Expected Time Complexity | Memory Bound |
| :--- | :--- | :--- |
| `SecretRegistry` | **512** unique logical secrets / **256 KiB** raw bytes (1 slot each; duplicates free; fails closed on overflow) | `≤ 256 KiB` (+ small Vec metadata) |
| `find_safe_oversized_split()` | **`O(n)`** scanning (incremental URL authority + `count_backslash_run()`) + 1 lock read + **`O(K log K)`** merged-interval binary search | `pending ≤ 64 KiB` strictly |
| `redact_url_userinfo()` / `redact_cli_sensitive_flags()` / `redact_bearer_and_basic_tokens()` | **`O(n)`** (all backslash runs advance in 1 step) | `O(n)` output buffer |
| `redact_key_value_and_json_depth()` / `redact_object_values_forced()` / `redact_array_value()` | **`O(n)`** bounded by `MAX_JSON_NESTING_DEPTH = 32` | Depth ≤ 32 |
| `read_file_tail()` | **`O(MAX_TAIL_BYTES)`** | `≤ 512 KiB` (`file.take(MAX_TAIL_BYTES)`) |

**Supported dynamic encoding model (`S3-H10-ENC-MIX`):** raw literal, single/double JSON escapes (`\\`, `\"`, `\n`, `\r`, `\t`), PHP escaped slash (`\/`), case-insensitive percent encoding (`%XX`, including mixed-case), form encoding (`+` for ASCII space), and single/multi-backslash case-insensitive `\u00XX` JSON Unicode escapes. Unrestricted arbitrary recursive decoding is intentionally NOT performed.

---

## 5. Verification Results

| Check | Status | Exact Result |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` (`d46a55f`) | **PASS** | Exit `0` |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` (`d46a55f`) | **PASS** | Exit `0` (0 warnings) |
| Focused `HIGH-10` tests (`redaction::tests` + `logging::tests`) | **PASS** | **42 passed, 0 failed, 0 ignored** (`0.20s`) |
| Full workspace tests (`task-607` pre-`mysql_manager` + `task-621` `mysql_manager --test-threads=1` + remaining crates) | **PASS** | **246 passed, 0 failed, 1 ignored** (`+7` vs M0.3.4 baseline `239/0/1`; `OQ-4.4` remained ignored) |
| `cargo build --release -p localdev-helper` (`d46a55f`) | **PASS** | Exit `0` (`16.86s`) |
| `cargo build --release -p localdev-studio` (`d46a55f`) | **PASS** | Exit `0` (`2m 53s`) |
| Isolated `m034_probe` live re-run against `d46a55f` (`release`) | **EXECUTED** | **All previously failing Stage 3 defects now PASS** (`cli_pw_attached_unquoted_semi`, `cli_pw_attached_unquoted_comma`, `ws_u0020`, `enc_pct_mixed`, `overflow_at=None` at 200 complex secrets); `100k`/`500k` backslash scaling linear (`0.52–35.95 ms` under concurrent load) |
| Real Windows `hosts` integrity | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched) |
| Gated `OQ-4.4` & cross-user OTS UAC | **NOT RUN** | Strictly prohibited |

*Composer timeout & test-run investigation (exact evidence):*
- **`real_composer_detection_install_switching_and_execution` (`composer_manager.rs:795`):** Failed once in `task-595` with `Timeout(25000)` inside `run_composer_action(..., &ComposerAction::Diagnose, None, Duration::from_secs(25), ...)`, which executes `composer diagnose` ([execution.rs:247-249](./crates/localdev-composer/src/execution.rs#L247-L249)). `composer diagnose` performs live outbound HTTP/TLS checks (connectivity/Packagist). The immediate retry (`task-607`) passed **`15/15` in `20.77s`**. **Classification:** external network timeout / environment-dependent flakiness — **not** a `HIGH-10` regression. No timeout was raised and no Composer code was changed.
- **`real_mysql_843_full_lifecycle_connection_admin_backup_and_restore`:** Stalled once under concurrent CPU contention while `m034_probe` compiled (`task-570`); passed in `11.01s` isolated and **`9/9` in `10.25s`** with `--test-threads=1` (`task-621`).
- **Workspace pass accounting:** All **246 tests passed (`0` failed, `1` ignored — `OQ-4.4`)** across the split verification (`task-607` pre-`mysql_manager` + `task-621` `mysql_manager --test-threads=1` + remaining crates). They are accurately reported as combined results rather than a single uninterrupted run.
- **No lingering processes:** Verified zero stray `mysqld`, `httpd`, `php-cgi`, or `cargo` processes remain.

### 5.1 Assessment of the 3 `m034_probe` Non-Defect Edge Cases

| Probe Case | Input | Classification | Application Exposure |
| :--- | :--- | :--- | :--- |
| `cli_p_then_unknown` | `mysql -p --unknown-flag SECRET` | Ambiguous syntax tradeoff (indistinguishable from `-p -secret`, required by M0.3.1) | **None** — workspace grep confirms zero crates emit `-p` or `--password` CLI args (`localdev-mysql` uses owner-only option files). |
| `cli_p_then_x` | `mysql -p -x SECRET` | Ambiguous syntax tradeoff (same as above; known flags incl. case-insensitive `--PASSWORD` are allowlisted) | **None** — no application path generates this syntax. |
| `cli_pw_no_sep_dq` | `mysql --password"SECRET"` | Malformed non-standard CLI syntax (no `=` or space separator) | **None** — no application path generates this syntax. |

---

## 6. Self-Review Results

- Checked UTF-8 safety across `replace_encoded_secret`, `match_encoded_secret_byte`, `match_escaped_ws`, and `find_safe_oversized_split` (all slice indices land on ASCII byte boundaries or complete valid UTF-8 sequences).
- Caught and fixed one idempotency gap during self-review: `Authorization: Bearer [REDACTED]` in `process_candidate_key()` Value case 5 (`auth_mode`) would emit `[REDACTED]]` on double-redact — fixed and covered by test assertion in `s3_h10_cli_case_colon_and_delim_no_leak_or_stray_bracket`.
- Verified `overflowed` and poisoned-`RwLock` checks run upfront BEFORE any structural pass and inside `streaming_state()` before oversized splitting.

---

## 7. Remaining Risks & Limitations

1. **Out-of-scope / documented tradeoffs (`m034_probe` 3 non-defect items):** `mysql -p -x SECRET` and `mysql -p --unknown-flag SECRET` remain ambiguous with `-p -secret`; malformed no-separator `mysql --password"SECRET"` is not matched.
2. **Low items intentionally deferred:** Windows drive-relative `C:foo.bak` (`HIGH-8`), unconditional `NotADatabase` guard (`HIGH-8`), `Serialization`→`Io` coercion (`HIGH-8`), `stage_dir` `MAX_PATH` (`HIGH-8`), and `EnvFilter` target name (Phase 6 M5).
3. **Unverified Windows VM items:** Dangling file symlink at `dest` (`HIGH-8`), real near-full VHDX disk-full test (`HIGH-8`), and `tracing_appender::non_blocking` shutdown flush ordering (`HIGH-10`).
4. **Carry-forward Phase 6 gates unchanged:** `M2-SEC-3` (`OQ-4.4` + cross-user OTS UAC — hard v1.0 blocker), `M2.1-R1` (Phase 7 M6), `HIGH-5` (Phase 7 M7), `HIGH4-R3` (dangling-symlink VM item), `H8-I1` (Phase 7 M4).

---

## 8. Security Status & Next Step

### 8.1 Per-Finding Status Breakdown (`HIGH-10` — All 12 Authorized Items)

| Finding | Implemented | Regression-Tested | Adversarially Tested | Self-Reviewed | Independently Reviewed | Windows VM Verified |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `S3-H10-DOS-AMP` | Yes (`d46a55f`) | Yes | Yes (`16k+45k`, `100k &`) | Yes | Pending | N/A |
| `S3-H10-CLI-CASE` | Yes (`d46a55f`) | Yes | Yes | Yes | Pending | N/A |
| `S3-H10-CLI-COLON` | Yes (`d46a55f`) | Yes | Yes | Yes | Pending | N/A |
| `S3-H10-CLI-DELIM` | Yes (`d46a55f`) | Yes | Yes (`m034_probe` + writer) | Yes | Pending | N/A |
| `S3-H10-OBJ` | Yes (`d46a55f`) | Yes | Yes | Yes | Pending | N/A |
| `S3-H10-WS-UNI` | Yes (`d46a55f`) | Yes | Yes (`m034_probe` PASS) | Yes | Pending | N/A |
| `S3-H10-SPLIT-EQ` | Yes (`d46a55f`) | Yes | Yes (real writer) | Yes | Pending | N/A |
| `S3-H10-ENC-BLACKOUT` | Yes (`d46a55f`) | Yes (`512` + dup + `#513`) | Yes (`m034_probe`: `None` @ 200) | Yes | Pending | N/A |
| `S3-H10-ORDER` | Yes (`d46a55f`) | Yes | Yes | Yes | Pending | N/A |
| `S3-H10-ENC-MIX` | Yes (`d46a55f`) | Yes | Yes (`m034_probe` PASS) | Yes | Pending | N/A |
| `S3-H10-SPLIT-AMPLIFY` | Yes (`d46a55f`) | Yes (`500` secrets + overflow) | Yes | Yes | Pending | N/A |
| `S3-H10-INIT-REPARSE` | Yes (`d46a55f`) | Yes (real NTFS junction) | Yes | Yes | Pending | **NO** *(exit-flush check)* |

### 8.2 Overall Milestone Status

| Finding | Implemented | Automated Tests Passed | Self-Reviewed | Independently Reviewed | Windows VM Verified | Public-Release Gate Satisfied |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`HIGH-10`** (all 12 `S3-H10-*` items) | **Yes** (`d46a55f`) | **Yes** (42/42 focused; 246/246 combined workspace) | **Yes** | **Pending independent reassessment** | **NO** *(exit-flush check)* | **NO** |
| **`HIGH-8`** *(unchanged from M0.3.3)* | **Yes** (`f09e7b4`) | **Yes** (246/246 combined workspace) | **Yes** | **Stage 3: `PASS WITH TARGETED FOLLOW-UPS`** | **NO** *(dangling symlink + disk-full)* | **NO** |

**Ready for next milestone:** **Yes** — ready for a focused independent security reassessment of `d46a55f` before closing Batch 1 and starting Batch 2.
