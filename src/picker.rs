use crate::{
    App,
    appearance::hwnd,
    targets::{self, AudioSource, Target},
};
use std::{
    cell::{Cell, RefCell},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT, SIZE},
    Graphics::Dwm::*,
    UI::WindowsAndMessaging::*,
};

struct Thumbnail(isize);
impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            DwmUnregisterThumbnail(self.0);
        }
    }
}
#[derive(Default)]
pub struct Picker {
    pub open: Cell<bool>,
    items: RefCell<Vec<Target>>,
    page: Cell<usize>,
    enumeration_failed: Cell<bool>,
    thumbs: RefCell<Vec<Thumbnail>>,
    shapes: RefCell<Vec<Option<(i32, i32)>>>,
    pub selected: RefCell<Option<AudioSource>>,
    pub changed: Cell<Option<Instant>>,
}
const PER_PAGE: usize = 3;
pub const VALIDATE: usize = 732;
pub const FADE: usize = 733;
fn fit(r: RECT, s: SIZE) -> Option<RECT> {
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
impl Picker {
    pub fn selected_card(&self, index: Option<usize>) -> bool {
        match (&*self.selected.borrow(), index) {
            (Some(AudioSource::EntirePc), None) => true,
            (Some(AudioSource::Window(t)), Some(i)) => self
                .items
                .borrow()
                .get(self.page.get() * PER_PAGE + i)
                .is_some_and(|other| other.same_window(t)),
            _ => false,
        }
    }
    pub fn rows(&self) -> usize {
        self.items
            .borrow()
            .len()
            .saturating_sub(self.page.get() * PER_PAGE)
            .min(PER_PAGE)
    }
    pub fn clear_previews(&self) {
        self.thumbs.borrow_mut().clear();
        self.shapes.borrow_mut().clear();
    }
    pub fn source_title(&self) -> String {
        match self.selected.borrow().as_ref() {
            Some(AudioSource::Window(t)) => t.to_string(),
            Some(AudioSource::EntirePc) => "Entire PC audio".into(),
            None => "Choose source".into(),
        }
    }
    pub fn pages(&self) -> usize {
        self.items.borrow().len().div_ceil(PER_PAGE).max(1)
    }
    pub fn has_previous(&self) -> bool {
        self.page.get() > 0
    }
    pub fn has_next(&self) -> bool {
        self.page.get() + 1 < self.pages()
    }
    pub fn show(&self, a: &App) {
        if a.active.borrow().is_some() || a.settings_open.get() {
            return;
        }
        a.finish_edit(false);
        self.page.set(0);
        self.open.set(true);
        self.reload(a);
        if self.rows() > 0 {
            a.card0.set_focus();
        } else {
            a.entire_pc.set_focus();
        }
    }
    pub fn reload(&self, a: &App) -> bool {
        if !self.open.get() || a.active.borrow().is_some() {
            return false;
        }
        self.replace_items(a, targets::list())
    }

    fn replace_items(&self, a: &App, result: anyhow::Result<Vec<Target>>) -> bool {
        self.remove_closed_selection(a);
        let focused = a.cards().iter().position(|button| button.focus());
        let old_page = self.items.borrow();
        let old = &old_page[(self.page.get() * PER_PAGE).min(old_page.len())..];
        let items = result.as_deref().unwrap_or(&[]);
        let page = self
            .page
            .get()
            .min(items.len().saturating_sub(1) / PER_PAGE);
        let new = &items[page * PER_PAGE..];
        let same_card = |i: usize| {
            old.get(i)
                .zip(new.get(i))
                .is_some_and(|(a, b)| a.same_window(b))
        };
        let keep_focus = focused.is_none_or(same_card);
        for (i, b) in a.cards().iter().enumerate() {
            if old.get(i).is_some() && !same_card(i) {
                unsafe {
                    SendMessageW(hwnd(&b.handle), WM_CANCELMODE, 0, 0);
                }
            }
        }
        drop(old_page);
        self.clear_previews();
        let ok = result.is_ok();
        self.enumeration_failed.set(!ok);
        match result {
            Ok(ts) => {
                self.items.replace(ts);
                self.page.set(page);
                self.present(a);
            }
            Err(e) => {
                self.items.borrow_mut().clear();
                self.page.set(0);
                a.picker_note.set_text(&format!("Cannot list windows: {e}"));
                a.appearance.layout(a);
            }
        }
        if !keep_focus && unsafe { GetForegroundWindow() == hwnd(&a.window.handle) } {
            a.refresh_button.set_focus();
        }
        ok
    }
    pub fn navigate(&self, a: &App, delta: isize) {
        if !self.open.get() {
            return;
        }
        let next = self
            .page
            .get()
            .saturating_add_signed(delta)
            .min(self.pages() - 1);
        if next != self.page.replace(next) {
            self.present(a);
            if self.rows() > 0 {
                a.card0.set_focus();
            }
        }
    }
    fn present(&self, a: &App) {
        let items = self.items.borrow();
        let offset = self.page.get() * PER_PAGE;
        for (i, b) in a.cards().iter().enumerate() {
            if let Some(t) = items.get(offset + i) {
                b.set_text(&t.to_string());
            }
        }
        let pages = if items.is_empty() {
            "No app windows available.".to_owned()
        } else if items.len() == 1 {
            "1 window".into()
        } else if self.pages() == 1 {
            format!("{} windows", items.len())
        } else {
            format!(
                "{} windows   ·   Page {} of {}",
                items.len(),
                self.page.get() + 1,
                self.pages()
            )
        };
        a.picker_note
            .set_text(&if self.selected.borrow().is_some() {
                format!("{pages} · Current: {}", self.source_title())
            } else {
                pages
            });
        drop(items);
        a.appearance.layout(a);
    }
    pub fn choose(&self, a: &App, card: Option<usize>) {
        if !self.open.get() || a.active.borrow().is_some() {
            return;
        }
        let source = match card {
            None => AudioSource::EntirePc,
            Some(i) => {
                let Some(t) = self
                    .items
                    .borrow()
                    .get(self.page.get() * PER_PAGE + i)
                    .cloned()
                else {
                    return;
                };
                if t.open().is_err() {
                    if self.reload(a) {
                        a.picker_note
                            .set_text("That window closed. Choose another.");
                    }
                    return;
                }
                AudioSource::Window(t)
            }
        };
        let saved = crate::preferences::save_source(&source);
        self.selected.replace(Some(source));
        a.floating.clear();
        self.close(a);
        a.targets.set_text(&self.source_title());
        a.selection();
        a.scope.set_text(if a.is_entire_pc() {
            "All apps and notifications"
        } else {
            "Includes child processes"
        });
        match saved {
            Ok(()) => a.status.set_text(""),
            Err(e) => a
                .status
                .set_text(&format!("Source selected for this session only: {e:#}")),
        }
        let mut motion = 0i32;
        unsafe {
            if !a.appearance.high_contrast()
                && SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut motion).cast(), 0)
                    != 0
                && motion != 0
            {
                self.changed.set(Some(Instant::now()));
                SetTimer(hwnd(&a.window.handle), FADE, 16, None);
            }
        }
    }
    pub fn close(&self, a: &App) {
        self.suspend();
        a.appearance.layout(a);
        a.targets.set_focus();
    }
    pub fn suspend(&self) {
        self.clear_previews();
        self.open.set(false);
        self.items.borrow_mut().clear();
    }
    pub fn check(&self, a: &App) {
        let gone = self.remove_closed_selection(a);
        if self.open.get() {
            let offset = self.page.get() * PER_PAGE;
            if (gone && !self.enumeration_failed.get())
                || self
                    .items
                    .borrow()
                    .iter()
                    .skip(offset)
                    .take(PER_PAGE)
                    .any(|t| t.open().is_err())
            {
                self.reload(a);
            } else if !a.appearance.high_contrast()
                && unsafe { IsIconic(hwnd(&a.window.handle)) == 0 }
                && self
                    .items
                    .borrow()
                    .iter()
                    .skip(offset)
                    .take(PER_PAGE)
                    .map(shape)
                    .ne(self.shapes.borrow().iter().copied())
            {
                a.appearance.layout(a);
            }
        }
    }
    fn remove_closed_selection(&self, a: &App) -> bool {
        let gone = matches!(self.selected.borrow().as_ref(),Some(AudioSource::Window(t)) if t.open().is_err());
        if gone {
            if a.active.borrow().is_some() {
                a.stop();
            }
            self.selected.take();
            a.targets.set_text("Choose source");
            a.scope.set_text("");
            a.status.set_text("Window closed. Choose a new source.");
            a.selection();
        }
        gone
    }

    pub fn thumbnails(&self, a: &App, rects: &[RECT]) {
        self.clear_previews();
        let dest = hwnd(&a.window.handle);
        unsafe {
            if !self.open.get() || a.appearance.high_contrast() || IsIconic(dest) != 0 {
                return;
            }
            for (target, r) in self
                .items
                .borrow()
                .iter()
                .skip(self.page.get() * PER_PAGE)
                .take(PER_PAGE)
                .zip(rects)
            {
                let shape = shape(target);
                self.shapes.borrow_mut().push(shape);
                if shape.is_none() || target.open().is_err() {
                    continue;
                }
                let Some(th) = register(dest, target.hwnd(), *r) else {
                    continue;
                };
                self.thumbs.borrow_mut().push(th);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn returning_from_settings_never_labels_a_closed_source_current() -> anyhow::Result<()> {
        use crate::nwg::{self, NativeUi};
        crate::backlog_ui_tests::private_desktop();
        nwg::init()?;
        let a = App::build_ui(Default::default())?;
        a.open_picker();
        a.settings_toggle();
        a.picker
            .selected
            .replace(Some(AudioSource::Window(Target::default())));
        a.settings_toggle();
        a.picker.check(&a);
        assert!(a.picker.open.get() && a.selected_source().is_none());
        assert!(
            !a.picker_note.text().contains("Current:"),
            "{}",
            a.picker_note.text()
        );
        a.picker
            .replace_items(&a, Err(anyhow::anyhow!("enumeration fixture")));
        a.picker
            .selected
            .replace(Some(AudioSource::Window(Target::default())));
        a.picker.check(&a);
        assert!(a.selected_source().is_none());
        assert_eq!(
            a.picker_note.text(),
            "Cannot list windows: enumeration fixture"
        );
        Ok(())
    }

    #[test]
    fn enumeration_error_keeps_source_and_offers_refresh() -> anyhow::Result<()> {
        use crate::nwg::{self, NativeUi};
        crate::backlog_ui_tests::private_desktop();
        nwg::init()?;
        let a = App::build_ui(Default::default())?;
        a.picker.selected.replace(Some(AudioSource::EntirePc));
        a.picker.open.set(true);
        assert!(
            !a.picker
                .replace_items(&a, Err(anyhow::anyhow!("fixture enumeration failure")))
        );
        assert!(a.is_entire_pc() && a.picker.rows() == 0 && a.refresh_button.enabled());
        assert_eq!(
            a.picker_note.text(),
            "Cannot list windows: fixture enumeration failure"
        );
        assert!(a.picker.replace_items(&a, Ok(Vec::new())));
        assert!(a.picker_note.text().contains("No app windows") && a.is_entire_pc());
        Ok(())
    }

    #[test]
    fn preview_fits_wide_and_portrait_windows_without_cropping() {
        let r = RECT {
            left: 10,
            top: 15,
            right: 110,
            bottom: 115,
        };
        let a = fit(r, SIZE { cx: 200, cy: 100 }).unwrap();
        assert_eq!((a.left, a.top, a.right, a.bottom), (10, 40, 110, 90));
        let b = fit(r, SIZE { cx: 100, cy: 200 }).unwrap();
        assert_eq!((b.left, b.top, b.right, b.bottom), (35, 15, 85, 115));
        assert!(fit(r, SIZE { cx: 0, cy: 100 }).is_none());
    }
}
fn shape(t: &Target) -> Option<(i32, i32)> {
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
unsafe fn register(dest: HWND, source: HWND, r: RECT) -> Option<Thumbnail> {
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
