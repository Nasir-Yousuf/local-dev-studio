# LocalDev Studio — Phase 6 `HIGH-4` Independent Security Review

**Date:** 2026-12-29  
**Branch:** `main`  
**Reviewed Range:** `0ee58b9..99f2c6b`  
**Commits Reviewed:**
- `e158dba` — `fix(p6-high-4): atomic handle-verified hosts backup and explicit rollback`
- `bf16945` — `test(p6-high-4): add backup, reparse, hardlink, lock, and rollback tests`
- `99f2c6b` — `docs: add Phase 6 HIGH-4 remediation report`

**Mode:** **Read-Only Security Review (Stage 1)** — zero application source, tests, or configuration modified during this review.  
**Finding Counts:** **0 Critical · 0 High · 0 Medium · 3 Low · 3 Informational**  
**Formal Verdict:** **PASS WITH TARGETED FOLLOW-UPS**

---

## 1. Review Scope & Baseline

Inspected directly against source code (not solely [PHASE-6-HIGH-4-REMEDIATION-REPORT.md](file:///d:/local-dev/PHASE-6-HIGH-4-REMEDIATION-REPORT.md)):
- [crates/localdev-domains/src/apply.rs](file:///d:/local-dev/crates/localdev-domains/src/apply.rs) (complete file, 638 lines)
- [crates/localdev-domains/src/lib.rs](file:///d:/local-dev/crates/localdev-domains/src/lib.rs) (complete file, 46 lines)
- [crates/localdev-domains/tests/high4_backup.rs](file:///d:/local-dev/crates/localdev-domains/tests/high4_backup.rs) (complete file, 287 lines)
- [crates/localdev-win/src/secure_file.rs](file:///d:/local-dev/crates/localdev-win/src/secure_file.rs) (`ensure_not_reparse_point`)
- Exact `git diff 0ee58b9..99f2c6b`.

Repository baseline confirmed: `main` @ `99f2c6b`, clean working tree (note: previously reported formatting edit on `PHASE-6-PRODUCTION-READINESS-MATRIX.md` is not present in `git status --short`).

Real Windows `hosts` verified read-only: `C:\WINDOWS\System32\drivers\etc\hosts`, **`880` bytes**, SHA-256 **`73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65`**.

---

## 2. Evaluation by Security Area

### A. Filesystem Security
- **`Path::exists()` completely eliminated** in `apply.rs`. `validate_regular_no_reparse_entry()` uses `fs::symlink_metadata()` and returns `Ok(false)` strictly on `ErrorKind::NotFound`.
- **Dangling symlinks, symlinks, junctions, directories, and hardlinks:** `symlink_metadata()` catches `FILE_ATTRIBUTE_REPARSE_POINT` (including dangling symlinks) and `!meta.is_file()`; `open_regular_no_reparse_handle()` opens with `FILE_FLAG_OPEN_REPARSE_POINT | FILE_SHARE_READ` and validates on the **open handle** via `GetFileInformationByHandle` (`FILE_ATTRIBUTE_REPARSE_POINT == 0`, `FILE_ATTRIBUTE_DIRECTORY == 0`, `nNumberOfLinks == 1`).
- **Bounded reads:** `read_regular_no_reparse_file()` caps reads at `MAX_HOSTS_FILE_BYTES = 16 MiB` via `take(MAX_HOSTS_FILE_BYTES + 1)` on the single validated handle.
- **Minor gap:** `apply_hosts_bytes_to_target()` calls `validate_regular_no_reparse_entry(hosts_path)`, then a separate `fs::symlink_metadata(hosts_path)` for `readonly()`, then `read_regular_no_reparse_file(hosts_path)` (redundant syscalls / minor stat→open window; see `HIGH4-I1`).

### B. Atomic Backup Publication
- **Staging:** Same-directory uniquely named `hosts.localdev.bak.<uuid>.tmp`, opened exclusively (`share_mode = 0`) with `CREATE_NEW | FILE_FLAG_OPEN_REPARSE_POINT` and `FILE_ATTRIBUTE_NORMAL`, written in full, flushed with `sync_all()`, and closed before `MoveFileExW`.
- **Permissions:** `lpSecurityAttributes = NULL` inherits `System32\drivers\etc` DACL (`Administrators`/`SYSTEM` write, `Users` read) — appropriate for `hosts.localdev.last.bak`.
- **No-clobber initial publication:** When `sibling_bak` did not exist, `move_no_replace()` passes `MOVEFILE_WRITE_THROUGH` *without* `MOVEFILE_REPLACE_EXISTING`, failing closed if any entry appears concurrently.
- **Existing backup replacement:** Re-validates `sibling_bak` immediately before `move_replace_with_retry()` (`MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`).
- **Defect found (`HIGH4-R1`):** Line 294 uses `?` on `validate_regular_no_reparse_entry(sibling_bak)?` *inside* the `if existed` branch, bypassing the `let _ = fs::remove_file(&bak_tmp);` cleanup on line 303 if re-validation fails.

### C. Rollback Correctness
- **Original error preserved & rollback error propagated:** `apply_hosts_bytes_to_target()` returns `ok: false, exit_code: EXIT_IO_ERROR` in both branches, never claims `ok: true`, and emits distinct messages for verified rollback (`"restored original hosts bytes from sibling backup (SHA-256 verified)."`) vs failed rollback (`"AND rollback from sibling backup failed (...). Manual inspection required."`).
- **SHA-256 verification:** `restore_hosts_from_backup()` verifies both pre-restore backup SHA-256 and post-restore target SHA-256 against `expected_sha256`.
- **Refuses destructive recovery:** Refuses missing target (`NotFound`), reparse points, directories, and hardlinks.
- **Minor consistency gap (`HIGH4-R2`):** `restore_hosts_from_backup()` validates `hosts_path` once before writing `restore_tmp` but does not re-validate immediately before `move_replace_with_retry()`. Same for `apply_hosts_bytes_to_target()`'s candidate move.

### D. Windows `MoveFileExW` Caveat in `System32\drivers\etc`
- Win32 `MoveFileExW` accepts paths rather than open directory file descriptors, leaving a theoretical microsecond swap window when replacing an *already-existing* regular backup or `hosts` file.
- **Assessment:** Inside `%WINDIR%\System32\drivers\etc\`, planting/swapping a reparse point requires **Administrator or SYSTEM privileges already** — there is no unprivileged-to-admin privilege escalation. Standard Win32 usermode offers no simpler safe FD-relative atomic replace API; undocumented `NtSetInformationFile` with `RootDirectory` adds fragility without crossing a privilege boundary. Acceptable residual OS risk when combined with pre-replace re-validation.

### E. Regression-Test Quality (`crates/localdev-domains/tests/high4_backup.rs`)
1. `atomic_sibling_backup_creates_replaces_and_leaves_no_tmp_files` — **Executed & genuine.**
2. `sibling_backup_rejects_junction_directory_hardlink_and_cleans_up_tmp` — **Executed & genuine** (real NTFS junction via `mklink /J`, real directory, real NTFS hardlink, junction parent, exclusive-lock publish failure verifying `.tmp` cleanup).
3. `dangling_symlink_rejected_when_os_permits_creation` — **Conditional / environment-limited (`HIGH4-R3`).** On this non-Admin/non-Developer-Mode host it hit `ERROR_PRIVILEGE_NOT_HELD (1314)` and printed `[ENV_LIMITATION]` without executing the symlink branch. Must **not** be counted as a live executed dangling-symlink test until run in an Admin or Developer-Mode VM.
4. `restore_hosts_from_backup_verifies_sha_refuses_tampering_and_reparse_targets` — **Executed & genuine** (happy path, tampered backup SHA, missing target, hardlinked backup, real NTFS junction target).
5. `apply_hosts_bytes_missing_target_does_not_create_backup` — **Executed & genuine.**

---

## 3. Findings Register

| ID | Severity | Location | Finding | Blocking? | Recommended Remediation |
| :--- | :---: | :--- | :--- | :---: | :--- |
| **`HIGH4-R1`** | **Low** | `apply.rs:294` | `validate_regular_no_reparse_entry(sibling_bak)?` inside `write_sibling_backup_atomic()` returns early without deleting `bak_tmp` if re-validation fails (e.g. concurrent swap to junction/hardlink). | No (cleanup hygiene in `etc`) | Move re-validation inside `publish_res` closure/block so `let _ = fs::remove_file(&bak_tmp);` executes on **every** failure path. Add test verifying temp cleanup on re-validation failure. |
| **`HIGH4-R2`** | **Low** | `apply.rs:346-360, 584-591` | `restore_hosts_from_backup()` (and candidate publish in `apply_hosts_bytes_to_target()`) does not re-validate `hosts_path` immediately before `move_replace_with_retry()`, inconsistent with `write_sibling_backup_atomic()`. | No | Extract a shared helper `replace_verified_regular_file_atomic()` that re-validates inside the cleanup scope before `move_replace_with_retry()` and fails closed with no-clobber if entry vanished. |
| **`HIGH4-R3`** | **Low** | `high4_backup.rs:146-171` | `dangling_symlink_rejected_when_os_permits_creation` hits `ERROR_PRIVILEGE_NOT_HELD=1314` on this host — conditional pass, not live executed dangling-symlink coverage. | No (code verified + VM item) | Keep test honest (`[ENV_LIMITATION]`); add live execution to the Phase 6/7 Windows VM checklist (`M2-SEC-3` pass). |
| **`HIGH4-I1`** | **Informational** | `apply.rs:226, 480-496, 585` | `write_temp_no_reparse()` uses `FILE_ATTRIBUTE_TEMPORARY` which persists onto `hosts` after `MoveFileExW` (harmless after `sync_all()`, suboptimal attribute). Also `apply_hosts_bytes_to_target()` stats `hosts_path` three times (extra `symlink_metadata` for `readonly()`). | No | Switch `write_temp_no_reparse()` to `FILE_ATTRIBUTE_NORMAL` (matching `bak_tmp` and `restore_tmp`). |
| **`HIGH4-I2`** | **Informational** | `apply.rs:67-118` | `open_regular_no_reparse_handle()` does not check `GetFileType(handle) == FILE_TYPE_DISK`. | No | Optional defense-in-depth; safe inside `System32\drivers\etc`. |
| **`HIGH4-I3`** | **Informational** | `high4_backup.rs` | `apply_hosts_bytes_to_target()`'s own post-write mismatch rollback message path is not fault-injected directly (`restore_hosts_from_backup()` is tested directly instead). | No | Acceptable without adding invasive fault-injection hooks into the elevated helper. |

---

## 4. Formal Verdict & Next Step

**Verdict: `PASS WITH TARGETED FOLLOW-UPS`** — Zero Critical, High, or Medium defects remain. The core `HIGH-4` vulnerabilities (`Path::exists()` dangling symlink bypass, non-atomic `fs::write` backup, and silent `let _ = fs::copy` rollback) are genuinely resolved.

To close every remaining code-level follow-up (`HIGH4-R1`, `HIGH4-R2`, `HIGH4-I1`) cleanly before proceeding to `M2-SEC-6`:
1. Apply a minimal ~25-line cleanup in `crates/localdev-domains/src/apply.rs` so **every** temp-file staging path cleans up on re-validation failure, re-validates the target before `move_replace_with_retry()`, and uses `FILE_ATTRIBUTE_NORMAL`.
2. Add a targeted regression test if cleanly testable without race flakiness.
3. Commit separately and run a second **independent** read-only review on that follow-up commit.
