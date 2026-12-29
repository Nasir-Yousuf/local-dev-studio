# LocalDev Studio — Phase 6 M2.1 Verification Report
## Targeted Named Pipe Security Hardening

**Date:** 2026-12-29  
**Branch:** `main`  
**Starting HEAD:** `1a80026` ([PHASE-6-M2-INDEPENDENT-SECURITY-REVIEW.md](file:///d:/local-dev/PHASE-6-M2-INDEPENDENT-SECURITY-REVIEW.md))  
**Code Commits:**
- `2743113` — `fix(p6-m2.1): reject reparse-point server exe before canonicalize`
- `bc38349` — `fix(p6-m2.1): fail closed on null helper handle and validate response invariants`

**Scope:** **Phase 6 M2.1 only** (`M2-SEC-1`, `M2-SEC-2`, `M2-SEC-4`). Phase 7, signing, installer, and live same-user / OTS UAC tests were **not** executed or started.

---

## 1. Findings Addressed & Exact Changes

| Finding ID | Severity | Status | Exact Source Changes |
| :--- | :---: | :---: | :--- |
| **`M2-SEC-1`** | Medium | **Fixed** (`bc38349`) | Added `validate_launched_helper_handle(handle_is_null: bool, launched_pid: u32) -> Result<u32, DomainError>` in [elevation.rs](file:///d:/local-dev/crates/localdev-domains/src/elevation.rs). `invoke_elevated_helper` now fails closed with `DomainError::PermissionDenied` if `sei.hProcess` is null or `GetProcessId(h_proc) == 0`, closing `h_proc` (when non-null) and dropping `server` **before** any pipe I/O. Zero cross-account `OpenProcess` requirement added (OTS compatibility preserved). |
| **`M2-SEC-2`** | Medium | **Fixed** (`2743113`) | Added `validate_expected_server_executable(candidate: &Path) -> Result<PathBuf, DomainError>` in [pipe.rs](file:///d:/local-dev/crates/localdev-domains/src/pipe.rs). Rejects reparse-point parent directories, missing/non-file executables, and reparse-point executable candidates **before** any `canonicalize()` call. Invoked in both `expected_studio_executable()` and `verify_pipe_server_identity()`. |
| **`M2-SEC-4`** | Low | **Fixed** (`bc38349`) | Added `validate_helper_response_consistency(req, expected_entry_count, resp)` in [elevation.rs](file:///d:/local-dev/crates/localdev-domains/src/elevation.rs). When `resp.ok == true`, enforces `exit_code` in `{EXIT_OK, EXIT_DNS_FLUSH_WARN}`, matching `dns_flushed` semantics, `previous_hosts_sha256 == req.expected_hosts_sha256`, valid 64-hex `new_hosts_sha256`, and exact normalized `entry_count`. When `resp.ok == false`, rejects success exit codes. |
| **`M2-SEC-3`** | Medium | **Release gate (unverified live)** | Live same-user UAC (`OQ-4.4`) and cross-user Over-the-Shoulder (OTS) UAC remain unexecuted and explicitly gated before Phase 7 distribution. |
| **`M2-SEC-5`** | Low | **Deferred (documented)** | Pre-existing `HIGH-4` (`fs::write` sibling backup) and `HIGH-5` (transitive `localdev-core`/`rusqlite` in `localdev-helper.exe`) intentionally excluded from M2.1 scope. |
| **`M2-SEC-6`** | Low | **Deferred (documented)** | Non-admin token denial, dynamic `PIPE_REJECT_REMOTE_CLIENTS` query, end-to-end `mysql_spawned` persistence error, and strict mutex-park ordering tests remain documented test-depth items. |

---

## 2. Tests Added (`crates/localdev-domains/tests/pipe_security.rs`)

1. **`validate_launched_helper_handle_fails_closed_on_null_or_zero_pid`** — verifies `(true, 1234)`, `(true, 0)`, and `(false, 0)` all return `Err(DomainError::PermissionDenied(_))`, while `(false, 4242)` returns `Ok(4242)`.
2. **`validate_expected_server_executable_blocks_missing_dir_and_reparse_parent`** — verifies regular file accepted, missing file rejected, directory rejected, and an executable accessed through a real Windows NTFS junction (`mklink /J`) rejected with `PermissionDenied` before `canonicalize()`.
3. **`validate_helper_response_consistency_checks_all_invariants`** — verifies valid `EXIT_OK`, valid `EXIT_DNS_FLUSH_WARN`, previous SHA-256 mismatch, missing `new_hosts_sha256`, invalid `exit_code` with `ok=true`, mismatched `dns_flushed` flags, wrong `entry_count`, `ok=false` with `EXIT_OK`, and valid `ok=false` with `EXIT_IO_ERROR`.

---

## 3. Full Verification Results (`task-1311`)

| Check | Result | Notes |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | 0 diffs |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | 0 warnings (9.24s) |
| `cargo test --workspace` | **PASS** | **188 passed, 0 failed, 1 ignored** (`OQ-4.4`) |
| `cargo build --release -p localdev-helper` | **PASS** | `2,101,760` bytes (8.55s) |
| `cargo build --release -p localdev-studio` | **PASS** | `24,540,672` bytes (2m 12s) |
| `npm run typecheck` | **PASS** | `tsc --noEmit` exit 0 |
| `npm test -- --run` | **PASS** | **18 passed (2 files)** (`Projects.test.tsx`: 6, `App.test.tsx`: 12) |
| `npm run build` | **PASS** | `dist/index.html` 0.49 kB, `index-DQOrRXxQ.css` 29.13 kB, `index-EHEsPEUy.js` 424.43 kB |
| Real Windows `hosts` integrity | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (unchanged) |

---

## 4. Security Preservation & Release Gates

- Approved Option B Named Pipe architecture, protected `D:P` DACL, `SECURITY_IDENTIFICATION`, `PIPE_REJECT_REMOTE_CLIENTS`, `FILE_FLAG_FIRST_PIPE_INSTANCE`, bounded framing, strict `deny_unknown_fields`, replay/expiry checks, `GetSystemDirectoryW`, and MySQL no-force-kill guarantees remain completely intact.
- **Explicit mandatory release gates (NOT executed):**
  1. Live **same-user UAC** `hosts` smoke test (`OQ-4.4`).
  2. Live **cross-user Over-the-Shoulder (OTS) UAC** test using a distinct Administrator account.
- **Not started:** Phase 7 packaging, Authenticode signing (M6), and updater.
