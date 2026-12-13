use anyhow::{Result, ensure};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};
pub fn observe(hwnd: HWND) -> Result<async_channel::Receiver<()>> {
    unsafe extern "system" fn changed(
        h: HWND,
        m: u32,
        w: WPARAM,
        l: LPARAM,
        id: usize,
        data: usize,
    ) -> LRESULT {
        unsafe {
            let ptr = data as *mut async_channel::Sender<()>;
            if matches!(m, WM_SYSCOLORCHANGE | WM_SETTINGCHANGE | WM_THEMECHANGED) {
                let _ = (*ptr).try_send(());
            }
            if m == WM_NCDESTROY {
                RemoveWindowSubclass(h, Some(changed), id);
                drop(Box::from_raw(ptr));
            }
            DefSubclassProc(h, m, w, l)
        }
    }
    let (tx, rx) = async_channel::bounded(1);
    let ptr = Box::into_raw(Box::new(tx));
    if unsafe { SetWindowSubclass(hwnd, Some(changed), 1, ptr as usize) } == 0 {
        unsafe {
            drop(Box::from_raw(ptr));
        }
        ensure!(false, "Cannot observe Windows contrast changes");
    }
    Ok(rx)
}
