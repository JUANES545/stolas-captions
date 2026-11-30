use anyhow::{Context, Result, ensure};
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, POINT, RECT, SIZE, SetLastError},
    Graphics::Gdi::*,
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture},
        WindowsAndMessaging::*,
    },
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn px(value: i32, dpi: i32) -> i32 {
    (value * dpi + 48) / 96
}

#[derive(Default)]
struct State {
    hwnd: Cell<HWND>,
    locked: Cell<bool>,
    points: Cell<i32>,
    lines: Cell<u8>,
    drag: Cell<Option<(i32, i32)>>,
    confirmed: RefCell<String>,
    draft: RefCell<String>,
}

/// UI-thread owned, unowned top-level window: minimizing the main window does not hide it.
#[derive(Default)]
pub struct FloatingCaptions(Box<State>);

impl FloatingCaptions {
    pub fn show(&self, anchor: HWND) -> Result<()> {
        let s = &*self.0;
        if s.hwnd.get().is_null() {
            unsafe {
                ensure!(
                    IsWindow(anchor) != 0,
                    "Missing main window for caption placement."
                );
                let area = work_area(MonitorFromWindow(anchor, MONITOR_DEFAULTTONEAREST))
                    .context("Cannot locate the caption display.")?;
                let name = wide("WindowTranscriber.FloatingCaptions");
                let instance = GetWindowLongPtrW(anchor, GWLP_HINSTANCE) as _;
                let class = WNDCLASSW {
                    lpfnWndProc: Some(procedure),
                    hInstance: instance,
                    lpszClassName: name.as_ptr(),
                    hCursor: LoadCursorW(null_mut(), IDC_SIZEALL),
                    ..Default::default()
                };
                if RegisterClassW(&class) == 0 && GetLastError() != 1410 {
                    return Err(std::io::Error::last_os_error())
                        .context("Cannot register caption window");
                }
                let ex = WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST
                    | WS_EX_LAYERED
                    | if s.locked.get() { WS_EX_TRANSPARENT } else { 0 };
                let hwnd = CreateWindowExW(
                    ex,
                    name.as_ptr(),
                    wide("Floating captions").as_ptr(),
                    WS_POPUP,
                    area.left,
                    area.top,
                    1,
                    1,
                    null_mut(),
                    null_mut(),
                    instance,
                    s as *const State as _,
                );
                ensure!(
                    !hwnd.is_null(),
                    "Cannot create floating captions: {}",
                    std::io::Error::last_os_error()
                );
                if SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0 {
                    let err = std::io::Error::last_os_error();
                    DestroyWindow(hwnd);
                    return Err(err).context("Cannot initialize caption layer");
                }
                s.place(area, None);
            }
        } else {
            s.reposition();
        }
        unsafe {
            ShowWindow(s.hwnd.get(), SW_SHOWNOACTIVATE);
        }
        s.refresh();
        Ok(())
    }

    pub fn hide(&self) {
        if !self.0.hwnd.get().is_null() {
            unsafe {
                ShowWindow(self.0.hwnd.get(), SW_HIDE);
                SetWindowTextW(self.0.hwnd.get(), wide("Floating captions").as_ptr());
            }
        }
    }
    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.0.hwnd.get()) != 0 }
    }
    pub fn is_click_through(&self) -> bool {
        self.0.locked.get()
    }
    pub fn set_click_through(&self, locked: bool) -> Result<()> {
        let hwnd = self.0.hwnd.get();
        if !hwnd.is_null() && locked != self.0.locked.get() {
            unsafe {
                let old = GetWindowLongW(hwnd, GWL_EXSTYLE);
                let mask = WS_EX_TRANSPARENT as i32;
                SetLastError(0);
                let previous = SetWindowLongW(
                    hwnd,
                    GWL_EXSTYLE,
                    if locked { old | mask } else { old & !mask },
                );
                ensure!(
                    previous != 0 || GetLastError() == 0,
                    "Cannot change caption click-through."
                );
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                if SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
                ) == 0
                {
                    SetWindowLongW(hwnd, GWL_EXSTYLE, old);
                    anyhow::bail!("Cannot apply caption click-through.");
                }
            }
        }
        self.0.locked.set(locked);
        Ok(())
    }
    pub fn set_zoom(&self, points: i32) {
        self.0.points.set(points.clamp(12, 36));
        self.0.reposition();
        self.0.refresh();
    }
    pub fn set_lines(&self, lines: u8) {
        self.0.lines.set(lines.clamp(1, 2));
        self.0.reposition();
        self.0.refresh();
    }
    pub fn draft(&self, text: &str) {
        self.0.draft.replace(tail(text));
        self.0.refresh();
    }
    pub fn confirm(&self, text: &str) {
        self.0.draft.borrow_mut().clear();
        self.0.confirmed.replace(tail(text));
        self.0.refresh();
    }
    pub fn clear(&self) {
        self.0.draft.borrow_mut().clear();
        self.0.confirmed.borrow_mut().clear();
        self.0.refresh();
    }
}

impl Drop for FloatingCaptions {
    fn drop(&mut self) {
        let hwnd = self.0.hwnd.get();
        if !hwnd.is_null() {
            unsafe {
                DestroyWindow(hwnd);
            }
        }
    }
}

fn tail(text: &str) -> String {
    let start = text.char_indices().rev().nth(511).map_or(0, |(i, _)| i);
    text[start..]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('\0', "")
}

fn work_area(monitor: HMONITOR) -> Option<RECT> {
    let mut m = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(monitor, &mut m) } != 0).then_some(m.rcWork)
}

impl State {
    fn font_points(&self) -> i32 {
        if self.points.get() == 0 {
            19
        } else {
            self.points.get()
        }
    }
    fn line_count(&self) -> usize {
        if self.lines.get() == 1 { 1 } else { 2 }
    }
    fn content(&self) -> (&'static str, String) {
        if !self.draft.borrow().is_empty() {
            ("Live draft", self.draft.borrow().clone())
        } else if !self.confirmed.borrow().is_empty() {
            ("Confirmed", self.confirmed.borrow().clone())
        } else {
            ("Captions", "Waiting for speech…".into())
        }
    }
    fn refresh(&self) {
        let hwnd = self.hwnd.get();
        if hwnd.is_null() || unsafe { IsWindowVisible(hwnd) == 0 } {
            return;
        }
        let (kind, txt) = self.content();
        unsafe {
            SetWindowTextW(hwnd, wide(&format!("{kind}: {txt}")).as_ptr());
            InvalidateRect(hwnd, null(), 0);
        }
    }
    fn place(&self, area: RECT, location: Option<(i32, i32)>) {
        let hwnd = self.hwnd.get();
        if hwnd.is_null() {
            return;
        }
        unsafe {
            let d = GetDpiForWindow(hwnd).max(96) as i32;
            let w = px(744, d).min(area.right - area.left).max(1);
            let h = px(40 + self.font_points() * 2 * self.line_count() as i32, d)
                .min(area.bottom - area.top)
                .max(1);
            let (x, y) = location.unwrap_or((
                area.left + (area.right - area.left - w) / 2,
                area.bottom - h - px(32, d),
            ));
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x.clamp(area.left, (area.right - w).max(area.left)),
                y.clamp(area.top, (area.bottom - h).max(area.top)),
                w,
                h,
                SWP_NOACTIVATE,
            );
        }
    }
    fn reposition(&self) {
        let hwnd = self.hwnd.get();
        if hwnd.is_null() {
            return;
        }
        unsafe {
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r) != 0
                && let Some(area) = work_area(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST))
            {
                self.place(area, Some((r.left, r.top)));
            }
        }
    }
}

// Keep only the last two visual lines. Measure actual glyphs, never split a UTF-16 pair.
fn last_lines(dc: HDC, text: &[u16], width: i32) -> Vec<&[u16]> {
    let mut rest = text;
    let mut lines = std::collections::VecDeque::with_capacity(2);
    while !rest.is_empty() {
        let mut fit = 0;
        let mut size = SIZE::default();
        if unsafe {
            GetTextExtentExPointW(
                dc,
                rest.as_ptr(),
                rest.len() as i32,
                width.max(1),
                &mut fit,
                null_mut(),
                &mut size,
            )
        } == 0
        {
            break;
        }
        let mut n = (fit as usize).min(rest.len());
        if n < rest.len() {
            if n > 0 && (0xd800..=0xdbff).contains(&rest[n - 1]) {
                n -= 1;
            }
            if let Some(space) = rest[..n].iter().rposition(|&w| w == 32) {
                n = space;
            }
            if n == 0 {
                n = if (0xd800..=0xdbff).contains(&rest[0]) {
                    2
                } else {
                    1
                };
            }
        }
        if lines.len() == 2 {
            lines.pop_front();
        }
        lines.push_back(&rest[..n]);
        rest = &rest[n..];
        while rest.first() == Some(&32) {
            rest = &rest[1..];
        }
    }
    lines.into_iter().collect()
}

unsafe fn draw(hwnd: HWND, s: &State, dc: HDC) {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r);
        let mut hc = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let system = SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0)
            == 0
            || hc.dwFlags & HCF_HIGHCONTRASTON != 0;
        SetDCBrushColor(dc, crate::palette::CANVAS);
        FillRect(
            dc,
            &r,
            if system {
                GetSysColorBrush(COLOR_WINDOW)
            } else {
                GetStockObject(DC_BRUSH) as _
            },
        );
        SetBkMode(dc, TRANSPARENT as i32);
        let d = GetDpiForWindow(hwnd).max(96) as i32;
        let face = wide("Segoe UI");
        let (kind, txt) = s.content();
        for label in [true, false] {
            let pt = if label { 10 } else { s.font_points() };
            let font = CreateFontW(
                -(pt * d / 72),
                0,
                0,
                0,
                if label { 600 } else { 500 },
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                0,
                face.as_ptr(),
            );
            let old = if font.is_null() {
                null_mut()
            } else {
                SelectObject(dc, font)
            };
            let fg = if system {
                GetSysColor(COLOR_WINDOWTEXT)
            } else if label && kind == "Live draft" {
                crate::palette::ACCENT
            } else if label {
                crate::palette::MUTED
            } else {
                crate::palette::INK
            };
            SetTextColor(dc, fg);
            let value: Vec<u16> = if label { kind } else { &txt }.encode_utf16().collect();
            let width = (r.right - px(36, d)).max(1);
            let lines = if label {
                vec![value.as_slice()]
            } else {
                last_lines(dc, &value, width)
            };
            let mut tm = TEXTMETRICW::default();
            GetTextMetricsW(dc, &mut tm);
            let mut y = px(if label { 8 } else { 30 }, d);
            for line in lines
                .iter()
                .skip(lines.len().saturating_sub(s.line_count()))
            {
                let mut bounds = RECT {
                    left: px(if label { 42 } else { 18 }, d),
                    right: r.right - px(18, d),
                    top: y,
                    bottom: y + tm.tmHeight,
                };
                if label {
                    use crate::glyph::Glyph;
                    let glyph = if kind == "Live draft" {
                        Glyph::Live
                    } else if kind == "Confirmed" {
                        Glyph::Confirm
                    } else {
                        Glyph::Captions
                    };
                    glyph.draw(dc, px(18, d), y, px(17, d), fg);
                }
                DrawTextW(
                    dc,
                    line.as_ptr(),
                    line.len() as i32,
                    &mut bounds,
                    DT_NOPREFIX | DT_SINGLELINE | DT_LEFT,
                );
                y += tm.tmHeight;
            }
            if !font.is_null() {
                SelectObject(dc, old);
                DeleteObject(font);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_captions_keep_the_latest_words_and_valid_utf16() {
        let dc = unsafe { CreateCompatibleDC(null_mut()) };
        assert!(!dc.is_null());
        let text = tail(&("palabra 🙂 ".repeat(120) + "últimas palabras"));
        assert!(text.chars().count() <= 512);
        let utf16 = text.encode_utf16().collect::<Vec<_>>();
        let rows = last_lines(dc, &utf16, 120);
        assert_eq!(rows.len(), 2);
        let last = rows
            .iter()
            .map(|line| String::from_utf16(line).unwrap())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(last.ends_with("últimas palabras"));
        let token = "🙂".repeat(12).encode_utf16().collect::<Vec<_>>();
        assert!(
            last_lines(dc, &token, 1)
                .iter()
                .all(|row| String::from_utf16(row).is_ok_and(|s| s == "🙂"))
        );
        unsafe {
            DeleteDC(dc);
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        if msg == WM_NCCREATE {
            let s = (*(lp as *const CREATESTRUCTW)).lpCreateParams as *const State;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, s as isize);
            (*s).hwnd.set(hwnd);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State;
        if let Some(s) = ptr.as_ref() {
            match msg {
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(hwnd, &mut ps);
                    draw(hwnd, s, dc);
                    EndPaint(hwnd, &ps);
                    return 0;
                }
                WM_PRINTCLIENT => {
                    draw(hwnd, s, wp as HDC);
                    return 0;
                }
                WM_ERASEBKGND => return 1,
                WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
                WM_LBUTTONDOWN if !s.locked.get() => {
                    let mut p = POINT::default();
                    let mut r = RECT::default();
                    if GetCursorPos(&mut p) != 0 && GetWindowRect(hwnd, &mut r) != 0 {
                        s.drag.set(Some((p.x - r.left, p.y - r.top)));
                        SetCapture(hwnd);
                    }
                    return 0;
                }
                WM_MOUSEMOVE if GetCapture() == hwnd => {
                    if let Some((dx, dy)) = s.drag.get() {
                        let mut p = POINT::default();
                        if GetCursorPos(&mut p) != 0
                            && let Some(area) =
                                work_area(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST))
                        {
                            s.place(area, Some((p.x - dx, p.y - dy)));
                        }
                    }
                    return 0;
                }
                WM_LBUTTONUP if GetCapture() == hwnd => {
                    ReleaseCapture();
                    return 0;
                }
                WM_CAPTURECHANGED => {
                    s.drag.set(None);
                    return 0;
                }
                WM_DPICHANGED => {
                    let r = *(lp as *const RECT);
                    if let Some(area) = work_area(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST)) {
                        s.place(area, Some((r.left, r.top)));
                    }
                    return 0;
                }
                WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_SYSCOLORCHANGE => {
                    s.reposition();
                    InvalidateRect(hwnd, null(), 0);
                    return 0;
                }
                WM_CLOSE => {
                    ShowWindow(hwnd, SW_HIDE);
                    SetWindowTextW(hwnd, wide("Floating captions").as_ptr());
                    return 0;
                }
                WM_NCDESTROY => {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    s.hwnd.set(null_mut());
                }
                _ => (),
            }
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}
