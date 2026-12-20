!macro customHeader
  # Browse takes its suffix from the last backslash in InstallDir. The runtime
  # install mode, existing install location and /D still determine $INSTDIR.
  InstallDir "$LOCALAPPDATA\Programs\${APP_FILENAME}"
!macroend

!macro customInstall
  # Updates may retain both shortcuts without refreshing their taskbar IDs.
  # Only migrate existing Test shortcuts. Respect previously removed links.
  !if "${APP_ID}" == "run.devos.resona.test.app"
    ${if} $keepShortcuts == "true"
      ${if} ${FileExists} "$newStartMenuLink"
        WinShell::SetLnkAUMI "$newStartMenuLink" "${APP_ID}"
      ${endIf}
      ${if} ${FileExists} "$newDesktopLink"
        WinShell::SetLnkAUMI "$newDesktopLink" "${APP_ID}"
      ${endIf}
    ${endIf}
  !endif
!macroend

!macro customUnInstall
  # Updates invoke the old uninstaller too. Keep downloaded models on that path.
  ${ifNot} ${isUpdated}
    # Electron's data is per user even for an all-users installation.
    ${if} $installMode == "all"
      SetShellVarContext current
    ${endif}
    # Reset only the local installation check; keep system permissions and the vault.
    Delete "$APPDATA\${PRODUCT_NAME}\installation.json"
    # Keep launch-at-login settings on update, unregister on explicit removal.
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCT_NAME}"
    # Keep the sibling vault, settings and key-store data.
    Push $0
    System::Call 'kernel32::GetFileAttributesW(w "$APPDATA\${PRODUCT_NAME}\models") i.r0'
    IntOp $0 $0 & 0x400
    # Do not recurse into a user-replaced directory junction or symlink.
    ${if} $0 == 0
      RMDir /r "$APPDATA\${PRODUCT_NAME}\models"
    ${endif}
    Pop $0
    ${if} $installMode == "all"
      SetShellVarContext all
    ${endif}
  ${endif}
!macroend
