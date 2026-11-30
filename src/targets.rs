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

#[derive(Clone)]
pub enum AudioSource {
    Window(Target),
    EntirePc,
}

impl AudioSource {
    pub fn loopback_tree(&self) -> (u32, bool) {
        match self {
            Self::Window(target) => (target.pid, true),
            // WASAPI exclusion is independent of the playback endpoint. This
            // app does not render audio; exclude its own process tree.
            Self::EntirePc => (std::process::id(), false),
        }
    }

    pub fn open_window(&self) -> Result<Option<OwnedHandle>> {
        match self {
            Self::Window(target) => target.open().map(Some),
            Self::EntirePc => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_never_falls_back_to_the_system_mix() {
        let target = AudioSource::Window(Target {
            pid: 0,
            ..Default::default()
        });
        assert_eq!(target.loopback_tree(), (0, true));
        assert!(target.open_window().is_err());
        assert_eq!(
            AudioSource::EntirePc.loopback_tree(),
            (std::process::id(), false)
        );
        assert!(AudioSource::EntirePc.open_window().unwrap().is_none());
    }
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
    pub fn hwnd(&self) -> HWND {
        self.window as HWND
    }
    pub fn title(&self) -> &str {
        &self.title
    }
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
    // A caller may restrict its own chooser, e.g. for a controlled presentation.
    // Filter before querying titles or opening processes; malformed filters fail closed.
    let allowed = std::env::args()
        .filter_map(|s| s.strip_prefix("--window-pid=").map(str::to_owned))
        .map(|s| s.parse::<u32>())
        .collect::<Result<Vec<_>, _>>()?;
    struct Enumeration {
        allowed: Vec<u32>,
        items: Vec<Target>,
    }
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> i32 {
        unsafe {
            let state = &mut *(data as *mut Enumeration);
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            if pid == 0
                || pid == std::process::id()
                || IsWindowVisible(window) == 0
                || (!state.allowed.is_empty() && !state.allowed.contains(&pid))
            {
                return 1;
            }
            let mut title = [0; 512];
            let n = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
            if n > 0
                && let Ok((_, created)) = process(pid)
            {
                state.items.push(Target {
                    window: window as isize,
                    pid,
                    created,
                    title: String::from_utf16_lossy(&title[..n as usize]),
                });
            }
        }
        1
    }
    let mut state = Enumeration {
        allowed,
        items: Vec::new(),
    };
    ensure!(
        unsafe { EnumWindows(Some(visit), (&raw mut state) as LPARAM) } != 0,
        "Cannot enumerate windows: {}",
        std::io::Error::last_os_error()
    );
    state.items.sort_by(|a, b| a.title.cmp(&b.title));
    Ok(state.items)
}
