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
            env["STOLAS_FIXTURE_PANIC"]=str(out/"panic.txt")
            review=os.environ.get("STOLAS_FIXTURE_VIEW")=="review"
            picker=os.environ.get("STOLAS_FIXTURE_VIEW")=="picker"
            queue=os.environ.get("STOLAS_FIXTURE_VIEW")=="monitor-queue"
            asr=os.environ.get("STOLAS_FIXTURE_VIEW")=="pcm"
            parity=os.environ.get("STOLAS_FIXTURE_VIEW")=="parity"
            static=os.environ.get("STOLAS_FIXTURE_VIEW")=="static"
            wave=static or os.environ.get("STOLAS_FIXTURE_VIEW")=="wave"
            copying=os.environ.get("STOLAS_FIXTURE_VIEW") in ("copy-race","copy-clear","reader-tail")
            if copying:
                env["STOLAS_FIXTURE_APPEND"]=str(Path(tmp)/"append")
                env["STOLAS_FIXTURE_COPY_BUSY"]=str(Path(tmp)/"busy")
            if os.environ.get("STOLAS_FIXTURE_VIEW") in ("copy-cancel","row-rollaway"):
                env["STOLAS_FIXTURE_COPY_BUSY"]=str(Path(tmp)/"busy")
            if static:
                folder=Path(tmp)/"StolasCaptions";folder.mkdir()
                (folder/"indicator.txt").write_text("false auto")
            recovery=os.environ.get("STOLAS_FIXTURE_VIEW") in ("recovery","declined-append","partial-review")
            arm_mode=os.environ.get("STOLAS_FIXTURE_VIEW")
            if arm_mode=="transport":env["STOLAS_FIXTURE_TRANSPORT"]=str(Path(tmp)/"transport")
            if arm_mode=="source-race":env["STOLAS_FIXTURE_APPEND"]=str(Path(tmp)/"append")
            if arm_mode=="queued-error":env["STOLAS_FIXTURE_DELAY_TRANSLATION_NOTICE"]=str(Path(tmp)/"queued")
            if arm_mode in ("notice-order","recovery-capacity"):
                env["STOLAS_FIXTURE_RECOVERY"]="1"
                env["STOLAS_FIXTURE_ENQUEUE"]=str(Path(tmp)/"enqueue")
            if arm_mode=="recovery-capacity":
                env["STOLAS_FIXTURE_RECOVERY_COUNT"]=str(Path(tmp)/"count")
            if arm_mode in ("record-save","recorder","arm-stop","arm-cancel","arm-off"):env["STOLAS_FIXTURE_ARM"]=str(Path(tmp)/"registration.log")
            if arm_mode=="arm-cancel":env["STOLAS_FIXTURE_RECOVERY"]="1"
            if arm_mode in ("burst","high-water"):env["STOLAS_FIXTURE_BURST"]="1"
            if arm_mode=="high-water":env["STOLAS_FIXTURE_HIGH_WATER"]="1"
            env["STOLAS_FIXTURE_CONTRAST"]=str(Path(tmp)/"contrast")
            if recovery:env["STOLAS_FIXTURE_RECOVERY"]="1"
            if recovery:env["STOLAS_FIXTURE_REFUSE_APPEND"]=str(Path(tmp)/"refuse-append")
            if recovery and arm_mode!="partial-review":env["STOLAS_FIXTURE_ENQUEUE"]=str(Path(tmp)/"enqueue")
            if arm_mode=="partial-review":env["STOLAS_FIXTURE_PARTIAL"]="1"
            if wave: env["STOLAS_FIXTURE_WAVE"]=str(out/"frames.txt")
            if not (review or picker or asr or wave or recovery or parity or copying or arm_mode in ("recorder","record-save","languages","source-race")): env["STOLAS_FIXTURE_TAIL"]=str(Path(tmp)/"tail")
            if picker or queue or arm_mode=="source-race":
                twins=[gui.CreateWindowEx(0,"STATIC","Station replay",W.WS_OVERLAPPEDWINDOW,10+i*20,10,200,100,0,0,0,None) for i in range(1 if arm_mode=="source-race" else 2)]
                for twin in twins: gui.ShowWindow(twin,W.SW_SHOWNOACTIVATE)
                for title in ("ZZ Alpha","ZZ Bravo"):
                    extra=gui.CreateWindowEx(0,"STATIC",title,W.WS_OVERLAPPEDWINDOW,20,20,180,120,0,0,0,None)
                    gui.ShowWindow(extra,W.SW_SHOWNOACTIVATE)
                env["STOLAS_FIXTURE_DWM"]=str(out/"dwm.txt")
            if queue:env["STOLAS_FIXTURE_THREAD"]=tmp
            if arm_mode=="languages":
                private_exe=Path(tmp)/"languages.exe"
                os.link(exe,private_exe)
                exe=private_exe
            proc, pid = spawn([exe, f"--window-pid={os.getpid()}" if picker or queue else "--fixture", "--cpu","--no-shortcut"]+(["--fixture-monitor"] if queue else [])+([f"--window-pid={os.getpid()}"] if arm_mode=="source-race" else []), desktop, job,env)
            def window():
                roots = []
                gui.EnumWindows(lambda h, _: roots.append(h) if win32process.GetWindowThreadProcessId(h)[1] == pid and gui.IsWindowVisible(h) and gui.GetWindowText(h) == "Stolas Captions" else None, None)
                assert win32process.GetExitCodeProcess(proc) == 259, "frontend exited"
                return roots[0] if roots else None
            hwnd = wait(window)
            root = uia.ElementFromHandle(hwnd)
            def find(name):
                try:
                    return uia.ElementFromHandle(hwnd).FindFirst(4, uia.CreatePropertyCondition(mod.UIA_NamePropertyId, name))
                except comtypes.COMError as e:
                    assert win32process.GetExitCodeProcess(proc)==259, f"app exited: {win32process.GetExitCodeProcess(proc):#x}"
                    if e.hresult not in (-2147418113,-2147220991):raise
                    return None
            def invoke(name):
                wait(lambda: find(name)).GetCurrentPattern(mod.UIA_InvokePatternId).QueryInterface(mod.IUIAutomationInvokePattern).Invoke()
            def editor_point(x,y):
                box=wait(lambda:find("Confirmed transcript")).CurrentBoundingRectangle
                return gui.ScreenToClient(hwnd,(box.left+x,box.top+y))
            scenario=os.environ.get("STOLAS_FIXTURE_VIEW")
            def key(vk):
                gui.PostMessage(hwnd,W.WM_KEYDOWN,vk,1)
                gui.PostMessage(hwnd,W.WM_KEYUP,vk,0xc0000001)
            if scenario=="source-race":
                wait(lambda:find("Stopped"));invoke("Sample playback");invoke("Station replay")
                saved=Path(tmp)/"StolasCaptions"/"shortcut-source.txt"
                wait(saved.is_file);wait(lambda:find("Start"))
                before=saved.read_bytes()
                invoke("Station replay");tile=wait(lambda:find("Entire PC audio"))
                stale=tile.GetCurrentPattern(mod.UIA_InvokePatternId).QueryInterface(mod.IUIAutomationInvokePattern)
                invoke("Start synthetic dictation")
                wait(lambda:find("Dictation input open"))
                assert not tile.CurrentIsEnabled and not find("Station replay").CurrentIsEnabled
                try:stale.Invoke()
                except comtypes.COMError as err:
                    if err.hresult not in (-2147220992,-2147220991):raise
                invoke("Dispatch stale selection");time.sleep(.15)
                assert find("Dictation input open") and find("Entire PC audio") and saved.read_bytes()==before
                invoke("Back");wait(lambda:find("Stop") and find("Stop").CurrentIsEnabled)
                assert find("Station replay")
                (Path(tmp)/"append").touch();wait(lambda:find("Stopped"))
                data["stale_source"]="dedicated fixture start in picker; stale UIA and direct dispatch did not change saved scope or transport"
                return
            if scenario=="recovery-capacity":
                wait(lambda:find("Waiting for tail"));Path(tmp,"tail").touch();wait(lambda:find("Stopped"))
                Path(tmp,"enqueue").touch()
                uncertain="Delivery unconfirmed. Check the editor, then review the fragment in Settings."
                full="Recovery full. Add or discard a fragment in Settings before dictating."
                wait(lambda:find(uncertain));invoke("Dismiss recovery notice")
                wait(lambda:not find(uncertain));assert find("Review dictation (1)")
                find("Settings").SetFocus();Path(tmp,"count").write_text("2")
                wait(lambda:find("Review dictation (2)") and find(uncertain))
                assert not find("Review marker A") and not find("Private fixture 2")
                key(W.VK_RETURN);wait(lambda:find("Dictation"))
                invoke("Dismiss recovery notice");wait(lambda:not find(uncertain))
                Path(tmp,"count").write_text("8");wait(Path(tmp,"count.blocked").is_file)
                region=wait(lambda:find(full));assert region.CurrentControlType==mod.UIA_StatusBarControlTypeId
                assert region.GetCurrentPropertyValue(mod.UIA_LiveSettingPropertyId)==1
                assert find("Review dictation (8)") and not find("Review marker A") and not find("Private fixture 8")
                image_of(hwnd).save(out/"recovery-full.png")
                invoke("Review dictation (8)")
                for marker in ["Review marker A"]+[f"Private fixture {n}" for n in range(2,9)]:
                    wait(lambda:find(marker));invoke("Discard fragment")
                wait(lambda:find("Dictation"));assert not find(full) and not find("Dismiss recovery notice") and not find("Review dictation (1)")
                data["capacity"]="A dismissed, B arrived without focus change; real ninth admission refused with A still first; all eight explicitly discarded"
                data["announcement"]={"name":full,"control_type":"StatusBar","live_setting":"Polite"}
                return
            if scenario=="notice-order":
                wait(lambda:find("Waiting for tail"))
                Path(tmp,"enqueue").touch()
                wait(lambda:find("Review dictation (1)") and find("Dismiss recovery notice"))
                invoke("Review dictation (1)");wait(lambda:find("Review marker A"))
                Path(tmp,"tail").touch();wait(lambda:find("Stopped"))
                assert find("Review marker A")
                invoke("Discard fragment");wait(lambda:find("Settings"))
                assert not find("Review dictation (1)") and not find("Dismiss recovery notice")
                data["receipt_order"]="later confirmed final did not dismiss A; Done preserved open review; resolving A removed its notice"
                return
            if scenario=="languages":
                import _winapi
                wait(lambda:find("Stopped"));invoke("Settings")
                invoke("Spoken language: Auto");wait(lambda:find("Spoken language: Spanish"))
                assert not find("Target: ES").CurrentIsEnabled and not find("Below").CurrentIsEnabled
                invoke("Translation: off");wait(lambda:find("Retry translation"))
                runtime=Path(os.environ["STOLAS_TEST_TRANSLATION"]).resolve(strict=True)
                _winapi.CreateJunction(str(runtime),str(Path(tmp)/"translation"))
                invoke("Retry translation");wait(lambda:find("Translation: active"),25)
                assert not find("Dismiss translation issue")
                invoke("Target: ES");wait(lambda:find("Target: EN"))
                assert find("Translation: same language") and find("Spoken language: Spanish")
                invoke("Subtitle style");invoke("Text: #FFFFFF")
                find("Gold").SetFocus();key(W.VK_RETURN);wait(lambda:find("Gold (selected)"))
                key(W.VK_ESCAPE);wait(lambda:find("Text: #FFFFFF"))
                invoke("Text: #FFFFFF");invoke("Gold");invoke("Apply color");wait(lambda:find("Text: #FFD166"))
                cfg=Path(tmp)/"StolasCaptions"/"caption-style.txt"
                prior=cfg.read_bytes();invoke("Text: #FFD166")
                field=find("Hex color")
                val=field.GetCurrentPattern(mod.UIA_ValuePatternId).QueryInterface(mod.IUIAutomationValuePattern)
                val.SetValue("#invalid");wait(lambda:val.CurrentValue=="#invalid")
                invoke("Apply color");wait(lambda:find("Enter six hexadecimal digits."))
                assert cfg.read_bytes()==prior
                invoke("Cancel color");wait(lambda:find("Text: #FFD166"))
                data["languages"]="real worker startup failure and successful retry; EN→EN skipped, spoken ES unchanged"
                data["swatches"]="Enter, Esc, selection, apply and invalid hex checked against saved bytes"
                return
            if scenario=="transport":
                def step(n,label):
                    (Path(tmp)/"transport").write_text(str(n)); wait(lambda:find(label))
                wait(lambda:find("Waiting for audio"))
                step(1,"Audio is silent or too quiet")
                step(2,"Processing buffered audio")
                invoke("Reading view");wait(lambda:find("Processing buffered audio"))
                step(3,"Processing buffered audio");step(4,"Audio received")
                step(5,"Dismiss dictation issue");step(6,"Copy all")
                step(7,"Finishing buffered speech…");step(8,"Stopped")
                text=find("Confirmed transcript").GetCurrentPattern(mod.UIA_TextPatternId).QueryInterface(mod.IUIAutomationTextPattern).DocumentRange.GetText(-1)
                assert text=="Original confirmed." and find("Dismiss dictation issue") and not find("Processing buffered audio")
                invoke("Dismiss dictation issue");wait(lambda:not find("Dismiss dictation issue"))
                data["transport"]="production update types, synthetic event sequence, original preserved"
                return
            if scenario in ("issue-before","issue-after","queued-error"):
                wait(lambda:find("Waiting for tail"),25)
                invoke("Settings");invoke("Translation: off")
                def translation_error():
                    tree=root.FindAll(4,uia.CreateTrueCondition())
                    return next((e.CurrentName for e in (tree.GetElement(i) for i in range(tree.Length))
                        if e.CurrentName and e.CurrentName.startswith(("Translation off:","Translation unavailable."))), None)
                if scenario=="queued-error":
                    wait(lambda:(Path(tmp)/"queued").is_file())
                    assert not find("Dismiss translation issue")
                else: wait(translation_error)
                invoke("Back");wait(lambda:find("Stop"))
                image_of(hwnd).save(out/"translation-error.png")
                invoke("Stop");Path(tmp,"tail").touch();wait(lambda:find("Stopped"))
                assert bool(translation_error())==(scenario!="issue-before")
                editor=wait(lambda:find("Confirmed transcript"))
                text=editor.GetCurrentPattern(mod.UIA_TextPatternId).QueryInterface(mod.IUIAutomationTextPattern).DocumentRange.GetText(-1)
                assert text.endswith("Buffered final.")
                image_of(hwnd).save(out/"error-after-stop.png")
                if scenario!="issue-before":
                    invoke("Dismiss translation issue");wait(lambda:not translation_error())
                data["original_preserved"]=True
                data["error_survived_stop"]=scenario!="issue-before"
                return
            if scenario in ("reading-before","reading-after","reading-settings","reading-unicode","reading-reverse","reading-192","copy-history","copy-cancel","row-rollaway"):
                wait(lambda:find("Waiting for tail"),25)
                invoke("Select sample range")
                editor=wait(lambda:find("Confirmed transcript"))
                editor.SetFocus()
                old=wait(lambda:find("Copy latest paragraph 302") or find("Copy latest"))
                dpi=192 if scenario=="reading-192" else ctypes.windll.user32.GetDpiForWindow(hwnd)
                factor=dpi/96
                data["dpi_simulated" if scenario=="reading-192" else "dpi_native"]=dpi
                assert old.CurrentBoundingRectangle.bottom-old.CurrentBoundingRectangle.top >= 32*factor
                hover=None
                area=editor.CurrentBoundingRectangle
                for y in range(16, int((area.bottom-area.top)/factor)-4, 12):
                    x1,y1=editor_point(round(30*factor),round(y*factor))
                    gui.PostMessage(hwnd,W.WM_MOUSEMOVE,0,(y1<<16)|x1)
                    time.sleep(.04)
                    if hover is None:
                        for near in (257,259,256,260):
                            if find("Copy paragraph "+str(near)):hover=near;break
                    elif find("Copy paragraph "+str(hover)):
                        # Same logical paragraph on its next wrapped line.
                        break
                    else:hover=None
                time.sleep(.15)
                image_of(hwnd).save(out/"copy-history.png")
                data["latest_name"]=old.CurrentName
                data["latest_in_editor"]=old.CurrentBoundingRectangle.top < editor.CurrentBoundingRectangle.bottom
                expected=scenario!="reading-before"
                assert data["latest_in_editor"] != expected
                if scenario=="row-rollaway":
                    assert hover is not None
                    label="Copy paragraph "+str(hover)
                    action=find(label);action.SetFocus()
                    r=action.CurrentBoundingRectangle
                    x,y=gui.ScreenToClient(hwnd,((r.left+r.right)//2,(r.top+r.bottom)//2))
                    pt=(y<<16)|(x&65535)
                    gui.PostMessage(hwnd,W.WM_MOUSEMOVE,0,pt);gui.PostMessage(hwnd,W.WM_LBUTTONDOWN,W.MK_LBUTTON,pt)
                    time.sleep(.15)
                    sx,sy=gui.ClientToScreen(hwnd,editor_point(30,40))
                    for _ in range(10):gui.PostMessage(hwnd,W.WM_MOUSEWHEEL,120*10<<16,(sy<<16)|(sx&65535))
                    wait(lambda:not find(label))
                    key(W.VK_F6);gui.PostMessage(hwnd,W.WM_LBUTTONUP,0,pt);time.sleep(.2)
                    nodes=root.FindAll(4,uia.CreateTrueCondition())
                    names=[nodes.GetElement(i).CurrentName or "" for i in range(nodes.Length)]
                    receipts=[n for n in names if n.startswith("Test buffer:")]
                    assert all(r=="Test buffer: 255. Palabras de prueba." for r in receipts),receipts
                    data["unmounted_original_did_not_copy_or_rebind"]=True
                    return
                if scenario=="copy-cancel":
                    old.SetFocus();key(W.VK_F6) # This fixture dispatches Shift+Enter, not bare Enter.
                    Path(tmp,"tail").touch();wait(lambda:find("Stopped"))
                    invoke("Copy latest");wait(lambda:find("Test buffer: Buffered final."))
                    data["modified_gesture_did_not_pin_old_latest"]=True
                    return
                if scenario=="copy-history":
                    assert hover is not None
                    def receipt(s):wait(lambda:find("Test buffer: "+s))
                    invoke("Copy paragraph "+str(hover));receipt(f"{hover-3:03}. "+"Palabras de prueba. "*13)
                    invoke("Copy selection");receipt("255. Palabras de prueba.")
                    invoke("Copy paragraph");receipt("255. "+"Palabras de prueba. "*13)
                    r=find("Copy latest").CurrentBoundingRectangle
                    x,y=gui.ScreenToClient(hwnd,((r.left+r.right)//2,(r.top+r.bottom)//2))
                    pt=(y<<16)|(x&65535)
                    gui.PostMessage(hwnd,W.WM_MOUSEMOVE,0,pt);gui.PostMessage(hwnd,W.WM_LBUTTONDOWN,W.MK_LBUTTON,pt)
                    time.sleep(.1);Path(tmp,"tail").touch();wait(lambda:find("Stopped"))
                    gui.PostMessage(hwnd,W.WM_LBUTTONUP,0,pt);receipt("299. "+"Palabras de prueba. "*13)
                    invoke("Copy latest");receipt("Buffered final.")
                    data["targets"]="separate selection, caret, hovered paragraph, offscreen latest; press survives a new paragraph"
                    return
                def width(dips):
                    l,t,r,b=gui.GetWindowRect(hwnd)
                    w=round(dips*dpi/96)+r-l-gui.GetClientRect(hwnd)[2]
                    gui.SetWindowPos(hwnd,0,0,0,w,b-t,W.SWP_NOZORDER|W.SWP_NOACTIVATE|W.SWP_NOMOVE)
                    time.sleep(.25)
                width(700); editor.SetFocus();width(699)
                data["compact_has_editor"]=bool(find("Confirmed transcript"))
                assert data["compact_has_editor"]==expected
                image_of(hwnd).save(out/"reading-699.png")
                if expected:
                    if scenario=="reading-settings":invoke("Settings")
                    prior=wait(lambda:find("Open accessible transcript"));prior.SetFocus();time.sleep(.2)
                    data["uia_opener_focus_in_compact"]=bool(prior.CurrentHasKeyboardFocus)
                width(700)
                if not expected:return
                if scenario!="reading-settings":
                    data["uia_toggle_focus_on_return"]=bool(wait(lambda:find("Reading view")).CurrentHasKeyboardFocus)
                    key(W.VK_RETURN)
                    wait(lambda:find("Open accessible transcript")) # Enter activates the surviving reading control.
                    invoke("Select sample range");time.sleep(.25) # Revisit the old paragraph in this layout.
                else:
                    key(W.VK_RETURN) # Settings did not unmount its own reader opener.
                    assert not find("Reading view")
                if scenario!="reading-settings":
                    editor=wait(lambda:find("Confirmed transcript"))
                    tp=editor.GetCurrentPattern(mod.UIA_TextPatternId).QueryInterface(mod.IUIAutomationTextPattern)
                    chosen="255. Palabras de prueba."
                    assert tp.GetSelection().GetElement(0).GetText(-1)==chosen
                    opener=wait(lambda:find("Open accessible transcript"))
                    opener.SetFocus()
                    x,y=editor_point(round(24*factor),round(17*factor))
                    gui.PostMessage(hwnd,W.WM_MOUSEMOVE,0,(y<<16)|x)
                    def top_paragraph():
                        nodes=root.FindAll(4,uia.CreatePropertyCondition(mod.UIA_ControlTypePropertyId,mod.UIA_ButtonControlTypeId))
                        ids=[n.removeprefix("Copy paragraph ") for n in (nodes.GetElement(i).CurrentName or "" for i in range(nodes.Length)) if n.startswith("Copy paragraph ")]
                        return int(ids[0]) if len(ids)==1 and ids[0].isdigit() else None
                    top_row=wait(top_paragraph)
                    key(W.VK_RETURN)
                def native():
                    hits=[]
                    gui.EnumWindows(lambda h,_:hits.append(h) if win32process.GetWindowThreadProcessId(h)[1]==pid and gui.GetWindowText(h)=="Stolas Captions - Accessible transcript" else None,None)
                    return hits[0] if hits else None
                h=wait(native);ed=gui.GetDlgItem(h,101)
                if scenario=="reading-settings":
                    data["settings_retained_invoker"]=True
                    gui.PostMessage(ed,W.WM_KEYDOWN,W.VK_ESCAPE,1);wait(lambda:not gui.IsWindow(h))
                    return
                nt=uia.ElementFromHandle(ed).GetCurrentPattern(mod.UIA_TextPatternId).QueryInterface(mod.IUIAutomationTextPattern)
                assert nt.GetSelection().GetElement(0).GetText(-1)==chosen
                first=gui.SendMessage(ed,0xce,0,0) # EM_GETFIRSTVISIBLELINE, then its full UTF-16 position
                native_top=gui.SendMessage(ed,0xbb,first,0)
                data["native_top_utf16"]=native_top
                assert native_top>65535, native_top
                native_doc=nt.DocumentRange.GetText(-1).replace("\r\n","\n").replace("\r","\n")
                native_prefix=native_doc.encode("utf-16-le")[:native_top*2].decode("utf-16-le")
                assert native_prefix.count("\n\n")+1==top_row,(top_row,native_top)
                data["same_top_paragraph"]=top_row
                if scenario=="reading-reverse":
                    doc=nt.DocumentRange.GetText(-1).replace("\r\n","\r")
                    a,b=doc.index("254. Palabras"),doc.index("255. Palabras")+len("255. Palabras")
                    old_a=len(doc[:a].encode("utf-16-le"))//2
                    old_b=len(doc[:b].encode("utf-16-le"))//2
                    gui.SendMessage(ed,0xb1,old_b,old_a)
                    returned=doc[a:b].replace("\r","\n")
                elif scenario=="reading-unicode":
                    doc=nt.DocumentRange.GetText(-1).replace("\r\n","\r")
                    cp=len(doc[:doc.index("Cafe\u0301 🚆")+3].encode("utf-16-le"))//2
                    # Request a native range starting at the combining mark and ending inside the surrogate pair.
                    gui.SendMessage(ed,0xb1,cp+1,cp+4)
                    snap=nt.GetSelection().GetElement(0).GetText(-1)
                    assert snap in ("\u0301 ","\u0301 🚆"),ascii(snap)
                    data["native_unicode_selected"]=ascii(snap)
                    gui.SendMessage(ed,0xb1,cp+1,cp+5)
                    assert nt.GetSelection().GetElement(0).GetText(-1)=="\u0301 🚆"
                    returned="e\u0301 🚆"
                else:
                    nt.DocumentRange.FindText("254. Palabras",False,False).Select()
                    returned="254. Palabras"
                Path(tmp,"tail").touch();wait(lambda:"Buffered final." in nt.DocumentRange.GetText(-1))
                gui.PostMessage(ed,W.WM_KEYDOWN,W.VK_ESCAPE,1);wait(lambda:not gui.IsWindow(h))
                if scenario=="reading-unicode":
                    time.sleep(.15)
                    data["returned_unicode_selected"]=ascii(tp.GetSelection().GetElement(0).GetText(-1))
                wait(lambda:tp.GetSelection().GetElement(0).GetText(-1)==returned)
                data["uia_opener_focus_after_escape"]=bool(find("Open accessible transcript").CurrentHasKeyboardFocus)
                key(W.VK_RETURN);again=wait(native)
                gui.PostMessage(gui.GetDlgItem(again,101),W.WM_KEYDOWN,W.VK_ESCAPE,1);wait(lambda:not gui.IsWindow(again))
                if scenario=="reading-reverse":
                    invoke("Copy paragraph")
                    wait(lambda:find("Test buffer: 254. "+"Palabras de prueba. "*13))
                    data["returned_caret_points_to_first_paragraph"]=True
                data["native_roundtrip"]="initial selection >65k, changed selection retained across final; Escape restored invoker"
                return
            if copying:
                wait(lambda:find("Copy latest paragraph 2"))
                def at(el):
                    box=el.CurrentBoundingRectangle
                    x,y=gui.ScreenToClient(hwnd,((box.left+box.right)//2,(box.top+box.bottom)//2))
                    return (x&65535)|((y&65535)<<16)
                if scenario=="reader-tail":
                    find("Settings").SetFocus();key(W.VK_RETURN)
                    wait(lambda:find("Open accessible transcript")).SetFocus();key(W.VK_RETURN)
                    def native():
                        hits=[]
                        gui.EnumWindows(lambda h,_:hits.append(h) if win32process.GetWindowThreadProcessId(h)[1]==pid and gui.GetWindowText(h)=="Stolas Captions - Accessible transcript" else None,None)
                        return hits[0] if hits else None
                    h=wait(native);ed=gui.GetDlgItem(h,101)
                    tp=uia.ElementFromHandle(ed).GetCurrentPattern(mod.UIA_TextPatternId).QueryInterface(mod.IUIAutomationTextPattern)
                    tp.DocumentRange.FindText("tren",False,False).Select()
                    Path(tmp,"append").touch()
                    wait(lambda:"Doors opening." in tp.DocumentRange.GetText(-1))
                    assert tp.GetSelection().GetElement(0).GetText(-1)=="tren" and tp.GetVisibleRanges().Length
                    gui.PostMessage(ed,W.WM_KEYDOWN,W.VK_ESCAPE,1);wait(lambda:not gui.IsWindow(h))
                    data["native_reader"]="keyboard open; range selection and visible ranges retained across appended final; Escape closed"
                    return
                first="El tren llegó.";second="Next stop: Central."
                def move(x,y):gui.PostMessage(hwnd,W.WM_MOUSEMOVE,0,(x&65535)|((y&65535)<<16))
                move(*editor_point(24,12));button_a=wait(lambda:find("Copy paragraph 1"))
                bbutton=find("Copy latest paragraph 2")
                old_invoke=bbutton.GetCurrentPattern(mod.UIA_InvokePatternId).QueryInterface(mod.IUIAutomationInvokePattern)
                button_a.SetFocus();invoke("Copy latest paragraph 2");wait(lambda:find("Test buffer: "+second))
                bbutton.SetFocus();invoke("Copy paragraph 1");wait(lambda:find("Test buffer: "+first))
                # F6 injects a GPUI ctrl-c event only in this sink-only fixture.
                bbutton.SetFocus();move(*editor_point(24,12));key(W.VK_F6);wait(lambda:find("Test buffer: "+second))
                move(*editor_point(26,12));wait(lambda:find("Copy paragraph 1")).SetFocus();key(W.VK_F6);wait(lambda:find("Test buffer: "+first))
                Path(tmp,"busy").touch();invoke("Copy latest paragraph 2")
                wait(lambda:find("Could not copy: clipboard busy"));assert find("Test buffer: "+first)
                Path(tmp,"busy").unlink()
                bpos=at(find("Copy latest paragraph 2"))
                gui.PostMessage(hwnd,W.WM_MOUSEMOVE,0,bpos);gui.PostMessage(hwnd,W.WM_LBUTTONDOWN,W.MK_LBUTTON,bpos)
                time.sleep(.15)
                if scenario=="copy-clear":
                    invoke("Clear");wait(lambda:not find("Copy latest paragraph 2"))
                    def sink():
                        nodes=root.FindAll(4,uia.CreateTrueCondition())
                        names=[nodes.GetElement(i).CurrentName or "" for i in range(nodes.Length)]
                        return sorted(n for n in names if n.startswith("Test buffer:"))
                    baseline=sink();assert baseline==[]
                    Path(tmp,"append").touch();wait(lambda:find("Stopped") and find("Copy latest paragraph 2"))
                    new_b=find("Copy latest paragraph 2")
                    assert new_b and "Replacement B." in find("Confirmed transcript").GetCurrentPattern(mod.UIA_TextPatternId).QueryInterface(mod.IUIAutomationTextPattern).DocumentRange.GetText(-1)
                    gui.PostMessage(hwnd,W.WM_LBUTTONUP,0,bpos);time.sleep(.12)
                    assert sink()==baseline
                    try:
                        old_invoke.Invoke()
                    except comtypes.COMError as error:
                        assert error.hresult in (-2147220991,-2147467259),error
                    time.sleep(.15)
                    assert sink()==baseline
                    invoke("Copy latest paragraph 2");wait(lambda:find("Test buffer: Replacement B."))
                else:
                    Path(tmp,"append").touch();wait(lambda:find("Stopped"))
                    gui.PostMessage(hwnd,W.WM_LBUTTONUP,0,bpos)
                    wait(lambda:find("Test buffer: "+second))
                    invoke("Copy latest paragraph 2");wait(lambda:find("Test buffer: "+second+" Doors opening."))
                    invoke("Copy paragraph");wait(lambda:find("Test buffer: "+first))
                data["explicit_vs_focused"]=True;data["focused_ctrl_c"]=True;data["busy_kept_sink"]=True
                data["concurrent"]=scenario
                return
            if queue:
                # The product worker uses its real thread message queue, production binding matcher
                # and state machine. Only key-down sampling and the destination/registration are synthetic.
                threadfile=Path(tmp)/"thread";events=Path(tmp)/"events"
                assert not threadfile.exists() and not find("Start").CurrentIsEnabled
                invoke("Choose source");invoke(f"PID {os.getpid()} · #{twins[0]:X} · Station replay")
                wait(threadfile.exists);tid=int(threadfile.read_text())
                def send(t,m,w,l):assert ctypes.windll.user32.PostThreadMessageW(t,m,w,l)
                def log():return events.read_text().splitlines()
                def press(t,key,mods=0):send(t,0x312,1,(key<<16)|mods)
                gui.ShowWindow(hwnd,W.SW_MINIMIZE);wait(lambda:gui.IsIconic(hwnd))
                edit=gui.CreateWindowEx(0,"EDIT","Synthetic editor",W.WS_VISIBLE|W.WS_CHILD,0,0,120,40,twins[0],0,0,None)
                gui.SetActiveWindow(twins[0]);gui.SetFocus(edit);assert gui.GetFocus()==edit
                send(tid,W.WM_APP+77,0,1);press(tid,W.VK_F9);time.sleep(.07);assert log()==[]
                press(tid,W.VK_F8);wait(lambda:log()==["start"]);send(tid,W.WM_APP+77,0,0);wait(lambda:log()==["start","stop"])
                assert gui.IsIconic(hwnd) and gui.GetFocus()==edit
                gui.ShowWindow(hwnd,W.SW_SHOWNOACTIVATE);invoke("Settings");invoke("Dictation")
                invoke("Disarm shortcut")
                # Reconfigure with the actual recorder, not by editing the preference file.
                invoke("Record shortcut");wait(lambda:find("Press keys · Esc to cancel · Delete to clear"))
                gui.PostMessage(hwnd,W.WM_KEYDOWN,W.VK_CONTROL,1);key(ord("J"));gui.PostMessage(hwnd,W.WM_KEYUP,W.VK_CONTROL,0xc0000001)
                wait(lambda:find("Unsaved shortcut"))
                assert not find("Arm shortcut").CurrentIsEnabled
                invoke("Save shortcut");wait(lambda:find("Arm shortcut").CurrentIsEnabled);invoke("Arm shortcut")
                wait(lambda:threadfile.exists() and int(threadfile.read_text())!=tid);tid=int(threadfile.read_text())
                gui.ShowWindow(hwnd,W.SW_MINIMIZE);wait(lambda:gui.IsIconic(hwnd))
                gui.SetActiveWindow(twins[0]);gui.SetFocus(edit)
                press(tid,W.VK_F8);time.sleep(.05);assert len(log())==2
                send(tid,W.WM_APP+77,2,1);press(tid,ord("J"),2);wait(lambda:len(log())==3)
                send(tid,W.WM_APP+77,0,1);wait(lambda:len(log())==4) # Ctrl released first.
                send(tid,W.WM_APP+77,2,1);press(tid,ord("J"),2);wait(lambda:len(log())==5)
                send(tid,W.WM_APP+77,2,0);wait(lambda:len(log())==6) # J released first.
                gui.ShowWindow(hwnd,W.SW_SHOWNOACTIVATE);invoke("Disarm shortcut")
                invoke("Mode: Hold");wait(lambda:find("Mode: Toggle"))
                invoke("Arm shortcut");wait(lambda:threadfile.exists() and int(threadfile.read_text())!=tid);tid=int(threadfile.read_text())
                gui.ShowWindow(hwnd,W.SW_MINIMIZE);wait(lambda:gui.IsIconic(hwnd))
                gui.SetActiveWindow(twins[0]);gui.SetFocus(edit)
                press(tid,ord("J"),2);press(tid,ord("J"),2);wait(lambda:len(log())==7);time.sleep(.05);press(tid,ord("J"),2);wait(lambda:len(log())==8)
                assert log()==["start","stop"]*4 and gui.IsIconic(hwnd) and gui.GetFocus()==edit
                gui.ShowWindow(hwnd,W.SW_SHOWNOACTIVATE);invoke("Back");wait(lambda:find("Window opacity"));invoke("Back")
                wait(lambda:find("Start") and find("Start").CurrentIsEnabled)
                gui.DestroyWindow(twins[0]);invoke("Start")
                wait(lambda:find("Window closed. Choose a source."))
                assert not find("Start").CurrentIsEnabled and not threadfile.exists() and Path(tmp,"source-at-exit").read_text()=="none"
                data["lost_source_disarmed_before_capture"]=True
                invoke("Choose source");invoke("Station replay");wait(threadfile.exists)
                invoke("Settings");invoke("Dictation");wait(lambda:find("Ctrl+J · Toggle · Armed"))
                invoke("Disarm shortcut");wait(lambda:not threadfile.exists())
                invoke("Back");wait(lambda:find("Window opacity"));invoke("Back");invoke("Station replay")
                invoke("ZZ Alpha");wait(lambda:find("Start") and find("Start").CurrentIsEnabled)
                assert not threadfile.exists() and log()==["start","stop"]*4
                data["reselection"]="fresh valid source rearmed; explicit disarm suppressed next selection"
                data["thread_queue"]="F8 Hold then Ctrl+J Toggle; minimized throughout both intervals; other process retained edit focus; stale bindings ignored"
                data["limit"]="Directed WM_HOTKEY, simulated down state; no system registration, physical key or destination writes"
                return
            if scenario in ("recorder","record-save"):
                wait(lambda:find("Stopped"));log=Path(tmp)/"registration.log"
                def calls():return log.read_text().splitlines() if log.exists() else []
                find("Settings").SetFocus();key(W.VK_RETURN)
                wait(lambda:find("Window opacity"));time.sleep(.12)
                key(W.VK_RETURN);wait(lambda:find("Settings"));time.sleep(.15)
                key(W.VK_RETURN);wait(lambda:find("Window opacity"));key(W.VK_ESCAPE);wait(lambda:find("Settings"))
                data["keyboard"]="Enter opens Settings, Enter activates Back, Enter reopens Settings; Escape returns"
                invoke("Settings");invoke("Dictation")
                def begin():
                    invoke("Record shortcut");wait(lambda:find("Press keys · Esc to cancel · Delete to clear"))
                def chord(vk):
                    gui.PostMessage(hwnd,W.WM_KEYDOWN,W.VK_CONTROL,1)
                    gui.PostMessage(hwnd,W.WM_KEYDOWN,W.VK_SHIFT,1)
                    key(vk)
                    gui.PostMessage(hwnd,W.WM_KEYUP,W.VK_SHIFT,0xc0000001)
                    gui.PostMessage(hwnd,W.WM_KEYUP,W.VK_CONTROL,0xc0000001)
                for shift in (False,True):
                    n=len(calls());begin()
                    if shift:gui.PostMessage(hwnd,W.WM_KEYDOWN,W.VK_SHIFT,1)
                    key(W.VK_TAB)
                    if shift:gui.PostMessage(hwnd,W.WM_KEYUP,W.VK_SHIFT,0xc0000001)
                    wait(lambda:calls()[n:]==["false","true"])
                n=len(calls());begin();find("Mode: Hold").SetFocus();wait(lambda:calls()[n:]==["false","true"])
                begin();chord(0xbd);wait(lambda:find("Unsaved shortcut"));invoke("Save shortcut")
                saved=Path(tmp)/"StolasCaptions"/"hold-shortcut.txt"
                wait(lambda:saved.exists() and saved.read_text().strip()=="Ctrl+Shift+-")
                if scenario=="record-save":
                    old=saved.read_bytes()
                    def draft():
                        begin();chord(ord("J"));wait(lambda:find("Unsaved shortcut"))
                    draft();key(W.VK_ESCAPE);wait(lambda:find("Shortcut unchanged"))
                    assert find("Record shortcut") and not find("Window opacity")
                    key(W.VK_ESCAPE);wait(lambda:find("Window opacity"));invoke("Dictation")
                    fail=Path(tmp)/"fail-registration"
                    for both in (False,True):
                        draft()
                        fail.write_text("Ctrl+Shift+J\n"+("Ctrl+Shift+-" if both else ""))
                        invoke("Save shortcut")
                        expected_error=("Shortcut unavailable: Ctrl+Shift+J; previous shortcut preference retained" if not both else
                                        "Shortcut unavailable: Ctrl+Shift+J; previous shortcut preference retained but could not be rearmed: Shortcut unavailable: Ctrl+Shift+-")
                        wait(lambda:find(expected_error))
                        wait(lambda:find("Arm shortcut" if both else "Disarm shortcut") and "failed Ctrl+Shift+J" in log.read_text())
                        wait(lambda:"failed Ctrl+Shift+-" in log.read_text() if both else log.read_text().splitlines()[-1]=="true")
                        assert saved.read_bytes()==old and "persisted=Ctrl+Shift+-" in log.read_text()
                        fail.unlink();key(W.VK_ESCAPE);wait(lambda:find("Shortcut unchanged"))
                    # Explicit disarm after a successful re-arm must survive saving another binding.
                    invoke("Arm shortcut");wait(lambda:find("Disarm shortcut"))
                    invoke("Disarm shortcut");wait(lambda:find("Arm shortcut"))
                    start=len(calls());draft();invoke("Save shortcut")
                    wait(lambda:saved.read_text()=="Ctrl+Shift+J")
                    assert "true" not in calls()[start:] and find("Arm shortcut")
                    data["escape"]="first discarded draft and stayed in Dictation; second returned to Settings"
                    data["save"]="candidate registration failed after availability check; old disk bytes unchanged on both restore success and restore failure; explicitly disarmed Save did not register"
                    return
                begin();chord(ord("J"));wait(lambda:find("Cancel shortcut").CurrentIsEnabled and find("Unsaved shortcut"))
                invoke("Cancel shortcut");wait(lambda:find("Shortcut unchanged"))
                assert saved.read_text().strip()=="Ctrl+Shift+-" and calls()[-1]=="true"
                data["recorder"]="Tab/Shift+Tab/blur restored; physical Ctrl+Shift+OEM_MINUS saved; Ctrl+Shift+J cancelled"
                data["registered_globally"]=False
                return
            if parity:
                wait(lambda:find("Stopped"))
                for width,height,key in [(1020,660,"wide"),(475,565,"compact")]:
                    gui.SetWindowPos(hwnd,0,0,0,width,height,W.SWP_NOACTIVATE|W.SWP_NOZORDER|W.SWP_NOMOVE)
                    time.sleep(.4)
                    image_of(hwnd).save(out/(key+".png"))
                    if find("Reading view"):
                        invoke("Reading view");wait(lambda:find("Capture controls"))
                        invoke("A+");invoke("A−")
                        image_of(hwnd).save(out/(key+"-reading.png"))
                        invoke("Capture controls");wait(lambda:find("Reading view"))
                    invoke("Settings");wait(lambda:find("Window opacity"));time.sleep(.15)
                    image_of(hwnd).save(out/(key+"-settings.png"))
                    invoke("Back");wait(lambda:find("Settings"))
                data["screens"]="matched synthetic PCM, private HWND"
                invoke("Settings");invoke("Dictation");invoke("Record shortcut")
                gui.PostMessage(hwnd,W.WM_KEYDOWN,W.VK_F8,1)
                gui.PostMessage(hwnd,W.WM_KEYUP,W.VK_F8,0xc0000001)
                wait(lambda:find("Unsaved shortcut"))
                data["captured_local_f8"]=True
                return
            if scenario in ("burst","high-water"):
                high=scenario=="high-water"
                wait(lambda:find("Capture stopped at the buffer limit. Buffered audio was processed." if high else "Stopped"))
                editor=wait(lambda:find("Confirmed transcript"))
                text=editor.GetCurrentPattern(mod.UIA_TextPatternId).QueryInterface(mod.IUIAutomationTextPattern).DocumentRange.GetText(-1)
                count=1200 if high else 400
                assert text.split()==[item for i in range(count) for item in ("final",f"{i:03}")]
                data["ordered_finals"]=count
                return
            if scenario=="contrast":
                wait(lambda:find("Waiting for tail"),25)
                before=image_of(hwnd).getpixel((4,4))
                invoke("Settings")
                def slider():return find("Window opacity").GetCurrentPattern(mod.UIA_RangeValuePatternId).QueryInterface(mod.IUIAutomationRangeValuePattern)
                slider().SetValue(85);wait(lambda:slider().CurrentValue==85)
                flag=Path(tmp)/"contrast";flag.touch();gui.SendMessage(hwnd,W.WM_SETTINGCHANGE,0,0)
                wait(lambda:image_of(hwnd).getpixel((4,4))!=before)
                assert not wait(lambda:find("Window opacity")).CurrentIsEnabled and slider().CurrentValue==100
                flag.unlink();gui.PostMessage(hwnd,W.WM_SYSCOLORCHANGE,0,0)
                wait(lambda:find("Window opacity").CurrentIsEnabled and slider().CurrentValue==85)
                data["contrast"]="settings broadcast changed painted background and disabled opacity; reverse restored controls"
                return
            if scenario in ("arm-stop","arm-off","arm-cancel"):
                wait(lambda:find("Waiting for tail"),25)
                log=Path(tmp)/"registration.log"
                if scenario=="arm-cancel":gui.PostMessage(hwnd,W.WM_CLOSE,0,0)
                else:invoke("Stop")
                wait(log.is_file)
                if scenario=="arm-off":
                    invoke("Settings");invoke("Dictation");invoke("Disarm shortcut")
                Path(tmp,"tail").touch()
                if scenario=="arm-cancel":
                    wait(lambda:find("Pending dictation"));invoke("Back")
                else:wait(lambda:find("Stopped"))
                expected=["false"] if scenario=="arm-off" else ["false","true"]
                wait(lambda:log.read_text().splitlines()==expected)
                data["monitor_calls"]=expected
                return
            if scenario in ("color-tail","close-tail"):
                wait(lambda:find("Waiting for tail"),25)
                if scenario=="close-tail":
                    gui.PostMessage(hwnd,W.WM_CLOSE,0,0)
                    wait(lambda:find("Finishing buffered speech…"))
                    Path(tmp,"tail").touch()
                    wait(lambda:win32process.GetExitCodeProcess(proc)!=259)
                    data["single_close_drained"]=True
                    return
                invoke("Settings");invoke("Subtitle style");invoke("Text: #FFFFFF")
                def modal():
                    hits=[]
                    gui.EnumWindows(lambda h,_:hits.append(h) if win32process.GetWindowThreadProcessId(h)[1]==pid and gui.GetClassName(h)=="#32770" and gui.IsWindowVisible(h) else None,None)
                    return hits[0] if hits else None
                legacy=wait(modal) if os.environ.get("STOLAS_FIXTURE_LEGACY_MODAL") else None
                if legacy:
                    data["native_modal"]=True
                    Path(tmp,"tail").touch();time.sleep(1)
                    gui.PostMessage(legacy,W.WM_CLOSE,0,0)
                else:
                    wait(lambda:find("Apply color"))
                    Path(tmp,"tail").touch()
                    wait(lambda:find("Stopped"))
                    invoke("Cancel color")
                wait(lambda:find("Stopped"))
                invoke("Back");invoke("Back")
                editor=wait(lambda:find("Confirmed transcript"))
                contents=editor.GetCurrentPattern(mod.UIA_TextPatternId).QueryInterface(mod.IUIAutomationTextPattern).DocumentRange.GetText(-1)
                assert contents.endswith("Buffered final.")
                data["delivered_last_final_and_done"]=True
                return
            if wave:
                def badge_hwnd():
                    hits=[]
                    gui.EnumWindows(lambda h,_:hits.append(h) if win32process.GetWindowThreadProcessId(h)[1]==pid and gui.GetWindowText(h)=="Dictation indicator" and gui.IsWindowVisible(h) else None,None)
                    return hits[0] if hits else None
                fg=gui.GetForegroundWindow()
                badge=wait(badge_hwnd)
                assert gui.GetClassName(badge)=="Zed::Window"
                assert gui.GetForegroundWindow()==fg and fg!=badge
                assert gui.SendMessage(badge,W.WM_MOUSEACTIVATE,hwnd,0)==3
                l,t,r,b=gui.GetWindowRect(badge)
                behind=gui.CreateWindowEx(0,"BUTTON","Badge hit target",W.WS_POPUP|W.BS_PUSHBUTTON,l,t,r-l,b-t,0,0,0,None)
                gui.SetWindowPos(behind,badge,l,t,r-l,b-t,W.SWP_NOACTIVATE|W.SWP_SHOWWINDOW)
                pt=((l+r)//2,(t+b)//2)
                assert gui.WindowFromPoint(pt)==behind
                data["badge_hit_test"]="MA_NOACTIVATE; retained foreground; other-process button hit"
                first=image_of(badge); first.save(out/"badge-first.png")
                data["badge_size"]=first.size
                data["first_colors"]=sorted(first.getcolors(first.width*first.height),reverse=True)[:6]
                def measure():
                    im=image_of(badge); pts=[(x,y) for y in range(im.height) for x in range(im.width) if (lambda p:p[0]>175 and p[0]>p[1]+35)(im.getpixel((x,y)))]
                    if not pts:return None
                    height=max(y for _,y in pts)-min(y for _,y in pts)+1
                    if height>5 and not (out/"badge-active.png").exists(): im.save(out/"badge-active.png")
                    return (len(pts),height)
                quiet=wait(measure)
                data["quiet_ink_pixels"],data["quiet_height"]=quiet
                assert quiet[0]>=40 and quiet[1]<=4
                def luminance(rgb):
                    s=[c/255 for c in rgb]
                    return sum(v*k for v,k in zip([c/12.92 if c<=.04045 else ((c+.055)/1.055)**2.4 for c in s],[.2126,.7152,.0722]))
                colors=image_of(badge).getcolors(100000)
                fg=max((n,rgb) for n,rgb in colors if rgb[0]>175 and rgb[0]>rgb[1]+35)[1]
                bg=max(colors)[1]
                data["quiet_contrast"]=(luminance(fg)+.05)/(luminance(bg)+.05)
                assert data["quiet_contrast"]>=3
                if static:
                    time.sleep(2.5)
                    assert measure()==quiet
                    data["static_unchanged_under_pcm"]=True
                    return
                motion=wait(lambda: (v if v and v[1]>5 else None) if (v:=measure()) else None)
                data["animated_height"]=motion[1]
                frames=out/"frames.txt"
                wait(frames.is_file,12)
                times=[int(t) for t in frames.read_text().splitlines()]
                assert len(times)>2,times
                stamp=frames.stat().st_mtime_ns
                time.sleep(1)
                assert frames.stat().st_mtime_ns==stamp
                assert measure()==quiet
                data.update(frames=len(times),span_ms=(times[-1]-times[0])/1000,mean_fps=(len(times)-1)*1e6/(times[-1]-times[0]),idle_seconds=1)
                wait(lambda:(out/"frames.packets").is_file())
                wait(lambda:not badge_hwnd())
                assert gui.WindowFromPoint(pt)==behind
                gui.DestroyWindow(behind)
                return
            if recovery:
                from recovery_fixture import verify as review_checks
                wait(lambda:find("Stop") and not find("Stop").CurrentIsEnabled)
                review_checks(scenario,tmp,out,hwnd,find,wait,invoke,key,mod,gui,W,image_of,data)
                return
            if asr:
                wait(lambda:find("Stopped"),65)
                editor=wait(lambda:find("Confirmed transcript"))
                text=editor.GetCurrentPattern(mod.UIA_TextPatternId).QueryInterface(mod.IUIAutomationTextPattern).DocumentRange.GetText(-1)
                data["engine_transcript"]=text
                assert "estación" in text.lower() and "window" in text.lower(),text
                data["mode"]="Synthetic PCM16 mono; CPU Whisper with Silero; no audio device"
                return
            if picker:
                assert not find("Start").CurrentIsEnabled and not find("Stop").CurrentIsEnabled
                invoke("Choose source")
                names=[f"PID {os.getpid()} · #{h:X} · Station replay" for h in twins]
                wait(lambda:all(find(n) for n in names))
                invoke("Next");wait(lambda:find("ZZ Bravo"))
                assert not find(names[1])
                find("Settings").SetFocus();key(W.VK_RETURN)
                wait(lambda:find("Window opacity"));time.sleep(.12);key(W.VK_ESCAPE);wait(lambda:find("ZZ Bravo"))
                # The picker tree appears before its on_next_frame opener-focus restoration.
                time.sleep(.15);key(W.VK_RETURN);wait(lambda:find("Window opacity"));time.sleep(.12);key(W.VK_RETURN);wait(lambda:find("ZZ Bravo"))
                data["settings_returned_to_picker_page"]=True
                invoke("Previous");wait(lambda:find(names[1]))
                data["paging"]=True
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
                wait(lambda:find("Copy latest paragraph 2"))
                data["review"]="Two synthetic paragraphs; idle Start and Stop; latest-paragraph icon"
                invoke("Copy latest paragraph 2")
                wait(lambda:find("Test buffer: Next stop: Central."))
                data["copied_latest_icon"]=True
                x,y=editor_point(22,12)
                gui.PostMessage(hwnd,W.WM_MOUSEMOVE,0,(x&65535)|((y&65535)<<16))
                invoke("Copy paragraph 1")
                wait(lambda:find("Test buffer: El tren llegó."))
                data["copied_hover_icon"]=True
                invoke("Settings");invoke("Open accessible transcript")
                def reader_hwnd():
                    hits=[]
                    gui.EnumWindows(lambda h,_:hits.append(h) if win32process.GetWindowThreadProcessId(h)[1]==pid and gui.GetWindowText(h)=="Stolas Captions - Accessible transcript" else None,None)
                    return hits[0] if hits else None
                reader=wait(reader_hwnd); edit=gui.GetDlgItem(reader,101)
                native=uia.ElementFromHandle(edit)
                np=native.GetCurrentPattern(mod.UIA_TextPatternId).QueryInterface(mod.IUIAutomationTextPattern)
                rng=np.DocumentRange.FindText("Central",False,False)
                assert rng
                rng.Select()
                wait(lambda:np.GetSelection().GetElement(0).GetText(-1)=="Central")
                data["native_visible_ranges"]=np.GetVisibleRanges().Length
                assert data["native_visible_ranges"]>0
                gui.PostMessage(edit,W.WM_KEYDOWN,W.VK_ESCAPE,1)
                wait(lambda:not gui.IsWindow(reader));data["native_reader_reversible"]=True
                slider=wait(lambda:find("Window opacity")).GetCurrentPattern(mod.UIA_RangeValuePatternId).QueryInterface(mod.IUIAutomationRangeValuePattern)
                slider.SetValue(85);wait(lambda:(Path(tmp)/"StolasCaptions"/"main-opacity.txt").is_file())
                assert (Path(tmp)/"StolasCaptions"/"main-opacity.txt").read_text().strip()=="85"
                invoke("Reset to 100%");wait(lambda:slider.CurrentValue==100)
                data["opacity"]="85 -> 100"
                invoke("Subtitle style");invoke("Larger");wait(lambda:(Path(tmp)/"StolasCaptions"/"caption-style.txt").is_file())
                invoke("Restore defaults");invoke("Back")
                prior_foreground=gui.GetForegroundWindow()
                invoke("Show captions")
                def strip():
                    hits=[]
                    gui.EnumWindows(lambda h,_:hits.append(h) if h!=hwnd and win32process.GetWindowThreadProcessId(h)[1]==pid and ("Confirmed:" in gui.GetWindowText(h) or gui.GetClassName(h)=="StolasCaptions.FloatingCaptions") and gui.IsWindowVisible(h) else None,None)
                    return hits[0] if hits else None
                overlay=wait(strip)
                data["overlay_class"]=gui.GetClassName(overlay)
                assert gui.GetForegroundWindow()==prior_foreground and gui.GetForegroundWindow()!=overlay
                assert gui.GetWindowLong(overlay,W.GWL_EXSTYLE)&0x08000000
                assert gui.SendMessage(overlay,W.WM_MOUSEACTIVATE,hwnd,0)==3
                invoke("Click-through")
                wait(lambda:gui.GetWindowLong(overlay,W.GWL_EXSTYLE)&W.WS_EX_TRANSPARENT)
                l,t,r,b=gui.GetWindowRect(overlay)
                under=gui.CreateWindowEx(0,"BUTTON","Synthetic hit target",W.WS_POPUP|W.BS_PUSHBUTTON,l,t,r-l,b-t,0,0,0,None)
                gui.SetWindowPos(under,overlay,l,t,r-l,b-t,W.SWP_NOACTIVATE|W.SWP_SHOWWINDOW)
                pt=((l+r)//2,(t+b)//2)
                hit=gui.WindowFromPoint(pt)
                data["click_through_hit_underlying"]=hit==under
                data["hit_while_shown"]=hex(hit)
                data["overlay_rect"]=[l,t,r,b]
                packed=(pt[0]&65535)|((pt[1]&65535)<<16)
                data["hit_test_response"]=gui.SendMessage(overlay,W.WM_NCHITTEST,0,packed)
                assert data["hit_test_response"]==-1
                invoke("Translation: off")
                translated=wait(lambda:gui.GetWindowText(overlay) if "Translation: " in gui.GetWindowText(overlay) else None,20)
                data["translated_below"]=translated
                invoke("Below")
                wait(lambda:gui.GetWindowText(overlay).find("Translation: ")<gui.GetWindowText(overlay).find("Confirmed:") if "Confirmed:" in gui.GetWindowText(overlay) else False)
                caption_pixels=image_of(overlay)
                data["translated_size"]=[caption_pixels.width,caption_pixels.height]
                assert abs(caption_pixels.width-(r-l))<8, "translation unexpectedly widened the popup"
                colors=caption_pixels.getcolors(caption_pixels.width*caption_pixels.height)
                data["overlay_light_pixels"]=sum(n for n,v in colors if min(v)>170)
                caption_pixels.save(out/"floating-captions.png")
                assert data["overlay_light_pixels"]>20, "caption text did not paint"
                invoke("Hide captions")
                wait(lambda:not gui.IsWindow(overlay) or not gui.IsWindowVisible(overlay))
                reference=gui.WindowFromPoint(pt)
                data["baseline_hit_without_overlay"]=hex(reference)
                if reference==under: assert hit==under
                else: assert hit==reference, "hit changed but did not reach underlying control"
                gui.DestroyWindow(under)
                data["native_strip_closed"]=True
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
            # Locate a painted text line, not a hardcoded Y that may hit a blank
            # separator after the latest font/zoom or viewport restoration.
            left,top=editor_point(22,0)
            frame=image_of(hwnd)
            yy=max(range(top+12,min(top+110,frame.height)),key=lambda y:sum(min(frame.getpixel((x,y)))>155 for x in range(left,left+160)))
            a,b=(left,yy),(left+115,yy)
            gui.PostMessage(hwnd,W.WM_MOUSEMOVE,0,loc(*a))
            gui.PostMessage(hwnd,W.WM_LBUTTONDOWN,W.MK_LBUTTON,loc(*a))
            time.sleep(.07)
            gui.PostMessage(hwnd,W.WM_MOUSEMOVE,W.MK_LBUTTON,loc(*b))
            time.sleep(.09)
            gui.PostMessage(hwnd,W.WM_LBUTTONUP,0,loc(*b))
            time.sleep(.3)
            data["pointer_drag_selection"]=selection()
            assert data["pointer_drag_selection"],"fixture drag did not select text"
            if not data["uia_select_applied"]:
                invoke("Select sample range")
                wait(lambda: selection()=="255. Palabras de prueba.")
            def top():
                visible=text.GetVisibleRanges()
                return visible.GetElement(0).GetText(50) if visible.Length else None
            before=top()
            time.sleep(.2)
            x,y=editor_point(24,16)
            area=(x,y,x+350,y+70)
            before_image=image_of(hwnd).crop(area)
            latest=wait(lambda:find("Copy latest"))
            rect=latest.CurrentBoundingRectangle
            assert rect.right-rect.left>=32 and rect.bottom-rect.top>=32
            invoke("Copy latest"); wait(lambda:find("Test buffer: 299. "+"Palabras de prueba. "*13))
            assert selection()=="255. Palabras de prueba."
            # The fixture sink's visible receipt can change overall layout. Set the
            # viewport baseline after that fixture-only feedback has appeared.
            time.sleep(.15);before_image=image_of(hwnd).crop(area)
            Path(tmp,"tail").touch()
            wait(lambda:find("Stopped"))
            assert text.DocumentRange.GetText(-1).endswith("Buffered final.")
            assert selection()=="255. Palabras de prueba."
            data.update(selected_after_tail=selection(), visible_before=before, visible_after=top())
            if before is not None: assert top()==before
            after_image=image_of(hwnd).crop(area)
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
            win32job.TerminateJobObject(job,0)
            if "proc" in locals():
                import win32event
                assert win32event.WaitForSingleObject(proc,5000)==0
            job.Close()
            (out/"transcript-evidence.json").write_text(json.dumps(data,indent=2),encoding="utf-8")

if __name__=="__main__":
    run_private(verify)
