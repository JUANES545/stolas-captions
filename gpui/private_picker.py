"""Compare only disposable source windows on a never-switched private desktop."""
import ctypes
import json
import os
from pathlib import Path
import sys
import tempfile
import time

sys.dont_write_bytecode=True
from private_transcript import image_of, assert_private_desktop, gui, run_private, spawn, W, win32job
import win32api, win32event

LONG="Station replay — " + "A very long synthetic window title · "*6

def verify(exe,out,desktop):
    assert_private_desktop(desktop)
    import comtypes.client
    mod=comtypes.client.GetModule("UIAutomationCore.dll")
    uia=comtypes.client.CreateObject(mod.CUIAutomation,interface=mod.IUIAutomation)
    count=int(os.environ.get("PICKER_COUNT","3"))
    before="PICKER_BASE" in os.environ
    def wait(fn):
        end=time.monotonic()+12
        while time.monotonic()<end:
            gui.PumpWaitingMessages()
            got=fn()
            if got:return got
            time.sleep(.045)
        raise AssertionError(f"timeout {fn}")
    scene="PICKER_SCENE" in os.environ
    marker=(255,0,180)
    names_scene=["Workshop slides","Meeting notes","Team calendar"]
    def title_for(i):
        return names_scene[i%3] if scene else LONG if i<2 else f"Test window {i+1:02}"
    brush=gui.CreateSolidBrush(win32api.RGB(*marker))
    cls=gui.WNDCLASS();cls.lpszClassName="PickerSynthetic";cls.hbrBackground=brush
    cls.hInstance=win32api.GetModuleHandle(None)
    def paint(h,msg,wp,lp):
        if msg not in (W.WM_PAINT,W.WM_PRINTCLIENT):return gui.DefWindowProc(h,msg,wp,lp)
        if not scene:
            dc,ps=gui.BeginPaint(h) if msg==W.WM_PAINT else (wp,None)
            try:gui.FillRect(dc,gui.GetClientRect(h),brush)
            finally:
                if ps is not None:gui.EndPaint(h,ps)
            return 0
        from PIL import Image,ImageDraw,ImageFont,ImageWin
        i=names_scene.index(gui.GetWindowText(h));im=Image.new("RGB",(640,360),["#0c3040","#fff7dc","#e6efee"][i]);d=ImageDraw.Draw(im)
        font=lambda n:ImageFont.truetype("segoeui.ttf",n)
        if i==0:
            d.text((32,28),"FIELD NOTES  /  04",font=font(22),fill="#8ce2d2")
            d.text((30,72),"Coastal survey",font=font(57),fill="white")
            d.polygon([(0,298),(200,228),(323,253),(511,164),(640,195),(640,360),(0,360)],fill="#287783")
            d.polygon([(0,321),(216,272),(380,301),(560,248),(640,261),(640,360),(0,360)],fill="#51b8b0")
        elif i==1:
            d.rectangle((0,0,15,360),fill="#d49728");d.text((36,25),"Meeting notes",font=font(49),fill="#302a20")
            for j,text in enumerate(("Confirm the route","Pack field kits","Compare tide tables")):
                y=121+66*j;d.rectangle((40,y+6,64,y+30),outline="#69532b",width=3);d.text((86,y-4),text,font=font(30),fill="#463a25")
        else:
            d.rectangle((0,0,640,77),fill="#41457e");d.text((24,9),"Field schedule",font=font(43),fill="white")
            for col in range(5):
                for row in range(3):
                    x,y=18+col*124,95+row*83;d.rectangle((x,y,x+114,y+70),fill="white");d.text((x+8,y+3),str(1+col+5*row),font=font(21),fill="#333344")
                    if (col+row)%3==0:d.rectangle((x+6,y+39,x+100,y+53),fill="#8589cf")
        dc,ps=gui.BeginPaint(h) if msg==W.WM_PAINT else (wp,None)
        try:ImageWin.Dib(im).draw(dc,gui.GetClientRect(h))
        finally:
            if ps is not None:gui.EndPaint(h,ps)
        return 0
    cls.lpfnWndProc=paint
    gui.RegisterClass(cls)
    src=[]
    job=win32job.CreateJobObject(None,desktop+"Apps")
    receipts={}
    with tempfile.TemporaryDirectory() as tmp:
        try:
            for i in range(count):
                title=title_for(i)
                h=gui.CreateWindowEx(0,cls.lpszClassName,title,W.WS_POPUP,20+i*4,20,320,180,0,0,cls.hInstance,None)
                gui.ShowWindow(h,W.SW_SHOWNOACTIVATE);gui.UpdateWindow(h);src.append(h)
            if src and not scene:
                # The test signal must actually be painted in its source.
                wait(lambda:image_of(src[0]).getpixel((150,90))==marker)
            env=dict(os.environ,LOCALAPPDATA=tmp,APPDATA=tmp,STOLAS_FIXTURE_DWM=str(out/"dwm.txt"),STOLAS_FIXTURE_PANIC=str(out/"panic.txt"))
            profile=Path(tmp)/"StolasCaptions";profile.mkdir()
            if "PICKER_OPACITY" in os.environ:(profile/"main-opacity.txt").write_text("70")
            dpi=2 if "PICKER_192" in os.environ else 1
            proc,pid=spawn([exe,f"--window-pid={os.getpid()}","--no-shortcut","--cpu"]+(["--fixture-picker-dpi"] if dpi==2 else []),desktop,job,env)
            def main():
                found=[];gui.EnumWindows(lambda h,_:found.append(h) if gui.GetWindowText(h)=="Stolas Captions" and gui.IsWindowVisible(h) else None,None)
                return found[0] if found else None
            hwnd=wait(main)
            if dpi==2:time.sleep(.35)
            if "PICKER_OPACITY" in os.environ:
                alpha=ctypes.c_ubyte();flags=ctypes.c_uint();color=ctypes.c_uint()
                assert ctypes.windll.user32.GetLayeredWindowAttributes(hwnd,ctypes.byref(color),ctypes.byref(alpha),ctypes.byref(flags))
                assert 177<=alpha.value<=179
                receipts["window_alpha"]=alpha.value
            def find(name):
                return uia.ElementFromHandle(hwnd).FindFirst(4,uia.CreatePropertyCondition(mod.UIA_NamePropertyId,name))
            def pattern(el):return el.GetCurrentPattern(mod.UIA_InvokePatternId).QueryInterface(mod.IUIAutomationInvokePattern)
            def invoke(name):pattern(wait(lambda:find(name))).Invoke()
            def key(vk):
                gui.PostMessage(hwnd,W.WM_KEYDOWN,vk,1);gui.PostMessage(hwnd,W.WM_KEYUP,vk,0xc0000001)
            for width,height,tag in [(1020,696,"wide"),(475,565,"compact"),(461,440,"minimum")]:
                gui.SetWindowPos(hwnd,0,0,0,width*dpi,height*dpi,W.SWP_NOMOVE|W.SWP_NOZORDER|W.SWP_NOACTIVATE)
                settings=pattern(wait(lambda:find("Settings"))); opener=wait(lambda:find("Choose source"))
                opener.SetFocus();time.sleep(.12);key(W.VK_RETURN)
                wait(lambda:find("Entire PC audio"));time.sleep(.25)
                frame=image_of(hwnd);frame.save(out/(tag+".png"))
                names=[f"PID {os.getpid()} · #{h:X} · {LONG}" if i<2 and count>=2 and not scene else title_for(i) for i,h in enumerate(src)]
                tiles=[(i,find(n)) for i,n in enumerate(names) if find(n)]
                boxes=[];origin=gui.ClientToScreen(hwnd,(0,0))
                for i,el in tiles:
                    b=el.CurrentBoundingRectangle
                    boxes.append([b.left-origin[0],b.top-origin[1],b.right-origin[0],b.bottom-origin[1]])
                pixels=[(x,y) for y in range(frame.height) for x in range(frame.width) if frame.getpixel((x,y))==marker]
                receipts[tag]={"client":frame.size,"cards":boxes,"marker_pixels":len(pixels)}
                if not before:
                    assert find("All apps, including notifications.")
                    if not count:assert find("No windows available.")
                    assert not find("Settings") and not find("Back") and not find("Start")
                    try:settings.Invoke()
                    except comtypes.COMError as err:
                        if err.hresult not in (-2147220991,-2147220992,-2147418113):raise
                    assert find("Entire PC audio") and not find("Window opacity")
                    assert len(boxes)>0 or count==0
                    assert all(0<=x<X<=frame.width and 0<=y<Y<=frame.height for x,y,X,Y in boxes),boxes
                    assert all(any(x0<=x<x1 and y0<=y<y1-16 for x0,y0,x1,y1 in boxes) for x,y in pixels)
                    if count and not scene:assert pixels,"No composed synthetic thumbnail pixels"
                    if tag=="wide" and count and not scene:
                        def active_thumbs():
                            adds=out/"dwm.txt";drops=out/"dwm.released"
                            return (sum(" true " in v for v in adds.read_text().splitlines()) if adds.exists() else 0)-(sum(v=="0" for v in drops.read_text().splitlines()) if drops.exists() else 0)
                        def check_pixels():
                            im=image_of(hwnd)
                            pts=[(x,y) for y in range(im.height) for x in range(im.width) if im.getpixel((x,y))==marker]
                            assert pts and all(any(x0<=x<x1 and y0<=y<y1-16 for x0,y0,x1,y1 in boxes) for x,y in pts)
                        x0,y0,x1,y1=boxes[0];sx,sy=gui.ClientToScreen(hwnd,((x0+x1)//2,(y0+y1)//2))
                        gui.PostMessage(hwnd,W.WM_MOUSEWHEEL,(-120&65535)<<16,((sy&65535)<<16)|(sx&65535))
                        l,t,r,b=gui.GetWindowRect(hwnd);gui.SetWindowPos(hwnd,0,l+13,t+15,0,0,W.SWP_NOSIZE|W.SWP_NOZORDER|W.SWP_NOACTIVATE)
                        time.sleep(.2);check_pixels()
                        gui.ShowWindow(hwnd,W.SW_MINIMIZE);wait(lambda:gui.IsIconic(hwnd) and active_thumbs()==0)
                        gui.ShowWindow(hwnd,W.SW_SHOWNOACTIVATE);wait(lambda:not gui.IsIconic(hwnd) and active_thumbs()>0)
                        check_pixels()
                        receipts["dwm"]="pixels contained after wheel/move and restore; zero live registrations while minimized"
                    key(W.VK_ESCAPE);wait(lambda:find("Settings") and not find("Entire PC audio"))
                    time.sleep(.12);key(W.VK_RETURN);wait(lambda:find("Entire PC audio"))
                    if find("Next") and find("Next").CurrentIsEnabled:
                        invoke("Next");time.sleep(.15);invoke("Previous");time.sleep(.15)
                    invoke("Close")
                else:invoke("Back")
                wait(lambda:find("Settings") and not find("Entire PC audio"))
                if not before and count and not scene:
                    wait(lambda:active_thumbs()==0)
                    assert marker not in image_of(hwnd).getdata(),"Thumbnail survived dismissal"
                assert not (profile/"shortcut-source.txt").exists()
            if count and not before and not scene:
                invoke("Choose source");wait(lambda:find(names[0]));old=pattern(find(names[0]))
                gui.DestroyWindow(src[0]);old.Invoke()
                wait(lambda:find("Entire PC audio") and not find(names[0]))
                assert not (profile/"shortcut-source.txt").exists()
                invoke("Entire PC audio");wait(lambda:(profile/"shortcut-source.txt").exists())
                assert (profile/"shortcut-source.txt").read_text().strip()=="pc" and find("Start").CurrentIsEnabled
            (out/"result.json").write_text(json.dumps(receipts,indent=2))
        finally:
            (out/"observations.json").write_text(json.dumps(receipts,indent=2))
            win32job.TerminateJobObject(job,0)
            if "proc" in locals():win32event.WaitForSingleObject(proc,5000)
            job.Close()

if __name__=="__main__":run_private(verify)
