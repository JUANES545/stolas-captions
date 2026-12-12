"""Compile the production Pascal guard into a private, non-installing probe."""
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import uuid

sys.dont_write_bytecode=True
sys.path.insert(0,str(Path(__file__).resolve().parents[2]/"tools"))
from private_composer import spawn
import win32event, win32job, win32process, win32service

def main():
    code=Path(__file__).with_name("Preview.iss").read_text().split("[Code]\n")[1]
    with tempfile.TemporaryDirectory() as work:
        base=Path(work);expected=base/"programs"/"preview";expected.parent.mkdir()
        log=base/"guard.log"
        def q(p):return "'"+str(p).replace("'","''")+"'"
        # All paths and registry values are synthetic. The tree walker, Win32
        # imports, metadata/hash validation and upgrade decision remain the real code.
        code=code.replace("ExpandConstant('{localappdata}\\Programs\\Stolas Captions GPUI Preview')",q(expected)).replace("WizardDirValue",q(expected))
        code=code.replace("RegQueryStringValue(","TestRegString(").replace("RegKeyExists(","TestRegExists(")
        code=code.replace("Err := DLLGetLastError;","Err := GuardError;")
        code=code.replace("if not NextEntry(H,R) then","if not ProbeNext(H,R) then")
        code=code.replace("Attributes := FileAttributes(Path);","Attributes := ProbeAttributes(Path);")
        # Observe normal end and injected I/O failures immediately, before any
        # other DLL call. The actual installer calls the same native externals directly.
        shim=f"""
var Mode: String; SavedErr: Cardinal; Registry: Boolean;
function GuardError: Cardinal; begin Result := SavedErr; end;
function ProbeNext(H:THandle; var R:TDirectoryEntry):Boolean;
begin
  Result := NextEntry(H,R); SavedErr := DLLGetLastError;
  if Mode='partial' then begin Result := False; SavedErr := 5; end;
end;
function ProbeAttributes(P:String):Cardinal;
begin
  Result:=FileAttributes(P); SavedErr:=DLLGetLastError;
  if (Mode='ancestor') and (P={q(expected.parent)}) then begin Result:=$FFFFFFFF; SavedErr:=5; end;
end;
function TestRegExists(R:Integer;K:String):Boolean; begin Result:=Registry; end;
function TestRegString(R:Integer;K,N:String;var V:String):Boolean;
begin
 Result:=Registry and (Pos('2435E9F1',K)>0);
 if not Result then Exit;
 if N='InstallLocation' then V:={q(expected)}
 else if N='DisplayVersion' then begin if Mode='preview2' then V:='0.18.0-preview.2' else V:='0.18.0-preview.1'; end
 else if N='UninstallString' then V:={q(expected/'unins000.exe')} else Result:=False;
end;
"""
        # Test stub for FirstEntry must preserve its DLL error too.
        code=code.replace("H := FirstEntry(Dir + '\\*', R);","H := FirstEntry(Dir + '\\*', R); SavedErr := DLLGetLastError;")
        code=code.replace("function SafeTree(",shim+"\nfunction SafeTree(")
        code=code.replace("48f38e92e72dc70b40b4360886a28ba4077dc14308741b99efe67bb884a3efd2",hashlib.sha256(b"preview").hexdigest())
        code=code.replace("fd1580b53e5bfa9b9bcd12f8d31b28c1c76d254b9f7b3e93a83cd0edef10312c",hashlib.sha256(b"second preview").hexdigest())
        code+=f"""
procedure CheckCase(N:String; Allow:Boolean);
var Restart:Boolean; Decision:String;
begin
 Decision:=PrepareToInstall(Restart);
 if (Decision='')<>Allow then RaiseException(N+': wrong decision '+Decision);
 SaveStringToFile({q(log)},N+#13#10,True);
end;
function InitializeSetup:Boolean;
begin
 Result:=False;
 try
 Registry:=False;Mode:='';CheckCase('fresh missing directory',True);
 ForceDirectories({q(expected)});CheckCase('unregistered directory',False);
 Registry:=True;
 SaveStringToFile({q(expected/'unins000.exe')},'u',False);
 SaveStringToFile({q(expected/'unins000.dat')},'d',False);
 SaveStringToFile({q(expected/'StolasTranscript.exe')},'preview',False);
 CheckCase('registered prior identity and complete tree',True);
 Mode:='preview2';CheckCase('wrong version hash pair',False);
 SaveStringToFile({q(expected/'StolasTranscript.exe')},'second preview',False);
 CheckCase('registered preview.2 with released hash',True);
 SaveStringToFile({q(expected/'StolasTranscript.exe')},'preview',False);
 Mode:='partial';CheckCase('partial enumeration access denied',False);
 Mode:='ancestor';CheckCase('unreadable ancestor',False);
 Mode:='';SaveStringToFile({q(expected/'StolasTranscript.exe')},'foreign',False);
 CheckCase('wrong prior binary',False);
 except SaveStringToFile({q(log)},GetExceptionMessage,True); end;
end;
"""
        src=base/"guard.iss"
        src.write_text(f"#define PreviewExeHash \"{'0'*64}\"\n[Setup]\nAppName=Guard fixture\nAppVersion=1\nDefaultDirName={base}\\unused\nCreateUninstallRegKey=no\nUninstallable=no\nPrivilegesRequired=lowest\nOutputDir={base}\nOutputBaseFilename=guard\n[Code]\n"+code,encoding="utf-8-sig")
        subprocess.run([Path(os.environ["LOCALAPPDATA"])/"Programs/Inno Setup 6/ISCC.exe","/Q",src],check=True)
        desktop="StolasAudit"+uuid.uuid4().hex;desk=win32service.CreateDesktop(desktop,0,0xF01FF,None)
        job=win32job.CreateJobObject(None,desktop+"Guard")
        try:
            p,_=spawn([base/"guard.exe","/VERYSILENT","/SUPPRESSMSGBOXES","/NORESTART"],desktop,job,dict(os.environ))
            assert win32event.WaitForSingleObject(p,30000)==0
        finally:
            win32job.TerminateJobObject(job,0);job.Close();desk.CloseDesktop()
        result=log.read_text().splitlines();print(result)
        assert len(result)==8 and result[-1]=="wrong prior binary" and not (base/"unused").exists()
if __name__=="__main__":main()
