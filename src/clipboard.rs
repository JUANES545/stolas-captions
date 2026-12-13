use anyhow::{Result, ensure};
use std::{io::Error, ptr::null_mut};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::{
    Foundation::{GlobalFree, HWND},
    System::{DataExchange::*, Memory::*},
};

pub fn write_clipboard(owner: HWND, data: &[u16]) -> Result<()> {
    ensure!(data.last() == Some(&0), "Clipboard text must be terminated");
    unsafe {
        let mut mem = GlobalAlloc(GMEM_MOVEABLE, size_of_val(data));
        ensure!(!mem.is_null(), "{}", Error::last_os_error());
        let result = (|| -> Result<()> {
            let ptr = GlobalLock(mem).cast::<u16>();
            ensure!(!ptr.is_null(), "{}", Error::last_os_error());
            ptr.copy_from_nonoverlapping(data.as_ptr(), data.len());
            GlobalUnlock(mem);
            ensure!(OpenClipboard(owner) != 0, "{}", Error::last_os_error());
            let success =
                EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT.0 as u32, mem).is_null();
            let error = Error::last_os_error();
            if success {
                mem = null_mut();
            }
            let closed = CloseClipboard();
            ensure!(success, "{error}");
            ensure!(closed != 0, "{}", Error::last_os_error());
            Ok(())
        })();
        if !mem.is_null() {
            GlobalFree(mem);
        }
        result
    }
}
