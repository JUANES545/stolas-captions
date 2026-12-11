use crate::{
    appearance_settings::hwnd,
    floating_captions::{CaptionStyle, FloatingCaptions},
    transcript::Transcript,
};
use anyhow::{Context as _, Result, ensure};
use gpui_kit::*;
use std::{rc::Rc, sync::Arc};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{HiDpi::GetDpiForWindow, Shell::*, WindowsAndMessaging::*},
};

unsafe extern "system" fn behavior(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        match m {
            WM_MOUSEACTIVATE => MA_NOACTIVATE as _,
            WM_NCHITTEST => {
                if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0 {
                    HTTRANSPARENT as _
                } else {
                    HTCAPTION as _
                }
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(h, Some(behavior), id);
                DefSubclassProc(h, m, w, l)
            }
            _ => DefSubclassProc(h, m, w, l),
        }
    }
}
pub fn through(window: &Window, on: bool) -> Result<()> {
    let h = hwnd(window)?;
    unsafe {
        let before = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        if style & (WS_CAPTION | WS_THICKFRAME) != 0 {
            SetLastError(0);
            ensure!(
                SetWindowLongW(
                    h,
                    GWL_STYLE,
                    ((style & !(WS_CAPTION | WS_THICKFRAME)) | WS_POPUP) as i32
                ) != 0
                    || GetLastError() == 0,
                "Cannot remove popup decorations"
            );
        }
        let required = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let target = (if on {
            before | required | WS_EX_TRANSPARENT | WS_EX_LAYERED
        } else {
            (before | required) & !(WS_EX_TRANSPARENT | WS_EX_LAYERED)
        }) & !WS_EX_WINDOWEDGE;
        SetLastError(0);
        ensure!(
            SetWindowLongW(h, GWL_EXSTYLE, target as i32) != 0 || GetLastError() == 0,
            "Cannot set popup styles"
        );
        let result = (|| -> Result<()> {
            if on {
                ensure!(
                    SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA) != 0,
                    "Cannot configure popup transparency"
                );
            }
            ensure!(
                SetWindowPos(
                    h,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED
                ) != 0,
                "Cannot apply popup styles"
            );
            let actual = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            ensure!(
                actual & required == required && (actual & WS_EX_TRANSPARENT != 0) == on,
                "Popup style verification failed"
            );
            Ok(())
        })();
        if result.is_err() {
            SetWindowLongW(h, GWL_EXSTYLE, before as i32);
        }
        result
    }
}
pub fn reveal(window: &Window, anchor: HWND, height: i32, on: bool) -> Result<()> {
    let h = hwnd(window)?;
    unsafe {
        ensure!(
            IsWindow(anchor) != 0 && IsWindowVisible(h) == 0,
            "Popup unexpectedly visible before setup"
        );
        ensure!(
            SetWindowSubclass(h, Some(behavior), 1, 0) != 0,
            "Cannot install popup behavior"
        );
        through(window, on)?;
        let mut m = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        ensure!(
            GetMonitorInfoW(MonitorFromWindow(anchor, MONITOR_DEFAULTTONEAREST), &mut m) != 0,
            "Cannot locate popup monitor"
        );
        let r = m.rcWork;
        let scale = GetDpiForWindow(anchor).max(96) as f32 / 96.;
        let w = ((744. * scale).round() as i32).min(r.right - r.left);
        let hgt = ((height as f32 * scale).round() as i32).min(r.bottom - r.top);
        ensure!(
            SetWindowPos(
                h,
                HWND_TOPMOST,
                r.left + (r.right - r.left - w) / 2,
                (r.bottom - hgt - (32. * scale) as i32).max(r.top),
                w,
                hgt,
                SWP_NOACTIVATE | SWP_SHOWWINDOW
            ) != 0,
            "Cannot show popup without activation"
        );
        ensure!(IsWindowVisible(h) != 0, "Popup did not appear");
        Ok(())
    }
}
fn resize_height(window: &Window, dip: i32) -> Result<()> {
    let hwnd = hwnd(window)?;
    unsafe {
        let mut r = RECT::default();
        let mut m = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        ensure!(
            GetWindowRect(hwnd, &mut r) != 0
                && GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut m) != 0,
            "Cannot measure caption monitor"
        );
        let work = m.rcWork;
        let height = ((i64::from(dip) * i64::from(GetDpiForWindow(hwnd).max(96)) + 48) / 96) as i32;
        let h = height.min(work.bottom - work.top);
        let w = (r.right - r.left).min(work.right - work.left);
        ensure!(
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                r.left.clamp(work.left, work.right - w),
                (r.bottom - h).clamp(work.top, work.bottom - h),
                w,
                h,
                SWP_NOACTIVATE
            ) != 0,
            "Cannot resize captions without activation"
        );
        Ok(())
    }
}

pub struct Overlay {
    model: Rc<FloatingCaptions>,
    _owner: Subscription,
    _closed: Subscription,
    image: Option<Arc<RenderImage>>,
    key: Option<(
        String,
        CaptionStyle,
        bool,
        u8,
        i32,
        i32,
        i32,
        bool,
        u32,
        u32,
    )>,
    height: i32,
}
pub fn reveal_badge(window: &Window, field: isize, position: Option<(u16, u16)>) -> Result<()> {
    let hwnd = hwnd(window)?;
    let field = field as HWND;
    unsafe {
        ensure!(
            IsWindow(field) != 0 && IsWindowVisible(hwnd) == 0,
            "Invalid badge anchor or initial visibility"
        );
        ensure!(
            SetWindowSubclass(hwnd, Some(behavior), 1, 0) != 0,
            "Cannot bind badge behavior"
        );
        through(window, true)?;
        let mut m = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        ensure!(
            GetMonitorInfoW(MonitorFromWindow(field, MONITOR_DEFAULTTONEAREST), &mut m) != 0,
            "Cannot locate badge monitor"
        );
        let r = crate::hold_to_type::indicator::placement(
            m.rcWork,
            position,
            GetDpiForWindow(field).max(96) as i32,
        );
        ensure!(
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW
            ) != 0,
            "Cannot show dictation indicator"
        );
        Ok(())
    }
}
impl Overlay {
    pub fn new(
        model: Rc<FloatingCaptions>,
        owner: &Entity<Transcript>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let watch = cx.observe(owner, |_, _, cx| cx.notify());
        let handle = window.window_handle();
        let closed = cx.observe_release(owner, move |_, _, cx| {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, w, _| w.remove_window());
            })
        });
        let height = model.snapshot_height();
        Self {
            model,
            _owner: watch,
            _closed: closed,
            image: None,
            key: None,
            height,
        }
    }
}
impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.model.snapshot_name();
        let size = window.viewport_size();
        let scale = window.scale_factor();
        let (w, h, dpi) = (
            (f32::from(size.width) * scale).round() as i32,
            (f32::from(size.height) * scale).round() as i32,
            (96. * scale).round() as i32,
        );
        let (style, lines) = self.model.snapshot_style();
        let desired = self.model.snapshot_height();
        if self.height != desired {
            self.height = desired;
            if let Err(e) = resize_height(window, desired) {
                return div().child(e.to_string()).into_any_element();
            }
            window.bounds_changed(cx);
        }
        let key = (
            name.clone(),
            style,
            self.model.is_click_through(),
            lines,
            w,
            h,
            dpi,
            crate::appearance_settings::high_contrast(),
            unsafe { GetSysColor(COLOR_WINDOW) },
            unsafe { GetSysColor(COLOR_WINDOWTEXT) },
        );
        if self.key.as_ref() != Some(&key) && w > 0 && h > 0 {
            let result = self
                .model
                .snapshot_bgra(w, h, dpi, key.7)
                .and_then(|bytes| {
                    let buf = image::RgbaImage::from_raw(w as _, h as _, bytes)
                        .context("Invalid caption image geometry")?;
                    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
                });
            if let Some(old) = self.image.take() {
                cx.drop_image(old, Some(window));
            }
            match result {
                Ok(image) => self.image = Some(image),
                Err(e) => {
                    return div()
                        .child(format!("Cannot paint captions: {e}"))
                        .into_any_element();
                }
            }
            window.set_window_title(&name);
            self.key = Some(key);
        }
        let mut root = div()
            .id("live-caption")
            .size_full()
            .role(accesskit::Role::Paragraph)
            .aria_label(name);
        if let Some(image) = &self.image {
            root = root.child(img(image.clone()).size_full());
        }
        root.into_any_element()
    }
}
