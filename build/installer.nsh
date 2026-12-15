!macro customUnInstall
  # Updates invoke the old uninstaller too. Keep downloaded models on that path.
  ${ifNot} ${isUpdated}
    # Electron's data is per user even for an all-users installation.
    ${if} $installMode == "all"
      SetShellVarContext current
    ${endif}
    # Reset only the local installation check; keep system permissions and the vault.
    Delete "$APPDATA\Resona\installation.json"
    # Keep launch-at-login settings on update, unregister on explicit removal.
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Resona"
    # Keep the sibling vault, settings and key-store data.
    Push $0
    System::Call 'kernel32::GetFileAttributesW(w "$APPDATA\Resona\models") i.r0'
    IntOp $0 $0 & 0x400
    # Do not recurse into a user-replaced directory junction or symlink.
    ${if} $0 == 0
      RMDir /r "$APPDATA\Resona\models"
    ${endif}
    Pop $0
    ${if} $installMode == "all"
      SetShellVarContext all
    ${endif}
  ${endif}
!macroend
