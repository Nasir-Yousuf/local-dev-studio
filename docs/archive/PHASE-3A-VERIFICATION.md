# Phase 3A Verification Report — Runtime Infrastructure & Secure Import System

**Date:** 2026-12-28  
**Branch:** `main`  
**Toolchain:** `stable-x86_64-pc-windows-msvc` (`rustc 1.99.1`), Visual Studio Community 2026 (`14.52.37025`), Windows 11 SDK (`10.0.26100.0`)  
**Phase 3A Status:** **COMPLETE & VERIFIED — Pending Approval for Phase 3B**

---

## 1. Implemented Functionality

### SQLite Migration V2 (`crates/localdev-core/src/db.rs`)
- Automatic pre-migration online snapshot (`VACUUM INTO` → `metadata.sqlite.v1.bak`).
- Adds `metadata_json`, `install_status`, `verification_status`, and `arch` to `runtimes` while preserving existing settings/rows.
- Added `upsert_runtime`, `list_runtimes`, `get_runtime`, `is_runtime_referenced`, and `delete_runtime`.

### `crates/localdev-runtime` (Reusable Runtime Infrastructure)
- **Structured Models (`model.rs`):** `RuntimeKind` (`php`, `apache`, `mysql`, `composer`), `RuntimeArch`, `DistributionSource`, `InstallStatus`, `VerificationStatus`, `ChecksumInfo`, `SignatureInfo`, `RuntimeMetadata`, `OfficialVendorGuide`, `DetectedArchive`, strict ID/version validators.
- **Magic-Byte & Integrity Verification (`verify.rs`):**
  - `validate_archive_magic()` checks real ZIP (`PK\x03\x04`/`05\x06`/`07\x08`) and PHAR (`__HALT_COMPILER()`) bytes — never trusts file extensions alone.
  - Streaming cancellable `SHA-256` and `SHA-384` hashing (`compute_file_hash`, `verify_archive_checksum`) with constant-time hex compare.
  - Honest detached signature inspection (`inspect_signature_file` for `.asc`/`.sig`) — **never fakes verification**: reports `SignatureUnavailable` until embedded OpenPGP/OpenSSL verification with pinned vendor keys is added.
- **Hardened Archive Extraction (`extract.rs`):**
  - Blocks Zip Slip / `..`, absolute paths (`/`, `\`), UNC paths (`\\`), drive letters & NTFS Alternate Data Streams (`:`), null bytes, trailing dots/spaces, and Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`..`9`, `LPT1`..`9`).
  - Blocks symlinks (`is_symlink()` + Unix `S_IFLNK`) and special Unix file types (FIFOs, sockets, char/block devices).
  - Blocks case-insensitive duplicate files and file-vs-directory collisions (NTFS safety).
  - Enforces file count (`15,000`), single-file size (`512 MiB`), total extracted bytes (`2 GiB`), and compression-ratio bomb protection (`100:1` after 1 MiB) on **actual decompressed bytes read**, never trusting central-directory size headers alone.
  - Cooperative cancellation checked per entry and every 64 KB chunk.
  - Writes strictly inside `<DataRoot>\cache\staging\<uuid>\` using `StoragePaths::ensure_within`.
- **Registry, Guided Import, Recovery & Safe Removal (`registry.rs`):**
  - `official_vendor_guides()` with verified official URLs (`windows.php.net`, `apachelounge.com/download/`, `dev.mysql.com/downloads/mysql/`, `getcomposer.org/download/`) — zero scraping or hotlinking.
  - `detect_downloaded_archives()` read-only scan of `%USERPROFILE%\Downloads`.
  - `import_runtime_archive()`: validates ID/version, rejects existing destination (never overwrites), verifies magic bytes & checksum (refuses `Unverified` unless `allow_unverified = true`; **always** rejects `ChecksumMismatch` even with `allow_unverified = true`), extracts to staging, checks required marker files (**never executes imported binaries**), writes `.localdev-runtime.json`, atomically promotes via same-volume `rename()`, persists in SQLite.
  - `recover_interrupted_imports()`: cleans orphaned staging directories and marks stuck SQLite `staging` rows as `Interrupted`.
  - `discover_runtimes_from_disk()`: rebuilds SQLite registry from `.localdev-runtime.json` markers if metadata DB is lost.
  - `validate_runtime_installation()`: checks disk presence, boundary, and ownership marker without executing binaries.
  - `remove_managed_runtime()`: refuses external runtimes, unowned directories lacking `.localdev-runtime.json`, paths outside `<DataRoot>\runtimes\<kind>\`, and runtimes still referenced by projects/vhosts/MySQL instances.

### Tauri 2 IPC & React Runtime Manager UI
- Added `tauri-plugin-dialog` (`dialog:allow-open` only — zero wildcard `fs` permissions!).
- Typed IPC commands: `runtime_get_vendor_guides`, `runtime_list`, `runtime_detect_downloads`, `runtime_import_archive` (runs on `spawn_blocking`), `runtime_validate`, `runtime_remove`, `runtime_recover_interrupted`, `runtime_discover_from_disk`.
- Added compact **Runtimes** tab ([RuntimeManagerPanel.tsx](file:///d:/local-dev/src/features/runtimes/RuntimeManagerPanel.tsx)) matching the existing Laragon-inspired layout with official vendor links (gated by `ConfirmDialog` + URL allow-list), detected Downloads picker, native archive browser, explicit unverified opt-in checkbox, expandable runtime metadata details, Validate, Remove (confirmation-gated), Recover Staging, and Rescan Disk.

---

## 2. Verification Results

| Check | Result | Details |
| :--- | :--- | :--- |
| `cargo test --workspace` (MSVC) | **PASS** | **61/61 passed** |
| — `localdev-core` unit tests | **PASS** | 18/18 (includes real V1 → V2 SQLite migration + backup) |
| — `localdev-win` unit & Win32 tests | **PASS** | 10/10 |
| — `localdev-process` unit tests | **PASS** | 9/9 |
| — `localdev-process` real-child integration | **PASS** | 11/11 |
| — `localdev-runtime` unit tests | **PASS** | 3/3 (SHA-256/mismatch/unverified, magic bytes, honest `.asc` inspection) |
| — `localdev-runtime` real-archive integration (`tests/runtime_import.rs`) | **PASS** | **10/10 in 0.22 s** |
| `cargo clippy --workspace --all-targets -- -D warnings` | **PASS** | **0 warnings** |
| `npm run typecheck` | **PASS** | 0 errors |
| `npm test` (Vitest `v5.1.2`) | **PASS** | 5/5 passed |
| `npm run build` (Vite `v6.4.6`) | **PASS** | `dist/assets/index-*.js` 272.23 kB, CSS 22.84 kB |

### Real Archive Scenarios Verified (`tests/runtime_import.rs`)
1. Valid ZIP import with SHA-256 verification, marker creation, validation, duplicate-ID refusal preserving existing install, and safe removal.
2. Valid PHAR import with `__HALT_COMPILER()` stub and SHA-384 verification.
3. Missing checksum refused unless `allow_unverified = true`; **checksum mismatch always refused even when `allow_unverified = true`**.
4. Non-ZIP file disguised as `.zip` rejected via magic bytes.
5. Zip Slip (`../`, `sub/../../`), absolute `/`, drive letter `C:/`, NTFS ADS (`:`), Windows reserved device (`CON.txt`), real POSIX symlink (`writer.add_symlink`), and case-insensitive duplicate (`Readme.txt`/`readme.txt`) all blocked as `SecurityViolation`.
6. Ratio zip-bomb (2 MiB zeros), max-files limit, and max-total-bytes limit all blocked as `LimitExceeded`.
7. Cancelled token aborts cleanly with zero staging or DB residue.
8. Interrupted import recovery cleans orphaned staging dir + marks DB row `Interrupted`; disk rediscovery rebuilds metadata into a fresh SQLite DB.
9. Removal refuses external runtimes (`ExternalDetected`) and managed dirs lacking `.localdev-runtime.json`.
10. Read-only Downloads scan matches PHP/MySQL/Composer filenames and detects adjacent `.asc` signature.

---

## 3. Git Commits (Phase 3A)

- `ccbd159` `feat: add SQLite migration V2 for full runtime metadata`
- `66f6a8a` `feat: add localdev-runtime models, vendor guides, and verifier`
- `025bdfa` `feat: implement hardened Zip extraction with bomb and traversal guards`
- `e6ffccb` `feat: implement runtime registry, recovery, and guided import pipeline`
- `532d3ec` `test: add real archive security and runtime import integration tests`
- `81f4b6f` `feat: wire runtime manager IPC and compact Runtime Manager UI`
- *(Docs commit follows immediately)*

---

## 4. Known Limitations & Remaining for Later Sub-Phases

1. **Cryptographic Signature Verification Not Yet Enabled:** `.asc` (PGP) and `.sig` (OpenSSL) files are detected and header-checked, and honestly reported as `SignatureUnavailable` until a pure-Rust verifier (e.g. `pgp` / OpenSSL) with pinned vendor public keys is wired alongside MySQL/Apache/Composer managers (Phases 3C–3E).
2. **In-Flight IPC Import Cancellation Button:** `CancellationToken` is fully supported and tested inside `localdev-runtime`; exposing an IPC `runtime_cancel_import(request_id)` button with progress events is a clean UX enhancement once real multi-100 MB MySQL ZIPs are imported in Phase 3E.
3. **No Runtime Managers Yet (Strict Phase 3A Scope):** PHP, MySQL, Apache, and Composer managers and CA bundle provisioning are intentionally deferred to Phases 3B–3E. Zero external binaries were downloaded or installed.

**Stopped here — waiting for approval before beginning Phase 3B (`localdev-php`).**
