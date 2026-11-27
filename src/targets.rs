use anyhow::{Context, Result, ensure};
use std::{
    fmt,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use windows_sys::Win32::{
    Foundation::{FILETIME, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        WaitForSingleObject,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    },
};

#[derive(Clone, Default)]
pub struct Target {
    window: isize,
    pub pid: u32,
    created: u64,
    title: String,
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (PID {})", self.title, self.pid)
    }
}

fn process(pid: u32) -> Result<(OwnedHandle, u64)> {
    unsafe {
        let raw = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        );
        ensure!(
            !raw.is_null(),
            "Cannot access the selected process: {}",
            std::io::Error::last_os_error()
        );
        let handle = OwnedHandle::from_raw_handle(raw);
        let (mut created, mut exit, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        ensure!(
            GetProcessTimes(raw, &mut created, &mut exit, &mut kernel, &mut user) != 0,
            "Cannot identify the selected process: {}",
            std::io::Error::last_os_error()
        );
        Ok((
            handle,
            (created.dwHighDateTime as u64) << 32 | created.dwLowDateTime as u64,
        ))
    }
}

impl Target {
    pub fn open(&self) -> Result<OwnedHandle> {
        let (handle, birth) = process(self.pid)?;
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(self.window as HWND, &mut pid) };
        ensure!(
            pid == self.pid && birth == self.created && !exited(&handle)?,
            "The selected window closed or changed process. Refresh the list."
        );
        Ok(handle)
    }
}

pub fn exited(handle: &OwnedHandle) -> Result<bool> {
    match unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(std::io::Error::last_os_error()).context("Cannot check selected process"),
    }
}

pub fn list() -> Result<Vec<Target>> {
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> i32 {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            if pid == 0 || pid == std::process::id() || IsWindowVisible(window) == 0 {
                return 1;
            }
            let mut title = [0; 512];
            let n = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
            if n > 0
                && let Ok((_, created)) = process(pid)
            {
                (*(data as *mut Vec<Target>)).push(Target {
                    window: window as isize,
                    pid,
                    created,
                    title: String::from_utf16_lossy(&title[..n as usize]),
                });
            }
        }
        1
    }
    let mut items: Vec<Target> = Vec::new();
    ensure!(
        unsafe { EnumWindows(Some(visit), (&mut items as *mut Vec<Target>) as LPARAM) } != 0,
        "Cannot enumerate windows: {}",
        std::io::Error::last_os_error()
    );
    items.sort_by(|a, b| a.title.cmp(&b.title));
    Ok(items)
}
