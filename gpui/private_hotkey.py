"""Real registration on a separate, noninteractive window station. Never inject keyboard input."""
import ctypes as c
from ctypes import wintypes as W
import json
from pathlib import Path
import subprocess
import sys
import uuid

u=c.WinDLL("user32",use_last_error=True)
def fn(name,result,*args):
    p=getattr(u,name);p.argtypes=args;p.restype=result;return p
station_new=fn("CreateWindowStationW",W.HANDLE,W.LPCWSTR,W.DWORD,W.DWORD,W.LPVOID)
station_open=fn("OpenWindowStationW",W.HANDLE,W.LPCWSTR,W.BOOL,W.DWORD)
set_station=fn("SetProcessWindowStation",W.BOOL,W.HANDLE)
desktop_new=fn("CreateDesktopW",W.HANDLE,W.LPCWSTR,W.LPCWSTR,W.LPVOID,W.DWORD,W.DWORD,W.LPVOID)
set_desk=fn("SetThreadDesktop",W.BOOL,W.HANDLE)
get_station=fn("GetProcessWindowStation",W.HANDLE)
info=fn("GetUserObjectInformationW",W.BOOL,W.HANDLE,c.c_int,W.LPVOID,W.DWORD,c.POINTER(W.DWORD))
register=fn("RegisterHotKey",W.BOOL,W.HWND,c.c_int,W.UINT,W.UINT)
unregister=fn("UnregisterHotKey",W.BOOL,W.HWND,c.c_int)
def check(ok):
    if not ok: raise c.WinError(c.get_last_error())
def setup(name,create):
    access=0x0001|0x0002|0x0008|0x0020|0x0200
    h=station_new(name,0,access,None) if create else station_open(name,False,access)
    check(h);check(set_station(h));namebuf=c.create_unicode_buffer(256);flags=(W.DWORD*3)();n=W.DWORD()
    check(info(get_station(),2,namebuf,c.sizeof(namebuf),c.byref(n)))
    check(info(get_station(),1,flags,c.sizeof(flags),c.byref(n)))
    assert namebuf.value==name and name.startswith("StolasHotkey") and flags[2]&1==0
    d=desktop_new("Synthetic",None,None,0,0xF01FF,None);check(d);check(set_desk(d))
def probe(name,vk,mods):
    setup(name,False)
    ok=register(None,1,mods|0x4000,vk);err=c.get_last_error()
    if ok:check(unregister(None,1))
    print(json.dumps({"registered":bool(ok),"error":0 if ok else err}))
def run():
    name="StolasHotkey"+uuid.uuid4().hex;setup(name,True)
    def other(vk,mods):
        return json.loads(subprocess.check_output([sys.executable,__file__,name,str(vk),str(mods)],creationflags=subprocess.CREATE_NO_WINDOW,timeout=10))
    data={}
    for label,vk,mods in [("F8",119,0),("Ctrl+Shift+-",189,6)]:
        check(register(None,1,mods|0x4000,vk))
        try:
            taken=other(vk,mods);assert taken=={"registered":False,"error":1409},taken
            k=c.WinDLL("kernel32");post=fn("PostThreadMessageW",W.BOOL,W.DWORD,W.UINT,W.WPARAM,W.LPARAM)
            peek=fn("PeekMessageW",W.BOOL,c.POINTER(W.MSG),W.HWND,W.UINT,W.UINT,W.UINT)
            msg=W.MSG();peek(c.byref(msg),None,0,0,0)
            check(post(k.GetCurrentThreadId(),0x312,1,(vk<<16)|mods))
            check(peek(c.byref(msg),None,0x312,0x312,1));assert msg.wParam==1 and msg.lParam==(vk<<16)|mods
        finally:check(unregister(None,1))
        assert other(vk,mods)["registered"]
        data[label]="real same-station conflict 1409, thread-queue directed WM_HOTKEY, unregister then second process succeeds"
    print(json.dumps(data,indent=2))
if __name__=="__main__":
    if len(sys.argv)==4:probe(sys.argv[1],int(sys.argv[2]),int(sys.argv[3]))
    else:run()
