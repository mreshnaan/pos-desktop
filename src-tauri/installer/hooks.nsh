; Post-install: grant the data subfolder write access to normal users, so
; the app never needs to run elevated day-to-day even though installing
; per-machine (Program Files-style) required admin once, at setup.
;
; Note: the brief for this hook originally called for the third-party
; AccessControl plugin (AccessControl::GrantOnFile), but Tauri's bundled
; NSIS toolchain does not ship that plugin (only the stock NSIS plugin set
; plus nsis_tauri_utils.dll) -- verified against the actual toolchain
; installed by `tauri build` on this machine. Using icacls via the
; bundled nsExec plugin achieves the same result with only tooling that
; already ships with both Windows and Tauri's NSIS toolchain, so nothing
; extra needs to be vendored into the repo.
; S-1-5-32-545 is the well-known SID for the built-in "Users" group
; (equivalent of the SDDL shorthand "(BU)"). (OI)(CI)M grants Modify,
; inherited by files and subfolders created later (e.g. backups).
!macro NSIS_HOOK_POSTINSTALL
  CreateDirectory "$INSTDIR\data"
  nsExec::ExecToLog 'icacls "$INSTDIR\data" /grant *S-1-5-32-545:(OI)(CI)M /T'
  Pop $0
!macroend

; Pre-uninstall: ask before deleting local data. Defaults to "No" (data
; survives uninstall) via MB_DEFBUTTON2 -- matches the app's other backup
; safety defaults (e.g. the restore-confirmation dialog defaults to
; Cancel-focused, not Confirm-focused).
!macro NSIS_HOOK_PREUNINSTALL
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Also delete all $(^Name) data (database and backups)? This cannot be undone." IDNO +2
  RMDir /r "$INSTDIR\data"
!macroend
