; Lamhix installer for Windows (Inno Setup 6). Built by .github/workflows/release.yml:
;   iscc /DAppVersion=0.1.0 /DSource=target\release packaging\windows\lamhix.iss
; Installs for the current user only, so it never asks for administrator rights.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef Source
  #define Source "..\..\target\release"
#endif

[Setup]
AppId={{6C1F0B8E-3D52-4A7B-9E61-2B8F4C7D9A15}
AppName=Lamhix
AppVersion={#AppVersion}
AppVerName=Lamhix {#AppVersion}
AppPublisher=Lamhix
AppPublisherURL=https://lamhix.com
AppSupportURL=https://github.com/lamhix/lamhix/issues
DefaultDirName={localappdata}\Programs\Lamhix
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\dist
OutputBaseFilename=lamhix-{#AppVersion}-windows-x64-setup
SetupIconFile=..\..\crates\lamhix\resources\lamhix.ico
UninstallDisplayIcon={app}\lamhix.exe
UninstallDisplayName=Lamhix
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Close a running Lamhix before replacing it, and start it again afterwards.
CloseApplications=force
RestartApplications=no

[Tasks]
Name: "autostart"; Description: "Start Lamhix when I sign in (recommended: Alt+Space works right away)"

[Files]
Source: "{#Source}\lamhix.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
; Made by `cargo run -p licenses -- THIRD-PARTY-LICENSES.txt`.
Source: "..\..\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Lamhix"; Filename: "{app}\lamhix.exe"

[Registry]
; The same value Lamhix's own "Start at login" switch writes, so the two agree. An update
; leaves the switch as you set it.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Lamhix"; ValueData: """{app}\lamhix.exe"" --hidden"; Tasks: autostart; Check: not IsUpdate
; Uninstalling takes it away, whichever of the two wrote it.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Lamhix"; Flags: uninsdeletevalue
; The Install buttons of the extension store open lamhix:// links.
Root: HKCU; Subkey: "Software\Classes\lamhix"; ValueType: string; ValueData: "URL:Lamhix"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\lamhix"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\lamhix\shell\open\command"; ValueType: string; ValueData: """{app}\lamhix.exe"" ""%1"""

[Run]
Filename: "{app}\lamhix.exe"; Description: "Open Lamhix now (then press Alt+Space any time)"; Flags: nowait postinstall skipifsilent
; Lamhix updating itself runs this installer silently: start the new version again.
Filename: "{app}\lamhix.exe"; Parameters: "--hidden --updated"; Flags: nowait; Check: IsUpdate
; winget installs silently too. The first time that is no update: it opens with the tour.
Filename: "{app}\lamhix.exe"; Parameters: "--hidden"; Flags: nowait; Check: IsSilentInstall

[UninstallDelete]
; Also when it was there before the first install.
Type: dirifempty; Name: "{app}"

[Code]
var
  Installed: Boolean;

function InitializeSetup: Boolean;
begin
  Installed := RegKeyExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6C1F0B8E-3D52-4A7B-9E61-2B8F4C7D9A15}_is1');
  Result := True;
end;

// Lamhix updating itself: no pages, over the version that is there.
function IsUpdate: Boolean;
begin
  Result := Installed and WizardSilent;
end;

function IsSilentInstall: Boolean;
begin
  Result := WizardSilent and not Installed;
end;

// Starting at sign-in goes first. Then close Lamhix before its files go. Windows holds on to the program for a moment after it
// was closed, and what can't be deleted then would stay.
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Code, Tries: Integer;
begin
  if Step <> usUninstall then
    Exit;
  Exec(ExpandConstant('{app}\lamhix.exe'), 'autostart off', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM lamhix.exe /F', '', SW_HIDE, ewWaitUntilTerminated, Code);
  for Tries := 1 to 50 do
  begin
    if DeleteFile(ExpandConstant('{app}\lamhix.exe')) then
      Break;
    Sleep(200);
  end;
end;
