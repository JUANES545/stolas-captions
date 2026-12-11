import ctypes
import json
import hashlib
import os
from pathlib import Path
import sys
import tempfile
import time

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "experiments" / "gpui-pilot"))
from private_fixture import assert_private_desktop, gui, Image, run_private, spawn, win32job, win32process, win32ui, W

def image_of(hwnd):
    _,_,w,h=gui.GetClientRect(hwnd)
    ref=gui.GetDC(hwnd); dc=win32ui.CreateDCFromHandle(ref); mem=dc.CreateCompatibleDC()
    bmp=win32ui.CreateBitmap(); bmp.CreateCompatibleBitmap(dc,w,h); mem.SelectObject(bmp)
    try:
        assert ctypes.windll.user32.PrintWindow(hwnd,mem.GetSafeHdc(),3)
        return Image.frombuffer("RGB",(w,h),bmp.GetBitmapBits(True),"raw","BGRX",0,1).copy()
    finally:
        mem.DeleteDC();gui.DeleteObject(bmp.GetHandle());gui.ReleaseDC(hwnd,ref)


def verify(exe, out, desktop):
    assert_private_desktop(desktop)
    import comtypes.client
    mod = comtypes.client.GetModule("UIAutomationCore.dll")
    uia = comtypes.client.CreateObject(mod.CUIAutomation, interface=mod.IUIAutomation)
    job = win32job.CreateJobObject(None, desktop+"Product")
    data = {}

    def wait(fn, timeout=12):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            value = fn()
            if value:
                return value
            time.sleep(.07)
        raise AssertionError(f"timeout: {fn}")

    with tempfile.TemporaryDirectory() as tmp:
        try:
            env=dict(os.environ, LOCALAPPDATA=tmp, APPDATA=tmp)
            review=os.environ.get("STOLAS_FIXTURE_VIEW")=="review"
            picker=os.environ.get("STOLAS_FIXTURE_VIEW")=="picker"
            if not (review or picker): env["STOLAS_FIXTURE_TAIL"]=str(Path(tmp)/"tail")
            if picker:
                twins=[gui.CreateWindowEx(0,"STATIC","Station replay",W.WS_OVERLAPPEDWINDOW,10+i*20,10,200,100,0,0,0,None) for i in range(2)]
                for twin in twins: gui.ShowWindow(twin,W.SW_SHOWNOACTIVATE)
            proc, pid = spawn([exe, f"--window-pid={os.getpid()}" if picker else "--fixture"], desktop, job,env)
            def window():
                roots = []
                gui.EnumWindows(lambda h, _: roots.append(h) if win32process.GetWindowThreadProcessId(h)[1] == pid and gui.IsWindowVisible(h) and gui.GetWindowText(h) == "Stolas Captions" else None, None)
                assert win32process.GetExitCodeProcess(proc) == 259, "frontend exited"
                return roots[0] if roots else None
            hwnd = wait(window)
            root = uia.ElementFromHandle(hwnd)
            def find(name):
                return root.FindFirst(4, uia.CreatePropertyCondition(mod.UIA_NamePropertyId, name))
            def invoke(name):
                wait(lambda: find(name)).GetCurrentPattern(mod.UIA_InvokePatternId).QueryInterface(mod.IUIAutomationInvokePattern).Invoke()
            if picker:
                assert not find("Start").CurrentIsEnabled and not find("Stop").CurrentIsEnabled
                invoke("Choose source")
                names=[f"PID {os.getpid()} · #{h:X} · Station replay" for h in twins]
                wait(lambda:all(find(n) for n in names))
                invoke(names[1]); wait(lambda:find(names[1]))
                path=Path(tmp)/"StolasCaptions"/"shortcut-source.txt"
                wait(path.is_file)
                saved=path.read_text().split()
                assert saved[:2]==["window",str(os.getpid())] and int(saved[3])==twins[1]
                data["selected_exact_twin"]=names[1]
                invoke("Settings")
                gui.DestroyWindow(twins[1])
                invoke("Back")
                # The named source was closed. Never start a capture, even for this fixture.
                opener=wait(lambda:find("Choose source"))
                opener.GetCurrentPattern(mod.UIA_InvokePatternId).QueryInterface(mod.IUIAutomationInvokePattern).Invoke()
                invoke("Refresh windows")
                wait(lambda:find("Station replay") and not find(names[1]))
                invoke("Back")
                wait(lambda:find("Choose source"))
                assert not find("Start").CurrentIsEnabled and saved[0]!="pc"
                data["no_substitution"]=True
                gui.PostMessage(hwnd,W.WM_CLOSE,0,0)
                wait(lambda:win32process.GetExitCodeProcess(proc)!=259)
                data["closed_without_capture"]=True
                return
            if review:
                wait(lambda:find("Stopped"))
                assert find("Start").CurrentIsEnabled and not find("Stop").CurrentIsEnabled
                image=image_of(hwnd)
                assert sum(n for n,v in image.getcolors(image.width*image.height) if v==(24,23,26))>30000
                image.save(out/"transcript-umbral.png")
                tree=root.FindAll(4,uia.CreateTrueCondition())
                data["names"]=[e.CurrentName for e in (tree.GetElement(i) for i in range(tree.Length)) if e.CurrentName]
                wait(lambda:find("Copy paragraph 2"))
                data["review"]="Two synthetic paragraphs; idle Start and Stop; latest-paragraph icon"
                invoke("Copy paragraph 2")
                wait(lambda:find("Test buffer: Next stop: Central."))
                data["copied_latest_icon"]=True
                gui.PostMessage(hwnd,W.WM_MOUSEMOVE,0,85|(143<<16))
                invoke("Copy paragraph 1")
                wait(lambda:find("Test buffer: El tren llegó."))
                data["copied_hover_icon"]=True
                return
            wait(lambda: find("Waiting for tail"), 25)
            assert find("Start") and not find("Start").CurrentIsEnabled and find("Stop").CurrentIsEnabled
            data["active_controls"]="Start disabled; Stop enabled"
            _, _, width, height = gui.GetClientRect(hwnd)
            ref=gui.GetDC(hwnd); dc=win32ui.CreateDCFromHandle(ref); mem=dc.CreateCompatibleDC()
            bmp=win32ui.CreateBitmap(); bmp.CreateCompatibleBitmap(dc,width,height); mem.SelectObject(bmp)
            try:
                assert ctypes.windll.user32.PrintWindow(hwnd,mem.GetSafeHdc(),3)
                im=Image.frombuffer("RGB",(width,height),bmp.GetBitmapBits(True),"raw","BGRX",0,1)
                colors=im.getcolors(width*height)
                dark=sum(n for n, rgb in colors if rgb==(24,23,26))
                assert dark > width*height*.05, dark
                im.save(out/"transcript-umbral.png")
                data.update(canvas_pixels=dark, size=[width,height])
            finally:
                mem.DeleteDC();gui.DeleteObject(bmp.GetHandle());gui.ReleaseDC(hwnd,ref)
            editor = wait(lambda: find("Confirmed transcript"))
            text = editor.GetCurrentPattern(mod.UIA_TextPatternId).QueryInterface(mod.IUIAutomationTextPattern)
            content = text.DocumentRange.GetText(-1)
            assert len(content)>65535 and "299. Palabras" in content
            data["initial_characters"]=len(content)
            start = content.index("255. Palabras de prueba.")
            chosen = text.DocumentRange.Clone()
            chosen.MoveEndpointByRange(1, chosen, 0)
            chosen.Move(mod.TextUnit_Character, start)
            chosen.MoveEndpointByUnit(1, mod.TextUnit_Character, len("255. Palabras de prueba."))
            data["target_offset"] = start
            data["range_before_select"] = chosen.GetText(-1)
            editor.SetFocus()
            chosen.Select()
            selection=lambda: text.GetSelection().GetElement(0).GetText(-1)
            time.sleep(.25)
            data["uia_select_applied"] = selection()=="255. Palabras de prueba."
            loc=lambda x,y:(x&65535)|((y&65535)<<16)
            # Only addressed messages to the fixture HWND. No global pointer move, keyboard injection or clipboard.
            gui.PostMessage(hwnd,W.WM_LBUTTONDOWN,W.MK_LBUTTON,loc(48,164))
            gui.PostMessage(hwnd,W.WM_MOUSEMOVE,W.MK_LBUTTON,loc(146,164))
            gui.PostMessage(hwnd,W.WM_LBUTTONUP,0,loc(146,164))
            time.sleep(.3)
            data["pointer_drag_selection"]=selection()
            if not data["uia_select_applied"]:
                invoke("Select sample range")
                wait(lambda: selection()=="255. Palabras de prueba.")
            def top():
                visible=text.GetVisibleRanges()
                return visible.GetElement(0).GetText(50) if visible.Length else None
            before=top()
            time.sleep(.2)
            before_image=image_of(hwnd).crop((45,145,680,222))
            Path(tmp,"tail").touch()
            wait(lambda:find("Stopped"))
            assert text.DocumentRange.GetText(-1).endswith("Buffered final.")
            assert selection()=="255. Palabras de prueba."
            data.update(selected_after_tail=selection(), visible_before=before, visible_after=top())
            if before is not None: assert top()==before
            after_image=image_of(hwnd).crop((45,145,680,222))
            data["reading_pixels_before"]=hashlib.sha256(before_image.tobytes()).hexdigest()
            data["reading_pixels_after"]=hashlib.sha256(after_image.tobytes()).hexdigest()
            assert len(before_image.getcolors(65536))>10 and before_image.tobytes()==after_image.tobytes(), "reading viewport moved"
            invoke("Copy selection"); wait(lambda:find("Test buffer: 255. Palabras de prueba."))
            data["copy_selection"]=True
            invoke("Copy paragraph")
            wait(lambda:find("Test buffer: 255. "+"Palabras de prueba. "*13))
            data["copy_paragraph"]=True
            invoke("Settings");wait(lambda:find("Spoken language: Auto"))
            invoke("Spoken language: Auto");wait(lambda:find("Spoken language: Spanish"))
            invoke("Back");wait(lambda:find("Confirmed transcript"))
            data["language_setting"]=True
            invoke("Clear");wait(lambda:not text.DocumentRange.GetText(-1))
            Path(tmp,"tail").unlink()
            invoke("Start");wait(lambda:find("Waiting for tail"))
            invoke("Stop");invoke("Clear");Path(tmp,"tail").touch()
            wait(lambda:find("Stopped"))
            assert not text.DocumentRange.GetText(-1)
            data["clear_after_stop"]=True
        finally:
            win32job.TerminateJobObject(job,0);job.Close()
            (out/"transcript-evidence.json").write_text(json.dumps(data,indent=2),encoding="utf-8")

if __name__=="__main__":
    run_private(verify)
