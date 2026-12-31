; RustySnip — instalador por usuario (Inno Setup), sin privilegios de administrador.
; HISTÓRICO: no usar en v0.3.1+. El instalador oficial utiliza NSIS.
; Requiere antes: powershell -File scripts\package.ps1 (genera dist\staging-setup\)
; Conservado únicamente como referencia de identificación para migración.

#define AppName "RustySnip"
#ifndef AppVersion
  #define AppVersion "0.3.1"
#endif
#define AppExeName "rustysnip.exe"

[Setup]
AppId={{8F3A5C21-7E4B-4D2A-9C6E-1A2B3C4D5E6F}
AppName={#AppName}
AppVersion={#AppVersion}
VersionInfoVersion={#AppVersion}.0
AppPublisher=RustySnip
LicenseFile=..\LICENSE
PrivilegesRequired=lowest
DisableStartupPrompt=yes
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=RustySnip-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupLogging=yes

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "Crear acceso directo en el Escritorio"; GroupDescription: "Accesos directos"
Name: "autostart"; Description: "Iniciar RustySnip con Windows"; GroupDescription: "Inicio"

[Files]
Source: "..\dist\staging-setup\rustysnip.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\staging-setup\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\staging-setup\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\staging-setup\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\staging-setup\Cargo.lock"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\staging-setup\RELEASE_SOURCE_COMPLIANCE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\staging-setup\rust-notices\*"; DestDir: "{app}\rust-notices"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"; WorkingDir: "{app}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "RustySnip"; ValueData: """{app}\{#AppExeName}"""; Tasks: autostart; Flags: uninsdeletevalue

[Run]
Filename: "{app}\{#AppExeName}"; Description: "Iniciar RustySnip ahora"; Flags: nowait postinstall skipifsilent
