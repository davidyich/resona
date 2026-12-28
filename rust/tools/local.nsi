!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"
!define APP_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT} GPUI"
!if "${CHANNEL}" == "Stable"
  !define DISPLAY "${PRODUCT}"
  !define FOLDER "${PRODUCT} Desktop"
!else
  !define DISPLAY "${PRODUCT} (GPUI)"
  !define FOLDER "${PRODUCT} GPUI"
!endif
!define APP_LINK "$SMPROGRAMS\${PRODUCT} (GPUI).lnk"
Var UpdateMode
Var RegisterApp
Unicode True
RequestExecutionLevel user
Name "${DISPLAY}"
OutFile "${PACKAGE}"
InstallDir "$LOCALAPPDATA\Programs\${FOLDER}"
InstallDirRegKey HKCU "${APP_KEY}" "InstallLocation"
Icon "${ICON}"
UninstallIcon "${ICON}"
SetCompressor lzma
ShowInstDetails show
ShowUninstDetails show
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForUpdate
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForUpdate
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"

LangString CloseApp ${LANG_ENGLISH} "Close ${PRODUCT}, including from the notification area, and click Retry."
LangString CloseApp ${LANG_RUSSIAN} "Закройте ${PRODUCT}, в том числе через значок в области уведомлений, и нажмите «Повторить»."
LangString InvalidDirectory ${LANG_ENGLISH} "Choose an empty directory or an existing ${DISPLAY} installation."
LangString InvalidDirectory ${LANG_RUSSIAN} "Выберите пустую папку или папку установленной ${DISPLAY}."
LangString SetupFailed ${LANG_ENGLISH} "Setup could not complete. Run the installer again to repair this installation."
LangString SetupFailed ${LANG_RUSSIAN} "Не удалось завершить установку. Запустите установщик снова, чтобы восстановить приложение."
LangString ReplaceFailed ${LANG_ENGLISH} "Setup could not replace the previous Resona installation. Close both versions, including from the system tray, and click Retry. Your libraries are unchanged."
LangString ReplaceFailed ${LANG_RUSSIAN} "Не удалось заменить предыдущую версию Resona. Закройте обе версии, в том числе в трее, и нажмите «Повторить». Библиотеки остались на месте."
LangString LaunchFailed ${LANG_ENGLISH} "Could not open ${PRODUCT}. Try opening it from the Start menu."
LangString LaunchFailed ${LANG_RUSSIAN} "Не удалось открыть ${PRODUCT}. Попробуйте открыть приложение из меню «Пуск»."

Function .onInit
  SetShellVarContext current
  StrCpy $UpdateMode 0
  StrCpy $RegisterApp 1
  ${GetParameters} $0
  ${If} ${Silent}
    ; Silent package probes must never replace a user's Start menu entry.
    StrCpy $RegisterApp 0
    ${GetOptions} $0 "/REGISTER" $1
    ${IfNot} ${Errors}
      StrCpy $RegisterApp 1
    ${EndIf}
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
  ${AndIf} $1 == ""
    StrCpy $UpdateMode 1
    SetAutoClose true
  ${EndIf}
FunctionEnd

Function SkipForUpdate
  StrCmp $UpdateMode 1 0 +2
  Abort
FunctionEnd

Function .onInstSuccess
  IfSilent done
  SetOutPath "$INSTDIR"
  ClearErrors
  Exec '"$INSTDIR\resona.exe"'
  IfErrors 0 done
  MessageBox MB_OK|MB_ICONEXCLAMATION "$(LaunchFailed)"
  done:
FunctionEnd

Section
  ${IfNot} ${RunningX64}
    Abort
  ${EndIf}
!if "${CHANNEL}" == "Stable"
  ; A native update may only return to its own directory. A normal
  ; Electron launch has no /UPDATE and must never overlay Electron.
  IfFileExists "$INSTDIR\.gpui-Test" refuse
  IfFileExists "$INSTDIR\Uninstall Resona.exe" refuse
  IfFileExists "$INSTDIR\resources\app\package.json" refuse
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR") i.r0'
  ${If} $0 != -1
    IntOp $0 $0 & 0x400
    StrCmp $0 0 +2
    Goto refuse
  ${EndIf}
  ${If} $RegisterApp == 1
    ReadRegStr $0 HKCU "${APP_KEY}" "InstallLocation"
    ${If} $0 != ""
      StrCmp $0 "$INSTDIR" 0 refuse
      ReadRegStr $0 HKCU "${APP_KEY}" "UninstallString"
      StrCmp $0 '"$INSTDIR\Uninstall.exe"' 0 refuse
      ReadRegStr $0 HKCU "${APP_KEY}" "DisplayName"
      StrCmp $0 "Resona (GPUI)" +2
      StrCmp $0 "Resona" 0 refuse
    ${Else}
      ClearErrors
      EnumRegValue $0 HKCU "${APP_KEY}" 0
      IfErrors +2
      Goto refuse
    ${EndIf}
  ${EndIf}
!endif
  ; Local packages have independent identities. Never overlay an Electron
  ; install, an unrelated directory or the opposite channel.
  IfFileExists "$INSTDIR\.gpui-${CHANNEL}" existing
  StrCmp $UpdateMode 1 refuse
  IfFileExists "$INSTDIR\*.*" 0 install
  ; Windows also matches "." and ".." in an existing empty directory.
  ClearErrors
  FindFirst $0 $1 "$INSTDIR\*"
  IfErrors refuse
  inspect:
  StrCmp $1 "." advance
  StrCmp $1 ".." advance
  FindClose $0
  refuse:
  IfSilent +2
  MessageBox MB_OK|MB_ICONEXCLAMATION "$(InvalidDirectory)"
  Abort
  advance:
  FindNext $0 $1
  IfErrors 0 inspect
  FindClose $0
  Goto install

  existing:
!if "${CHANNEL}" == "Stable"
  IfFileExists "$INSTDIR\Uninstall.exe" 0 refuse
  IfFileExists "$INSTDIR\build.json" 0 refuse
  IfFileExists "$INSTDIR\resona-cli.exe" 0 refuse
  IfFileExists "$INSTDIR\.resona-installed" 0 +2
  StrCmp $RegisterApp 0 refuse
!endif
  ; Poll the selected executable rather than terminating processes by name.
  StrCpy $2 0
  wait_for_exit:
  IfFileExists "$INSTDIR\resona.exe" 0 install
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\resona.exe", i 0x40000000, i 0, p 0, i 3, i 0x80, p 0) p .r0'
  StrCmp $0 -1 locked
  System::Call 'kernel32::CloseHandle(p r0)'
  Goto install
  locked:
  IfSilent cancel
  ${If} $UpdateMode == 1
  ${AndIf} $2 < 40
    Sleep 250
    IntOp $2 $2 + 1
    Goto wait_for_exit
  ${EndIf}
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(CloseApp)" IDRETRY wait_for_exit
  cancel:
  Abort

  install:
  ClearErrors
  SetOverwrite on
  !include "${MANIFEST}\install.nsh"
  IfErrors failed
  SetOutPath "$INSTDIR"
  FileOpen $0 "$INSTDIR\.gpui-${CHANNEL}" w
  IfErrors failed
  FileWrite $0 "${VERSION}"
  FileClose $0
  IfErrors failed
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors failed
  StrCmp $RegisterApp 0 complete

!if "${CHANNEL}" == "Stable"
  FileOpen $0 "$INSTDIR\.resona-installed" w
  IfErrors failed
  FileWrite $0 "${VERSION}"
  FileClose $0
  IfErrors failed
!else
  CreateShortCut "${APP_LINK}" "$INSTDIR\resona.exe" "" "$INSTDIR\resona.exe" 0
!endif
  WriteRegStr HKCU "${APP_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${APP_KEY}" "DisplayName" "${DISPLAY}"
  WriteRegStr HKCU "${APP_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${APP_KEY}" "DisplayIcon" "$INSTDIR\resona.exe"
  WriteRegStr HKCU "${APP_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${APP_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${APP_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${APP_KEY}" "NoRepair" 1
  IfErrors failed
!if "${CHANNEL}" == "Stable"
  register_links:
  ClearErrors
  ExecWait '"$INSTDIR\resona.exe" --setup-links' $0
  IfErrors failed
  StrCmp $0 0 links_ready
  IfSilent cancel
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(ReplaceFailed)" IDRETRY register_links
  Abort
  links_ready:
!endif
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  Goto complete

  failed:
  IfSilent +2
  MessageBox MB_OK|MB_ICONEXCLAMATION "$(SetupFailed)"
  Abort
  complete:
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  IfFileExists "$INSTDIR\.gpui-${CHANNEL}" uninstall
  Abort
  uninstall:
  IfFileExists "$INSTDIR\resona.exe" 0 remove_files
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\resona.exe", i 0x40000000, i 0, p 0, i 3, i 0x80, p 0) p .r0'
  StrCmp $0 -1 uninstall_locked
  System::Call 'kernel32::CloseHandle(p r0)'
  Goto remove_files
  uninstall_locked:
  IfSilent +2
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(CloseApp)" IDRETRY uninstall
  Abort
  remove_files:
!if "${CHANNEL}" == "Stable"
  IfFileExists "$INSTDIR\.resona-installed" 0 unregistered
  ReadRegStr $0 HKCU "${APP_KEY}" "InstallLocation"
  StrCmp $0 "$INSTDIR" 0 unregistered
  ClearErrors
  ExecWait '"$INSTDIR\resona.exe" --remove-links' $0
  IfErrors 0 +2
  Abort
  StrCmp $0 0 +2
  Abort
  unregistered:
!endif
  ClearErrors
  !include "${MANIFEST}\uninstall.nsh"
  ${If} ${Errors}
    Abort
  ${EndIf}
  ReadRegStr $0 HKCU "${APP_KEY}" "InstallLocation"
  ${If} $0 == $INSTDIR
!if "${CHANNEL}" == "Stable"
    IfFileExists "$INSTDIR\.resona-installed" 0 skip_registration
    DeleteRegValue HKCU "${APP_KEY}" "InstallLocation"
    DeleteRegValue HKCU "${APP_KEY}" "DisplayName"
    DeleteRegValue HKCU "${APP_KEY}" "DisplayVersion"
    DeleteRegValue HKCU "${APP_KEY}" "DisplayIcon"
    DeleteRegValue HKCU "${APP_KEY}" "UninstallString"
    DeleteRegValue HKCU "${APP_KEY}" "QuietUninstallString"
    DeleteRegValue HKCU "${APP_KEY}" "NoModify"
    DeleteRegValue HKCU "${APP_KEY}" "NoRepair"
    DeleteRegKey /ifempty HKCU "${APP_KEY}"
    skip_registration:
!else
    Delete "${APP_LINK}"
    DeleteRegKey HKCU "${APP_KEY}"
!endif
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ${EndIf}
!if "${CHANNEL}" == "Stable"
  Delete "$INSTDIR\.resona-installed"
!endif
  Delete "$INSTDIR\.gpui-${CHANNEL}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
