Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "Sections.nsh"

!ifndef APP_VERSION
!define APP_VERSION "0.3.1"
!endif

!define APP_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\RustySnip"
!define INNO_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\{8F3A5C21-7E4B-4D2A-9C6E-1A2B3C4D5E6F}_is1"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

Name "RustySnip ${APP_VERSION}"
OutFile "..\dist\RustySnip-${APP_VERSION}-windows-x64-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\RustySnip"
RequestExecutionLevel user
SetCompressor /SOLID zlib
BrandingText "RustySnip"
Icon "..\assets\rusty-snip.ico"
UninstallIcon "..\assets\rusty-snip.ico"

!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\rustysnip.exe"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!define MUI_FINISHPAGE_RUN_TEXT "Iniciar RustySnip ahora"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Spanish"

VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey /LANG=${LANG_SPANISH} "ProductName" "RustySnip"
VIAddVersionKey /LANG=${LANG_SPANISH} "FileDescription" "RustySnip Setup"
VIAddVersionKey /LANG=${LANG_SPANISH} "FileVersion" "${APP_VERSION}.0"
VIAddVersionKey /LANG=${LANG_SPANISH} "ProductVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=${LANG_SPANISH} "CompanyName" "ROCANSTUDIO"
VIAddVersionKey /LANG=${LANG_SPANISH} "LegalCopyright" "RustySnip contributors"


Section "RustySnip (obligatorio)" SEC_MAIN
  SectionIn RO
  SetShellVarContext current
  SetRegView 64
  SetOutPath "$INSTDIR"

  ; Copy the executable first. Fail rather than forcing a running app closed.
  SetOverwrite try
  ClearErrors
  File "..\dist\staging-setup\rustysnip.exe"
  IfErrors locked_exe

  SetOverwrite on
  File "..\dist\staging-setup\README.md"
  File "..\dist\staging-setup\LICENSE"
  File "..\dist\staging-setup\DISTRIBUTION_NOTICE.md"
  File "..\dist\staging-setup\THIRD_PARTY_NOTICES.md"
  File "..\dist\staging-setup\RELEASE_SOURCE_COMPLIANCE.md"
  File "..\dist\staging-setup\RELEASE_WORKFLOW.md"
  File "..\dist\staging-setup\Cargo.lock"
  File "..\dist\staging-setup\NSIS-COPYING.txt"
  SetOutPath "$INSTDIR\rust-notices"
  File /r "..\dist\staging-setup\rust-notices\*.*"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\RustySnip"
  CreateShortCut "$SMPROGRAMS\RustySnip\RustySnip.lnk" "$INSTDIR\rustysnip.exe"
  WriteRegStr HKCU "${APP_KEY}" "DisplayName" "RustySnip"
  WriteRegStr HKCU "${APP_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${APP_KEY}" "Publisher" "ROCANSTUDIO"
  WriteRegStr HKCU "${APP_KEY}" "DisplayIcon" "$INSTDIR\rustysnip.exe,0"
  WriteRegStr HKCU "${APP_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${APP_KEY}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
  WriteRegStr HKCU "${APP_KEY}" "QuietUninstallString" '$\"$INSTDIR\Uninstall.exe$\" /S'
  WriteRegStr HKCU "${APP_KEY}" "Installer" "NSIS"
  WriteRegDWORD HKCU "${APP_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${APP_KEY}" "NoRepair" 1
  Goto install_done

  locked_exe:
    MessageBox MB_OK|MB_ICONSTOP "Cierra RustySnip y vuelve a ejecutar este instalador. No se forzará el cierre ni se borrarán tus archivos." /SD IDOK
    SetErrorLevel 1
    Abort
  install_done:
SectionEnd

Section "Acceso directo en el Escritorio" SEC_DESKTOP
  CreateShortCut "$DESKTOP\RustySnip.lnk" "$INSTDIR\rustysnip.exe"
SectionEnd

Section /o "Iniciar RustySnip con Windows" SEC_AUTOSTART
  WriteRegStr HKCU "${RUN_KEY}" "RustySnip" '$\"$INSTDIR\rustysnip.exe$\"'
SectionEnd

Section "-Ajustes de acceso directo e inicio"
  ; Only remove the exact app autostart value when the user has left the
  ; optional component unchecked. Never remove another path's startup item.
  SectionGetFlags ${SEC_AUTOSTART} $0
  IntOp $0 $0 & ${SF_SELECTED}
  ${If} $0 == 0
    ReadRegStr $1 HKCU "${RUN_KEY}" "RustySnip"
    ${If} $1 == '$\"$INSTDIR\rustysnip.exe$\"'
      DeleteRegValue HKCU "${RUN_KEY}" "RustySnip"
    ${EndIf}
  ${EndIf}
SectionEnd

Function .onInit
  SetShellVarContext current
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "RustySnip requiere Windows de 64 bits." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}

  ${If} $INSTDIR != "$LOCALAPPDATA\Programs\RustySnip"
    MessageBox MB_OK|MB_ICONSTOP "Ruta no admitida. Este instalador usa la carpeta de programas del usuario." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}

  ; Refuse coexistence with earlier Inno registrations. Do not execute an
  ; old uninstaller from the registry or delete an unknown install folder.
  SetRegView 64
  ReadRegStr $0 HKCU "${INNO_KEY}" "UninstallString"
  ${If} $0 == ""
    SetRegView 32
    ReadRegStr $0 HKCU "${INNO_KEY}" "UninstallString"
    SetRegView 64
  ${EndIf}
  ${If} $0 != ""
    MessageBox MB_OK|MB_ICONSTOP "Ya hay una instalación anterior de RustySnip (Inno Setup). Ciérrala, conserva una copia de tus archivos personales y desinstálala tú desde Aplicaciones instaladas de Windows. Después ejecuta este instalador. RustySnip no borrará tus ajustes ni capturas." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}

  ; The older PowerShell installer used the same user uninstall key.
  ; Upgrade only an installation proven to be our own NSIS installation.
  ReadRegStr $0 HKCU "${APP_KEY}" "UninstallString"
  ReadRegStr $1 HKCU "${APP_KEY}" "Installer"
  ReadRegStr $2 HKCU "${APP_KEY}" "InstallLocation"
  ${If} $0 != ""
  ${AndIf} $1 != "NSIS"
    MessageBox MB_OK|MB_ICONSTOP "Hay una instalación anterior de RustySnip. Desinstálala tú desde Aplicaciones instaladas después de guardar tus archivos personales. No se realizará una migración automática." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  ${If} $1 == "NSIS"
  ${AndIf} $2 != "$INSTDIR"
    MessageBox MB_OK|MB_ICONSTOP "La ubicación registrada no coincide con esta instalación. Desinstala la copia anterior antes de continuar." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  ${If} $1 != "NSIS"
    IfFileExists "$INSTDIR\*.*" unknown_directory 0
  ${EndIf}

  ; Do not force autostart on a new installation. Remember an existing
  ; explicitly enabled autostart for a future NSIS upgrade.
  ReadRegStr $3 HKCU "${RUN_KEY}" "RustySnip"
  ${If} $3 == '$\"$INSTDIR\rustysnip.exe$\"'
    !insertmacro SelectSection ${SEC_AUTOSTART}
  ${EndIf}
  Return

  unknown_directory:
    MessageBox MB_OK|MB_ICONSTOP "La carpeta de instalación de RustySnip contiene archivos de otra instalación. Muévela o haz una copia de seguridad antes de continuar; no se borrará automáticamente." /SD IDOK
    SetErrorLevel 1
    Abort
FunctionEnd

Function un.onInit
  SetShellVarContext current
  SetRegView 64
  ReadRegStr $0 HKCU "${APP_KEY}" "Installer"
  ReadRegStr $1 HKCU "${APP_KEY}" "InstallLocation"
  ; Never run this uninstaller from an arbitrary directory or against a
  ; legacy install whose registry key belongs to a different tool.
  ${If} $0 != "NSIS"
  ${OrIf} $1 != "$INSTDIR"
    MessageBox MB_OK|MB_ICONSTOP "No se ha identificado esta instalación de RustySnip. No se borrarán archivos." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  ${If} $INSTDIR != "$LOCALAPPDATA\Programs\RustySnip"
    MessageBox MB_OK|MB_ICONSTOP "Ruta de instalación no reconocida. No se borrarán archivos." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
FunctionEnd

Section "Uninstall"
  ; Abort if the binary is still locked, preserving registry/install state.
  Delete "$INSTDIR\rustysnip.exe"
  IfFileExists "$INSTDIR\rustysnip.exe" uninstall_locked 0

  ReadRegStr $0 HKCU "${RUN_KEY}" "RustySnip"
  ${If} $0 == '$\"$INSTDIR\rustysnip.exe$\"'
    DeleteRegValue HKCU "${RUN_KEY}" "RustySnip"
  ${EndIf}
  Delete "$SMPROGRAMS\RustySnip\RustySnip.lnk"
  RMDir "$SMPROGRAMS\RustySnip"
  Delete "$DESKTOP\RustySnip.lnk"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\DISTRIBUTION_NOTICE.md"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
  Delete "$INSTDIR\RELEASE_SOURCE_COMPLIANCE.md"
  Delete "$INSTDIR\RELEASE_WORKFLOW.md"
  Delete "$INSTDIR\Cargo.lock"
  Delete "$INSTDIR\NSIS-COPYING.txt"
  ; This is the installer-generated third-party documentation directory.
  RMDir /r "$INSTDIR\rust-notices"
  Delete "$INSTDIR\Uninstall.exe"
  DeleteRegKey HKCU "${APP_KEY}"
  RMDir "$INSTDIR"
  ; AppData, configuration, screenshots, recordings and any other user
  ; files are not removed. The install root is only removed if empty.
  Goto uninstall_done

  uninstall_locked:
    MessageBox MB_OK|MB_ICONSTOP "Cierra RustySnip antes de desinstalar. No se forzará el cierre." /SD IDOK
    SetErrorLevel 1
    Abort
  uninstall_done:
SectionEnd
