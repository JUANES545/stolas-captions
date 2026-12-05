"""Run the opt-in UIA test on a non-input desktop using an empty Chromium profile."""
import os
import subprocess
import sys
import tempfile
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


def main(browser, runner, case):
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
        elif case == "selection":
            html=html.replace("e.oninput=report;", "getSelection().extend(e.firstChild.firstChild,11);e.oninput=report;")
        elif case == "ignored":
            html=html.replace("e.oninput=report;", "e.onbeforeinput=ev=>ev.preventDefault();e.oninput=report;")
        page.write_text(html,encoding="utf-8")
        try:
            proc, pid = spawn([browser, "--user-data-dir="+str(root/"profile"),
                               "--app="+page.as_uri(), "--force-renderer-accessibility",
                               "--no-first-run", "--no-default-browser-check",
                               "--disable-background-networking", "--disable-sync",
                               "--disable-extensions", "--disable-session-crashed-bubble"],
                              name, sj, os.environ.copy())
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
            sj.Close()
            desktop.CloseDesktop()


if __name__ == "__main__":
    for case in ("insert","ignored","selection","password","readonly"):
        main(*sys.argv[1:], case)
