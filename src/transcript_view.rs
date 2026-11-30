use native_windows_gui::TextBox;
use windows_sys::Win32::UI::{
    Controls::{EM_GETFIRSTVISIBLELINE, EM_LINESCROLL, EM_REPLACESEL, EM_SCROLLCARET, EM_SETSEL},
    WindowsAndMessaging::*,
};

pub fn append(control: &TextBox, line: &str, paragraph: bool) -> bool {
    let hwnd = control.handle.hwnd().unwrap().cast();
    unsafe {
        let end = GetWindowTextLengthW(hwnd);
        let selection = control.selection();
        let top = SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0);
        let mut scroll = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_ALL,
            ..Default::default()
        };
        let follow = selection.is_empty()
            && (GetScrollInfo(hwnd, SB_VERT, &mut scroll) == 0
                || scroll.nPos + scroll.nPage as i32 >= scroll.nMax);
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
            return false;
        }
        let visible = GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0;
        if visible {
            SendMessageW(hwnd, WM_SETREDRAW, 0, 0);
        }
        SendMessageW(hwnd, EM_SETSEL, end as usize, end as isize);
        SendMessageW(hwnd, EM_REPLACESEL, 0, suffix.as_ptr() as isize);
        if follow {
            SendMessageW(hwnd, EM_SCROLLCARET, 0, 0);
        }
        let wanted = if follow {
            SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0)
        } else {
            top
        };
        control.set_selection(selection);
        let current = SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0);
        SendMessageW(hwnd, EM_LINESCROLL, 0, wanted - current);
        if visible {
            SendMessageW(hwnd, WM_SETREDRAW, 1, 0);
        }
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
        GetWindowTextLengthW(hwnd) as usize == expected
    }
}

pub fn copy_all(control: &TextBox) {
    let hwnd = control.handle.hwnd().unwrap().cast();
    unsafe {
        let selection = control.selection();
        let top = SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0);
        SendMessageW(hwnd, EM_SETSEL, 0, -1);
        SendMessageW(hwnd, WM_COPY, 0, 0);
        control.set_selection(selection);
        SendMessageW(
            hwnd,
            EM_LINESCROLL,
            0,
            top - SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0),
        );
    }
}
