Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"

!ifndef APP_VERSION
    !error "Pass APP_VERSION from Cargo.toml."
!endif
!ifndef APP_EXE
    !error "Pass the path to the built Windows x64 executable as APP_EXE."
!endif
!ifndef SETUP_EXE
    !define SETUP_EXE "Drive_Player_Setup_x64.exe"
!endif

!define PRODUCT "Drive Player"
!define APP_KEY "Software\Drive Player"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Drive Player"
!define APP_ICON "..\assets\drive-player.ico"

Name "${PRODUCT} ${APP_VERSION}"
OutFile "${SETUP_EXE}"
InstallDir "$LOCALAPPDATA\Programs\Drive Player"
InstallDirRegKey HKCU "${APP_KEY}" "InstallLocation"
ShowInstDetails nevershow
ShowUninstDetails nevershow
VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey /LANG=1033 "ProductName" "${PRODUCT}"
VIAddVersionKey /LANG=1033 "FileDescription" "Drive Player Setup"
VIAddVersionKey /LANG=1033 "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Drive Player contributors"

!define MUI_ICON "${APP_ICON}"
!define MUI_UNICON "${APP_ICON}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_FINISHPAGE_RUN "$INSTDIR\DrivePlayer.exe"
!define MUI_FINISHPAGE_RUN_TEXT "$(LaunchApp)"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Turkish"
!insertmacro MUI_LANGUAGE "English"

LangString LaunchApp ${LANG_TURKISH} "Drive Player’ı aç"
LangString LaunchApp ${LANG_ENGLISH} "Open Drive Player"
LangString CoreFiles ${LANG_TURKISH} "Drive Player ve Başlat menüsü kısayolu"
LangString CoreFiles ${LANG_ENGLISH} "Drive Player and Start menu shortcut"
LangString DesktopShortcut ${LANG_TURKISH} "Masaüstü kısayolu"
LangString DesktopShortcut ${LANG_ENGLISH} "Desktop shortcut"
LangString Only64 ${LANG_TURKISH} "Bu paket 64 bit Windows içindir."
LangString Only64 ${LANG_ENGLISH} "This package is for 64-bit Windows."
LangString InstallerBusy ${LANG_TURKISH} "Başka bir Drive Player kurucusu çalışıyor."
LangString InstallerBusy ${LANG_ENGLISH} "Another Drive Player installer is running."
LangString PlayerBusy ${LANG_TURKISH} "Drive Player kapanmadı. Sistem tepsisinden de çıkış yapıp yeniden dene."
LangString PlayerBusy ${LANG_ENGLISH} "Drive Player is still running. Quit it from the system tray and try again."
LangString InstallFailed ${LANG_TURKISH} "Sürüm kurulamadı. Açık bir Drive Player penceresi varsa kapatıp yeniden dene."
LangString InstallFailed ${LANG_ENGLISH} "The version could not be installed. Close any Drive Player windows and try again."

Var Updating
Var SetupMutex

!macro LockSetup
    System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\DrivePlayer.Setup") p .r0 ?e'
    Pop $1
    StrCpy $SetupMutex $0
    ${If} $1 = 183
        MessageBox MB_ICONINFORMATION|MB_OK "$(InstallerBusy)"
        SetErrorLevel 1
        Abort
    ${EndIf}
!macroend

Function .onInit
    SetShellVarContext current
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP|MB_OK "$(Only64)"
        SetErrorLevel 1
        Abort
    ${EndIf}
    !insertmacro LockSetup
    StrCpy $Updating 0
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/UPDATE_PID=" $1
    ${IfNot} ${Errors}
    ${AndIf} $1 > 0
        System::Call 'kernel32::OpenProcess(i 0x00100000, i 0, i r1) p .r2'
        ${If} $2 P<> 0
            System::Call 'kernel32::WaitForSingleObject(p r2, i 20000) i .r3'
            System::Call 'kernel32::CloseHandle(p r2)'
            ${If} $3 != 0
                MessageBox MB_ICONSTOP|MB_OK "$(PlayerBusy)"
                SetErrorLevel 1
                Abort
            ${EndIf}
        ${EndIf}
        ReadRegStr $0 HKCU "${APP_KEY}" "InstallLocation"
        ${If} $0 != ""
        ${AndIf} ${FileExists} "$0\DrivePlayer.exe"
            StrCpy $INSTDIR $0
            StrCpy $Updating 1
            SetSilent silent
        ${EndIf}
    ${EndIf}
FunctionEnd

Section "$(CoreFiles)"
    SectionIn RO
    SetOutPath "$INSTDIR"
    SetOverwrite on
    ClearErrors
    File "/oname=DrivePlayer.new.exe" "${APP_EXE}"
    File "..\KULLANIM.txt"
    File "..\LICENSE"
    File "..\assets\DM_Sans_OFL.txt"
    File "THIRD_PARTY_NOTICES.txt"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    IfErrors failed

    ${If} ${FileExists} "$INSTDIR\DrivePlayer.prev.exe"
        ClearErrors
        ${If} ${FileExists} "$INSTDIR\DrivePlayer.exe"
            Delete "$INSTDIR\DrivePlayer.prev.exe"
        ${Else}
            Rename "$INSTDIR\DrivePlayer.prev.exe" "$INSTDIR\DrivePlayer.exe"
        ${EndIf}
        IfErrors failed
    ${EndIf}
    ${If} ${FileExists} "$INSTDIR\DrivePlayer.exe"
        ClearErrors
        Rename "$INSTDIR\DrivePlayer.exe" "$INSTDIR\DrivePlayer.prev.exe"
        IfErrors failed
    ${EndIf}
    ClearErrors
    Rename "$INSTDIR\DrivePlayer.new.exe" "$INSTDIR\DrivePlayer.exe"
    IfErrors restore
    Delete "$INSTDIR\DrivePlayer.prev.exe"

    CreateShortCut "$SMPROGRAMS\Drive Player.lnk" "$INSTDIR\DrivePlayer.exe"
    WriteRegStr HKCU "${APP_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\DrivePlayer.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
    Goto installed

    restore:
        ${If} ${FileExists} "$INSTDIR\DrivePlayer.prev.exe"
            Rename "$INSTDIR\DrivePlayer.prev.exe" "$INSTDIR\DrivePlayer.exe"
        ${EndIf}
    failed:
        Delete "$INSTDIR\DrivePlayer.new.exe"
        MessageBox MB_ICONSTOP|MB_OK "$(InstallFailed)"
        SetErrorLevel 1
        Quit
    installed:
        ${If} $Updating = 1
            Exec '"$INSTDIR\DrivePlayer.exe"'
        ${EndIf}
SectionEnd

Section /o "$(DesktopShortcut)"
    ${If} $Updating = 0
        CreateShortCut "$DESKTOP\Drive Player.lnk" "$INSTDIR\DrivePlayer.exe"
    ${EndIf}
SectionEnd

Function un.onInit
    SetShellVarContext current
    !insertmacro LockSetup
FunctionEnd

Section "Uninstall"
    ClearErrors
    Delete "$INSTDIR\DrivePlayer.exe"
    ${If} ${Errors}
        MessageBox MB_ICONSTOP|MB_OK "$(PlayerBusy)"
        SetErrorLevel 1
        Quit
    ${EndIf}
    Delete "$INSTDIR\DrivePlayer.new.exe"
    Delete "$INSTDIR\DrivePlayer.prev.exe"
    Delete "$INSTDIR\KULLANIM.txt"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\DM_Sans_OFL.txt"
    Delete "$INSTDIR\THIRD_PARTY_NOTICES.txt"
    Delete "$INSTDIR\Uninstall.exe"
    Delete "$SMPROGRAMS\Drive Player.lnk"
    Delete "$DESKTOP\Drive Player.lnk"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    DeleteRegKey HKCU "${APP_KEY}"
    RMDir "$INSTDIR"
SectionEnd
