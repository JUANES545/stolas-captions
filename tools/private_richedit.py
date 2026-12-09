"""Cross-process TOM regression on a non-input desktop, no real keyboard or audio."""
import ctypes
import os
from pathlib import Path
import sys
import tempfile
import time
import uuid

import pythoncom
import win32event
import win32gui
import win32job
import win32process
import win32service
from private_composer import spawn


def host(root):
    pythoncom.OleInitialize()
    lib = ctypes.WinDLL("msftedit")
    hwnd = win32gui.CreateWindowEx(0, "RICHEDIT50W", "Before  after",
                                    0x50000004, 0, 0, 920, 160, -3, 0, 0, None)
    if "STOLAS_DEMO_DIR" in os.environ:
        import win32ui
        from PIL import Image
        font=win32ui.CreateFont({"name":"Segoe UI","height":-27,"weight":400})
        win32gui.SendMessage(hwnd,0x30,font.GetSafeHandle(),1)
        def capture(h,msg,wp,lp):
            if msg!=0x8051:return win32gui.CallWindowProc(old,h,msg,wp,lp)
            ref=win32gui.GetDC(h);dc=win32ui.CreateDCFromHandle(ref);mem=dc.CreateCompatibleDC()
            bmp=win32ui.CreateBitmap();bmp.CreateCompatibleBitmap(dc,920,160);mem.SelectObject(bmp)
            win32gui.SendMessage(h,0x318,mem.GetSafeHdc(),4|8)
            im=Image.frombuffer('RGB',(920,160),bmp.GetBitmapBits(True),'raw','BGRX',0,1)
            im.save(Path(os.environ["STOLAS_DEMO_DIR"])/f"native-{wp}.png")
            mem.DeleteDC();win32gui.DeleteObject(bmp.GetHandle());win32gui.ReleaseDC(h,ref)
            return 1
        old=win32gui.SetWindowLong(hwnd,-4,capture)
    win32gui.SendMessage(hwnd, 0x00B1, 7, 7)
    (root/"field").write_text(str(hwnd))
    win32gui.PumpMessages()


def main(runner):
    name="StolasRichEdit"+uuid.uuid4().hex
    desktop=win32service.CreateDesktop(name,0,0x000F01FF,None)
    job=win32job.CreateJobObject(None,name+"Job")
    info=win32job.QueryInformationJobObject(job,win32job.JobObjectExtendedLimitInformation)
    info["BasicLimitInformation"]["LimitFlags"] |= win32job.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    win32job.SetInformationJobObject(job,win32job.JobObjectExtendedLimitInformation,info)
    with tempfile.TemporaryDirectory(prefix="stolas-rich-") as d:
        root=Path(d)
        try:
            hostproc,pid=spawn([sys.executable,__file__,"--host",d],name,job,os.environ.copy())
            end=time.monotonic()+8
            while not (root/"field").exists() and time.monotonic()<end: time.sleep(.04)
            env=dict(os.environ,STOLAS_RICH_PID=str(pid),STOLAS_RICH_DESKTOP=name,
                     STOLAS_RICH_HWND=(root/"field").read_text(),STOLAS_RICH_RESULT=str(root/"result"))
            test,_=spawn([runner,"--ignored","--exact","hold_to_type::composition::tests::private_external_richedit"],name,job,env)
            if win32event.WaitForSingleObject(test,20000)!=0: raise RuntimeError("Fixture timed out")
            print((root/"result").read_text(encoding="utf8"))
            if win32process.GetExitCodeProcess(test): raise RuntimeError("External RichEdit test failed")
        finally:
            win32job.TerminateJobObject(job,0)
            if "hostproc" in locals(): win32event.WaitForSingleObject(hostproc,3000)
            job.Close()
            desktop.CloseDesktop()


if __name__=="__main__":
    if sys.argv[1]=="--host": host(Path(sys.argv[2]))
    else: main(sys.argv[1])
