; The installer for Windows, made with Inno Setup. scripts/windows-app.ps1 gives it the version.

[Setup]
; Never change this, as it is how a newer version finds the older one.
AppId={{8E0B0F3C-6C1D-4B52-9C57-3B7C6D0A41E2}
AppName=Orbit Music
AppVersion={#Version}
AppVerName=Orbit Music {#Version}
AppPublisher=Orbit Music
AppPublisherURL=https://github.com/orbit-music/orbit
VersionInfoVersion={#Version}
SourceDir=..\..
OutputDir=target\release
OutputBaseFilename=Orbit-Music-{#Version}-windows-x64-setup
SetupIconFile=assets\windows\icon.ico
UninstallDisplayIcon={app}\Orbit.exe
UninstallDisplayName=Orbit Music
; For this person only, so it needs no administrator.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Orbit Music
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "target\release\Orbit.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"

[Icons]
; The ID is the one the app gives itself, so both share one button on the taskbar.
Name: "{autoprograms}\Orbit Music"; Filename: "{app}\Orbit.exe"; AppUserModelID: "com.krixiup.orbit-music"
Name: "{autodesktop}\Orbit Music"; Filename: "{app}\Orbit.exe"; AppUserModelID: "com.krixiup.orbit-music"; Tasks: desktopicon

[Run]
Filename: "{app}\Orbit.exe"; Description: "{cm:LaunchProgram,Orbit Music}"; Flags: nowait postinstall skipifsilent
; After an update, which asks nothing.
Filename: "{app}\Orbit.exe"; Flags: nowait; Check: IsUpdate

[UninstallDelete]
; Saved songs and yt-dlp, which the app can get again. The settings stay.
Type: filesandordirs; Name: "{localappdata}\Orbit Music"

[Code]
function OpenProcess(Access: DWORD; Inherit: BOOL; Id: DWORD): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Milliseconds: DWORD): DWORD;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';

{ The app starts this with /after= and its own process ID. See src/update.rs. }
function RunningApp: Integer;
begin
  Result := StrToIntDef(ExpandConstant('{param:after|0}'), 0);
end;

function IsUpdate: Boolean;
begin
  Result := RunningApp <> 0;
end;

{ Its file cannot be replaced while it runs, so this lets it quit first. }
function InitializeSetup: Boolean;
var
  App: THandle;
begin
  Result := True;
  if not IsUpdate then
    Exit;
  App := OpenProcess($00100000 { SYNCHRONIZE }, False, RunningApp);
  if App <> 0 then
  begin
    WaitForSingleObject(App, 15000);
    CloseHandle(App);
  end;
end;
