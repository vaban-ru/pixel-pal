Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "2.7.0"
!endif

Name "Pixel Pal ${VERSION}"
OutFile "..\target\release\Pixel-Pal_${VERSION}_x64-setup.exe"
InstallDir "$LOCALAPPDATA\Pixel Pal"
InstallDirRegKey HKCU "Software\Pixel Pal" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ICON "..\icons\icon.ico"
!define MUI_UNICON "..\icons\icon.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\pixel-pal.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch Pixel Pal"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "English"

; File metadata. ProductName and ProductVersion must match pixel-pal.exe (build.rs).
VIProductVersion "${VERSION}.0"
VIFileVersion "${VERSION}.0"
VIAddVersionKey /LANG=0 "ProductName" "Pixel Pal"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileDescription" "Pixel Pal Setup"
VIAddVersionKey /LANG=0 "LegalCopyright" "Copyright (c) 2026 Vaban"

Section "Pixel Pal" SecMain
  SectionIn RO
  ; Close any running instance cleanly before replacing binary
  nsExec::ExecToStack 'taskkill /IM pixel-pal.exe /F'
  Pop $0
  Pop $1
  Sleep 300

  SetOutPath "$INSTDIR"
  File "..\target\release\pixel-pal.exe"
  File "..\icons\icon.ico"

  WriteRegStr HKCU "Software\Pixel Pal" "InstallDir" "$INSTDIR"

  ; Add/Remove Programs entry
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PixelPal" "DisplayName" "Pixel Pal"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PixelPal" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PixelPal" "Publisher" "Vaban"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PixelPal" "DisplayIcon" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PixelPal" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PixelPal" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PixelPal" "NoRepair" 1

  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Shortcuts
  CreateDirectory "$SMPROGRAMS\Pixel Pal"
  CreateShortcut "$SMPROGRAMS\Pixel Pal\Pixel Pal.lnk" "$INSTDIR\pixel-pal.exe" "" "$INSTDIR\icon.ico"
  CreateShortcut "$SMPROGRAMS\Pixel Pal\Uninstall Pixel Pal.lnk" "$INSTDIR\uninstall.exe"
  CreateShortcut "$DESKTOP\Pixel Pal.lnk" "$INSTDIR\pixel-pal.exe" "" "$INSTDIR\icon.ico"
SectionEnd

Section "Uninstall"
  nsExec::ExecToStack 'taskkill /IM pixel-pal.exe /F'
  Pop $0
  Pop $1
  Sleep 300

  Delete "$INSTDIR\pixel-pal.exe"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\Pixel Pal\Pixel Pal.lnk"
  Delete "$SMPROGRAMS\Pixel Pal\Uninstall Pixel Pal.lnk"
  RMDir "$SMPROGRAMS\Pixel Pal"
  Delete "$DESKTOP\Pixel Pal.lnk"

  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PixelPal"
  DeleteRegKey HKCU "Software\Pixel Pal"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "PixelPal"
SectionEnd
