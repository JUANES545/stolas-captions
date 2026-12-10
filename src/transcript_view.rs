use native_windows_gui::TextBox;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Controls::{
            EM_GETFIRSTVISIBLELINE, EM_LINEFROMCHAR, EM_LINEINDEX, EM_LINESCROLL, EM_REPLACESEL,
            EM_SETSEL,
        },
        WindowsAndMessaging::*,
    },
};

pub enum Viewport {
    Live,
    Reading(usize), // Character offset survives line wrapping and font changes.
}
impl Viewport {
    pub fn capture(control: &TextBox) -> Self {
        let hwnd = control.handle.hwnd().unwrap().cast();
        unsafe {
            let mut s = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                ..Default::default()
            };
            let has_scroll = GetScrollInfo(hwnd, SB_VERT, &mut s) != 0;
            if control.selection().is_empty()
                && (!has_scroll
                    || s.nPos >= s.nMax.saturating_sub(s.nPage.saturating_sub(1) as i32))
            {
                return Self::Live;
            }
            let first = SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0);
            Self::Reading(SendMessageW(hwnd, EM_LINEINDEX, first as usize, 0).max(0) as usize)
        }
    }
    pub fn restore(self, control: &TextBox) {
        let hwnd = control.handle.hwnd().unwrap().cast();
        unsafe {
            match self {
                Self::Live => {
                    SendMessageW(hwnd, WM_VSCROLL, SB_BOTTOM as usize, 0);
                }
                Self::Reading(anchor) => {
                    scroll_to(hwnd, SendMessageW(hwnd, EM_LINEFROMCHAR, anchor, 0))
                }
            }
        }
    }
}
unsafe fn scroll_to(hwnd: HWND, top: isize) {
    unsafe {
        let current = SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0);
        if top != current {
            SendMessageW(hwnd, EM_LINESCROLL, 0, top - current);
        }
    }
}

/// Returns the new text's UTF-16 range, excluding its separator.
pub fn append(control: &TextBox, line: &str, paragraph: bool) -> Option<std::ops::Range<usize>> {
    let hwnd = control.handle.hwnd().unwrap().cast();
    unsafe {
        let end = GetWindowTextLengthW(hwnd);
        let selection = control.selection();
        let viewport = Viewport::capture(control);
        let sep = if end == 0 {
            ""
        } else if paragraph {
            "\r\n\r\n"
        } else {
            " "
        };
        let suffix: Vec<u16> = sep
            .encode_utf16()
            .chain(line.encode_utf16())
            .chain([0])
            .collect();
        let expected = end as usize + suffix.len() - 1;
        if expected
            > SendMessageW(
                hwnd,
                windows_sys::Win32::UI::Controls::EM_GETLIMITTEXT,
                0,
                0,
            ) as usize
        {
            return None;
        }
        let visible = GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0;
        if visible {
            SendMessageW(hwnd, WM_SETREDRAW, 0, 0);
        }
        SendMessageW(hwnd, EM_SETSEL, end as usize, end as isize);
        SendMessageW(hwnd, EM_REPLACESEL, 0, suffix.as_ptr() as isize);
        control.set_selection(selection);
        if visible {
            SendMessageW(hwnd, WM_SETREDRAW, 1, 0);
        }
        viewport.restore(control);
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
        (GetWindowTextLengthW(hwnd) as usize == expected)
            .then_some(end as usize + sep.len()..expected)
    }
}

pub fn copy_all(control: &TextBox) {
    with_all_selected(control, |hwnd| unsafe {
        SendMessageW(hwnd, WM_COPY, 0, 0);
    });
}

pub(crate) fn with_all_selected(control: &TextBox, copy: impl FnOnce(HWND)) {
    let hwnd = control.handle.hwnd().unwrap().cast();
    unsafe {
        let selection = control.selection();
        let top = SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0);
        SendMessageW(hwnd, EM_SETSEL, 0, -1);
        copy(hwnd);
        control.set_selection(selection);
        scroll_to(hwnd, top);
    }
}
