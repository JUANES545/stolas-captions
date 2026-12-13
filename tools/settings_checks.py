"""Additional checks inside private_ui's disposable process/desktop only."""
import time
import win32con as W
import win32gui as G
import win32process
import ctypes


def verify(root, pid, children, label, click, shot, uia):
    def button(name):
        return next(h for h in children() if G.GetClassName(h) == "Button" and label(h) == name)

    def checked(name):
        h = button(name)
        assert uia.ElementFromHandle(h).CurrentIsEnabled == G.IsWindowEnabled(h)
        return bool(G.IsWindowEnabled(h))

    def focused(name):
        state=win32gui_thread_info(button(name))
        assert state==button(name),f"Focus did not return to {name}"

    assert not checked("Reset to 100%")
    assert not checked("Target: ES")
    import comtypes.client
    api=comtypes.client.GetModule('UIAutomationCore.dll')
    def description(h):
        elem=uia.ElementFromHandle(h)
        return elem.GetCurrentPattern(api.UIA_LegacyIAccessiblePatternId).QueryInterface(
            api.IUIAutomationLegacyIAccessiblePattern).CurrentDescription or elem.CurrentHelpText
    assert "captions and dictation" in description(
        next(h for h in children() if label(h).startswith("Spoken language:")))
    click("Dictation")
    assert "up to 2 s" in description(button("Include phrase start: off"))
    click("Shortcut sounds: on")
    assert not checked("Test sound")
    click("Shortcut sounds: off")
    assert checked("Test sound")
    assert not checked("Automatic position")
    click("Move indicator")
    assert checked("Cancel move") and checked("Wave: on")
    shot("placement")
    click("Cancel move")
    assert checked("Move indicator") and not checked("Automatic position")
    focused("Move indicator")
    click("Move indicator")
    click("Save position")
    assert checked("Automatic position") and checked("Wave: on")
    focused("Move indicator")
    click("Automatic position")
    assert not checked("Automatic position") and checked("Wave: on")
    click("Back")
    assert checked("Review error"), "Unrelated successes cleared a saved-preference error"
    shot("persistent-error")
    G.PostMessage(button("Review error"), W.BM_CLICK, 0, 0)
    deadline = time.monotonic() + 5
    dialog = None
    while not dialog and time.monotonic() < deadline:
        found = []
        G.EnumWindows(lambda h, _: found.append(h) if win32process.GetWindowThreadProcessId(h)[1] == pid
                      and G.GetClassName(h) == "#32770" and G.GetWindow(h, W.GW_OWNER) == root else None, None)
        dialog = next(iter(found), None)
        time.sleep(.025)
    assert dialog
    lines = []
    G.EnumChildWindows(dialog, lambda h, _: lines.append(label(h)), None)
    assert any("Dismiss this message?" in s and "opacity" in s.lower() for s in lines)
    G.PostMessage(dialog, W.WM_COMMAND, W.IDYES, 0)
    deadline = time.monotonic() + 5
    while G.IsWindow(dialog) and time.monotonic() < deadline:
        time.sleep(.025)
    assert not G.IsWindow(dialog) and not any(label(h) == "Review error" for h in children())


def win32gui_thread_info(h):
    from ctypes import wintypes as w
    class ThreadInfo(ctypes.Structure):
        _fields_=[('size',w.DWORD),('flags',w.DWORD),('active',w.HWND),('focus',w.HWND),
                  ('capture',w.HWND),('menu',w.HWND),('move',w.HWND),('caret',w.HWND),('rect',w.RECT)]
    state=ThreadInfo();state.size=ctypes.sizeof(state)
    thread,_=win32process.GetWindowThreadProcessId(h)
    assert ctypes.windll.user32.GetGUIThreadInfo(thread,ctypes.byref(state))
    return state.focus
