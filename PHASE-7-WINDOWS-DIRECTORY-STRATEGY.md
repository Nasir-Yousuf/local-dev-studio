# LocalDev Studio — Phase 7 Windows Directory & Preservation Strategy

**Date:** 2026-12-29  
**Baseline:** Verified against `crates/localdev-core/src/paths.rs` (`StoragePaths`) and `src-tauri/tauri.conf.json` (`installMode: "currentUser"`).

> **Core Invariant:** Application binaries, replaceable app metadata, and irreplaceable developer data live in **three physically separate roots**. Replacing or uninstalling the application **must never** silently modify or delete `<DataRoot>`.

---

## 1. Three-Root Architecture

```text
┌─────────────────────────────────────────────────────────────────────────┐
│ ROOT 1: Application Installation Directory (INSTALLER-OWNED)            │
│ %LOCALAPPDATA%\Programs\LocalDev Studio\                                │
│   ├── localdev-studio.exe          (main Tauri desktop binary, signed)  │
│   ├── localdev-helper.exe          (elevated hosts helper, signed)      │
│   └── uninstall.exe                (NSIS uninstaller)                   │
│ Upgrade: Replaced cleanly.  Uninstall: Deleted cleanly.                 │
│ NEVER stores projects, databases, configs, runtimes, or secrets.        │
└─────────────────────────────────────────────────────────────────────────┘

┌─────────────────────────────────────────────────────────────────────────┐
│ ROOT 2: Application Metadata Directory (APP-OWNED, REPLACEABLE)         │
│ %LOCALAPPDATA%\LocalDevStudio\                                          │
│   ├── metadata.sqlite              (WAL mode, schema V5)                │
│   ├── metadata.sqlite.v<N>.bak     (VACUUM INTO pre-migration backups)  │
│   └── WebView2 cache (EBWebView\)  (created under bundle identifier)    │
│ Upgrade: Backed up & migrated.                                          │
│ Uninstall: Preserved by default; OPTIONAL unchecked checkbox deletes    │
│            ONLY this directory (NEVER touches Root 3!).                 │
│ Note: Rename bundle id to com.localdevstudio.desktop before beta so     │
│       AppData paths remain stable forever.                              │
└─────────────────────────────────────────────────────────────────────────┘

┌─────────────────────────────────────────────────────────────────────────┐
│ ROOT 3: Persistent Data Root (USER-OWNED, SACRED)                       │
│ Default: C:\LocalDev\   (user-selectable, e.g., D:\Dev\LocalDev\)       │
│   ├── .localdev-root.json          (PROPOSED Phase 7 discovery marker)  │
│   ├── runtimes\                    (immutable verified imports)         │
│   │   ├── php\<version-id>\                                             │
│   │   ├── apache\<version-id>\                                          │
│   │   ├── mysql\<version-id>\                                           │
│   │   ├── composer\                                                     │
│   │   └── ca\cacert.pem                                                 │
│   ├── data\mysql\<instance-id>\    (.localdev-instance.json + InnoDB)   │
│   ├── config\                                                           │
│   │   ├── php\<version-id>\php.ini                                      │
│   │   ├── apache\{httpd.conf, fcgid.conf, vhosts\, custom\}             │
│   │   ├── mysql\<instance-id>\my.ini                                    │
│   │   └── composer\                (split LocalDev cfg vs COMPOSER_HOME)│
│   ├── www\                         (default Apache docroot / health)    │
│   ├── projects\                    (new Laravel apps: projects\<app>\)  │
│   ├── backups\                                                          │
│   │   ├── mysql\<instance-id>\     (logical dumps + SHA-256)            │
│   │   ├── config\                  (php.ini, my.ini, httpd, .env baks)  │
│   │   └── hosts\                   (timestamped hosts backups)          │
│   ├── logs\{app, apache, mysql, php, tasks}\                            │
│   └── cache\{downloads, staging, ipc, apache, composer}\                │
│ Upgrade: NEVER replaced or deleted.                                     │
│ Uninstall: NEVER deleted — not even when metadata checkbox is ticked.   │
└─────────────────────────────────────────────────────────────────────────┘
```

*(Secrets such as MySQL root passwords and project DB passwords live in **Windows Credential Manager** under `LocalDevStudio/...` — never in SQLite, Root 1, or logs.)*

---

## 2. Ownership, Upgrade & Uninstall Matrix

| Path / Component | Owner | Created By | Upgrade Behavior | Default Uninstall | Optional Metadata Delete |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `%LOCALAPPDATA%\Programs\LocalDev Studio\` | Installer | NSIS | Replaced (`helper` + `studio`) | **Deleted** | **Deleted** |
| Start Menu / Desktop shortcuts & ARP entry | Installer | NSIS | Updated | **Deleted** | **Deleted** |
| `%LOCALAPPDATA%\LocalDevStudio\metadata.sqlite` | App | Runtime | `VACUUM INTO` backup + migrate | Preserved | **Deleted** *(explicit opt-in)* |
| `<DataRoot>\.localdev-root.json` *(proposed)* | App/User | Onboarding | Preserved | Preserved | Preserved |
| `<DataRoot>\projects\` | **User** | User / Composer | **Untouched** | **Preserved** | **Preserved** |
| `<DataRoot>\data\mysql\` | **User** | MySQL init | **Untouched** | **Preserved** | **Preserved** |
| `<DataRoot>\runtimes\` | User / App | Guided import | **Untouched** *(never auto-updated)* | **Preserved** | **Preserved** |
| `<DataRoot>\config\` (`custom\` sacred) | User / App | App / User | **Untouched** | **Preserved** | **Preserved** |
| `<DataRoot>\backups\` | **User** | App | **Untouched** | **Preserved** | **Preserved** |
| `<DataRoot>\logs\` | App | App / Services | Preserved (rotated) | Preserved | Preserved |
| `<DataRoot>\cache\` (`ipc\`, `staging\`) | App | Ephemeral | Swept safely on launch | Preserved | Preserved |
| Windows Credential Manager (`LocalDevStudio/...`) | User OS Vault | App | Preserved | Preserved | Preserved *(avoid accidental DB lockout!)* |
| Windows `hosts` managed block | OS (via Helper) | User + UAC | Untouched | **Untouched** *(warn user before uninstall)* | **Untouched** |

---

## 3. Path Rules, Edge Cases & Recovery

1. **Protected paths (never allowed as Data Root — requires Phase 6 HIGH-18 fix):** Install dir, `%LOCALAPPDATA%\LocalDevStudio`, `C:\Windows`, `C:\Program Files`, `C:\Program Files (x86)`, `%USERPROFILE%` root, relative paths, UNC/traversal/reparse points.
2. **Spaces, Unicode & long paths:** Support spaces and Unicode usernames (e.g., `C:\Users\Tëst Üser\...`), while warning when `<DataRoot>` contains spaces or exceeds ~180 characters (because `vendor\` + MySQL/Apache paths add deep nesting). Default `C:\LocalDev\` intentionally stays short and space-free.
3. **Multiple Windows user accounts:** Root 1 and Root 2 are isolated per-user (`%LOCALAPPDATA%`). **If two Windows users point at the same `C:\LocalDev\`, NTFS permissions or concurrent writes can collide** — recommend per-user Data Roots (e.g., `C:\LocalDev-<user>\` or `D:\Dev\<user>\`) and document single-user ownership in Phase 7 docs.
4. **Reinstall after metadata loss:** Proposed `<DataRoot>\.localdev-root.json` stores `{ schema: 1, created_at, app_version, root_id }`. First-launch *"Locate Existing Data Root"* finds it and invokes *Rescan Data Root* (Phase 6 M3) to rebuild `runtimes`, `mysql_instances`, `virtual_hosts`, and `backups` rows without touching user files.
5. **Data Root missing (unplugged drive / moved folder):** App must **never** silently recreate an empty folder or overwrite `settings.data_root` — instead show a blocking recovery banner offering *"Retry"*, *"Locate Moved Data Root"*, or *"Choose New Data Root"*.
6. **Data Root migration to another drive:** Explicit guided workflow only (never automatic): stop all services → verify free disk space → copy preserving ACLs/timestamps → verify SHA-256 of critical files → atomically update `settings.data_root` & `.localdev-root.json` → keep the old folder intact until the user manually verifies and removes it.
7. **Backup note:** Backing up `metadata.sqlite` alone does **not** protect developer projects or MySQL InnoDB files. User guidance must clearly distinguish metadata backups, logical MySQL dumps (`<DataRoot>\backups\mysql\`), and full project/Data Root backups.
