#![windows_subsystem = "windows"]
// The alternate frontend compiles the shipping capture modules without changing
// the NWG crate, model ABI, capture threads or the user's selected frontend.
mod appearance_settings;
#[allow(dead_code)]
#[path = "../../src/audio.rs"]
mod audio;
#[path = "../../src/clipboard.rs"]
mod clipboard;
#[allow(dead_code)]
#[path = "../../src/engine.rs"]
mod engine;
#[allow(dead_code)]
#[path = "../../src/floating_captions.rs"]
mod floating_captions;
#[allow(dead_code, unused_imports)]
#[path = "../../src/hold_to_type/mod.rs"]
mod hold_to_type;
mod native_reader;
#[allow(dead_code)]
#[path = "../../src/palette.rs"]
mod palette;
#[cfg(feature = "fixtures")]
mod pcm_fixture;
#[path = "../../src/picker_preview.rs"]
mod picker_preview;
#[allow(dead_code)]
#[path = "../../src/preferences.rs"]
mod preferences;
#[path = "../../src/preview.rs"]
mod preview;
mod previews;
#[allow(dead_code)]
#[path = "../../src/profile.rs"]
mod profile;
#[allow(dead_code)]
#[path = "../../src/targets.rs"]
mod targets;
mod transcript;
#[path = "../../src/translation.rs"]
mod translation;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

fn main() {
    let fixture = cfg!(feature = "fixtures") && std::env::args().any(|arg| arg == "--fixture");
    application().with_assets(assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        let fonts = cx.text_system();
        let loaded = fonts.add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
            "../../assets/fonts/Manrope.ttf"
        ))]);
        let names = fonts.all_font_names();
        let body = ["Segoe UI Variable Text", "Segoe UI"]
            .into_iter()
            .find(|f| names.iter().any(|n| n.eq_ignore_ascii_case(f)))
            .unwrap_or(".SystemUIFont");
        let theme = Theme::global_mut(cx);
        theme.font_family = body.into();
        let mut hc = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let system = unsafe {
            SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0) == 0
                || hc.dwFlags & HCF_HIGHCONTRASTON != 0
        };
        let role = |umbral, system_color| {
            rgb(palette::color(if system {
                unsafe { GetSysColor(system_color) }
            } else {
                umbral
            }))
            .into()
        };
        theme.colors.background = role(palette::CANVAS, COLOR_WINDOW);
        theme.colors.foreground = role(palette::INK, COLOR_WINDOWTEXT);
        theme.colors.muted = role(palette::FIELD, COLOR_WINDOW);
        theme.colors.muted_foreground = role(palette::MUTED, COLOR_WINDOWTEXT);
        theme.colors.primary = role(palette::ACCENT, COLOR_HIGHLIGHT);
        theme.colors.primary_foreground = role(palette::CANVAS, COLOR_HIGHLIGHTTEXT);
        theme.colors.ring = role(palette::FOCUS, COLOR_HIGHLIGHT);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(800.), px(570.)), cx)),
                window_min_size: Some(size(px(520.), px(400.))),
                ..Default::default()
            },
            cx,
            move |window, cx| {
                window.set_window_title("Stolas Captions");
                cx.new(|cx| {
                    transcript::Transcript::new(
                        window,
                        cx,
                        fixture,
                        loaded.err().map(|e| e.to_string()),
                    )
                })
            },
        )
        .detach_and_log_err(cx);
    });
}
