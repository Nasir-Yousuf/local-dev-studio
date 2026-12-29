; LocalDev Studio — Tauri 2 NSIS Installer Hooks
; Approved Three-Root Strategy:
;   Root 1 (installer-owned): %LOCALAPPDATA%\Programs\LocalDev Studio\ ($INSTDIR)
;   Root 2 (app-owned):       %LOCALAPPDATA%\LocalDevStudio\ (preserved on upgrade & uninstall)
;   Root 3 (user-owned):      C:\LocalDev\ or custom DataRoot (SACRED — NEVER deleted or reset)
;
; Safety invariants:
;   - Never modifies Windows PATH, hosts file, services, firewall rules, or certificate stores.
;   - Never force-kills mysqld.exe, httpd.exe, or unrelated processes.
;   - Never uses RMDir /r on user data or metadata directories.

!macro NSIS_HOOK_PREINSTALL
  ; Do not force-kill running services or modify user data prior to replacing Root 1 binaries.
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Nothing outside Root 1 ($INSTDIR) and Tauri's standard per-user shortcuts/ARP entry is modified.
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Inform interactive users that persistent developer data and managed hosts entries are preserved.
  ; Guarded with IfSilent so automated/silent uninstall tests never block on a dialog.
  IfSilent +2
    MessageBox MB_OK|MB_ICONINFORMATION "LocalDev Studio will remove only application binaries and shortcuts.$\r$\n$\r$\nThe following are PRESERVED and will NOT be deleted:$\r$\n- Your DataRoot (default C:\LocalDev\) including projects, MySQL databases, imported runtimes, configs, and backups$\r$\n- Application metadata (%LOCALAPPDATA%\LocalDevStudio\)$\r$\n- Windows hosts-file entries previously managed for .test domains$\r$\n$\r$\nTo remove .test hosts entries, use LocalDev Studio before uninstalling or edit the hosts file manually."
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Intentionally do NOT delete %LOCALAPPDATA%\LocalDevStudio\ or C:\LocalDev\.
  ; Tauri removes installer-owned files and shortcuts; no recursive directory removal is performed here.
!macroend
