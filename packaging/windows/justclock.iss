#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef AppArch
  #define AppArch "x64"
#endif
#ifndef BinaryPath
  #define BinaryPath "..\..\target\release\justclock.exe"
#endif

[Setup]
AppId={{C47E81F2-9D15-4B3C-A7E1-52B90F6D48A3}
AppName=JustClock
AppVersion={#AppVersion}
AppPublisher=SusantiYanto
AppPublisherURL=https://github.com/SusantiYanto/JustClock
AppSupportURL=https://github.com/SusantiYanto/JustClock/issues
DefaultDirName={autopf}\JustClock
DefaultGroupName=JustClock
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=..\..\dist
OutputBaseFilename=JustClock_{#AppVersion}_windows_{#AppArch}-setup
SetupIconFile=..\..\assets\justclock.ico
UninstallDisplayIcon={app}\justclock.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
#if AppArch == "x64"
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "autostart"; Description: "Start JustClock automatically with Windows"; GroupDescription: "Startup:"; Flags: unchecked

[Files]
Source: "{#BinaryPath}"; DestDir: "{app}"; DestName: "justclock.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\JustClock"; Filename: "{app}\justclock.exe"; IconFilename: "{app}\justclock.exe"
Name: "{group}\JustClock Settings"; Filename: "{app}\justclock.exe"; Parameters: "--settings"; IconFilename: "{app}\justclock.exe"
Name: "{group}\Uninstall JustClock"; Filename: "{uninstallexe}"
Name: "{autodesktop}\JustClock"; Filename: "{app}\justclock.exe"; Tasks: desktopicon; IconFilename: "{app}\justclock.exe"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "JustClock"; ValueData: """{app}\justclock.exe"""; Tasks: autostart; Flags: uninsdeletevalue

[Run]
Filename: "{app}\justclock.exe"; Description: "Launch JustClock"; Flags: nowait postinstall skipifsilent
