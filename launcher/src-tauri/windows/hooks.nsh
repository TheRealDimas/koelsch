; KOELSCH NSIS installer hooks for Tauri v2.
; TAURIDIR is defined before this file is included by installer.nsi.

!include "LogicLib.nsh"

!macro NSIS_HOOK_PREINSTALL
  ; Remove files and Start Menu shortcuts left by older installers.
  Delete "$INSTDIR\vodka-launcher.exe"
  Delete "$SMPROGRAMS\KOELSCH\KOELSCH.lnk"
  Delete "$SMPROGRAMS\KOELSCH\Uninstall KOELSCH.lnk"
  RMDir "$SMPROGRAMS\KOELSCH"
  Delete "$SMPROGRAMS\Uninstall KOELSCH.lnk"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Add the Start Menu shortcut to the taskbar on a fresh install or upgrade.
  ; Windows 11 24H2 and later silently ignore installer pinning requests.
  ${If} $UpdateMode <> 1
  ${AndIf} $NoShortcutMode <> 1
    ReadRegStr $0 HKCU "Software\TheRealDimas\KOELSCH" "TaskbarPinAttempted"
    ${If} $0 != "1"
      ${If} ${FileExists} "$SMPROGRAMS\KOELSCH.lnk"
        InitPluginsDir
        File /oname=$PLUGINSDIR\koelsch-pin-taskbar.ps1 "${TAURIDIR}\windows\pin-taskbar.ps1"
        nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -File "$PLUGINSDIR\koelsch-pin-taskbar.ps1" "$SMPROGRAMS\KOELSCH.lnk"'
        Pop $0
      ${EndIf}
      WriteRegStr HKCU "Software\TheRealDimas\KOELSCH" "TaskbarPinAttempted" "1"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\TheRealDimas\KOELSCH" "TaskbarPinAttempted"
    DeleteRegValue HKCU "Software\KOELSCH" "InstallDir"
    DeleteRegValue HKCU "Software\KOELSCH" "StartMenuShortcut"
    DeleteRegValue HKCU "Software\KOELSCH" "DesktopShortcut"
    DeleteRegKey /ifempty HKCU "Software\KOELSCH"
  ${EndIf}
!macroend
