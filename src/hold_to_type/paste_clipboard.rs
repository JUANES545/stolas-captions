//! Temporary clipboard transaction for the explicit browser paste command only.
use anyhow::{Context, Result, bail, ensure};
use std::{
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::System::Ole::{
    CF_BITMAP, CF_DIB, CF_DIBV5, CF_HDROP, CF_LOCALE, CF_OEMTEXT, CF_TEXT, CF_UNICODETEXT,
};
use windows_sys::Win32::{
    Foundation::{GetLastError, GlobalFree, HANDLE, HWND, SetLastError},
    Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW},
    System::{DataExchange::*, Memory::*},
    UI::WindowsAndMessaging::*,
};

struct Owner(HWND);
impl Owner {
    fn new() -> Result<Self> {
        let class: Vec<_> = "STATIC\0".encode_utf16().collect();
        let h = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        ensure!(!h.is_null(), "Cannot create clipboard owner.");
        Ok(Self(h))
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

struct Lock;
impl Lock {
    fn open(owner: HWND) -> Result<Self> {
        let end = Instant::now() + Duration::from_millis(450);
        loop {
            if unsafe { OpenClipboard(owner) } != 0 {
                return Ok(Self);
            }
            ensure!(Instant::now() < end, "Clipboard is busy.");
            thread::sleep(Duration::from_millis(10));
        }
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

struct Data {
    format: u32,
    handle: HANDLE,
}
impl Data {
    fn copy(format: u32, bytes: &[u8]) -> Result<Self> {
        let allocation = Self {
            format,
            handle: unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len()) },
        };
        ensure!(
            !allocation.handle.is_null(),
            "Cannot allocate safe clipboard copy."
        );
        let dst = unsafe { GlobalLock(allocation.handle) };
        ensure!(!dst.is_null(), "Cannot lock clipboard copy.");
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast(), bytes.len());
            GlobalUnlock(allocation.handle);
        }
        Ok(allocation)
    }
    fn publish(&mut self) -> Result<()> {
        ensure!(
            !unsafe { SetClipboardData(self.format, self.handle) }.is_null(),
            "Windows refused clipboard data."
        );
        self.handle = null_mut();
        Ok(())
    }
}
impl Drop for Data {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                if self.format == u32::from(CF_BITMAP.0) {
                    DeleteObject(self.handle);
                } else {
                    GlobalFree(self.handle);
                }
            }
        }
    }
}

fn registered(name: &str) -> Result<u32> {
    let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
    let id = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
    ensure!(id != 0, "Cannot register clipboard privacy format.");
    Ok(id)
}
fn supported(format: u32) -> bool {
    if [
        CF_TEXT,
        CF_OEMTEXT,
        CF_UNICODETEXT,
        CF_LOCALE,
        CF_DIB,
        CF_DIBV5,
        CF_HDROP,
    ]
    .iter()
    .any(|f| u32::from(f.0) == format)
    {
        return true;
    }
    let mut name = [0u16; 256];
    let n = unsafe { GetClipboardFormatNameW(format, name.as_mut_ptr(), name.len() as i32) };
    n > 0
        && matches!(
            String::from_utf16_lossy(&name[..n as usize]).as_str(),
            "HTML Format"
                | "Rich Text Format"
                | "PNG"
                | "image/png"
                | "Preferred DropEffect"
                | "CanIncludeInClipboardHistory"
                | "CanUploadToCloudClipboard"
                | "ExcludeClipboardContentFromMonitorProcessing"
        )
}
const BACKUP_LIMIT: usize = 128 * 1024 * 1024;
fn charge(total: &mut usize, bytes: usize) -> Result<()> {
    *total = total
        .checked_add(bytes)
        .context("Clipboard is too large.")?;
    ensure!(
        bytes != 0 && *total <= BACKUP_LIMIT,
        "Clipboard item is unreadable or the backup exceeds 128 MiB."
    );
    Ok(())
}
fn snapshot(_lock: &Lock) -> Result<Vec<Data>> {
    let mut formats = Vec::new();
    let mut format = 0;
    loop {
        unsafe {
            SetLastError(0);
            format = EnumClipboardFormats(format);
        }
        if format == 0 {
            ensure!(
                unsafe { GetLastError() } == 0,
                "Cannot enumerate all clipboard formats."
            );
            break;
        }
        ensure!(
            format == u32::from(CF_BITMAP.0) || supported(format),
            "Clipboard contains a format that cannot be safely restored. Nothing was pasted."
        );
        formats.push(format);
    }
    let mut out = Vec::new();
    let mut total = 0usize;
    for format in formats {
        let src = unsafe { GetClipboardData(format) };
        ensure!(
            !src.is_null(),
            "Clipboard data unavailable. Nothing was replaced."
        );
        if format == u32::from(CF_BITMAP.0) {
            // Enumeration includes synthesized formats; order alone cannot distinguish
            // a synthesized bitmap from a separate explicit bitmap next to a DIB.
            let mut info = BITMAP::default();
            let size = size_of::<BITMAP>() as i32;
            ensure!(
                unsafe { GetObjectW(src, size, (&raw mut info).cast()) } == size,
                "Cannot verify bitmap size."
            );
            let bytes = usize::try_from(info.bmWidthBytes)?
                .checked_mul(info.bmHeight.unsigned_abs() as usize)
                .and_then(|b| b.checked_mul(usize::from(info.bmPlanes)))
                .context("Bitmap too large.")?;
            charge(&mut total, bytes)?;
            let copy = unsafe {
                windows::Win32::System::Ole::OleDuplicateData(
                    windows::Win32::Foundation::HANDLE(src),
                    CF_BITMAP,
                    windows::Win32::System::Memory::GMEM_MOVEABLE,
                )
            }
            .0;
            ensure!(
                !copy.is_null() && copy != src,
                "Cannot preserve clipboard bitmap."
            );
            out.push(Data {
                format,
                handle: copy,
            });
            continue;
        }
        let len = unsafe { GlobalSize(src) };
        charge(&mut total, len)?;
        let ptr = unsafe { GlobalLock(src) };
        ensure!(!ptr.is_null(), "Cannot preserve clipboard data.");
        let copy = Data::copy(format, unsafe {
            std::slice::from_raw_parts(ptr.cast::<u8>(), len)
        });
        unsafe {
            GlobalUnlock(src);
        }
        out.push(copy?);
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    owner: HWND,
    sequence: u32,
}
fn stamp(_lock: &Lock) -> Stamp {
    unsafe {
        Stamp {
            owner: GetClipboardOwner(),
            sequence: GetClipboardSequenceNumber(),
        }
    }
}
fn empty(_lock: &Lock) -> Result<()> {
    ensure!(unsafe { EmptyClipboard() } != 0, "Cannot empty clipboard.");
    Ok(())
}
fn restore_if_owned(
    staged: Stamp,
    current: Stamp,
    restore: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if current == staged { restore() } else { Ok(()) }
}

pub(super) struct Transaction {
    owner: Owner,
    staged: Stamp,
    saved: Vec<Data>,
    pending: bool,
}
impl Transaction {
    pub fn begin(text: &str) -> Result<Self> {
        let owner = Owner::new()?;
        let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let bytes = unsafe {
            std::slice::from_raw_parts(text.as_ptr().cast(), std::mem::size_of_val(text.as_slice()))
        };
        let mut temporary = vec![
            Data::copy(
                registered("ExcludeClipboardContentFromMonitorProcessing")?,
                &0u32.to_le_bytes(),
            )?,
            Data::copy(
                registered("CanIncludeInClipboardHistory")?,
                &0u32.to_le_bytes(),
            )?,
            Data::copy(
                registered("CanUploadToCloudClipboard")?,
                &0u32.to_le_bytes(),
            )?,
            Data::copy(u32::from(CF_UNICODETEXT.0), bytes)?,
        ];
        let lock = Lock::open(owner.0)?;
        let initial = stamp(&lock);
        ensure!(
            initial.sequence != 0 || unsafe { CountClipboardFormats() } == 0,
            "Cannot verify clipboard sequence."
        );
        let mut saved = snapshot(&lock)?;
        ensure!(
            stamp(&lock) == initial,
            "Clipboard changed while preparing. Nothing was replaced."
        );
        empty(&lock)?;
        for item in &mut temporary {
            if let Err(e) = item.publish() {
                Self::put_back(&lock, &mut saved)
                    .context("Clipboard staging and restoration both failed.")?;
                return Err(e);
            }
        }
        let staged = stamp(&lock);
        if staged.owner != owner.0 || staged.sequence == 0 {
            Self::put_back(&lock, &mut saved)?;
            bail!("Cannot verify temporary clipboard ownership.");
        }
        let mut tx = Self {
            owner,
            staged,
            saved,
            pending: true,
        };
        drop(lock);
        // Closing after the write may synthesize text aliases and advance the sequence.
        // Each transaction has its own HWND. A second copy, even of identical bytes,
        // transfers ownership away from that HWND.
        let sequence = unsafe { GetClipboardSequenceNumber() };
        ensure!(sequence != 0, "Cannot verify temporary clipboard sequence.");
        tx.staged.sequence = sequence;
        let lock = Lock::open(tx.owner.0)?;
        let closed = stamp(&lock);
        if closed != tx.staged {
            tx.pending = false;
            bail!("Clipboard changed before paste. The new contents were left alone.")
        }
        Ok(tx)
    }
    pub fn current(&self) -> Result<bool> {
        // Do not wait between final caret validation and dispatch.
        ensure!(
            unsafe { OpenClipboard(self.owner.0) } != 0,
            "Clipboard became busy before paste."
        );
        let lock = Lock;
        Ok(stamp(&lock) == self.staged)
    }
    fn put_back(lock: &Lock, saved: &mut [Data]) -> Result<()> {
        empty(lock)?;
        let mut failed = false;
        for item in saved {
            if item.publish().is_err() {
                failed = true;
            }
        }
        ensure!(!failed, "Windows could not restore all clipboard formats.");
        Ok(())
    }
    fn restore(&mut self) -> Result<()> {
        if !self.pending {
            return Ok(());
        }
        let lock = Lock::open(self.owner.0)
            .context("Could not restore the clipboard: another application holds it.")?;
        // Once publication starts some handles may already belong to Windows.
        self.pending = false;
        restore_if_owned(self.staged, stamp(&lock), || {
            Self::put_back(&lock, &mut self.saved)
        })
    }
    pub fn finish(mut self) -> Result<()> {
        self.restore()
    }
}
impl Drop for Transaction {
    fn drop(&mut self) {
        if self.pending {
            let _ = self.restore();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn image_and_rich_format_backups_share_one_limit_before_replacement() {
        let mut total = 0;
        assert!(charge(&mut total, BACKUP_LIMIT - 20).is_ok());
        assert!(charge(&mut total, 20).is_ok());
        assert!(charge(&mut total, 1).is_err());
    }
    #[test]
    fn restore_never_empties_a_new_copy_even_when_its_bytes_are_identical() {
        let old = Stamp {
            owner: std::ptr::dangling_mut(),
            sequence: 8,
        };
        for current in [
            Stamp { sequence: 9, ..old },
            Stamp {
                owner: null_mut(),
                ..old
            },
        ] {
            restore_if_owned(old, current, || panic!("must not clear or republish")).unwrap();
        }
        let mut cleared = false;
        restore_if_owned(old, old, || {
            cleared = true;
            Ok(())
        })
        .unwrap();
        assert!(cleared, "previously empty clipboard must also be restored");
    }
}
