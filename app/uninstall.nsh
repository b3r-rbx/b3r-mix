; Leaves nothing of b3r Mix behind in Windows. Updating runs this too, and then
; everything stays.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\b3r-mix.exe" --put-volumes-back'
    StrCpy $1 ""
    EnumRegKey $0 HKLM "SYSTEM\CurrentControlSet\Enum\ROOT\B3RMIXSTREAM" 0
    StrCpy $1 "$1$0"
    EnumRegKey $0 HKLM "SYSTEM\CurrentControlSet\Enum\ROOT\B3RMIXDISCORD" 0
    StrCpy $1 "$1$0"
    ${If} $1 != ""
      ; Windows asks for permission, because the cables belong to the whole PC.
      ExecShellWait "runas" "$INSTDIR\b3r-mix.exe" "--remove-cables"
    ${EndIf}
  ${EndIf}
!macroend
