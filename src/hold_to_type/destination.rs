use anyhow::{Context, Result, ensure};
use std::mem::size_of;
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Controls::{EM_GETPASSWORDCHAR, EM_GETSEL, EM_REPLACESEL},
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
    let sel = send(hwnd, EM_GETSEL, 0, 0)? as u32;
    ensure!(
        sel != u32::MAX && sel >> 16 == sel & 0xffff,
        "Place the caret without selecting existing text."
    );
    Ok(())
}

unsafe fn web_edit(uia: &IUIAutomation, pid: u32) -> Result<IUIAutomationElement> {
    unsafe {
        let el = uia.GetFocusedElement()?;
        ensure!(
            el.CurrentProcessId()? as u32 == pid
                && el.CurrentHasKeyboardFocus()?.as_bool()
                && el.CurrentIsEnabled()?.as_bool()
                && !el.CurrentIsPassword()?.as_bool()
                && el.CurrentControlType()? == UIA_EditControlTypeId
                && el.CurrentFrameworkId()?.to_string() == "Chrome",
            "Focus an editable, non-password browser field."
        );
        let value: IUIAutomationValuePattern = el.GetCurrentPatternAs(UIA_ValuePatternId)?;
        ensure!(
            !value.CurrentIsReadOnly()?.as_bool(),
            "Read-only browser field."
        );
        let text: IUIAutomationTextPattern = el.GetCurrentPatternAs(UIA_TextPatternId)?;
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
        Ok(el)
    }
}

pub(super) struct Destination {
    focus: Focus,
    web: Option<IUIAutomationElement>,
}

pub(super) struct Caret {
    focus: Focus,
    native_offset: Option<usize>,
    web: Option<(IUIAutomationElement, IUIAutomationTextRange)>,
}

impl Destination {
    pub fn is_web(&self) -> bool {
        self.web.is_some()
    }
    pub fn caret(&self) -> Result<Caret> {
        let (native_offset, web) = if let Some(el) = &self.web {
            unsafe {
                let text: IUIAutomationTextPattern = el.GetCurrentPatternAs(UIA_TextPatternId)?;
                let selection = text.GetSelection()?;
                ensure!(selection.Length()? == 1, "Unknown browser caret.");
                (None, Some((el.clone(), selection.GetElement(0)?)))
            }
        } else {
            (Some(send(self.focus.field, EM_GETSEL, 0, 0)?), None)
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
        let Ok(next) = self.caret() else { return false };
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
        let focus = Focus::current()?;
        let field = class(focus.field);
        let web = if matches!(
            field.as_str(),
            "edit" | "richedit" | "richedit20w" | "richedit50w" | "richeditd2dpt"
        ) {
            native_edit(focus.field)?;
            None
        } else {
            ensure!(
                class(focus.top).starts_with("chrome_widgetwin_"),
                "This app does not expose a supported text field."
            );
            Some(unsafe { web_edit(uia, focus.pid) }.context("Cannot verify browser field")?)
        };
        Ok(Self { focus, web })
    }

    fn verify(&self, uia: &IUIAutomation) -> Result<()> {
        ensure!(
            Focus::current()? == self.focus,
            "Focus changed; delivery cancelled."
        );
        if let Some(original) = &self.web {
            unsafe {
                ensure!(
                    uia.CompareElements(original, &web_edit(uia, self.focus.pid)?)?
                        .as_bool(),
                    "Browser focus changed; delivery cancelled."
                );
            }
        } else {
            native_edit(self.focus.field)?;
        }
        Ok(())
    }

    pub fn insert(&self, uia: &IUIAutomation, text: &str, valid: impl Fn() -> bool) -> Result<()> {
        ensure!(
            !text.chars().any(char::is_control),
            "Cannot insert control characters into a text field."
        );
        self.verify(uia)?;
        ensure!(valid(), "Shortcut cancelled before insertion.");
        if self.web.is_some() {
            // Never route input through the desktop's changing foreground window.
            for ch in text.chars() {
                self.verify(uia)?;
                ensure!(valid(), "Shortcut cancelled before insertion.");
                for &mut unit in ch.encode_utf16(&mut [0; 2]) {
                    send(self.focus.field, WM_CHAR, unit as usize, 1)?;
                }
            }
        } else {
            let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
            ensure!(valid(), "Shortcut cancelled before insertion.");
            send(self.focus.field, EM_REPLACESEL, 1, wide.as_ptr() as isize)?;
        }
        Ok(())
    }
}
