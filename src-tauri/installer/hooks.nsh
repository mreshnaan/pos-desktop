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
  ${If} $0 != 0
    DetailPrint "Warning: icacls failed to grant Users write access to $INSTDIR\data (exit $0) -- the app may fail to start unelevated."
  ${EndIf}
!macroend

; Pre-uninstall: extend Tauri's own built-in "Delete app data" checkbox
; (un.ConfirmShow/un.ConfirmLeave, part of the stock Tauri NSIS template --
; NOT something this hook creates) to also cover this app's relocated
; data/ folder. That checkbox already exists, is already unchecked by
; default (data survives uninstall unless explicitly opted into deletion,
; matching the app's other backup safety defaults), and already sets
; $DeleteAppDataCheckboxState before Section Uninstall runs -- reusing it
; means there's exactly one "delete my data" control in the uninstaller,
; not two, and it correctly covers this app's actual data location.
;
; $UpdateMode <> 1 guards against Tauri's own reinstall-over-existing-
; install flow (PageLeaveReinstall), which silently re-runs the existing
; uninstaller mid-upgrade -- without this guard, routine upgrades would
; delete the live production database whenever that checkbox happened to
; be checked from a previous run.
;
; An earlier version of this hook used a standalone MessageBox instead,
; but that had two real problems this version fixes: (1) it had no /SD
; default answer, so silent/unattended uninstalls (/S) had no defined
; behavior -- confirmed empirically, two identical automated /S trials
; disagreed on whether data was deleted; (2) it fired unconditionally,
; including during upgrades, with no $UpdateMode guard.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    RMDir /r "$INSTDIR\data"
  ${EndIf}
!macroend
