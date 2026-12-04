use anyhow::{Context, Result, ensure};
use std::mem::size_of;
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

fn insert_native(field: HWND, text: &str, revalidate: impl Fn() -> Result<()>) -> Result<()> {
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
    send(field, EM_REPLACESEL, 1, wide.as_ptr() as isize)?;
    ensure!(
        native_caret(field)? == before + units
            && send(field, WM_GETTEXTLENGTH, 0, 0)? == length + units,
        "The field did not confirm the entire insertion. Check its contents; delivery stopped without retrying."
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
    pub(super) fn field(&self) -> HWND {
        self.focus.field
    }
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
            insert_native(self.focus.field, text, || {
                self.verify(uia)?;
                ensure!(valid(), "Shortcut cancelled before insertion.");
                Ok(())
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETSEL};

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
            let moved = insert_native(field, "xyz", || {
                send(field, EM_SETSEL, 2, 2)?;
                send(field, EM_SETLIMITTEXT, 5, 0)?;
                Ok(())
            });
            ensure!(moved.is_err(), "Caret movement masked a truncated insert");
            assert_eq!(send(field, WM_GETTEXTLENGTH, 0, 0)?, 3);
            send(field, EM_SETLIMITTEXT, 20, 0)?;
            let moved_only = insert_native(field, "xyz", || {
                send(field, EM_SETSEL, 0, 0)?;
                Ok(())
            });
            ensure!(moved_only.is_err(), "Do not insert at a moved caret");
            assert_eq!(send(field, WM_GETTEXTLENGTH, 0, 0)?, 3);
            send(field, EM_SETSEL, 1, 1)?;
            send(field, EM_SETLIMITTEXT, 4, 0)?;
            let result = insert_native(field, "xyz", || Ok(()));
            let length = send(field, WM_GETTEXTLENGTH, 0, 0)?;
            eprintln!(
                "capacity: acknowledged={}, inserted_units={}",
                result.is_ok(),
                length - 3
            );
            ensure!(
                result.is_err() && length == 3,
                "Partial insert acknowledged"
            );
            insert_native(field, "ñ", || Ok(())).context("Exact-fit insert")?;
            let mut out = [0u16; 5];
            send(field, WM_GETTEXT, out.len(), out.as_mut_ptr() as isize)?;
            assert_eq!(String::from_utf16(&out[..4])?, "añbc");

            send(field, EM_SETLIMITTEXT, 20, 0)?;
            let unconfirmed = insert_native(field, "xyz", || {
                send(field, EM_SETLIMITTEXT, 5, 0)?;
                Ok(())
            });
            ensure!(
                unconfirmed.is_err(),
                "Do not acknowledge a limit changed during delivery"
            );
            assert_eq!(send(field, WM_GETTEXTLENGTH, 0, 0)?, 4);
            send(field, EM_SETLIMITTEXT, 7, 0)?;
            insert_native(field, "🙂", || Ok(()))?;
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
            let insertion = insert_native(field, "ok", || Ok(()));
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
