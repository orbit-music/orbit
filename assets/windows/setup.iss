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

[UninstallDelete]
; Saved songs and yt-dlp, which the app can get again. The settings stay.
Type: filesandordirs; Name: "{localappdata}\Orbit Music"
