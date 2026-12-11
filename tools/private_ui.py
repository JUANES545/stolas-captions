"""Photograph only the fixture process on a new, non-input desktop."""
import ctypes
import json
import os
from pathlib import Path
import sys
import tempfile
import time
import uuid

import win32api
import win32con as W
import win32event
import win32gui as G
import win32job
import win32process
import win32service
import win32ui
from PIL import Image
from private_composer import spawn


def photograph(exe, out, desktop):
    user = ctypes.windll.user32
    tid = win32api.GetCurrentThreadId()
    def name(handle):
        buf = ctypes.create_unicode_buffer(256)
        assert user.GetUserObjectInformationW(handle, 2, buf, ctypes.sizeof(buf), ctypes.byref(ctypes.c_ulong()))
        return buf.value
    assert name(user.GetThreadDesktop(tid)) == desktop and desktop.startswith("StolasAudit")
    user.SetProcessDPIAware()
    job = win32job.CreateJobObject(None, desktop+"App")
    with tempfile.TemporaryDirectory() as tmp:
        legacy_icon=os.environ.get('STOLAS_FIXTURE_LEGACY_ICON')
        precedence=os.environ.get('STOLAS_FIXTURE_PROFILE_CASE')
        profile = Path(tmp) / ('WindowTranscriber' if legacy_icon and not precedence else 'StolasCaptions')
        profile.mkdir()
        if os.environ.get('STOLAS_FIXTURE_SETTINGS')=='1':
            (profile/'main-opacity.txt').write_text('invalid synthetic setting')
        if precedence:
            assert precedence in ('disabled','custom','absent','legacy-only','current-off') and legacy_icon=='CORRUPT'
            legacy=Path(tmp)/'WindowTranscriber'
            legacy.mkdir()
            if precedence!='legacy-only':
                (legacy/'hold-shortcut.txt').write_text('Ctrl+Space' if precedence in ('custom','current-off') else '')
                (legacy/'dictation-mode.txt').write_text('Toggle')
                (legacy/'main-opacity.txt').write_text('85')
            if precedence=='current-off': (profile/'hold-shortcut.txt').write_text('')
        else:
            (profile / 'hold-shortcut.txt').write_text('')
        if legacy_icon:
            assert legacy_icon in ('PNG','ICO','CORRUPT')
            old=(legacy if precedence=='legacy-only' else profile)/'personal-icon.bin'
            if precedence!='absent':
                if legacy_icon=='CORRUPT': old.write_bytes(b'not a decodable icon')
                else: Image.new('RGBA',(64,64),'magenta').save(old,format=legacy_icon)
                original=old.read_bytes()
        demo=os.environ.get('STOLAS_DEMO_SOURCE')=='1'
        if demo:
            fixture=G.CreateWindowEx(0,'STATIC','Station radio',W.WS_OVERLAPPEDWINDOW,40,40,480,260,0,0,0,None)
            G.ShowWindow(fixture,W.SW_SHOWNOACTIVATE)
        proc, pid = spawn([exe, f'--window-pid={os.getpid() if demo else 0}'], desktop, job, dict(os.environ, LOCALAPPDATA=tmp))
        try:
            roots = []
            limit = time.monotonic() + 15
            while not roots:
                G.EnumWindows(lambda h,_: roots.append(h) if win32process.GetWindowThreadProcessId(h)[1] == pid and G.GetWindowText(h) == 'Stolas Captions' and G.IsWindowVisible(h) else None, None)
                assert time.monotonic() < limit, 'No fixture window'
                time.sleep(.05)
            root = roots[0]
            if legacy_icon:
                # Compare both window icon slots with resource 1, never desktop pixels.
                module=win32api.LoadLibraryEx(exe,0,2)
                try:
                    for slot,side in [(0,16),(1,48)]:
                        side=(side*user.GetDpiForWindow(root)+48)//96
                        expected=G.LoadImage(module,1,W.IMAGE_ICON,side,side,W.LR_SHARED)
                        actual=G.SendMessage(root,0x7F,slot,0)
                        assert expected and actual
                        ref=G.GetDC(root); dc=win32ui.CreateDCFromHandle(ref)
                        def pixels(icon):
                            mem=dc.CreateCompatibleDC(); bmp=win32ui.CreateBitmap()
                            bmp.CreateCompatibleBitmap(dc,side,side); mem.SelectObject(bmp)
                            mem.FillSolidRect((0,0,side,side),0x302010)
                            G.DrawIconEx(mem.GetSafeHdc(),0,0,icon,side,side,0,0,W.DI_NORMAL)
                            data=bmp.GetBitmapBits(True)
                            mem.DeleteDC();G.DeleteObject(bmp.GetHandle())
                            return data
                        assert pixels(actual)==pixels(expected), 'Unexpected window identity'
                        G.ReleaseDC(root,ref)
                finally:
                    win32api.FreeLibrary(module)
            import comtypes.client
            uia_module=comtypes.client.GetModule('UIAutomationCore.dll')
            uia=comtypes.client.CreateObject(uia_module.CUIAutomation,interface=uia_module.IUIAutomation)
            def children():
                cs = []
                G.EnumChildWindows(root, lambda h,_:cs.append(h) if G.IsWindowVisible(h) else None,None)
                return cs
            def label(h):
                b=ctypes.create_unicode_buffer(1024)
                user.SendMessageW(h,W.WM_GETTEXT,len(b),ctypes.byref(b))
                return b.value
            def click(text):
                h=next(h for h in children() if G.GetClassName(h)=='Button' and label(h)==text)
                G.SendMessage(h,W.BM_CLICK,0,0)
                time.sleep(.1)
            def shot(key):
                time.sleep(.15)
                l,t,r,b=G.GetClientRect(root)
                ref=G.GetDC(root)
                dc=win32ui.CreateDCFromHandle(ref)
                mem=dc.CreateCompatibleDC()
                bmp=win32ui.CreateBitmap(); bmp.CreateCompatibleBitmap(dc,r,b); mem.SelectObject(bmp)
                assert user.PrintWindow(root,mem.GetSafeHdc(),1)
                im=Image.frombuffer('RGB',(r,b),bmp.GetBitmapBits(True),'raw','BGRX',0,1)
                im.save(out/(key+'.png'))
                mem.DeleteDC();G.DeleteObject(bmp.GetHandle());G.ReleaseDC(root,ref)
                cs=[(G.GetClassName(h),label(h)) for h in children()]
                tab=0
                visited=set()
                while True:
                    tab=user.GetNextDlgTabItem(root,tab,False)
                    if not tab or tab in visited:break
                    assert tab in children() and G.IsWindowEnabled(tab),f'{key}: unavailable Tab stop'
                    visited.add(tab)
                assert visited
                for h in children():
                    if G.GetClassName(h)=='Button':
                        name=uia.ElementFromHandle(h).CurrentName
                        expected={'A−':'Smaller transcript text','A+':'Larger transcript text','Copy all':'Copy all confirmed text'}.get(label(h),label(h))
                        assert name==expected and name,f'{key}: {label(h)!r} exposed as {name!r}'
                (out/(key+'.json')).write_text(json.dumps(cs,ensure_ascii=False),encoding='utf8')
                states={label(h):bool(G.IsWindowEnabled(h)) for h in children() if G.GetClassName(h)=='Button'}
                (out/(key+'-actions.json')).write_text(json.dumps(states,ensure_ascii=False),encoding='utf8')
                print(key,len(cs),sum(len(s.split()) for _,s in cs),flush=True)
            G.SetWindowPos(root,0,0,0,1020,660,W.SWP_NOACTIVATE|W.SWP_NOZORDER)
            shot('home');click('Choose source');shot('picker');click('Station radio' if demo else 'Entire PC audio')
            if precedence:
                chosen=legacy if precedence in ('absent','legacy-only') else profile
                assert (chosen/'shortcut-source.txt').is_file()
                assert not ((profile if chosen==legacy else legacy)/'shortcut-source.txt').exists()
            shot('selected')
            click('Reading view')
            text=next(h for h in children() if G.GetClassName(h).lower()=='edit' and G.GetWindowLong(h,W.GWL_STYLE)&W.ES_MULTILINE)
            G.SendMessage(text,W.WM_SETTEXT,0,'The evening train arrives at six.\r\nPlatform four is open.')
            G.SendMessage(root,W.WM_SIZE,0,0)
            shot('reading')
            G.SendMessage(text,0xB1,0,17)  # EM_SETSEL on the fixture process only.
            shot('selection')
            click('Settings');shot('settings')
            if os.environ.get('STOLAS_FIXTURE_SETTINGS')=='1':
                from settings_checks import verify
                verify(root,pid,children,label,click,shot,uia)
            if any(label(h)=='Dictation' for h in children()):
                click('Dictation');shot('dictation')
                if precedence:
                    texts={label(h) for h in children()}
                    if precedence in ('absent','current-off'):
                        assert {'Mode: Toggle' if precedence=='absent' else 'Mode: Hold','Shortcut off'} <= texts,texts
                    else:
                        assert {'F8','Mode: Hold'} <= texts and 'Shortcut off' not in texts,texts
                        assert 'Hold in a text field' in texts or any(t.startswith('Shortcut unavailable:') for t in texts)
                click('Back')
            click('Subtitle style');shot('style');click('Back')
            if os.environ.get('STOLAS_FIXTURE_BASELINE')!='1':
                assert not ({'App icon','Choose image','Use default'} & {label(h) for h in children()})
            G.SetWindowPos(root,0,0,0,475,565,W.SWP_NOACTIVATE|W.SWP_NOZORDER);shot('settings-narrow')
            click('Translation: off');shot('translated-narrow')
            click('Captions');shot('captions-open');click('Hide strip')
            if any(label(h)=='Dictation' for h in children()):
                click('Dictation');shot('dictation-narrow');click('Change');shot('edit-narrow')
                click('Cancel');click('Back')
            click('Back');shot('reading-narrow');click('Audio settings');shot('home-narrow')
            (out/'dpi.txt').write_text(str(user.GetDpiForWindow(root)))
        finally:
            win32job.TerminateJobObject(job,0);win32event.WaitForSingleObject(proc,5000);job.Close()
            if demo:G.DestroyWindow(fixture)
            if legacy_icon:
                if precedence=='absent':assert not old.exists()
                else:assert old.read_bytes()==original


if __name__=='__main__':
    exe,out=sys.argv[1:3]
    if len(sys.argv)>3:
        try:
            photograph(exe,Path(out),sys.argv[3])
        except Exception:
            import traceback
            (Path(out)/'fixture-error.txt').write_text(traceback.format_exc(),encoding='utf8')
            raise
    else:
        Path(out).mkdir(parents=True,exist_ok=True)
        name='StolasAudit'+uuid.uuid4().hex
        desk=win32service.CreateDesktop(name,0,0x000F01FF,None)
        job=win32job.CreateJobObject(None,name+"Worker")
        try:
            proc,_=spawn([sys.executable,__file__,exe,out,name],name,job,os.environ.copy())
            assert win32event.WaitForSingleObject(proc,45000)==0
            sys.exit(win32process.GetExitCodeProcess(proc))
        finally:
            win32job.TerminateJobObject(job,0);job.Close();desk.CloseDesktop()
