; What the installer and the uninstaller do beyond what Tauri has them do.

Var UpdatesByHand

; Tauri asks whether to uninstall an older version first. That would take the cables away,
; and other apps would lose the devices they use. So opening the installer when b3r Mix is
; there already updates it right away, the same as an update from within b3r Mix.
;
; This hook is meant for changing the last page. It's also the one place where the
; variables exist and the start of the installer can still be changed.
!macro NSIS_HOOK_PREFINISHPAGE
  !define MUI_CUSTOMFUNCTION_GUIINIT UpdateRightAway
  Function UpdateRightAway
    ReadRegStr $0 SHCTX "${UNINSTKEY}" "UninstallString"
    ${If} $0 != ""
    ${AndIf} $PassiveMode <> 1
      StrCpy $UpdateMode 1
      StrCpy $PassiveMode 1
      StrCpy $UpdatesByHand 1
    ${EndIf}
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ; Asks b3r Mix to quit, so that all apps get their own volume back. Since version 1.2 it
    ; waits for this event, because closing its window isn't enough. 2 is the right to set it.
    System::Call 'kernel32::OpenEventW(i 2, i 0, w "Local\b3r-mix-quit") p .r0'
    ${If} $0 <> 0
      System::Call 'kernel32::SetEvent(p r0)'
      System::Call 'kernel32::CloseHandle(p r0)'
    ${Else}
      nsExec::Exec 'taskkill /IM ${MAINBINARYNAME}.exe'
      Pop $0
    ${EndIf}
    ; A program can't be written to while it still runs.
    ${For} $1 1 50
      ClearErrors
      FileOpen $0 "$INSTDIR\${MAINBINARYNAME}.exe" a
      ${IfNot} ${Errors}
        FileClose $0
        ${ExitFor}
      ${EndIf}
      Sleep 100
    ${Next}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $UpdatesByHand = 1
    ; Not as an administrator, even if the installer is one.
    nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" ""
    Pop $0
    ${If} $0 <> 0
      Exec '"$INSTDIR\${MAINBINARYNAME}.exe"'
    ${EndIf}
  ${EndIf}
!macroend

; Leaves nothing of b3r Mix behind in Windows. Updating runs this too, and then
; everything stays.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --put-volumes-back'
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --forget-key'
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "b3r Mix"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "b3r Mix"
    StrCpy $1 ""
    EnumRegKey $0 HKLM "SYSTEM\CurrentControlSet\Enum\ROOT\B3RMIXSTREAM" 0
    StrCpy $1 "$1$0"
    EnumRegKey $0 HKLM "SYSTEM\CurrentControlSet\Enum\ROOT\B3RMIXDISCORD" 0
    StrCpy $1 "$1$0"
    EnumRegKey $0 HKLM "SYSTEM\CurrentControlSet\Enum\ROOT\B3RMIXREPLAY" 0
    StrCpy $1 "$1$0"
    ${If} $1 != ""
      ; Windows asks for permission, because the cables belong to the whole PC.
      ExecShellWait "runas" "$INSTDIR\${MAINBINARYNAME}.exe" "--remove-cables"
    ${EndIf}
  ${EndIf}
!macroend
