use crate::{
    App,
    appearance::hwnd,
    floating_captions::{CaptionShadow, CaptionStyle},
};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    UI::{Controls::Dialogs::*, HiDpi::GetDpiForWindow, WindowsAndMessaging::GetClientRect},
};

impl App {
    pub(crate) fn load_caption_style(&self) {
        match CaptionStyle::load() {
            Ok(style) => self.caption_style.set(style),
            Err(e) => self
                .style_error
                .set_text(&format!("Saved style unavailable. Using defaults: {e:#}")),
        }
        self.refresh_style();
    }
    pub(crate) fn refresh_style(&self) {
        let s = self.caption_style.get();
        self.floating.set_style(s);
        let system = self.appearance.high_contrast();
        if system {
            self.style_text.set_text("Text: system color");
            self.style_outline.set_text("Outline: off");
            self.style_width.set_text("Outline width: off");
            self.style_shadow.set_text("Shadow: off");
        } else {
            self.style_text
                .set_text(&format!("Text color: #{:06X}", s.text_rgb));
            self.style_outline
                .set_text(&format!("Outline color: #{:06X}", s.outline_rgb));
            self.style_width
                .set_text(&format!("Outline width: {}", s.outline_width));
            self.style_shadow
                .set_text(&format!("Shadow: {:?}", s.shadow));
        }
        for ctl in [
            &self.style_text,
            &self.style_outline,
            &self.style_width,
            &self.style_shadow,
        ] {
            ctl.set_enabled(!system);
        }
        self.style_reset.set_enabled(s != CaptionStyle::default());
        self.style_size.set_text(&format!("Size: {} pt", s.size));
        self.style_smaller.set_enabled(s.size > 12);
        self.style_larger.set_enabled(s.size < 36);
        unsafe {
            InvalidateRect(hwnd(&self.style_preview.handle), null(), 1);
        }
    }
    fn change_style(&self, change: impl FnOnce(&mut CaptionStyle)) {
        let mut s = self.caption_style.get();
        change(&mut s);
        self.caption_style.set(s);
        self.refresh_style();
        match s.save() {
            Ok(()) => self.style_error.set_text(""),
            Err(e) => self
                .style_error
                .set_text(&format!("Changed for this session only: {e:#}")),
        }
    }
    pub(crate) fn subtitle_settings(&self) {
        self.end_placement();
        let open = !self.style_page.get();
        self.style_page.set(open);
        self.settings_title
            .set_text(if open { "Subtitle style" } else { "Settings" });
        self.appearance.layout(self);
        unsafe {
            RedrawWindow(
                hwnd(&self.window.handle),
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
        if open {
            if self.style_text.enabled() {
                self.style_text.set_focus()
            } else if self.style_smaller.enabled() {
                self.style_smaller.set_focus()
            } else {
                self.style_larger.set_focus()
            }
        } else {
            self.style_button.set_focus()
        }
    }
    fn choose_color(&self, outline: bool) {
        if self.appearance.high_contrast() {
            return;
        }
        let style = self.caption_style.get();
        let mut custom = [0xffffff; 16];
        let flip = crate::palette::color;
        let mut dlg = CHOOSECOLORW {
            lStructSize: size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: hwnd(&self.window.handle),
            rgbResult: flip(if outline {
                style.outline_rgb
            } else {
                style.text_rgb
            }),
            lpCustColors: custom.as_mut_ptr(),
            Flags: CC_RGBINIT | CC_FULLOPEN,
            ..Default::default()
        };
        unsafe {
            if ChooseColorW(&mut dlg) == 0 {
                let code = CommDlgExtendedError();
                if code != 0 {
                    self.style_error
                        .set_text(&format!("Could not open color picker ({code:#x})."))
                }
                return;
            }
        }
        let rgb = flip(dlg.rgbResult);
        self.change_style(|s| {
            if outline {
                s.outline_rgb = rgb
            } else {
                s.text_rgb = rgb
            }
        });
    }
    pub(crate) fn text_color(&self) {
        self.choose_color(false)
    }
    pub(crate) fn outline_color(&self) {
        self.choose_color(true)
    }
    pub(crate) fn outline_width(&self) {
        if self.appearance.high_contrast() {
            return;
        }
        self.change_style(|s| s.outline_width = (s.outline_width + 1) % 5)
    }
    pub(crate) fn caption_shadow(&self) {
        if self.appearance.high_contrast() {
            return;
        }
        self.change_style(|s| {
            s.shadow = match s.shadow {
                CaptionShadow::Off => CaptionShadow::Soft,
                CaptionShadow::Soft => CaptionShadow::Strong,
                CaptionShadow::Strong => CaptionShadow::Off,
            }
        })
    }
    pub(crate) fn smaller_captions(&self) {
        self.change_style(|s| s.size = s.size.saturating_sub(1).max(12))
    }
    pub(crate) fn larger_captions(&self) {
        self.change_style(|s| s.size = (s.size + 1).min(36))
    }
    pub(crate) fn reset_captions(&self) {
        self.change_style(|s| *s = CaptionStyle::default())
    }
    pub(crate) fn paint_style_preview(&self, h: HWND, msg: u32, wp: usize) {
        unsafe {
            let paint = msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_PAINT;
            let mut ps = PAINTSTRUCT::default();
            let dc = if paint {
                BeginPaint(h, &mut ps)
            } else {
                wp as HDC
            };
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            let half = r.right / 2;
            let b = GetStockObject(DC_BRUSH);
            for (l, end, col) in [(0, half, 0x41444e), (half, r.right, 0xb6aba3)] {
                SetDCBrushColor(dc, crate::palette::color(col));
                FillRect(
                    dc,
                    &RECT {
                        left: l,
                        right: end,
                        ..r
                    },
                    b,
                );
            }
            self.caption_style
                .get()
                .draw_preview(dc, r, GetDpiForWindow(h));
            if paint {
                EndPaint(h, &ps);
            }
        }
    }
}
