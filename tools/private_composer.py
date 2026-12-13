"""Run the opt-in UIA test on a non-input desktop using an empty Chromium profile."""
import os
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path

import win32event
import win32job
import win32process
import win32service


def spawn(argv, desktop, job, env):
    si = win32process.STARTUPINFO()
    si.lpDesktop = desktop
    hp, ht, pid, _ = win32process.CreateProcess(
        str(argv[0]), subprocess.list2cmdline(list(map(str, argv))), None, None, False,
        0x08000004, env, None, si)
    try:
        win32job.AssignProcessToJobObject(job, hp)
        win32process.ResumeThread(ht)
    except Exception:
        win32process.TerminateProcess(hp, 1)
        raise
    finally:
        ht.Close()
    return hp, pid


def main(browser, runner, case, host="chromium"):
    name = "StolasComposer" + uuid.uuid4().hex
    desktop = win32service.CreateDesktop(name, 0, 0x000F01FF, None)
    sj = win32job.CreateJobObject(None, name + "Job")
    info = win32job.QueryInformationJobObject(sj, win32job.JobObjectExtendedLimitInformation)
    info["BasicLimitInformation"]["LimitFlags"] |= win32job.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    win32job.SetInformationJobObject(sj, win32job.JobObjectExtendedLimitInformation, info)
    with tempfile.TemporaryDirectory(prefix="stolas-composer-") as directory:
        root = Path(directory)
        page = root / "composer.html"
        html="""<!doctype html><meta charset=utf-8><title>Stolas isolated composer</title>
<form><div class="tiptap ProseMirror" style="white-space:pre-wrap" contenteditable=true aria-multiline=true aria-label="Synthetic composer"><p>Before  after</p></div>
<input type=password aria-label="Protected"><button>Send</button><output aria-label="No insertion"></output></form>
<script>const e=document.querySelector('[contenteditable]'); e.focus();
getSelection().collapse(e.firstChild.firstChild,7);
const out=document.querySelector('output'); let submitted=false;
function report(){out.setAttribute('aria-label',submitted?'Unexpected submit':e.textContent.replaceAll('\\u00a0',' ')==='Before café after'?'Verified synthetic insertion':'No insertion')}
document.onkeydown=ev=>{if(ev.key==='Enter'){submitted=true;report()}};
document.forms[0].onsubmit=ev=>{ev.preventDefault();submitted=true;report()};
e.oninput=report;</script>"""
        if case in ("password","readonly"):
            kind = "type=password" if case == "password" else "type=text readonly"
            html=f'<!doctype html><title>Stolas isolated composer</title><input {kind} autofocus aria-label="Synthetic composer">'
        elif case == "other-editor":
            html=html.replace("<button>Send",'<input aria-label="Other editor" value="Keep C"><button>Send')
        elif case == "live-toggle":
            html=html.replace('e.oninput=report;',"""let taps=0,down=false;
function state(){out.setAttribute('aria-label', submitted?'Unexpected submit':`DOM ${down?'down':taps}: ${e.textContent.replaceAll('\\u00a0',' ')}`)}
document.addEventListener('keydown',ev=>{if(ev.code==='F8' && !ev.repeat){taps++;down=true;state()}});
document.addEventListener('keyup',ev=>{if(ev.code==='F8'){down=false;state()}});
e.oninput=state;""")
        elif case == "selection":
            html=html.replace("e.oninput=report;", "getSelection().extend(e.firstChild.firstChild,11);e.oninput=report;")
        elif case == "ignored":
            html=html.replace("e.oninput=report;", "e.onbeforeinput=ev=>ev.preventDefault();e.oninput=report;")
        elif case == "empty":
            html=html.replace("<p>Before  after</p>", "<p><br></p>").replace("collapse(e.firstChild.firstChild,7)", "collapse(e.firstChild,0)").replace("==='Before café after'", "==='café'")
        elif case == "chip":
            html=html.replace("<p>Before  after</p>",'<span contenteditable="false">Tool</span><p>Before  after</p>').replace("collapse(e.firstChild.firstChild,7)","collapse(e.lastChild.firstChild,7)").replace("==='Before café after'","==='ToolBefore café after'")
        elif case in ('probe-alt-minus','probe-f8'):
            code = 'Minus' if case == 'probe-alt-minus' else 'F8'
            alt = 'true' if case == 'probe-alt-minus' else 'false'
            html = html.replace("==='Before café after'","==='Before café aquí after'").replace('e.oninput=report;',f"""
let held=false, valid=false;
document.onkeydown=ev=>{{if(ev.code==='{code}'){{held=true;valid=ev.altKey==={alt};
out.setAttribute('aria-label', valid?'Fixture key down':'Modifier state not reproduced')}} else if(ev.key!=='Alt') submitted=true;}};
document.onkeyup=ev=>{{if(ev.code==='{code}'){{held=false;report();if(out.getAttribute('aria-label')==='Verified synthetic insertion')out.setAttribute('aria-label','Released without duplication')}}}};
e.oninput=()=>{{report();if(!held || !valid)out.setAttribute('aria-label','No held-key receipt')}};
""")
        page.write_text(html + "<style>:root{color-scheme:dark;background:#000}</style>",encoding="utf-8")
        host_env = os.environ.copy()
        flags = ["--user-data-dir="+str(root/"profile"),
                               "--app="+page.as_uri(), "--force-renderer-accessibility",
                               "--no-first-run", "--no-default-browser-check",
                               "--disable-background-networking", "--disable-sync",
                               "--disable-extensions", "--disable-session-crashed-bubble"]
        if host == "webview2":
            host_env["WEBVIEW2_USER_DATA_FOLDER"] = str(root/"profile")
            host_env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = "--force-renderer-accessibility --disable-background-networking"
            script = root/"fixture.py"
            script.write_text("import sys,webview\nfrom pathlib import Path\np=Path(sys.argv[1]);webview.create_window('Stolas isolated composer',html=p.read_text(encoding='utf-8'));webview.start(gui='edgechromium',storage_path=str(p.parent/'profile'))",encoding="utf8")
            cmd = [sys.executable,script,page]
        elif host == "electron":
            script = root/"main.js"
            script.write_text("""const {app,BrowserWindow}=require('electron');const path=require('node:path');
app.setPath('userData',path.join(__dirname,'profile'));app.commandLine.appendSwitch('force-renderer-accessibility');
let w;app.whenReady().then(()=>{app.setAccessibilitySupportEnabled(true);w=new BrowserWindow({title:'Stolas isolated composer',backgroundColor:'#171717',webPreferences:{contextIsolation:true,nodeIntegration:false}});w.loadFile(path.join(__dirname,'composer.html'));w.webContents.once('did-finish-load',()=>{w.focus();w.webContents.focus()})});""",encoding="utf8")
            cmd=[browser,*[f for f in flags if not f.startswith("--app=")],script]
        else:
            cmd=[browser,*flags]
        try:
            proc, pid = spawn(cmd,name,sj,host_env)
            env = dict(os.environ, STOLAS_COMPOSER_PID=str(pid), STOLAS_COMPOSER_DESKTOP=name,
                       STOLAS_COMPOSER_RESULT=str(root/"result"),STOLAS_COMPOSER_CASE=case)
            test, _ = spawn([runner, "--ignored", "--exact",
                             "hold_to_type::destination::tests::isolated_contenteditable"], name, sj, env)
            if win32event.WaitForSingleObject(test, 40000) != 0:
                raise RuntimeError("Private composer test timed out")
            receipt = root/"result"
            print(receipt.read_text(encoding="utf-8") if receipt.exists() else "No test receipt")
            if win32process.GetExitCodeProcess(test):
                raise RuntimeError("Private composer did not confirm delivery")
        finally:
            win32job.TerminateJobObject(sj, 0)
            if "proc" in locals():
                win32event.WaitForSingleObject(proc, 5000)
            deadline = time.monotonic() + 5
            while win32job.QueryInformationJobObject(sj, win32job.JobObjectBasicAccountingInformation)["ActiveProcesses"]:
                if time.monotonic() >= deadline:
                    raise RuntimeError("Private host processes did not exit")
                time.sleep(.025)
            sj.Close()
            desktop.CloseDesktop()


if __name__ == "__main__":
    for case in (sys.argv[4:] or ("composition-fallback","empty","insert","chip","focus-change","ignored","selection","password","readonly")):
        main(sys.argv[1],sys.argv[2],case,sys.argv[3] if len(sys.argv)>3 else "chromium")
