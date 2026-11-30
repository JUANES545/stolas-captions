use anyhow::{Context, Result, ensure};
use std::{fs, io::ErrorKind, path::PathBuf};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, SetLastError},
    UI::WindowsAndMessaging::*,
};
pub const SAVE_TIMER: usize = 734;
fn path() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LocalAppData unavailable")?)
            .join("WindowTranscriber")
            .join("main-opacity.txt"),
    )
}
pub fn load() -> Result<u8> {
    let raw = match fs::read_to_string(path()?) {
        Ok(raw) => raw,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(100),
        Err(e) => return Err(e.into()),
    };
    let n = raw.trim().parse::<u8>()?;
    ensure!((70..=100).contains(&n), "expected 70–100 percent");
    Ok(n)
}
pub fn save(n: u8) -> Result<()> {
    let file = path()?;
    fs::create_dir_all(file.parent().unwrap())?;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, n.to_string())?;
    fs::rename(tmp, file)?;
    Ok(())
}
pub fn apply(win: HWND, n: u8) -> Result<()> {
    ensure!((70..=100).contains(&n), "opacity outside readable range");
    unsafe {
        let old = GetWindowLongW(win, GWL_EXSTYLE) as u32;
        let new = if n == 100 {
            old & !WS_EX_LAYERED
        } else {
            old | WS_EX_LAYERED
        };
        if old != new {
            SetLastError(0);
            ensure!(
                SetWindowLongW(win, GWL_EXSTYLE, new as i32) != 0 || GetLastError() == 0,
                "{}",
                std::io::Error::last_os_error()
            );
        }
        if n != 100
            && SetLayeredWindowAttributes(
                win,
                0,
                ((u16::from(n) * 255 + 50) / 100) as u8,
                LWA_ALPHA,
            ) == 0
        {
            let err = std::io::Error::last_os_error();
            if new != old {
                SetWindowLongW(win, GWL_EXSTYLE, old as i32);
            }
            return Err(err.into());
        }
        Ok(())
    }
}
