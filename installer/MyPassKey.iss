; MyPassKey Windows Setup Installer Script (Inno Setup 6)
; Copyright © 2026 Developed by Udavin Wijesundara — https://udavinwijesundara.com

#define MyAppName "MyPassKey"
#ifndef MyAppVersion
  #define MyAppVersion "1.1.0"
#endif
#define MyAppPublisher "Udavin Wijesundara"
#define MyAppURL "https://udavinwijesundara.com"
#define MyAppExeName "MyPassKey.exe"
#define MyNativeHostExeName "mypasskey-native-host.exe"
#ifndef MyAppSourceExe
  #define MyAppSourceExe "..\target\release\mypasskey.exe"
#endif
#ifndef MyNativeHostSourceExe
  #define MyNativeHostSourceExe "..\target\release\mypasskey-native-host.exe"
#endif

[Setup]
AppId={{6C3A9E41-5D2B-48F7-A119-7F0E4C8B2D55}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
AppCopyright=Copyright © 2026 Developed by Udavin Wijesundara (udavinwijesundara.com)
VersionInfoVersion={#MyAppVersion}.0
VersionInfoCompany={#MyAppPublisher}
VersionInfoDescription=MyPassKey Encrypted Password Manager Setup
VersionInfoCopyright=Copyright © 2026 Developed by Udavin Wijesundara
VersionInfoProductName={#MyAppName}
VersionInfoProductVersion={#MyAppVersion}

DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
AllowNoIcons=yes
LicenseFile=LICENSE.txt
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
CloseApplications=yes
RestartApplications=no

OutputDir=..\dist
OutputBaseFilename=MyPassKey-Setup-{#MyAppVersion}-x64
SetupIconFile=..\assets\icon.ico
WizardImageFile=..\assets\wizard_banner.bmp
WizardSmallImageFile=..\assets\wizard_small.bmp
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}

Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#MyAppSourceExe}"; DestDir: "{app}"; DestName: "{#MyAppExeName}"; Flags: ignoreversion
Source: "{#MyNativeHostSourceExe}"; DestDir: "{app}"; DestName: "{#MyNativeHostExeName}"; Flags: ignoreversion
Source: "..\dist\MyPassKey-v{#MyAppVersion}-windows-x64\QUICK_START.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\browser-extension\*"; DestDir: "{app}\browser-extension"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
