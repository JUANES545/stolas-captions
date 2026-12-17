use super::{Fragment, Receipt};
use anyhow::{Context, Result, ensure};
use std::{cell::Cell, mem::size_of};
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Controls::{EM_GETLIMITTEXT, EM_GETPASSWORDCHAR, EM_GETSEL, EM_REPLACESEL},
        Input::KeyboardAndMouse::IsWindowEnabled,
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Focus {
    top: HWND,
    field: HWND,
    pid: u32,
}

impl Focus {
    fn current() -> Result<Self> {
        unsafe {
            let top = GetForegroundWindow();
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(top, &mut pid);
            ensure!(
                thread != 0 && pid != std::process::id(),
                "Focus an external text field."
            );
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            ensure!(
                GetGUIThreadInfo(thread, &mut info) != 0
                    && !info.hwndFocus.is_null()
                    && GetAncestor(info.hwndFocus, GA_ROOT) == top
                    && info.flags & !GUI_CARETBLINKING == 0,
                "No editable field has keyboard focus."
            );
            Ok(Self {
                top,
                field: info.hwndFocus,
                pid,
            })
        }
    }
}

fn class(hwnd: HWND) -> String {
    let mut name = [0; 128];
    let n = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..n as usize]).to_ascii_lowercase()
}

fn send(hwnd: HWND, message: u32, w: usize, l: isize) -> Result<usize> {
    let mut result = 0;
    ensure!(
        unsafe {
            SendMessageTimeoutW(
                hwnd,
                message,
                w,
                l,
                SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                250,
                &mut result,
            )
        } != 0,
        "The focused app refused or timed out. Delivery stopped."
    );
    Ok(result)
}

fn native_edit(hwnd: HWND) -> Result<()> {
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
    ensure!(
        unsafe { IsWindowEnabled(hwnd) } != 0
            && style & (ES_PASSWORD | ES_READONLY) == 0
            && send(hwnd, EM_GETPASSWORDCHAR, 0, 0)? == 0,
        "Protected or read-only field."
    );
    ensure!(
        style & (ES_UPPERCASE | ES_LOWERCASE | ES_NUMBER) == 0,
        "This field filters or changes typed text. Delivery cancelled."
    );
    native_caret(hwnd)?;
    Ok(())
}

fn native_caret(hwnd: HWND) -> Result<usize> {
    let (mut start, mut end) = (u32::MAX, u32::MAX);
    // EM_GETSEL's packed return loses offsets above 65,535.
    send(
        hwnd,
        EM_GETSEL,
        (&raw mut start) as usize,
        (&raw mut end) as isize,
    )?;
    ensure!(
        start != u32::MAX && start == end,
        "Place the caret without selecting existing text."
    );
    Ok(start as usize)
}

fn insert_native(
    field: HWND,
    text: &str,
    awaiting: &Cell<Receipt>,
    revalidate: impl Fn() -> Result<()>,
) -> Result<()> {
    let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
    let units = wide.len() - 1;
    let before = native_caret(field)?;
    let length = send(field, WM_GETTEXTLENGTH, 0, 0)?;
    revalidate()?;
    let limit = send(field, EM_GETLIMITTEXT, 0, 0)?;
    // Some older RichEdit versions do not expose the limit. Still check their receipt.
    if limit > 0 {
        ensure!(
            units <= limit.saturating_sub(length),
            "The text does not fit in this field. Nothing was inserted."
        );
    }
    ensure!(
        send(field, WM_GETTEXTLENGTH, 0, 0)? == length && native_caret(field)? == before,
        "The field or caret changed before delivery. Nothing was inserted."
    );
    awaiting.set(Receipt::Attempted);
    send(field, EM_REPLACESEL, 1, wide.as_ptr() as isize)?;
    ensure!(
        native_caret(field)? == before + units
            && send(field, WM_GETTEXTLENGTH, 0, 0)? == length + units,
        "The field did not confirm the entire insertion. Check its contents; delivery stopped without retrying."
    );
    awaiting.set(Receipt::Confirmed);
    Ok(())
}

// Walk the UIA fragment, not the process tree: WebView renderers can live
// in another process, and unrelated windows can share a browser process.
unsafe fn owned_editor(uia: &IUIAutomation, focus: Focus, el: &IUIAutomationElement) -> Result<()> {
    unsafe {
        let root = uia.ElementFromHandle(windows::Win32::Foundation::HWND(focus.top))?;
        let walker = uia.RawViewWalker()?;
        let mut node = el.clone();
        let mut nearest: HWND = std::ptr::null_mut();
        for _ in 0..64 {
            ensure!(
                !node.CurrentIsPassword()?.as_bool(),
                "Protected editor; nothing captured."
            );
            let hwnd = node.CurrentNativeWindowHandle()?.0;
            if nearest.is_null() && !hwnd.is_null() {
                nearest = hwnd;
            }
            if uia.CompareElements(&root, &node)?.as_bool() {
                ensure!(
                    !nearest.is_null()
                        && (nearest == focus.field
                            || IsChild(nearest, focus.field) != 0
                            || IsChild(focus.field, nearest) != 0),
                    "Editor belongs to another input window."
                );
                return Ok(());
            }
            node = walker
                .GetParentElement(&node)
                .context("Cannot verify editor window ownership")?;
        }
        anyhow::bail!("Editor does not belong to the focused window.")
    }
}

unsafe fn web_edit(
    uia: &IUIAutomation,
    focus: Focus,
    el: IUIAutomationElement,
) -> Result<IUIAutomationElement> {
    unsafe {
        owned_editor(uia, focus, &el)?;
        ensure!(
            el.CurrentHasKeyboardFocus()?.as_bool(),
            "Editor does not report keyboard focus."
        );
        ensure!(el.CurrentIsEnabled()?.as_bool(), "Editor is disabled.");
        ensure!(
            !el.CurrentIsPassword()?.as_bool(),
            "Protected editor; nothing captured."
        );
        let role = el.CurrentAriaRole()?.to_string();
        let legacy: Option<IUIAutomationLegacyIAccessiblePattern> =
            el.GetCurrentPatternAs(UIA_LegacyIAccessiblePatternId).ok();
        let legacy_text = legacy
            .as_ref()
            .is_some_and(|p| p.CurrentRole().ok() == Some(0x2a));
        let control = el.CurrentControlType()?;
        let text_role = control == UIA_EditControlTypeId
            || role
                .split_ascii_whitespace()
                .any(|r| r == "textbox" || r == "searchbox")
            || legacy_text;
        ensure!(
            text_role || control == UIA_GroupControlTypeId || control == UIA_PaneControlTypeId,
            "Focused element is not an identifiable text editor."
        );
        ensure!(
            !el.CurrentAriaProperties()?
                .to_string()
                .split(';')
                .any(|p| p.trim().eq_ignore_ascii_case("readonly=true")),
            "Editor is read-only."
        );
        if let Some(p) = &legacy {
            let state = p.CurrentState()?;
            ensure!(
                state & (0x20000000 | 0x40 | 1) == 0,
                "Protected, disabled or read-only editor."
            );
        }
        let (scope, caret) = editor_ranges(uia, &el)?;
        let writable = |range: &IUIAutomationTextRange| -> Result<Option<bool>> {
            let v = range.GetAttributeValue(UIA_IsReadOnlyAttributeId)?;
            Ok((v.vt() == windows::Win32::System::Variant::VT_BOOL)
                .then(|| !v.Anonymous.Anonymous.Anonymous.boolVal.as_bool()))
        };
        let can_write = writable(&caret)?;
        ensure!(can_write != Some(false), "Caret is in read-only text.");
        if let Ok(value) = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
            ensure!(
                !value.CurrentIsReadOnly()?.as_bool(),
                "Editor is read-only."
            );
        } else {
            ensure!(
                can_write == Some(true),
                "Cannot verify that this editor is writable."
            );
        }
        if !text_role {
            ensure!(
                can_write == Some(true) && writable(&scope)? == Some(true),
                "Focused group does not expose a writable editor range."
            );
        }
        Ok(el)
    }
}

// Some Chromium editables expose selection on their document provider only.
// In that case clip the document range to the editor *before* reading any text.
unsafe fn editor_ranges(
    uia: &IUIAutomation,
    el: &IUIAutomationElement,
) -> Result<(IUIAutomationTextRange, IUIAutomationTextRange)> {
    unsafe {
        let walker = uia.RawViewWalker()?;
        let mut node = el.clone();
        let mut provider = None;
        for depth in 0..16 {
            if let Ok(t) = node.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
                let scope = if depth == 0 {
                    t.DocumentRange()?
                } else {
                    t.RangeFromChild(el)
                        .context("Cannot isolate this editor's text")?
                };
                provider = Some((t, scope, depth == 0));
                break;
            }
            if node.CurrentControlType()? == UIA_WindowControlTypeId {
                break;
            }
            node = walker
                .GetParentElement(&node)
                .context("Editor has no text selection provider")?;
        }
        let (text, scope, direct) = provider.context("Editor has no text selection provider")?;
        let selection = text.GetSelection()?;
        ensure!(selection.Length()? == 1, "Cannot verify the browser caret.");
        let range = selection.GetElement(0)?;
        ensure!(
            range.CompareEndpoints(
                TextPatternRangeEndpoint_Start,
                &range,
                TextPatternRangeEndpoint_End
            )? == 0,
            "Place the caret without selecting existing text."
        );
        let contained = scope.CompareEndpoints(
            TextPatternRangeEndpoint_Start,
            &range,
            TextPatternRangeEndpoint_Start,
        )? <= 0
            && scope.CompareEndpoints(
                TextPatternRangeEndpoint_End,
                &range,
                TextPatternRangeEndpoint_End,
            )? >= 0;
        if !contained {
            // Chromium can put a collapsed caret on the trailing BR, beyond
            // its text interval. Clamp only inside this editor's own subtree.
            ensure!(direct, "The caret is outside the focused editor.");
            let mut owner = range.GetEnclosingElement()?;
            for _ in 0..8 {
                if uia.CompareElements(&owner, el)?.as_bool() {
                    let at = scope.Clone()?;
                    if scope.CompareEndpoints(
                        TextPatternRangeEndpoint_Start,
                        &range,
                        TextPatternRangeEndpoint_Start,
                    )? > 0
                    {
                        at.MoveEndpointByRange(
                            TextPatternRangeEndpoint_End,
                            &scope,
                            TextPatternRangeEndpoint_Start,
                        )?;
                    } else {
                        at.MoveEndpointByRange(
                            TextPatternRangeEndpoint_Start,
                            &scope,
                            TextPatternRangeEndpoint_End,
                        )?;
                    }
                    return Ok((scope, at));
                }
                owner = walker
                    .GetParentElement(&owner)
                    .context("Editor does not own the boundary caret")?;
            }
            anyhow::bail!("Editor does not own the boundary caret.");
        }
        Ok((scope, range))
    }
}

unsafe fn editor_parts(uia: &IUIAutomation, el: &IUIAutomationElement) -> Result<(String, String)> {
    unsafe {
        let (before, caret) = editor_ranges(uia, el)?;
        let after = before.Clone()?;
        before.MoveEndpointByRange(
            TextPatternRangeEndpoint_End,
            &caret,
            TextPatternRangeEndpoint_Start,
        )?;
        after.MoveEndpointByRange(
            TextPatternRangeEndpoint_Start,
            &caret,
            TextPatternRangeEndpoint_End,
        )?;
        let read = |r: IUIAutomationTextRange| -> Result<String> {
            let s = r.GetText(32769)?;
            ensure!(s.len() < 32769, "Editor is too large to verify safely.");
            Ok(s.to_string())
        };
        Ok((read(before)?, read(after)?))
    }
}
fn stamp(parts: &(String, String)) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}
fn matches_paste(observed: &(String, String), prefix: &str, suffix: &str, blank: bool) -> bool {
    let same = |a: &str, b: &str| a == b || a.replace('\u{a0}', " ") == b.replace('\u{a0}', " ");
    same(&observed.0, prefix) && (same(&observed.1, suffix) || (blank && observed.1.is_empty()))
}
fn native_stamp(hwnd: HWND) -> Result<u64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let length = send(hwnd, WM_GETTEXTLENGTH, 0, 0)?;
    ensure!(length <= 1_048_576, "Editor is too large to verify safely.");
    let mut units = vec![0u16; length + 1];
    ensure!(
        send(hwnd, WM_GETTEXT, units.len(), units.as_mut_ptr() as isize)? == length,
        "Editor changed during verification."
    );
    let mut h = DefaultHasher::new();
    units.hash(&mut h);
    native_caret(hwnd)?.hash(&mut h);
    Ok(h.finish())
}

pub(super) struct Destination {
    focus: Focus,
    web: Option<IUIAutomationElement>,
    pub(super) prepared: Option<super::composition::Composition>,
    expected: std::cell::Cell<u64>,
}

pub(super) struct Caret {
    focus: Focus,
    native_offset: Option<usize>,
    web: Option<(IUIAutomationElement, IUIAutomationTextRange)>,
}

impl Destination {
    pub(super) fn field(&self) -> HWND {
        self.focus.field
    }
    pub fn is_web(&self) -> bool {
        self.web.is_some()
    }
    pub fn caret(&self, uia: &IUIAutomation) -> Result<Caret> {
        let (native_offset, web) = if let Some(el) = &self.web {
            unsafe { (None, Some((el.clone(), editor_ranges(uia, el)?.1))) }
        } else {
            (Some(native_caret(self.focus.field)?), None)
        };
        Ok(Caret {
            focus: self.focus,
            native_offset,
            web,
        })
    }

    pub fn continues(&self, uia: &IUIAutomation, original: &Caret) -> bool {
        if self.focus != original.focus {
            return false;
        }
        let Ok(next) = self.caret(uia) else {
            return false;
        };
        match (&original.web, &next.web) {
            (None, None) => original.native_offset == next.native_offset,
            (Some((a, pos)), Some((b, now))) => unsafe {
                uia.CompareElements(a, b).is_ok_and(|equal| equal.as_bool())
                    && pos
                        .CompareEndpoints(
                            TextPatternRangeEndpoint_End,
                            now,
                            TextPatternRangeEndpoint_End,
                        )
                        .ok()
                        == Some(0)
            },
            _ => false,
        }
    }

    #[cfg(test)]
    pub fn belongs_to(&self, pid: u32) -> bool {
        self.focus.pid == pid
    }

    pub fn capture(uia: &IUIAutomation) -> Result<Self> {
        Self::capture_at(uia, Focus::current()?, || {
            Ok(unsafe { uia.GetFocusedElement()? })
        })
    }

    fn capture_at(
        uia: &IUIAutomation,
        focus: Focus,
        focused: impl FnOnce() -> Result<IUIAutomationElement>,
    ) -> Result<Self> {
        let field = class(focus.field);
        let web = if matches!(
            field.as_str(),
            "edit" | "richedit" | "richedit20w" | "richedit50w" | "richeditd2dpt"
        ) {
            native_edit(focus.field)?;
            None
        } else {
            ensure!(
                field.starts_with("chrome_widgetwin_") || field == "chrome_renderwidgethosthwnd",
                "No supported text input window. Use Start in Stolas Captions and copy the transcript manually."
            );
            Some(unsafe { web_edit(uia, focus, focused()?) }.context("Cannot verify editor")?)
        };
        let prepared = if web.is_none() && field.starts_with("richedit") {
            super::composition::Composition::open(focus.field)?
        } else {
            None
        };
        let expected = match &web {
            Some(el) => stamp(&unsafe { editor_parts(uia, el) }?),
            None if prepared.is_some() => 0,
            None => native_stamp(focus.field)?,
        };
        Ok(Self {
            focus,
            web,
            prepared,
            expected: expected.into(),
        })
    }

    pub(super) fn verify_draft(&self, uia: &IUIAutomation) -> Result<()> {
        self.verify(uia)?;
        if let Some(el) = &self.web {
            ensure!(
                stamp(&unsafe { editor_parts(uia, el) }?) == self.expected.get(),
                "Editor text or caret changed; draft cancelled."
            );
        } else if self.prepared.is_none() {
            ensure!(
                native_stamp(self.focus.field)? == self.expected.get(),
                "Editor or caret changed; draft cancelled."
            );
        }
        Ok(())
    }
    pub(super) fn verify(&self, uia: &IUIAutomation) -> Result<()> {
        ensure!(
            Focus::current()? == self.focus,
            "Focus changed; delivery cancelled."
        );
        if let Some(original) = &self.web {
            unsafe {
                ensure!(
                    uia.CompareElements(
                        original,
                        &web_edit(uia, self.focus, uia.GetFocusedElement()?)?
                    )?
                    .as_bool(),
                    "Browser focus changed; delivery cancelled."
                );
            }
        } else {
            native_edit(self.focus.field)?;
        }
        Ok(())
    }

    pub fn insert(
        &self,
        fragment: Fragment,
        uia: &IUIAutomation,
        space: bool,
        valid: impl Fn() -> bool,
    ) -> Result<()> {
        self.insert_verified(fragment, uia, space, valid, || self.verify(uia))
    }

    pub(super) fn insert_once(
        &mut self,
        uia: &IUIAutomation,
        text: &str,
        valid: impl Fn() -> bool,
    ) -> Result<()> {
        let receipt = Cell::new(Receipt::NotSent);
        let check = || {
            ensure!(valid(), "Focus changed or shortcut cancelled.");
            self.verify(uia)
        };
        check()?;
        if let Some(el) = &self.web {
            return self.paste_once(uia, el, text, valid);
        }
        if class(self.focus.field).starts_with("richedit") {
            let mut composition = self
                .prepared
                .take()
                .context("Cannot verify this RichEdit range.")?;
            composition.revise(text, true, &receipt, || {
                ensure!(valid(), "Focus changed or shortcut cancelled.");
                self.verify(uia)
            })
        } else {
            self.write_text(uia, text, &receipt, &valid, check)
        }
    }

    fn paste_once(
        &self,
        uia: &IUIAutomation,
        el: &IUIAutomationElement,
        text: &str,
        valid: impl Fn() -> bool,
    ) -> Result<()> {
        use super::paste_clipboard::Transaction;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
        ensure!(
            !text.is_empty() && !text.chars().any(char::is_control),
            "Cannot paste control characters."
        );
        let keys_clear = || {
            [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, b'V' as u16]
                .iter()
                .all(|vk| unsafe { GetAsyncKeyState(i32::from(*vk)) >= 0 })
        };
        let ready = || -> Result<()> {
            ensure!(valid(), "Focus changed. Paste cancelled.");
            send(self.focus.top, WM_NULL, 0, 0)?;
            self.verify_draft(uia)?;
            ensure!(keys_clear(), "Release the keys before pasting.");
            Ok(())
        };
        ready()?;
        let (mut prefix, suffix) = unsafe { editor_parts(uia, el) }?;
        ensure!(
            stamp(&(prefix.clone(), suffix.clone())) == self.expected.get(),
            "Editor changed. Paste cancelled."
        );
        ensure!(
            prefix.encode_utf16().count() + text.encode_utf16().count() < 32769,
            "Paragraph is too large to confirm in this editor."
        );
        let blank = prefix.is_empty() && matches!(suffix.as_str(), "\n" | "\r\n");
        prefix.push_str(text);
        let clipboard = Transaction::begin(text)?;
        let dispatch = (|| -> Result<()> {
            ready()?;
            ensure!(clipboard.current()?, "Clipboard changed. Paste cancelled.");
            ensure!(
                keys_clear() && valid() && Focus::current()? == self.focus,
                "Focus or keyboard state changed. Paste cancelled."
            );
            let key = |vk, flags| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            };
            let chord = [
                key(VK_LCONTROL, 0),
                key(b'V' as u16, 0),
                key(b'V' as u16, KEYEVENTF_KEYUP),
                key(VK_LCONTROL, KEYEVENTF_KEYUP),
            ];
            let sent = unsafe { SendInput(4, chord.as_ptr(), size_of::<INPUT>() as i32) };
            let mut keys_released = true;
            if (1..4).contains(&sent) {
                // Release only keys pushed by this incomplete chord. Never send another key down.
                let first = if sent == 2 { 2 } else { 3 };
                keys_released = unsafe {
                    SendInput(
                        (4 - first) as u32,
                        chord[first..].as_ptr(),
                        size_of::<INPUT>() as i32,
                    )
                } == (4 - first) as u32;
            }
            ensure!(
                sent >= 2,
                "Windows did not accept the paste command. Release the keys; nothing was retried."
            );
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            loop {
                ensure!(
                    valid(),
                    "Focus changed after paste. Delivery is unconfirmed."
                );
                // A provider can briefly have no readable caret during a paste.
                // Retry only the observation; a V key-down can never be replayed.
                if self.verify(uia).is_ok()
                    && let Ok(observed) = unsafe { editor_parts(uia, el) }
                    && matches_paste(&observed, &prefix, &suffix, blank)
                {
                    self.expected.set(stamp(&observed));
                    ensure!(
                        keys_released,
                        "Text was inserted, but Windows did not confirm key release."
                    );
                    return Ok(());
                }
                ensure!(
                    std::time::Instant::now() < deadline,
                    "The editor did not confirm the whole paste. Nothing was retried."
                );
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        })();
        let restored = clipboard.finish();
        match (dispatch, restored) {
            (Err(e), Err(r)) => anyhow::bail!("{e} Clipboard restoration failed: {r}"),
            (Ok(_), Err(r)) => {
                Err(r.context("Text was inserted, but clipboard restoration failed."))
            }
            (result, Ok(())) => result,
        }
    }

    fn insert_verified(
        &self,
        fragment: Fragment,
        uia: &IUIAutomation,
        space: bool,
        valid: impl Fn() -> bool,
        verify: impl Fn() -> Result<()>,
    ) -> Result<()> {
        fragment.write(space, |text, awaiting| {
            self.write_text(uia, text, awaiting, valid, verify)
        })
    }

    fn write_text(
        &self,
        uia: &IUIAutomation,
        text: &str,
        awaiting: &Cell<Receipt>,
        valid: impl Fn() -> bool,
        verify: impl Fn() -> Result<()>,
    ) -> Result<()> {
        ensure!(
            !text.chars().any(char::is_control),
            "Cannot insert control characters into a text field."
        );
        verify()?;
        ensure!(valid(), "Shortcut cancelled before insertion.");
        if let Some(el) = &self.web {
            let mut expected = unsafe { editor_parts(uia, el) }?;
            ensure!(
                stamp(&expected) == self.expected.get(),
                "Editor text or caret changed before delivery. Nothing inserted."
            );
            // A single BR is Chromium's placeholder in an empty rich editor.
            // It may disappear on the first edit. Never discard a real draft suffix.
            let blank_paragraph =
                expected.0.is_empty() && matches!(expected.1.as_str(), "\n" | "\r\n");
            expected.0.push_str(text);
            // Never route input through the desktop's changing foreground window.
            for ch in text.chars() {
                verify()?;
                ensure!(valid(), "Shortcut cancelled before insertion.");
                for &mut unit in ch.encode_utf16(&mut [0; 2]) {
                    awaiting.set(Receipt::Attempted);
                    send(self.focus.field, WM_CHAR, unit as usize, 1)?;
                }
            }
            let start = std::time::Instant::now();
            loop {
                verify()?;
                ensure!(valid(), "Shortcut cancelled during confirmation.");
                let observed = unsafe { editor_parts(uia, el) }?;
                if matches_paste(&observed, &expected.0, &expected.1, blank_paragraph) {
                    self.expected.set(stamp(&observed));
                    awaiting.set(Receipt::Confirmed);
                    break;
                }
                ensure!(
                    start.elapsed() < std::time::Duration::from_millis(500),
                    "Editor did not confirm the full insertion. Check the draft; nothing was retried."
                );
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        } else {
            ensure!(
                native_stamp(self.focus.field)? == self.expected.get(),
                "Editor or caret changed before insertion."
            );
            insert_native(self.focus.field, text, awaiting, || {
                verify()?;
                ensure!(valid(), "Shortcut cancelled before insertion.");
                ensure!(
                    native_stamp(self.focus.field)? == self.expected.get(),
                    "Editor changed before insertion."
                );
                Ok(())
            })?;
            self.expected.set(native_stamp(self.focus.field)?);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn block_receipt_requires_the_original_surrounding_text_and_final_caret() {
        let expected = "Before café";
        assert!(matches_paste(
            &("Before\u{a0}café".into(), " after".into()),
            expected,
            " after",
            false
        ));
        assert!(!matches_paste(
            &("café".into(), String::new()),
            expected,
            " after",
            false
        ));
        assert!(!matches_paste(
            &("Before ".into(), "café after".into()),
            expected,
            " after",
            false
        ));
        assert!(matches_paste(
            &("café".into(), String::new()),
            "café",
            "\r\n",
            true
        ));
    }
    use windows_sys::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETSEL};

    #[test]
    fn recovery_native_partial_writes_are_kept_without_external_reinsertion() -> Result<()> {
        use super::super::Source;
        use windows::Win32::System::Com::*;
        use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
        crate::backlog_ui_tests::private_desktop();
        unsafe extern "system" fn truncate(
            hwnd: HWND,
            msg: u32,
            w: usize,
            l: isize,
            _: usize,
            _: usize,
        ) -> isize {
            unsafe {
                if msg == EM_REPLACESEL {
                    let prefix = [*(l as *const u16), 0];
                    return DefSubclassProc(hwnd, msg, w, prefix.as_ptr() as isize);
                }
                DefSubclassProc(hwnd, msg, w, l)
            }
        }
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let _com = super::super::Com;
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let field = CreateWindowExW(
                0,
                windows::core::w!("EDIT").as_ptr(),
                std::ptr::null(),
                WS_CHILD | ES_PASSWORD as u32,
                0,
                0,
                100,
                25,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            ensure!(!field.is_null());
            let source = Source::default();
            let dest = || {
                Destination::capture_at(
                    &uia,
                    Focus {
                        top: field,
                        field,
                        pid: std::process::id(),
                    },
                    || unreachable!(),
                )
            };
            ensure!(dest().is_err() && source.recovery_head().is_none());
            send(
                field,
                windows_sys::Win32::UI::Controls::EM_SETPASSWORDCHAR,
                0,
                0,
            )?;
            SetWindowLongW(
                field,
                GWL_STYLE,
                GetWindowLongW(field, GWL_STYLE) & !ES_PASSWORD,
            );
            let checked = |text| {
                dest()?.insert_verified(
                    source.stage(text, false)?,
                    &uia,
                    false,
                    || true,
                    || native_edit(field),
                )
            };
            checked("0")?;
            ensure!(source.recovery_head().is_none());
            ensure!(SetWindowSubclass(field, Some(truncate), 1, 0) != 0);
            for text in ["Alpha", "Beta"] {
                ensure!(checked(text).unwrap_err().to_string() == super::super::UNCERTAIN);
            }
            let mut transcript = Vec::new();
            let a = source.recovery_head().unwrap();
            ensure!(a.count == 2);
            for expected in ["Alpha", "Beta"] {
                let id = source.recovery_head().unwrap().id;
                ensure!(
                    source.resolve_recovery(id, |words| {
                        transcript.push(words.to_owned());
                        true
                    }) == Some(true)
                );
                ensure!(transcript.last().unwrap() == expected);
                ensure!(source.resolve_recovery(id, |_| panic!("duplicate")) == None);
            }
            let mut units = [0u16; 8];
            ensure!(send(field, WM_GETTEXT, units.len(), units.as_mut_ptr() as isize)? == 3);
            ensure!(&units[..3] == [48, 65, 66]);
            DestroyWindow(field);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires tools/private_composer.py, never runs on the input desktop"]
    fn isolated_contenteditable() -> Result<()> {
        use windows::Win32::System::Com::*;
        use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
        let expected = std::env::var("STOLAS_COMPOSER_DESKTOP")?;
        let pid = std::env::var("STOLAS_COMPOSER_PID")?.parse::<u32>()?;
        let path = std::env::var("STOLAS_COMPOSER_RESULT")?;
        let run = || unsafe {
            let desk = GetThreadDesktop(GetCurrentThreadId());
            let mut name = [0u16; 128];
            let mut len = 0;
            ensure!(
                GetUserObjectInformationW(desk, UOI_NAME, name.as_mut_ptr().cast(), 256, &mut len)
                    != 0
            );
            ensure!(
                expected.starts_with("StolasComposer")
                    && String::from_utf16_lossy(&name[..(len as usize / 2) - 1]) == expected,
                "Not the private fixture desktop"
            );
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            unsafe extern "system" fn visit(hwnd: HWND, arg: isize) -> i32 {
                unsafe {
                    let pair = &mut *(arg as *mut (u32, HWND));
                    let mut id = 0;
                    GetWindowThreadProcessId(hwnd, &mut id);
                    if id == pair.0
                        && IsWindowVisible(hwnd) != 0
                        && GetAncestor(hwnd, GA_ROOT) == hwnd
                    {
                        let mut title = [0u16; 128];
                        let n = GetWindowTextW(hwnd, title.as_mut_ptr(), 128);
                        if !String::from_utf16_lossy(&title[..n as usize])
                            .contains("Stolas isolated composer")
                        {
                            return 1;
                        }
                        pair.1 = hwnd;
                        return 0;
                    }
                    1
                }
            }
            let until = std::time::Instant::now() + std::time::Duration::from_secs(18);
            let mut stages = String::from("host not visible");
            let (focus, el) = loop {
                let mut pair: (u32, HWND) = (pid, std::ptr::null_mut());
                EnumDesktopWindows(desk, Some(visit), (&raw mut pair) as isize);
                if !pair.1.is_null() {
                    let mut gui = GUITHREADINFO {
                        cbSize: size_of::<GUITHREADINFO>() as u32,
                        ..Default::default()
                    };
                    let tid = GetWindowThreadProcessId(pair.1, std::ptr::null_mut());
                    stages = format!("top={} no keyboard focus", class(pair.1));
                    if GetGUIThreadInfo(tid, &mut gui) != 0
                        && !gui.hwndFocus.is_null()
                        && GetAncestor(gui.hwndFocus, GA_ROOT) == pair.1
                    {
                        let f = Focus {
                            top: pair.1,
                            field: gui.hwndFocus,
                            pid,
                        };
                        let root =
                            uia.ElementFromHandle(windows::Win32::Foundation::HWND(pair.1))?;
                        let all =
                            root.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
                        let mut found = None;
                        stages = format!(
                            "top={} field={} nodes={}",
                            class(pair.1),
                            class(gui.hwndFocus),
                            all.Length()?
                        );
                        for i in 0..all.Length()? {
                            let e = all.GetElement(i)?;
                            if e.CurrentName()?.to_string() == "Synthetic composer" {
                                stages.push_str(&format!(
                                    " composer focus={}",
                                    e.CurrentHasKeyboardFocus()?.as_bool()
                                ));
                            }
                            if e.CurrentName()?.to_string() == "Synthetic composer"
                                && e.CurrentHasKeyboardFocus()?.as_bool()
                            {
                                found = Some(e);
                                break;
                            }
                        }
                        if let Some(e) = found {
                            break (f, e);
                        }
                    }
                }
                ensure!(
                    std::time::Instant::now() < until,
                    "Private browser did not expose a focused synthetic composer: {stages}"
                );
                std::thread::sleep(std::time::Duration::from_millis(120));
            };
            let metadata = format!(
                "top={} field={} type={} role={} framework={} same_pid={} value={} text={}",
                class(focus.top),
                class(focus.field),
                el.CurrentControlType()?.0,
                el.CurrentAriaRole()?,
                el.CurrentFrameworkId()?,
                el.CurrentProcessId()? as u32 == pid,
                el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                    .is_ok(),
                el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                    .is_ok()
            );
            let mode = std::env::var("STOLAS_COMPOSER_CASE")?;
            if mode == "capabilities" {
                let unicode = send(focus.field, WM_UNICHAR, 0xffff, 0)?;
                return Ok(format!(
                    "{metadata}; WM_UNICHAR advertised={}",
                    unicode != 0
                ));
            }
            let probe = match mode.as_str() {
                "probe-alt-minus" => Some((true, 0xbdusize, 0x0cisize)),
                "probe-f8" => Some((false, 0x77, 0x42)),
                _ => None,
            };
            if let Some((alt, key, scan)) = probe {
                // Only the disposable HWND receives these messages. This is not a
                // substitute for physical GetAsyncKeyState on an input desktop.
                if alt {
                    send(focus.field, WM_SYSKEYDOWN, 0x12, 0x20380001)?;
                }
                send(
                    focus.field,
                    if alt { WM_SYSKEYDOWN } else { WM_KEYDOWN },
                    key,
                    1 | (scan << 16) | if alt { 1 << 29 } else { 0 },
                )?;
                let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
                loop {
                    let root =
                        uia.ElementFromHandle(windows::Win32::Foundation::HWND(focus.top))?;
                    let all = root.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
                    if (0..all.Length()?).any(|i| {
                        all.GetElement(i)
                            .and_then(|e| e.CurrentName())
                            .is_ok_and(|s| s.to_string() == "Fixture key down")
                    }) {
                        break;
                    }
                    ensure!(
                        std::time::Instant::now() < until,
                        "Fixture did not observe the requested key + modifier state; inconclusive"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(30));
                }
            }
            let dest = Destination::capture_at(&uia, focus, || Ok(el.clone()));
            if matches!(mode.as_str(), "selection" | "password" | "readonly") {
                let failed = dest.err().context("Unsafe fixture was accepted")?;
                let reason = format!("{failed:#}").to_lowercase();
                let required = match mode.as_str() {
                    "password" => "protected",
                    "selection" => "selecting",
                    _ => "read-only",
                };
                ensure!(reason.contains(required), "Unexpected refusal: {reason}");
                return Ok(format!("{mode} refused before capture"));
            }
            let dest = dest.with_context(|| format!("admission: {metadata}"))?;
            let parts = editor_parts(&uia, &el).context("initial snapshot")?;
            if mode == "focus-change" {
                let root = uia.ElementFromHandle(windows::Win32::Foundation::HWND(focus.top))?;
                let all = root.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
                let button = (0..all.Length()?)
                    .filter_map(|i| all.GetElement(i).ok())
                    .find(|e| e.CurrentName().is_ok_and(|s| s.to_string() == "Send"))
                    .context("Missing fixture button")?;
                button.SetFocus()?;
                let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
                while el.CurrentHasKeyboardFocus()?.as_bool() {
                    ensure!(
                        std::time::Instant::now() < until,
                        "Fixture focus did not move"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                ensure!(web_edit(&uia, focus, el.clone()).is_err());
                return Ok("Transient focus change rejected before delivery".into());
            }
            if mode == "composition-fallback" {
                use windows::core::{GUID, IUnknown, Interface};
                let legacy: IUIAutomationLegacyIAccessiblePattern =
                    el.GetCurrentPatternAs(UIA_LegacyIAccessiblePatternId)?;
                if let Ok(accessible) = legacy.GetIAccessible() {
                    let mut raw = std::ptr::null_mut();
                    let supported = accessible
                        .query(
                            &GUID::from_u128(0xa59aa09a_7011_4b65_939d_32b1fb5547e3),
                            &mut raw,
                        )
                        .is_ok();
                    if supported {
                        drop(IUnknown::from_raw(raw));
                    }
                    ensure!(
                        !supported,
                        "Host exposes IA2 EditableText; re-evaluate write support"
                    );
                }
                // Only the opt-in test inspects the renderer's native model.
                ensure!(
                    super::super::composition::Composition::open(focus.field)?.is_none(),
                    "Host exposes TOM; re-evaluate capability"
                );
                let mut b = super::super::indicator::Indicator::new()?;
                for _ in 0..3 {
                    b.update(Some((super::super::Phase::Listening, focus.field)))?;
                    ensure!(b.visible_label() == "Dictation indicator");
                    ensure!(
                        editor_parts(&uia, &el)? == parts,
                        "Indicator changed the host document"
                    );
                    b.update(None)?;
                }
            }
            ensure!(
                mode == "empty"
                    || mode == "chip"
                    || (parts.0.replace('\u{a0}', " ") == "Before "
                        && parts.1.replace('\u{a0}', " ") == " after"),
                "Synthetic initial caret is not in the middle: {:?}",
                parts
            );
            let source = super::super::Source::default();
            let flush = |fragment| {
                dest.insert_verified(
                    fragment,
                    &uia,
                    false,
                    || true,
                    || {
                        let mut gui = GUITHREADINFO {
                            cbSize: size_of::<GUITHREADINFO>() as u32,
                            ..Default::default()
                        };
                        ensure!(
                            GetGUIThreadInfo(
                                GetWindowThreadProcessId(focus.top, std::ptr::null_mut()),
                                &mut gui
                            ) != 0
                                && gui.hwndFocus == focus.field
                        );
                        web_edit(&uia, focus, el.clone())?;
                        Ok(())
                    },
                )
            };
            let insert = |chunk: &str| flush(source.stage(chunk, false)?);
            if mode == "other-editor" {
                let fragment = source.stage("Do not write here", false)?;
                let original = editor_ranges(&uia, &el)?.0;
                let before = original.GetText(-1)?;
                let root = uia.ElementFromHandle(windows::Win32::Foundation::HWND(focus.top))?;
                let nodes = root.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
                let other = (0..nodes.Length()?).filter_map(|i| nodes.GetElement(i).ok())
                    .find(|e| e.CurrentName().is_ok_and(|s| s.to_string()=="Other editor"))
                    .context("Missing second synthetic editor")?;
                let value: IUIAutomationValuePattern = other.GetCurrentPatternAs(UIA_ValuePatternId)?;
                other.SetFocus()?;
                let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
                while !other.CurrentHasKeyboardFocus()?.as_bool() {
                    ensure!(std::time::Instant::now()<until, "Second editor did not receive focus");
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                ensure!(flush(fragment).unwrap_err().to_string()==super::super::UNSENT);
                ensure!(original.GetText(-1)?==before && value.CurrentValue()?.to_string()=="Keep C");
                ensure!(source.recovery_head().is_some_and(|h|h.kind==super::super::RecoveryKind::NotSent));
                return Ok("Focus moved from B to C; B and C remained unchanged, final retained as not sent.".into());
            }
            if mode == "live-toggle" {
                let edge = |down| {
                    send(
                        focus.field,
                        if down { WM_KEYDOWN } else { WM_KEYUP },
                        0x77,
                        if down {
                            0x420001
                        } else {
                            0xc0420001u32 as isize
                        },
                    )
                };
                edge(true)?;
                edge(false)?;
                let report = super::super::tests::live_toggle_audio(
                    |chunk, whole, stopped| {
                        if stopped {
                            edge(true)?;
                            edge(false)?;
                        }
                        insert(chunk)?;
                        let root =
                            uia.ElementFromHandle(windows::Win32::Foundation::HWND(focus.top))?;
                        let expected =
                            format!("DOM {}: Before {whole} after", if stopped { 2 } else { 1 });
                        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
                        loop {
                            let nodes =
                                root.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
                            if (0..nodes.Length()?).any(|i| {
                                nodes
                                    .GetElement(i)
                                    .and_then(|e| e.CurrentName())
                                    .is_ok_and(|s| s.to_string() == expected)
                            }) {
                                break;
                            }
                            ensure!(
                                std::time::Instant::now() < until,
                                "Missing independent DOM receipt"
                            );
                            std::thread::sleep(std::time::Duration::from_millis(15));
                        }
                        Ok(())
                    },
                    true,
                )?;
                return Ok(report);
            }
            if mode == "moved-caret" {
                use super::super::{BrowserBuffer, Clip, Mode};
                let mut buffered = BrowserBuffer::default();
                buffered.push(
                    &Clip::fixture(Vec::new()).tag,
                    source.stage("synthetic final", false)?,
                )?;
                let (_, caret) = editor_ranges(&uia, &el)?;
                ensure!(caret.Move(TextUnit_Character, -1)? == -1);
                caret.Select()?;
                let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
                let changed = loop {
                    let next = editor_parts(&uia, &el)?;
                    if next != parts {
                        break next;
                    }
                    ensure!(
                        std::time::Instant::now() < until,
                        "Fixture caret did not move"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(15));
                };
                let (_, words) = buffered.take_ready(Mode::Hold, None, || true).unwrap();
                ensure!(flush(words).unwrap_err().to_string() == super::super::UNSENT);
                let head = source
                    .recovery_head()
                    .context("Admitted final lost when caret moved before flush")?;
                ensure!(head.kind == super::super::RecoveryKind::NotSent);
                ensure!(source.resolve_recovery(head.id, |s| s == "synthetic final") == Some(true));
                ensure!(editor_parts(&uia, &el)? == changed);
                return Ok("Admitted final recovered after caret move; no browser write.".into());
            }
            if mode == "ignored" {
                use super::super::{BrowserBuffer, Clip, Mode, UNCERTAIN};
                for (mode, words) in [(Mode::Hold, "Alpha"), (Mode::Toggle, "Beta")] {
                    let tag = Clip::fixture(Vec::new()).tag;
                    let mut buffered = BrowserBuffer::default();
                    buffered.push(&tag, source.stage(words, false)?)?;
                    ensure!(buffered.take_ready(mode, Some(&tag), || false).is_none());
                    let (_, text) = buffered
                        .take_ready(mode, None, || true)
                        .context("Buffer not released")?;
                    ensure!(flush(text).unwrap_err().to_string() == UNCERTAIN);
                }
                ensure!(source.recovery_head().unwrap().count == 2);
                for words in ["Alpha", "Beta"] {
                    let id = source.recovery_head().unwrap().id;
                    ensure!(source.resolve_recovery(id, |saved| saved == words) == Some(true));
                    ensure!(source.resolve_recovery(id, |_| panic!("duplicate")) == None);
                }
                ensure!(
                    editor_parts(&uia, &el)? == parts,
                    "Rejected input changed existing text"
                );
                return Ok("Two deferred writes lacked a receipt. Recovered both FIFO; the browser draft did not change.".into());
            }
            if mode == "hold-release" {
                use super::super::{BrowserBuffer, Clip, Mode};
                let tag = Clip::fixture(Vec::new()).tag;
                let mut pending = BrowserBuffer::default();
                pending.push(&tag, source.stage("café", false)?)?;
                ensure!(
                    pending
                        .take_ready(Mode::Hold, Some(&tag), || true)
                        .is_none()
                );
                ensure!(pending.take_ready(Mode::Hold, None, || false).is_none());
                ensure!(
                    editor_parts(&uia, &el)? == parts,
                    "Hold wrote before release"
                );
                let (_, fragment) = pending
                    .take_ready(Mode::Hold, None, || true)
                    .context("Held final did not release")?;
                flush(fragment)?;
                ensure!(
                    pending.take_ready(Mode::Hold, None, || true).is_none(),
                    "Duplicate Hold final"
                );
            } else {
                insert("café").context("delivery")?;
            }
            ensure!(source.recovery_head().is_none());
            if probe.is_some() {
                insert(" aquí")?;
            }
            let receipt = |name: &str| -> Result<()> {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
                loop {
                    let root =
                        uia.ElementFromHandle(windows::Win32::Foundation::HWND(focus.top))?;
                    let all = root.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
                    if (0..all.Length()?).any(|i| {
                        all.GetElement(i)
                            .and_then(|e| e.CurrentName())
                            .is_ok_and(|s| s.to_string() == name)
                    }) {
                        break;
                    }
                    ensure!(
                        std::time::Instant::now() < deadline,
                        "DOM receipt or no-submit check failed"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(40));
                }
                Ok(())
            };
            receipt("Verified synthetic insertion")?;
            if mode == "hold-release" {
                return Ok("Browser text unchanged during simulated hold and pending modifier; one DOM receipt after release, no Enter or duplicate.".into());
            }
            if let Some((alt, key, scan)) = probe {
                send(
                    focus.field,
                    if alt { WM_SYSKEYUP } else { WM_KEYUP },
                    key,
                    1 | (scan << 16) | (3 << 30) | if alt { 1 << 29 } else { 0 },
                )?;
                if alt {
                    send(focus.field, WM_SYSKEYUP, 0x12, 0xc0380001)?;
                }
                receipt("Released without duplication")?;
                return Ok(format!(
                    "{mode}: two DOM insertions confirmed before targeted keyup, intact afterwards; physical keyboard untouched"
                ));
            }
            Ok(metadata)
        };
        let result: Result<String> = run();
        std::fs::write(
            path,
            match &result {
                Ok(m) => format!("Verified: {m}"),
                Err(e) => format!("{e:#}"),
            },
        )?;
        result.map(|_| ())
    }

    #[test]
    fn capacity_refuses_whole_chunk_without_touching_existing_text() -> Result<()> {
        let class: Vec<_> = "EDIT\0".encode_utf16().collect();
        let initial: Vec<_> = "abc\0".encode_utf16().collect();
        let field = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                initial.as_ptr(),
                WS_CHILD | (ES_MULTILINE | ES_AUTOHSCROLL | ES_AUTOVSCROLL) as u32,
                0,
                0,
                100,
                25,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        ensure!(!field.is_null(), "Could not create test-owned edit.");
        let probe = || -> Result<()> {
            send(field, EM_SETSEL, 1, 1)?;
            send(field, EM_SETLIMITTEXT, 20, 0)?;
            let awaiting = Cell::default();
            let moved = insert_native(field, "xyz", &awaiting, || {
                send(field, EM_SETSEL, 2, 2)?;
                send(field, EM_SETLIMITTEXT, 5, 0)?;
                Ok(())
            });
            ensure!(moved.is_err(), "Caret movement masked a truncated insert");
            assert_eq!(send(field, WM_GETTEXTLENGTH, 0, 0)?, 3);
            send(field, EM_SETLIMITTEXT, 20, 0)?;
            let moved_only = insert_native(field, "xyz", &awaiting, || {
                send(field, EM_SETSEL, 0, 0)?;
                Ok(())
            });
            ensure!(moved_only.is_err(), "Do not insert at a moved caret");
            assert_eq!(send(field, WM_GETTEXTLENGTH, 0, 0)?, 3);
            send(field, EM_SETSEL, 1, 1)?;
            send(field, EM_SETLIMITTEXT, 4, 0)?;
            let result = insert_native(field, "xyz", &awaiting, || Ok(()));
            let length = send(field, WM_GETTEXTLENGTH, 0, 0)?;
            eprintln!(
                "capacity: acknowledged={}, inserted_units={}",
                result.is_ok(),
                length - 3
            );
            ensure!(
                result.is_err() && length == 3 && awaiting.get() == Receipt::NotSent,
                "Partial insert acknowledged"
            );
            let inserted = insert_native(field, "ñ", &awaiting, || Ok(()));
            inserted.context("Exact-fit insert")?;
            let mut out = [0u16; 5];
            send(field, WM_GETTEXT, out.len(), out.as_mut_ptr() as isize)?;
            assert_eq!(String::from_utf16(&out[..4])?, "añbc");

            send(field, EM_SETLIMITTEXT, 20, 0)?;
            let unconfirmed = insert_native(field, "xyz", &awaiting, || {
                send(field, EM_SETLIMITTEXT, 5, 0)?;
                Ok(())
            });
            ensure!(
                unconfirmed.is_err(),
                "Do not acknowledge a limit changed during delivery"
            );
            assert_eq!(send(field, WM_GETTEXTLENGTH, 0, 0)?, 4);
            send(field, EM_SETLIMITTEXT, 7, 0)?;
            insert_native(field, "🙂", &awaiting, || Ok(()))?;
            assert_eq!(send(field, WM_GETTEXTLENGTH, 0, 0)?, 6);

            let long: Vec<_> = ("a".repeat(98) + "\r\n")
                .repeat(700)
                .encode_utf16()
                .chain([0])
                .collect();
            send(field, EM_SETLIMITTEXT, 70_002, 0)?;
            send(field, WM_SETTEXT, 0, long.as_ptr() as isize)?;
            send(field, EM_SETSEL, 70_000, 70_000)?;
            assert_eq!(native_caret(field)?, 70_000);
            let insertion = insert_native(field, "ok", &awaiting, || Ok(()));
            eprintln!(
                "70k receipt: caret={}, length={}",
                native_caret(field)?,
                send(field, WM_GETTEXTLENGTH, 0, 0)?
            );
            insertion.context("Insertion at 70,000")?;
            assert_eq!(native_caret(field)?, 70_002);
            assert_eq!(send(field, WM_GETTEXTLENGTH, 0, 0)?, 70_002);
            let mut observed = vec![0u16; 70_003];
            send(
                field,
                WM_GETTEXT,
                observed.len(),
                observed.as_mut_ptr() as isize,
            )?;
            assert_eq!(observed[..70_000], long[..70_000]);
            assert_eq!(&observed[70_000..], &[b'o' as u16, b'k' as u16, 0]);
            let style = unsafe { GetWindowLongW(field, GWL_STYLE) };
            for restricted in [ES_PASSWORD, ES_READONLY] {
                unsafe {
                    SetWindowLongW(field, GWL_STYLE, style | restricted);
                }
                assert!(
                    native_edit(field).is_err(),
                    "Protected fields must not start a hold"
                );
            }
            unsafe {
                SetWindowLongW(field, GWL_STYLE, style | ES_UPPERCASE);
            }
            assert!(
                native_edit(field).is_err(),
                "Known case conversion is not a verbatim destination"
            );
            Ok(())
        }();
        unsafe {
            DestroyWindow(field);
        }
        probe
    }
}
