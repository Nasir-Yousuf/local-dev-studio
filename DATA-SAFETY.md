# LocalDev Studio — Data Safety & Recovery Strategy

**Document Status:** Draft v1.0 (Initial Planning Phase — Pending Review)  
**Date:** 2026-12-28

> **Core Guarantee:** LocalDev Studio treats a developer's source code and database data as **irreplaceable**. No bug, failed upgrade, uninstallation, runtime switch, config typo, or crash recovery step may silently destroy user data.

---

## 1. Mandatory Data-Safety Invariants

Every invariant below maps directly to an architectural guard enforced in Rust:

| # | Mandatory Rule | Enforced Mechanism |
| :--- | :--- | :--- |
| 1 | Never automatically delete an existing project | `project_unregister` only removes the row from SQLite `projects`. There is **no** "delete project directory on disk" code path in v1.0. |
| 2 | Never overwrite an existing MySQL data directory | `mysql_init_instance` checks target path does not exist or is strictly empty (0 entries) AND has no marker file. Aborts with hard error otherwise. |
| 3 | Never automatically reinitialize an existing database | Initialization is an explicit one-time action only. Startup/repair logic **never** calls `mysqld --initialize*`. |
| 4 | Never force-kill MySQL during normal shutdown | `Stop` uses `mysqladmin shutdown` and waits up to 60 s (configurable). No `TerminateProcess` and no `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` on `mysqld.exe`. |
| 5 | Never expose database passwords in logs | Windows Credential Manager + owner-only temp `--defaults-extra-file` + centralized log redaction. |
| 6 | Never overwrite existing config without safeguards | Timestamped backup → write temp file → flush/fsync → validate (`httpd -t` / `php -v`) → atomic replace → rollback on failure. |
| 7 | Never remove projects or DB data during upgrades/uninstalls | Physical separation into `<DataRoot>` (default `C:\LocalDev\`), outside NSIS install dir and outside `%LOCALAPPDATA%\<bundle-id>\`. |
| 8 | Separate runtimes, app files, projects, DB data, configs, backups | Enforced directory contract (Section 2). |
| 9 | Ask confirmation before modifying Windows `hosts` file | Mandatory before/after diff preview modal + explicit user approval + UAC prompt. |
| 10 | Handle admin privileges securely | Main app runs unelevated; only `localdev-helper.exe` elevates for single-purpose `hosts` edit. |

---

## 2. Physical Separation of Files

```text
%LOCALAPPDATA%\Programs\LocalDev Studio\   <-- App binaries ONLY (replaced on upgrade, removed on uninstall)
%LOCALAPPDATA%\LocalDevStudio\             <-- SQLite metadata + UI state (migrated on upgrade; safe to lose)

C:\LocalDev\  (<DataRoot>, user-chosen)    <-- NEVER TOUCHED BY INSTALLER OR UNINSTALLER
├── runtimes\                              <-- Immutable extracted runtime versions
│   ├── php\<version-id>\
│   ├── apache\<version-id>\
│   ├── mysql\<version-id>\
│   ├── composer\
│   └── ca\
├── data\                                  <-- Persistent stateful database files
│   └── mysql\<instance-id>\
│       ├── .localdev-instance.json        <-- Ownership marker (instance ID, mysql version, created_at)
│       └── ... (InnoDB files)
├── config\                                <-- User-customizable & generated configs
│   ├── php\<version-id>\php.ini
│   ├── apache\
│   │   ├── httpd.conf                     <-- Managed base template
│   │   ├── vhosts\*.conf                  <-- Managed per-project VirtualHosts
│   │   └── custom\*.conf                  <-- User-owned overrides (NEVER overwritten!)
│   └── mysql\<instance-id>\my.ini
├── backups\                               <-- Timestamped safety backups
│   ├── mysql\<instance-id>\
│   ├── config\
│   └── hosts\
├── logs\                                  <-- Rotating diagnostic logs
│   ├── app\
│   ├── apache\
│   ├── mysql\
│   ├── php\
│   └── tasks\
├── cache\                                 <-- Ephemeral staging & downloads (safe to clean)
│   ├── downloads\
│   ├── staging\
│   └── ipc\                               <-- Short-lived owner-only .cnf & helper requests
└── projects\                              <-- Default folder for new Laravel projects
```

### Why This Layout Protects Against Uninstall Mistakes
Tauri 2's NSIS uninstaller exposes an optional checkbox: *"Delete the application data"*. If checked, NSIS deletes `$LOCALAPPDATA\<bundle-id>` and `$APPDATA\<bundle-id>`. Because **`<DataRoot>` (`C:\LocalDev\`) is completely outside AppData**, even a full uninstall with that checkbox ticked leaves every database, runtime, config, backup, and Laravel project **100% intact**.

Additionally, our custom NSIS uninstaller hook will display a clear notice confirming: *"Your projects, databases, configs, and backups in `<DataRoot>` will NOT be deleted."*

---

## 3. MySQL Data Directory Protection

### 3.1 Ownership & Safety Marker
Every LocalDev-initialized data directory contains `.localdev-instance.json`:
```json
{
  "schema": 1,
  "instance_id": "mysql-8.4-default",
  "mysql_series": "8.4",
  "mysql_version": "8.4.x",
  "created_at": "2026-12-28T00:00:00Z",
  "initialized_by": "LocalDev Studio"
}
```
Before **any** MySQL start or maintenance operation:
1. Verify `datadir` exists and is readable/writable by the current user.
2. Verify `datadir` version matches the selected `mysqld.exe` major/LTS series:
   - **Never** automatically start MySQL 9.7 against a 8.4 data directory (or 8.4 against an 8.0 data directory) without explicit user confirmation **and** a verified full logical backup!
   - Enforce Oracle's **stepping-stone rule** (8.0 → 8.4 → 9.7; never skip an LTS generation).
3. Verify no *other* `mysqld.exe` process currently holds locks on the same `datadir` (`ibdata1` / `ib_logfile*` / PID file).
4. After TCP/pipe connection, execute `SELECT @@datadir, @@version` to confirm we connected to *our* instance and not a foreign MySQL server listening on the same port.

### 3.2 Initialization Guard
`mysql_init_instance` refuses to proceed unless **all** pass:
- Target `datadir` does not exist, OR exists with **strictly zero entries** (including hidden files).
- No `.localdev-instance.json`, no `ibdata1`, no `mysql/` subdirectory present.
- Sufficient free disk space (>= 2 GB recommended minimum).
- User explicitly confirmed creation of the new instance.

### 3.3 Graceful Shutdown & Escalation Policy
1. Stop accepting/draining active Laravel dev servers (optional/prompted) and Apache first during "Stop All".
2. Execute `mysqladmin.exe --defaults-extra-file=<tmp> shutdown`.
3. Poll process exit + port release every 500 ms for up to **60 s** (configurable up to 180 s).
4. Emit status updates (`Flushing InnoDB buffers... Xs elapsed`) while tailing the last lines of `mysqld.err`.
5. If still exiting cleanly after timeout: transition to `StopTimeout`. **Do not auto-kill.** Offer the user:
   - **"Keep Waiting"** (default recommended)
   - **"Inspect Error Log"**
   - **"Advanced: Force Terminate (Risk of InnoDB recovery)"** — separate dialog requiring explicit acknowledgement of risks, never triggered automatically.

---

## 4. Configuration File Safeguards

Applies to `php.ini`, `my.ini`, `httpd.conf`, `vhosts/*.conf`, and Laravel `.env`:

1. **Pre-Write Backup:** Copy existing file to `<DataRoot>\backups\config\<kind>\<filename>.<YYYYMMDD-HHMMSS>.bak` (retain last 20 backups per file).
2. **Preserve User Edits:**
   - **`.env` & `php.ini`:** Line-preserving structured editing — keep comments, blank lines, and unknown custom keys untouched.
   - **Apache:** Keep LocalDev-generated files in `httpd.conf` / `vhosts/` and include a dedicated `custom/*.conf` directory that LocalDev **never** overwrites.
   - **`my.ini`:** Preserve unknown user lines outside managed keys.
3. **Atomic Replace:** Write new contents to a sibling temp file (`<file>.localdev.tmp`), `sync_all()` to disk, validate, then replace target atomically (`MoveFileExW` with `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH` or `persist()`).
4. **Post-Write Validation & Auto-Rollback:**
   - Apache: run `httpd.exe -t -f <conf>`. If exit != 0, **immediately restore previous file** and surface the exact error line.
   - PHP: run `php.exe -n -c <new_ini> -m` (or `php.exe -c <new_ini> -v` + check STDERR for startup DLL errors). Roll back on fatal parse/startup failure.
   - MySQL: run `mysqld.exe --defaults-file=<new_my_ini> --validate-config` (supported in MySQL 8.4+!). Roll back on validation error.

---

## 5. Windows `hosts` File Safety

1. **Managed Marker Block:**
   ```text
   # >>> LocalDev Studio Managed Start (do not edit inside this block)
   127.0.0.1 myapp.test
   # <<< LocalDev Studio Managed End
   ```
2. Everything **outside** these markers is treated as sacred user data and preserved byte-for-byte (including existing comments, tabs, encodings, and CRLF/LF line endings).
3. If malformed/unmatched markers are detected: **refuse to modify**, explain the issue, and offer manual inspection + backup location.
4. Before every apply:
   - Display exact before/after diff in the UI and require user confirmation.
   - Back up original `hosts` to `<DataRoot>\backups\hosts\hosts.<timestamp>.bak` (retain last 30).
   - Apply atomically inside `localdev-helper.exe` and verify the written file parses cleanly.
   - Provide one-click **"Restore Previous Hosts Backup"** recovery (also via `localdev-helper.exe` with diff confirmation).

---

## 6. Database Backup & Restore Design

### 6.1 Logical Backup (`mysqldump`)
- Default flags for InnoDB safety and consistency:
  ```text
  --defaults-extra-file=<tmp>
  --single-transaction
  --quick
  --routines
  --triggers
  --events
  --hex-blob
  --default-character-set=utf8mb4
  --set-gtid-purged=OFF
  --databases <db_name>
  ```
- Stream output to `<DataRoot>\backups\mysql\<instance-id>\<db_name>-<timestamp>.sql.tmp` (or `.sql.gz.tmp` if compressed).
- Verify `mysqldump` exit code `0` AND stderr clean AND non-empty dump containing completion marker (`-- Dump completed on ...`).
- Compute SHA-256, rename `.tmp` → final filename, record metadata row in SQLite `backups`.
- Never leave a half-written file looking like a valid backup!

### 6.2 Safe Restore
1. Require user selection of target DB and explicit warning that existing tables in `<db_name>` may be replaced.
2. Verify backup file SHA-256 matches catalog record (warn/block if corrupted!).
3. If target database already exists and has tables, **automatically create a pre-restore safety backup first** (cannot be skipped silently; user must explicitly override if disk space is limited).
4. Stream backup into `mysql.exe --defaults-extra-file=<tmp>` with real-time progress and task log.
5. Verify completion and run quick table count check.

---

## 7. Project Directory Safety

- **Create Laravel Project:** Refuse to run `composer create-project` into a non-empty folder. Always verify folder is new or empty first.
- **Import Existing Project:** Read-only scan (`composer.json`, `artisan`, `.env` presence). Never auto-modify `.env`, `composer.json`, or run migrations on import.
- **Unregister Project:** Only deletes metadata row from SQLite (and optionally offers to remove its managed Apache VirtualHost & `hosts` entry after confirmation). Project folder and database remain untouched.

---

## 8. Upgrade & Crash Recovery Playbooks

### 8.1 Application Upgrade (`vX.Y` → `vX.(Y+1)`)
1. NSIS closes running UI cleanly (prompting user to stop Apache/MySQL first).
2. Replaces files in `%LOCALAPPDATA%\Programs\LocalDev Studio\` only.
3. On first launch of new version:
   - **Auto-backup `metadata.sqlite`** using SQLite's online backup (`VACUUM INTO`) into `metadata.sqlite.v<old>.bak` **before** running any schema migrations.
   - Run additive, transactional migrations inside SQLite.
   - Scan `<DataRoot>` and re-attach to any still-running supervised processes (verifying PID + start time + exe path).
   - Never silently rewrite `php.ini`, `my.ini`, or user `custom/*.conf`.

### 8.2 Unexpected Crash / Power Loss Recovery
1. Next launch detects stale PIDs / unclean `last_clean_stop` flags.
2. Sweeps orphaned temp files in `<DataRoot>\cache\ipc\` and `<DataRoot>\cache\staging\`.
3. For **Apache**: checks for stale `httpd.pid` / orphaned `php-cgi.exe` processes owned by LocalDev's binary path and offers clean stop/restart.
4. For **MySQL**:
   - Inspects tail of `mysqld.err` for InnoDB recovery messages.
   - Never deletes `ibdata1`, `ib_logfile*`, or `#innodb_redo/*`!
   - Starts `mysqld.exe` normally so InnoDB executes its built-in automatic crash recovery while displaying live progress from `mysqld.err`.
   - If InnoDB refuses to recover, stops safely, surfaces the exact error log, preserves the `datadir` intact, and points the user to backup/manual recovery guidance (never attempts destructive `innodb_force_recovery` automatically!).

### 8.3 SQLite Metadata Reconstruction
If `%LOCALAPPDATA%\LocalDevStudio\metadata.sqlite` is ever lost or corrupted, `<DataRoot>` remains completely self-describing (version folders, `.localdev-instance.json` markers, `vhosts/*.conf`, `backups/`). A planned **"Rescan Data Root"** utility can rediscover runtimes, MySQL instances, and backups without data loss.
