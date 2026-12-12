"""Exercise the application menu and exit prompt on a never-switched private desktop."""
import ctypes
import os
from pathlib import Path
import sys
import tempfile
import time
import uuid

from PIL import Image
import win32api
import win32con as W
import win32event
import win32gui as G
import win32job
import win32process as P
import win32service
import win32ui
from private_composer import spawn


def drive(pid, desktop, image):
    user = ctypes.windll.user32
    name = ctypes.create_unicode_buffer(256)
    assert user.GetUserObjectInformationW(user.GetThreadDesktop(win32api.GetCurrentThreadId()),
        2, name, ctypes.sizeof(name), ctypes.byref(ctypes.c_ulong()))
    assert name.value == desktop and desktop.startswith("StolasRecovery")

    def wait(find):
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            found = find()
            if found:
                return found
            time.sleep(.025)
        raise RuntimeError(f"No fixture receipt: {find.__name__}")

    def windows():
        items = []
        G.EnumWindows(lambda h, _: items.append(h) if P.GetWindowThreadProcessId(h)[1] == pid else None, None)
        return items

    def window(cls):
        return next((h for h in windows() if G.IsWindowVisible(h) and G.GetClassName(h) == cls), None)

    def text(h):
        buf = ctypes.create_unicode_buffer(256)
        user.SendMessageW(h, W.WM_GETTEXT, len(buf), ctypes.byref(buf))
        return buf.value

    root = wait(lambda: next((h for h in windows() if G.GetWindowText(h) == "Stolas Captions"), None))

    def children():
        cs = []
        G.EnumChildWindows(root, lambda h, _: cs.append(h), None)
        return cs

    def button(count):
        return next((h for h in children() if G.IsWindowVisible(h) and G.IsWindowEnabled(h)
                     and G.GetClassName(h) == "Button" and text(h) == f"Review dictation ({count})"), None)

    wait(lambda: any(G.IsWindowVisible(h) and text(h) == "Dictation" for h in children()))
    assert not button(1) and not button(2)
    G.PostMessage(root, W.WM_CLOSE, 0, 0)
    dialog = wait(lambda: window("#32770"))
    assert G.GetWindowText(dialog) == "Pending dictation"
    labels = []
    G.EnumChildWindows(dialog, lambda h, _: labels.append(text(h)), None)
    assert any("Discard 2 pending dictation fragments" in label for label in labels)
    G.SendMessage(dialog, W.WM_COMMAND, W.IDNO, 0)
    review = wait(lambda: button(2) if G.IsWindowEnabled(root) else None)
    import comtypes.client
    uia_module = comtypes.client.GetModule("UIAutomationCore.dll")
    uia = comtypes.client.CreateObject(uia_module.CUIAutomation, interface=uia_module.IUIAutomation)
    control = uia.ElementFromHandle(review)
    assert control.CurrentName == "Review dictation (2)" and control.CurrentIsEnabled
    if image:
        _, _, w, h = G.GetClientRect(root)
        ref = G.GetDC(root)
        dc = win32ui.CreateDCFromHandle(ref)
        mem = dc.CreateCompatibleDC()
        bmp = win32ui.CreateBitmap()
        bmp.CreateCompatibleBitmap(dc, w, h)
        mem.SelectObject(bmp)
        assert user.PrintWindow(root, mem.GetSafeHdc(), 1)
        Image.frombuffer("RGB", (w, h), bmp.GetBitmapBits(True), "raw", "BGRX", 0, 1).save(image)
        mem.DeleteDC()
        G.DeleteObject(bmp.GetHandle())
        G.ReleaseDC(root, ref)

    def choose(append):
        G.PostMessage(review, W.BM_CLICK, 0, 0)
        menu = wait(lambda: window("#32768"))
        if append:
            handle = G.SendMessage(menu, 0x01e1, 0, 0)  # MN_GETHMENU on the private popup.
            assert handle and user.GetMenuItemID(handle, 2) == 1
            for _ in range(5):
                if user.GetMenuState(handle, 1, W.MF_BYCOMMAND) & W.MF_HILITE:
                    break
                G.PostMessage(menu, W.WM_KEYDOWN, W.VK_DOWN, 0)
                G.PostMessage(menu, W.WM_KEYUP, W.VK_DOWN, 0)
                time.sleep(.05)
            assert user.GetMenuState(handle, 1, W.MF_BYCOMMAND) & W.MF_HILITE, "Append item not focused"
        vk = W.VK_RETURN if append else W.VK_ESCAPE
        G.PostMessage(menu, W.WM_KEYDOWN, vk, 0)
        G.PostMessage(menu, W.WM_KEYUP, vk, 0)
        wait(lambda: not window("#32768"))

    choose(False)
    assert button(2)
    choose(True)
    wait(lambda: button(1))
    assert any(text(h) == "Synthetic fragment A" for h in children() if G.GetClassName(h) == "Edit")
    G.PostMessage(root, W.WM_CLOSE, 0, 0)
    dialog = wait(lambda: window("#32770"))
    assert G.GetWindowText(dialog) == "Pending dictation"
    G.SendMessage(dialog, W.WM_COMMAND, W.IDYES, 0)


def main(runner, image):
    desktop = "StolasRecovery" + uuid.uuid4().hex
    desk = win32service.CreateDesktop(desktop, 0, 0x000F01FF, None)
    job = win32job.CreateJobObject(None, desktop + "Job")
    with tempfile.TemporaryDirectory(prefix="stolas-recovery-") as tmp:
        try:
            profile = Path(tmp) / "StolasCaptions"
            profile.mkdir()
            (profile / "hold-shortcut.txt").write_text("")
            env = dict(os.environ, LOCALAPPDATA=tmp, STOLAS_RECOVERY_PROFILE=tmp,
                       STOLAS_RECOVERY_DESKTOP=desktop)
            test, pid = spawn([runner, "--ignored", "--exact", "dictation_recovery::tests::private_recovery_settings"],
                              desktop, job, env)
            helper, _ = spawn([sys.executable, __file__, "--drive", str(pid), desktop, image],
                              desktop, job, env)
            assert win32event.WaitForSingleObject(helper, 45000) == 0, "Private driver timed out"
            if P.GetExitCodeProcess(helper):
                raise RuntimeError((Path(tmp) / "driver-error.txt").read_text(encoding="utf-8"))
            assert win32event.WaitForSingleObject(test, 5000) == 0 and P.GetExitCodeProcess(test) == 0
            for setting in profile.rglob("*"):
                if setting.is_file():
                    data = setting.read_bytes()
                    assert all("Synthetic fragment".encode(codec) not in data for codec in ("utf-8", "utf-16le")), "Fragment persisted in profile"
            print("Private Settings: disarm promoted buffered A before counting; exit showed 2. No and Esc kept both; Add appended only A; exit discarded B.")
        finally:
            win32job.TerminateJobObject(job, 0)
            job.Close()
            desk.CloseDesktop()


if __name__ == "__main__":
    if sys.argv[1] == "--drive":
        try:
            drive(int(sys.argv[2]), sys.argv[3], sys.argv[4])
        except Exception:
            import traceback
            (Path(os.environ["STOLAS_RECOVERY_PROFILE"]) / "driver-error.txt").write_text(traceback.format_exc(), encoding="utf-8")
            raise
    else:
        main(sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else "")
