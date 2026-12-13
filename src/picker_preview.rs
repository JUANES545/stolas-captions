use crate::targets::Target;
use windows_sys::Win32::{
    Foundation::{HWND, RECT, SIZE},
    Graphics::Dwm::*,
    UI::WindowsAndMessaging::*,
};

pub(crate) struct Thumbnail(isize);
impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            let _result = DwmUnregisterThumbnail(self.0);
            #[cfg(feature = "fixtures")]
            if let Some(path) = std::env::var_os("STOLAS_FIXTURE_DWM") {
                use std::io::Write;
                let mut file = std::fs::OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(std::path::Path::new(&path).with_extension("released"))
                    .expect("private thumbnail receipt");
                writeln!(file, "{_result}").expect("private thumbnail release");
            }
        }
    }
}

pub(crate) fn fit(r: RECT, s: SIZE) -> Option<RECT> {
    let (w, h) = (i64::from(r.right - r.left), i64::from(r.bottom - r.top));
    if w < 1 || h < 1 || s.cx < 1 || s.cy < 1 {
        return None;
    }
    let (sw, sh) = (i64::from(s.cx), i64::from(s.cy));
    let (iw, ih) = if w * sh <= h * sw {
        (w, w * sh / sw)
    } else {
        (h * sw / sh, h)
    };
    let x = r.left + (w - iw) as i32 / 2;
    let y = r.top + (h - ih) as i32 / 2;
    Some(RECT {
        left: x,
        top: y,
        right: x + iw as i32,
        bottom: y + ih as i32,
    })
}

pub(crate) fn shape(t: &Target) -> Option<(i32, i32)> {
    let h = t.hwnd();
    unsafe {
        let mut affinity = 0;
        let mut r = RECT::default();
        let mut cloaked = 0u32;
        if IsWindowVisible(h) == 0
            || IsIconic(h) != 0
            || GetWindowRect(h, &mut r) == 0
            || (GetWindowDisplayAffinity(h, &mut affinity) != 0 && affinity != 0)
            || (DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4) >= 0
                && cloaked != 0)
        {
            return None;
        }
        Some((r.right - r.left, r.bottom - r.top))
    }
}

pub(crate) unsafe fn register(dest: HWND, source: HWND, r: RECT) -> Option<Thumbnail> {
    unsafe {
        let mut h = 0;
        if DwmRegisterThumbnail(dest, source, &mut h) < 0 {
            return None;
        }
        let th = Thumbnail(h);
        let mut size = SIZE::default();
        if DwmQueryThumbnailSourceSize(h, &mut size) < 0 {
            return None;
        }
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
            rcDestination: fit(r, size)?,
            fVisible: 1,
            ..Default::default()
        };
        (DwmUpdateThumbnailProperties(h, &props) >= 0).then_some(th)
    }
}
