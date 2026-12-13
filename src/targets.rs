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
    disambiguate: bool,
}

#[derive(Clone)]
pub enum AudioSource {
    Window(Target),
    EntirePc,
}

impl AudioSource {
    pub fn identity(&self) -> String {
        match self {
            Self::EntirePc => "pc".into(),
            Self::Window(t) => format!("window {} {} {}", t.pid, t.created, t.window),
        }
    }
    pub fn restore(id: &str) -> Result<Option<Self>> {
        if id == "pc" {
            return Ok(Some(Self::EntirePc));
        }
        let fields: Vec<_> = id.split_whitespace().collect();
        let ["window", pid, birth, window] = fields.as_slice() else {
            anyhow::bail!("Invalid saved audio source");
        };
        let mut t = Target {
            pid: pid.parse()?,
            created: birth.parse()?,
            window: window.parse()?,
            title: String::new(),
            disambiguate: true,
        };
        let allowed = allowed_pids()?;
        if t.pid == 0
            || t.pid == std::process::id()
            || (!allowed.is_empty() && !allowed.contains(&t.pid))
            || t.open().is_err()
            || unsafe { IsWindowVisible(t.hwnd()) } == 0
        {
            return Ok(None);
        }
        let mut title = [0u16; 512];
        let n = unsafe { GetWindowTextW(t.hwnd(), title.as_mut_ptr(), title.len() as i32) };
        if n == 0 {
            return Ok(None);
        }
        t.title = String::from_utf16_lossy(&title[..n as usize]);
        Ok(Some(Self::Window(t)))
    }
    pub fn loopback_tree(&self) -> (u32, bool) {
        match self {
            Self::Window(target) => (target.pid, true),
            // WASAPI exclusion is independent of the playback endpoint. This
            // app's own process tree (including shortcut sounds) is excluded.
            Self::EntirePc => (std::process::id(), false),
        }
    }

    pub fn open_window(&self) -> Result<Option<OwnedHandle>> {
        match self {
            Self::Window(target) => target.open().map(Some),
            Self::EntirePc => Ok(None),
        }
    }

    pub fn window_present(&self) -> bool {
        match self {
            Self::Window(t) => t.same_process_window(),
            Self::EntirePc => true,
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
        if self.disambiguate {
            write!(f, "PID {} · #{:X} · ", self.pid, self.window)?;
        }
        f.write_str(&self.title)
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
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn same_window(&self, other: &Self) -> bool {
        (self.pid, self.created, self.window) == (other.pid, other.created, other.window)
    }
    pub fn hwnd(&self) -> HWND {
        self.window as HWND
    }
    fn same_process_window(&self) -> bool {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(self.hwnd(), &mut pid) != 0 && pid == self.pid }
    }
    pub fn open(&self) -> Result<OwnedHandle> {
        let (handle, birth) = process(self.pid)?;
        ensure!(
            self.same_process_window() && birth == self.created && !exited(&handle)?,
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

fn allowed_pids() -> Result<Vec<u32>> {
    // A caller may restrict its own chooser, e.g. for a controlled presentation.
    // Filter before querying titles or opening processes; malformed filters fail closed.
    std::env::args()
        .filter_map(|s| s.strip_prefix("--window-pid=").map(str::to_owned))
        .map(|s| Ok(s.parse::<u32>()?))
        .collect()
}
pub fn list() -> Result<Vec<Target>> {
    let allowed = allowed_pids()?;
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
                    disambiguate: false,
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
    state
        .items
        .sort_by(|a, b| (&a.title, a.pid, a.window).cmp(&(&b.title, b.pid, b.window)));
    for group in state.items.chunk_by_mut(|a, b| a.title == b.title) {
        if group.len() > 1 {
            for target in group {
                target.disambiguate = true;
            }
        }
    }
    Ok(state.items)
}
