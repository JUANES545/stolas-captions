#ifndef FileManifest
  #error Run the preview packaging script with its verified file list.
#endif
[Setup]
AppId={{2435E9F1-B944-41E2-8CA3-FD241B8B8BAE}
AppName=Stolas Captions GPUI Preview
AppVersion=0.18.0-preview.1
VersionInfoVersion=0.18.0.1
VersionInfoProductName=Stolas Captions GPUI Preview
SetupIconFile=..\..\assets\stolas\stolas.ico
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.20348
DefaultDirName={localappdata}\Programs\Stolas Captions GPUI Preview
DefaultGroupName=Stolas Captions GPUI Preview
DisableDirPage=yes
DisableProgramGroupPage=yes
UsePreviousAppDir=no
UsePreviousGroup=no
UsePreviousTasks=no
CloseApplications=no
RestartApplications=no
OutputDir={#OutputPath}
OutputBaseFilename=StolasCaptions-GPUI-0.18.0-preview.1-Setup
UninstallDisplayName=Stolas Captions GPUI Preview
UninstallDisplayIcon={app}\StolasTranscript.exe
Compression=lzma2/fast
SolidCompression=no
WizardStyle=modern

[Files]
#include FileManifest

[Icons]
Name: "{userprograms}\Stolas Captions GPUI Preview\Stolas Captions GPUI Preview"; Filename: "{app}\StolasTranscript.exe"
Name: "{userprograms}\Stolas Captions GPUI Preview\Uninstall preview"; Filename: "{uninstallexe}"

[Code]
function FileAttributes(Name: String): Cardinal;
  external 'GetFileAttributesW@kernel32.dll stdcall setuponly';

function PrepareToInstall(var NeedsRestart: Boolean): String;
var Expected, Path, Parent, Personal: String; Attributes: Cardinal;
begin
  Result := 'Installation requires the dedicated preview directory.';
  Expected := ExpandConstant('{localappdata}\Programs\Stolas Captions GPUI Preview');
  if CompareText(ExpandFileName(WizardDirValue), Expected) <> 0 then Exit;
  if DirExists(Expected) or FileExists(Expected) or
     RegKeyExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{2435E9F1-B944-41E2-8CA3-FD241B8B8BAE}_is1') then begin
    Result := 'Remove the existing GPUI preview before installing this candidate.';
    Exit;
  end;
  Path := Expected;
  repeat
    Attributes := FileAttributes(Path);
    if (Attributes <> $FFFFFFFF) and ((Attributes and $400) <> 0) then Exit;
    Parent := ExtractFileDir(Path);
    if Parent = Path then Break;
    Path := Parent;
  until Path = '';
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{FC732C54-7A43-4D0A-A46E-27BA576F265D}_is1', 'InstallLocation', Personal) then
    if (Personal = '') or
       (Pos(Lowercase(AddBackslash(ExpandFileName(Personal))), Lowercase(AddBackslash(Expected))) = 1) or
       (Pos(Lowercase(AddBackslash(Expected)), Lowercase(AddBackslash(ExpandFileName(Personal)))) = 1) then Exit;
  Result := '';
end;
