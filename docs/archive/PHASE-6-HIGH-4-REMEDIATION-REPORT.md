# LocalDev Studio — Phase 6 `HIGH-4` Remediation Report
## Secure Atomic Hosts Sibling Backup & Explicit Rollback

**Date:** 2026-12-29  
**Branch:** `main`  
**Starting HEAD:** `0ee58b9` ([PHASE-6-REMAINING-SECURITY-FINDINGS-ASSESSMENT.md](file:///d:/local-dev/PHASE-6-REMAINING-SECURITY-FINDINGS-ASSESSMENT.md))  
**Implementation Commits:**
- `e158dba` — `fix(p6-high-4): atomic handle-verified hosts backup and explicit rollback`
- `bf16945` — `test(p6-high-4): add backup, reparse, hardlink, lock, and rollback tests`

**Scope:** **Remediates `M2-SEC-5 / HIGH-4` only.** No Phase 7 work, no Authenticode signing, no Named Pipe IPC changes, no dependency refactoring (`HIGH-5`), and no live UAC / real `hosts` tests were executed.  
**Status:** **Fully remediated in code** (with live dangling file-symlink test noted as an Admin/Developer-Mode VM verification item; see §5).

---

## 1. Original Defect & Root Cause

In `crates/localdev-domains/src/apply.rs`:
1. `if sibling_bak.exists() { check_no_reparse(&sibling_bak)?; }` — `Path::exists()` follows symlinks, returning `false` for dangling symlinks and bypassing `check_no_reparse`.
2. `fs::write(&sibling_bak, &live_bytes)` overwrote `hosts.localdev.last.bak` non-atomically without `sync_all()`, temp-file staging, or open-handle reparse/hardlink verification.
3. Rollback used `let _ = fs::copy(&sibling_bak, hosts_path);`, silently discarding failures and reporting `"restored from sibling backup"` even when restoration failed.
4. Initial read and post-write verification of `hosts_path` used path-based `fs::read` instead of single-handle `FILE_FLAG_OPEN_REPARSE_POINT` reads with hardlink checking.

---

## 2. Files & Functions Modified

- [crates/localdev-domains/src/apply.rs](file:///d:/local-dev/crates/localdev-domains/src/apply.rs):
  - `open_regular_no_reparse_handle(path, desired_access)` — opens with `FILE_FLAG_OPEN_REPARSE_POINT | FILE_SHARE_READ`, verifies on the open handle via `GetFileInformationByHandle` that `FILE_ATTRIBUTE_REPARSE_POINT` is clear, `FILE_ATTRIBUTE_DIRECTORY` is clear, and `nNumberOfLinks == 1` (rejects hardlinks).
  - `validate_regular_no_reparse_entry(path)` — replaces `Path::exists()`. Returns `Ok(false)` strictly on `ErrorKind::NotFound` from `symlink_metadata()`, rejects dangling symlinks, symlinks, junctions, directories, and hardlinks.
  - `read_regular_no_reparse_file(path)` — single-handle bounded read (`MAX_HOSTS_FILE_BYTES = 16 MiB`).
  - `write_sibling_backup_atomic(etc_dir, sibling_bak, live_bytes)` — validates `etc_dir` and `sibling_bak`, stages complete bytes in uniquely named `hosts.localdev.bak.<uuid>.tmp` via `CREATE_NEW | FILE_FLAG_OPEN_REPARSE_POINT` with `FILE_ATTRIBUTE_NORMAL` + `sync_all()` + close, then publishes via:
    - `MoveFileExW(..., MOVEFILE_WRITE_THROUGH)` (no replace!) when `sibling_bak` did not initially exist — failing closed if any unexpected entry appeared concurrently.
    - Re-validate + `move_replace_with_retry` (`MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`) when `sibling_bak` was a verified regular single-link file.
    - Always deletes its own temp file on write or publish failure.
  - `restore_hosts_from_backup(backup_path, hosts_path, expected_sha256)` — reads backup via `read_regular_no_reparse_file`, verifies backup SHA-256 matches `expected_sha256`, refuses missing/reparse/directory/hardlink targets at `hosts_path`, stages via `CREATE_NEW` temp file + `sync_all()`, atomically replaces `hosts_path`, and re-reads/verifies post-restore SHA-256. Never deletes or overwrites unexpected reparse points during recovery.
  - `apply_hosts_bytes_to_target` — uses `validate_regular_no_reparse_entry`, `read_regular_no_reparse_file`, `write_sibling_backup_atomic`, and explicit `restore_hosts_from_backup` (returning distinct messages confirming verified rollback vs explicit rollback failure `"AND rollback from sibling backup failed (...)"`).
- [crates/localdev-domains/src/lib.rs](file:///d:/local-dev/crates/localdev-domains/src/lib.rs) — re-exports `read_regular_no_reparse_file`, `restore_hosts_from_backup`, `validate_regular_no_reparse_entry`, and `write_sibling_backup_atomic`.
- [crates/localdev-domains/tests/high4_backup.rs](file:///d:/local-dev/crates/localdev-domains/tests/high4_backup.rs) — 5 new targeted regression test functions.

---

## 3. Atomicity & TOCTOU Considerations

- **Dangling symlinks & reparse points:** Eliminated `Path::exists()` completely. `symlink_metadata()` + open `FILE_FLAG_OPEN_REPARSE_POINT` handle checks reject reparse points and hardlinks directly on the handle.
- **No-clobber initial publication:** When `hosts.localdev.last.bak` does not exist, `MOVEFILE_WRITE_THROUGH` (without `MOVEFILE_REPLACE_EXISTING`) guarantees an entry appearing mid-write fails closed rather than being overwritten.
- **Power-loss durability:** Both backup and restore write full contents + `sync_all()` to same-directory temp files before atomic `MoveFileExW`.
- **Remaining OS-level caveat:** On Win32, `MoveFileExW` takes paths rather than directory file descriptors; therefore a theoretical microsecond swap race remains when replacing an *already-existing* backup file (strongly mitigated in production because `%WINDIR%\System32\drivers\etc\` is Administrator/SYSTEM-writable only).

---

## 4. Regression Tests Added (`crates/localdev-domains/tests/high4_backup.rs`)

1. `atomic_sibling_backup_creates_replaces_and_leaves_no_tmp_files` — normal creation, existing regular-file replacement, exact byte preservation, zero `.tmp` residue.
2. `sibling_backup_rejects_junction_directory_hardlink_and_cleans_up_tmp` — real NTFS junction (`mklink /J`) at `sibling_bak`, directory at `sibling_bak`, real NTFS hardlink at `sibling_bak`, real NTFS junction at `etc_dir`, and exclusive-lock publish failure verifying `.tmp` cleanup and old backup preservation.
3. `dangling_symlink_rejected_when_os_permits_creation` — tests `symlink_file` dangling target rejection if OS permits symlink creation; **on this non-Admin/non-Developer-Mode host, printed `[ENV_LIMITATION] ERROR_PRIVILEGE_NOT_HELD=1314`** (must be executed in an Admin or Developer-Mode Windows VM).
4. `restore_hosts_from_backup_verifies_sha_refuses_tampering_and_reparse_targets` — verified rollback happy path, tampered backup SHA mismatch refusal, missing target refusal, hardlinked backup refusal, and real NTFS junction at target refusal.
5. `apply_hosts_bytes_missing_target_does_not_create_backup` — missing `hosts_path` creates no backup/temp files; normal apply creates exact verified backup with zero `.tmp` residue.

---

## 5. Verification Results (`task-1379`)

| Check | Result | Notes |
| :--- | :---: | :--- |
| `cargo fmt --all -- --check` | **PASS** | 0 diffs |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **PASS** | 0 warnings (9.02s) |
| `cargo test --workspace` | **PASS** | **193 passed, 0 failed, 1 ignored** (`OQ-4.4`) |
| `cargo build --release -p localdev-helper` | **PASS** | `2,113,536` bytes (9.31s) |
| `cargo build --release -p localdev-studio` | **PASS** | `24,540,672` bytes (2m 56s) |
| Real Windows `hosts` integrity | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (unchanged) |

*(Frontend typecheck/tests skipped because zero frontend or shared IPC interface files were modified.)*

---

## 6. Remaining Limitations & VM Requirements

- **Live dangling file-symlink test (`ERROR_PRIVILEGE_NOT_HELD=1314`):** Run `cargo test -p localdev-domains --test high4_backup dangling_symlink_rejected_when_os_permits_creation -- --nocapture` inside a Windows VM with Developer Mode or elevated test session to verify the live dangling symlink branch (logic verified by source inspection and NTFS junction/hardlink tests).
- **Pre-existing unrelated items preserved untouched:** `M2-SEC-3` (live same-user `OQ-4.4` + cross-user OTS UAC release gates), `M2-SEC-5 / HIGH-5` (transitive `rusqlite`/`tracing` in helper), `M2-SEC-6` (test-depth items), and `M2.1-R1` (ancestor check / handle-based Authenticode).
- **Real hosts & UAC confirmation:** Neither the ignored `OQ-4.4` test nor any live UAC prompt was executed; real Windows `hosts` SHA-256 verified unchanged.
- **Unrelated working-tree note:** Pre-existing markdown formatting edit on `PHASE-6-PRODUCTION-READINESS-MATRIX.md` was left completely untouched and excluded from all commits.
