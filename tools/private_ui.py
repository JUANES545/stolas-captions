"""Photograph only the fixture process on a new, non-input desktop."""
import ctypes
from ctypes import wintypes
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


def assert_private_desktop(desktop):
    user = ctypes.windll.user32
    tid = win32api.GetCurrentThreadId()
    def name(handle):
        buf = ctypes.create_unicode_buffer(256)
        assert user.GetUserObjectInformationW(handle, 2, buf, ctypes.sizeof(buf), ctypes.byref(ctypes.c_ulong()))
        return buf.value
    assert name(user.GetThreadDesktop(tid)) == desktop and desktop.startswith("StolasAudit")


def photograph(exe, out, desktop):
    assert_private_desktop(desktop)
    user = ctypes.windll.user32
    user.SetProcessDPIAware()
    job = win32job.CreateJobObject(None, desktop+"App")
    limits=win32job.QueryInformationJobObject(job,win32job.JobObjectExtendedLimitInformation)
    limits['BasicLimitInformation']['LimitFlags']|=win32job.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    win32job.SetInformationJobObject(job,win32job.JobObjectExtendedLimitInformation,limits)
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
        import comtypes.client
        uia_module=comtypes.client.GetModule('UIAutomationCore.dll')
        uia=comtypes.client.CreateObject(uia_module.CUIAutomation,interface=uia_module.IUIAutomation)
        nav=os.environ.get('STOLAS_FIXTURE_NAVIGATION')=='1'
        if nav:
            reference=G.CreateWindowEx(0,'STATIC','Private focus reference',W.WS_OVERLAPPEDWINDOW,40,40,260,160,0,0,0,None)
            try:
                plain=G.CreateWindowEx(0,'BUTTON','Native reference',W.WS_CHILD|W.WS_VISIBLE|W.WS_TABSTOP,8,8,140,32,reference,0,0,None)
                G.ShowWindow(reference,W.SW_SHOWNOACTIVATE)
                G.SetActiveWindow(reference);G.SetFocus(plain)
                assert G.GetFocus()==plain
                reference_focus=bool(uia.ElementFromHandle(plain).CurrentHasKeyboardFocus)
                (out/'focus.jsonl').write_text(json.dumps({'control':'stock Win32 reference','native_focus':True,'uia_keyboard_focus':reference_focus})+'\n')
            finally:
                G.DestroyWindow(reference)
        if runner:=os.environ.get('STOLAS_PICKER_TEST_EXE'):
            hidden=G.CreateWindowEx(0,'STATIC','New playback fixture',W.WS_OVERLAPPEDWINDOW,40,40,380,200,0,0,0,None)
            try:
                env=dict(os.environ,LOCALAPPDATA=tmp,STOLAS_FIXTURE_ROOT=tmp,
                         STOLAS_FIXTURE_DESKTOP=desktop,STOLAS_FIXTURE_WINDOW=str(hidden))
                probe,_=spawn([runner,'--ignored','--exact','backlog_ui_tests::picker_refresh_reveals_new_window_after_stop'],desktop,job,env)
                deadline=time.monotonic()+15
                while win32event.WaitForSingleObject(probe,10)!=0:
                    G.PumpWaitingMessages()
                    assert time.monotonic()<deadline, 'Refresh-after-stop probe timed out'
                assert win32process.GetExitCodeProcess(probe)==0
                (out/'refresh-after-stop.txt').write_text('Entire PC -> synthetic Ready/Stop/Done -> picker -> new visible window -> native Refresh -> native selection; no audio device opened.')
                (profile/'shortcut-source.txt').unlink()
            finally:
                G.DestroyWindow(hidden)
        if demo:
            fixture=G.CreateWindowEx(0,'STATIC','Station radio',W.WS_OVERLAPPEDWINDOW,40,40,480,260,0,0,0,None)
            G.ShowWindow(fixture,W.SW_SHOWNOACTIVATE)
        allow=[f'--window-pid={os.getpid() if demo else 0}']
        if nav:
            handle_file=Path(tmp)/'twin-hwnd'
            twin_proc,twin_pid=spawn([sys.executable,__file__,'--twin-window',handle_file,desktop],desktop,job,os.environ.copy())
            limit=time.monotonic()+10
            while not handle_file.exists():
                assert time.monotonic()<limit and win32process.GetExitCodeProcess(twin_proc)==259
                time.sleep(.02)
            twin_hwnd=int(handle_file.read_text())
            assert win32process.GetWindowThreadProcessId(twin_hwnd)[1]==twin_pid
            allow.append(f'--window-pid={twin_pid}')
        proc, pid = spawn([exe,*allow], desktop, job, dict(os.environ, LOCALAPPDATA=tmp))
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
            def focus():
                class ThreadInfo(ctypes.Structure):
                    _fields_=[('size',wintypes.DWORD),('flags',wintypes.DWORD),
                              *((name,wintypes.HWND) for name in ('active','focus','capture','menu','move','caret')),
                              ('rect',wintypes.RECT)]
                info=ThreadInfo()
                info.size=ctypes.sizeof(info)
                assert user.GetGUIThreadInfo(win32process.GetWindowThreadProcessId(root)[0],ctypes.byref(info))
                assert info.focus in children(), ('Focus left the visible fixture controls',
                    label(info.focus) if info.focus and G.IsChild(root,info.focus) else 'root or outside', info.active==root)
                return info.focus
            def focused(text):
                h=focus()
                assert label(h)==text and G.IsWindowEnabled(h),(label(h),text)
                elem=uia.ElementFromHandle(h)
                legacy=elem.GetCurrentPattern(uia_module.UIA_LegacyIAccessiblePatternId).QueryInterface(uia_module.IUIAutomationLegacyIAccessiblePattern)
                with (out/'focus.jsonl').open('a', encoding='utf8') as log:
                    log.write(json.dumps({'control':text,'native_focus':True,'uia_keyboard_focus':bool(elem.CurrentHasKeyboardFocus),
                                          'uia_legacy_focused':bool(legacy.CurrentState & 4)})+'\n')
                assert not reference_focus or elem.CurrentHasKeyboardFocus, f'App UIA focus differs from stock control: {text}'
                # Print only this fixture window and sample the focused button's frame.
                ref=G.GetDC(root);dc=win32ui.CreateDCFromHandle(ref);mem=dc.CreateCompatibleDC()
                _,_,width,height=G.GetClientRect(root)
                bmp=win32ui.CreateBitmap();bmp.CreateCompatibleBitmap(dc,width,height);mem.SelectObject(bmp)
                try:
                    assert user.PrintWindow(root,mem.GetSafeHdc(),1)
                    left,top,right,bottom=G.GetWindowRect(h)
                    x,y=G.ScreenToClient(root,(left+3,(top+bottom)//2))
                    assert G.GetPixel(mem.GetSafeHdc(),x,y)==win32api.RGB(255,226,194),f'Focus cue: {text}'
                finally:
                    mem.DeleteDC();G.DeleteObject(bmp.GetHandle());G.ReleaseDC(root,ref)
            def escape():
                h=focus()
                G.PostMessage(h,W.WM_KEYDOWN,W.VK_ESCAPE,1)
                G.PostMessage(h,W.WM_KEYUP,W.VK_ESCAPE,0xc0000001)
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
            baseline=os.environ.get('STOLAS_FIXTURE_BASELINE')=='1'
            shot('home');click('Choose source');shot('picker')
            if nav and baseline:
                # The old executable can't identify these two choices or return to its picker.
                other=G.CreateWindowEx(0,'STATIC','Twin playback',W.WS_OVERLAPPEDWINDOW,40,40,380,200,0,0,0,None)
                try:
                    G.ShowWindow(other,W.SW_SHOWNOACTIVATE)
                    G.ShowWindow(twin_hwnd,W.SW_SHOWNOACTIVATE)
                    click('Refresh')
                    assert sum(label(h)=='Twin playback' for h in children())==2
                    assert not any('child processes' in label(h) for h in children())
                    shot('duplicate-baseline')
                    click('Settings');click('Back')
                    assert 'Choose audio source' not in {label(h) for h in children()}
                    click('Choose source')
                finally:
                    G.DestroyWindow(other);G.ShowWindow(twin_hwnd,W.SW_HIDE)
                click('Refresh')
            if nav and not baseline:
                assert demo and not precedence
                assert any('all apps and notifications' in label(h) and 'child processes' in label(h) for h in children())
                click('Entire PC audio');click('Entire PC audio')
                extra=[]
                try:
                    for title in ('Alpha fixture','Beta fixture','Twin playback','Twin playback'):
                        win=G.CreateWindowEx(0,'STATIC',title,W.WS_OVERLAPPEDWINDOW,40,40,380,200,0,0,0,None)
                        extra.append(win);G.ShowWindow(win,W.SW_SHOWNOACTIVATE)
                    user.ShowWindowAsync(twin_hwnd,W.SW_SHOWNOACTIVATE)
                    limit=time.monotonic()+2
                    while not G.IsWindowVisible(twin_hwnd):
                        assert time.monotonic()<limit
                        time.sleep(.01)
                    click('Refresh');click('Next')
                    twins=[label(h) for h in children() if label(h).endswith('Twin playback')]
                    assert len(twins)==len(set(twins))==3
                    G.SetWindowPos(root,0,0,0,475,565,W.SWP_NOACTIVATE|W.SWP_NOZORDER)
                    shot('picker-duplicates-narrow')
                    G.SetWindowPos(root,0,0,0,1020,660,W.SWP_NOACTIVATE|W.SWP_NOZORDER)
                    focused(twins[0]);click('Settings')
                    translation=next(h for h in children() if label(h)=='Translation: off')
                    stale=uia.ElementFromHandle(translation).GetCurrentPattern(uia_module.UIA_InvokePatternId)
                    invoke=stale.QueryInterface(uia_module.IUIAutomationInvokePattern)
                    click('Dictation');click('Change')
                    field=focus()
                    assert G.GetClassName(field).lower()=='edit'
                    G.SendMessage(field,W.WM_KEYDOWN,W.VK_F13,1)
                    assert label(field)=='F13'
                    escape();focused('Change')
                    assert label(field)=='' and (profile/'hold-shortcut.txt').read_text()==''
                    assert not G.IsWindowEnabled(translation) and not G.IsWindowVisible(translation)
                    try:
                        invoke.Invoke()
                    except comtypes.COMError as err:
                        if err.hresult not in (-2147220991,-2147220992): raise
                    time.sleep(.12)
                    assert label(translation)=='Translation: off'
                    G.SetWindowPos(root,0,0,0,475,565,W.SWP_NOACTIVATE|W.SWP_NOZORDER)
                    focused('Change')
                    G.SetWindowPos(root,0,0,0,1020,660,W.SWP_NOACTIVATE|W.SWP_NOZORDER)
                    escape();focused('Dictation');click('Back');focused('Settings')
                    assert any('Page 2 of 2' in label(h) for h in children())
                    windows={extra[-1]:os.getpid(),extra[-2]:os.getpid(),twin_hwnd:twin_pid}
                    selected=set()
                    for index,twin in enumerate(twins):
                        click(twin)
                        kind,pid_s,_,window=(profile/'shortcut-source.txt').read_text().split()
                        assert kind=='window' and windows[int(window)]==int(pid_s)
                        assert f'#{int(window):X}' in twin
                        selected.add(int(window))
                        if index+1<len(twins):click(twin);click('Next')
                    assert selected==windows.keys()
                    (out/'source-identities.json').write_text(json.dumps(
                        [{'title':'Twin playback','pid':windows[h],'hwnd':h} for h in sorted(selected)]))
                    def close_twin(h):
                        if h!=twin_hwnd:
                            G.DestroyWindow(h);extra.remove(h)
                        else:
                            G.PostMessage(h,W.WM_CLOSE,0,0)
                            limit=time.monotonic()+2
                            while G.IsWindow(h):
                                assert time.monotonic()<limit
                                time.sleep(.01)
                    click(twins[-1]);click('Settings')
                    close_twin(int(window))
                    click('Back')
                    G.SendMessage(root,W.WM_TIMER,732,0)
                    assert 'Choose audio source' in {label(h) for h in children()}
                    assert not any('Current:' in label(h) for h in children())
                    escape()
                    assert 'Choose source' in {label(h) for h in children()}
                    assert not G.IsWindowEnabled(next(h for h in children() if label(h)=='Start'))
                    click('Choose source');click('Next');click('Settings')
                    for remaining in selected-{int(window)}: close_twin(remaining)
                    click('Back');focused('Settings')
                    assert 'Next' not in {label(h) for h in children()}
                    escape();focused('Choose source');click('Choose source')
                finally:
                    for win in extra:G.DestroyWindow(win)
                click('Refresh')
                (out/'navigation.txt').write_text('Picker scope, refresh/identity/loss, page, Back/Esc, stale UIA Invoke, native focus and painted cue passed. UIA focus properties: focus.jsonl.')
            click('Station radio' if demo else 'Entire PC audio')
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
            click('Captions' if baseline else 'Show captions');shot('captions-open');click('Hide strip' if baseline else 'Hide captions')
            if any(label(h)=='Dictation' for h in children()):
                click('Dictation');shot('dictation-narrow');click('Change');shot('edit-narrow')
                click('Cancel');click('Back')
            click('Back');shot('reading-narrow');click('Audio settings' if baseline else 'Capture controls');shot('home-narrow')
            (out/'dpi.txt').write_text(str(user.GetDpiForWindow(root)))
        finally:
            win32job.TerminateJobObject(job,0);win32event.WaitForSingleObject(proc,5000);job.Close()
            if demo:G.DestroyWindow(fixture)
            if legacy_icon:
                if precedence=='absent':assert not old.exists()
                else:assert old.read_bytes()==original


if __name__=='__main__':
    if sys.argv[1]=='--twin-window':
        _,_,file,desktop=sys.argv
        assert_private_desktop(desktop)
        handle=G.CreateWindowEx(0,'STATIC','Twin playback',W.WS_OVERLAPPEDWINDOW,40,40,380,200,0,0,0,None)
        staged=Path(file).with_suffix('.tmp')
        staged.write_text(str(handle));staged.replace(file)
        G.PumpMessages()
        sys.exit(0)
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
