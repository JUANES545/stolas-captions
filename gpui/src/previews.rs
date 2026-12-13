use crate::{
    picker_preview::{self, Thumbnail},
    targets::Target,
};
use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::RefCell, rc::Rc};
use windows_sys::Win32::{
    Foundation::RECT,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

#[derive(Default)]
pub struct Slot {
    key: Option<(usize, [i32; 4], (i32, i32))>,
    thumbnail: Option<Thumbnail>,
}
impl Slot {
    pub fn available(&self) -> bool {
        self.thumbnail.is_some()
    }
}

pub fn card(target: Target, slot: Rc<RefCell<Slot>>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, (), window, _| {
            let mut slot = slot.borrow_mut();
            let Ok(handle) = HasWindowHandle::window_handle(&*window) else {
                *slot = Slot::default();
                return;
            };
            let RawWindowHandle::Win32(win) = handle.as_raw() else {
                *slot = Slot::default();
                return;
            };
            let hwnd = win.hwnd.get() as _;
            let mut hc = HIGHCONTRASTW {
                cbSize: size_of::<HIGHCONTRASTW>() as u32,
                ..Default::default()
            };
            let allowed = unsafe {
                IsIconic(hwnd) == 0
                    && SystemParametersInfoW(
                        SPI_GETHIGHCONTRAST,
                        hc.cbSize,
                        (&raw mut hc).cast(),
                        0,
                    ) != 0
                    && hc.dwFlags & HCF_HIGHCONTRASTON == 0
            };
            let scale = window.scale_factor();
            let point = |p: Pixels| (f32::from(p) * scale).round() as i32;
            let rect = [
                point(b.left()),
                point(b.top()),
                point(b.right()),
                point(b.bottom()),
            ];
            let mask = window.content_mask().bounds;
            let contained = b.left() >= mask.left()
                && b.top() >= mask.top()
                && b.right() <= mask.right()
                && b.bottom() <= mask.bottom();
            let shape = (allowed && contained)
                .then(|| picker_preview::shape(&target))
                .flatten();
            if target.open().is_err() || shape.is_none() {
                if slot.available() {
                    window.on_next_frame(|w, _| w.refresh());
                }
                *slot = Slot::default();
                return;
            }
            let key = shape.map(|s| (target.hwnd() as usize, rect, s));
            if slot.key != key {
                let available = slot.available();
                slot.thumbnail.take();
                let [left, top, right, bottom] = rect;
                slot.thumbnail = unsafe {
                    picker_preview::register(
                        hwnd,
                        target.hwnd(),
                        RECT {
                            left,
                            top,
                            right,
                            bottom,
                        },
                    )
                };
                slot.key = key;
                if available != slot.available() {
                    window.on_next_frame(|w, _| w.refresh());
                }
                #[cfg(feature = "fixtures")]
                if let Some(path) = std::env::var_os("STOLAS_FIXTURE_DWM") {
                    use std::io::Write;
                    let mut file = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(path)
                        .expect("fixture DWM log");
                    writeln!(
                        file,
                        "{:X} {} {:?}",
                        target.hwnd() as usize,
                        slot.thumbnail.is_some(),
                        rect
                    )
                    .expect("fixture DWM result");
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}
