; Windows installer for Grove (Inno Setup 6). Built by .github/workflows/release.yml and ci.yml:
;   iscc /DVersion=<x.y.z> packaging\windows\grove.iss
; Installs for the current user (no admin prompt), with a Start menu entry.

#ifndef Version
  #define Version "0.0.0"
#endif

[Setup]
AppId={{5B7D3E92-6C14-4A8F-9E2B-C3F0A1D85764}
AppName=Grove
AppVersion={#Version}
AppVerName=Grove {#Version}
AppPublisher=webhookstudios
AppPublisherURL=https://webhookstudioapps.netlify.app
AppSupportURL=https://github.com/webhookstudios/grove-everywhere/issues
DefaultDirName={autopf}\Grove
DefaultGroupName=Grove
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
LicenseFile=..\..\LICENSE
OutputDir=..\..\dist
OutputBaseFilename=Grove-{#Version}-windows-x64-setup
SetupIconFile=grove.ico
UninstallDisplayIcon={app}\Grove.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Files]
Source: "..\..\target\release\grove.exe"; DestDir: "{app}"; DestName: "Grove.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"

[Icons]
Name: "{autoprograms}\Grove"; Filename: "{app}\Grove.exe"
Name: "{autodesktop}\Grove"; Filename: "{app}\Grove.exe"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Put Grove on the desktop"; Flags: unchecked

[Run]
Filename: "{app}\Grove.exe"; Description: "Open Grove"; Flags: nowait postinstall skipifsilent
