# LocalDev Studio — Phase 6 `M2-SEC-3` Live UAC & Windows VM Verification Plan

**Date:** 2026-12-29  
**Status:** **`NOT RUN`** *(BOTH Gate 1 same-user UAC `OQ-4.4` and Gate 2 cross-user Over-the-Shoulder UAC are **NOT RUN** and remain **hard release blockers** before public v1.0 distribution.)*  
**Safety Confirmation:** Zero live UAC prompts were triggered, zero real Windows `hosts` modifications were performed, zero Windows accounts were created/modified, and zero Windows security settings were altered while preparing this plan.

---

## 1. Required VM Environments

Run against **clean, disposable VM snapshots** (never a production workstation):

| Parameter | Gate 1: Same-User UAC (`OQ-4.4`) | Gate 2: Cross-User OTS UAC |
| :--- | :--- | :--- |
| **OS Edition / Version** | Windows 10 22H2 x64 (Pro/Home) **and** Windows 11 23H2/24H2 x64 | Windows 10 22H2 x64 **and** Windows 11 23H2/24H2 x64 |
| **Accounts & Privileges** | Single local **Administrator** account running unelevated (default split-token UAC) | **Account A:** Standard non-admin local user (`UserA`, NOT in `Administrators`). **Account B:** Separate local Administrator account (`AdminB`). |
| **Initial Security Config** | Default UAC slider (*"Notify me only when apps try to make changes"* — `ConsentPromptBehaviorAdmin = 5`, `ConsentPromptBehaviorUser = 3`); Windows Defender enabled; Developer Mode optional (enable in separate pass for `HIGH4-R3`). | Same default UAC settings; `UserA` receives the *credential prompt* (Over-the-Shoulder / OTS) requesting `AdminB` password. |
| **Install Assumptions** | `localdev-studio.exe` and `localdev-helper.exe` co-located in the **same directory** (per `currentUser` NSIS layout: `%LOCALAPPDATA%\Programs\LocalDev Studio\`, or release target dir during pre-installer dev testing). **No** `hosts` managed block pre-existing; domain `localdev-phase4-smoke.test` absent. | Same sibling layout under `UserA`'s `%LOCALAPPDATA%\Programs\LocalDev Studio\` (note: verify `AdminB` can read/execute the binary path inside `UserA`'s profile!). |

*(Also optionally attach a second VM or local non-admin `UserB` session during the same VM pass for `M2-SEC-6` C1 live two-account `CreateFileW` denial, `M2-SEC-6` C2 true cross-host SMB client denial, and `HIGH4-R3` live dangling file-symlink test under Developer Mode or elevated test session.)*

---

## 2. Pre-Test Baseline Capture (Read-Only)

Record **before** touching anything:
```powershell
$h = "$env:SystemRoot\System32\drivers\etc\hosts"
Get-Item $h | Select-Object FullName, Length, Attributes, LastWriteTimeUtc
(Get-FileHash $h -Algorithm SHA256).Hash
# Confirm no sibling hosts.localdev.last.bak or leftover .tmp files exist:
Get-ChildItem "$env:SystemRoot\System32\drivers\etc"
```
Save a manual offline copy of `hosts` outside `System32` (and take a VM snapshot right before starting).

---

## 3. Gate 1 — Same-User UAC Test (`OQ-4.4`)

**Status:** **`NOT RUN`**

**Command (run as unelevated `Admin` after `cargo build --release -p localdev-helper`):**
```powershell
cargo test -p localdev-studio --test domains_integration gated_real_windows_hosts_uac_smoke_test -- --ignored --nocapture
```

**Steps & Expected Outcomes ([domains_integration.rs](file:///d:/local-dev/src-tauri/tests/domains_integration.rs#L159-L400)):**
1. **Baseline & backup:** Reads `%WINDIR%\System32\drivers\etc\hosts` via `GetSystemDirectoryW`, verifies no managed block exists, writes verified snapshot under isolated `<temp>\backups\hosts\`.
2. **UAC Cancel:** User clicks **No / Cancel** on the UAC dialog → returns `DomainError::ElevationCancelled`; `hosts` SHA-256 identical to baseline; zero files created in `cache\ipc\`.
3. **Elevated Add:** User clicks **Yes / Approve** → `localdev-studio.exe` creates `\\.\pipe\localdev-hosts-<32hex>` with protected DACL `D:P(A;;GA;;;<UserSID>)(A;;GRGW;;;BA)`, `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`; `localdev-helper.exe` connects with `SECURITY_IDENTIFICATION`, verifies server PID + sibling `localdev-studio.exe` path; Studio verifies `client_process_id() == launched_pid` and response invariants (`previous_hosts_sha256`, `new_hosts_sha256`, `exit_code ∈ {0, 16}`, `dns_flushed`, `entry_count == 1`).
   - Result: **exactly one** managed entry `127.0.0.1 localdev-phase4-smoke.test` appended; baseline bytes preserved verbatim as prefix; zero `.tmp` residue; zero files in `cache\ipc\`.
4. **DNS resolution check:** `check_domain_resolution("localdev-phase4-smoke.test", 0)` reports `resolves == true`, `is_loopback_only == true`, contains `127.0.0.1`.
5. **Elevated Remove:** User clicks **Yes / Approve** → removes managed block completely; **final `hosts` length and SHA-256 match baseline byte-for-byte**; zero `BEGIN`/`END` markers remain; zero `.tmp` files remain; zero files in `cache\ipc\`.

---

## 4. Gate 2 — Cross-User Over-the-Shoulder (OTS) UAC Test

**Status:** **`NOT RUN`**

**Scenario (logged in interactively as standard non-admin `UserA`):**
1. Execute the same 5-step smoke test (or equivalent UI flow once bundled) from **`UserA`**.
2. On **Step 2 (Cancel):** Cancel the OTS credential dialog → expect `ElevationCancelled`, unchanged `hosts` SHA-256, zero IPC disk files.
3. On **Step 3 (Approve):** Enter **`AdminB`** username + password at the UAC prompt.
   - **Critical Named Pipe ACL assertions:**
     - `UserA`'s `PipeServer` DACL `D:P(A;;GA;;;<UserA_SID>)(A;;GRGW;;;BA)` **permits** `AdminB`'s elevated token (member of `BUILTIN\Administrators`) to open the pipe with `GENERIC_READ | GENERIC_WRITE`.
     - `AdminB`'s elevated `localdev-helper.exe` succeeds in `GetNamedPipeServerProcessId` + `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW` against **`UserA`'s** unelevated `localdev-studio.exe` process.
     - `UserA`'s `localdev-studio.exe` succeeds in `GetNamedPipeClientProcessId`, `WaitForSingleObject(sei.hProcess)`, and `GetExitCodeProcess` against **`AdminB`'s** helper handle (note: `sei.hProcess` is provided by UAC broker without needing cross-account `OpenProcess`).
   - **Expected outcome:** `127.0.0.1 localdev-phase4-smoke.test` added cleanly; DNS resolves to `127.0.0.1`; zero `.tmp` or `cache\ipc` files.
4. On **Step 5 (Approve):** Enter **`AdminB`** credentials again → managed block removed; final `hosts` length and SHA-256 **match baseline byte-for-byte**.

---

## 5. Companion VM Security Checks (Recommended Same Session)

| Check | Status | Procedure & Expected Result |
| :--- | :---: | :--- |
| **`M2-SEC-6` C1 (live 2-account denial)** | **`NOT RUN`** | While `UserA` holds an open `PipeServer` pipe (`\\.\pipe\localdev-hosts-<hex>`), non-admin **`UserC`** (NOT creator, NOT in `BA`) attempts `CreateFileW` (`GENERIC_READ \| GENERIC_WRITE`) → MUST fail with **`ERROR_ACCESS_DENIED (5)`**. |
| **`M2-SEC-6` C2 (true cross-host SMB)** | **`NOT RUN`** | From a **second VM on the same host-only network**, attempt opening `\\<VM1_IP>\pipe\localdev-hosts-<hex>` → MUST fail (never connect to `PipeServer`). |
| **`HIGH4-R3` (live dangling file symlink)** | **`NOT RUN`** | Enable Developer Mode (or run elevated) inside disposable VM and execute: `cargo test -p localdev-domains --test high4_backup dangling_symlink_rejected_when_os_permits_creation -- --nocapture`. Confirm it executes the **assertion branch** (NO `[ENV_LIMITATION]`) and passes! |

---

## 6. Evidence to Collect

For **each** OS build × gate combination:
- VM OS build (`winver` / `systeminfo` build number), UAC policy registry values (read-only export).
- Full stdout/stderr transcript of the test run (including `[SMOKE]` lines).
- Baseline, post-add, and post-remove `hosts` byte lengths, attributes (confirm **no** `Temporary` flag!), and SHA-256 hashes.
- Directory listing of `%WINDIR%\System32\drivers\etc\` before and after (confirm zero leaked `.tmp` files).
- Screenshot or video confirmation of UAC prompt displaying expected publisher (once Phase 7 M6 signed) and app name.
- Pass/fail timestamps and tester sign-off archived with release notes.

---

## 7. Failure Criteria & Recovery Procedure

**Fail immediately if ANY of the following occur:**
- `hosts` changes after UAC Cancel.
- Unrelated lines, comments, BOM, or CRLF/LF endings in `hosts` change after Add or Remove.
- Any `hosts.localdev.*.tmp` file remains after completion or any `cache\ipc\` file is created.
- `hosts` gains `FILE_ATTRIBUTE_TEMPORARY`.
- `AdminB` receives `ERROR_ACCESS_DENIED` connecting to `UserA`'s pipe under OTS UAC (would block non-admin developers!).
- `UserA` fails `client_process_id() == launched_pid` or `sei.hProcess` wait under OTS UAC.
- Non-admin `UserC` succeeds opening `UserA`'s pipe (`CRITICAL` security failure).
- Final `hosts` SHA-256 does not equal baseline SHA-256.

**Recovery if interrupted mid-test:**
1. Inspect `%WINDIR%\System32\drivers\etc\hosts` and `hosts.localdev.last.bak`.
2. Restore the saved offline baseline copy (or revert the VM snapshot).
3. Run `ipconfig /flushdns`.
4. Verify `(Get-FileHash "$env:SystemRoot\System32\drivers\etc\hosts" -Algorithm SHA256).Hash` equals the recorded baseline hash.
5. Delete any leftover test temp workspace only after confirming baseline restoration.
