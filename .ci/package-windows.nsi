Unicode True
Name "AI Factory"
OutFile "..\target\release\AI-Factory-Setup.exe"
InstallDir "$LOCALAPPDATA\AI Factory"
RequestExecutionLevel user
Icon "..\crates\factory-desktop\assets\icon.ico"
Page directory
Page instfiles
Section
  SetOutPath "$INSTDIR"
  File /oname=ai-factory-desktop.exe "..\target\release\factory-desktop.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\AI Factory.lnk" "$INSTDIR\ai-factory-desktop.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\AI Factory" "DisplayName" "AI Factory"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\AI Factory" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd
Section "Uninstall"
  Delete "$SMPROGRAMS\AI Factory.lnk"
  Delete "$INSTDIR\ai-factory-desktop.exe"
  Delete "$INSTDIR\Uninstall.exe"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\AI Factory"
  RMDir "$INSTDIR"
SectionEnd
