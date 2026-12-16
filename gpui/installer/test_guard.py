"""Run the shipping migration decision with temporary paths and in-memory registry values."""
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import uuid

sys.dont_write_bytecode=True
HERE=Path(__file__).resolve().parent
sys.path.insert(0,str(HERE.parents[1]/"tools"))
from private_composer import spawn
import win32event, win32job, win32process, win32service

def main():
    code=(HERE/"StolasCaptions.iss").read_text().split("[Code]\n")[1].replace('#include "migration.iss"',(HERE/"migration.iss").read_text())
    code=code.replace("#include ManagedProbes","Result:=ReplacementError(Dir+'\\engine\\runtime.dll');")
    with tempfile.TemporaryDirectory() as d:
        root=Path(d);official=root/"Programs/Stolas Captions";preview=root/"Programs/Stolas Captions GPUI Preview"
        official.parent.mkdir()
        def q(p):return "'"+str(p).replace("'","''")+"'"
        for prefix,dest in [("{localappdata}",root),("{userprograms}",root/"Menu")]:
            code=code.replace("ExpandConstant('"+prefix+"\\","('"+str(dest)+"\\")
        old=root/"Programs/Window Transcriber"
        code=code.replace("WizardDirValue","SelectedDir")
        markers={"48f38e92e72dc70b40b4360886a28ba4077dc14308741b99efe67bb884a3efd2":"one",
                 "fd1580b53e5bfa9b9bcd12f8d31b28c1c76d254b9f7b3e93a83cd0edef10312c":"two",
                 "ee07cdaa8c54c8959a5ddff19d3a9ca68d8e8ec4d555e498be569a767a5aca75":"three"}
        legacy16,legacy17,official18,official181,official182,official183,official184=(Path(a).resolve(strict=True) for a in sys.argv[1:])
        for digest,word in markers.items():code=code.replace(digest,hashlib.sha256(word.encode()).hexdigest())
        # No production registry calls (including post-install and uninstall).
        for fn in ["RegKeyExists","RegQueryStringValue","RegQueryDWordValue","RegValueExists","RegWriteDWordValue","RegDeleteValue"]:
            code=code.replace(fn+"(","Fake"+fn+"(")
        shim=f"""
var Legacy,Preview,Corrupt:Boolean; PV,Version,SelectedDir,RegisteredDir:String; Marker,Hidden:Cardinal;
function FakeRegKeyExists(R:Integer;K:String):Boolean;
begin if K=ProductKey then Result:=Legacy else Result:=Preview; end;
function FakeRegQueryStringValue(R:Integer;K,N:String;var V:String):Boolean;
var Dir:String;
begin Result:=FakeRegKeyExists(R,K); if not Result then Exit;
 if K=ProductKey then Dir:=RegisteredDir else Dir:={q(preview)};
 if N='InstallLocation' then begin V:=Dir; if Corrupt then V:=Dir+'wrong'; end
 else if N='DisplayVersion' then begin if K=ProductKey then V:=Version else V:=PV; end
 else if N='UninstallString' then V:=Dir+'\\unins000.exe' else Result:=False;
end;
function FakeRegValueExists(R:Integer;K,N:String):Boolean;begin Result:=Hidden=1;end;
function FakeRegWriteDWordValue(R:Integer;K,N:String;V:Cardinal):Boolean;begin if N='SystemComponent' then Hidden:=V else Marker:=V; Result:=True;end;
function FakeRegQueryDWordValue(R:Integer;K,N:String;var V:Cardinal):Boolean;begin if N='SystemComponent' then V:=Hidden else V:=Marker; Result:=True;end;
function FakeRegDeleteValue(R:Integer;K,N:String):Boolean;begin Result:=FakeRegWriteDWordValue(R,K,N,0);end;
"""
        code=code.replace("function SafeDirectory(",shim+"\nfunction SafeDirectory(")
        # The two Inno event procedures are invoked explicitly, not by Setup.
        code=code.replace("CurStepChanged(","ProbeStep(").replace("CurUninstallStepChanged(","ProbeUninstall(")
        log=root/"results"
        group=root/"Menu"/"Stolas Captions GPUI Preview"
        code+=f"""
procedure Test(N:String;Allowed:Boolean);var Restart:Boolean;begin
 if (PrepareToInstall(Restart)='')<>Allowed then RaiseException(N);
 SaveStringToFile({q(log)},N+#13#10,True);
end;
procedure Populate(Dir,Exe,Contents:String);begin
 ForceDirectories(Dir);SaveStringToFile(Dir+'\\unins000.exe','u',False);SaveStringToFile(Dir+'\\unins000.dat','d',False);
 SaveStringToFile(Dir+'\\'+Exe,Contents,False);
end;
procedure CheckBusy(Path:String);
var Held:THandle; Restart:Boolean; Reason:String;
begin
 Held:=OpenForAttributes(Path,0,1,0,3,$200000,0);
 if Held=THandle(-1) then RaiseException('Cannot acquire fixture lock');
 try Reason:=PrepareToInstall(Restart);
 finally CloseFileHandle(Held); end;
 if Pos('Update stopped before replacing',Reason)<>1 then RaiseException('Locked payload not stopped at preflight');
 Test('replacement allowed after manual close',True);
end;
procedure LinkAt(Name,Target:String);
var Shell,L:Variant;begin Shell:=CreateOleObject('WScript.Shell');L:=Shell.CreateShortcut(Name);L.TargetPath:=Target;L.Save();end;
function InitializeSetup:Boolean;var V:AnsiString;begin
 Result:=False;try
 RegisteredDir:={q(old)};SelectedDir:=RegisteredDir;Legacy:=True;Version:='0.16.2';
 Populate(SelectedDir,'StolasCaptions.exe','placeholder');
 if not FileCopy({q(legacy16)},SelectedDir+'\\StolasCaptions.exe',False) then RaiseException('fixture 0.16.2');
 Test('historical location 0.16.2',True);
 if not FileCopy({q(legacy17)},SelectedDir+'\\StolasCaptions.exe',False) then RaiseException('fixture 0.17.0');
 Version:='0.17.0';Test('historical location 0.17.0',True);
 if PreserveAlias then RaiseException('invented legacy alias');
 SaveStringToFile(SelectedDir+'\\WindowTranscriber.exe','foreign',False);Test('foreign alias',False);
 if not FileCopy({q(legacy17)},SelectedDir+'\\WindowTranscriber.exe',False) then RaiseException('alias fixture');
 Test('recognized alias',True);if not PreserveAlias then RaiseException('missing legacy alias');
 CheckBusy(SelectedDir+'\\StolasCaptions.exe');
 CheckBusy(SelectedDir+'\\WindowTranscriber.exe');
 ForceDirectories(SelectedDir+'\\engine'); SaveStringToFile(SelectedDir+'\\engine\\runtime.dll','fixture',False);
 CheckBusy(SelectedDir+'\\engine\\runtime.dll');
 SelectedDir:={q(official)};Test('no relocation',False);
 Legacy:=False;SelectedDir:=RegisteredDir;Test('unregistered historical directory',False);
 SelectedDir:={q(official)};RegisteredDir:=SelectedDir;
 Test('fresh',True);
 Populate({q(preview)},'StolasTranscript.exe','three'); Preview:=True; PV:='0.18.0-preview.3';Test('preview only',True);
 PV:='0.18.0-preview.2';Test('wrong preview digest',False);PV:='0.18.0-preview.3';
 Populate({q(official)},'StolasCaptions.exe','unknown');Test('foreign official folder',False);
 Legacy:=True;Test('foreign executable',False);
 if not FileCopy({q(legacy17)},SelectedDir+'\\StolasCaptions.exe',False) then RaiseException('official path fixture');
 Legacy:=True;Preview:=False;Test('legacy only',True);Preview:=True;Test('both registrations',True);
 Version:='0.18.0';Test('wrong product version',False);
 if not FileCopy({q(official18)},SelectedDir+'\\StolasCaptions.exe',False) then RaiseException('0.18.0 product fixture');
 Test('official 0.18.0 upgrade',True);
 Version:='0.18.1';Test('0.18.0 binary mislabeled as 0.18.1',False);
 if not FileCopy({q(official181)},SelectedDir+'\\StolasCaptions.exe',False) then RaiseException('0.18.1 product fixture');
 Test('official 0.18.1 upgrade',True);
 Version:='0.18.2';Test('0.18.1 mislabeled as 0.18.2',False);
 if not FileCopy({q(official182)},SelectedDir+'\\StolasCaptions.exe',False) then RaiseException('0.18.2 product fixture');
 Test('official 0.18.2 upgrade',True);
 Version:='0.18.3';Test('0.18.2 mislabeled as 0.18.3',False);
 if not FileCopy({q(official183)},SelectedDir+'\\StolasCaptions.exe',False) then RaiseException('0.18.3 product fixture');
 Test('official 0.18.3 upgrade',True);
 Version:='0.18.4';Test('0.18.3 mislabeled as 0.18.4',False);
 if not FileCopy({q(official184)},SelectedDir+'\\StolasCaptions.exe',False) then RaiseException('0.18.4 product fixture');
 Test('official 0.18.4 upgrade',True);
 Corrupt:=True;Test('wrong registered directory',False);Corrupt:=False;Test('valid again',True);
 ForceDirectories({q(root/'StolasCaptions')});ForceDirectories({q(root/'WindowTranscriber')});ForceDirectories({q(root/'StolasCaptions-GPUI-preview')});
 SaveStringToFile({q(root/'StolasCaptions/hold-shortcut.txt')},'',False);
 SaveStringToFile({q(root/'StolasCaptions-GPUI-preview/hold-shortcut.txt')},'F8',False);
 SaveStringToFile({q(root/'StolasCaptions-GPUI-preview/shortcut-enabled.txt')},'true',False);
 SaveStringToFile({q(root/'WindowTranscriber/spoken-language.txt')},'Spanish',False);
 SaveStringToFile({q(root/'StolasCaptions-GPUI-preview/spoken-language.txt')},'English',False);
 SaveStringToFile({q(root/'StolasCaptions-GPUI-preview/main-opacity.txt')},'85',False);
 SaveStringToFile({q(root/'StolasCaptions-GPUI-preview/caption-style.txt')},'custom-style',False);
 SaveStringToFile({q(root/'StolasCaptions-GPUI-preview/personal-icon.bin')},'ignore',False);
 ForceDirectories({q(group)});
 LinkAt({q(group/'Stolas Captions GPUI Preview.lnk')},{q(preview/'StolasTranscript.exe')});
 LinkAt({q(group/'Uninstall preview.lnk')},{q(preview/'unins000.exe')});
 ProbeStep(ssPostInstall);
 if (Hidden<>0) or (Marker<>0) or not LoadStringFromFile({q(root/'StolasCaptions/hold-shortcut.txt')},V) or (V<>'') then RaiseException('disabled binding lost or uninstaller hidden');
 if not LoadStringFromFile({q(root/'StolasCaptions/spoken-language.txt')},V) or (V<>'Spanish') then RaiseException('wrong precedence');
 if not LoadStringFromFile({q(root/'StolasCaptions/main-opacity.txt')},V) or (V<>'85') or FileExists({q(root/'StolasCaptions/personal-icon.bin')}) then RaiseException('invalid migration');
 if not LoadStringFromFile({q(root/'StolasCaptions/caption-style.txt')},V) or (V<>'custom-style') then RaiseException('preview caption style lost');
 if not FileExists({q(preview/'unins000.exe')}) or not Preview then RaiseException('preview uninstaller unavailable');
 if FileExists({q(root/'StolasCaptions/shortcut-enabled.txt')}) then RaiseException('cross-profile binding changed');
 if FileExists({q(group/'Stolas Captions GPUI Preview.lnk')}) or not FileExists({q(group/'Uninstall preview.lnk')}) then RaiseException('shortcut ownership');
 LinkAt({q(group/'Stolas Captions GPUI Preview.lnk')},{q(preview/'unrelated.exe')});
 ProbeStep(ssPostInstall);
 if not FileExists({q(group/'Stolas Captions GPUI Preview.lnk')}) then RaiseException('custom launch link deleted');
 {{ Simulated removal of only official files/registration. No preview uninstall callback exists. }}
 Legacy:=False;DeleteFile({q(official/'StolasCaptions.exe')});
 if not Known(PreviewKey,{q(preview)},'StolasTranscript.exe') or not FileExists({q(group/'Uninstall preview.lnk')}) or
    not FileExists({q(root/'StolasCaptions/main-opacity.txt')}) then RaiseException('rollback/profile unavailable after official removal');
 SaveStringToFile({q(log)},'PASS',True);
 except SaveStringToFile({q(log)},GetExceptionMessage,True);end;
end;
"""
        script=root/"guard.iss";script.write_text("#define ProductExeHash \""+"0"*64+"\"\n[Setup]\nAppName=Migration fixture\nAppVersion=1\nDefaultDirName="+str(root/"unused")+"\nCreateUninstallRegKey=no\nUninstallable=no\nPrivilegesRequired=lowest\nOutputDir="+str(root)+"\nOutputBaseFilename=guard\n[Code]\n"+code,encoding="utf-8-sig")
        subprocess.run([Path(os.environ["LOCALAPPDATA"])/"Programs/Inno Setup 6/ISCC.exe","/Q",script],check=True)
        name="StolasAudit"+uuid.uuid4().hex;desk=win32service.CreateDesktop(name,0,0xF01FF,None);job=win32job.CreateJobObject(None,name+"Guard")
        try:
            p,_=spawn([root/"guard.exe","/VERYSILENT","/SUPPRESSMSGBOXES","/NORESTART"],name,job,dict(os.environ))
            assert win32event.WaitForSingleObject(p,30000)==0
        finally:
            win32job.TerminateJobObject(job,0);job.Close();desk.CloseDesktop()
        receipt=log.read_text().splitlines();print(receipt)
        assert receipt[-1]=="PASS" and not (root/"unused").exists()
if __name__=="__main__":main()
