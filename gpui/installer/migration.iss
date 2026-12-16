const PreviewKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{2435E9F1-B944-41E2-8CA3-FD241B8B8BAE}_is1';
const ProductKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{FC732C54-7A43-4D0A-A46E-27BA576F265D}_is1';
var HasPreview, HasProduct, HasLegacyAlias: Boolean;

function SafeDirectory(Path: String; var Exists: Boolean): Boolean;
var Expected, Parent: String; A, E: Cardinal; Saw: Boolean;
begin
  Result:=False; Expected:=Path; Exists:=False; Saw:=False;
  repeat
    A:=FileAttributes(Path); E:=DLLGetLastError;
    if A=$FFFFFFFF then begin
      if Saw or ((E<>2) and (E<>3)) then Exit;
    end else begin
      if (A and $410)<>$10 then Exit;
      Saw:=True; if Path=Expected then Exists:=True;
    end;
    Parent:=ExtractFileDir(Path); if Parent=Path then Break;
    Path:=Parent;
  until Path='';
  Result:=Saw;
end;

function Known(Key, Dir, Exe: String): Boolean;
var Location, Version, Uninstall, H: String; Present: Boolean;
begin
  Result:=False;
  if not SafeDirectory(Dir,Present) or not Present then Exit;
  if not RegQueryStringValue(HKCU,Key,'InstallLocation',Location) or
     (CompareText(RemoveBackslashUnlessRoot(Location),Dir)<>0) or
     not RegQueryStringValue(HKCU,Key,'DisplayVersion',Version) or
     not RegQueryStringValue(HKCU,Key,'UninstallString',Uninstall) or
     (CompareText(RemoveQuotes(Uninstall),Dir+'\unins000.exe')<>0) then Exit;
  if not SafeTree(Dir) or not SingleFile(Dir+'\unins000.exe') or
     not SingleFile(Dir+'\unins000.dat') or not SingleFile(Dir+'\'+Exe) then Exit;
  H:=Lowercase(GetSHA256OfFile(Dir+'\'+Exe));
  if Key=PreviewKey then Result :=
    ((Version='0.18.0-preview.1') and (H='48f38e92e72dc70b40b4360886a28ba4077dc14308741b99efe67bb884a3efd2')) or
    ((Version='0.18.0-preview.2') and (H='fd1580b53e5bfa9b9bcd12f8d31b28c1c76d254b9f7b3e93a83cd0edef10312c')) or
    ((Version='0.18.0-preview.3') and (H='ee07cdaa8c54c8959a5ddff19d3a9ca68d8e8ec4d555e498be569a767a5aca75'))
  else Result :=
    ((Version='0.16.2') and (H='51b4f8c39bd69b1112452206bdeac4cf5965316a180f4d3b6a25d2927eecd379')) or
    ((Version='0.17.0') and (H='09d59ec09ffea31e2ef32a94a4fdca9c2ef0d7e660e515476ba9a77049d09d0a')) or
    ((Version='0.18.0') and ((H='22965d54b2d672509dad0bd27fe547f03ab79ca125ebabef56cd6389adf343d7') or
      (H='0d041f8bf98245b1c02e43cdbe3587288bdfef6955ffec73e3c80ad85638c0f2'))) or
    ((Version='0.18.1') and (H='2915f6a270106373aaac6726465c56ff4941e1dc481b4fcd72a90479fd3dd737')) or
    ((Version='0.18.2') and (H='1e02c034809581d77da89eafcced7da63164f46d9f8f4e0d5c1aab1a6428a154')) or
    ((Version='0.18.3') and (H='4543b3e3bd9b0e786fed341b44a39329916d33f84134502a48394b98d652ca03')) or
    ((Version='0.18.4') and (H='cd59def150759d9b4591669130844ac77521f863ea454ac2e609d6da421f3c3b')) or
    ((Version='0.18.5') and (H=Lowercase('{#ProductExeHash}')));
end;

function PreviewDir: String;
begin Result:=ExpandConstant('{localappdata}\Programs\Stolas Captions GPUI Preview'); end;

function ProductDir(Param: String): String;
var Historical, Location: String;
begin
  Result:=ExpandConstant('{localappdata}\Programs\Stolas Captions');
  Historical:=ExpandConstant('{localappdata}\Programs\Window Transcriber');
  if RegQueryStringValue(HKCU,ProductKey,'InstallLocation',Location) then
    if CompareText(RemoveBackslashUnlessRoot(Location),Historical)=0 then Result:=Historical;
end;

function PreserveAlias: Boolean;
begin Result:=HasLegacyAlias; end;

function CompatibleLink(Dir, Name, Target: String): Boolean;
var Present:Boolean; L,Shell:Variant; Path:String; A,E:Cardinal;
begin
  Result:=False;
  if not SafeDirectory(Dir,Present) then Exit;
  if not Present then begin Result:=True; Exit; end;
  Path:=Dir+'\'+Name+'.lnk'; A:=FileAttributes(Path); E:=DLLGetLastError;
  if A=$FFFFFFFF then begin Result:=E=2; Exit; end;
  if not SingleFile(Path) then Exit;
  Shell:=CreateOleObject('WScript.Shell'); L:=Shell.CreateShortcut(Path);
  Result:=(CompareText(L.TargetPath,Target)=0) and (L.Arguments='');
end;

function MissingFile(Path: String): Boolean;
var A,E: Cardinal;
begin
  A:=FileAttributes(Path); E:=DLLGetLastError;
  Result:=(A=$FFFFFFFF) and ((E=2) or (E=3));
end;

function ValidateExisting: String;
var Dir, Alias: String; Present: Boolean;
begin
  Result:='Cannot safely identify the existing Stolas installation. No files have been replaced.';
  Dir:=ProductDir('');
  if CompareText(ExpandFileName(WizardDirValue),Dir)<>0 then Exit;
  if not SafeDirectory(Dir,Present) then Exit;
  HasProduct:=RegKeyExists(HKCU,ProductKey);
  if Present or HasProduct then
    if not Known(ProductKey,Dir,'StolasCaptions.exe') then Exit;
  HasLegacyAlias:=False;
  if HasProduct then begin
    Alias:=Dir+'\WindowTranscriber.exe';
    if not MissingFile(Alias) then begin
      if not SingleFile(Alias) then Exit;
      if GetSHA256OfFile(Alias)<>GetSHA256OfFile(Dir+'\StolasCaptions.exe') then Exit;
      HasLegacyAlias:=True;
    end;
  end;
  HasPreview:=RegKeyExists(HKCU,PreviewKey);
  if HasPreview then
    if not Known(PreviewKey,PreviewDir,'StolasTranscript.exe') then Exit;
  if not CompatibleLink(ExpandConstant('{userprograms}\Stolas Captions'),'Stolas Captions',Dir+'\StolasCaptions.exe') or
     not CompatibleLink(ExpandConstant('{userprograms}\Stolas Captions'),'Uninstall Stolas Captions',Dir+'\unins000.exe') then begin
    Result:='An existing Start menu shortcut has a different target; it was not replaced.'; Exit;
  end;
  if not SafeDirectory(ExpandConstant('{localappdata}\StolasCaptions'),Present) then Exit;
  if Present then if not SafeTree(ExpandConstant('{localappdata}\StolasCaptions')) then Exit;
  Result:='';
end;

function ReplacementError(Path: String): Cardinal;
var H:THandle; E:Cardinal;
begin
  Result:=0;
  { OPEN_EXISTING with write access, share read/write/delete. No write or truncation. }
  H:=OpenForAttributes(Path,$40000000,7,0,3,$200000,0);
  E:=DLLGetLastError;
  if H=THandle(-1) then begin
    if (E<>2) and (E<>3) then Result:=E;
  end else if not CloseFileHandle(H) then Result:=DLLGetLastError;
end;

function CheckManagedFiles(Dir: String): Cardinal;
begin
  Result:=ReplacementError(Dir+'\StolasCaptions.exe');
  if Result<>0 then Exit;
  if HasLegacyAlias then begin
    Result:=ReplacementError(Dir+'\WindowTranscriber.exe');
    if Result<>0 then Exit;
  end;
  #include ManagedProbes
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var E:Cardinal; Message:String;
begin
  repeat
    Result:=ValidateExisting();
    if Result<>'' then begin Log('Stolas preflight: installation identity or path check failed.'); Exit; end;
    if not HasProduct then Exit;
    E:=CheckManagedFiles(ProductDir(''));
    if E=0 then begin Log('Stolas preflight: existing payload available for update.'); Exit; end;
    Log(Format('Stolas preflight: existing payload cannot be opened for replacement (Win32 %d).',[E]));
    if (E<>32) and (E<>33) then begin
      Result:=Format('Cannot update an existing Stolas file (Windows error %d). No files have been replaced.',[E]);
      Exit;
    end;
    Message:='Stolas Captions or one of its files is in use.'+#13#10+#13#10+
      'Save any transcript you need, then close Stolas Captions yourself. Choose Retry when it is closed, or Cancel to stop the update. Setup will not close any application.';
    Result:='Update stopped before replacing any files. You can exit Setup.';
    if WizardSilent then Exit;
    if SuppressibleMsgBox(Message,mbInformation,MB_RETRYCANCEL,IDCANCEL)<>IDRETRY then Exit;
  until False;
end;

procedure ImportSettings(Source,Dest: String);
var Names:TArrayOfString; I:Integer; S,D:String; Present,KeepBinding:Boolean;
begin
  if not SafeDirectory(Source,Present) then RaiseException('Unsafe settings source: '+Source);
  if not Present then Exit;
  if not SafeDirectory(Dest,Present) then RaiseException('Unsafe settings destination: '+Dest);
  if not Present then if not ForceDirectories(Dest) then RaiseException('Cannot create settings directory.');
  SetArrayLength(Names,10);
  Names[0]:='hold-shortcut.txt'; Names[1]:='shortcut-enabled.txt';
  Names[2]:='dictation-mode.txt'; Names[3]:='main-opacity.txt';
  Names[4]:='spoken-language.txt'; Names[5]:='caption-style.txt';
  Names[6]:='shortcut-sounds.txt'; Names[7]:='phrase-start.txt';
  Names[8]:='shortcut-source.txt'; Names[9]:='indicator.txt';
  KeepBinding:=not MissingFile(Dest+'\hold-shortcut.txt');
  for I:=0 to GetArrayLength(Names)-1 do begin
    S:=Source+'\'+Names[I]; D:=Dest+'\'+Names[I];
    { A legacy binding without an explicit enabled flag uses its own default.
      Do not turn it on/off using another profile's registration preference. }
    if not ((I=1) and KeepBinding) and MissingFile(D) and not MissingFile(S) then begin
      if not SingleFile(S) then RaiseException('Cannot safely read setting: '+Names[I]);
      if not FileCopy(S,D,True) then RaiseException('Cannot preserve setting: '+Names[I]);
    end;
  end;
end;

procedure RetireLink(Name,Target: String);
var Dir,Path: String; Present:Boolean; Shell,Link:Variant;
begin
  Dir:=ExpandConstant('{userprograms}\Stolas Captions GPUI Preview');
  if not SafeDirectory(Dir,Present) or not Present then Exit;
  Path:=Dir+'\'+Name+'.lnk';
  if not SingleFile(Path) then Exit;
  Shell:=CreateOleObject('WScript.Shell'); Link:=Shell.CreateShortcut(Path);
  if (CompareText(Link.TargetPath,Target)=0) and (Link.Arguments='') then
    if not DeleteFile(Path) then RaiseException('Cannot retire preview shortcut.');
end;

procedure CurStepChanged(Step:TSetupStep);
var Dest: String;
begin
  if Step<>ssPostInstall then Exit;
  Dest:=ExpandConstant('{localappdata}\StolasCaptions');
  if HasProduct then ImportSettings(ExpandConstant('{localappdata}\WindowTranscriber'),Dest);
  if HasPreview then begin
    ImportSettings(ExpandConstant('{localappdata}\StolasCaptions-GPUI-preview'),Dest);
    if not Known(PreviewKey,PreviewDir,'StolasTranscript.exe') then RaiseException('Preview changed during installation; it was not retired.');
    RetireLink('Stolas Captions GPUI Preview',PreviewDir+'\StolasTranscript.exe');
    { Leave the separate Preview entry and uninstall shortcut visible so the user
      can reclaim its payload through its own uninstaller. Never run or adopt it. }
  end;
end;
