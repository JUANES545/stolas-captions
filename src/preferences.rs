use anyhow::{Result, ensure};
use std::{fs, io::ErrorKind, path::PathBuf};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, SetLastError},
    UI::WindowsAndMessaging::*,
};
pub const SAVE_TIMER: usize = 734;
use crate::engine::Language;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Spoken {
    #[default]
    Auto,
    Spanish,
    English,
}
impl Spoken {
    pub fn fixed(self) -> Option<Language> {
        match self {
            Self::Auto => None,
            Self::Spanish => Some(Language::Spanish),
            Self::English => Some(Language::English),
        }
    }
    pub fn label(self) -> &'static str {
        self.fixed().map_or("Auto", Language::label)
    }
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Spanish,
            Self::Spanish => Self::English,
            Self::English => Self::Auto,
        }
    }
    pub fn load() -> Result<Self> {
        let raw = match fs::read_to_string(path()?.with_file_name("spoken-language.txt")) {
            Ok(s) => s,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::Auto),
            Err(e) => return Err(e.into()),
        };
        match raw.trim() {
            "Auto" => Ok(Self::Auto),
            "Spanish" => Ok(Self::Spanish),
            "English" => Ok(Self::English),
            _ => anyhow::bail!("Invalid saved spoken language"),
        }
    }
    pub fn save(self) -> Result<()> {
        save_value(path()?.with_file_name("spoken-language.txt"), self.label())
    }
}
fn path() -> Result<PathBuf> {
    Ok(crate::profile::directory()?.join("main-opacity.txt"))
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
    save_value(path()?, &n.to_string())
}
pub(crate) fn save_value(file: PathBuf, value: &str) -> Result<()> {
    fs::create_dir_all(file.parent().unwrap())?;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, value)?;
    fs::rename(tmp, file)?;
    Ok(())
}
pub fn sound_enabled() -> Result<bool> {
    match fs::read_to_string(crate::profile::directory()?.join("shortcut-sounds.txt")) {
        Ok(v) => Ok(v.trim().parse()?),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
    }
}
pub fn phrase_start() -> Result<bool> {
    match fs::read_to_string(crate::profile::directory()?.join("phrase-start.txt")) {
        Ok(v) => Ok(v.trim().parse()?),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
pub fn save_phrase_start(value: bool) -> Result<()> {
    save_value(
        crate::profile::directory()?.join("phrase-start.txt"),
        if value { "true" } else { "false" },
    )
}
pub fn save_sound(enabled: bool) -> Result<()> {
    save_value(
        crate::profile::directory()?.join("shortcut-sounds.txt"),
        if enabled { "true" } else { "false" },
    )
}
pub fn save_source(source: &crate::targets::AudioSource) -> Result<()> {
    save_value(
        crate::profile::directory()?.join("shortcut-source.txt"),
        &source.identity(),
    )
}
pub fn load_source() -> Result<Option<crate::targets::AudioSource>> {
    match fs::read_to_string(crate::profile::directory()?.join("shortcut-source.txt")) {
        Ok(v) => crate::targets::AudioSource::restore(v.trim()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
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
