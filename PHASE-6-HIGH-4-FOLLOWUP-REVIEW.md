# LocalDev Studio — Phase 6 `HIGH-4` Follow-Up Remediation & Stage 2 Independent Review

**Date:** 2026-12-29  
**Branch:** `main`  
**Stage 1 Independent Review Commit:** `40c3630` ([PHASE-6-HIGH-4-INDEPENDENT-SECURITY-REVIEW.md](file:///d:/local-dev/PHASE-6-HIGH-4-INDEPENDENT-SECURITY-REVIEW.md))  
**Stage 2 Remediation Commit:** `3e40dce` (`fix(p6-high-4): clean up staged tmp on revalidation error and harden replace`)  
**Stage 2 Independent Reviewer:** Dedicated read-only `research` subagent (`1f7dc0e2-6333-4dc6-bce9-92c3b8b13763`, `HIGH-4 Follow-up Reviewer`)  
**Stage 2 Verdict:** **`PASS`** (**0 Critical · 0 High · 0 Medium · 0 Low · 3 Informational**)

---

## 1. Fixes Implemented in `3e40dce`

Addressing the Stage 1 findings from [PHASE-6-HIGH-4-INDEPENDENT-SECURITY-REVIEW.md](file:///d:/local-dev/PHASE-6-HIGH-4-INDEPENDENT-SECURITY-REVIEW.md):

1. **`HIGH4-R1` (`apply.rs:293-336`):** Extracted `publish_staged_file_atomic(tmp_path, dst_path, existed, allow_create_if_absent)` so `validate_regular_no_reparse_entry(dst_path)?` runs **inside** the cleanup closure — guaranteeing `fs::remove_file(tmp_path)` executes on **every** failure path (including `Err(ReparsePoint)` and `Err(Io)` during re-validation).
2. **`HIGH4-R2` (`apply.rs:350-360, 404-405, 592-595`):** Wired all three staged publish paths (`write_sibling_backup_atomic`, `restore_hosts_from_backup`, `apply_hosts_bytes_to_target`) through `publish_staged_file_atomic()`. `restore_hosts_from_backup` and `apply_hosts_bytes_to_target` pass `allow_create_if_absent = false`, failing closed with `ErrorKind::NotFound` if the target vanished instead of recreating it blindly, and mapping re-validation `ReparsePoint` errors to `EXIT_REPARSE_POINT (14)`.
3. **`HIGH4-I1` (`apply.rs:17, 161-174, 243-245, 525`):** Removed `FILE_ATTRIBUTE_TEMPORARY` from `write_temp_no_reparse()` (now uses `FILE_ATTRIBUTE_NORMAL`), and checked `FILE_ATTRIBUTE_READONLY` directly on the open `BY_HANDLE_FILE_INFORMATION` handle inside `read_regular_no_reparse_with_info(hosts_path, true)`, eliminating the redundant `fs::symlink_metadata(hosts_path)` stat→open window.

## 2. Automated Test Evidence (`localdev-domains`)

Added unit tests in `crates/localdev-domains/src/apply.rs::high4_followup_tests`:
- `publish_staged_cleans_up_tmp_on_revalidation_failure_and_vanished_target` — verifies temp cleanup on directory replacement (`ReparsePoint`), hardlink replacement (`ReparsePoint`, linked target untouched), vanished target with `allow_create_if_absent=false` (`NotFound`), and concurrent file creation with `existed=false, allow_create_if_absent=true` (no clobber).
- `write_temp_uses_normal_attrs_and_open_handle_rejects_readonly` — verifies `FILE_ATTRIBUTE_TEMPORARY` is clear on staged temp files and `PermissionDenied` is returned from the open handle when `readonly(true)` is set.

Observed run (`task-1450`): `cargo clippy -p localdev-domains --all-targets -- -D warnings` **PASS (0 warnings)**; `cargo test -p localdev-domains` **26 passed, 0 failed** (2 unit + 2 `apply_m3` + 7 `domains_m1` + 5 `high4_backup` + 2 `m4_client` + 8 `pipe_security`).

## 3. Stage 2 Independent Read-Only Review Summary

Reviewer (`1f7dc0e2-6333-4dc6-bce9-92c3b8b13763`) confirmed strictly read-only against `git show 3e40dce`:
- **`HIGH4-R1`:** **RESOLVED** — zero early `?` or `return` outside cleanup closure; zero leaked handles across `open_regular_no_reparse_handle`, `validate_regular_no_reparse_entry`, and `write_temp_no_reparse_with_attrs`.
- **`HIGH4-R2`:** **RESOLVED** — all three callers re-validate immediately before `move_replace_with_retry`; both `restore_hosts_from_backup` and `apply_hosts_bytes_to_target` fail closed (`NotFound`) on vanished target.
- **`HIGH4-I1`:** **RESOLVED** — `FILE_ATTRIBUTE_TEMPORARY` eliminated from production staging; `FILE_ATTRIBUTE_READONLY` checked on open handle.
- **New defects:** **0 Critical, 0 High, 0 Medium, 0 Low.**
- **Non-blocking Informational notes:** (1) `high4_followup_tests` doesn't cover `existed=true, allow_create_if_absent=true, still_valid=false` or assert exact `ERROR_ALREADY_EXISTS (183)` on `err4`; (2) `read_regular_no_reparse_with_info` calls `file.metadata()` on the open handle for `len()` instead of reusing `nFileSizeHigh/Low`; (3) `apply_hosts_bytes_to_target` retains `validate_regular_no_reparse_entry` before `read_regular_no_reparse_with_info` (clean diagnostics, down from 3 ops to 2).

## 4. Preserved Environmental & OS Limitations

- **`HIGH4-R3` (VM item):** `dangling_symlink_rejected_when_os_permits_creation` in `high4_backup.rs` hit `ERROR_PRIVILEGE_NOT_HELD (1314)` on this non-Admin/non-Developer-Mode host and **did not execute its live symlink branch**. Must be executed in an Admin or Developer-Mode Windows VM.
- **Win32 `MoveFileExW` caveat:** Path-based replace inside `%WINDIR%\System32\drivers\etc\` retains a theoretical microsecond swap window against an *already-existing* regular file, mitigated by Admin/SYSTEM-only directory ACLs and pre-replace re-validation.
- **`HIGH4-I2` / `HIGH4-I3`:** `GetFileType == FILE_TYPE_DISK` check and direct fault-injection of the post-write mismatch rollback message remain non-blocking informational items.
