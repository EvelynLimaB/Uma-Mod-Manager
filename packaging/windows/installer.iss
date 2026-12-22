; Inno Setup script for Uma Mod Manager.
;
; Per-user install under %LOCALAPPDATA%\Programs so no UAC prompt is needed and the
; app and its data live in the same place. Build with:
;   ISCC.exe /DMyAppVersion=0.1.0 packaging\windows\installer.iss

#define MyAppName "Uma Mod Manager"
#ifndef MyAppVersion
  #define MyAppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\dist\umml-" + MyAppVersion + "-windows-x64"
#endif

[Setup]
AppId={{6E1C9B54-2F0B-4C2A-9A51-3D7B1C0E5A21}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher=Uma Mod Manager contributors
AppPublisherURL=https://github.com/EvelynLimaB/Uma-Mod-Manager
AppSupportURL=https://github.com/EvelynLimaB/Uma-Mod-Manager/issues
DefaultDirName={localappdata}\Programs\Uma Mod Manager
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\..\dist
OutputBaseFilename=umml-{#MyAppVersion}-windows-x64-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\umml_ui.exe
; The setup executable and the Add/Remove Programs entry use the same icon as the app.
SetupIconFile=umml.ico
; The build is unsigned; the README inside the folder explains what Windows may do.

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\umml_ui.exe"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\umml_ui.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\umml_ui.exe"; Description: "Launch {#MyAppName}"; Flags: nowait postinstall skipifsilent
