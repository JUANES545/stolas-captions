#define ShortcutIcon "Stolas Captions-" + Copy(GetSHA256OfFile(SourcePath + "\..\assets\stolas\stolas.ico"), 1, 8) + ".ico"

[Setup]
AppId={code:SetupId}
UsePreviousLanguage=no
AppName=Stolas Captions
AppVersion=0.16.2
VersionInfoVersion=0.16.2.0
VersionInfoProductName=Stolas Captions
VersionInfoDescription=Stolas Captions Setup
SetupIconFile=..\assets\stolas\stolas.ico
DefaultDirName={code:InstallDir}
DefaultGroupName=Stolas Captions
UsePreviousGroup=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.20348
OutputDir=..\dist
OutputBaseFilename=StolasCaptions-0.16.2-Setup
Compression=lzma2/fast
SolidCompression=no
CloseApplications=no
DisableProgramGroupPage=yes
AllowNoIcons=yes
UninstallDisplayIcon={app}\StolasCaptions.exe
WizardStyle=modern

[Files]
Source: "..\assets\stolas\stolas.ico"; DestDir: "{app}"; DestName: "{#ShortcutIcon}"; Flags: ignoreversion
Source: "..\portable-streaming\StolasCaptions.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\portable-streaming\StolasCaptions.exe"; DestDir: "{app}"; DestName: "WindowTranscriber.exe"; Flags: ignoreversion; Check: LegacyExecutable
Source: "..\portable-streaming\ggml-base.bin"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\portable-streaming\ggml-silero-v6.2.0.bin"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\portable-streaming\engine\*.dll"; DestDir: "{app}\engine"; Flags: ignoreversion
Source: "..\portable-streaming\translation\*"; DestDir: "{app}\translation"; Flags: ignoreversion recursesubdirs
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\portable-streaming\docs\*"; DestDir: "{app}\docs"; Flags: ignoreversion recursesubdirs
Source: "..\WHISPER-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\portable-streaming\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{group}\Stolas Captions"; Filename: "{app}\StolasCaptions.exe"; IconFilename: "{app}\{#ShortcutIcon}"; IconIndex: 0; Check: not Isolated
Name: "{group}\Uninstall Stolas Captions"; Filename: "{uninstallexe}"; Check: not Isolated

[Code]
const
  PersonalId = '{FC732C54-7A43-4D0A-A46E-27BA576F265D}';
  TestId = '{CD9D3501-20BC-4368-88D8-E5B6E9BA2A67}';
  UninstallRoot = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\';

function Isolated: Boolean;
var I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/VERIFYISOLATED') = 0 then begin
      Result := True;
      Exit;
    end;
end;

function SetupId(Param: String): String;
begin
  if Isolated then Result := TestId else Result := PersonalId;
end;

function LegacyExecutable: Boolean;
var Previous: String;
begin
  Result := not Isolated and
    RegQueryStringValue(HKCU, UninstallRoot + PersonalId + '_is1', 'InstallLocation', Previous) and
    (CompareText(RemoveBackslashUnlessRoot(Previous), RemoveBackslashUnlessRoot(WizardDirValue)) = 0) and
    FileExists(ExpandConstant('{app}\WindowTranscriber.exe'));
end;

procedure RemoveOldLink(const Name, Target: String);
var Link: Variant; Path: String;
begin
  Path := ExpandConstant('{userprograms}\Window Transcriber\') + Name + '.lnk';
  if not FileExists(Path) then Exit;
  try
    Link := CreateOleObject('WScript.Shell');
    Link := Link.CreateShortcut(Path);
    if (CompareText(Link.TargetPath, Target) = 0) and (Link.Arguments = '') then
      if not DeleteFile(Path) then Log('Previous shortcut retained: ' + Path);
  except
    Log('Could not inspect previous shortcut; leaving it unchanged: ' + Path);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and not Isolated and FileExists(ExpandConstant('{app}\WindowTranscriber.exe')) then begin
    RemoveOldLink('Window Transcriber', ExpandConstant('{app}\WindowTranscriber.exe'));
    RemoveOldLink('Uninstall Window Transcriber', ExpandConstant('{uninstallexe}'));
    RemoveDir(ExpandConstant('{userprograms}\Window Transcriber'));
  end;
end;

function InstallDir(Param: String): String;
begin
  if Isolated then
    Result := ExpandConstant('{localappdata}\Temp\StolasCaptions-verify-070')
  else Result := ExpandConstant('{localappdata}\Programs\Stolas Captions');
end;

function Within(const Child, Parent: String): Boolean;
begin
  Result := Pos(Lowercase(AddBackslash(ExpandFileName(Parent))),
                Lowercase(AddBackslash(ExpandFileName(Child)))) = 1;
end;

function FileAttributes(Name: String): Cardinal;
  external 'GetFileAttributesW@kernel32.dll stdcall setuponly';

function PrepareToInstall(var NeedsRestart: Boolean): String;
var Target, Personal, Parent, Next: String;
    Attributes, ErrorCode: Cardinal;
begin
  Result := '';
  if not Isolated then Exit;
  Target := InstallDir('');
  Attributes := FileAttributes(Target);
  ErrorCode := DLLGetLastError;
  if (CompareText(ExpandFileName(WizardDirValue), Target) <> 0) or
     (Attributes <> $FFFFFFFF) or (ErrorCode <> 2) or
     RegKeyExists(HKCU, UninstallRoot + TestId + '_is1') then begin
    Result := 'Verification requires a new, dedicated temporary destination.';
    Exit;
  end;
  Parent := ExtractFileDir(Target);
  while Parent <> '' do begin
    Attributes := FileAttributes(Parent);
    if (Attributes = $FFFFFFFF) or ((Attributes and $10) = 0) or
       ((Attributes and $400) <> 0) then begin
      Result := 'Verification requires existing, accessible parents without reparse points.';
      Exit;
    end;
    Next := ExtractFileDir(Parent);
    if Next = Parent then Break;
    Parent := Next;
  end;
  if RegQueryStringValue(HKCU, UninstallRoot + PersonalId + '_is1', 'InstallLocation', Personal) then
    if (Personal = '') or Within(Target, Personal) or Within(Personal, Target) then
      Result := 'Verification would overlap an existing installation.';
end;
