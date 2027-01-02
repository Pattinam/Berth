; The installer of Berth for Windows, for Inno Setup. tools/package-windows.ps1 calls it with the version and the folders.
[Setup]
AppId={{7C0E4A54-6C0B-4B57-9B0B-6E1D2B0F7A35}
AppName=Berth
AppVersion={#Version}
AppPublisher=Arun Chandrasekaran
AppPublisherURL=https://github.com/Pattinam/Berth
AppCopyright=Copyright 2026-2027 Arun Chandrasekaran
VersionInfoVersion={#Version}
; For its user alone, so that it asks for no administrator.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Berth
DisableProgramGroupPage=yes
DisableDirPage=auto
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
LicenseFile={#Source}\LICENSE
SetupIconFile={#Source}\assets\desktop\berth.ico
UninstallDisplayIcon={app}\berth.exe
OutputDir={#Out}
OutputBaseFilename=Berth-{#Version}-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; One that lies in the tray would hold on to the file.
CloseApplications=force
RestartApplications=no

[Files]
Source: "{#Program}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"
Source: "{#Source}\NOTICE"; DestDir: "{app}"; DestName: "NOTICE.txt"
Source: "{#Source}\assets\fonts\LICENSE.txt"; DestDir: "{app}"; DestName: "fonts-license.txt"
Source: "{#Source}\assets\icons\LICENSE.txt"; DestDir: "{app}"; DestName: "icons-license.txt"

[Icons]
Name: "{autoprograms}\Berth"; Filename: "{app}\berth.exe"

[Run]
Filename: "{app}\berth.exe"; Description: "{cm:LaunchProgram,Berth}"; Flags: nowait postinstall skipifsilent
