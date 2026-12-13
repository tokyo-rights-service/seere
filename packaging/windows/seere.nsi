Unicode true
RequestExecutionLevel user
ManifestSupportedOS all
SetCompressor /SOLID lzma
!include MUI2.nsh
!include x64.nsh

!if "${ARCH}" == "arm64"
  !define MACHINE `${IsNativeARM64}`
!else if "${ARCH}" == "x64"
  !define MACHINE `${IsNativeAMD64}`
!else
  !error "ARCH must be arm64 or x64"
!endif

!define ROOT "$LOCALAPPDATA\Programs\seere"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\seere"
!define LINK "$SMPROGRAMS\seere.lnk"

Name "seere (${ARCH})"
OutFile "${OUTPUT}"
InstallDir "${ROOT}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "seere"
VIAddVersionKey "FileDescription" "seere setup (${ARCH})"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright seere contributors"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Japanese"

LangString WrongCPU ${LANG_ENGLISH} "This installer requires ${ARCH} Windows. Choose the download for your PC."
LangString WrongCPU ${LANG_JAPANESE} "このインストーラーは ${ARCH} 版 Windows 専用です。お使いの PC に合う版を選んでください。"
LangString Conflict ${LANG_ENGLISH} "seere cannot replace an existing file or registration. Check the installation folder and Start menu."
LangString Conflict ${LANG_JAPANESE} "既存のファイルまたは登録情報を保護するため中止しました。インストール先とスタートメニューを確認してください。"
LangString Failed ${LANG_ENGLISH} "Close seere and check free space and folder permissions before trying again."
LangString Failed ${LANG_JAPANESE} "seere を終了し、空き容量とフォルダーのアクセス権を確認してから再試行してください。"

Function .onInit
  ; The NSIS bootstrapper itself runs under x86 emulation on both targets.
  ${IfNot} ${MACHINE}
    MessageBox MB_OK|MB_ICONSTOP "$(WrongCPU)" /SD IDOK
    SetErrorLevel 1633
    Quit
  ${EndIf}
  SetShellVarContext current
  ; Keep /D= from redirecting updates into a different directory.
  StrCpy $INSTDIR "${ROOT}"
FunctionEnd

Function un.onInit
  SetShellVarContext current
  ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
  ReadRegStr $1 HKCU "${KEY}" "Owner"
  ${If} $0 != "${ROOT}"
  ${OrIf} $INSTDIR != $0
  ${OrIf} $1 != "seere-${ARCH}"
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd

; Only manage this allowlist. Keep the optional files on it for transitions
; between externally linked and bundled DuckDB builds.
!macro Files action
  !insertmacro ${action} "seere.exe" "$INSTDIR\seere.exe"
  !insertmacro ${action} "duckdb.dll" "$INSTDIR\duckdb.dll"
  !insertmacro ${action} "THIRD-PARTY-NOTICES.txt" "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  !insertmacro ${action} "LICENSE" "$INSTDIR\LICENSE"
  !insertmacro ${action} "seere.lnk" "${LINK}"
  !insertmacro ${action} "Uninstall.exe" "$INSTDIR\Uninstall.exe"
!macroend

; A missing record or a changed timestamp/size marks a file as unrelated.
!macro Stamp path
  ClearErrors
  GetFileTime "${path}" $1 $2
  FileOpen $3 "${path}" r
  FileSeek $3 0 END $4
  FileClose $3
  StrCpy $5 "$1-$2-$4"
  ${If} ${Errors}
    StrCpy $5 ""
  ${EndIf}
!macroend

!macro Check name path
  ${If} ${FileExists} "${path}"
    ReadRegStr $0 HKCU "${KEY}" "File.${name}"
    !insertmacro Stamp "${path}"
    ${If} $0 == ""
    ${OrIf} $0 != $5
      Goto collision
    ${EndIf}
  ${EndIf}
!macroend

!macro Backup name path
  ${If} ${FileExists} "${path}"
    ClearErrors
    Rename "${path}" "$PLUGINSDIR\old\${name}"
    IfErrors restore
  ${EndIf}
!macroend

!macro Replace name path
  ${If} ${FileExists} "$PLUGINSDIR\new\${name}"
    ClearErrors
    Rename "$PLUGINSDIR\new\${name}" "${path}"
    IfErrors rollback
  ${EndIf}
!macroend

; Save each value before changing it. The stack holds only names we manage.
!macro SaveValue type name
  ClearErrors
  ReadReg${type} $6 HKCU "${KEY}" "${name}"
  Push $6
  ${If} ${Errors}
    Push "Absent"
  ${Else}
    Push "${type}"
  ${EndIf}
  Push "${name}"
  ClearErrors
!macroend

!macro SetValue type name value
  !insertmacro SaveValue ${type} "${name}"
  WriteReg${type} HKCU "${KEY}" "${name}" `${value}`
  IfErrors registry_failed
!macroend

!macro Record name path
  ${If} ${FileExists} "${path}"
    !insertmacro Stamp "${path}"
    StrCmp $5 "" registry_failed
    !insertmacro SetValue Str "File.${name}" "$5"
  ${Else}
    ReadRegStr $0 HKCU "${KEY}" "File.${name}"
    ${If} $0 != ""
      !insertmacro SaveValue Str "File.${name}"
      DeleteRegValue HKCU "${KEY}" "File.${name}"
      IfErrors registry_failed
    ${EndIf}
  ${EndIf}
!macroend

!macro Undo name path
  ${IfNot} ${FileExists} "$PLUGINSDIR\new\${name}"
    Delete "${path}"
  ${EndIf}
!macroend

!macro Restore name path
  ${If} ${FileExists} "$PLUGINSDIR\old\${name}"
    Rename "$PLUGINSDIR\old\${name}" "${path}"
  ${EndIf}
!macroend

Section "seere"
  ReadRegStr $0 HKCU "${KEY}" "Owner"
  ReadRegStr $1 HKCU "${KEY}" "InstallLocation"
  ReadRegStr $2 HKCU "${KEY}" "DisplayName"
  ${If} $0 == ""
    ${If} $1 != ""
    ${OrIf} $2 != ""
      Goto collision
    ${EndIf}
  ${ElseIf} $0 != "seere-${ARCH}"
  ${OrIf} $1 != $INSTDIR
    Goto collision
  ${EndIf}
  !insertmacro Files Check

  InitPluginsDir
  ClearErrors
  CreateDirectory "$PLUGINSDIR\old"
  CreateDirectory "$INSTDIR"
  CreateDirectory "$SMPROGRAMS"
  SetOutPath "$PLUGINSDIR\new"
  File "${PAYLOAD}/seere.exe"
  File "${PAYLOAD}/THIRD-PARTY-NOTICES.txt"
  !if /FileExists "${PAYLOAD}/duckdb.dll"
    File "${PAYLOAD}/duckdb.dll"
  !endif
  !if /FileExists "${PAYLOAD}/LICENSE"
    File "${PAYLOAD}/LICENSE"
  !endif
  WriteUninstaller "$PLUGINSDIR\new\Uninstall.exe"
  SetOutPath "$INSTDIR"
  IfErrors failed

  !insertmacro Files Backup
  ClearErrors
  CreateShortcut "$PLUGINSDIR\new\seere.lnk" "$INSTDIR\seere.exe"
  IfErrors restore
  !insertmacro Files Replace

  Push "" ; End of the registry undo stack
  !insertmacro SetValue Str "Owner" "seere-${ARCH}"
  !insertmacro SetValue Str "InstallLocation" "$INSTDIR"
  !insertmacro SetValue Str "DisplayName" "seere (${ARCH})"
  !insertmacro SetValue Str "DisplayVersion" "${VERSION}"
  !insertmacro SetValue Str "DisplayIcon" "$INSTDIR\seere.exe,0"
  !insertmacro SetValue Str "UninstallString" '"$INSTDIR\Uninstall.exe"'
  !insertmacro SetValue Str "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  !insertmacro SetValue DWORD "NoModify" 1
  !insertmacro SetValue DWORD "NoRepair" 1
  !insertmacro Files Record
  StrCpy $9 0
  Goto finish_registry

  registry_failed:
    StrCpy $9 1
  finish_registry:
    Pop $7
    ${If} $7 == ""
      ${If} $9 == 0
        Goto done
      ${EndIf}
      EnumRegValue $8 HKCU "${KEY}" 0
      ${If} $8 == ""
        DeleteRegKey /ifempty HKCU "${KEY}"
      ${EndIf}
      Goto rollback
    ${EndIf}
    Pop $8
    Pop $6
    ${If} $9 == 1
      ${If} $8 == "Absent"
        DeleteRegValue HKCU "${KEY}" "$7"
      ${ElseIf} $8 == "DWORD"
        WriteRegDWORD HKCU "${KEY}" "$7" $6
      ${Else}
        WriteRegStr HKCU "${KEY}" "$7" "$6"
      ${EndIf}
    ${EndIf}
    Goto finish_registry

  collision:
    MessageBox MB_OK|MB_ICONSTOP "$(Conflict)" /SD IDOK
    Abort
  rollback:
    !insertmacro Files Undo
  restore:
    !insertmacro Files Restore
  failed:
    MessageBox MB_OK|MB_ICONSTOP "$(Failed)" /SD IDOK
    Abort
  done:
SectionEnd

!macro Remove name path
  ${If} ${FileExists} "${path}"
    ReadRegStr $0 HKCU "${KEY}" "File.${name}"
    !insertmacro Stamp "${path}"
    ${If} $0 != ""
    ${AndIf} $0 == $5
      ClearErrors
      Delete "${path}"
      IfErrors locked
    ${EndIf}
  ${EndIf}
!macroend

Section "Uninstall"
  SetOutPath "$TEMP"
  !insertmacro Files Remove
  DeleteRegKey HKCU "${KEY}"
  RMDir "$INSTDIR"
  Goto done
  locked:
    MessageBox MB_OK|MB_ICONSTOP "$(Failed)" /SD IDOK
    Abort
  done:
SectionEnd
