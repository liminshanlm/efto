; Local provenance only; no independent update task or elevation helper.
!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$INSTDIR\write-install-receipt.ps1" -Root "$INSTDIR" -Format nsis -Scope currentUser'
!macroend
