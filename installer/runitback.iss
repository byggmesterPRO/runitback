; RunItBack's Windows installer (Inno Setup 6). Build it with
; scripts\build-installer.ps1, which builds the app and both in-game hooks
; and finds ffmpeg first.
; Output: target\installer\RunItBack-Setup-<version>.exe

#define AppName "RunItBack"
#define AppExe "runitback.exe"
#define Root ".."
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef FFmpeg
  #error Pass /DFFmpeg=<path to ffmpeg.exe> (8.0 or newer)
#endif

[Setup]
AppId={{E954CDA1-1DF6-4D01-B540-F633CC44FC35}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=RunItBack contributors
AppPublisherURL=https://github.com/skidium/runitback
AppSupportURL=https://github.com/skidium/runitback/issues
AppUpdatesURL=https://github.com/skidium/runitback/releases
; Per-user install: no admin prompt, goes to %LOCALAPPDATA%\Programs\RunItBack.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
LicenseFile={#Root}\LICENSE
OutputDir={#Root}\target\installer
OutputBaseFilename=RunItBack-Setup-{#AppVersion}
SetupIconFile={#Root}\crates\ui\assets\runitback.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
Compression=lzma2/ultra64
SolidCompression=yes
LZMANumBlockThreads=4
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "startup"; Description: "Start {#AppName} with Windows (in the background, ready for its hotkeys)"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Root}\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
; The in-game overlay's hooks: 64-bit, and 32-bit for older games.
Source: "{#Root}\target\release\runitback_hook.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\target\i686-pc-windows-msvc\release\runitback_hook.dll"; DestDir: "{app}"; DestName: "runitback_hook32.dll"; Flags: ignoreversion
; Capture and encoding.
Source: "{#FFmpeg}"; DestDir: "{app}"; DestName: "ffmpeg.exe"; Flags: ignoreversion
Source: "{#Root}\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "{#Root}\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#AppName}"; ValueData: """{app}\{#AppExe}"" --startup"; Tasks: startup; Check: not WizardSilent; Flags: uninsdeletevalue
; Turning the option off in RunItBack removes it; uninstalling does too.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "{#AppName}"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; RunItBack's updater runs this silently with /RELAUNCH=1 (and /STARTUP=1
; when it updated at sign-in): start it again, the same way.
Filename: "{app}\{#AppExe}"; Parameters: "{code:RelaunchArgs}"; Flags: nowait runasoriginaluser; Check: RelaunchAfterUpdate

[Code]
function RelaunchAfterUpdate: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:relaunch|0}') = '1');
end;

function RelaunchArgs(Param: String): String;
begin
  if ExpandConstant('{param:startup|0}') = '1' then
    Result := '--startup'
  else
    Result := '';
end;
