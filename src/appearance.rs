use crate::{App, nwg};
use anyhow::Result;
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
};
use windows::Win32::{
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    UI::Accessibility::{CAccPropServices, IAccPropServices, PROPID_ACC_NAME},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{Dwm::*, Gdi::*},
    UI::{
        Accessibility::*, Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*,
    },
};

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}
const CANVAS: u32 = rgb(18, 23, 29);
const RAIL: u32 = rgb(26, 33, 40);
const FIELD: u32 = rgb(32, 40, 49);
const BUTTON: u32 = rgb(48, 60, 71);
const INK: u32 = rgb(241, 245, 248);
const MUTED: u32 = rgb(184, 197, 208);
const ACCENT: u32 = rgb(142, 228, 199);
const EDGE: u32 = rgb(126, 149, 162);
const REAPPLY: u32 = WM_APP + 321;

pub fn hwnd(h: &nwg::ControlHandle) -> HWND {
    h.hwnd().expect("initialized native window").cast()
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn dpi(h: HWND) -> i32 {
    unsafe { GetDpiForWindow(h).max(96) as i32 }
}
fn px(v: i32, d: i32) -> i32 {
    (v * d + 48) / 96
}
fn place(h: &nwg::ControlHandle, d: i32, x: i32, y: i32, w: i32, height: i32) {
    unsafe {
        let handle = hwnd(h);
        let (x, y, w, height) = (px(x, d), px(y, d), px(w.max(1), d), px(height.max(1), d));
        let mut r = RECT::default();
        GetWindowRect(handle, &mut r);
        MapWindowPoints(null_mut(), GetParent(handle), (&raw mut r).cast(), 2);
        if (r.left, r.top, r.right - r.left, r.bottom - r.top) == (x, y, w, height) {
            return;
        }
        SetWindowPos(
            handle,
            null_mut(),
            x,
            y,
            w,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}
fn high_contrast() -> bool {
    let mut h = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    unsafe {
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, h.cbSize, (&raw mut h).cast(), 0) == 0
            || h.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}
struct Brush(HBRUSH);
impl Drop for Brush {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}
struct Colors {
    canvas: Brush,
    rail: Brush,
    field: Brush,
}
impl Colors {
    fn new() -> Result<Self> {
        fn brush(c: u32) -> Result<Brush> {
            let p = unsafe { CreateSolidBrush(c) };
            anyhow::ensure!(!p.is_null(), "Cannot allocate display brush");
            Ok(Brush(p))
        }
        Ok(Self {
            canvas: brush(CANVAS)?,
            rail: brush(RAIL)?,
            field: brush(FIELD)?,
        })
    }
}
#[derive(Default)]
pub struct Appearance {
    colors: RefCell<Option<Colors>>,
    fonts: RefCell<Vec<nwg::Font>>,
    zoom: Cell<i32>,
    reading: Cell<bool>,
    narrow: Cell<bool>,
    hc: Cell<bool>,
    layout_busy: Cell<bool>,
}

impl Appearance {
    pub fn initialize(&self, a: &App) -> Result<()> {
        self.colors.replace(Some(Colors::new()?));
        unsafe {
            // An initial desktop-sized window must also fit a small/high-DPI work area.
            let win = hwnd(&a.window.handle);
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(
                MonitorFromWindow(win, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            ) != 0
            {
                let mut frame = RECT::default();
                GetWindowRect(win, &mut frame);
                let area = monitor.rcWork;
                let width = (frame.right - frame.left).min(area.right - area.left);
                let height = (frame.bottom - frame.top).min(area.bottom - area.top);
                SetWindowPos(
                    win,
                    null_mut(),
                    area.left + (area.right - area.left - width) / 2,
                    area.top + (area.bottom - area.top - height) / 2,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            let props: IAccPropServices =
                CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER)?;
            for (control, name) in [
                (&a.targets.handle, "Window to transcribe"),
                (&a.text.handle, "Confirmed transcript"),
                (&a.draft.handle, "Live draft"),
                (&a.shortcut.handle, "Hold-to-type shortcut"),
                (&a.smaller_button.handle, "Smaller transcript text"),
                (&a.larger_button.handle, "Larger transcript text"),
                (&a.save_button.handle, "Save shortcut"),
                (&a.all_button.handle, "Copy all confirmed text"),
            ] {
                props.SetHwndPropStr(
                    windows::Win32::Foundation::HWND(hwnd(control)),
                    OBJID_CLIENT as u32,
                    0,
                    PROPID_ACC_NAME,
                    &windows::core::HSTRING::from(name),
                )?;
            }
            SendMessageW(hwnd(&a.text.handle), EM_SETLIMITTEXT, 0x7fff_fffe, 0);
        }
        self.apply_theme(a);
        self.set_fonts(a)?;
        self.layout(a);
        Ok(())
    }
    fn apply_theme(&self, a: &App) {
        let hc = high_contrast();
        self.hc.set(hc);
        let dark = i32::from(!hc);
        let theme = wide("DarkMode_Explorer");
        unsafe {
            DwmSetWindowAttribute(
                hwnd(&a.window.handle),
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&raw const dark).cast(),
                4,
            );
            for control in [
                &a.text.handle,
                &a.draft.handle,
                &a.targets.handle,
                &a.shortcut.handle,
            ] {
                SetWindowTheme(
                    hwnd(control),
                    if hc { null() } else { theme.as_ptr() },
                    null(),
                );
            }
            RedrawWindow(
                hwnd(&a.window.handle),
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
            );
        }
    }
    fn set_fonts(&self, a: &App) -> Result<()> {
        let d = dpi(hwnd(&a.window.handle));
        let mut fonts = Vec::new();
        for (size, weight) in [
            (15, 400),
            (17, 600),
            (27, 600),
            (21 + self.zoom.get() * 2, 400),
            (17 + self.zoom.get() * 2, 400),
        ] {
            let handle = unsafe {
                CreateFontW(
                    -px(size, d),
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    OUT_DEFAULT_PRECIS as u32,
                    CLIP_DEFAULT_PRECIS as u32,
                    CLEARTYPE_QUALITY as u32,
                    0,
                    wide("Segoe UI").as_ptr(),
                )
            };
            anyhow::ensure!(!handle.is_null(), "Cannot allocate display font");
            let font = nwg::Font {
                handle: handle.cast(),
            };
            fonts.push(font);
        }
        for (handle, index) in [
            (&a.title.handle, 1),
            (&a.hold_label.handle, 1),
            (&a.transcript_label.handle, 2),
            (&a.draft_label.handle, 1),
            (&a.text.handle, 3),
            (&a.draft.handle, 4),
            (&a.entire_pc.handle, 0),
            (&a.targets.handle, 0),
            (&a.refresh_button.handle, 0),
            (&a.scope.handle, 0),
            (&a.start_button.handle, 0),
            (&a.stop_button.handle, 0),
            (&a.backend.handle, 0),
            (&a.status.handle, 0),
            (&a.source_state.handle, 0),
            (&a.copy_button.handle, 0),
            (&a.all_button.handle, 0),
            (&a.shortcut.handle, 0),
            (&a.arm_button.handle, 0),
            (&a.save_button.handle, 0),
            (&a.delivery_status.handle, 0),
            (&a.smaller_button.handle, 0),
            (&a.larger_button.handle, 0),
            (&a.panel_button.handle, 0),
            (&a.draft_hint.handle, 0),
        ] {
            unsafe {
                SendMessageW(hwnd(handle), WM_SETFONT, fonts[index].handle as usize, 1);
            }
        }
        self.fonts.replace(fonts);
        for h in [&a.text.handle, &a.draft.handle] {
            let pad = px(12, d);
            unsafe {
                SendMessageW(hwnd(h), EM_SETMARGINS, 3, (pad | (pad << 16)) as isize);
            }
            // Native z-order is the tab order. Keep the primary capture flow first
            // regardless of the derive macro's control creation order.
            let controls = [
                &a.entire_pc.handle,
                &a.targets.handle,
                &a.refresh_button.handle,
                &a.start_button.handle,
                &a.stop_button.handle,
                &a.panel_button.handle,
                &a.text.handle,
                &a.draft.handle,
                &a.copy_button.handle,
                &a.all_button.handle,
                &a.smaller_button.handle,
                &a.larger_button.handle,
                &a.shortcut.handle,
                &a.save_button.handle,
                &a.arm_button.handle,
            ];
            let mut after = HWND_TOP;
            for control in controls {
                unsafe {
                    SetWindowPos(
                        hwnd(control),
                        after,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                after = hwnd(control);
            }
        }
        a.smaller_button.set_enabled(self.zoom.get() > -2);
        a.larger_button.set_enabled(self.zoom.get() < 5);
        Ok(())
    }
    pub fn zoom(&self, a: &App, delta: i32) {
        self.zoom.set((self.zoom.get() + delta).clamp(-2, 5));
        if let Err(e) = self.set_fonts(a) {
            a.status.set_text(&format!("Cannot resize text: {e}"));
        }
    }
    pub fn toggle(&self, a: &App) {
        self.reading.set(!self.reading.get());
        self.layout(a);
        unsafe {
            InvalidateRect(hwnd(&a.window.handle), null(), 1);
        }
    }
    fn rail(&self) -> i32 {
        if self.reading.get() || self.narrow.get() {
            0
        } else {
            288
        }
    }
    fn layout(&self, a: &App) {
        if self.layout_busy.replace(true) {
            return;
        }
        let win = hwnd(&a.window.handle);
        let d = dpi(win);
        let mut r = RECT::default();
        unsafe {
            GetClientRect(win, &mut r);
        }
        let w = r.right * 96 / d;
        let h = r.bottom * 96 / d;
        self.narrow.set(w < 775);
        let small = self.narrow.get();
        let reading = self.reading.get();
        let controls = !reading;
        let transcript = !small || reading;
        let rail = if small { w } else { 288 };
        let x = if controls && !small { rail + 24 } else { 22 };
        let rw = w - x - 22;
        let p = |c: &nwg::ControlHandle, x, y, w, h| place(c, d, x, y, w, h);
        let vis = |hs: &[&nwg::ControlHandle], v| unsafe {
            for c in hs {
                let handle = hwnd(c);
                if (GetWindowLongW(handle, GWL_STYLE) as u32 & WS_VISIBLE != 0) != v {
                    ShowWindow(handle, if v { SW_SHOWNA } else { SW_HIDE });
                }
            }
        };
        vis(
            &[
                &a.title.handle,
                &a.targets.handle,
                &a.entire_pc.handle,
                &a.refresh_button.handle,
                &a.scope.handle,
                &a.backend.handle,
                &a.hold_label.handle,
                &a.shortcut.handle,
                &a.save_button.handle,
                &a.arm_button.handle,
                &a.delivery_status.handle,
            ],
            controls,
        );
        vis(
            &[
                &a.transcript_label.handle,
                &a.text.handle,
                &a.draft_label.handle,
                &a.draft.handle,
                &a.draft_hint.handle,
                &a.copy_button.handle,
                &a.all_button.handle,
                &a.smaller_button.handle,
                &a.larger_button.handle,
            ],
            transcript,
        );
        let sw = rail - 40;
        p(&a.title.handle, 20, 19, sw - 83, 28);
        p(&a.refresh_button.handle, rail - 102, 14, 82, 32);
        p(&a.entire_pc.handle, 20, 55, sw, 30);
        let short = h < 560;
        let list_h = (h - 456 - if small { 48 } else { 0 }).clamp(if short { 42 } else { 72 }, 200);
        p(&a.targets.handle, 20, 92, sw, list_h);
        let y = 92 + list_h + 10;
        p(&a.scope.handle, 20, y, sw, if small { 38 } else { 60 });
        let y = if small { y - 22 } else { y };
        let y = if short { y - 5 } else { y };
        p(
            &a.backend.handle,
            20,
            y + 65,
            sw,
            if short { 22 } else { 36 },
        );
        let y = if short { y - 23 } else { y };
        p(&a.hold_label.handle, 20, y + 112, sw, 25);
        p(&a.shortcut.handle, 20, y + 144, sw - 69, 33);
        p(&a.save_button.handle, rail - 81, y + 144, 61, 33);
        p(&a.arm_button.handle, 20, y + 185, sw, 35);
        p(
            &a.delivery_status.handle,
            20,
            y + 228,
            sw,
            (h - y - 234 - if small { 117 } else { 0 }).max(45),
        );
        if transcript {
            p(&a.transcript_label.handle, x, 17, rw - 155, 40);
            p(&a.panel_button.handle, w - 170, 19, 148, 32);
            p(&a.source_state.handle, x, 58, rw - 165, 22);
            p(&a.status.handle, x, 82, rw - 165, 36);
            p(&a.start_button.handle, w - 181, 66, 76, 34);
            p(&a.stop_button.handle, w - 98, 66, 76, 34);
            p(&a.text.handle, x, 119, rw, (h - 300).max(62));
            let y = h - 166;
            p(&a.draft_label.handle, x, y, 111, 24);
            p(&a.draft_hint.handle, x + 115, y + 2, rw - 115, 24);
            p(&a.draft.handle, x, y + 30, rw, 62);
            p(&a.copy_button.handle, x, h - 53, 114, 34);
            p(&a.all_button.handle, x + 120, h - 53, 107, 34);
            p(&a.smaller_button.handle, w - 155, h - 53, 63, 34);
            p(&a.larger_button.handle, w - 86, h - 53, 64, 34);
        } else {
            p(&a.source_state.handle, 20, h - 116, w - 40, 22);
            p(&a.status.handle, 20, h - 91, w - 40, 35);
            p(&a.start_button.handle, 20, h - 51, 72, 33);
            p(&a.stop_button.handle, 99, h - 51, 72, 33);
            p(&a.panel_button.handle, w - 180, h - 51, 160, 33);
        }
        let label = if reading {
            "Audio settings"
        } else if small {
            "Show transcript"
        } else {
            "Reading view"
        };
        if a.panel_button.text() != label {
            a.panel_button.set_text(label);
        }
        self.layout_busy.set(false);
    }

    pub fn message(&self, a: &App, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        let win = hwnd(&a.window.handle);
        match msg {
            WM_SIZE => {
                if wp != SIZE_MINIMIZED as usize {
                    self.layout(a);
                }
                None
            }
            WM_GETMINMAXINFO => {
                let info = unsafe { &mut *(lp as *mut MINMAXINFO) };
                let d = dpi(win);
                info.ptMinTrackSize.x = px(475, d);
                info.ptMinTrackSize.y = px(535, d);
                Some(0)
            }
            WM_DPICHANGED => {
                let r = unsafe { *(lp as *const RECT) };
                unsafe {
                    SetWindowPos(
                        win,
                        null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                if let Err(e) = self.set_fonts(a) {
                    a.status.set_text(&e.to_string());
                }
                self.layout(a);
                Some(0)
            }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
                unsafe {
                    PostMessageW(win, REAPPLY, 0, 0);
                }
                None
            }
            REAPPLY => {
                self.apply_theme(a);
                Some(0)
            }
            _ if self.hc.get() => None,
            WM_ERASEBKGND => {
                let cs = self.colors.borrow();
                let c = cs.as_ref()?;
                let mut r = RECT::default();
                unsafe {
                    GetClientRect(win, &mut r);
                    FillRect(wp as HDC, &r, c.canvas.0);
                    if !self.reading.get() {
                        if !self.narrow.get() {
                            r.right = px(self.rail(), dpi(win));
                        }
                        FillRect(wp as HDC, &r, c.rail.0);
                    }
                    let focus = GetFocus();
                    if [
                        &a.text.handle,
                        &a.draft.handle,
                        &a.targets.handle,
                        &a.shortcut.handle,
                    ]
                    .iter()
                    .any(|h| hwnd(h) == focus)
                    {
                        GetWindowRect(focus, &mut r);
                        MapWindowPoints(null_mut(), win, (&raw mut r).cast(), 2);
                        InflateRect(&mut r, 2, 2);
                        let brush = GetStockObject(DC_BRUSH);
                        SetDCBrushColor(wp as HDC, ACCENT);
                        FrameRect(wp as HDC, &r, brush);
                    }
                }
                Some(1)
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let cs = self.colors.borrow();
                let c = cs.as_ref()?;
                let child = lp as HWND;
                let dc = wp as HDC;
                let field = [
                    &a.text.handle,
                    &a.draft.handle,
                    &a.shortcut.handle,
                    &a.targets.handle,
                ]
                .iter()
                .any(|h| hwnd(h) == child);
                let left = [
                    &a.title.handle,
                    &a.scope.handle,
                    &a.backend.handle,
                    &a.hold_label.handle,
                    &a.delivery_status.handle,
                    &a.entire_pc.handle,
                ]
                .iter()
                .any(|h| hwnd(h) == child)
                    || self.narrow.get() && !self.reading.get();
                let (bg, brush) = if field {
                    (FIELD, c.field.0)
                } else if left {
                    (RAIL, c.rail.0)
                } else {
                    (CANVAS, c.canvas.0)
                };
                let color = if child == hwnd(&a.draft_label.handle)
                    || child == hwnd(&a.source_state.handle)
                {
                    ACCENT
                } else if [
                    &a.scope.handle,
                    &a.backend.handle,
                    &a.draft_hint.handle,
                    &a.delivery_status.handle,
                    &a.draft.handle,
                ]
                .iter()
                .any(|h| hwnd(h) == child)
                {
                    MUTED
                } else {
                    INK
                };
                unsafe {
                    SetTextColor(dc, color);
                    SetBkColor(dc, bg);
                }
                Some(brush as isize)
            }
            _ => None,
        }
    }
    pub fn button_message(&self, a: &App, handle: HWND, msg: u32, wp: usize) -> Option<isize> {
        if self.hc.get() || !matches!(msg, WM_PAINT | WM_PRINTCLIENT) {
            return None;
        }
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = if msg == WM_PAINT {
                BeginPaint(handle, &mut ps)
            } else {
                wp as HDC
            };
            let saved = SaveDC(dc);
            let mut r = RECT::default();
            GetClientRect(handle, &mut r);
            let enabled = IsWindowEnabled(handle) != 0;
            let check = handle == hwnd(&a.entire_pc.handle);
            let primary = handle == hwnd(&a.start_button.handle) && enabled;
            let pressed = SendMessageW(handle, BM_GETSTATE, 0, 0) & BST_PUSHED as isize != 0;
            let brush = GetStockObject(DC_BRUSH);
            let fill = |r: &RECT, color: u32| {
                SetDCBrushColor(dc, color);
                FillRect(dc, r, brush);
            };
            let mut cursor = Default::default();
            GetCursorPos(&mut cursor);
            ScreenToClient(handle, &mut cursor);
            let hovered = enabled && PtInRect(&r, cursor) != 0;
            let bg = if check {
                RAIL
            } else if pressed {
                EDGE
            } else if primary {
                if hovered { rgb(167, 240, 217) } else { ACCENT }
            } else if hovered {
                rgb(64, 79, 92)
            } else {
                BUTTON
            };
            fill(&r, bg);
            let mut txt = r;
            if check {
                let side = px(17, dpi(handle));
                let y = (r.bottom - side) / 2;
                let mut boxrect = RECT {
                    left: 1,
                    top: y,
                    right: 1 + side,
                    bottom: y + side,
                };
                fill(&boxrect, if enabled { EDGE } else { MUTED });
                InflateRect(&mut boxrect, -2, -2);
                let checked = SendMessageW(handle, BM_GETCHECK, 0, 0) != 0;
                fill(&boxrect, if checked { ACCENT } else { RAIL });
                if checked {
                    SetBkMode(dc, TRANSPARENT as i32);
                    SetTextColor(dc, CANVAS);
                    DrawTextW(
                        dc,
                        wide("✓").as_ptr(),
                        1,
                        &mut boxrect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
                txt.left = side + px(9, dpi(handle));
            }
            let mut name = [0u16; 96];
            let n = GetWindowTextW(handle, name.as_mut_ptr(), 96);
            let font = SendMessageW(handle, WM_GETFONT, 0, 0);
            SelectObject(dc, font as _);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(
                dc,
                if primary || pressed {
                    CANVAS
                } else if enabled {
                    INK
                } else {
                    MUTED
                },
            );
            DrawTextW(
                dc,
                name.as_ptr(),
                n,
                &mut txt,
                DT_SINGLELINE | DT_VCENTER | if check { DT_LEFT } else { DT_CENTER },
            );
            if GetFocus() == handle {
                InflateRect(&mut r, -2, -2);
                SetDCBrushColor(dc, if primary { CANVAS } else { ACCENT });
                FrameRect(dc, &r, brush);
            }
            RestoreDC(dc, saved);
            if msg == WM_PAINT {
                EndPaint(handle, &ps);
            }
            Some(0)
        }
    }
}
