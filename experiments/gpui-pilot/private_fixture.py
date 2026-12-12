"""Verify only the pilot's window, on a fresh non-input desktop, using synthetic text."""
import ctypes
import json
import os
from pathlib import Path
import sys
import tempfile
import time
import traceback
import uuid
sys.dont_write_bytecode = True

import win32api
import win32con as W
import win32event
import win32gui as gui
import win32job
import win32process
import win32service
import win32ui
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
from private_composer import spawn
from private_ui import assert_private_desktop


def verify(exe, out, desktop):
    assert_private_desktop(desktop)
    import comtypes.client
    mod = comtypes.client.GetModule("UIAutomationCore.dll")
    uia = comtypes.client.CreateObject(mod.CUIAutomation, interface=mod.IUIAutomation)
    job = win32job.CreateJobObject(None, desktop + "App")
    evidence = {}
    try:
        with tempfile.TemporaryDirectory() as tmp:
            receipt = Path(tmp) / "paint.txt"
            env = dict(os.environ, LOCALAPPDATA=tmp, APPDATA=tmp, STOLAS_PILOT_PAINT_RECEIPT=str(receipt))
            proc, pid = spawn([exe, "--fixture"], desktop, job, env)
            deadline = time.monotonic() + 25
            while time.monotonic() < deadline:
                roots = []
                gui.EnumWindows(lambda h, _: roots.append(h) if win32process.GetWindowThreadProcessId(h)[1] == pid
                                and gui.IsWindowVisible(h) and gui.GetWindowText(h) == "Stolas Captions - GPUI pilot" else None, None)
                if roots and receipt.is_file():
                    break
                assert win32process.GetExitCodeProcess(proc) == 259, "pilot exited"
                time.sleep(.1)
            assert roots, "no visible named pilot window"
            root = roots[0]
            evidence.update(pid=pid, title=gui.GetWindowText(root), paint=receipt.read_text().strip() if receipt.is_file() else None)
            _, _, width, height = gui.GetClientRect(root)
            ref = gui.GetDC(root)
            dc = win32ui.CreateDCFromHandle(ref)
            mem = dc.CreateCompatibleDC()
            bmp = win32ui.CreateBitmap()
            bmp.CreateCompatibleBitmap(dc, width, height)
            mem.SelectObject(bmp)
            try:
                ok = ctypes.windll.user32.PrintWindow(root, mem.GetSafeHdc(), 3)
                image = Image.frombuffer("RGB", (width, height), bmp.GetBitmapBits(True), "raw", "BGRX", 0, 1)
                marker_pixels = image.getdata().count((53, 104, 173)) if hasattr(image.getdata(), "count") else sum(p == (53, 104, 173) for p in image.getdata())
                evidence.update(print_window=bool(ok), marker_pixels=marker_pixels)
                if ok and marker_pixels:
                    image.save(out / "pilot-private.png")
            finally:
                mem.DeleteDC()
                gui.DeleteObject(bmp.GetHandle())
                gui.ReleaseDC(root, ref)
            el = uia.ElementFromHandle(root)
            def elements():
                tree = el.FindAll(4, uia.CreateTrueCondition())
                return [tree.GetElement(i) for i in range(tree.Length)]
            def labels():
                return [e.CurrentName for e in elements() if e.CurrentName]
            def invoke(name):
                button = el.FindFirst(4, uia.CreatePropertyCondition(mod.UIA_NamePropertyId, name))
                button.GetCurrentPattern(mod.UIA_InvokePatternId).QueryInterface(mod.IUIAutomationInvokePattern).Invoke()
            def until(check):
                end = time.monotonic()+5
                while time.monotonic()<end:
                    if check(labels()):
                        return
                    time.sleep(.08)
                raise AssertionError(labels())
            evidence["uia_names"] = labels()
            assert evidence["uia_names"].index("El tren llegó.") < evidence["uia_names"].index("Next stop: Central.")
            invoke("Copy paragraph 2 to test buffer")
            until(lambda names: "Test buffer: Next stop: Central." in names)
            evidence["copy_paragraph_2"] = "Next stop: Central."
            invoke("Clear")
            until(lambda names: "Copy paragraph 2 to test buffer" not in names and "Test buffer: Next stop: Central." not in names)
            invoke("Replay sample")
            until(lambda names: "El tren" in names or "El tren llegó" in names)
            invoke("Stop")
            until(lambda names: not any(t in names for t in ("El tren", "El tren llegó", "Next stop")))
            time.sleep(3.2)
            assert "Copy paragraph 2 to test buffer" not in labels(), labels()
            evidence["stop_during_draft"] = True
            invoke("Replay sample")
            until(lambda names: "El tren" in names or "El tren llegó" in names)
            invoke("Clear")
            time.sleep(3.2)
            assert "Copy paragraph 1 to test buffer" not in labels()
            invoke("Replay sample")
            until(lambda names: "Copy paragraph 2 to test buffer" in names)
            evidence["clear_and_replay"] = True
            evidence["dpi"] = ctypes.windll.user32.GetDpiForWindow(root)
            gui.SetWindowPos(root, 0, 0, 0, 640, 480, W.SWP_NOACTIVATE | W.SWP_NOZORDER | W.SWP_NOMOVE)
            until(lambda names: "Copy paragraph 2 to test buffer" in names)
            evidence["resized_client"] = gui.GetClientRect(root)[2:]
            replay = el.FindFirst(4, uia.CreatePropertyCondition(mod.UIA_NamePropertyId, "Replay sample"))
            replay.SetFocus()
            time.sleep(.15)
            evidence["uia_focus_before_tab"] = [e.CurrentName for e in elements() if e.CurrentHasKeyboardFocus]
            gui.PostMessage(root, W.WM_KEYDOWN, W.VK_TAB, 1)
            gui.PostMessage(root, W.WM_KEYUP, W.VK_TAB, 0xc0000001)
            time.sleep(.2)
            evidence["uia_focus_after_tab"] = [e.CurrentName for e in elements() if e.CurrentHasKeyboardFocus]
    finally:
        (out / "pilot-evidence.json").write_text(json.dumps(evidence, indent=2), encoding="utf-8")
        win32job.TerminateJobObject(job, 0)
        job.Close()


def run_private(check):
    exe, out = Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]).resolve()
    out.mkdir(exist_ok=True, parents=True)
    if len(sys.argv) > 3:
        try:
            check(exe, out, sys.argv[3])
        except Exception:
            (out / "fixture-error.txt").write_text(traceback.format_exc(), encoding="utf-8")
            raise
    else:
        name = "StolasAudit" + uuid.uuid4().hex
        desk = win32service.CreateDesktop(name, 0, 0x000F01FF, None)
        job = win32job.CreateJobObject(None, name + "Worker")
        try:
            proc, _ = spawn([sys.executable, sys.argv[0], exe, out, name], name, job, os.environ.copy())
            assert win32event.WaitForSingleObject(proc, 100000) == 0, "private fixture timed out"
            sys.exit(win32process.GetExitCodeProcess(proc))
        finally:
            win32job.TerminateJobObject(job, 0)
            job.Close()
            desk.CloseDesktop()

if __name__ == "__main__":
    run_private(verify)
