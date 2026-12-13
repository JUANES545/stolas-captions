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
    #[cfg(feature = "fixtures")]
    if let Some(flag) = std::env::var_os("STOLAS_FIXTURE_CONTRAST") {
        return std::path::Path::new(&flag).is_file();
    }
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
    style_image: Option<(CaptionStyle, bool, u32, std::sync::Arc<RenderImage>)>,
    pub slider: Entity<SliderState>,
    pub opacity: u8,
    pub strip: std::rc::Rc<FloatingCaptions>,
    pub style: CaptionStyle,
    pub lines: u8,
    pub translating: bool,
    pub english: bool,
    pub above: bool,
    pending: Option<u64>,
    pub translated: bool,
    latest: Option<(Language, String)>,
    confirmed: Option<(Language, String)>,
    wake: async_channel::Sender<()>,
    worker: Option<(&'static str, Worker)>,
}
impl Appearance {
    pub fn new(slider: Entity<SliderState>, wake: async_channel::Sender<()>) -> Self {
        Self {
            style_image: None,
            slider,
            opacity: 100,
            strip: Default::default(),
            style: Default::default(),
            lines: 2,
            translating: false,
            english: false,
            above: false,
            pending: None,
            translated: false,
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
        self.pending = None;
        self.translated = false;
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
        self.pending = None;
        self.translated = false;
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
                    #[cfg(feature = "fixtures")]
                    if std::env::args().any(|a| a == "--fixture")
                        && let Some(file)=std::env::var_os("STOLAS_FIXTURE_DELAY_TRANSLATION_NOTICE") {
                        std::fs::write(file,b"queued").expect("private worker receipt");
                        return;
                    }
                    let _ = wake.try_send(());
                })?,
            ));
        }
        self.worker.as_ref().unwrap().1.submit(rev, text);
        self.pending = Some(rev);
        Ok(())
    }
    pub fn receive(&mut self) -> Result<()> {
        if let Some((_, w)) = &self.worker {
            while let Ok((rev, result)) = w.results.try_recv() {
                // A failed worker exits even when its last job is no longer visible.
                let text = result?;
                if self.pending == Some(rev) {
                    self.translated = self.strip.apply_translation(rev, &text);
                    self.pending = None;
                }
            }
        }
        Ok(())
    }
    pub fn disable_after_error(&mut self) {
        self.pending = None;
        self.translated = false;
        self.translating = false;
        self.worker.take();
        self.position();
    }
    pub fn translation_label(&self) -> &'static str {
        if !self.translating {
            "Translation: off"
        } else if self.translated {
            "Translation: active"
        } else if self.pending.is_some() {
            "Translating…"
        } else if self.latest.as_ref().or(self.confirmed.as_ref()).is_some() {
            "Translation: same language"
        } else {
            "Translation: waiting for text"
        }
    }
    pub fn style(&mut self, change: impl FnOnce(&mut CaptionStyle)) -> Result<()> {
        let mut next = self.style;
        change(&mut next);
        next.save()?;
        self.strip.set_style(next);
        self.style = next;
        Ok(())
    }
    pub fn preview(&mut self, w: &mut Window, cx: &mut App) -> Result<std::sync::Arc<RenderImage>> {
        let hc = high_contrast();
        let dpi = (w.scale_factor() * 96.).round() as u32;
        if let Some((s, c, d, i)) = &self.style_image
            && (*s, *c, *d) == (self.style, hc, dpi)
        {
            return Ok(i.clone());
        }
        let sample = FloatingCaptions::default();
        sample.set_style(self.style);
        sample.confirm("A new chapter begins.");
        let width = (360 * dpi / 96).max(1);
        let height = (70 * dpi / 96).max(1);
        let bytes = sample.snapshot_bgra(width as _, height as _, dpi as _, hc)?;
        let buf = image::RgbaImage::from_raw(width, height, bytes)
            .context("Invalid style preview size")?;
        let image = std::sync::Arc::new(RenderImage::new(vec![image::Frame::new(buf)]));
        if let Some((_, _, _, old)) = self
            .style_image
            .replace((self.style, hc, dpi, image.clone()))
        {
            cx.drop_image(old, Some(w));
        }
        Ok(image)
    }
}
