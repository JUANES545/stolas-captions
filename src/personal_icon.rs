use anyhow::{Context, Result, bail, ensure};
use std::{
    cell::RefCell,
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows::Win32::{
    Graphics::Imaging::*,
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    UI::Shell::SHCreateMemStream,
};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::*,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

const LIMIT: u64 = 4 * 1024 * 1024;
struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            DestroyIcon(self.0);
        }
    }
}
#[derive(Default)]
pub struct PersonalIcon {
    icons: RefCell<Option<[Icon; 2]>>,
}

fn destination() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LocalAppData unavailable")?)
            .join("WindowTranscriber")
            .join("personal-icon.bin"),
    )
}
fn read(file: fs::File) -> Result<Vec<u8>> {
    let m = file.metadata()?;
    ensure!(
        m.is_file() && m.len() <= LIMIT,
        "Choose a PNG or ICO file up to 4 MiB."
    );
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= LIMIT,
        "The selected file is too large."
    );
    Ok(bytes)
}
fn decode(bytes: &[u8], dpi: u32) -> Result<[Icon; 2]> {
    let clsid = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        &CLSID_WICPngDecoder
    } else if bytes.starts_with(&[0, 0, 1, 0]) {
        &CLSID_WICIcoDecoder
    } else {
        bail!("Choose a valid PNG or ICO image.")
    };
    unsafe {
        let decoder: IWICBitmapDecoder = CoCreateInstance(clsid, None, CLSCTX_INPROC_SERVER)?;
        let stream = SHCreateMemStream(Some(bytes)).context("Cannot open the local image")?;
        decoder.Initialize(&stream, WICDecodeMetadataCacheOnDemand)?;
        let n = decoder.GetFrameCount()?;
        ensure!((1..=64).contains(&n), "Unsupported icon frame count.");
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let mut frames = Vec::new();
        for i in 0..n {
            let frame = decoder.GetFrame(i)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            ensure!(
                (1..=2048).contains(&w) && (1..=2048).contains(&h),
                "Image dimensions must be at most 2048 × 2048."
            );
            frames.push((frame, w, h));
        }
        let make = |side: u32| -> Result<Icon> {
            let side = ((side * dpi + 48) / 96).clamp(16, 256);
            let (frame, w, h) = frames
                .iter()
                .min_by_key(|(_, w, h)| {
                    let s = (*w).max(*h);
                    (s < side, s.abs_diff(side))
                })
                .unwrap();
            let max = (*w).max(*h);
            let ww = (*w * side / max).max(1);
            let hh = (*h * side / max).max(1);
            let conv = factory.CreateFormatConverter()?;
            conv.Initialize(
                frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.,
                WICBitmapPaletteTypeCustom,
            )?;
            let scale = factory.CreateBitmapScaler()?;
            scale.Initialize(&conv, ww, hh, WICBitmapInterpolationModeFant)?;
            let mut px = vec![0; (ww * hh * 4) as usize];
            scale.CopyPixels(null(), ww * 4, &mut px)?;
            ensure!(
                px.chunks_exact(4).any(|p| p[3] != 0),
                "The image is fully transparent."
            );
            let mut info = BITMAPINFO::default();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side as i32,
                biHeight: -(side as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let mut bits = null_mut();
            let color =
                CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            ensure!(!color.is_null(), "Cannot allocate icon bitmap.");
            let dest =
                std::slice::from_raw_parts_mut(bits.cast::<u8>(), (side * side * 4) as usize);
            dest.fill(0);
            for (y, row) in px.chunks_exact((ww * 4) as usize).enumerate() {
                let start = (((side - hh) / 2 + y as u32) * side + (side - ww) / 2) * 4;
                dest[start as usize..start as usize + row.len()].copy_from_slice(row);
            }
            let mask_data = vec![0u8; (side.div_ceil(16) * 2 * side) as usize];
            let mask = CreateBitmap(side as i32, side as i32, 1, 1, mask_data.as_ptr().cast());
            let icon = if mask.is_null() {
                null_mut()
            } else {
                let i = CreateIconIndirect(&ICONINFO {
                    fIcon: 1,
                    hbmMask: mask,
                    hbmColor: color,
                    ..Default::default()
                });
                DeleteObject(mask);
                i
            };
            DeleteObject(color);
            ensure!(!icon.is_null(), "Cannot create the window icon.");
            Ok(Icon(icon))
        };
        Ok([make(16)?, make(48)?])
    }
}
impl PersonalIcon {
    pub fn active(&self) -> bool {
        self.icons.borrow().is_some()
    }
    fn apply(&self, win: HWND, icons: Option<[Icon; 2]>) {
        unsafe {
            let d = GetDpiForWindow(win).max(96);
            for (i, (slot, side)) in [(ICON_SMALL, 16), (ICON_BIG, 48)].into_iter().enumerate() {
                let h = icons.as_ref().map(|list| list[i].0).unwrap_or_else(|| {
                    LoadImageW(
                        GetWindowLongPtrW(win, GWLP_HINSTANCE) as _,
                        1usize as _,
                        IMAGE_ICON,
                        ((side * d + 48) / 96) as i32,
                        ((side * d + 48) / 96) as i32,
                        LR_SHARED,
                    ) as _
                });
                SendMessageW(win, WM_SETICON, slot as usize, h as isize);
            }
            self.icons.replace(icons);
            RedrawWindow(
                win,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
            );
        }
    }
    pub fn restore(&self, win: HWND) -> Result<()> {
        let path = destination()?;
        let file = match fs::File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let icons = decode(&read(file)?, unsafe { GetDpiForWindow(win) })?;
        self.apply(win, Some(icons));
        Ok(())
    }
    pub fn import(&self, win: HWND, path: &Path) -> Result<()> {
        let bytes = read(fs::File::open(path)?)?;
        let icons = decode(&bytes, unsafe { GetDpiForWindow(win) })?;
        let file = destination()?;
        fs::create_dir_all(file.parent().unwrap())?;
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        let mut output = fs::File::create_new(&tmp)?;
        let stored = std::io::Write::write_all(&mut output, &bytes);
        drop(output);
        if let Err(e) = stored.and_then(|_| fs::rename(&tmp, file)) {
            match fs::remove_file(&tmp) {
                Ok(()) => return Err(e.into()),
                Err(cleanup) => {
                    return Err(e).context(format!("Cannot clear temporary icon: {cleanup}"));
                }
            }
        }
        self.apply(win, Some(icons));
        Ok(())
    }
    pub fn reset(&self, win: HWND) -> Result<()> {
        match fs::remove_file(destination()?) {
            Ok(()) => (),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        };
        self.apply(win, None);
        Ok(())
    }
}
