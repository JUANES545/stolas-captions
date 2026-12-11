use crate::{
    engine::Language,
    floating_captions::{CaptionStyle, FloatingCaptions, TranslationPosition},
    preferences,
    translation::{self, Worker},
};
use anyhow::{Context as _, Result};
use gpui_kit::component::slider::SliderState;
use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

pub fn hwnd(window: &Window) -> Result<HWND> {
    let handle = HasWindowHandle::window_handle(window).map_err(|e| anyhow::anyhow!("{e}"))?;
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        anyhow::bail!("Windows handle unavailable")
    };
    Ok(h.hwnd.get() as _)
}
pub fn high_contrast() -> bool {
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    unsafe {
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0) == 0
            || hc.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}
pub struct Appearance {
    pub slider: Entity<SliderState>,
    pub opacity: u8,
    pub strip: std::rc::Rc<FloatingCaptions>,
    pub style: CaptionStyle,
    pub lines: u8,
    pub translating: bool,
    pub english: bool,
    pub above: bool,
    latest: Option<(Language, String)>,
    confirmed: Option<(Language, String)>,
    wake: async_channel::Sender<()>,
    worker: Option<(&'static str, Worker)>,
}
impl Appearance {
    pub fn new(slider: Entity<SliderState>, wake: async_channel::Sender<()>) -> Self {
        Self {
            slider,
            opacity: 100,
            strip: Default::default(),
            style: Default::default(),
            lines: 2,
            translating: false,
            english: false,
            above: false,
            latest: None,
            confirmed: None,
            wake,
            worker: None,
        }
    }
    pub fn load(&mut self, window: &mut Window, cx: &mut App) -> Result<()> {
        self.style = CaptionStyle::load()?;
        self.strip.set_style(self.style);
        let value = preferences::load()?;
        self.set_opacity(if high_contrast() { 100 } else { value }, window)?;
        self.slider
            .update(cx, |s, cx| s.set_value(self.opacity as f32, window, cx));
        Ok(())
    }
    pub fn set_opacity(&mut self, n: u8, window: &Window) -> Result<()> {
        if n != self.opacity {
            preferences::apply(hwnd(window)?, n)?;
            self.opacity = n;
        }
        Ok(())
    }
    pub fn clear(&mut self) {
        self.worker.take();
        self.latest = None;
        self.confirmed = None;
        self.strip.clear();
    }
    pub fn position(&self) {
        self.strip
            .set_translation_position(self.translating.then_some(if self.above {
                TranslationPosition::Above
            } else {
                TranslationPosition::Below
            }));
    }
    pub fn settings_changed(&mut self) -> Result<()> {
        self.worker.take();
        self.position();
        let revision = self.strip.invalidate_translation();
        self.submit(revision)
    }
    pub fn caption(&mut self, text: &str, lang: Language, draft: bool) -> Result<()> {
        let revision = if draft {
            self.latest = (!text.is_empty()).then(|| (lang, text.to_owned()));
            self.strip.draft(text)
        } else {
            self.latest = None;
            self.confirmed = (!text.is_empty()).then(|| (lang, text.to_owned()));
            self.strip.confirm(text)
        };
        self.submit(revision)
    }
    fn submit(&mut self, rev: u64) -> Result<()> {
        if !self.translating {
            return Ok(());
        }
        let Some((lang, text)) = self.latest.as_ref().or(self.confirmed.as_ref()) else {
            return Ok(());
        };
        let Some(pair) = translation::pair(
            *lang,
            if self.english {
                Language::English
            } else {
                Language::Spanish
            },
        ) else {
            self.worker.take();
            return Ok(());
        };
        if self
            .worker
            .as_ref()
            .is_none_or(|(current, _)| *current != pair)
        {
            let path = std::env::current_exe()?
                .parent()
                .context("Application directory unavailable")?
                .join("translation");
            let wake = self.wake.clone();
            self.worker = Some((
                pair,
                Worker::new(path, pair, move || {
                    let _ = wake.try_send(());
                })?,
            ));
        }
        self.worker.as_ref().unwrap().1.submit(rev, text);
        Ok(())
    }
    pub fn receive(&mut self) -> Result<()> {
        if let Some((_, w)) = &self.worker {
            while let Ok((rev, result)) = w.results.try_recv() {
                self.strip.apply_translation(rev, &result?);
            }
        }
        Ok(())
    }
    pub fn disable_after_error(&mut self) {
        self.translating = false;
        self.worker.take();
        self.position();
    }
    pub fn style(&mut self, change: impl FnOnce(&mut CaptionStyle)) -> Result<()> {
        let mut next = self.style;
        change(&mut next);
        next.save()?;
        self.strip.set_style(next);
        self.style = next;
        Ok(())
    }
    pub fn choose_color(&mut self, outline: bool, w: &Window) -> Result<()> {
        use windows_sys::Win32::UI::Controls::Dialogs::*;
        if high_contrast() {
            return Ok(());
        }
        let mut custom = [0xffffff; 16];
        let mut dlg = CHOOSECOLORW {
            lStructSize: size_of::<CHOOSECOLORW>() as _,
            hwndOwner: hwnd(w)?,
            rgbResult: crate::palette::color(if outline {
                self.style.outline_rgb
            } else {
                self.style.text_rgb
            }),
            lpCustColors: custom.as_mut_ptr(),
            Flags: CC_RGBINIT | CC_FULLOPEN,
            ..Default::default()
        };
        if unsafe { ChooseColorW(&mut dlg) } == 0 {
            let err = unsafe { CommDlgExtendedError() };
            anyhow::ensure!(err == 0, "Windows color picker failed: {err:#x}");
            return Ok(());
        }
        let rgb = crate::palette::color(dlg.rgbResult);
        self.style(|s| {
            if outline {
                s.outline_rgb = rgb
            } else {
                s.text_rgb = rgb
            }
        })
    }
}
