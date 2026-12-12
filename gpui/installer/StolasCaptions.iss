#ifndef FileManifest
  #error Run Build-Setup.ps1 to prepare the verified file list.
#endif
[Setup]
AppId={{FC732C54-7A43-4D0A-A46E-27BA576F265D}
AppName=Stolas Captions
AppVersion=0.18.0
VersionInfoVersion=0.18.0.0
VersionInfoProductName=Stolas Captions
SetupIconFile=..\..\assets\stolas\stolas.ico
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.20348
DefaultDirName={localappdata}\Programs\Stolas Captions
DefaultGroupName=Stolas Captions
DisableDirPage=yes
DisableProgramGroupPage=yes
UsePreviousAppDir=no
UsePreviousGroup=no
UsePreviousTasks=no
CloseApplications=no
RestartApplications=no
OutputDir={#OutputPath}
OutputBaseFilename=StolasCaptions-0.18.0-Setup
UninstallDisplayName=Stolas Captions
UninstallDisplayIcon={app}\StolasCaptions.exe
Compression=lzma2/fast
SolidCompression=no
WizardStyle=modern

[Files]
#include FileManifest

[Icons]
Name: "{userprograms}\Stolas Captions\Stolas Captions"; Filename: "{app}\StolasCaptions.exe"
Name: "{userprograms}\Stolas Captions\Uninstall Stolas Captions"; Filename: "{uninstallexe}"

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

#include "migration.iss"
