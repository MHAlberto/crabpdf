Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "WinVer.nsh"
!include "x64.nsh"
!include "Sections.nsh"
!define PRODUCT_KEY "Software\CrabPDF\Installations\${ARCH}"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\CrabPDF-${ARCH}"
!define PROGID "CrabPDF.${ARCH}"
!define APP_NAME "CrabPDF (${ARCH})"
!define CAPABILITIES_KEY "${PRODUCT_KEY}\Capabilities"
!define REGISTERED_APPS_KEY "Software\RegisteredApplications"
!define OPEN_COMMAND '"$INSTDIR\crabpdf.exe" -- "%1"'
!define LEGACY_OPEN_COMMAND '"$INSTDIR\crabpdf.exe" "%1"'
Name "CrabPDF ${VERSION} (${ARCH})"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\CrabPDF-${ARCH}"
InstallDirRegKey HKCU "${PRODUCT_KEY}" "InstallLocation"
RequestExecutionLevel user
ManifestSupportedOS Win10
ManifestDPIAware true
SetCompressor /SOLID lzma
SetCompressorDictSize 16
SetDatablockOptimize on
SetFont "Segoe UI" 9
BrandingText "CrabPDF · ${VERSION} · ${ARCH}"
ShowInstDetails show
ShowUninstDetails show
Var IsUpdate
Var StageDir
Var CommitResult
Var AssociationConflict
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1033 "ProductName" "CrabPDF"
VIAddVersionKey /LANG=1033 "FileDescription" "CrabPDF installer (${ARCH})"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "CrabPDF contributors · MIT"
!define MUI_ICON "${BRANDING}\crabpdf.ico"
!define MUI_UNICON "${BRANDING}\crabpdf.ico"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "${BRANDING}\installer-header.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${BRANDING}\installer-sidebar.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${BRANDING}\installer-sidebar.bmp"
!define MUI_TEXTCOLOR "19212D"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "$(WelcomeTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(WelcomeText)"
!define MUI_FINISHPAGE_TITLE "$(FinishTitle)"
!define MUI_FINISHPAGE_TEXT "$(FinishText)"
!define MUI_FINISHPAGE_RUN "$INSTDIR\crabpdf.exe"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!define MUI_FINISHPAGE_RUN_TEXT "$(LaunchText)"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForUpdate
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForUpdate
!insertmacro MUI_PAGE_LICENSE "${LICENSE}"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForUpdate
!insertmacro MUI_PAGE_COMPONENTS
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForUpdate
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_WELCOME
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "English"
LangString WelcomeTitle ${LANG_SPANISH} "Tu próxima lectura empieza aquí"
LangString WelcomeTitle ${LANG_ENGLISH} "Your next read starts here"
LangString WelcomeText ${LANG_SPANISH} "Bienvenido a CrabPDF.$\r$\n$\r$\nUn lector de documentos ligero, local y sin cuentas.$\r$\n$\r$\nSe instalará solo para tu usuario. Puedes elegir los accesos directos y la carpeta.$\r$\n$\r$\n${VERSION} · En desarrollo · Windows ${ARCH}$\r$\n${SIGNATURE_LABEL}"
LangString WelcomeText ${LANG_ENGLISH} "Welcome to CrabPDF.$\r$\n$\r$\nA lightweight document reader. Local, with no accounts.$\r$\n$\r$\nInstalls for your user only. Choose your shortcuts and destination.$\r$\n$\r$\n${VERSION} · Development · Windows ${ARCH}$\r$\n${SIGNATURE_LABEL}"
LangString FinishTitle ${LANG_SPANISH} "Todo listo para leer"
LangString FinishTitle ${LANG_ENGLISH} "Ready to read"
LangString FinishText ${LANG_SPANISH} "CrabPDF ya está instalado.$\r$\n$\r$\nTus preferencias y marcas se guardan por separado y se conservarán al desinstalar.$\r$\n$\r$\nF11 activa la pantalla completa.$\r$\nCtrl+O abre un documento."
LangString FinishText ${LANG_ENGLISH} "CrabPDF is installed.$\r$\n$\r$\nPreferences and annotations are stored separately and preserved when uninstalling.$\r$\n$\r$\nF11 enters fullscreen.$\r$\nCtrl+O opens a document."
LangString LaunchText ${LANG_SPANISH} "Abrir CrabPDF"
LangString LaunchText ${LANG_ENGLISH} "Open CrabPDF"
LangString ReaderName ${LANG_SPANISH} "Lector y formatos compatibles (obligatorio)"
LangString ReaderName ${LANG_ENGLISH} "Reader and supported formats (required)"
LangString MenuName ${LANG_SPANISH} "Acceso en el menú Inicio"
LangString MenuName ${LANG_ENGLISH} "Start menu shortcut"
LangString DesktopName ${LANG_SPANISH} "Acceso en el escritorio"
LangString DesktopName ${LANG_ENGLISH} "Desktop shortcut"
LangString OpenWithName ${LANG_SPANISH} "Registrar como lector de PDF y libros"
LangString OpenWithName ${LANG_ENGLISH} "Register as a PDF and ebook reader"
LangString AssociationError ${LANG_SPANISH} "Los archivos de CrabPDF se instalaron. Falta completar el registro de archivos. Puedes repararlo desde Preferencias."
LangString AssociationError ${LANG_ENGLISH} "CrabPDF files were installed. File registration is pending. You can repair it in Preferences."
LangString UnsafePath ${LANG_SPANISH} "Elige una carpeta nueva o una instalación CrabPDF de la misma arquitectura."
LangString UnsafePath ${LANG_ENGLISH} "Choose a new folder or a CrabPDF installation of the same architecture."
LangString CloseReader ${LANG_SPANISH} "Cierra CrabPDF antes de actualizar o desinstalar y vuelve a intentarlo."
LangString CloseReader ${LANG_ENGLISH} "Close CrabPDF before updating or uninstalling, then try again."
LangString RetryUpdate ${LANG_SPANISH} "Cierra las demás ventanas de CrabPDF y vuelve a intentar la actualización."
LangString RetryUpdate ${LANG_ENGLISH} "Close the other CrabPDF windows, then retry the update."
LangString SetupBusy ${LANG_SPANISH} "Ya hay una instalación o desinstalación de CrabPDF en curso."
LangString SetupBusy ${LANG_ENGLISH} "CrabPDF is already being installed or uninstalled."
!ifdef SIGN_THUMBPRINT
!uninstfinalize '"${POWERSHELL}" -NoProfile -ExecutionPolicy Bypass -File "${SIGN_SCRIPT}" -CertificateThumbprint "${SIGN_THUMBPRINT}" -Path "%1"' = 0
!endif

!macro LockSetup
  ; Keep the mutex handle until this process exits.
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\CrabPDF-Setup-${ARCH}") p .r1 ?e'
  Pop $2
  ${If} $1 == 0
  ${OrIf} $2 == 183
    MessageBox MB_OK|MB_ICONSTOP "$(SetupBusy)" /SD IDOK
    SetErrorLevel 6
    Abort
  ${EndIf}
!macroend

; Software and the non-COM parts of Software\Classes under HKCU are shared
; between WOW64 views. Both builds are named crabpdf.exe, so use each build's
; ProgIDs for Open With instead of sharing Classes\Applications\crabpdf.exe.
!macro EachAssociation ACTION
  !insertmacro ${ACTION} ".pdf"  "${PROGID}"      "PDF document" 210 -102
  !insertmacro ${ACTION} ".epub" "${PROGID}.epub" "EPUB ebook"    211 0
  !insertmacro ${ACTION} ".djvu" "${PROGID}.djvu" "DjVu document" 212 0
  !insertmacro ${ACTION} ".djv"  "${PROGID}.djv"  "DjVu document" 212 0
  !insertmacro ${ACTION} ".cbz"  "${PROGID}.cbz"  "Comic book"   213 0
  !insertmacro ${ACTION} ".cbr"  "${PROGID}.cbr"  "Comic book"   213 0
  !insertmacro ${ACTION} ".cb7"  "${PROGID}.cb7"  "Comic book"   213 0
  !insertmacro ${ACTION} ".cbt"  "${PROGID}.cbt"  "Comic book"   213 0
!macroend

!macro CheckAssociation EXT ID LABEL RESOURCE ICON
  ReadRegStr $0 HKCU "Software\Classes\${ID}\shell\open\command" ""
  ${If} $0 != ""
  ${AndIf} $0 != '${OPEN_COMMAND}'
  ${AndIf} $0 != '${LEGACY_OPEN_COMMAND}'
    StrCpy $AssociationConflict 1
  ${EndIf}
!macroend

!macro WriteAssociation EXT ID LABEL RESOURCE ICON
  WriteRegStr HKCU "Software\Classes\${ID}" "" "${LABEL}"
  WriteRegStr HKCU "Software\Classes\${ID}" "FriendlyTypeName" "@$INSTDIR\crabpdf.exe,-${RESOURCE}"
  WriteRegStr HKCU "Software\Classes\${ID}\DefaultIcon" "" '"$INSTDIR\crabpdf.exe",${ICON}'
  WriteRegStr HKCU "Software\Classes\${ID}\Application" "ApplicationName" "${APP_NAME}"
  WriteRegStr HKCU "Software\Classes\${ID}\Application" "ApplicationIcon" '"$INSTDIR\crabpdf.exe",0'
  WriteRegStr HKCU "Software\Classes\${ID}\shell" "" "open"
  WriteRegStr HKCU "Software\Classes\${ID}\shell\open\command" "" '${OPEN_COMMAND}'
  WriteRegStr HKCU "Software\Classes\${EXT}\OpenWithProgids" "${ID}" ""
  WriteRegStr HKCU "${CAPABILITIES_KEY}\FileAssociations" "${EXT}" "${ID}"
!macroend

!macro RemoveAssociation EXT ID LABEL RESOURCE ICON
  ReadRegStr $0 HKCU "Software\Classes\${ID}\shell\open\command" ""
  ${If} $0 == ""
  ${OrIf} $0 == '${OPEN_COMMAND}'
  ${OrIf} $0 == '${LEGACY_OPEN_COMMAND}'
    ; OpenWithProgids is shared with other apps and the other build.
    DeleteRegValue HKCU "Software\Classes\${EXT}\OpenWithProgids" "${ID}"
    DeleteRegKey HKCU "Software\Classes\${ID}"
  ${EndIf}
!macroend

!macro VerifyRemovedAssociation EXT ID LABEL RESOURCE ICON
  ReadRegStr $0 HKCU "Software\Classes\${EXT}\OpenWithProgids" "${ID}"
  ${IfNot} ${Errors}
    StrCpy $AssociationConflict 1
  ${EndIf}
!macroend

!macro ApplyAssociations SELECTED
  ClearErrors
  ReadRegStr $0 HKCU "${PRODUCT_KEY}" "InstallLocation"
  ${If} $0 != "$INSTDIR"
    SetErrors
  ${Else}
    StrCpy $AssociationConflict 0
    ${If} ${SELECTED} == 1
      ; Check all ProgIDs before writing any of them.
      !insertmacro EachAssociation CheckAssociation
      ClearErrors
      ${If} $AssociationConflict == 1
        SetErrors
      ${Else}
        WriteRegStr HKCU "${CAPABILITIES_KEY}" "ApplicationName" "${APP_NAME}"
        WriteRegStr HKCU "${CAPABILITIES_KEY}" "ApplicationDescription" "Read PDFs, ebooks and comics with CrabPDF."
        WriteRegStr HKCU "${CAPABILITIES_KEY}" "ApplicationIcon" '"$INSTDIR\crabpdf.exe",0'
        !insertmacro EachAssociation WriteAssociation
        ${If} ${Errors}
          SetErrors
        ${Else}
          WriteRegStr HKCU "${REGISTERED_APPS_KEY}" "${APP_NAME}" "${CAPABILITIES_KEY}"
        ${EndIf}
      ${EndIf}
    ${Else}
      ReadRegStr $0 HKCU "${REGISTERED_APPS_KEY}" "${APP_NAME}"
      ${If} $0 == "${CAPABILITIES_KEY}"
        DeleteRegValue HKCU "${REGISTERED_APPS_KEY}" "${APP_NAME}"
      ${EndIf}
      DeleteRegKey HKCU "${CAPABILITIES_KEY}"
      !insertmacro EachAssociation RemoveAssociation
      ; Deleting absent values is expected. Check whether named registrations remain.
      !insertmacro EachAssociation VerifyRemovedAssociation
      ReadRegStr $0 HKCU "${REGISTERED_APPS_KEY}" "${APP_NAME}"
      ${If} $0 == "${CAPABILITIES_KEY}"
        StrCpy $AssociationConflict 1
      ${EndIf}
      ClearErrors
      ${If} $AssociationConflict == 1
        SetErrors
      ${EndIf}
    ${EndIf}
    ; IfErrors consumes the flag. Preserve registry errors for the caller and
    ; notify Explorer after reconciling the requested registration.
    ${If} ${Errors}
      SetErrors
    ${Else}
      ; SHCNE_ASSOCCHANGED, SHCNF_IDLIST.
      System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
      ClearErrors
    ${EndIf}
  ${EndIf}
!macroend

; Sections precede callbacks so their numeric identifiers are defined.
Section "$(ReaderName)" READER
  SectionIn RO
  Call RecoverInstallation
  Call ValidateDestination
  Call WaitForReader
  ${GetParent} "$INSTDIR" $0
  CreateDirectory "$0"
  ClearErrors
  GetTempFileName $StageDir "$0"
  IfErrors stage_failed
  Delete "$StageDir"
  IfErrors stage_failed
  CreateDirectory "$StageDir"
  IfErrors stage_failed
  SetOverwrite on
  !include "${INCLUDE_DIR}\install-files.nsh"
  WriteINIStr "$StageDir\crabpdf-install.ini" "CrabPDF" "Product" "CrabPDF"
  WriteINIStr "$StageDir\crabpdf-install.ini" "CrabPDF" "Architecture" "${ARCH}"
  WriteINIStr "$StageDir\crabpdf-install.ini" "CrabPDF" "Version" "${VERSION}"
  WriteINIStr "$StageDir\crabpdf-install.ini" "CrabPDF" "AssociationMaintenance" "1"
  Call WriteStagedIntegration
  WriteINIStr "$StageDir\crabpdf-install.ini" "CrabPDF" "AssociationsPending" "1"
  WriteUninstaller "$StageDir\uninstall.exe"
  IfErrors stage_failed
  SetOutPath "$TEMP"
  Call ExtractCommitTool
  nsExec::ExecToLog '"$PLUGINSDIR\crabpdf-install-commit.exe" "${ARCH}" "$INSTDIR" "$StageDir"'
  Pop $CommitResult
  StrCmp $CommitResult 0 installed_files
  stage_failed:
  SetOutPath "$TEMP"
  StrCmp $StageDir "" +2
    RMDir /r "$StageDir"
  SetErrorLevel 5
  Abort
  installed_files:
  SetOutPath "$INSTDIR"
  WriteRegStr HKCU "${PRODUCT_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "CrabPDF (${ARCH})"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "CrabPDF contributors"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\crabpdf.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/MHAlberto/crabpdf"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" ${INSTALLED_KIB}
  Call ApplyInstalledAssociations
SectionEnd
Section "$(MenuName)" MENU
  CreateDirectory "$SMPROGRAMS\CrabPDF (${ARCH})"
  CreateShortcut "$SMPROGRAMS\CrabPDF (${ARCH})\CrabPDF.lnk" "$INSTDIR\crabpdf.exe"
  WriteINIStr "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Menu" "1"
SectionEnd
Section /o "$(DesktopName)" DESKTOP
  CreateShortcut "$DESKTOP\CrabPDF (${ARCH}).lnk" "$INSTDIR\crabpdf.exe"
  WriteINIStr "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Desktop" "1"
SectionEnd
Section "$(OpenWithName)" OPENWITH
  ; Applied to either state by the reader section after its staged commit.
SectionEnd
!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
!insertmacro MUI_DESCRIPTION_TEXT ${READER} "PDF, EPUB, cómics y otros formatos. Incluye motor, herramientas y licencias."
!insertmacro MUI_DESCRIPTION_TEXT ${MENU} "Abre CrabPDF desde Inicio."
!insertmacro MUI_DESCRIPTION_TEXT ${DESKTOP} "Crea un acceso directo para tu usuario."
!insertmacro MUI_DESCRIPTION_TEXT ${OPENWITH} "Añade una opción sin cambiar tu lector predeterminado."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function ApplyInstalledAssociations
  SectionGetFlags ${OPENWITH} $R0
  IntOp $R0 $R0 & ${SF_SELECTED}
  !insertmacro ApplyAssociations $R0
  IfErrors association_pending
  WriteINIStr "$INSTDIR\crabpdf-install.ini" "CrabPDF" "AssociationsPending" "0"
  IfErrors association_pending
  Return
  association_pending:
  DetailPrint "$(AssociationError)"
  MessageBox MB_OK|MB_ICONEXCLAMATION "$(AssociationError)" /SD IDOK
  SetErrorLevel 7
FunctionEnd

Function WriteStagedIntegration
  SectionGetFlags ${MENU} $1
  IntOp $1 $1 & ${SF_SELECTED}
  WriteINIStr "$StageDir\crabpdf-install.ini" "CrabPDF" "Menu" $1
  SectionGetFlags ${DESKTOP} $1
  IntOp $1 $1 & ${SF_SELECTED}
  WriteINIStr "$StageDir\crabpdf-install.ini" "CrabPDF" "Desktop" $1
  SectionGetFlags ${OPENWITH} $1
  IntOp $1 $1 & ${SF_SELECTED}
  WriteINIStr "$StageDir\crabpdf-install.ini" "CrabPDF" "OpenWith" $1
FunctionEnd

Function ExtractCommitTool
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  ClearErrors
  File "${INCLUDE_DIR}\crabpdf-install-commit.exe"
  IfErrors 0 +3
    SetErrorLevel 5
    Abort
FunctionEnd

Function RecoverInstallation
  IfFileExists "$INSTDIR.crabpdf-update" 0 recover_done
  Call ExtractCommitTool
  nsExec::ExecToLog '"$PLUGINSDIR\crabpdf-install-commit.exe" "${ARCH}" "$INSTDIR"'
  Pop $CommitResult
  StrCmp $CommitResult 0 recover_done
  SetErrorLevel 5
  Abort
  recover_done:
FunctionEnd

Function .onInit
  SetShellVarContext current
  SetRegView 32
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "CrabPDF necesita Windows 10 o posterior." /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
!if "${ARCH}" == "x64"
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "Usa el instalador x86 en Windows de 32 bits." /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
!endif
  !insertmacro LockSetup
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $IsUpdate 1
    ReadRegStr $2 HKCU "${PRODUCT_KEY}" "InstallLocation"
    ${If} $2 == ""
    ${OrIf} $2 != $INSTDIR
      MessageBox MB_OK|MB_ICONSTOP "$(UnsafePath)" /SD IDOK
      SetErrorLevel 3
      Abort
    ${EndIf}
  ${EndIf}
  Call RecoverInstallation
  ReadINIStr $1 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Architecture"
  ReadINIStr $2 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Product"
  ${If} $1 == "${ARCH}"
  ${AndIf} $2 == "CrabPDF"
    ReadINIStr $1 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Menu"
    SectionSetFlags ${MENU} $1
    ReadINIStr $1 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Desktop"
    SectionSetFlags ${DESKTOP} $1
    ReadINIStr $1 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "OpenWith"
    SectionSetFlags ${OPENWITH} $1
  ${ElseIf} $IsUpdate == 1
    MessageBox MB_OK|MB_ICONSTOP "$(UnsafePath)" /SD IDOK
    SetErrorLevel 3
    Abort
  ${EndIf}
  ; Automated checks avoid user shortcuts.
  ClearErrors
  ${GetOptions} $0 "/NOINTEGRATION" $1
  ${IfNot} ${Errors}
    SectionSetFlags ${MENU} 0
    SectionSetFlags ${DESKTOP} 0
    SectionSetFlags ${OPENWITH} 0
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/NOASSOCIATIONS" $1
  ${IfNot} ${Errors}
    SectionSetFlags ${OPENWITH} 0
  ${EndIf}
FunctionEnd

Function SkipForUpdate
  ${If} $IsUpdate == 1
    Abort
  ${EndIf}
FunctionEnd

Function WaitForReader
  IfFileExists "$INSTDIR\crabpdf.exe" 0 done
  retry:
  StrCpy $1 0
  check:
  ClearErrors
  FileOpen $0 "$INSTDIR\crabpdf.exe" a
  ${IfNot} ${Errors}
    FileClose $0
    Goto done
  ${EndIf}
  ${If} $IsUpdate == 1
    ${If} $1 < 40
      Sleep 250
      IntOp $1 $1 + 1
      Goto check
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(RetryUpdate)" /SD IDCANCEL IDRETRY retry
  ${Else}
    MessageBox MB_OK|MB_ICONSTOP "$(CloseReader)" /SD IDOK
  ${EndIf}
  SetErrorLevel 4
  Abort
  done:
FunctionEnd

Function .onVerifyInstDir
  System::Call 'kernel32::GetFullPathNameW(w "$INSTDIR", i ${NSIS_MAX_STRLEN}, w .r2, p 0) i .r3'
  ${If} $3 == 0
  ${OrIf} $3 >= ${NSIS_MAX_STRLEN}
    SetErrorLevel 3
    Abort
  ${EndIf}
  StrCpy $INSTDIR $2
  IfFileExists "$INSTDIR\." 0 valid
  ReadINIStr $0 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Architecture"
  ReadINIStr $1 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Product"
  ${If} $0 != "${ARCH}"
  ${OrIf} $1 != "CrabPDF"
    Abort
  ${EndIf}
  valid:
FunctionEnd

Function ValidateDestination
  System::Call 'kernel32::GetFullPathNameW(w "$INSTDIR", i ${NSIS_MAX_STRLEN}, w .r2, p 0) i .r3'
  ${If} $3 == 0
  ${OrIf} $3 >= ${NSIS_MAX_STRLEN}
    SetErrorLevel 3
    Abort
  ${EndIf}
  StrCpy $INSTDIR $2
  ${GetRoot} "$INSTDIR" $0
  ${If} $INSTDIR == ""
  ${OrIf} $INSTDIR == "$0\"
    SetErrorLevel 3
    Abort
  ${EndIf}
  ReadRegStr $0 HKCU "${PRODUCT_KEY}" "InstallLocation"
  ${If} $0 != ""
  ${AndIf} $0 != "$INSTDIR"
    MessageBox MB_OK|MB_ICONSTOP "$(UnsafePath)" /SD IDOK
    SetErrorLevel 3
    Abort
  ${EndIf}
  IfFileExists "$INSTDIR\." 0 valid
  ReadINIStr $0 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Architecture"
  ReadINIStr $1 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Product"
  ${If} $0 != "${ARCH}"
  ${OrIf} $1 != "CrabPDF"
    MessageBox MB_OK|MB_ICONSTOP "$(UnsafePath)" /SD IDOK
    SetErrorLevel 3
    Abort
  ${EndIf}
  valid:
FunctionEnd

Function un.onInit
  SetShellVarContext current
  SetRegView 32
  !insertmacro LockSetup
  ReadINIStr $0 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Product"
  ReadINIStr $1 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Architecture"
  ${If} $0 != "CrabPDF"
  ${OrIf} $1 != "${ARCH}"
    SetErrorLevel 3
    Abort
  ${EndIf}
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/ASSOCIATIONS=" $R1
  ${IfNot} ${Errors}
    ReadINIStr $0 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "AssociationMaintenance"
    ReadINIStr $1 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Version"
    ${If} $0 != "1"
    ${OrIf} $1 != "${VERSION}"
      SetErrorLevel 7
      Quit
    ${EndIf}
    ${If} $R1 == "on"
      StrCpy $R0 1
    ${ElseIf} $R1 == "off"
      StrCpy $R0 0
    ${ElseIf} $R1 == "repair"
      ReadINIStr $R0 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "OpenWith"
      ${If} $R0 != "0"
      ${AndIf} $R0 != "1"
        SetErrorLevel 7
        Quit
      ${EndIf}
    ${Else}
      SetErrorLevel 7
      Quit
    ${EndIf}
    IfFileExists "$INSTDIR\crabpdf.exe" 0 association_failed
    ClearErrors
    WriteINIStr "$INSTDIR\crabpdf-install.ini" "CrabPDF" "AssociationsPending" "1"
    IfErrors association_failed
    !insertmacro ApplyAssociations $R0
    IfErrors association_failed
    WriteINIStr "$INSTDIR\crabpdf-install.ini" "CrabPDF" "OpenWith" "$R0"
    IfErrors association_failed
    WriteINIStr "$INSTDIR\crabpdf-install.ini" "CrabPDF" "AssociationsPending" "0"
    IfErrors association_failed
    SetErrorLevel 0
    Quit
    association_failed:
    SetErrorLevel 7
    Quit
  ${EndIf}
  IfFileExists "$INSTDIR\crabpdf.exe" 0 unlocked
  ClearErrors
  FileOpen $0 "$INSTDIR\crabpdf.exe" a
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONSTOP "$(CloseReader)" /SD IDOK
    SetErrorLevel 4
    Abort
  ${EndIf}
  FileClose $0
  unlocked:
FunctionEnd

Section "Uninstall"
  ; No recursive deletion: only this build's manifest and owned integration.
  !include "${INCLUDE_DIR}\uninstall-files.nsh"
  ReadINIStr $0 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Menu"
  ${If} $0 == "1"
    Delete "$SMPROGRAMS\CrabPDF (${ARCH})\CrabPDF.lnk"
    RMDir "$SMPROGRAMS\CrabPDF (${ARCH})"
  ${EndIf}
  ReadINIStr $0 "$INSTDIR\crabpdf-install.ini" "CrabPDF" "Desktop"
  ${If} $0 == "1"
    Delete "$DESKTOP\CrabPDF (${ARCH}).lnk"
  ${EndIf}
  !insertmacro ApplyAssociations 0
  Delete "$INSTDIR\crabpdf-install.ini"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  ReadRegStr $0 HKCU "${PRODUCT_KEY}" "InstallLocation"
  ${If} $0 == "$INSTDIR"
    DeleteRegKey HKCU "${PRODUCT_KEY}"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
  ${EndIf}
SectionEnd
