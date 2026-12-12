#ifndef FileManifest
  #error Run the preview packaging script with its verified file list.
#endif
[Setup]
AppId={{2435E9F1-B944-41E2-8CA3-FD241B8B8BAE}
AppName=Stolas Captions GPUI Preview
AppVersion=0.18.0-preview.3
VersionInfoVersion=0.18.0.3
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
OutputBaseFilename=StolasCaptions-GPUI-0.18.0-preview.3-Setup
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

type
  TFileIdentity = record
    Attributes, CreateLow, CreateHigh, AccessLow, AccessHigh, WriteLow, WriteHigh,
    Volume, SizeHigh, SizeLow, Links, IndexHigh, IndexLow: Cardinal;
  end;
  TDirectoryEntry = record
    Attributes, CreateLow, CreateHigh, AccessLow, AccessHigh, WriteLow, WriteHigh,
    SizeHigh, SizeLow, Reserved0, Reserved1: Cardinal;
    Name: array[0..259] of Char;
    ShortName: array[0..13] of Char;
  end;
function FirstEntry(Pattern: String; var Entry: TDirectoryEntry): THandle;
  external 'FindFirstFileW@kernel32.dll stdcall setuponly';
function NextEntry(Search: THandle; var Entry: TDirectoryEntry): LongBool;
  external 'FindNextFileW@kernel32.dll stdcall setuponly';
function CloseSearch(Search: THandle): LongBool;
  external 'FindClose@kernel32.dll stdcall setuponly';
function OpenForAttributes(Name: String; Access, Share: Cardinal; Security: LongWord;
  Creation, Flags: Cardinal; Template: THandle): THandle;
  external 'CreateFileW@kernel32.dll stdcall setuponly';
function FileIdentity(Handle: THandle; var Info: TFileIdentity): Boolean;
  external 'GetFileInformationByHandle@kernel32.dll stdcall setuponly';
function CloseFileHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall setuponly';
function SingleFile(const Path: String): Boolean;
var H: THandle; Info: TFileIdentity;
begin
  Result := False;
  H := OpenForAttributes(Path, 0, 7, 0, 3, $200000, 0);
  if H = THandle(-1) then Exit;
  try Result := FileIdentity(H, Info) and (Info.Links = 1) and ((Info.Attributes and $400) = 0);
  finally CloseFileHandle(H); end;
end;

function SafeTree(const Dir: String): Boolean;
var R: TDirectoryEntry; H: THandle; Err: Cardinal; Name: String; I: Integer;
begin
  Result := False;
  H := FirstEntry(Dir + '\*', R);
  Err := DLLGetLastError;
  if H = THandle(-1) then begin
    { A verified existing directory with no matching entries is empty. }
    if Err = 2 then begin
      Err := FileAttributes(Dir);
      Result := (Err <> $FFFFFFFF) and ((Err and $410) = $10);
    end;
    Exit;
  end;
  try
    repeat
      Name := ''; I := 0;
      while I < 260 do begin
        if R.Name[I] = #0 then Break;
        Name := Name + R.Name[I]; Inc(I);
      end;
      if (I = 260) or (Name = '') then Exit;
      if (Name <> '.') and (Name <> '..') then begin
        if (R.Attributes and $400) <> 0 then Exit;
        if (R.Attributes and $10) <> 0 then begin
          if not SafeTree(Dir + '\' + Name) then Exit;
        end else if not SingleFile(Dir + '\' + Name) then Exit;
      end;
      if not NextEntry(H,R) then begin
        Err := DLLGetLastError;
        Result := Err = 18; { ERROR_NO_MORE_FILES only }
        Exit;
      end;
    until False;
  finally CloseSearch(H); end;
end;

const PreviewKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{2435E9F1-B944-41E2-8CA3-FD241B8B8BAE}_is1';
function PrepareToInstall(var NeedsRestart: Boolean): String;
var Expected, Path, Parent, Personal, PrevPath, PrevVersion, Uninstall, Exe, Hash: String; Attributes, Err: Cardinal; Existing, SawDirectory: Boolean;
begin
  Result := 'Installation requires the dedicated preview directory.';
  Expected := ExpandConstant('{localappdata}\Programs\Stolas Captions GPUI Preview');
  if CompareText(ExpandFileName(WizardDirValue), Expected) <> 0 then Exit;
  Path := Expected;
  Existing := False; SawDirectory := False;
  repeat
    Attributes := FileAttributes(Path);
    Err := DLLGetLastError;
    if Attributes = $FFFFFFFF then begin
      if SawDirectory or ((Err <> 2) and (Err <> 3)) then Exit;
    end else begin
      if ((Attributes and $10) = 0) or ((Attributes and $400) <> 0) then Exit;
      SawDirectory := True;
      if Path = Expected then Existing := True;
    end;
    Parent := ExtractFileDir(Path);
    if Parent = Path then Break;
    Path := Parent;
  until Path = '';
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{FC732C54-7A43-4D0A-A46E-27BA576F265D}_is1', 'InstallLocation', Personal) then
    if (Personal = '') or
       (Pos(Lowercase(AddBackslash(ExpandFileName(Personal))), Lowercase(AddBackslash(Expected))) = 1) or
       (Pos(Lowercase(AddBackslash(Expected)), Lowercase(AddBackslash(ExpandFileName(Personal)))) = 1) then Exit;
  if not SawDirectory then Exit;
  if Existing or RegKeyExists(HKCU, PreviewKey) then begin
    Result := 'The existing folder does not match a supported GPUI preview installation.';
    if not RegQueryStringValue(HKCU, PreviewKey, 'InstallLocation', PrevPath) or
       (CompareText(RemoveBackslashUnlessRoot(PrevPath), Expected) <> 0) or
       not RegQueryStringValue(HKCU, PreviewKey, 'DisplayVersion', PrevVersion) or
       not RegQueryStringValue(HKCU, PreviewKey, 'UninstallString', Uninstall) then Exit;
    if CompareText(RemoveQuotes(Uninstall), Expected + '\unins000.exe') <> 0 then Exit;
    if not Existing then Exit;
    if not SafeTree(Expected) then Exit;
    if not SingleFile(Expected + '\unins000.exe') or not SingleFile(Expected + '\unins000.dat') then Exit;
    Exe := Expected + '\StolasTranscript.exe';
    if not FileExists(Exe) then Exit;
    Hash := GetSHA256OfFile(Exe);
    if not (((PrevVersion = '0.18.0-preview.1') and
             (CompareText(Hash, '48f38e92e72dc70b40b4360886a28ba4077dc14308741b99efe67bb884a3efd2') = 0)) or
            ((PrevVersion = '0.18.0-preview.2') and (CompareText(Hash, 'fd1580b53e5bfa9b9bcd12f8d31b28c1c76d254b9f7b3e93a83cd0edef10312c') = 0)) or
            ((PrevVersion = '0.18.0-preview.3') and (CompareText(Hash, '{#PreviewExeHash}') = 0))) then Exit;
  end;
  Result := '';
end;
