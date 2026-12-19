; Tauri's per-user NSIS installer keys its registration and shortcuts by product
; name. Keep the registered directory when upgrading an installation of Peer Spec.
!define PREVIOUS_PRODUCT_NAME "Peer Spec"
!define PREVIOUS_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PREVIOUS_PRODUCT_NAME}"
!define PREVIOUS_LOCATION_KEY "Software\peerspec\${PREVIOUS_PRODUCT_NAME}"
; NSIS resolves this before its directory page; an explicit /D still wins.
InstallDirRegKey HKCU "${PREVIOUS_LOCATION_KEY}" ""
Var PreviousPeerSpecDirectory

!macro NSIS_HOOK_PREINSTALL
  ReadRegStr $PreviousPeerSpecDirectory HKCU "${PREVIOUS_LOCATION_KEY}" ""
  ReadRegStr $R0 HKCU "${PREVIOUS_UNINSTALL_KEY}" "Publisher"
  ReadRegStr $R1 HKCU "${PREVIOUS_UNINSTALL_KEY}" "MainBinaryName"
  ${If} $PreviousPeerSpecDirectory != ""
  ${OrIf} $R0 == "${MANUFACTURER}"
    ${If} $R0 != "${MANUFACTURER}"
    ${OrIf} $R1 != "${MAINBINARYNAME}.exe"
      Abort "The previous PeerSpec registration does not identify this application."
    ${EndIf}
    ReadRegStr $R0 HKCU "${PREVIOUS_UNINSTALL_KEY}" "InstallLocation"
    ${If} $PreviousPeerSpecDirectory == ""
    ${OrIf} $R0 != '$\"$PreviousPeerSpecDirectory$\"'
    ${OrIfNot} ${FileExists} "$PreviousPeerSpecDirectory\${MAINBINARYNAME}.exe"
      Abort "The previous PeerSpec installation could not be verified. Check its registered install folder."
    ${EndIf}
    ReadRegStr $R1 HKCU "${MANUPRODUCTKEY}" ""
    ${If} $R1 != ""
    ${AndIf} $R1 != $PreviousPeerSpecDirectory
      Abort "Two PeerSpec installations are registered in different folders."
    ${EndIf}
    ${If} $INSTDIR != $PreviousPeerSpecDirectory
      Abort "Upgrade PeerSpec in its existing folder: $PreviousPeerSpecDirectory"
    ${EndIf}
  ${EndIf}
!macroend

; Move only shortcuts to this executable. Preserve the original shortcut's
; arguments and working directory, including when the bundler just created one.
!macro MigratePeerSpecShortcut folder
  !insertmacro IsShortcutTarget "${folder}\${PREVIOUS_PRODUCT_NAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
  Pop $R0
  ${If} $R0 = 1
    ${If} ${FileExists} "${folder}\${PRODUCTNAME}.lnk"
      !insertmacro IsShortcutTarget "${folder}\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      Pop $R0
    ${EndIf}
    ${If} $R0 = 1
      System::Call 'kernel32::MoveFileExW(w "${folder}\${PREVIOUS_PRODUCT_NAME}.lnk", w "${folder}\${PRODUCTNAME}.lnk", i 9) i.r0'
      ${If} $0 = 0
        Abort "Could not rename the PeerSpec shortcut in ${folder}. Close any program using the shortcut and retry."
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $PreviousPeerSpecDirectory != ""
    !insertmacro MigratePeerSpecShortcut "$SMPROGRAMS"
    !insertmacro MigratePeerSpecShortcut "$DESKTOP"
    DeleteRegKey HKCU "${PREVIOUS_UNINSTALL_KEY}"
    DeleteRegValue HKCU "${PREVIOUS_LOCATION_KEY}" ""
    DeleteRegKey /ifempty HKCU "${PREVIOUS_LOCATION_KEY}"
  ${EndIf}
!macroend
