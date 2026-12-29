# LocalDev Studio — Phase 7 M0.1: Independent Reassessment of Ten Unresolved Phase 6 High-Severity Findings

**Document Status:** Assessment Only (Zero Application Source, Test, Config, Installer, or System Changes Made)  
**Date:** 2026-12-29  
**Repository Root:** `D:/local-dev`  
**Branch / Starting HEAD:** `main` @ `d79a0e9fa1f47f31413971955302d14020bcf3fb` (`d79a0e9`, clean working tree)  
**Findings Reassessed:** `HIGH-8`, `HIGH-9`, `HIGH-10`, `HIGH-11`, `HIGH-12`, `HIGH-13`, `HIGH-14`, `HIGH-15`, `HIGH-17`, `HIGH-23`  
**Companion Matrix:** [PHASE-7-M0.1-REMEDIATION-MATRIX.md](./PHASE-7-M0.1-REMEDIATION-MATRIX.md)

---

## 1. Executive Summary

Independent line-by-line inspection of the live codebase at `d79a0e9` confirms that **none of the ten findings are fully resolved**, and **zero are false positives**. However, direct code inspection uncovered three important accuracy updates compared with the original `PHASE-6-ROADMAP-ASSESSMENT.md` and the M0 summary:

1. **`HIGH-8` scope correction:** `crates/localdev-core/src/db.rs:544-560` is **SQLite application metadata backup (`MetadataDb::backup_to`)**, **not** MySQL backup (MySQL backup is `HIGH-15` in `crates/localdev-mysql/src/backup.rs`).
2. **`HIGH-9` is partially fixed:** Phase 6 M1.1/M1.2 already added `list_mysql_process_identities()`, `persist_mysql_process_identity_tx()`, and `clear_mysql_process_identity_tx()` — crash recovery in `orchestrator.rs:443` **does** read `exe_path` and `config_path` from `mysql_instances`. Only the CRUD struct/queries (`MysqlInstanceDbRow`, `upsert_mysql_instance`, `get_mysql_instance`, `list_mysql_instances`) still omit them. Severity reassessed to **Low–Medium**.
3. **`HIGH-14` gap is broader than originally noted:** In addition to disabled TLS cert/domain validation and auth-before-`@@datadir`, `localdev-mysql` (`config.rs:80`, `instance.rs:161`, `connection.rs:36-43`) does **not** enforce `ip.is_loopback()` despite doc comments claiming connections are strictly loopback.

### Classification Totals (10 Findings)
- **Confirmed HIGH (7):** `HIGH-8`, `HIGH-10`, `HIGH-11`, `HIGH-12`, `HIGH-14`, `HIGH-15`, `HIGH-17`
- **Confirmed, Reassessed to Medium (2):** `HIGH-13` (correctness/schema collision; isolated from `%APPDATA%\Composer\`), `HIGH-23` (broken UI flow + secret-input unmasking UX)
- **Partially Fixed, Reassessed to Low–Medium (1):** `HIGH-9` (recovery path fixed in M1.1/M1.2; CRUD struct still omits columns)
- **Already Fixed / Not Reproducible / Insufficient Evidence:** 0

**Packaging Recommendation:** Do **not** cut any public beta or v1.0 installer until the **7 Confirmed HIGH** findings (`HIGH-8`, `HIGH-10`, `HIGH-11`, `HIGH-12`, `HIGH-14`, `HIGH-15`, `HIGH-17`) and ideally `HIGH-9`/`HIGH-13`/`HIGH-23` are remediated and verified. Internal non-public Phase 7 M1/M2 packaging engineering may proceed in parallel only if explicitly authorized, with these findings placed as a hard **pre-beta / pre-RC gate**.

---

## 2. Initial Repository State

Verified prior to analysis:
- **Repository root:** `D:/local-dev`
- **Branch:** `main`
- **HEAD:** `d79a0e9fa1f47f31413971955302d14020bcf3fb` (`d79a0e9` — `docs(p7-m0): add Phase 7 M0 packaging baseline and decision record`)
- **Working tree:** Clean (`git status --short --branch` → `## main`, zero staged, zero unstaged, zero untracked/unrelated user changes)
- **Recent commits verified:** `d79a0e9`, `921edd5`, `6a34f37`, `3e40dce`, `40c3630`, `99f2c6b`, `bf16945`, `e158dba`, `0ee58b9`, `dace697`
- **Real Windows `hosts` baseline:** `C:\WINDOWS\System32\drivers\etc\hosts` — `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched)

---

## 3. Authoritative Source Documents Reviewed

- [PHASE-6-ROADMAP-ASSESSMENT.md](./PHASE-6-ROADMAP-ASSESSMENT.md)
- [PHASE-6-PRODUCTION-READINESS-MATRIX.md](./PHASE-6-PRODUCTION-READINESS-MATRIX.md)
- [PHASE-6-FINAL-SECURITY-STATUS.md](./PHASE-6-FINAL-SECURITY-STATUS.md)
- [PHASE-6-PHASE-7-READINESS-AND-CLOSURE-ASSESSMENT.md](./PHASE-6-PHASE-7-READINESS-AND-CLOSURE-ASSESSMENT.md)
- [PHASE-7-ROADMAP-ASSESSMENT.md](./PHASE-7-ROADMAP-ASSESSMENT.md)
- [PHASE-7-M0-PACKAGING-BASELINE-AND-DECISIONS.md](./PHASE-7-M0-PACKAGING-BASELINE-AND-DECISIONS.md)
- [PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md](./PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md)
- [PHASE-6-7-PLANNING-REPORT.md](./PHASE-6-7-PLANNING-REPORT.md)

---

## 4. Individual Independent Reassessments

### `HIGH-8` — SQLite Metadata Backup Deletes Previous Backup Before `VACUUM INTO`
> **Scope Clarification:** The M0.1 prompt heading labeled `HIGH-8` as *"MySQL backup replacement safety"*. Actual code at `crates/localdev-core/src/db.rs:544-560` is **SQLite application metadata DB backup** (`MetadataDb::backup_to`), called automatically by `run_migrations()` (`db.rs:574`) before schema upgrades. (MySQL backup/restore is `HIGH-15`.)

- **Classification:** **Confirmed HIGH**
- **Current Severity:** **High** (data-loss risk during schema migrations / upgrades)
- **Locations:** [crates/localdev-core/src/db.rs:544-561](./crates/localdev-core/src/db.rs#L544-L561), caller `run_migrations()` at [db.rs:570-576](./crates/localdev-core/src/db.rs#L570-L576)
- **Verified Root Cause:**
  1. Line 551–556 calls `if dest.exists() { std::fs::remove_file(dest)?; }` **before** `VACUUM INTO '{escaped}';` executes at line 559.
  2. No temporary snapshot file, no `PRAGMA integrity_check`, no `sync_all()`, and no atomic rename/replace.
  3. On disk-full, I/O error, locked destination, or crash mid-`VACUUM INTO`, the previously valid `metadata.sqlite.v<N>.bak` is **permanently destroyed** while the new file is missing or truncated.
  4. `dest.exists()` follows symlinks/reparse points and `remove_file` does not verify handle/reparse safety.
  5. Note: `run_migrations()` runs `backup_to(&bak)` whenever `current > 0 && current < LATEST_SCHEMA_VERSION`. A failed retry after a partial failure can overwrite/lose the last good snapshot.
- **Reproduction Scenario:** Pre-create a valid `metadata.sqlite.v4.bak`, invoke `backup_to(&bak)` with insufficient disk space or a read-only/unwritable target directory/quota: line 552 deletes the valid backup first, then `VACUUM INTO` fails leaving zero backup.
- **Existing Tests:** `db::tests::tracks_tasks_and_creates_vacuum_backup` (`db.rs:1893`) covers happy-path creation only; zero failure-injection or overwrite-preservation tests.
- **Missing Regression Tests:** Preserving prior backup when `VACUUM INTO` fails; rejecting existing symlink/reparse target; validating `PRAGMA integrity_check == "ok"`; verifying unique temp-file cleanup on failure.
- **Recommended Fix:** Write `VACUUM INTO` to a unique same-directory temp file (`<dest>.<uuid>.tmp`), open and run `PRAGMA integrity_check` read-only on the temp file + `sync_all()`, refuse reparse points on `dest`/parent, then atomically replace `dest` (via `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` on Windows or equivalent shared helper — note **reuse/align with Phase 6 `HIGH-4` pattern**, keeping rollback safe). Clean up temp file on every failure path.
- **Alternative:** Keep numbered backups (`metadata.sqlite.v<N>.<timestamp>.bak`) with retention (avoids replacing an existing file at all, though disk usage requires capping).
- **Compatibility Concerns:** Callers expecting exact filename `metadata.sqlite.v<N>.bak` remain fully compatible with temp-then-atomic-replace.
- **Cross-Cutting Dependencies:** Align with `Phase 7 M4` (safe upgrade pre-migration backup) and shared atomic-write utility.
- **Complexity:** **S** | **Priority:** **P0 (Data Loss)**

---

### `HIGH-9` — `MysqlInstanceDbRow` CRUD Omits `exe_path` / `config_path`
- **Classification:** **Partially Fixed**
- **Current Severity:** **Low–Medium** (reassessed down from High)
- **Locations:** [crates/localdev-core/src/db.rs:122-123](./crates/localdev-core/src/db.rs#L122-L123) (`MIGRATION_V3`), [db.rs:379-391](./crates/localdev-core/src/db.rs#L379-L391) (`MysqlInstanceDbRow`), [db.rs:868-956](./crates/localdev-core/src/db.rs#L868-L956) (`upsert_mysql_instance`, `get_mysql_instance`, `list_mysql_instances`), [db.rs:1330-1460](./crates/localdev-core/src/db.rs#L1330-L1460) (`persist_mysql_process_identity_tx`, `list_mysql_process_identities`, `clear_mysql_process_identity_tx`), [src-tauri/src/orchestrator.rs:426-470](./src-tauri/src/orchestrator.rs#L426-L470) (`recover_persisted_services`)
- **What IS Already Fixed (Important Update!):**
  - Phase 6 M1.1/M1.2 added `list_mysql_process_identities()` (`db.rs:1432`), which **explicitly selects** `exe_path` and `config_path` from `mysql_instances` where `last_pid IS NOT NULL`.
  - `persist_mysql_process_identity_tx()` and `update_mysql_process_identity()` **do** write `exe_path` and `config_path` atomically.
  - `clear_mysql_process_identity_tx()` **does** clear both columns.
  - `recover_persisted_services()` (`orchestrator.rs:443`) uses `list_mysql_process_identities()` — **NOT** `list_mysql_instances()` — so post-restart process identity reconstruction and unrelated-process protection are **already intact**!
- **What Remains Broken:**
  - `MysqlInstanceDbRow` omits `exe_path: Option<String>` and `config_path: Option<String>`.
  - `upsert_mysql_instance()`, `get_mysql_instance()`, and `list_mysql_instances()` omit both columns (note: `upsert_mysql_instance` `ON CONFLICT` clause does *not* clobber existing `exe_path`/`config_path` values in SQLite, which is good, *unless* a caller expects `upsert_mysql_instance` to write them).
  - No risk of attaching to an unrelated process during recovery today because `recover_persisted_services()` bypasses `MysqlInstanceDbRow`. Residual risk is future callers assuming `get_mysql_instance()` returns complete row state, plus serialization inconsistency between DB schema and DTO.
- **Existing Tests:** `db.rs` lines 2316/2345/2395 and `m1_stack_tests::multi_instance_mysql_identity_persist_and_clear_preserves_other_instance` cover the `*_tx` identity functions, not `MysqlInstanceDbRow` round-trip of `exe_path`/`config_path`.
- **Missing Regression Tests:** Round-trip `upsert_mysql_instance` → `get_mysql_instance` / `list_mysql_instances` verifying `exe_path` and `config_path` (plus verifying `None` → `Some` → `None` and preserving existing values when omitted if kept optional).
- **Recommended Fix:** Add `#[serde(default)] pub exe_path: Option<String>` and `#[serde(default)] pub config_path: Option<String>` to `MysqlInstanceDbRow`, include them in `get_mysql_instance()`/`list_mysql_instances()`, and **either** preserve existing values on `upsert_mysql_instance` via `COALESCE` or pass explicitly (note: check all struct literal sites across workspace — e.g. `instance.rs:155`, `lib.rs:3940`). Zero SQLite schema migration needed (columns already exist from `MIGRATION_V3`!).
- **Compatibility Concerns:** Check whether `MysqlInstanceDbRow` is serialized straight to TypeScript frontend (`#[serde(default)]` preserves backwards JSON deserialization; check `src/types/ipc.ts` before changing).
- **Complexity:** **S** | **Priority:** **P2 (Cleanup / Consistency)**

---

### `HIGH-10` — Secret Redaction Bypasses (JSON-Escaped, Case, Tab, URL, CLI, Poisoned Lock)
- **Classification:** **Confirmed HIGH**
- **Current Severity:** **High** (credential/secret exposure in structured JSON logs, task output, and diagnostics)
- **Locations:** [crates/localdev-core/src/redaction.rs:20-185](./crates/localdev-core/src/redaction.rs#L20-L185), [crates/localdev-core/src/logging.rs:36-41, 84-88](./crates/localdev-core/src/logging.rs#L36-L41)
- **Verified Defects (Exact Evidence):**
  1. **JSON-escaped keys missed:** `logging.rs:84-88` uses `tracing_subscriber::fmt().json()`. Serialized payloads inside JSON message strings appear as `\"password\":\"synthetic_pw\"`. `redact_assignment()` (`redaction.rs:83`) matches only `"{key}"{sep}` and `{key}{sep}` — **never** `\"{key}\"{sep}`.
  2. **Case-sensitive `SENSITIVE_KEYS`:** (`redaction.rs:52-67`) misses `Password=`, `app_key=`, `db_password=`, `MYSQL_PWD=`, `PRIVATE_KEY=`, `TOKEN=`, `API_KEY` lowercase (`api_key=`), `AUTH_TOKEN` lowercase, `CLIENT_SECRET=`, `APP_PREVIOUS_KEYS=`.
  3. **Case-sensitive `"Bearer "`:** (`redaction.rs:153`) misses `"bearer "` and `"BEARER "`.
  4. **Tab/whitespace after separator:** (`redaction.rs:106`) uses `trim_start_matches(' ')`, leaving `\t<secret>` unredacted.
  5. **Embedded `\"` inside double-quoted values:** (`redaction.rs:110-118`) `after_quote.find('"')` terminates early at the first quote/escaped quote, leaking the suffix.
  6. **Missing URL userinfo redaction:** `mysql://user:synthetic_pw@127.0.0.1:3306/app` and `https://user:token@host/path` pass through unredacted.
  7. **Incomplete CLI flag redaction:** (`redaction.rs:171-185`) matches `--password=` only — misses `--password <val>` and `-p<val>` (e.g., `mysql -psynthetic_pw`).
  8. **Query-string partial gaps:** `token=`, `api_key=`, `auth_token=`, `sig=`, `signature=` miss unless uppercase key matches exact `SENSITIVE_KEYS`.
  9. **Poisoned `RwLock` silent bypass:** (`redaction.rs:24, 37`) `if let Ok(list) = self.registered.read()` silently skips ALL registered-secret scrubbing after any panicking writer thread.
  10. **Per-chunk redaction in `RedactingWriter`:** (`logging.rs:36-41`) scrubs each `write(buf)` chunk independently; a secret spanning two chunks would escape matching.
  11. **False positives / Windows paths check:** Drive paths like `C:\Users\password\app` are safe today (no `=`/`:` after key). Keep word-boundary check (`!c.is_ascii_alphanumeric() && c != '_'`) and exclude Windows path segments/drive letters (`C:\`) so paths aren't mangled.
- **Note on Existing Tests:** Only 3 unit tests (`redaction.rs:192-217`) covering basic uppercase `.env`, plain JSON `{"password": ...}`, `"Bearer "`, and `--password=`. Zero tests for any of defects #1–#10.
- **Recommended Fix:**
  - Recover poisoned `RwLock` via `.unwrap_or_else(|e| e.into_inner())` (or `parking_lot`/std recover pattern).
  - Perform case-insensitive ASCII key matching with boundary checks across a broader normalized key list (incl. `MYSQL_PWD`, `PRIVATE_KEY`, `TOKEN`, `CLIENT_SECRET`, `APP_PREVIOUS_KEYS`, `*_PASS`, `*_PWD`, `*_DSN`, `*_URL` when containing `://...@`).
  - Handle both plain `"` and JSON-escaped `\"` delimiters properly (tracking backslash escapes).
  - Trim ASCII horizontal whitespace (`' ' | '\t'`) after `=`/`:`.
  - Match `bearer ` case-insensitively with non-alphanumeric boundary before `b`.
  - Add URL userinfo scrubbing (`scheme://user:PASS@host` → `scheme://user:[REDACTED]@host`, preserving non-URL paths).
  - Redact `--password <val>` and `-p<val>` (with careful flag boundary so `-port` or `-p` standalone flags aren't broken; check `-p` attached non-space values or MySQL CLI context).
  - Line-buffer `RedactingWriter` (flushing on `\n` or cap + `Drop`) to eliminate chunk-split gaps.
- **Complexity:** **M** | **Priority:** **P0 (Security / Secret Leakage)**

---

### `HIGH-11` — Verify-Then-Reopen TOCTOU in Runtime, Composer & CA Bundle Imports
- **Classification:** **Confirmed HIGH**
- **Current Severity:** **High** (security-boundary TOCTOU allowing swapped/unverified archive, PHAR, or CA bundle to be marked `Verified`)
- **Locations:**
  - [crates/localdev-runtime/src/registry.rs:138-235](./crates/localdev-runtime/src/registry.rs#L138-L235)
  - [crates/localdev-runtime/src/verify.rs:28-145](./crates/localdev-runtime/src/verify.rs#L28-L145)
  - [crates/localdev-runtime/src/extract.rs:116-140, 326-355](./crates/localdev-runtime/src/extract.rs#L116-L140)
  - [crates/localdev-composer/src/install.rs:68-135](./crates/localdev-composer/src/install.rs#L68-L135)
  - [crates/localdev-composer/src/verify.rs:64-155](./crates/localdev-composer/src/verify.rs#L64-L155)
  - [crates/localdev-php/src/ca_bundle.rs:205-275](./crates/localdev-php/src/ca_bundle.rs#L205-L275)
- **Verified Root Cause (Exact Multi-Open Counts):**
  1. **`import_runtime_archive` (`registry.rs`):** Opens `archive_path` **4 separate times** by path: (1) `validate_archive_magic`, (2) `verify_archive_checksum`, (3) `inspect_signature_file`, (4) `extract_zip_securely` or `stage_single_file`. No `FILE_FLAG_OPEN_REPARSE_POINT`, no reparse check on source archive or `staging_dir`.
  2. **`install_composer_from_phar` (`composer/install.rs`):** Opens `source_phar` **5 separate times** by path: (1) `validate_phar_file`, (2) `fs::metadata`, (3) `verify_composer_sha384`, (4) `verify_composer_signature` (passes path to `php.exe` subprocess!), (5) `stage_single_file` (then executes `staged_phar`). Zero `FILE_FLAG_OPEN_REPARSE_POINT`.
  3. **`import_ca_bundle` (`ca_bundle.rs`):** **Worst pattern:** (1) `fs::read_to_string(source_path)` reads `content`, (2) `verify_archive_checksum(source_path, ...)` re-opens and hashes the file a **second time**, (3) writes the **first-read `content`** to `staged_file`! A file swap between step 1 and step 2 installs unverified content marked `Verified`! Also lines 282–288 use `let _ = fs::copy(bak, &target)` silent rollback and `backup_existing_bundle` has no reparse check.
  4. **Hardlinks / Reparse Points:** None of the three import paths check `FILE_FLAG_OPEN_REPARSE_POINT` or validate that `staging_dir` and target parents are not junctions/symlinks before writing/renaming.
- **Note on Existing Tests:** `localdev-runtime` (13), `localdev-composer` (15), `localdev-php` (9) verify happy paths, Zip Slip, zip bombs, checksum mismatches, and fake OpenSSL keys, **but zero tests** swap a file between verify and stage or test symlink/junction source or staging directories.
- **Recommended Fix (Smallest Sound Design — Copy-Once-Then-Verify-Inside-Staging!):**
  - Open the source file **once** with `FILE_FLAG_OPEN_REPARSE_POINT` (Windows; verify not a reparse point / regular file via `GetFileInformationByHandle`), stream a single copy into an **isolated private staging file** (`<DataRoot>\cache\staging\<uuid>\source.<ext>`) **while simultaneously computing SHA-256 / SHA-384** and enforcing max byte limits!
  - Perform **all** subsequent checks (magic bytes, ZIP extraction, PHAR OpenSSL `.sig` verification, PEM validation, `php --version` probe) **strictly against the already-staged private copy** — never re-opening the untrusted user source path!
  - Validate `staging_dir` and parent directories are not reparse points. (Avoids fragile Windows `FILE_SHARE_READ`-only assumptions across user drives/AV scanners while completely eliminating source-swap TOCTOU.)
- **Alternative:** Open with `FILE_FLAG_OPEN_REPARSE_POINT | share_mode(FILE_SHARE_READ)` and pass `File` handles into `ZipArchive::new` / hashers — still fails for external `php.exe` subprocess (`verify_composer_signature`) which needs a path! Copy-once-to-staging solves **all three** cleanly and uniformly.
- **Cross-Cutting Dependencies:** Aligns with `Phase 7 M3` (runtime provisioning polish) and `HIGH-4`-style open-handle reparse validation helper.
- **Complexity:** **M** | **Priority:** **P0 (Security Boundary / Supply Chain)**

---

### `HIGH-12` — Apache `.env` / `.user.ini` / NTFS & PHP FastCGI Source Disclosure Vectors
- **Classification:** **Confirmed HIGH**
- **Current Severity:** **High** (credential/`.env`/PHP source exposure to HTTP clients — even on loopback, reachable via DNS rebinding / SSRF / browser / LAN if bind address changed)
- **Locations:**
  - [crates/localdev-apache/src/fastcgi.rs:13-45, 320-328](./crates/localdev-apache/src/fastcgi.rs#L13-L45)
  - [crates/localdev-apache/src/vhost.rs:24, 263-267, 315-324, 340-355](./crates/localdev-apache/src/vhost.rs#L24)
  - [crates/localdev-apache/src/config.rs:43, 248-252, 300-346](./crates/localdev-apache/src/config.rs#L43)
  - [crates/localdev-apache/src/model.rs:153](./crates/localdev-apache/src/model.rs#L153) (`allow_override: "All"`)
  - [src-tauri/src/projects_ipc.rs:445](./src-tauri/src/projects_ipc.rs#L445) (`allow_override: "All"`)
- **Verified Generated-Config Defects (All 6 Confirmed):**
  1. **Case-sensitive `.env` deny:** `DOTENV_FILES_PATTERN = r"^\.env(\..*)?$"` (`fastcgi.rs:17`). On case-insensitive Windows NTFS, `GET /.ENV` or `GET /.Env.Local` **bypasses** `<FilesMatch>` and serves `.env` plaintext!
  2. **Missing `.user.ini` deny:** No rule denies `.user.ini` (nor case-insensitive `^\.(?i:env|user\.ini)` / `.git` / `composer.(json|lock)` optional discussion — `.user.ini` & `.env` are the mandatory ones).
  3. **NTFS trailing `.` / space / `::$DATA` bypass:** Both `DOTENV_FILES_PATTERN` and `PHP_SOURCE_FILES_PATTERN` (`r"\.(?i:php[0-9]?|phtml|phps|pht|phar)$"`) are `$`-anchored. On NTFS/Windows Apache edge cases, trailing dots/spaces (`/.env.`, `/index.php.`) or NTFS ADS syntax can bypass `$`-anchored `<FilesMatch>` unless matched with `[\. ]*(?:::.*)?$` (or combined with server-level `<LocationMatch>`).
  4. **`AllowOverride All` default:** `model.rs:153` and `projects_ipc.rs:445` emit `AllowOverride All`, letting a project `.htaccess` override security/handler directives (Laravel only requires `AllowOverride FileInfo Options=Indexes,MultiViews` or `AllowOverride FileInfo` — note **must test real Laravel `public/.htaccess`!** — and server-level `<LocationMatch>` cannot be overridden by `.htaccess`!).
  5. **`Options +FollowSymLinks`:** `vhost.rs:264-266` and `config.rs:249-251` enable `+FollowSymLinks` unconditionally, permitting symlinks/junctions inside `public/` to escape `DocumentRoot` (e.g., linking to `../.env` or system files). *Note:* Laravel `php artisan storage:link` creates `public/storage` → `storage/app/public`, so changing `+FollowSymLinks` globally requires careful explicit handling (`SymLinksIfOwnerMatch` or documenting/testing `storage:link` on Windows NTFS!).
  6. **Incomplete `FcgidWrapper` extension mapping:** Both `fastcgi.rs:323-328` and `vhost.rs:317-323` wrap `<FilesMatch "\.(?i:php[0-9]?|phtml)$">` with `SetHandler fcgid-script`, **but only register `FcgidWrapper` for `.php` and `.phtml`**! Requests to `.php8` or `.PHP` match `<FilesMatch>` without an explicit extension wrapper (risking misrouting, 500, or unintended handling). Also note `vhost.rs:310` hardcodes `default_fcgid_max_requests()` (`1000`) instead of configured `fcgid_max_requests_per_process`.
- **Existing Tests:** `real_apache_fail_closed_denies_php_and_env_plaintext_without_fastcgi` tests lowercase `.env` and `.php` only (without FastCGI). Zero live HTTP tests for `/.ENV`, `/.env.`, `/.user.ini`, `/index.php.`, `/index.php `, `/index.php::$DATA`, `.htaccess` override, symlink escape, or `.php8`/`.PHP`.
- **Recommended Fix:**
  - Case-insensitive dotenv + `.user.ini` deny pattern handling NTFS trailing dots/spaces/ADS: e.g. `(?i)^\.(env(\..*)?|user\.ini)[\. ]*$` (and server-level `<LocationMatch>` / Apache `<FilesMatch>` verified live against Apache 2.4.71!).
  - Harden PHP source `<FilesMatch>` pattern against trailing dot/space/`::$DATA` variants (and test Apache's built-in normalization + live HTTP responses!).
  - Register `FcgidWrapper` for `.php`, `.phtml`, and decide whether to deny `.php[0-9]` / `.PHP` explicitly (safer for Laravel!) vs map them — **denying `.php0`–`.php9` or strictly matching `\.php$` / `\.phtml$` while denying non-exec extensions is cleaner & safer**.
  - Use server-level `<LocationMatch>` or restrict `AllowOverride` to `FileInfo` (verify real Laravel `public/.htaccess` works with `mod_rewrite`!).
  - Evaluate `+FollowSymLinks` carefully so Laravel `public/storage` keeps working on Windows (e.g., dedicated `<Directory ".../public/storage">` or `Options -FollowSymLinks +SymLinksIfOwnerMatch` tested against real Apache 2.4.71 on Windows!).
- **Complexity:** **M** | **Priority:** **P0 (Security / Secret Disclosure)**

---

### `HIGH-13` — `COMPOSER_HOME/config.json` Proprietary Schema Collision
- **Classification:** **Confirmed — Severity Reassessed to Medium**
- **Current Severity:** **Medium** (reassessed from High — functional correctness/silent config ignore & overwrite inside LocalDev's isolated dir; does **not** touch user `%APPDATA%\Composer\` or expose secrets)
- **Locations:** [crates/localdev-composer/src/config.rs:88-107](./crates/localdev-composer/src/config.rs#L88-L107), [crates/localdev-composer/src/execution.rs:424-439](./crates/localdev-composer/src/execution.rs#L424-L439), [crates/localdev-composer/src/model.rs:155-177](./crates/localdev-composer/src/model.rs#L155-L177)
- **Verified Root Cause:**
  1. `execution.rs:424` sets `COMPOSER_HOME` to `<DataRoot>\config\composer\`.
  2. `config.rs:89` writes `ComposerConfigSettings` (`{ process_timeout_secs, cache_ttl_secs, preferred_install, http_proxy, https_proxy, extra_repositories }`) directly to `<DataRoot>\config\composer\config.json` — the exact path Composer itself loads as its global config!
  3. Composer expects `{"config": {"preferred-install": ..., "cache-files-ttl": ..., "process-timeout": ...}, "repositories": [...]}`.
  4. **Actual impact:**
     - `process_timeout_secs`, `http_proxy`, and `https_proxy` **still work** because `execution.rs:428-439` passes them as env vars (`COMPOSER_PROCESS_TIMEOUT`, `HTTP_PROXY`, `HTTPS_PROXY`).
     - `preferred_install`, `cache_ttl_secs`, and `extra_repositories` are **silently ignored** by real Composer!
     - If a user or Composer CLI command edits `<DataRoot>\config\composer\config.json`, `read_managed_composer_config()` fails due to `#[serde(deny_unknown_fields)]` (`model.rs:157`).
- **Existing Tests:** `managed_config_validates_urls_and_creates_backups` tests LocalDev JSON round-trip only; zero tests verify real Composer reads `preferred-install` / `cache-files-ttl` / `repositories`.
- **Recommended Fix:** Store LocalDev's UI settings in a separate file (e.g., `<DataRoot>\config\composer\localdev-composer.json`) with one-time safe migration if an existing proprietary `config.json` is detected, and **either** render a valid Composer-schema `config.json` (preserving unknown user keys rather than `deny_unknown_fields`!) **or** leave `COMPOSER_HOME/config.json` strictly for Composer itself and generate/merge only the managed keys cleanly.
- **Complexity:** **S–M** | **Priority:** **P2 (Correctness / Compatibility)**

---

### `HIGH-14` — MySQL TLS Validation Disabled, Auth Before `@@datadir`, and Unenforced Loopback Check
- **Classification:** **Confirmed HIGH** *(broader than originally documented!)*
- **Current Severity:** **High** (MITM / rogue-listener password capture before `@@datadir` check; amplified by missing `ip.is_loopback()` enforcement!)
- **Locations:** [crates/localdev-mysql/src/connection.rs:36-43, 52-90](./crates/localdev-mysql/src/connection.rs#L36-L43), [crates/localdev-mysql/src/config.rs:80](./crates/localdev-mysql/src/config.rs#L80), [crates/localdev-mysql/src/instance.rs:161](./crates/localdev-mysql/src/instance.rs#L161)
- **Verified Defects:**
  1. **TLS completely unverified:** `build_opts()` (`connection.rs:60-62`) unconditionally sets `.with_danger_accept_invalid_certs(true)` and `.with_danger_skip_domain_validation(true)`.
  2. **Root password sent before identity check:** `connect_instance()` authenticates as `root` via `Conn::new(opts)` (`connection.rs:93`) **before** callers invoke `verify_instance_identity()` (`SELECT @@datadir`). Any rogue local listener on the MySQL port can accept TLS with a bogus self-signed cert and capture/verify auth exchange before `@@datadir` is ever queried!
  3. **New M0.1 finding — `loopback_host()` does NOT enforce loopback:** `connection.rs:36-43` returns ANY non-unspecified IPv4/IPv6 address verbatim (`Ok(IpAddr::V4(v4)) if !v4.is_unspecified() => v4.to_string()`), `config.rs:80` only parses `IpAddr`, and `instance.rs:161` stores `bind_address` without checking `is_loopback()`. If a non-loopback IP is ever configured, `build_opts()` connects remotely with TLS validation disabled!
- **Why Naive TLS Fix Would Break MySQL 8.4:** MySQL 8.4's auto-generated `server-cert.pem` lacks a `subjectAltName` for `127.0.0.1` (`rustls` rejects SAN matching even with `ca.pem` loaded).
- **Existing Tests:** Real MySQL 8.4.3 round-trip tests pass with disabled validation; zero tests verify rejection of a rogue cert / wrong `ca.pem` / non-loopback `bind_address`.
- **Recommended Fix:**
  1. Enforce `ip.is_loopback()` strictly in `config.rs`, `instance.rs`, and `connection.rs` (`build_opts` must refuse non-loopback targets unless a future explicit remote feature adds full public-CA TLS + SAN verification).
  2. Load and **pin the exact managed instance's `<datadir>\ca.pem`** (or pinned server cert fingerprint) via `SslOpts` when connecting to a managed MySQL instance — and evaluate generating/checking a SAN-equipped cert or custom `rustls` verifier **strictly verifying the pinned instance `server-cert.pem` SHA-256 fingerprint / CA signature from `data_dir`**, NOT disabling verification globally!
  3. Keep `verify_instance_identity()` (`@@datadir`) immediately after connect as defense-in-depth, and refuse connection if `data_dir` is `None`.
- **Complexity:** **M** | **Priority:** **P0 (Security / Credential Exposure)**

---

### `HIGH-15` — MySQL Backup & Restore Data-Safety Gaps
- **Classification:** **Confirmed HIGH**
- **Current Severity:** **High** (silent truncation/disk-full corruption, destructive restore without mandatory safety backup or rollback, plaintext credential-hash dumps)
- **Locations:** [crates/localdev-mysql/src/backup.rs:42, 140-360, 375-512](./crates/localdev-mysql/src/backup.rs#L42), [src-tauri/src/lib.rs:2404-2445](./src-tauri/src/lib.rs#L2404-L2445)
- **Verified Defects:**
  1. **Pre-restore backup is optional:** `pre_restore_database: Option<&'a str>` (`backup.rs:42`, exposed directly in IPC `mysql_restore_backup` at `lib.rs:2407`). Calling restore with `None` mutates/overwrites live databases with zero pre-restore safety backup!
  2. **Ignored `sync_all()`:** `let _ = out_file.sync_all();` (`backup.rs:288`) silently discards disk-flush/I/O errors before declaring backup complete and renaming `.tmp` → `.sql`.
  3. **Unbounded stderr capture:** `err_task` (`backup.rs:241-245`) calls `stderr.read_to_end(&mut buf)` without size cap (and `restore_mysql_backup` uses `.output()` with unbounded stdout/stderr).
  4. **No execution timeouts:** Neither `mysqldump` nor `mysql` restore enforces a timeout.
  5. **No cancel during restore execution:** `cancel.is_cancelled()` is checked before spawning (`backup.rs:449`), **never** after `spawn_blocking` starts (`backup.rs:479`).
  6. **No `@@datadir` check before backup/restore:** Connects straight via TCP/TLS using `mysqldump`/`mysql` without confirming the listening server owns the expected `data_dir`.
  7. **No staging DB / rollback on mid-way restore failure:** If `mysql.exe` exits non-zero halfway through a multi-table dump, the live database is left half-overwritten with only an error message.
  8. **Plaintext `.sql` dumps with inherited ACLs & zero retention:** `--all-databases` includes `mysql.user` password hashes, stored in `<DataRoot>\backups\mysql\<id>\` with default inherited ACLs and no retention cap.
  9. **Consistency note:** `--single-transaction` guarantees consistency only for transactional engines (InnoDB) without concurrent DDL; non-InnoDB tables (e.g., MyISAM) need documented warning or lock handling.
  10. **Non-`CREATE_NEW` temp file:** Line 179 uses `File::create(&tmp_path)` (fixed suffix) rather than `CREATE_NEW` + reparse-point check; final rename check uses `final_path.exists()` (follows dangling symlinks).
- **Existing Tests:** Happy-path real MySQL 8.4.3 backup/restore round-trip; zero tests for `sync_all` failure, disk-full, timeout, cancel mid-restore, mid-way restore failure, `@@datadir` mismatch, or optional-backup refusal.
- **Recommended Fix:**
  - Treat `sync_all()` error as fatal backup failure (delete `.tmp`, propagate error).
  - Verify `@@datadir` via pinned connection before running `mysqldump` or `mysql` restore.
  - Require pre-restore safety backup by default (allow bypass only with explicit typed/confirmed override flag, never silent `None`).
  - Cap stdout/stderr buffers, add bounded timeouts, switch restore to async `tokio::process::Command` supporting `CancellationToken` (reporting honest partial state if cancelled mid-restore).
  - Apply owner-only NTFS ACLs on `<DataRoot>\backups\mysql\<id>\` (or backup files) and add configurable retention policy.
  - For single-DB restores, evaluate staging-DB import + rename/swap or explicit rollback guidance; always report exact pre-restore backup path on failure.
  - Use `CREATE_NEW` + unique temp filename and `symlink_metadata()` check before promoting backup files.
- **Complexity:** **L** | **Priority:** **P0 (Data Loss / Recovery)**

---

### `HIGH-17` — Laravel `.env` Multiline Corruption, Double-Escaping & Missing Secret Keys
- **Classification:** **Confirmed HIGH**
- **Current Severity:** **High** (corrupts valid `.env` files on edit, leaks multiline secret lines unmasked in UI/previews, double-escapes quoted values)
- **Locations:** [crates/localdev-laravel/src/env_file.rs:29-46, 98-163, 165-210, 473-504](./crates/localdev-laravel/src/env_file.rs#L29-L46)
- **Verified Defects:**
  1. **Multiline quoted values broken & leaked:** `EnvDocument::parse()` (`env_file.rs:173`) splits blindly on `\n`. For a multiline quoted key (e.g., `JWT_PRIVATE_KEY="-----BEGIN...\nSYNTHETIC_LINE_2\n-----END..."`), line 1 parses with an unclosed quote, line 2 (`SYNTHETIC_LINE_2`) becomes `EnvLine::Raw` or (worse, if it contains `=`) a bogus `EnvLine::Entry` — unmasked in `to_view()` and **corrupted** if line 1 is edited!
  2. **Round-trip double-escaping:** `split_value_and_comment()` (`env_file.rs:112-115`) returns the *raw escaped* slice (`foo\"bar` stays `foo\"bar`), then `format_env_value()` (`env_file.rs:146-148`) escapes `\` → `\\` and `"` → `\"` **again**, producing `foo\\\"bar` on edit!
  3. **Missing secret keys in `is_secret_env_key()`:** (`env_file.rs:29-45`) misses `APP_PREVIOUS_KEYS`, `*_SECRET_KEY`, `*_PASS`, `*_PWD`, `*_DSN`, `DB_URL`, `*_ACCESS_KEY` (only has `AWS_SECRET_ACCESS_KEY`), `*_CERT`, `*_PRIVATE_KEY` (only suffix `_PRIVATE_KEY`, OK).
  4. **Additional hardening note (`env_file.rs:473-504`):** `write_atomic_with_rollback()` uses a fixed temp name `.env.localdev.tmp` (race risk on concurrent writes outside lock) and ignores rollback errors (`let _ = fs::copy(backup_path, target);`). `read_env_bytes_safe()` uses `!env_path.exists()` before `is_reparse_point()`.
  5. **Duplicate keys:** `get_value()` returns the last occurrence (matching `vlucas/phpdotenv`), whereas `apply_edits()` updates **every** duplicate occurrence in place (lines 281–295) — subtle discrepancy worth documenting/testing.
- **Existing Tests:** Unit tests and M3 real MySQL `.env` update test pass for simple single-line `.env` files; zero tests for multiline quoted values, escaped `\"`/`\\` round-trip, `APP_PREVIOUS_KEYS`/`*_PASS`/`*_PWD`/`DB_URL`, or duplicate keys.
- **Recommended Fix:**
  - Upgrade `EnvDocument::parse()` to track open quoted values across lines (preserving exact raw multiline span as a single `EnvLine::Entry` so secrets stay masked and edits never leave orphaned tail lines).
  - Unescape on parse (or store raw vs unescaped consistently) so `format_env_value()` round-trips `\"` and `\\` without double-escaping.
  - Expand `is_secret_env_key()` to include `APP_PREVIOUS_KEYS`, `DB_URL`, `*_SECRET_KEY`, `*_PASS`, `*_PWD`, `*_DSN`, `*_ACCESS_KEY`.
  - Switch `.env.localdev.tmp` to a unique temp filename + `CREATE_NEW` + explicit rollback error reporting; check `symlink_metadata()` before `exists()`.
- **Complexity:** **M** | **Priority:** **P1 (Data Integrity + Secret Masking)**

---

### `HIGH-23` — Broken `Preview APP_KEY` / Empty `pendingEdits` Flow & Secret Unmasking UX
- **Classification:** **Confirmed — Severity Reassessed to Medium**
- **Current Severity:** **Medium** (reassessed from High — functional bug / silent no-op + minor secret-masking/draft-leak UX, no direct remote compromise or data destruction)
- **Locations:**
  - [src/features/projects/ProjectsContainer.tsx:269-274](./src/features/projects/ProjectsContainer.tsx#L269-L274)
  - [src/features/projects/ProjectDetailView.tsx:419-437, 480-496](./src/features/projects/ProjectDetailView.tsx#L419-L437)
  - [src/features/projects/ProjectEnvEditor.tsx:57, 101, 136, 189-197](./src/features/projects/ProjectEnvEditor.tsx#L57)
  - [src/features/projects/ProjectsPanel.tsx:125](./src/features/projects/ProjectsPanel.tsx#L125)
  - [src/test/Projects.test.tsx:319](./src/test/Projects.test.tsx#L319) *(existing test codifies the bug!)*
- **Verified Defects (All 4 Confirmed):**
  1. **Invisible preview:** Clicking **"Preview APP_KEY"** on the `artisan` tab (`ProjectDetailView.tsx:433`) calls `onPreviewKeyGenerate`, which sets `envPreview` in `ProjectsContainer.tsx:271` without switching `tab` to `"env"`. Because `envPreview` is rendered only inside `ProjectEnvEditor` on `tab === "env"` (`ProjectDetailView.tsx:480-496`), the user sees nothing happen.
  2. **Silent no-op apply:** Clicking **"Apply .env Changes"** (`ProjectEnvEditor.tsx:192-197`) sends `pendingEdits` (computed purely from local `drafts` + `newKey`/`newVal`) instead of the previewed edits. For `Preview APP_KEY` (or any externally supplied `preview`), `pendingEdits` is `[]` — literally asserted in `Projects.test.tsx:319`: `expect(onApply).toHaveBeenCalledWith("abc", [], true)`. Backend `apply_env_updates` sees zero edits and returns `applied_changes: 0`.
  3. **Typing unmasks secrets:** `ProjectEnvEditor.tsx:101` uses `type={entry.masked && !(entry.key in drafts) ? "password" : "text"}` — entering a single character flips the field to plaintext! And `newVal` (line 136) is always `type="text"`.
  4. **Cross-project stale state:** Neither `<ProjectDetailView>` (`ProjectsPanel.tsx:125`) nor `<ProjectEnvEditor>` (`ProjectDetailView.tsx:480`) has `key={summary.id}`, so `drafts`/`newKey`/`newVal`/`revealed`/`confirmChecked` persist when switching between projects.
- **Note on `Preview APP_KEY` Backend Semantics:** [crates/localdev-laravel/src/artisan.rs:187-196](./crates/localdev-laravel/src/artisan.rs#L187-L196) uses placeholder value `"base64:placeholder-generated-by-artisan"`! So **even if** `pendingEdits` weren't empty, `Preview APP_KEY` **must NOT** feed that placeholder string into `applyProjectEnvUpdate` — it is a read-only preview of `php artisan key:generate`, NOT an `.env` literal write! The UI should distinguish read-only previews (`previewMode: "key_generate"` → invoke `key:generate` action, or render directly on the Artisan tab) from literal `.env` draft edits!
- **Recommended Fix:**
  - Either render the `Preview APP_KEY` diff inline on the Artisan tab (read-only, noting the real key is generated by `php artisan key:generate`) **or** switch to `"env"` with a read-only preview banner — **never** wire the placeholder diff to `applyProjectEnvUpdate`!
  - Pass/track `previewEdits` alongside `envPreview` (snapshotted when "Preview Changes…" is clicked) so changing drafts after preview cannot desync the previewed diff from what gets applied, and reject apply if `previewEdits.length === 0`.
  - Keep secret inputs `type="password"` unless explicitly toggled via Reveal (`!revealed.includes(entry.key)`). Mask `newVal` when `newKey` looks secret.
  - Add `key={summary.id}` on `<ProjectDetailView>` (and reset preview/drafts cleanly on cancel/project switch/API error).
  - Fix `Projects.test.tsx:319` to assert real previewed edits (never `[]`).
- **Complexity:** **S–M** | **Priority:** **P2 (Correctness / UX)**

---

## 5. Cross-Finding Dependencies & Safe Grouping

| Group | Findings | Rationale |
| :--- | :--- | :--- |
| **Group A — Core Safety & Redaction (Independent, Fast)** | `HIGH-8`, `HIGH-10` | Both live inside `crates/localdev-core/` (`db.rs`, `redaction.rs`, `logging.rs`). High impact, zero cross-crate API breakage. |
| **Group B — Windows Handle-Bound Import Verification** | `HIGH-11` | Shared copy-once-to-staging + `FILE_FLAG_OPEN_REPARSE_POINT` helper in `localdev-runtime` (reused by `localdev-composer` and `localdev-php`). |
| **Group C — Apache/FastCGI Hardening** | `HIGH-12` | Confined to `localdev-apache` + `projects_ipc.rs:445`; requires live Apache 2.4.71 HTTP verification suite. |
| **Group D — MySQL Security & Recovery** | `HIGH-14`, `HIGH-15`, `HIGH-9` | All touch `localdev-mysql` / `mysql_instances`. `HIGH-15` benefits from `HIGH-14`'s `@@datadir` + pinned-TLS preflight helper! Do `HIGH-14` before `HIGH-15`. `HIGH-9` is tiny and independent. |
| **Group E — Laravel `.env`, Composer & UI Consistency** | `HIGH-17`, `HIGH-23`, `HIGH-13` | `HIGH-17` and `HIGH-23` share the `.env` editor contract (`preview_key_generate_env_diff` / masking / multiline). Do `HIGH-17` before `HIGH-23`. `HIGH-13` is isolated to `localdev-composer`. |

---

## 6. Prioritized Remediation Sequence

1. **Batch 1 — Data-Loss & Secret-Leakage Blockers (P0):** `HIGH-8` (atomic SQLite backup) + `HIGH-10` (redaction overhaul + line-buffered `RedactingWriter`).
2. **Batch 2 — Import TOCTOU & Apache Disclosure (P0):** `HIGH-11` (copy-once-to-staging + reparse guards) + `HIGH-12` (case-insensitive `.env`/`.user.ini`/NTFS/FastCGI/Override/symlink hardening + live HTTP tests).
3. **Batch 3 — MySQL Security & Backup Integrity (P0):** `HIGH-14` (enforce `is_loopback()`, pinned TLS, `@@datadir` check) → `HIGH-15` (fatal `sync_all`, mandatory pre-restore backup default, timeouts, cancel, ACLs, bounded stderr).
4. **Batch 4 — `.env` Integrity & Remaining Medium/Low Items (P1–P2):** `HIGH-17` (multiline `.env`, unescape round-trip, secret keys, unique `.tmp`) → `HIGH-23` (`Preview APP_KEY` / `previewEdits` / masking / `key={summary.id}`) → `HIGH-13` (decouple `COMPOSER_HOME/config.json`) → `HIGH-9` (`MysqlInstanceDbRow` fields).

---

## 7. Cross-Cutting Regression Risk Analysis

| Area | Potential Regression Risk | Mitigation |
| :--- | :--- | :--- |
| **Phase 2 Process Supervision** | Minimal; `HIGH-9` must not alter `list_mysql_process_identities()` semantics used by `orchestrator.rs`. | Keep `*_tx` identity functions and `orchestrator.rs` recovery tests green. |
| **Phase 3 Runtime Management** | `HIGH-11` staging copy adds temporary disk usage (up to 1× archive size during import). | Delete staged copy immediately after extraction/failure; check disk space. |
| **Phase 3E MySQL** | `HIGH-14` pinned TLS could fail if a MySQL instance lacks `ca.pem` or rotates certs; `HIGH-15` mandatory pre-restore backup adds time/space. | Test against real MySQL 8.4.3 instance; check `ca.pem` / `server-cert.pem` generation behavior. |
| **Phase 3F Cross-Service** | `HIGH-12` changing `AllowOverride` or `+FollowSymLinks` can break Laravel `public/.htaccess` routing or `public/storage` symlinks! | Run live Apache 2.4.71 HTTP tests with a real Laravel `public/.htaccess` front controller + `storage:link` directory! |
| **Phase 4 Elevated Helper & Domains** | Zero direct code touch; `HIGH-10` benefits helper error logging indirectly. | Preserve Option B Named Pipe IPC and `HIGH-4` tests intact. |
| **Phase 5 Laravel Projects** | `HIGH-17` multiline `.env` parser & `HIGH-23` UI state changes affect `project_env_*` and `project_artisan_preview_key_generate`. | Test CRLF/LF, single/double quotes, multiline, escaped chars, comments, trailing newline, and real `key:generate` preview. |
| **Phase 6 IPC & Security** | `HIGH-10` changes log formatting output; `HIGH-15` changes `mysql_restore_backup` default behavior (must keep TS/Rust IPC contract synced). | Update `src/types/ipc.ts` & `src/api/client.ts` atomically with Rust DTO changes. |
| **Phase 7 Installer & Release** | `HIGH-8` directly protects Phase 7 M4 upgrade migrations (`metadata.sqlite.v<N>.bak`); `HIGH-11` supports M3 runtime provisioning. | Keep `metadata.sqlite.v<N>.bak` filename convention intact. |

*(Related observations noted without expanding scope: `localdev-laravel/src/artisan.rs:187` placeholder `APP_KEY` interaction with `HIGH-23`; `localdev-laravel/src/env_file.rs:478` fixed `.env.localdev.tmp` name; `localdev-php/src/ca_bundle.rs:285` silent `let _ = fs::copy` rollback; `localdev-mysql/src/connection.rs:90` non-volatile `.fill(0)`.)*

---

## 8. Windows-Specific Verification Requirements

1. **NTFS case-insensitivity & ADS (`HIGH-12`):** Live Apache 2.4.71 HTTP requests for `/.ENV`, `/.Env.local`, `/.env.`, `/.env `, `/.env::$DATA`, `/.user.ini`, `/index.php.`, `/index.php `, `/index.php::$DATA`, `.php8`, `.PHP`, and `.htaccess` attempting override.
2. **NTFS symlinks & junctions (`HIGH-8`, `HIGH-11`, `HIGH-12`, `HIGH-15`, `HIGH-17`):** Real `mklink /J` junction tests (no Admin required) + Developer-Mode/VM dangling file-symlink tests (`mklink`) for archive sources, `staging_dir`, `metadata.sqlite.v<N>.bak`, `.env`, and backup targets.
3. **File locking & sharing (`HIGH-8`, `HIGH-15`):** Attempt `backup_to` and `create_mysql_backup` against read-only / locked target and low-space scenario; confirm existing backups remain intact.
4. **Laravel `public/storage` compatibility (`HIGH-12`):** Confirm symlink/junction inside `public/` works without exposing `../.env`.
5. **Real MySQL 8.4.3 TLS & backup/restore (`HIGH-14`, `HIGH-15`):** Verify connection succeeds against genuine managed `datadir` (`ca.pem` / `server-cert.pem` without SAN `127.0.0.1`), fails against rogue self-signed listener, refuses non-loopback `bind_address`, and handles mid-way restore failure cleanly.
6. **Real Composer CLI (`HIGH-13`):** Verify `composer config --list` actually reflects `preferred-install` and `cache-files-ttl`, and preserves unknown keys added to `COMPOSER_HOME/config.json`.
7. **Carry-forward VM gates (unchanged, still NOT RUN):** `M2-SEC-3` (`OQ-4.4` + cross-user OTS UAC), `HIGH4-R3` (dangling symlink), `M2-SEC-6` live 2-user `C1` & cross-host `C2`.

---

## 9. Remaining Uncertainties

1. **`HIGH-12` Apache 2.4.71 on Windows normalization:** Exact runtime behavior of Apache 2.4.71 VS18 for `/.env::$DATA`, trailing dot/space, and `SymLinksIfOwnerMatch` with NTFS junctions must be verified via live HTTP tests (cannot be proven statically).
2. **`HIGH-14` `mysql_async` + `rustls` custom cert pinning:** Exact API surface of `mysql_async 0.37` `SslOpts` for verifying a SAN-less MySQL 8.4 self-signed cert (without disabling verification) needs validation against the pinned crate version during implementation.
3. **`HIGH-15` atomic restore on Windows MySQL 8.4:** `RENAME TABLE` works across databases in MySQL on the same filesystem for non-trigger tables, but triggers/routines/foreign keys complicate generic staging-DB swap — needs careful design during remediation.
4. **`HIGH-8` SQLite `VACUUM INTO` temp cleanup on Windows:** Verify SQLite releases file handle immediately before `MoveFileExW` atomic replace.

---

## 10. Verification Executed in M0.1 (Read-Only)

| Check | Status | Result |
| :--- | :---: | :--- |
| `npm run typecheck` | **PASS** | `tsc --noEmit`, exit `0` |
| `npm test` | **PASS** | **18 passed** (`Projects.test.tsx`: 6, `App.test.tsx`: 12; `4.72s`) |
| Rust workspace baseline | **Unchanged** | Zero Rust files modified since M0 (`d79a0e9`) verified: `fmt` 0, `clippy` 0, `199 passed, 0 failed, 1 ignored` (`OQ-4.4`) |
| Real Windows `hosts` integrity | **PASS** | `880` bytes, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched) |
| Gated UAC / live VM tests | **NOT RUN** | Strictly prohibited in M0.1 |

---

## 11. Should Packaging Work Proceed? Recommended Next Milestone

- **Public distribution / beta installer:** **NO** — 7 Confirmed HIGH findings (`HIGH-8`, `HIGH-10`, `HIGH-11`, `HIGH-12`, `HIGH-14`, `HIGH-15`, `HIGH-17`) remain open, in addition to `M2-SEC-3`.
- **Internal Phase 7 M1 packaging work:** Only if you explicitly choose parallel execution (`OD-7.9` Option 2). Otherwise, **recommended next milestone:**
  - **Phase 6R-1 (Batch 1 — P0 Core):** Remediate **`HIGH-8`** and **`HIGH-10`**, with targeted regression tests and independent review — smallest, cleanest, zero-regression-risk start closing both SQLite backup data loss and JSON-log secret leakage immediately.
  - Followed by **Batch 2 (`HIGH-11`, `HIGH-12`)**, **Batch 3 (`HIGH-14`, `HIGH-15`)**, and **Batch 4 (`HIGH-17`, `HIGH-23`, `HIGH-13`, `HIGH-9`)**, *then* Phase 7 M1+ (or in parallel if you prefer).

**STOP:** Phase 7 M0.1 reassessment is complete. Zero source code modified. Awaiting your review and explicit authorization before starting any remediation or Phase 7 M1.
