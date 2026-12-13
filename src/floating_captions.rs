#[path = "caption_renderer.rs"]
mod renderer;
use anyhow::{Context, Result, ensure};
use renderer::Surface;
pub use renderer::{CaptionShadow, CaptionStyle};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TranslationPosition {
    Above,
    Below,
}
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, POINT, RECT, SIZE, SetLastError},
    Graphics::Gdi::*,
    UI::{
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
    #[cfg(test)]
    paints: Cell<usize>,
    hwnd: Cell<HWND>,
    locked: Cell<bool>,
    style: Cell<CaptionStyle>,
    lines: Cell<u8>,
    drag: Cell<Option<(i32, i32)>>,
    confirmed: RefCell<String>,
    draft: RefCell<String>,
    capture_status: Cell<Option<&'static str>>,
    position: Cell<Option<TranslationPosition>>,
    revision: Cell<u64>,
    translation: RefCell<String>,
}

/// UI-thread owned, unowned top-level window: minimizing the main window does not hide it.
#[derive(Default)]
pub struct FloatingCaptions(Box<State>);

impl FloatingCaptions {
    #[allow(dead_code)]
    pub(crate) fn snapshot_name(&self) -> String {
        self.0.accessible_text()
    }
    #[allow(dead_code)]
    pub(crate) fn snapshot_style(&self) -> (CaptionStyle, u8) {
        (self.0.style.get(), self.0.lines.get())
    }
    #[allow(dead_code)]
    pub(crate) fn snapshot_height(&self) -> i32 {
        let s = &self.0;
        40 + s.font_points() * 2 * s.line_count() as i32
            + if s.position.get().is_some() {
                8 + renderer::secondary_points(s.style.get().size) as i32
                    * 2
                    * s.line_count() as i32
            } else {
                0
            }
    }
    #[allow(dead_code)]
    pub(crate) fn snapshot_bgra(
        &self,
        w: i32,
        h: i32,
        dpi: i32,
        high_contrast: bool,
    ) -> Result<Vec<u8>> {
        let s = &self.0;
        let (kind, text) = s.content();
        let translated = s.translation.borrow();
        let mut surface = Surface::render_pair(
            w,
            h,
            dpi,
            s.style.get(),
            s.line_count(),
            &text,
            kind == "Live draft",
            !s.locked.get(),
            high_contrast,
            s.position.get().map(|pos| (pos, translated.as_str())),
        )?;
        Ok(surface.straight_bgra())
    }
    #[cfg(test)]
    pub(crate) fn paint_count(&self) -> usize {
        self.0.paints.get()
    }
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
                let name = wide("StolasCaptions.FloatingCaptions");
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
                    wide("Stolas Captions - Floating captions").as_ptr(),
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
                s.place(area, None);
            }
        } else {
            s.reposition();
        }
        s.paint()?.present(s.hwnd.get())?;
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
                SetWindowTextW(
                    self.0.hwnd.get(),
                    wide("Stolas Captions - Floating captions").as_ptr(),
                );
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
        self.0.refresh();
        Ok(())
    }
    pub fn set_style(&self, style: CaptionStyle) {
        if self.0.style.replace(style) != style {
            self.0.reposition();
            self.0.refresh();
        }
    }
    pub fn set_lines(&self, lines: u8) {
        self.0.lines.set(lines.clamp(1, 2));
        self.0.reposition();
        self.0.refresh();
    }
    pub fn set_translation_position(&self, position: Option<TranslationPosition>) {
        let previous = self.0.position.replace(position);
        if previous == position {
            return;
        }
        if previous.is_none() || position.is_none() {
            self.0.invalidate();
        }
        self.0.reposition();
        self.0.refresh();
    }

    pub fn invalidate_translation(&self) -> u64 {
        let revision = self.0.invalidate();
        self.0.refresh();
        revision
    }

    pub fn apply_translation(&self, revision: u64, text: &str) -> bool {
        let s = &self.0;
        if revision != s.revision.get()
            || s.position.get().is_none()
            || (s.draft.borrow().is_empty() && s.confirmed.borrow().is_empty())
        {
            return false;
        }
        let translated = tail(text);
        let original = s.content().1;
        let translated = if original == translated {
            String::new()
        } else {
            translated
        };
        if translated != *s.translation.borrow() {
            s.translation.replace(translated);
            s.refresh();
        }
        true
    }

    pub fn draft(&self, text: &str) -> u64 {
        self.0.draft.replace(tail(text));
        self.invalidate_translation()
    }
    pub fn confirm(&self, text: &str) -> u64 {
        self.0.draft.borrow_mut().clear();
        self.0.confirmed.replace(tail(text));
        self.invalidate_translation()
    }
    pub fn clear(&self) {
        self.0.draft.borrow_mut().clear();
        self.0.confirmed.borrow_mut().clear();
        self.invalidate_translation();
    }
    pub fn set_capture_status(&self, status: Option<&'static str>) {
        if self.0.capture_status.replace(status) != status {
            self.0.refresh();
        }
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
    fn invalidate(&self) -> u64 {
        self.translation.borrow_mut().clear();
        let next = self.revision.get().wrapping_add(1);
        self.revision.set(next);
        next
    }
    fn font_points(&self) -> i32 {
        self.style.get().size as i32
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
            (
                "Captions",
                self.capture_status
                    .get()
                    .unwrap_or("Capture stopped")
                    .into(),
            )
        }
    }
    fn refresh(&self) {
        let hwnd = self.hwnd.get();
        if hwnd.is_null() || unsafe { IsWindowVisible(hwnd) == 0 } {
            return;
        }
        let name = self.accessible_text();
        unsafe {
            SetWindowTextW(hwnd, wide(&name).as_ptr());
            InvalidateRect(hwnd, null(), 0);
        }
    }
    fn accessible_text(&self) -> String {
        let (kind, txt) = self.content();
        let original = format!("{kind}: {txt}");
        let t = self.translation.borrow();
        match self.position.get().filter(|_| !t.is_empty()) {
            Some(TranslationPosition::Above) => format!("Translation: {t}\n{original}"),
            Some(TranslationPosition::Below) => format!("{original}\nTranslation: {t}"),
            None => original,
        }
    }
    fn paint(&self) -> Result<Surface> {
        #[cfg(test)]
        self.paints.set(self.paints.get() + 1);
        let hwnd = self.hwnd.get();
        let mut r = RECT::default();
        ensure!(
            unsafe { GetClientRect(hwnd, &mut r) } != 0,
            "Cannot measure caption window."
        );
        let (kind, text) = self.content();
        let translated = self.translation.borrow();
        Surface::render_pair(
            r.right,
            r.bottom,
            unsafe { GetDpiForWindow(hwnd).max(96) } as i32,
            self.style.get(),
            self.line_count(),
            &text,
            kind == "Live draft",
            !self.locked.get(),
            renderer::high_contrast(),
            self.position.get().map(|pos| (pos, translated.as_str())),
        )
    }
    fn place(&self, area: RECT, location: Option<(i32, i32)>) {
        let hwnd = self.hwnd.get();
        if hwnd.is_null() {
            return;
        }
        unsafe {
            let d = GetDpiForWindow(hwnd).max(96) as i32;
            let w = px(744, d).min(area.right - area.left).max(1);
            let secondary = if self.position.get().is_some() {
                8 + renderer::secondary_points(self.style.get().size) as i32
                    * 2
                    * self.line_count() as i32
            } else {
                0
            };
            let h = px(
                40 + self.font_points() * 2 * self.line_count() as i32 + secondary,
                d,
            )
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delayed_translation_only_changes_the_current_pair() {
        let c = FloatingCaptions::default();
        c.set_translation_position(Some(TranslationPosition::Above));
        let draft = c.draft("Vamos");
        let confirmed = c.confirm("¡Vamos!");
        assert!(!c.apply_translation(draft, "We go"));
        assert!(c.apply_translation(confirmed, "Let's go!"));
        assert_eq!(
            c.0.accessible_text(),
            "Translation: Let's go!\nConfirmed: ¡Vamos!"
        );
        c.set_translation_position(Some(TranslationPosition::Below));
        assert_eq!(
            c.0.accessible_text(),
            "Confirmed: ¡Vamos!\nTranslation: Let's go!"
        );
        let language_change = c.invalidate_translation();
        assert!(!c.apply_translation(confirmed, "Let's go!"));
        assert!(c.apply_translation(language_change, "¡Vamos!"));
        assert_eq!(c.0.accessible_text(), "Confirmed: ¡Vamos!");
        c.set_translation_position(None);
        c.set_translation_position(Some(TranslationPosition::Below));
        assert!(!c.apply_translation(language_change, "stale"));
        let next = c.draft("New sentence");
        c.clear();
        assert!(!c.apply_translation(next, "Frase nueva"));
        assert_eq!(c.0.accessible_text(), "Captions: Capture stopped");
        assert!(!c.is_visible());
    }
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
                    BeginPaint(hwnd, &mut ps);
                    EndPaint(hwnd, &ps);
                    if let Err(e) = s.paint().and_then(|surface| surface.present(hwnd)) {
                        ShowWindow(hwnd, SW_HIDE);
                        SetWindowTextW(hwnd, wide("Stolas Captions - Floating captions").as_ptr());
                        eprintln!("Floating captions stopped: {e:#}");
                    }
                    return 0;
                }
                WM_PRINTCLIENT => {
                    let mut r = RECT::default();
                    GetClientRect(hwnd, &mut r);
                    if let Err(e) = s.paint().and_then(|surface| surface.blit(wp as HDC, r)) {
                        eprintln!("Cannot print floating captions: {e:#}");
                    }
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
                    SetWindowTextW(hwnd, wide("Stolas Captions - Floating captions").as_ptr());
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
