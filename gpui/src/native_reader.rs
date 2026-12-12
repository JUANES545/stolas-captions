use anyhow::{Result, ensure};
use std::{cell::Cell, ptr::null_mut, rc::Rc};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{DEFAULT_GUI_FONT, GetStockObject},
    UI::{
        Controls::{
            EM_GETFIRSTVISIBLELINE, EM_GETSEL, EM_LINESCROLL, EM_REPLACESEL, EM_SETLIMITTEXT,
            EM_SETSEL,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
const EDIT_ID: isize = 101;
#[derive(Default)]
pub struct Reader(Rc<Cell<HWND>>);

unsafe extern "system" fn host(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    unsafe {
        let edit = GetDlgItem(h, EDIT_ID as i32);
        match m {
            WM_SIZE if !edit.is_null() => {
                let mut rect = RECT::default();
                GetClientRect(h, &mut rect);
                MoveWindow(edit, 0, 0, rect.right, rect.bottom, 1);
                0
            }
            WM_SETFOCUS if !edit.is_null() => {
                windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(edit);
                0
            }
            WM_NCDESTROY => {
                let state = Rc::from_raw(data as *const Cell<HWND>);
                state.set(null_mut());
                RemoveWindowSubclass(h, Some(host), id);
                DefSubclassProc(h, m, w, l)
            }
            _ => DefSubclassProc(h, m, w, l),
        }
    }
}
unsafe extern "system" fn edit_key(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        if m == WM_KEYDOWN && w == 27 {
            PostMessageW(GetParent(h), WM_CLOSE, 0, 0);
            return 0;
        }
        if m == WM_NCDESTROY {
            RemoveWindowSubclass(h, Some(edit_key), id);
        }
        DefSubclassProc(h, m, w, l)
    }
}
impl Reader {
    pub fn open(&self, owner: HWND, text: &str) -> Result<()> {
        unsafe {
            if !self.0.get().is_null() {
                ShowWindow(self.0.get(), SW_SHOW);
                windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(GetDlgItem(
                    self.0.get(),
                    EDIT_ID as i32,
                ));
                return Ok(());
            }
            let instance = GetWindowLongPtrW(owner, GWLP_HINSTANCE) as _;
            use windows_sys::Win32::System::LibraryLoader::{
                LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
            };
            static RICHEDIT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
            ensure!(
                *RICHEDIT.get_or_init(|| LoadLibraryExW(
                    wide("Msftedit.dll").as_ptr(),
                    null_mut(),
                    LOAD_LIBRARY_SEARCH_SYSTEM32
                ) as usize)
                    != 0,
                "Windows RichEdit is unavailable"
            );
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                wide("STATIC").as_ptr(),
                wide("Stolas Captions - Accessible transcript").as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                680,
                480,
                owner,
                null_mut(),
                instance,
                null_mut(),
            );
            ensure!(
                !h.is_null(),
                "Cannot open accessible reader: {}",
                std::io::Error::last_os_error()
            );
            let ptr = Rc::into_raw(self.0.clone());
            if SetWindowSubclass(h, Some(host), 1, ptr as usize) == 0 {
                drop(Rc::from_raw(ptr));
                DestroyWindow(h);
                anyhow::bail!("Cannot bind accessible reader")
            }
            self.0.set(h);
            let edit = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                wide("RICHEDIT50W").as_ptr(),
                null_mut(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_VSCROLL
                    | WS_TABSTOP
                    | (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL | ES_NOHIDESEL) as u32,
                0,
                0,
                1,
                1,
                h,
                EDIT_ID as _,
                instance,
                null_mut(),
            );
            let result = (|| -> Result<()> {
                ensure!(
                    !edit.is_null() && SetWindowSubclass(edit, Some(edit_key), 1, 0) != 0,
                    "Cannot create native transcript control"
                );
                SendMessageW(edit, EM_SETLIMITTEXT, 0x7fff_fffe, 0);
                SendMessageW(
                    edit,
                    WM_SETFONT,
                    GetStockObject(DEFAULT_GUI_FONT) as usize,
                    1,
                );
                ensure!(
                    SetWindowTextW(edit, wide(&text.replace('\n', "\r\n")).as_ptr()) != 0,
                    "Cannot set native transcript text"
                );
                let mut r = RECT::default();
                GetClientRect(h, &mut r);
                MoveWindow(edit, 0, 0, r.right, r.bottom, 1);
                ShowWindow(h, SW_SHOW);
                windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(edit);
                Ok(())
            })();
            if result.is_err() {
                DestroyWindow(h);
            }
            result
        }
    }
    pub fn close(&self) {
        unsafe {
            if !self.0.get().is_null() {
                DestroyWindow(self.0.get());
            }
        }
    }
    pub fn append(&self, s: &str) -> Result<()> {
        if self.0.get().is_null() {
            return Ok(());
        }
        unsafe {
            let h = GetDlgItem(self.0.get(), EDIT_ID as i32);
            use windows::Win32::UI::Controls::RichEdit::{EM_GETTEXTLENGTHEX,GETTEXTLENGTHEX,GTL_NUMCHARS,GTL_PRECISE};
            let query=GETTEXTLENGTHEX{flags:GTL_NUMCHARS|GTL_PRECISE,codepage:1200};
            let length=|| SendMessageW(h,EM_GETTEXTLENGTHEX,(&raw const query) as usize,0) as usize;
            let end = length();
            let (mut a, mut b) = (0u32, 0u32);
            SendMessageW(h, EM_GETSEL, (&raw mut a) as usize, (&raw mut b) as isize);
            let first = SendMessageW(h, EM_GETFIRSTVISIBLELINE, 0, 0);
            let words = wide(&s.replace('\n', "\r"));
            SendMessageW(h, EM_SETSEL, end, end as isize);
            SendMessageW(h, EM_REPLACESEL, 0, words.as_ptr() as isize);
            SendMessageW(h, EM_SETSEL, a as usize, b as isize);
            SendMessageW(
                h,
                EM_LINESCROLL,
                0,
                first - SendMessageW(h, EM_GETFIRSTVISIBLELINE, 0, 0),
            );
            ensure!(
                length() == end + words.len() - 1,
                "Accessible reader could not append the final text"
            );
            Ok(())
        }
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        self.close();
    }
}
