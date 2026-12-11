use crate::{App, nwg};
use anyhow::Result;
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
};
use windows::Win32::{
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    UI::Accessibility::{
        CAccPropServices, IAccPropServices, PROPID_ACC_DESCRIPTION, PROPID_ACC_NAME,
    },
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{Dwm::*, Gdi::*},
    UI::{
        Accessibility::*, Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*,
    },
};

use crate::{glyph::Glyph, palette::*};
const REAPPLY: u32 = WM_APP + 321;
pub(crate) const TRANSCRIPT_ACTIONS: u32 = WM_APP + 322;
static MANROPE: &[u8] = include_bytes!("../assets/fonts/Manrope.ttf");
struct FontRegistration(windows_sys::Win32::Foundation::HANDLE);
impl Drop for FontRegistration {
    fn drop(&mut self) {
        unsafe {
            RemoveFontMemResourceEx(self.0);
        }
    }
}

pub fn hwnd(h: &nwg::ControlHandle) -> HWND {
    h.hwnd().expect("initialized native window").cast()
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn dpi(h: HWND) -> i32 {
    unsafe { GetDpiForWindow(h).max(96) as i32 }
}
pub(crate) fn px(v: i32, d: i32) -> i32 {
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
    manrope: RefCell<Option<FontRegistration>>,
}

impl Appearance {
    pub fn initialize(&self, a: &App) -> Result<()> {
        self.colors.replace(Some(Colors::new()?));
        unsafe {
            let mut count = 0;
            let registration = AddFontMemResourceEx(
                MANROPE.as_ptr().cast(),
                MANROPE.len() as u32,
                null(),
                &raw mut count,
            );
            anyhow::ensure!(
                !registration.is_null(),
                "Cannot register bundled Manrope for this process."
            );
            self.manrope.replace(Some(FontRegistration(registration)));
            // An initial desktop-sized window must also fit a small/high-DPI work area.
            let win = hwnd(&a.window.handle);
            let instance = GetWindowLongPtrW(win, GWLP_HINSTANCE) as _;
            for (slot, side) in [(ICON_SMALL, 16), (ICON_BIG, 48)] {
                let icon = LoadImageW(
                    instance,
                    1usize as _,
                    IMAGE_ICON,
                    px(side, dpi(win)),
                    px(side, dpi(win)),
                    LR_SHARED,
                );
                if !icon.is_null() {
                    SendMessageW(win, WM_SETICON, slot as usize, icon as isize);
                }
            }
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
                (&a.text.handle, "Confirmed transcript"),
                (&a.draft.handle, "Live draft"),
                (&a.shortcut.handle, "Dictation shortcut"),
                (&a.smaller_button.handle, "Smaller transcript text"),
                (&a.larger_button.handle, "Larger transcript text"),
                (&a.all_button.handle, "Copy all confirmed text"),
                (&a.opacity_slider.handle, "Main window opacity"),
            ] {
                props.SetHwndPropStr(
                    windows::Win32::Foundation::HWND(hwnd(control)),
                    OBJID_CLIENT as u32,
                    0,
                    PROPID_ACC_NAME,
                    &windows::core::HSTRING::from(name),
                )?;
            }
            let edit = hwnd(&a.text.handle);
            for (control, description) in [
                (&a.phrase_button.handle, crate::feedback::PHRASE_HELP),
                (&a.spoken_button.handle, crate::feedback::LANGUAGE_HELP),
                (
                    &a.all_button.handle,
                    "Copies the original confirmed transcript, not the live draft or translation.",
                ),
                (
                    &a.copy_button.handle,
                    "Copies only the selected original transcript text.",
                ),
            ] {
                props.SetHwndPropStr(
                    windows::Win32::Foundation::HWND(hwnd(control)),
                    OBJID_CLIENT as u32,
                    0,
                    PROPID_ACC_DESCRIPTION,
                    &windows::core::HSTRING::from(description),
                )?;
            }
            // The two copy buttons sit above the edit's empty right margin.
            SetWindowLongW(
                edit,
                GWL_STYLE,
                GetWindowLongW(edit, GWL_STYLE) | WS_CLIPSIBLINGS as i32,
            );
            SendMessageW(edit, EM_SETLIMITTEXT, 0x7fff_fffe, 0);
            let draft = hwnd(&a.draft.handle);
            SetWindowLongW(
                draft,
                GWL_STYLE,
                (GetWindowLongW(draft, GWL_STYLE) & !3) | ES_CENTER,
            );
        }
        self.apply_theme(a);
        self.set_fonts(a, dpi(hwnd(&a.window.handle)))?;
        self.layout(a);
        Ok(())
    }
    fn apply_theme(&self, a: &App) {
        self.apply_effective_theme(a, high_contrast());
    }
    pub(crate) fn apply_effective_theme(&self, a: &App, hc: bool) {
        self.hc.set(hc);
        let dark = i32::from(!hc);
        let theme = wide("DarkMode_Explorer");
        unsafe {
            let win = hwnd(&a.window.handle);
            // Native caption and hit testing retain the system menu, snap
            // layouts and non-client accessibility. Override the accent, not the frame.
            for (attr, color) in [
                (DWMWA_CAPTION_COLOR, RAIL),
                (DWMWA_BORDER_COLOR, RAIL),
                (DWMWA_TEXT_COLOR, INK),
            ] {
                let value = if hc { DWMWA_COLOR_DEFAULT } else { color };
                DwmSetWindowAttribute(win, attr as u32, (&raw const value).cast(), 4);
            }
            let opacity = if hc {
                100
            } else {
                a.opacity.get().clamp(70, 100)
            };
            if let Err(e) = crate::preferences::apply(win, opacity) {
                a.feedback_error("opacity", &format!("Opacity unavailable: {e}"));
            }
            a.opacity_slider.set_enabled(!hc);
            a.opacity_reset.set_enabled(!hc && opacity != 100);
            a.opacity_label.set_text(if hc {
                "Window opacity (system override)"
            } else {
                "Window opacity"
            });
            a.opacity_value.set_text(&format!("{opacity}%"));
            a.refresh_style();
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
    fn set_fonts(&self, a: &App, d: i32) -> Result<()> {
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
                    wide(if weight >= 600 {
                        "Manrope"
                    } else {
                        "Segoe UI Variable Text"
                    })
                    .as_ptr(),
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
            (&a.clear_button.handle, 0),
            (&a.shortcut.handle, 0),
            (&a.sounds_button.handle, 0),
            (&a.save_button.handle, 0),
            (&a.delivery_status.handle, 0),
            (&a.smaller_button.handle, 0),
            (&a.larger_button.handle, 0),
            (&a.panel_button.handle, 0),
            (&a.picker_title.handle, 2),
            (&a.picker_note.handle, 0),
            (&a.picker_hint.handle, 0),
            (&a.prev.handle, 0),
            (&a.next.handle, 0),
            (&a.back.handle, 0),
            (&a.card0.handle, 1),
            (&a.card1.handle, 1),
            (&a.card2.handle, 1),
            (&a.cancel.handle, 0),
            (&a.brand.handle, 1),
            (&a.settings_button.handle, 0),
            (&a.captions_button.handle, 0),
            (&a.settings_title.handle, 2),
            (&a.settings_version.handle, 0),
            (&a.opacity_label.handle, 1),
            (&a.opacity_value.handle, 1),
            (&a.opacity_reset.handle, 0),
            (&a.captions_label.handle, 1),
            (&a.test_sound_button.handle, 0),
            (&a.mode_button.handle, 0),
            (&a.f8_button.handle, 0),
            (&a.position_button.handle, 0),
            (&a.wave_button.handle, 0),
            (&a.reset_position_button.handle, 0),
            (&a.cancel_position_button.handle, 0),
            (&a.review_feedback.handle, 0),
            (&a.phrase_button.handle, 0),
            (&a.dictation_button.handle, 0),
            (&a.captions_lock.handle, 0),
            (&a.caption_lines.handle, 0),
            (&a.translate.handle, 0),
            (&a.translate_target.handle, 0),
            (&a.spoken_button.handle, 0),
            (&a.recover_button.handle, 0),
            (&a.translate_position.handle, 0),
            (&a.style_button.handle, 0),
            (&a.style_text.handle, 0),
            (&a.style_outline.handle, 0),
            (&a.style_width.handle, 0),
            (&a.style_shadow.handle, 0),
            (&a.style_smaller.handle, 0),
            (&a.style_larger.handle, 0),
            (&a.style_reset.handle, 0),
            (&a.style_size.handle, 1),
            (&a.style_error.handle, 0),
            (&a.style_preview.handle, 1),
            (&a.settings_status.handle, 0),
        ] {
            unsafe {
                SendMessageW(hwnd(handle), WM_SETFONT, fonts[index].handle as usize, 1);
            }
        }
        self.fonts.replace(fonts);
        for h in [&a.text.handle, &a.draft.handle] {
            let pad = px(12, d);
            unsafe {
                let right = if h == &a.text.handle { px(40, d) } else { pad };
                SendMessageW(hwnd(h), EM_SETMARGINS, 3, (pad | (right << 16)) as isize);
            }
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
            &a.latest_copy.handle,
            &a.pointed_copy.handle,
            &a.text.handle,
            &a.draft.handle,
            &a.copy_button.handle,
            &a.all_button.handle,
            &a.clear_button.handle,
            &a.smaller_button.handle,
            &a.larger_button.handle,
            &a.dictation_button.handle,
            &a.spoken_button.handle,
            &a.opacity_slider.handle,
            &a.opacity_reset.handle,
            &a.style_button.handle,
            &a.caption_lines.handle,
            &a.captions_lock.handle,
            &a.translate.handle,
            &a.translate_target.handle,
            &a.translate_position.handle,
            &a.recover_button.handle,
            &a.shortcut.handle,
            &a.save_button.handle,
            &a.cancel.handle,
            &a.mode_button.handle,
            &a.f8_button.handle,
            &a.sounds_button.handle,
            &a.test_sound_button.handle,
            &a.position_button.handle,
            &a.wave_button.handle,
            &a.reset_position_button.handle,
            &a.cancel_position_button.handle,
            &a.review_feedback.handle,
            &a.phrase_button.handle,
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
        a.smaller_button.set_enabled(self.zoom.get() > -2);
        a.larger_button.set_enabled(self.zoom.get() < 5);
        Ok(())
    }
    pub fn zoom(&self, a: &App, delta: i32) {
        let viewport = crate::transcript_view::Viewport::capture(&a.text);
        self.zoom.set((self.zoom.get() + delta).clamp(-2, 5));
        if let Err(e) = self.set_fonts(a, dpi(hwnd(&a.window.handle))) {
            a.status.set_text(&format!("Cannot resize text: {e}"));
        }
        viewport.restore(&a.text);
    }
    pub fn toggle(&self, a: &App) {
        self.reading.set(!self.reading.get());
        self.layout(a);
        unsafe {
            InvalidateRect(hwnd(&a.window.handle), null(), 1);
        }
    }
    pub fn reading(&self) -> bool {
        self.reading.get()
    }
    fn rail(&self) -> i32 {
        if self.reading.get() || self.narrow.get() {
            0
        } else {
            288
        }
    }
    pub fn high_contrast(&self) -> bool {
        self.hc.get()
    }
    pub fn layout(&self, a: &App) {
        self.layout_at_dpi(a, dpi(hwnd(&a.window.handle)));
    }
    pub(crate) fn layout_at_dpi(&self, a: &App, d: i32) {
        if self.layout_busy.replace(true) {
            return;
        }
        let win = hwnd(&a.window.handle);
        let focus = unsafe { GetFocus() };
        let owned_focus = unsafe { IsChild(win, focus) != 0 && GetForegroundWindow() == win };
        self.place_controls(a, d);
        self.layout_busy.set(false);
        if owned_focus && unsafe { GetForegroundWindow() == win } {
            let current = unsafe { GetFocus() };
            if unsafe {
                IsChild(win, current) == 0
                    || IsWindowVisible(current) == 0
                    || IsWindowEnabled(current) == 0
            } {
                if unsafe { IsWindowVisible(focus) != 0 && IsWindowEnabled(focus) != 0 } {
                    unsafe {
                        SetFocus(focus);
                    }
                } else if a.picker.open.get() {
                    a.refresh_button.set_focus();
                } else if a.settings_open.get() {
                    a.settings_button.set_focus();
                } else {
                    a.panel_button.set_focus();
                }
            }
        }
    }

    fn place_controls(&self, a: &App, d: i32) {
        let win = hwnd(&a.window.handle);
        let mut r = RECT::default();
        unsafe {
            GetClientRect(win, &mut r);
        }
        let w = r.right * 96 / d;
        const BAR: i32 = 53;
        let h = r.bottom * 96 / d - BAR;
        self.narrow.set(w < 775);
        let small = self.narrow.get();
        let reading = self.reading.get();
        let picking = a.picker.open.get();
        let settings = a.settings_open.get();
        let controls = !reading && !picking && !settings;
        let transcript = (!small || reading) && !picking && !settings;
        let active = a.active.borrow().is_some();
        let draft_visible = transcript && active;
        let rail = if small { w } else { 288 };
        let x = if controls && !small { rail + 24 } else { 22 };
        let rw = w - x - 22;
        let p = |c: &nwg::ControlHandle, x, y, w, h| place(c, d, x, y + BAR, w, h);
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
                &a.scope.handle,
                &a.backend.handle,
            ],
            controls,
        );
        vis(
            &[
                &a.transcript_label.handle,
                &a.text.handle,
                &a.smaller_button.handle,
                &a.larger_button.handle,
            ],
            transcript,
        );
        vis(
            &[
                &a.panel_button.handle,
                &a.source_state.handle,
                &a.status.handle,
            ],
            !picking && !settings,
        );
        if !transcript {
            vis(&[&a.latest_copy.handle, &a.pointed_copy.handle], false);
        }
        vis(
            &[
                &a.entire_pc.handle,
                &a.back.handle,
                &a.refresh_button.handle,
                &a.picker_title.handle,
                &a.picker_note.handle,
                &a.picker_hint.handle,
            ],
            picking,
        );
        let dictation = settings && a.dictation_page.get();
        let placing = a.placement_panel.borrow().is_some();
        vis(&[&a.reset_position_button.handle], dictation && !placing);
        vis(&[&a.cancel_position_button.handle], dictation && placing);
        vis(
            &[&a.review_feedback.handle],
            settings
                && !a.style_page.get()
                && a.feedback.borrow().current().0 == crate::feedback::Tone::Error,
        );
        let general = settings && !dictation && !a.style_page.get();
        let style = settings && a.style_page.get();
        a.review_feedback.set_enabled(
            (general || dictation)
                && a.feedback.borrow().current().0 == crate::feedback::Tone::Error,
        );
        a.reset_position_button.set_enabled(
            dictation && !placing && !active && a.panel_options.get().position.is_some(),
        );
        a.cancel_position_button.set_enabled(dictation && placing);
        a.opacity_reset
            .set_enabled(general && !self.hc.get() && a.opacity.get() != 100);
        a.test_sound_button
            .set_enabled(dictation && !a.muted.get() && a.controller.borrow().is_some());
        a.style_reset.set_enabled(
            style && a.caption_style.get() != crate::floating_captions::CaptionStyle::default(),
        );
        for (page, buttons) in [
            (
                picking && !active,
                &[&a.entire_pc, &a.back, &a.refresh_button][..],
            ),
            (!settings && !picking, &[&a.panel_button][..]),
            (
                general,
                &[
                    &a.dictation_button,
                    &a.style_button,
                    &a.caption_lines,
                    &a.translate,
                    &a.spoken_button,
                ][..],
            ),
            (dictation, &[&a.wave_button][..]),
            (
                style && !self.hc.get(),
                &[
                    &a.style_text,
                    &a.style_outline,
                    &a.style_width,
                    &a.style_shadow,
                ][..],
            ),
        ] {
            for button in buttons {
                button.set_enabled(page);
            }
        }
        a.targets.set_enabled(controls && !active);
        a.start_button
            .set_enabled(!settings && !picking && !active && a.picker.selected.borrow().is_some());
        a.smaller_button
            .set_enabled(transcript && self.zoom.get() > -2);
        a.larger_button
            .set_enabled(transcript && self.zoom.get() < 5);
        a.prev.set_enabled(picking && a.picker.has_previous());
        a.next.set_enabled(picking && a.picker.has_next());
        a.opacity_slider.set_enabled(general && !self.hc.get());
        a.captions_lock
            .set_enabled(general && a.floating.is_visible());
        a.style_smaller
            .set_enabled(style && a.caption_style.get().size > 12);
        a.style_larger
            .set_enabled(style && a.caption_style.get().size < 36);
        let controller = a.controller.borrow().is_some();
        a.mode_button
            .set_enabled(dictation && !a.editing.get() && controller);
        a.sounds_button.set_enabled(
            dictation && !a.editing.get() && controller && (!active || a.stop_button.enabled()),
        );
        a.phrase_button.set_enabled(dictation && controller);
        a.position_button.set_enabled(dictation && !active);
        a.save_button.set_enabled(dictation && controller);
        a.shortcut.set_enabled(dictation && controller);
        a.cancel.set_enabled(dictation && a.editing.get());
        a.f8_button
            .set_enabled(dictation && !a.editing.get() && a.shortcut.text() != "F8");
        vis(
            &[
                &a.hold_label.handle,
                &a.shortcut.handle,
                &a.save_button.handle,
                &a.sounds_button.handle,
                &a.delivery_status.handle,
                &a.mode_button.handle,
                &a.test_sound_button.handle,
                &a.position_button.handle,
                &a.wave_button.handle,
                &a.phrase_button.handle,
            ],
            dictation,
        );
        vis(
            &[&a.f8_button.handle],
            dictation && !a.editing.get() && a.shortcut.text() != "F8",
        );
        vis(&[&a.cancel.handle], dictation && a.editing.get());
        unsafe {
            let edit = hwnd(&a.shortcut.handle);
            let style = GetWindowLongW(edit, GWL_STYLE) as u32;
            let wanted = if a.editing.get() {
                style | WS_TABSTOP
            } else {
                style & !WS_TABSTOP
            };
            if style != wanted {
                SetWindowLongW(edit, GWL_STYLE, wanted as i32);
            }
        }
        let count = a.picker.rows();
        vis(&[&a.draft.handle, &a.draft_label.handle], draft_visible);
        vis(
            &[
                &a.copy_button.handle,
                &a.all_button.handle,
                &a.clear_button.handle,
                &a.start_button.handle,
                &a.stop_button.handle,
            ],
            !settings && !picking,
        );
        a.sync_transcript_actions();
        vis(
            &[&a.prev.handle, &a.next.handle],
            picking && a.picker.pages() > 1,
        );
        for (i, b) in a.cards().iter().enumerate() {
            vis(&[&b.handle], picking && i < count);
            b.set_enabled(picking && i < count);
        }
        place(&a.brand.handle, d, 66, 13, (w - 341).clamp(95, 220), 28);
        place(&a.captions_button.handle, d, w - 264, 9, 139, 33);
        place(&a.settings_button.handle, d, w - 117, 9, 96, 33);
        vis(
            &[
                &a.settings_title.handle,
                &a.opacity_label.handle,
                &a.opacity_value.handle,
                &a.opacity_slider.handle,
                &a.opacity_reset.handle,
                &a.captions_label.handle,
                &a.dictation_button.handle,
                &a.caption_lines.handle,
                &a.translate.handle,
                &a.spoken_button.handle,
                &a.style_button.handle,
            ],
            general,
        );
        vis(
            &[&a.translate_target.handle, &a.translate_position.handle],
            general,
        );
        a.translate_target
            .set_enabled(general && a.translation_on.get());
        a.translate_position
            .set_enabled(general && a.translation_on.get());
        let recover = general && a.recovered.borrow().is_some();
        a.recover_button.set_enabled(recover);
        vis(&[&a.recover_button.handle], recover);
        vis(&[&a.captions_lock.handle], general);
        vis(&[&a.settings_version.handle], settings);
        vis(&[&a.settings_status.handle], general || dictation);
        vis(
            &[
                &a.style_text.handle,
                &a.style_outline.handle,
                &a.style_width.handle,
                &a.style_shadow.handle,
                &a.style_smaller.handle,
                &a.style_larger.handle,
                &a.style_size.handle,
                &a.style_reset.handle,
                &a.style_error.handle,
                &a.style_preview.handle,
            ],
            settings && a.style_page.get(),
        );
        if settings {
            let left = if small { 22 } else { (w / 8).clamp(32, 152) };
            let width = (w - 2 * left).min(770);
            vis(&[&a.settings_title.handle], true);
            p(
                &a.settings_title.handle,
                left,
                16,
                width - if active { 100 } else { 0 },
                40,
            );
            vis(&[&a.source_state.handle], a.active.borrow().is_some());
            p(&a.source_state.handle, left, 57, width - 100, 22);
            let active = a.active.borrow().is_some();
            p(&a.settings_version.handle, w - 16 - 128, h - 28, 128, 22);
            vis(&[&a.stop_button.handle], active);
            if active {
                p(&a.stop_button.handle, left + width - 85, 24, 85, 34);
            }
            if dictation {
                let col = ((width - 44) / 2).min(210);
                p(&a.hold_label.handle, left + 14, 78, width - 28, 25);
                p(&a.shortcut.handle, left + 14, 106, col, 34);
                p(&a.save_button.handle, left + 22 + col, 106, 85, 34);
                p(&a.cancel.handle, left + 113 + col, 106, 80, 34);
                p(&a.mode_button.handle, left + 14, 147, col, 34);
                p(&a.f8_button.handle, left + 22 + col, 147, col, 34);
                p(&a.delivery_status.handle, left + 14, 187, width - 28, 51);
                p(&a.sounds_button.handle, left + 14, 250, col, 33);
                p(&a.test_sound_button.handle, left + 22 + col, 250, col, 33);
                p(&a.position_button.handle, left + 14, 290, col, 33);
                for ctl in [&a.reset_position_button, &a.cancel_position_button] {
                    p(&ctl.handle, left + 22 + col, 290, col, 33);
                }
                p(&a.wave_button.handle, left + 14, 330, col, 33);
                a.position_button.set_enabled(!active && !a.editing.get());
                p(&a.phrase_button.handle, left + 22 + col, 330, col, 33);
                a.phrase_button.set_enabled(a.controller.borrow().is_some());
                let review = if a.review_feedback.visible() { 105 } else { 0 };
                p(
                    &a.settings_status.handle,
                    left + 14,
                    375,
                    width - 28 - review,
                    (h - 409).clamp(38, 72),
                );
                p(&a.review_feedback.handle, left + width - 111, 375, 100, 32);
                return;
            }
            if a.style_page.get() {
                let half = (width - 12) / 2;
                p(&a.style_preview.handle, left, 87, width, 122);
                p(&a.style_text.handle, left, 224, half, 38);
                p(&a.style_outline.handle, left + half + 12, 224, half, 38);
                p(&a.style_width.handle, left, 272, half, 38);
                p(&a.style_shadow.handle, left + half + 12, 272, half, 38);
                p(&a.style_size.handle, left, 328, 104, 28);
                p(&a.style_smaller.handle, left + 110, 321, 82, 38);
                p(&a.style_larger.handle, left + 200, 321, 82, 38);
                p(&a.style_reset.handle, left, 374, 170, 38);
                p(&a.style_error.handle, left, 420, width, 52);
                return;
            }
            p(&a.dictation_button.handle, left + 14, 78, 132, 34);
            p(
                &a.spoken_button.handle,
                left + 152,
                78,
                width.min(400) - 152,
                34,
            );
            p(&a.opacity_label.handle, left + 14, 140, width - 110, 26);
            p(&a.opacity_value.handle, left + width - 78, 140, 58, 26);
            p(&a.opacity_slider.handle, left + 14, 169, width - 172, 34);
            p(&a.opacity_reset.handle, left + width - 147, 169, 129, 34);
            p(&a.captions_label.handle, left + 18, 212, width - 180, 28);
            p(&a.style_button.handle, left + 14, 260, 134, 36);
            p(&a.caption_lines.handle, left + 154, 260, 88, 36);
            p(
                &a.captions_lock.handle,
                left + 248,
                260,
                width.min(406) - 248,
                36,
            );
            p(&a.translate.handle, left + 14, 309, 148, 36);
            p(&a.translate_target.handle, left + 168, 309, 117, 36);
            p(&a.translate_position.handle, left + 291, 309, 110, 36);
            let footer_y = h - 28;
            let last_row = 410.min(footer_y - 40);
            p(&a.recover_button.handle, left + 14, last_row, 142, 34);
            let status_y = last_row + 39;
            let version_x = w - 16 - 128;
            let status_w = if footer_y < status_y + 45 {
                width.min(version_x - left - 8)
            } else {
                width
            };
            let status_inset = (76 - left).max(0);
            p(
                &a.settings_status.handle,
                left + status_inset,
                status_y,
                status_w - status_inset - if a.review_feedback.visible() { 105 } else { 0 },
                45,
            );
            p(
                &a.review_feedback.handle,
                left + status_w - 102,
                status_y,
                100,
                32,
            );
            p(&a.settings_version.handle, version_x, footer_y, 128, 22);
            return;
        }
        if picking {
            let m = 24;
            let gap = 12;
            let cw = (w - 2 * m - gap) / 2;
            let grid_y = if small { 126 } else { 107 };
            let ch = (h - grid_y - 51 - gap) / 2;
            p(&a.picker_title.handle, m, 18, w - 145, 38);
            p(&a.picker_note.handle, m, 55, w - 2 * m, 23);
            p(&a.picker_hint.handle, m, 79, w - 2 * m, grid_y - 80);
            p(&a.back.handle, w - 113, 23, 89, 34);
            let cards = [&a.entire_pc, &a.card0, &a.card1, &a.card2];
            let mut rects = Vec::new();
            for (i, b) in cards.iter().enumerate() {
                let x = m + i as i32 % 2 * (cw + gap);
                let y = grid_y + i as i32 / 2 * (ch + gap);
                p(&b.handle, x, y, cw, ch);
                if i > 0 {
                    rects.push(RECT {
                        left: px(x + 8, d),
                        top: px(BAR + y + 8, d),
                        right: px(x + cw - 8, d),
                        bottom: px(BAR + y + ch - 40, d),
                    });
                }
            }
            p(&a.refresh_button.handle, m, h - 44, 95, 32);
            p(&a.prev.handle, w - 219, h - 44, 95, 32);
            p(&a.next.handle, w - 119, h - 44, 95, 32);
            a.picker.thumbnails(a, &rects);
            return;
        }
        let sw = rail - 40;
        p(&a.title.handle, 20, 24, sw, 28);
        p(&a.targets.handle, 20, 63, sw, 52);
        p(&a.scope.handle, 20, 122, sw, 25);
        p(&a.backend.handle, 20, 152, sw, if small { 27 } else { 38 });
        if transcript {
            p(&a.transcript_label.handle, x, 17, rw - 193, 40);
            p(&a.panel_button.handle, w - 170, 19, 148, 32);
            p(&a.source_state.handle, x, 58, rw - 165, 22);
            p(&a.status.handle, x, 82, rw - 165, 36);
            p(&a.start_button.handle, w - 181, 66, 76, 34);
            p(&a.stop_button.handle, w - 98, 66, 76, 34);
            let viewport = crate::transcript_view::Viewport::capture(&a.text);
            let bottom = if draft_visible {
                h - 181
            } else if rw < 560 {
                h - 102
            } else {
                h - 68
            };
            p(&a.text.handle, x, 119, rw, (bottom - 119).max(62));
            viewport.restore(&a.text);
            a.layout_paragraphs(d);
            let y = h - 166;
            p(&a.draft_label.handle, x, y, 111, 24);
            let compact_actions = rw < 560;
            p(
                &a.draft.handle,
                x,
                y + 30,
                rw,
                if compact_actions { 42 } else { 62 },
            );
            let action_y = if compact_actions { h - 88 } else { h - 53 };
            p(&a.copy_button.handle, x, action_y, 133, 34);
            p(&a.all_button.handle, x + 140, action_y, 96, 34);
            p(&a.clear_button.handle, x + 248, action_y, 138, 34);
            p(&a.smaller_button.handle, w - 155, h - 53, 63, 34);
            p(&a.larger_button.handle, w - 86, h - 53, 64, 34);
        } else {
            p(&a.source_state.handle, 20, h - 165, w - 40, 22);
            p(&a.status.handle, 20, h - 139, w - 40, 38);
            p(&a.panel_button.handle, w - 180, h - 93, 160, 33);
            let x = (w - 393).clamp(20, 68);
            p(&a.copy_button.handle, x, h - 48, 132, 34);
            p(&a.all_button.handle, x + 138, h - 48, 92, 34);
            p(&a.clear_button.handle, x + 240, h - 48, 138, 34);
        }
        let label = if reading {
            "Capture controls"
        } else if small {
            "Show transcript"
        } else {
            "Reading view"
        };
        if a.panel_button.text() != label {
            a.panel_button.set_text(label);
        }
        if controls {
            let width = ((sw - 8) / 2).min(160);
            p(&a.start_button.handle, 20, 202, width, 42);
            p(&a.stop_button.handle, 28 + width, 202, width, 42);
        }
    }

    pub fn message(&self, a: &App, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        let win = hwnd(&a.window.handle);
        match msg {
            WM_COMMAND if lp == 0 && wp as i32 == IDCANCEL => {
                a.escape();
                Some(0)
            }
            WM_COMMAND | WM_HSCROLL
                if lp != 0
                    && (msg == WM_HSCROLL || wp >> 16 == BN_CLICKED as usize)
                    && unsafe {
                        IsWindowVisible(lp as HWND) == 0 || IsWindowEnabled(lp as HWND) == 0
                    } =>
            {
                Some(0)
            }
            TRANSCRIPT_ACTIONS => {
                a.sync_transcript_actions();
                Some(0)
            }
            WM_SIZE => {
                if wp != SIZE_MINIMIZED as usize {
                    self.layout(a);
                } else {
                    a.picker.clear_previews();
                }
                None
            }
            WM_TIMER if wp == crate::picker::VALIDATE => {
                a.picker.check(a);
                if a.floating.is_visible() != (a.captions_button.text() == "Hide captions") {
                    a.caption_controls();
                }
                Some(0)
            }
            WM_TIMER if wp == crate::preferences::SAVE_TIMER => {
                a.store_opacity();
                Some(0)
            }
            WM_TIMER if wp == crate::picker::FADE => {
                unsafe {
                    if a.picker
                        .changed
                        .get()
                        .is_none_or(|t| t.elapsed().as_millis() > 160)
                    {
                        a.picker.changed.set(None);
                        KillTimer(win, wp);
                    }
                    InvalidateRect(hwnd(&a.targets.handle), null(), 0);
                }
                Some(0)
            }
            WM_GETMINMAXINFO => {
                let info = unsafe { &mut *(lp as *mut MINMAXINFO) };
                let d = dpi(win);
                info.ptMinTrackSize.x = px(475, d);
                info.ptMinTrackSize.y = px(565, d);
                Some(0)
            }
            WM_DPICHANGED => {
                let viewport = crate::transcript_view::Viewport::capture(&a.text);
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
                let d = ((wp & 0xffff) as i32).max(96);
                if let Err(e) = self.set_fonts(a, d) {
                    a.status.set_text(&e.to_string());
                }
                self.layout_at_dpi(a, d);
                viewport.restore(&a.text);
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
                self.layout(a);
                Some(0)
            }
            _ if self.hc.get() => None,
            WM_NOTIFY if lp != 0 => unsafe {
                let hdr = &*(lp as *const NMHDR);
                if hdr.hwndFrom != hwnd(&a.opacity_slider.handle) || hdr.code != NM_CUSTOMDRAW {
                    return None;
                }
                let draw = &*(lp as *const NMCUSTOMDRAW);
                if draw.dwDrawStage == CDDS_PREPAINT {
                    return Some(CDRF_NOTIFYITEMDRAW as isize);
                }
                if draw.dwDrawStage != CDDS_ITEMPREPAINT {
                    return None;
                }
                let dc = draw.hdc;
                let saved = SaveDC(dc);
                let fill = |r: &RECT, col| {
                    SetDCBrushColor(dc, col);
                    FillRect(dc, r, GetStockObject(DC_BRUSH));
                };
                match draw.dwItemSpec as u32 {
                    TBCD_CHANNEL => {
                        let mut channel = draw.rc;
                        let mid = (channel.top + channel.bottom) / 2;
                        channel.top = mid - 2;
                        channel.bottom = mid + 2;
                        fill(&channel, EDGE);
                        let mut thumb = RECT::default();
                        SendMessageW(hdr.hwndFrom, TBM_GETTHUMBRECT, 0, (&raw mut thumb) as isize);
                        channel.right =
                            ((thumb.left + thumb.right) / 2).clamp(channel.left, channel.right);
                        fill(&channel, ACCENT);
                    }
                    TBCD_THUMB => {
                        fill(
                            &draw.rc,
                            if GetFocus() == hdr.hwndFrom {
                                FOCUS
                            } else {
                                INK
                            },
                        );
                    }
                    _ => {
                        RestoreDC(dc, saved);
                        return None;
                    }
                }
                RestoreDC(dc, saved);
                Some(CDRF_SKIPDEFAULT as isize)
            },
            WM_ERASEBKGND => {
                let cs = self.colors.borrow();
                let c = cs.as_ref()?;
                let mut r = RECT::default();
                unsafe {
                    GetClientRect(win, &mut r);
                    FillRect(wp as HDC, &r, c.canvas.0);
                    if !self.reading.get() && !a.picker.open.get() && !a.settings_open.get() {
                        if !self.narrow.get() {
                            r.right = px(self.rail(), dpi(win));
                        }
                        FillRect(wp as HDC, &r, c.rail.0);
                    }
                    let settings = a.settings_open.get();
                    let compact = self.narrow.get();
                    if !a.picker.open.get()
                        && (settings || !self.reading.get())
                        && !(settings && compact && a.style_page.get())
                    {
                        let mut info = BITMAPINFO::default();
                        info.bmiHeader = BITMAPINFOHEADER {
                            biSize: size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: 104,
                            biHeight: -104,
                            biPlanes: 1,
                            biBitCount: 24,
                            ..Default::default()
                        };
                        let d = dpi(win);
                        let size = if compact {
                            44
                        } else if settings {
                            (r.right * 96 / d / 8 - 24).clamp(44, 96)
                        } else {
                            96
                        };
                        let z = px(size, d);
                        let original = include_bytes!("../assets/stolas/margin.bgr");
                        static ON_CANVAS: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
                        let pixels: &[u8] = if settings {
                            ON_CANVAS.get_or_init(|| {
                                original
                                    .iter()
                                    .enumerate()
                                    .map(|(i, &v)| v.saturating_sub([12, 12, 13][i % 3]))
                                    .collect()
                            })
                        } else {
                            original
                        };
                        let old = SetStretchBltMode(wp as HDC, COLORONCOLOR);
                        StretchDIBits(
                            wp as HDC,
                            px(if compact { 8 } else { 16 }, d),
                            r.bottom - z - px(if compact { 8 } else { 14 }, d),
                            z,
                            z,
                            0,
                            0,
                            104,
                            104,
                            pixels.as_ptr().cast(),
                            &info,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                        if old != 0 {
                            SetStretchBltMode(wp as HDC, old);
                        }
                    }
                    let mut client = RECT::default();
                    GetClientRect(win, &mut client);
                    let d = dpi(win);
                    if a.settings_open.get() {
                        let w = client.right * 96 / d;
                        let left = if self.narrow.get() {
                            22
                        } else {
                            (w / 8).clamp(32, 152)
                        };
                        let width = (w - 2 * left).min(770);
                        let cards: &[(i32, i32)] = if a.style_page.get() {
                            &[]
                        } else if a.dictation_page.get() {
                            &[(119, 305), (306, 452)]
                        } else {
                            &[(182, 262), (264, 416)]
                        };
                        for &(y, end) in cards {
                            let card = RECT {
                                left: px(left, d),
                                top: px(y, d),
                                right: px(left + width, d),
                                bottom: px(end, d),
                            };
                            FillRect(wp as HDC, &card, c.field.0);
                        }
                    }
                    client.bottom = px(53, d);
                    if !a.settings_open.get() && !a.picker.open.get() {
                        let button = hwnd(&a.copy_button.handle);
                        let mut bar = RECT::default();
                        GetWindowRect(button, &mut bar);
                        MapWindowPoints(null_mut(), win, (&raw mut bar).cast(), 2);
                        bar.left -= px(6, d);
                        bar.right = bar.left + px(398, d);
                        bar.top -= px(5, d);
                        bar.bottom += px(5, d);
                        FillRect(wp as HDC, &bar, c.field.0);
                    }
                    FillRect(wp as HDC, &client, c.rail.0);
                    let rule = RECT {
                        left: px(18, d),
                        right: px(60, d),
                        top: client.bottom - px(2, d),
                        bottom: client.bottom,
                    };
                    SetDCBrushColor(wp as HDC, PIGMENT);
                    FillRect(wp as HDC, &rule, GetStockObject(DC_BRUSH));
                    let icon = SendMessageW(win, WM_GETICON, ICON_BIG as usize, 0) as HICON;
                    if !icon.is_null() {
                        DrawIconEx(
                            wp as HDC,
                            px(18, d),
                            px(5, d),
                            icon,
                            px(42, d),
                            px(42, d),
                            0,
                            null_mut(),
                            DI_NORMAL,
                        );
                    }
                    let focus = GetFocus();
                    if [
                        &a.text.handle,
                        &a.draft.handle,
                        &a.targets.handle,
                        &a.opacity_label.handle,
                        &a.opacity_value.handle,
                        &a.captions_label.handle,
                        &a.opacity_slider.handle,
                        &a.shortcut.handle,
                    ]
                    .iter()
                    .any(|h| hwnd(h) == focus)
                    {
                        GetWindowRect(focus, &mut r);
                        MapWindowPoints(null_mut(), win, (&raw mut r).cast(), 2);
                        InflateRect(&mut r, 2, 2);
                        let brush = GetStockObject(DC_BRUSH);
                        SetDCBrushColor(wp as HDC, FOCUS);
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
                    &a.hold_label.handle,
                    &a.delivery_status.handle,
                    &a.opacity_label.handle,
                    &a.opacity_value.handle,
                    &a.captions_label.handle,
                    &a.opacity_slider.handle,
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
                    &a.entire_pc.handle,
                    &a.brand.handle,
                ]
                .iter()
                .any(|h| hwnd(h) == child)
                    || self.narrow.get()
                        && !self.reading.get()
                        && !a.settings_open.get()
                        && !a.picker.open.get();
                let (bg, brush) = if field {
                    (FIELD, c.field.0)
                } else if left {
                    (RAIL, c.rail.0)
                } else {
                    (CANVAS, c.canvas.0)
                };
                let color = if child == hwnd(&a.settings_status.handle) {
                    match a.feedback.borrow().current().0 {
                        crate::feedback::Tone::Error => crate::palette::ERROR,
                        crate::feedback::Tone::Success => SUCCESS,
                        crate::feedback::Tone::Info => MUTED,
                    }
                } else if child == hwnd(&a.style_error.handle)
                    || child == hwnd(&a.status.handle) && a.display_failed.get()
                {
                    crate::palette::ERROR
                } else if child == hwnd(&a.status.handle) && a.showing_backlog.get() {
                    WARNING
                } else if child == hwnd(&a.source_state.handle) {
                    if a.active.borrow().is_some() {
                        SUCCESS
                    } else {
                        MUTED
                    }
                } else if child == hwnd(&a.backend.handle) {
                    INFO
                } else if child == hwnd(&a.draft_label.handle) {
                    ACCENT
                } else if [
                    &a.scope.handle,
                    &a.settings_version.handle,
                    &a.backend.handle,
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
            let pc = handle == hwnd(&a.entire_pc.handle);
            let card = pc || a.cards().iter().any(|b| hwnd(&b.handle) == handle);
            let keys = handle == hwnd(&a.shortcut.handle);
            let source = handle == hwnd(&a.targets.handle);
            let primary = enabled
                && (handle == hwnd(&a.start_button.handle)
                    || source && a.picker.selected.borrow().is_none());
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
            let navigation = handle == hwnd(&a.captions_button.handle)
                || handle == hwnd(&a.settings_button.handle);
            let current = (handle == hwnd(&a.captions_button.handle) && a.floating.is_visible())
                || (handle == hwnd(&a.settings_button.handle) && a.settings_open.get())
                || (handle == hwnd(&a.sounds_button.handle) && !a.muted.get())
                || (handle == hwnd(&a.captions_lock.handle) && a.floating.is_click_through())
                || (card
                    && a.picker
                        .selected_card(a.cards().iter().position(|b| hwnd(&b.handle) == handle)));
            let bg = if keys {
                if a.editing.get() { FIELD } else { RAIL }
            } else if source && a.picker.changed.get().is_some() {
                let elapsed = a
                    .picker
                    .changed
                    .get()
                    .unwrap()
                    .elapsed()
                    .as_millis()
                    .min(160) as u32;
                fade_selection(elapsed)
            } else if current && !pressed {
                SELECTED
            } else if pressed {
                PRESSED
            } else if primary {
                if hovered { ACCENT_HOVER } else { ACCENT }
            } else if hovered {
                HOVER
            } else {
                BUTTON
            };
            if navigation || card || source {
                let under = if navigation || source { RAIL } else { CANVAS };
                fill(&r, under);
                let b = SelectObject(dc, brush);
                let p = SelectObject(dc, GetStockObject(NULL_PEN));
                SetDCBrushColor(dc, bg);
                let rounding = px(if card { 16 } else { 12 }, dpi(handle));
                RoundRect(dc, 0, 0, r.right, r.bottom, rounding, rounding);
                SelectObject(dc, p);
                SelectObject(dc, b);
            } else {
                fill(&r, bg);
            }
            if current {
                let mark = RECT {
                    left: 2,
                    top: r.bottom / 3,
                    right: 2 + px(3, dpi(handle)),
                    bottom: 2 * r.bottom / 3,
                };
                fill(&mark, ACCENT);
            }
            let mut txt = r;
            let mut name = [0u16; 512];
            let n = GetWindowTextW(handle, name.as_mut_ptr(), 512);
            let font = SendMessageW(handle, WM_GETFONT, 0, 0);
            SelectObject(dc, font as _);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(
                dc,
                if primary && !pressed {
                    CANVAS
                } else if enabled {
                    INK
                } else {
                    DISABLED
                },
            );
            let d = dpi(handle);
            let glyph = if card || source {
                Some(if pc || source && a.is_entire_pc() {
                    Glyph::Monitor
                } else {
                    Glyph::Window
                })
            } else {
                [
                    (
                        &a.settings_button.handle,
                        if a.settings_open.get() {
                            Glyph::Back
                        } else {
                            Glyph::Settings
                        },
                    ),
                    (&a.captions_button.handle, Glyph::Captions),
                    (&a.start_button.handle, Glyph::Play),
                    (&a.stop_button.handle, Glyph::Stop),
                    (&a.refresh_button.handle, Glyph::Refresh),
                    (&a.panel_button.handle, Glyph::Read),
                    (&a.copy_button.handle, Glyph::Selection),
                    (&a.all_button.handle, Glyph::Copy),
                    (&a.clear_button.handle, Glyph::Clear),
                    (&a.sounds_button.handle, Glyph::Keyboard),
                    (
                        &a.save_button.handle,
                        if a.editing.get() {
                            Glyph::Save
                        } else {
                            Glyph::Edit
                        },
                    ),
                    (&a.cancel.handle, Glyph::Cancel),
                    (&a.prev.handle, Glyph::Back),
                    (&a.next.handle, Glyph::Next),
                    (&a.back.handle, Glyph::Back),
                    (&a.opacity_reset.handle, Glyph::Reset),
                    (&a.dictation_button.handle, Glyph::Keyboard),
                    (&a.style_button.handle, Glyph::Settings),
                    (&a.position_button.handle, Glyph::Move),
                    (
                        &a.captions_lock.handle,
                        if a.floating.is_click_through() {
                            Glyph::Unlock
                        } else {
                            Glyph::Lock
                        },
                    ),
                    (&a.caption_lines.handle, Glyph::Lines),
                ]
                .into_iter()
                .find(|(h, _)| hwnd(h) == handle)
                .map(|(_, g)| g)
            };
            if let Some(glyph) = glyph {
                let side = px(if card { 48 } else { 18 }, d);
                let (x, y) = if card {
                    ((r.right - side) / 2, (r.bottom - px(38, d) - side) / 2)
                } else {
                    (px(7, d), (r.bottom - side) / 2)
                };
                glyph.draw(
                    dc,
                    x,
                    y,
                    side,
                    if !enabled {
                        DISABLED
                    } else if primary && !pressed {
                        CANVAS
                    } else if current || card || source {
                        ACCENT
                    } else {
                        INK
                    },
                );
                if card {
                    txt.top = r.bottom - px(38, d);
                    txt.left += px(12, d);
                    txt.right -= px(12, d);
                } else {
                    txt.left += px(27, d);
                    txt.right -= px(3, d);
                }
            }
            if keys {
                let s = String::from_utf16_lossy(&name[..n as usize]);
                let mut x = px(2, d);
                for key in s
                    .split('+')
                    .filter(|s| !s.is_empty())
                    .chain(if s.is_empty() { Some("Not set") } else { None })
                {
                    let chars = wide(key);
                    let mut sz = Default::default();
                    GetTextExtentPoint32W(dc, chars.as_ptr(), (chars.len() - 1) as i32, &mut sz);
                    let mut tile = RECT {
                        left: x,
                        top: px(6, d),
                        right: x + sz.cx + px(11, d),
                        bottom: r.bottom - px(6, d),
                    };
                    fill(&tile, if a.editing.get() { ACCENT } else { BUTTON });
                    SetTextColor(dc, if a.editing.get() { CANVAS } else { INK });
                    DrawTextW(
                        dc,
                        chars.as_ptr(),
                        (chars.len() - 1) as i32,
                        &mut tile,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                    );
                    x = tile.right + px(4, d);
                }
            } else {
                DrawTextW(
                    dc,
                    name.as_ptr(),
                    n,
                    &mut txt,
                    DT_SINGLELINE
                        | DT_VCENTER
                        | DT_END_ELLIPSIS
                        | if card || source {
                            DT_LEFT | DT_NOPREFIX
                        } else {
                            DT_CENTER
                        },
                );
            }
            if GetFocus() == handle {
                InflateRect(&mut r, -2, -2);
                SetDCBrushColor(dc, CANVAS);
                FrameRect(dc, &r, brush);
                InflateRect(&mut r, -1, -1);
                SetDCBrushColor(dc, FOCUS);
                FrameRect(dc, &r, brush);
                InflateRect(&mut r, -1, -1);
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
