"""Private GPUI recovery checks. All test input is synthetic and clipboard-free."""
from pathlib import Path
import time


def verify(scenario, tmp, out, hwnd, find, wait, invoke, key, mod, gui, W, image_of, data):
    a = "Review marker A"
    draft = "Review marker C"

    def transcript():
        return wait(lambda: find("Confirmed transcript")).GetCurrentPattern(mod.UIA_TextPatternId).QueryInterface(
            mod.IUIAutomationTextPattern).DocumentRange.GetText(-1)

    def preview(value):
        return bool(find(value))

    def stale(button):
        import comtypes
        try:
            button.Invoke()
        except comtypes.COMError as error:
            if error.hresult not in (-2147220991, -2147418113):
                raise

    wait(lambda: "Next stop: Central." in transcript())
    if scenario == "partial-review":
        wait(lambda: find("Review dictation (1)"))
        assert not preview(draft)
        invoke("Settings")
        wait(lambda: find("Dictation"))
        invoke("Review dictation (1)")
        wait(lambda: preview(draft))
        wait(lambda: find("Add partial draft to Transcript"))
        assert find("Partial draft"), "Partial draft classification missing from UIA"
        assert not find("Add to Transcript")
        invoke("Add partial draft to Transcript")
        wait(lambda: find("Dictation"))
        invoke("Back")
        wait(lambda: find("Confirmed transcript"))
        assert transcript().endswith("Partial draft: " + draft)
        assert not find("Review dictation (1)")
        data["partial"]="preview labeled; append retained partial prefix; returned to Settings"
        return

    opener = wait(lambda: find("Settings"))
    opener.SetFocus()
    key(W.VK_RETURN)
    wait(lambda: find("Dictation"))
    invoke("Back")
    wait(lambda: find("Confirmed transcript"))
    find("Settings").SetFocus()
    before = transcript()
    assert not find("Review dictation (2)")
    def transport_positions():
        return [(find(name).CurrentBoundingRectangle.left, find(name).CurrentBoundingRectangle.top)
                for name in ("Start", "Stop")]
    positions = transport_positions()
    Path(tmp, "enqueue").touch()
    wait(lambda: find("Review dictation (2)"))
    assert transport_positions() == positions, "Pending review moved Start or Stop"
    assert not preview(a)
    key(W.VK_RETURN)
    wait(lambda: find("Dictation"))  # Enqueuing did not steal keyboard operation.
    invoke("Back")
    wait(lambda: find("Confirmed transcript"))
    if scenario == "declined-append":
        invoke("Settings")
        wait(lambda: find("Dictation"))
        invoke("Review dictation (2)")
        Path(tmp, "refuse-append").touch()
        invoke("Add to Transcript")
        wait(lambda: find("Transcript unchanged. Fragment kept."))
        key(W.VK_ESCAPE)
        wait(lambda: find("Review dictation (2)"))
        invoke("Back")
        assert wait(lambda: find("Confirmed transcript")) and transcript() == before
        Path(tmp, "refuse-append").unlink()
        invoke("Review dictation (2)")
        invoke("Add to Transcript")
        wait(lambda: find("Final text not sent"))
        data["declined_append"]="same ID and original Transcript retained; explicit retry succeeded"
        return

    # Closing is not consent to reveal a fragment. Esc cancels the close.
    gui.PostMessage(hwnd, W.WM_CLOSE, 0, 0)
    wait(lambda: find("Pending dictation"))
    assert not preview(a) and not find("Add to Transcript")
    key(W.VK_ESCAPE)
    wait(lambda: find("Confirmed transcript"))
    assert transcript() == before and find("Review dictation (2)")
    image_of(hwnd).save(out/"home-pending.png")

    link = find("Review dictation (2)")
    link.SetFocus()
    key(W.VK_RETURN)
    wait(lambda: find("Delivery unconfirmed"))
    assert find("Some or all of this text may already be in the editor.") and preview(a)
    image_of(hwnd).save(out/"review-uncertain.png")
    old_add = find("Add to Transcript").GetCurrentPattern(mod.UIA_InvokePatternId).QueryInterface(
        mod.IUIAutomationInvokePattern)
    old_discard = find("Discard fragment").GetCurrentPattern(mod.UIA_InvokePatternId).QueryInterface(
        mod.IUIAutomationInvokePattern)
    old_add.Invoke()
    wait(lambda: find("Final text not sent"))
    assert not preview(a) and find("Next excerpt")
    stale(old_add)
    stale(old_discard)
    time.sleep(.15)
    assert find("Final text not sent") and find("Discard fragment")
    invoke("Next excerpt")
    wait(lambda: find("Excerpt 2"))
    invoke("Previous excerpt")
    wait(lambda: find("Excerpt 1"))
    key(W.VK_ESCAPE)
    wait(lambda: find("Review dictation (1)"))
    assert transcript() == before + "\n\n" + a
    key(W.VK_RETURN)  # Esc restored the opener; no second SetFocus.
    wait(lambda: find("Final text not sent"))
    key(W.VK_ESCAPE)
    wait(lambda: find("Confirmed transcript"))
    for width in (610, 1000):
        gui.SetWindowPos(hwnd, 0, 0, 0, width, 630, W.SWP_NOACTIVATE | W.SWP_NOZORDER | W.SWP_NOMOVE)
        wait(lambda: find("Review dictation (1)"))
        if width == 610:
            if not find("Capture controls"):
                wait(lambda: find("Reading view"))
                invoke("Reading view")
            wait(lambda: find("Capture controls") and find("Confirmed transcript"))
            assert find("Review dictation (1)")
            image_of(hwnd).save(out/"reading-compact-pending.png")
            invoke("Capture controls")
    invoke("Review dictation (1)")
    wait(lambda: find("Final text not sent"))
    invoke("Discard fragment")
    wait(lambda: find("Confirmed transcript"))
    assert transcript() == before + "\n\n" + a and not find("Review dictation (1)")
    assert gui.GetWindowText(hwnd) == "Stolas Captions"
    data["recovery"]="queue arrival kept focus; close did not disclose; next item stayed open; stale Add/Discard did nothing; longer preview paged; append and discard affected only the displayed ID"
    invoke("Settings")
    invoke("Dictation")
    invoke("Mode: Hold")
    wait(lambda: find("Mode: Toggle"))
    invoke("Include phrase start: off")
    wait(lambda: find("Include phrase start: on"))
    invoke("Shortcut sounds: on")
    wait(lambda: find("Shortcut sounds: off"))
    assert not find("Arm shortcut").CurrentIsEnabled
