; SPDX-License-Identifier: GPL-3.0-only
; Copyright (C) 2026 Tremors and contributors
Unicode true
Target amd64-unicode
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
SetCompressorDictSize 32

!include "MUI2.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!include "Sections.nsh"

!define APP_NAME "Mixdio"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Mixdio"
!define CLASSES "Software\Classes"
!define CAPABILITIES "Software\Tremors\Mixdio\Capabilities"
!define SHCNE_ASSOCCHANGED 0x08000000

; Every file type below, for offering Mixdio in "Open with". Video containers that rarely hold
; music are left out. A test in the desktop crate compares this list to what the app reads.
!macro ForEachType ACTION
    !insertmacro ${ACTION} "mp3" "Mixdio.Audio"
    !insertmacro ${ACTION} "mp2" "Mixdio.Audio"
    !insertmacro ${ACTION} "mp1" "Mixdio.Audio"
    !insertmacro ${ACTION} "mpa" "Mixdio.Audio"
    !insertmacro ${ACTION} "flac" "Mixdio.Audio"
    !insertmacro ${ACTION} "wav" "Mixdio.Audio"
    !insertmacro ${ACTION} "aif" "Mixdio.Audio"
    !insertmacro ${ACTION} "aiff" "Mixdio.Audio"
    !insertmacro ${ACTION} "aifc" "Mixdio.Audio"
    !insertmacro ${ACTION} "caf" "Mixdio.Audio"
    !insertmacro ${ACTION} "ogg" "Mixdio.Audio"
    !insertmacro ${ACTION} "oga" "Mixdio.Audio"
    !insertmacro ${ACTION} "opus" "Mixdio.Audio"
    !insertmacro ${ACTION} "m4a" "Mixdio.Audio"
    !insertmacro ${ACTION} "m4b" "Mixdio.Audio"
    !insertmacro ${ACTION} "aac" "Mixdio.Audio"
    !insertmacro ${ACTION} "alac" "Mixdio.Audio"
    !insertmacro ${ACTION} "mka" "Mixdio.Audio"
    !insertmacro ${ACTION} "wv" "Mixdio.Audio"
    !insertmacro ${ACTION} "ape" "Mixdio.Audio"
    !insertmacro ${ACTION} "dsf" "Mixdio.Audio"
    !insertmacro ${ACTION} "dff" "Mixdio.Audio"
    !insertmacro ${ACTION} "cue" "Mixdio.Playlist"
    !insertmacro ${ACTION} "m3u" "Mixdio.Playlist"
    !insertmacro ${ACTION} "m3u8" "Mixdio.Playlist"
!macroend

; Only offers Mixdio. The app that opens a file by default is the listener's choice in Windows.
!macro OfferType EXTENSION PROGID
    WriteRegStr HKCU "${CLASSES}\.${EXTENSION}\OpenWithProgids" "${PROGID}" ""
    WriteRegStr HKCU "${CLASSES}\Applications\mixdio.exe\SupportedTypes" ".${EXTENSION}" ""
    WriteRegStr HKCU "${CAPABILITIES}\FileAssociations" ".${EXTENSION}" "${PROGID}"
!macroend

; Other apps share the extension's key, so only what Mixdio wrote there goes.
!macro WithdrawType EXTENSION PROGID
    DeleteRegValue HKCU "${CLASSES}\.${EXTENSION}\OpenWithProgids" "${PROGID}"
    DeleteRegKey /ifempty HKCU "${CLASSES}\.${EXTENSION}\OpenWithProgids"
    DeleteRegKey /ifempty HKCU "${CLASSES}\.${EXTENSION}"
!macroend

!macro DescribeKind PROGID LABEL
    WriteRegStr HKCU "${CLASSES}\${PROGID}" "" "${LABEL}"
    WriteRegStr HKCU "${CLASSES}\${PROGID}\DefaultIcon" "" "$INSTDIR\mixdio.exe,0"
    WriteRegStr HKCU "${CLASSES}\${PROGID}\shell" "" "open"
    WriteRegStr HKCU "${CLASSES}\${PROGID}\shell\open" "FriendlyAppName" "${APP_NAME}"
    WriteRegStr HKCU "${CLASSES}\${PROGID}\shell\open" "MultiSelectModel" "Player"
    WriteRegStr HKCU "${CLASSES}\${PROGID}\shell\open\command" "" '"$INSTDIR\mixdio.exe" "%1"'
    WriteRegStr HKCU "${CLASSES}\${PROGID}\shell\enqueue" "" "Add to Mixdio queue"
    WriteRegStr HKCU "${CLASSES}\${PROGID}\shell\enqueue" "MultiSelectModel" "Player"
    WriteRegStr HKCU "${CLASSES}\${PROGID}\shell\enqueue\command" "" '"$INSTDIR\mixdio.exe" --enqueue "%1"'
!macroend

; Explorer keeps old icons and menus until it hears about changes.
!macro TellExplorer
    System::Call 'shell32::SHChangeNotify(i ${SHCNE_ASSOCCHANGED}, i 0, p 0, p 0)'
!macroend

; A running app cannot be replaced or removed. Opening it for writing finds out.
!macro WaitUntilClosed PREFIX
Function ${PREFIX}WaitUntilClosed
    retry:
        IfFileExists "$INSTDIR\mixdio.exe" 0 closed
        ClearErrors
        FileOpen $0 "$INSTDIR\mixdio.exe" a
        IfErrors running
        FileClose $0
        Goto closed
    running:
        MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Mixdio is still running. Quit it, then try again.$\r$\n$\r$\nIt may be playing in the notification area next to the clock." /SD IDCANCEL IDRETRY retry
        SetErrorLevel 2
        Abort "Mixdio is still running."
    closed:
FunctionEnd
!macroend
!insertmacro WaitUntilClosed ""
!insertmacro WaitUntilClosed "un."

Name "${APP_NAME} ${APP_VERSION}"
OutFile "${OUTPUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Mixdio"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "ProductVersion" "${APP_VERSION}"
VIAddVersionKey "FileVersion" "${APP_VERSION}.0"
VIAddVersionKey "FileDescription" "Mixdio Windows Installer"
VIAddVersionKey "LegalCopyright" "Copyright 2026 Tremors and contributors; GPL-3.0-only"

!define MUI_ICON "${REPOSITORY_ROOT}\assets\Mixdio.ico"
!define MUI_UNICON "${REPOSITORY_ROOT}\assets\Mixdio.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${REPOSITORY_ROOT}\assets\installer.bmp"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_WELCOMEPAGE_TEXT "Install Mixdio ${APP_VERSION} for your Windows account.$\r$\n$\r$\nMusic files and library data are kept separately from application files."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${PAYLOAD_DIR}\LICENSE.md"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\mixdio.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_OK|MB_ICONSTOP "Mixdio requires 64-bit Windows." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
    SetRegView 64
    SetShellVarContext current
    ${IfNot} ${AtLeastWin10}
        MessageBox MB_OK|MB_ICONSTOP "Mixdio requires Windows 10 version 1903 or newer." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
    ReadRegStr $0 HKLM "Software\Microsoft\Windows NT\CurrentVersion" "CurrentBuildNumber"
    IntCmp $0 18362 supported unsupported supported
    unsupported:
        MessageBox MB_OK|MB_ICONSTOP "Mixdio requires Windows 10 version 1903 or newer." /SD IDOK
        SetErrorLevel 1
        Abort
    supported:
FunctionEnd

Section "Mixdio" SectionApp
    SectionIn RO
    Call WaitUntilClosed
    SetOutPath "$INSTDIR"
    File "${PAYLOAD_DIR}\mixdio.exe"
    File "${PAYLOAD_DIR}\LICENSE.md"
    File "${PAYLOAD_DIR}\SOURCE.txt"
    File "${PAYLOAD_DIR}\NSIS-LICENSES.txt"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateDirectory "$SMPROGRAMS\Mixdio"
    CreateShortcut "$SMPROGRAMS\Mixdio\Mixdio.lnk" "$INSTDIR\mixdio.exe"
    CreateShortcut "$SMPROGRAMS\Mixdio\Uninstall Mixdio.lnk" "$INSTDIR\Uninstall.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Tremors"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\mixdio.exe,0"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
    WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '$\"$INSTDIR\Uninstall.exe$\" /S'
    WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/qtremors/tremors-music"
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" ${INSTALLED_SIZE_KB}
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Desktop shortcut" SectionDesktop
    CreateShortcut "$DESKTOP\Mixdio.lnk" "$INSTDIR\mixdio.exe"
SectionEnd

Section "Open music files" SectionFiles
    !insertmacro DescribeKind "Mixdio.Audio" "Audio file"
    !insertmacro DescribeKind "Mixdio.Playlist" "Playlist"
    WriteRegStr HKCU "${CLASSES}\Applications\mixdio.exe" "FriendlyAppName" "${APP_NAME}"
    WriteRegStr HKCU "${CLASSES}\Applications\mixdio.exe\shell\open\command" "" '"$INSTDIR\mixdio.exe" "%1"'
    WriteRegStr HKCU "${CAPABILITIES}" "ApplicationName" "${APP_NAME}"
    WriteRegStr HKCU "${CAPABILITIES}" "ApplicationDescription" "Plays the music on this computer."
    WriteRegStr HKCU "${CAPABILITIES}" "ApplicationIcon" "$INSTDIR\mixdio.exe,0"
    WriteRegStr HKCU "Software\RegisteredApplications" "Mixdio" "${CAPABILITIES}"
    !insertmacro ForEachType OfferType
    !insertmacro TellExplorer
SectionEnd

Section /o "Play folders from their menu" SectionFolders
    WriteRegStr HKCU "${CLASSES}\Directory\shell\Mixdio" "" "Play with Mixdio"
    WriteRegStr HKCU "${CLASSES}\Directory\shell\Mixdio" "Icon" "$INSTDIR\mixdio.exe,0"
    WriteRegStr HKCU "${CLASSES}\Directory\shell\Mixdio\command" "" '"$INSTDIR\mixdio.exe" "%1"'
    !insertmacro TellExplorer
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
    !insertmacro MUI_DESCRIPTION_TEXT ${SectionApp} "The app and its Start menu entry."
    !insertmacro MUI_DESCRIPTION_TEXT ${SectionDesktop} "A shortcut on the desktop."
    !insertmacro MUI_DESCRIPTION_TEXT ${SectionFiles} "Offer Mixdio under $\"Open with$\" for music and playlists. Your default player stays the same."
    !insertmacro MUI_DESCRIPTION_TEXT ${SectionFolders} "Add $\"Play with Mixdio$\" to the menu of every folder."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.onInit
    SetRegView 64
    SetShellVarContext current
FunctionEnd

Section "Uninstall"
    Call un.WaitUntilClosed
    Delete "$DESKTOP\Mixdio.lnk"
    Delete "$SMPROGRAMS\Mixdio\Mixdio.lnk"
    Delete "$SMPROGRAMS\Mixdio\Uninstall Mixdio.lnk"
    RMDir "$SMPROGRAMS\Mixdio"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    !insertmacro ForEachType WithdrawType
    DeleteRegKey HKCU "${CLASSES}\Mixdio.Audio"
    DeleteRegKey HKCU "${CLASSES}\Mixdio.Playlist"
    DeleteRegKey HKCU "${CLASSES}\Applications\mixdio.exe"
    DeleteRegKey HKCU "${CLASSES}\Directory\shell\Mixdio"
    DeleteRegValue HKCU "Software\RegisteredApplications" "Mixdio"
    DeleteRegKey HKCU "Software\Tremors\Mixdio"
    DeleteRegKey /ifempty HKCU "Software\Tremors"
    !insertmacro TellExplorer
    Delete "$INSTDIR\mixdio.exe"
    Delete "$INSTDIR\LICENSE.md"
    Delete "$INSTDIR\SOURCE.txt"
    Delete "$INSTDIR\NSIS-LICENSES.txt"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
SectionEnd
