#![windows_subsystem = "windows"]

mod appearance;
mod audio;
mod caption_settings;
mod clipboard;
mod dictation_recovery;
mod engine;
mod feedback;
mod floating_captions;
mod glyph;
mod hold_to_type;
mod palette;
mod paragraph_copy;
mod picker;
mod picker_preview;
mod preferences;
mod preview;
mod profile;
mod targets;
mod transcript_view;
mod translation;
mod translation_settings;

use audio::Update;
use native_windows_derive::NwgUi;
use native_windows_gui as nwg;
use nwg::NativeUi;
use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
};
use targets::AudioSource;
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

struct Session {
    stop: Arc<AtomicBool>,
    updates: mpsc::Receiver<(Option<u64>, Update)>,
    shortcut_only: bool,
}

#[derive(Default, NwgUi)]
pub struct App {
    #[nwg_control(size: (1020, 660), center: true, title: "Stolas Captions", flags: "MAIN_WINDOW")]
    #[nwg_events(OnWindowClose: [App::close(SELF, EVT_DATA)])]
    window: nwg::Window,
    #[nwg_control(text:"Stolas Captions")]
    brand: nwg::Label,
    #[nwg_control(text:"Show captions")]
    #[nwg_events(OnButtonClick:[App::toggle_captions])]
    captions_button: nwg::Button,
    #[nwg_control(text:"Settings")]
    #[nwg_events(OnButtonClick:[App::settings_toggle])]
    settings_button: nwg::Button,
    #[nwg_control(text:"Settings")]
    settings_title: nwg::Label,
    #[nwg_control(text:concat!("Version ", env!("CARGO_PKG_VERSION")), h_align:nwg::HTextAlign::Right, flags:"NONE")]
    settings_version: nwg::Label,
    #[nwg_control(text:"Window opacity")]
    opacity_label: nwg::Label,
    #[nwg_control(text:"100%")]
    opacity_value: nwg::Label,
    #[nwg_control(range:Some(70..100),pos:Some(100))]
    #[nwg_events(OnHorizontalScroll:[App::adjust_opacity])]
    opacity_slider: nwg::TrackBar,
    #[nwg_control(text:"Reset to 100%")]
    #[nwg_events(OnButtonClick:[App::reset_opacity])]
    opacity_reset: nwg::Button,
    #[nwg_control(text:"Floating captions")]
    captions_label: nwg::Label,
    #[nwg_control(text:"Test sound")]
    #[nwg_events(OnButtonClick:[App::test_sound])]
    test_sound_button: nwg::Button,
    #[nwg_control(text:"Mode: Hold")]
    #[nwg_events(OnButtonClick:[App::change_mode])]
    mode_button: nwg::Button,
    #[nwg_control(text:"Use F8")]
    #[nwg_events(OnButtonClick:[App::use_f8])]
    f8_button: nwg::Button,
    #[nwg_control(text:"Move indicator")]
    #[nwg_events(OnButtonClick:[App::move_indicator])]
    position_button: nwg::Button,
    #[nwg_control(text:"Wave: on")]
    #[nwg_events(OnButtonClick:[App::toggle_wave])]
    wave_button: nwg::Button,
    #[nwg_control(text:"Automatic position")]
    #[nwg_events(OnButtonClick:[App::reset_position])]
    reset_position_button: nwg::Button,
    #[nwg_control(text:"Cancel move")]
    #[nwg_events(OnButtonClick:[App::cancel_placement])]
    cancel_position_button: nwg::Button,
    #[nwg_control(text:"Include phrase start: off")]
    #[nwg_events(OnButtonClick:[App::toggle_phrase_start])]
    phrase_button: nwg::Button,
    phrase_enabled: Cell<bool>,
    panel_options: Cell<hold_to_type::indicator::Options>,
    placement_panel: RefCell<Option<hold_to_type::indicator::Indicator>>,
    #[nwg_control(text:"Dictation")]
    #[nwg_events(OnButtonClick:[App::dictation_settings])]
    dictation_button: nwg::Button,
    dictation_page: Cell<bool>,
    #[nwg_control(text:"Click-through")]
    #[nwg_events(OnButtonClick:[App::toggle_through])]
    captions_lock: nwg::Button,
    #[nwg_control(text:"Lines: 2")]
    #[nwg_events(OnButtonClick:[App::toggle_lines])]
    caption_lines: nwg::Button,
    #[nwg_control(text:"Translation: off")]
    #[nwg_events(OnButtonClick:[App::toggle_translation])]
    translate: nwg::Button,
    #[nwg_control(text:"Target: ES")]
    #[nwg_events(OnButtonClick:[App::switch_target])]
    translate_target: nwg::Button,
    #[nwg_control(text:"Below")]
    #[nwg_events(OnButtonClick:[App::switch_position])]
    translate_position: nwg::Button,
    #[nwg_control(text:"Spoken language: Auto")]
    #[nwg_events(OnButtonClick:[App::next_spoken_language])]
    spoken_button: nwg::Button,
    #[nwg_control(text:"Review dictation",enabled:false)]
    #[nwg_events(OnButtonClick:[App::recover_text])]
    recover_button: nwg::Button,
    recovered: RefCell<Option<(hold_to_type::Source, hold_to_type::RecoveryHead)>>,
    spoken: Arc<std::sync::Mutex<preferences::Spoken>>,
    #[nwg_control(text:"Subtitle style")]
    #[nwg_events(OnButtonClick:[App::subtitle_settings])]
    style_button: nwg::Button,
    #[nwg_control(text:"Preview: A new chapter begins.")]
    style_preview: nwg::Label,
    #[nwg_control(text:"Text color")]
    #[nwg_events(OnButtonClick:[App::text_color])]
    style_text: nwg::Button,
    #[nwg_control(text:"Outline color")]
    #[nwg_events(OnButtonClick:[App::outline_color])]
    style_outline: nwg::Button,
    #[nwg_control(text:"Outline width")]
    #[nwg_events(OnButtonClick:[App::outline_width])]
    style_width: nwg::Button,
    #[nwg_control(text:"Shadow")]
    #[nwg_events(OnButtonClick:[App::caption_shadow])]
    style_shadow: nwg::Button,
    #[nwg_control(text:"Smaller")]
    #[nwg_events(OnButtonClick:[App::smaller_captions])]
    style_smaller: nwg::Button,
    #[nwg_control(text:"Larger")]
    #[nwg_events(OnButtonClick:[App::larger_captions])]
    style_larger: nwg::Button,
    #[nwg_control(text:"Size")]
    style_size: nwg::Label,
    #[nwg_control(text:"Restore defaults")]
    #[nwg_events(OnButtonClick:[App::reset_captions])]
    style_reset: nwg::Button,
    #[nwg_control(text:"")]
    style_error: nwg::Label,
    #[nwg_control(text:"")]
    settings_status: nwg::Label,
    feedback: RefCell<feedback::Feedback>,
    #[nwg_control(text:"Review error",flags:"TAB_STOP")]
    #[nwg_events(OnButtonClick:[App::review_error])]
    review_feedback: nwg::Button,
    #[nwg_control(text: "Audio source")]
    title: nwg::Label,
    #[nwg_control(text: "Entire PC audio", position: (407, 10), size: (200, 26))]
    #[nwg_events(OnButtonClick: [App::pick_pc])]
    entire_pc: nwg::Button,
    #[nwg_control(text: "Choose source")]
    #[nwg_events(OnButtonClick: [App::open_picker])]
    targets: nwg::Button,
    #[nwg_control(text:"Window")]
    #[nwg_events(OnButtonClick:[App::pick0])]
    card0: nwg::Button,
    #[nwg_control(text:"Window")]
    #[nwg_events(OnButtonClick:[App::pick1])]
    card1: nwg::Button,
    #[nwg_control(text:"Window")]
    #[nwg_events(OnButtonClick:[App::pick2])]
    card2: nwg::Button,
    #[nwg_control(text:"Previous")]
    #[nwg_events(OnButtonClick:[App::previous])]
    prev: nwg::Button,
    #[nwg_control(text:"Next")]
    #[nwg_events(OnButtonClick:[App::next_page])]
    next: nwg::Button,
    #[nwg_control(text:"Back")]
    #[nwg_events(OnButtonClick:[App::back])]
    back: nwg::Button,
    #[nwg_control(text:"Choose audio source")]
    picker_title: nwg::Label,
    #[nwg_control(text:"")]
    picker_note: nwg::Label,
    #[nwg_control(text:"PC: all apps and notifications. Window: app and child processes.")]
    picker_hint: nwg::Label,
    #[nwg_control(text: "Refresh", position: (585, 40), size: (96, 27))]
    #[nwg_events(OnButtonClick: [App::refresh])]
    refresh_button: nwg::Button,
    #[nwg_control(text: "")]
    scope: nwg::Label,
    #[nwg_control(text: "English / Spanish · Local")]
    backend: nwg::Label,
    #[nwg_control(text: "Start", position: (16, 204), size: (80, 28), enabled: false)]
    #[nwg_events(OnButtonClick: [App::start])]
    start_button: nwg::Button,
    #[nwg_control(text: "Stop", position: (104, 204), size: (80, 28), enabled: false)]
    #[nwg_events(OnButtonClick: [App::stop])]
    stop_button: nwg::Button,
    #[nwg_control(position: (197, 204), size: (484, 38))]
    status: nwg::Label,
    #[nwg_control(text: "Transcript")]
    transcript_label: nwg::Label,
    #[nwg_control(text: "Idle · Window audio")]
    source_state: nwg::Label,
    #[nwg_control(position: (16, 270), size: (665, 145), readonly: true, flags: "VISIBLE|VSCROLL|TAB_STOP")]
    text: nwg::TextBox,
    #[nwg_control(text: "Copy latest paragraph", flags: "TAB_STOP")]
    latest_copy: nwg::Button,
    #[nwg_control(text: "Copy paragraph", flags: "TAB_STOP")]
    pointed_copy: nwg::Button,
    paragraphs: paragraph_copy::ParagraphCopy,
    #[nwg_control(text: "Live draft")]
    draft_label: nwg::Label,
    #[nwg_control(position: (16, 446), size: (665, 40), readonly: true, flags: "VISIBLE|VSCROLL|TAB_STOP")]
    draft: nwg::TextBox,
    #[nwg_control(text: "Copy selection", position: (16, 496), size: (128, 30))]
    #[nwg_events(OnButtonClick: [App::copy_selection])]
    copy_button: nwg::Button,
    #[nwg_control(text: "Copy all", position: (153, 496), size: (160, 30))]
    #[nwg_events(OnButtonClick: [App::copy_all])]
    all_button: nwg::Button,
    #[nwg_control(text:"Clear transcript")]
    #[nwg_events(OnButtonClick:[App::clear_transcript])]
    clear_button: nwg::Button,
    transcript_boundary: Arc<AtomicU64>,
    first_session_line: Cell<bool>,
    #[nwg_control(text: "Dictation shortcut")]
    hold_label: nwg::Label,
    #[nwg_control(position: (16, 561), size: (160, 26), readonly: true, placeholder_text: Some("Press shortcut"))]
    shortcut: nwg::TextInput,
    #[nwg_control(text: "Change", position: (185, 560), size: (120, 28))]
    #[nwg_events(OnButtonClick: [App::edit_or_save])]
    save_button: nwg::Button,
    #[nwg_control(text:"Cancel")]
    #[nwg_events(OnButtonClick:[App::cancel_edit])]
    cancel: nwg::Button,
    #[nwg_control(text: "Shortcut sounds: on", position: (314, 560), size: (140, 28))]
    #[nwg_events(OnButtonClick: [App::toggle_sounds])]
    sounds_button: nwg::Button,
    #[nwg_control(text: "Off", position: (16, 596), size: (665, 46))]
    delivery_status: nwg::Label,
    #[nwg_control(text: "A−")]
    #[nwg_events(OnButtonClick: [App::smaller])]
    smaller_button: nwg::Button,
    #[nwg_control(text: "A+")]
    #[nwg_events(OnButtonClick: [App::larger])]
    larger_button: nwg::Button,
    #[nwg_control(text: "Reading view")]
    #[nwg_events(OnButtonClick: [App::toggle_panel])]
    panel_button: nwg::Button,
    #[nwg_control(parent: window)]
    #[nwg_events(OnNotice: [App::receive])]
    notice: nwg::Notice,
    active: RefCell<Option<Session>>,
    controller: RefCell<Option<hold_to_type::Controller>>,
    armed: Cell<bool>,
    muted: Cell<bool>,
    exit_state: Cell<dictation_recovery::ExitState>,
    showing_backlog: Cell<bool>,
    deferred_activity: Cell<Option<&'static str>>,
    display_failed: Cell<bool>,
    appearance: appearance::Appearance,
    settings_open: Cell<bool>,
    settings_from_picker: Cell<bool>,
    style_page: Cell<bool>,
    caption_style: Cell<floating_captions::CaptionStyle>,
    opacity: Cell<u8>,
    opacity_dirty: Cell<bool>,
    floating: floating_captions::FloatingCaptions,
    translation_on: Cell<bool>,
    target_en: Cell<bool>,
    translation_above: Cell<bool>,
    translation_worker: RefCell<Option<translation::Worker>>,
    caption_draft: RefCell<Option<(engine::Language, String)>>,
    caption_final: RefCell<Option<(engine::Language, String)>>,
    single_line: Cell<bool>,
    picker: picker::Picker,
    editing: Cell<bool>,
}

impl App {
    fn next_spoken_language(&self) {
        let mode = {
            let mut mode = self.spoken.lock().unwrap();
            *mode = mode.next();
            *mode
        };
        self.spoken_button
            .set_text(&format!("Spoken language: {}", mode.label()));
        if let Err(e) = mode.save() {
            self.feedback_error(
                "language",
                &format!("Language changed for this session only: {e:#}"),
            );
        } else {
            self.feedback_success(
                "language",
                "Recognition language saved for captions and dictation.",
            );
        }
    }
    fn toggle_lines(&self) {
        let single = !self.single_line.get();
        self.single_line.set(single);
        self.floating.set_lines(if single { 1 } else { 2 });
        self.caption_lines
            .set_text(if single { "Lines: 1" } else { "Lines: 2" });
    }
    fn caption_controls(&self) {
        let visible = self.floating.is_visible();
        self.captions_button.set_text(if visible {
            "Hide captions"
        } else {
            "Show captions"
        });
        self.captions_lock
            .set_text(if self.floating.is_click_through() {
                "Unlock strip"
            } else {
                "Click-through"
            });
        if self.settings_open.get() {
            self.appearance.layout(self);
        }
    }
    fn toggle_captions(&self) {
        if self.floating.is_visible() {
            self.floating.hide();
        } else if let Err(e) = self.floating.show(appearance::hwnd(&self.window.handle)) {
            nwg::modal_error_message(&self.window, "Cannot show captions", &format!("{e:#}"));
        }
        self.caption_controls();
    }
    fn toggle_through(&self) {
        if let Err(e) = self
            .floating
            .set_click_through(!self.floating.is_click_through())
        {
            self.feedback_error("strip", &format!("Cannot change click-through: {e}"));
        } else {
            self.feedback_clear("strip");
        }
        self.caption_controls();
    }
    fn settings_toggle(&self) {
        self.end_placement();
        if self.dictation_page.get() {
            self.dictation_settings();
            return;
        }
        if self.style_page.get() {
            self.subtitle_settings();
            return;
        }
        self.finish_edit(false);
        let open = !self.settings_open.get();
        self.settings_open.set(open);
        if open {
            self.settings_from_picker.set(self.picker.open.get());
            self.picker.suspend();
        } else if self.settings_from_picker.take() && self.active.borrow().is_none() {
            self.picker.open.set(true);
            self.picker.reload(self);
        }
        self.settings_button
            .set_text(if open { "Back" } else { "Settings" });
        self.appearance.layout(self);
        unsafe {
            use windows_sys::Win32::Graphics::Gdi::*;
            RedrawWindow(
                appearance::hwnd(&self.window.handle),
                std::ptr::null(),
                std::ptr::null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
            );
        }
        if open {
            self.dictation_button.set_focus();
        } else {
            self.settings_button.set_focus();
        }
    }
    fn adjust_opacity(&self) {
        let value = self.opacity_slider.pos() as u8;
        // NWG can notify while creating or initializing the trackbar.
        if self.opacity.get() != 0 && value != self.opacity.get() {
            self.set_opacity(value);
        }
    }
    fn reset_opacity(&self) {
        if self.appearance.high_contrast() || self.opacity.get() == 100 {
            return;
        }
        self.opacity_slider.set_pos(100);
        self.set_opacity(100);
    }
    fn set_opacity(&self, value: u8) {
        if self.appearance.high_contrast() {
            return;
        }
        let value = value.clamp(70, 100);
        match preferences::apply(
            appearance::hwnd(&self.window.handle),
            if self.appearance.high_contrast() {
                100
            } else {
                value
            },
        ) {
            Ok(()) => {
                self.opacity.set(value);
                self.opacity_value.set_text(&format!("{value}%"));
                self.opacity_reset.set_enabled(value != 100);
                unsafe {
                    use windows_sys::Win32::Graphics::Gdi::*;
                    // Trackbars otherwise invalidate only the thumb's old and new bounds.
                    RedrawWindow(
                        appearance::hwnd(&self.opacity_slider.handle),
                        std::ptr::null(),
                        std::ptr::null_mut(),
                        RDW_INVALIDATE | RDW_UPDATENOW,
                    );
                }
                self.opacity_dirty.set(true);
                if unsafe {
                    SetTimer(
                        appearance::hwnd(&self.window.handle),
                        preferences::SAVE_TIMER,
                        320,
                        None,
                    )
                } == 0
                {
                    self.store_opacity();
                }
            }
            Err(e) => {
                self.opacity_slider.set_pos(self.opacity.get() as usize);
                self.feedback_error("opacity", &format!("Cannot change opacity: {e}"));
            }
        }
    }
    fn store_opacity(&self) {
        unsafe {
            KillTimer(
                appearance::hwnd(&self.window.handle),
                preferences::SAVE_TIMER,
            );
        }
        if self.opacity_dirty.replace(false) {
            match preferences::save(self.opacity.get()) {
                Ok(()) => self.feedback_clear("opacity"),
                Err(e) => self.feedback_error(
                    "opacity",
                    &format!("Opacity changed for this session only: {e}"),
                ),
            }
        }
    }
    fn cards(&self) -> [&nwg::Button; 3] {
        [&self.card0, &self.card1, &self.card2]
    }
    fn open_picker(&self) {
        self.picker.show(self)
    }
    fn back(&self) {
        self.picker.close(self)
    }
    fn escape(&self) {
        if self.editing.get() {
            self.cancel_edit();
        } else if self.placement_panel.borrow().is_some() {
            self.cancel_placement();
        } else if self.settings_open.get() {
            self.settings_toggle();
        } else if self.picker.open.get() {
            self.back();
        } else if self.appearance.reading() {
            self.toggle_panel();
            self.panel_button.set_focus();
        }
    }
    fn pick_pc(&self) {
        self.picker.choose(self, None)
    }
    fn pick0(&self) {
        self.picker.choose(self, Some(0))
    }
    fn pick1(&self) {
        self.picker.choose(self, Some(1))
    }
    fn pick2(&self) {
        self.picker.choose(self, Some(2))
    }
    fn previous(&self) {
        self.picker.navigate(self, -1)
    }
    fn next_page(&self) {
        self.picker.navigate(self, 1)
    }
    fn dictation_settings(&self) {
        self.finish_edit(false);
        self.end_placement();
        let open = !self.dictation_page.get();
        self.dictation_page.set(open);
        self.settings_title
            .set_text(if open { "Dictation" } else { "Settings" });
        self.appearance.layout(self);
        if open && self.mode_button.enabled() {
            self.mode_button.set_focus()
        } else if open {
            self.settings_button.set_focus()
        } else {
            self.dictation_button.set_focus()
        }
    }
    fn edit_or_save(&self) {
        if self.editing.get() {
            self.save_shortcut();
            return;
        }
        self.disarm();
        self.editing.set(true);
        self.save_button.set_text("Save");
        self.sounds_button.set_enabled(false);
        self.appearance.layout(self);
        self.shortcut.set_focus();
    }
    fn cancel_edit(&self) {
        self.finish_edit(false);
        self.save_button.set_focus();
    }
    fn finish_edit(&self, saved: bool) {
        if self.editing.replace(false) {
            if let Some(ctrl) = self.controller.borrow().as_ref() {
                self.shortcut.set_text(&ctrl.binding());
            }
            self.save_button.set_text("Change");
            self.delivery_status
                .set_text(if saved { "Saved · Off" } else { "Off" });
            self.appearance.layout(self);
            self.register_shortcut();
            self.selection();
        }
    }
    fn smaller(&self) {
        self.appearance.zoom(self, -1);
    }
    fn larger(&self) {
        self.appearance.zoom(self, 1);
    }
    fn toggle_panel(&self) {
        self.finish_edit(false);
        self.appearance.toggle(self);
    }
    fn recorder_message(&self, msg: u32, key: usize, bits: isize) -> Option<isize> {
        if !self.editing.get() {
            return None;
        }
        // The dialog loop normally consumes Esc before the focused edit gets it.
        // Keep Tab/Shift+Tab available for keyboard navigation.
        if msg == WM_GETDLGCODE && key != 0 && key != VK_TAB as usize {
            return Some(4); // DLGC_WANTMESSAGE
        }
        let instructions = "Press keys · Esc to cancel · Delete to clear";
        if msg == WM_SETFOCUS {
            self.delivery_status.set_text(instructions);
            return None;
        }
        if matches!(msg, WM_CHAR | WM_SYSCHAR | WM_DEADCHAR | WM_SYSDEADCHAR) {
            return Some(0);
        }
        if !matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
            return None;
        }
        let down = |k: u16| unsafe { GetKeyState(k as i32) < 0 };
        let mut mods = 0;
        for (vk, flag) in [
            (VK_CONTROL, MOD_CONTROL),
            (VK_MENU, MOD_ALT),
            (VK_SHIFT, MOD_SHIFT),
        ] {
            if down(vk) {
                mods |= flag;
            }
        }
        let key = key as u16;
        if key == VK_TAB && mods & !MOD_SHIFT == 0 {
            return None;
        }
        if bits & (1 << 30) != 0 {
            return Some(0);
        }
        if matches!(key, VK_CONTROL | VK_MENU | VK_SHIFT) {
            return Some(0);
        }
        if matches!(key, VK_LWIN | VK_RWIN) || down(VK_LWIN) || down(VK_RWIN) {
            self.delivery_status
                .set_text("Windows-key shortcuts are reserved. Choose another combination.");
        } else if key == VK_ESCAPE && mods == 0 {
            self.cancel_edit();
        } else if key == VK_DELETE && mods == 0 {
            self.shortcut.set_text("");
            self.delivery_status
                .set_text("Press Save to clear the shortcut.");
        } else {
            match hold_to_type::Binding::shortcut_name(key as u32, mods) {
                Ok(name) => {
                    self.shortcut.set_text(&name);
                    self.delivery_status.set_text("Unsaved shortcut");
                }
                Err(e) => self.delivery_status.set_text(&e.to_string()),
            }
        }
        Some(0)
    }

    fn init_shortcut(&self) {
        self.init_shortcut_with(|c| c.arm(true));
    }
    fn init_shortcut_with(
        &self,
        register: impl FnOnce(&hold_to_type::Controller) -> anyhow::Result<()>,
    ) {
        match hold_to_type::Controller::open() {
            Ok(controller) => {
                self.shortcut.set_text(&controller.binding());
                self.mode_button
                    .set_text(&format!("Mode: {}", controller.mode().label()));
                let notice = self.notice.sender();
                controller.source().setup(move || notice.notice());
                match preferences::phrase_start() {
                    Ok(on) => self.set_phrase_start(&controller.source(), on),
                    Err(e) => {
                        self.feedback_error("phrase", &format!("Phrase start disabled: {e:#}"))
                    }
                }
                let sounds = preferences::sound_enabled();
                self.muted.set(!sounds.as_ref().copied().unwrap_or(false));
                controller.source().mute(self.muted.get());
                self.sounds_button.set_text(if self.muted.get() {
                    "Shortcut sounds: off"
                } else {
                    "Shortcut sounds: on"
                });
                self.controller.replace(Some(controller));
                self.register_shortcut_with(register);
                if let Err(e) = sounds {
                    self.feedback_error("mute", &format!("Shortcut sounds disabled: {e:#}"));
                }
            }
            Err(e) => {
                self.delivery_status
                    .set_text(&format!("Shortcut unavailable: {e:#}"));
                self.shortcut.set_enabled(false);
                self.save_button.set_enabled(false);
            }
        }
    }

    fn set_phrase_start(&self, source: &hold_to_type::Source, on: bool) {
        self.phrase_enabled.set(on);
        source.include_start(on);
        self.phrase_button.set_text(if on {
            "Include phrase start: on"
        } else {
            "Include phrase start: off"
        });
    }
    fn toggle_phrase_start(&self) {
        let borrowed = self.controller.borrow();
        let Some(c) = borrowed.as_ref() else {
            return;
        };
        let on = !self.phrase_enabled.get();
        if !on {
            self.set_phrase_start(&c.source(), false);
        }
        match preferences::save_phrase_start(on) {
            Ok(()) => {
                if on {
                    self.set_phrase_start(&c.source(), true);
                }
                self.feedback_clear("phrase");
                self.contextual_help(appearance::hwnd(&self.phrase_button.handle));
            }
            Err(e) => self.feedback_error(
                "phrase",
                &format!("Phrase start is off for this session. Cannot save setting: {e:#}"),
            ),
        }
    }
    fn save_shortcut(&self) {
        let configured = self
            .controller
            .borrow()
            .as_ref()
            .map(|ctrl| (ctrl.configure(self.shortcut.text().trim()), ctrl.binding()));
        if let Some((result, binding)) = configured {
            match result {
                Ok(()) => {
                    self.shortcut.set_text(&binding);
                    self.finish_edit(true);
                    self.save_button.set_focus();
                }
                Err(e) => {
                    self.shortcut.set_text(&binding);
                    self.delivery_status
                        .set_text(&format!("Previous shortcut kept. {e:#}"));
                }
            }
        }
    }

    fn disarm(&self) {
        if self.armed.replace(false) {
            if let Some(ctrl) = self.controller.borrow().as_ref() {
                match ctrl.arm(false) {
                    Ok(()) => self.delivery_status.set_text("Off"),
                    Err(e) => self
                        .delivery_status
                        .set_text(&format!("Cannot unregister shortcut: {e:#}")),
                }
            }
        }
    }

    fn toggle_sounds(&self) {
        let muted = !self.muted.get();
        self.muted.set(muted);
        self.test_sound_button
            .set_enabled(!muted && self.controller.borrow().is_some());
        if let Some(ctrl) = self.controller.borrow().as_ref() {
            ctrl.source().mute(muted);
        }
        self.sounds_button.set_text(if muted {
            "Shortcut sounds: off"
        } else {
            "Shortcut sounds: on"
        });
        if let Err(e) = preferences::save_sound(!muted) {
            self.feedback_error(
                "mute",
                &format!("Sounds changed for this session only: {e:#}"),
            );
        } else {
            self.feedback_clear("mute");
        }
    }
    fn test_sound(&self) {
        if self.muted.get() {
            self.feedback_info("sound", "Shortcut sounds are off.");
        } else {
            let Some(source) = self.controller.borrow().as_ref().map(|c| c.source()) else {
                self.feedback_info("sound", "Shortcut sounds unavailable.");
                return;
            };
            match source.preview_sounds() {
                Ok(()) => {
                    self.feedback_info("sound", "Sound requested. If silent, check Volume mixer.")
                }
                Err(e) => {
                    self.feedback_error("sound", &format!("Cannot request the test tones: {e}"))
                }
            }
        }
    }
    fn change_mode(&self) {
        self.change_trigger(false);
    }
    fn use_f8(&self) {
        self.change_trigger(true);
    }
    fn change_trigger(&self, binding: bool) {
        self.disarm();
        let result = {
            let borrowed = self.controller.borrow();
            let Some(c) = borrowed.as_ref() else {
                self.feedback_error("binding", "Shortcut unavailable.");
                return;
            };
            let result = if binding {
                c.configure("F8")
            } else {
                c.set_mode(if c.mode() == hold_to_type::Mode::Hold {
                    hold_to_type::Mode::Toggle
                } else {
                    hold_to_type::Mode::Hold
                })
            };
            self.shortcut.set_text(&c.binding());
            self.mode_button
                .set_text(&format!("Mode: {}", c.mode().label()));
            result
        };
        self.register_shortcut();
        match result {
            Err(e) => self.feedback_error("binding", &format!("{e:#}")),
            Ok(()) if !self.shortcut.text().is_empty() && !self.armed.get() => {
                self.feedback_error("binding", &self.delivery_status.text())
            }
            Ok(()) => self.feedback_info("binding", &self.delivery_status.text()),
        }
        self.appearance.layout(self);
        if binding && self.shortcut.text() == "F8" {
            self.mode_button.set_focus();
        }
    }
    fn sync_panel(&self) {
        let placing = self.placement_panel.borrow().is_some();
        let options = self.panel_options.get();
        if let Some(ctrl) = self.controller.borrow().as_ref() {
            ctrl.source().panel(options, placing);
        }
        self.position_button.set_text(if placing {
            "Save position"
        } else {
            "Move indicator"
        });
        self.wave_button.set_text(if options.wave {
            "Wave: on"
        } else {
            "Wave: off"
        });
    }
    fn end_placement(&self) {
        if self.placement_panel.take().is_some() {
            self.sync_panel();
        }
    }
    fn move_indicator(&self) {
        let was_placing = self.placement_panel.borrow().is_some();
        let result = (|| -> anyhow::Result<()> {
            if let Some(panel) = self.placement_panel.borrow().as_ref() {
                let mut options = self.panel_options.get();
                options.position = Some(panel.position()?);
                options.save()?;
                self.panel_options.set(options);
            } else {
                anyhow::ensure!(
                    self.active.borrow().is_none(),
                    "Stop capture before moving the indicator."
                );
                let panel = hold_to_type::indicator::Indicator::reposition(
                    appearance::hwnd(&self.window.handle),
                    self.panel_options.get(),
                )?;
                self.placement_panel.replace(Some(panel));
                return Ok(());
            }
            self.placement_panel.take();
            Ok(())
        })();
        match result {
            Ok(()) if was_placing => self.feedback_success("position", "Indicator position saved."),
            Ok(()) => self.feedback_info(
                "position",
                "Drag the indicator or use the arrow keys on Save position.",
            ),
            Err(e) => self.feedback_error("position", &format!("{e:#}")),
        }
        self.sync_panel();
        self.appearance.layout(self);
        self.position_button.set_focus();
    }
    fn cancel_placement(&self) {
        if self.placement_panel.borrow().is_none() {
            return;
        }
        self.end_placement();
        self.appearance.layout(self);
        self.feedback_info("position", "Move cancelled.");
        self.position_button.set_focus();
    }
    fn reset_position(&self) {
        let mut options = self.panel_options.get();
        if options.position.take().is_none() {
            return;
        }
        match options.save() {
            Ok(()) => {
                self.panel_options.set(options);
                self.end_placement();
                self.feedback_success("position", "Automatic position restored.");
            }
            Err(e) => self.feedback_error("position", &format!("Cannot reset position: {e:#}")),
        }
        self.sync_panel();
        self.appearance.layout(self);
        self.position_button.set_focus();
    }
    fn toggle_wave(&self) {
        let mut options = self.panel_options.get();
        options.wave = !options.wave;
        match options.save() {
            Ok(()) => {
                self.panel_options.set(options);
                self.feedback_clear("wave");
            }
            Err(e) => {
                self.feedback_error("wave", &format!("Cannot save indicator settings: {e:#}"))
            }
        }
        self.sync_panel();
    }
    fn register_shortcut(&self) {
        self.register_shortcut_with(|c| c.arm(true));
    }
    fn register_shortcut_with(
        &self,
        register: impl FnOnce(&hold_to_type::Controller) -> anyhow::Result<()>,
    ) {
        if self.armed.get()
            || self.editing.get()
            || self.exit_state.get() != dictation_recovery::ExitState::Open
        {
            return;
        }
        {
            let controller = self.controller.borrow();
            let Some(ctrl) = controller.as_ref() else {
                return;
            };
            if ctrl.binding().is_empty() {
                self.delivery_status.set_text("Shortcut off");
                self.feedback_clear("binding");
                return;
            }
            if self.shortcut.text() != ctrl.binding() {
                self.delivery_status.set_text(
                    "Save the new shortcut first, or press Esc in the field to restore it.",
                );
                return;
            }
            if let Err(e) = register(ctrl) {
                let message = format!("Shortcut unavailable: {e:#}");
                self.delivery_status.set_text(&message);
                self.feedback_error("binding", &message);
                return;
            }
            self.feedback_clear("binding");
            self.shortcut.set_text(&ctrl.binding());
            self.delivery_status
                .set_text(if ctrl.mode() == hold_to_type::Mode::Toggle {
                    "Press to start or stop in a text field"
                } else {
                    "Hold in a text field"
                });
        }
        self.armed.set(true);
    }

    fn refresh(&self) {
        if self.picker.open.get() {
            self.picker.reload(self);
        }
    }

    fn is_entire_pc(&self) -> bool {
        matches!(*self.picker.selected.borrow(), Some(AudioSource::EntirePc))
    }

    fn selected_source(&self) -> Option<AudioSource> {
        self.picker.selected.borrow().clone()
    }

    fn source_badge(&self, state: &str) {
        if self.picker.selected.borrow().is_none() {
            self.source_state.set_text("No source selected");
            return;
        }
        let scope = if self.is_entire_pc() {
            "Entire PC audio"
        } else {
            "Window audio"
        };
        self.source_state.set_text(&format!("{state} · {scope}"));
    }

    fn selection(&self) {
        if let Some(ctrl) = self.controller.borrow().as_ref() {
            ctrl.source().select(self.selected_source());
        }
        if self.active.borrow().is_none() {
            self.source_badge("Idle");
        }
        self.appearance.layout(self);
    }

    fn start(&self) {
        self.begin(false);
    }

    fn begin(&self, shortcut_only: bool) {
        if self.active.borrow().is_some() {
            return;
        }
        let Some(target) = self.selected_source() else {
            return;
        };
        let (send, updates) = mpsc::channel();
        let notice = self.notice.sender();
        let stop = Arc::new(AtomicBool::new(false));
        self.open_session(Session {
            stop: stop.clone(),
            updates,
            shortcut_only,
        });
        let source = self
            .controller
            .borrow()
            .as_ref()
            .map(|c| c.source())
            .unwrap_or_default();
        let spoken = self.spoken.clone();
        source.continuous(!shortcut_only);
        self.transcript_boundary.store(0, Ordering::Release);
        let boundary = self.transcript_boundary.clone();
        thread::spawn(move || {
            let emit = |epoch, event| {
                if send.send((epoch, event)).is_ok() {
                    notice.notice();
                }
            };
            let result = audio::run(
                target,
                boundary,
                shortcut_only,
                stop,
                source.clone(),
                spoken,
                &emit,
            );
            source.seal(result.is_err());
            emit(None, Update::Done(result));
        });
    }

    fn open_session(&self, session: Session) {
        self.active.replace(Some(session));
        self.clear_pair();
        self.draft.clear();
        self.transcript_label.set_text("Transcript");
        self.first_session_line.set(true);
        self.display_failed.set(false);
        self.showing_backlog.set(false);
        self.deferred_activity.take();
        self.floating.set_capture_status(Some("Opening audio…"));
        self.stop_button.set_enabled(true);
        self.picker.suspend();
        self.status.set_text(if self.is_entire_pc() {
            "Opening entire PC audio..."
        } else {
            "Opening app audio..."
        });
        self.source_badge("Starting");
        self.appearance.layout(self);
    }

    fn finishing(&self) {
        if self.stop_button.enabled() {
            self.stop_button.set_enabled(false);
            self.clear_pair();
            self.draft.clear();
            self.floating
                .set_capture_status(Some("Finishing buffered speech…"));
            self.source_badge("Finishing");
            self.status
                .set_text("Stopping capture and finishing buffered speech...");
        }
    }

    fn stop(&self) {
        if let Some(c) = self.controller.borrow().as_ref() {
            c.source().continuous(false);
        }
        self.disarm();
        self.sounds_button.set_enabled(false);
        if let Some(s) = &*self.active.borrow() {
            s.stop.store(true, Ordering::Release);
            self.finishing();
        }
    }

    fn receive_shortcut(&self, source: &hold_to_type::Source, start: impl FnOnce()) {
        self.sync_recovery(source);
        let (request, notes) = source.events();
        if request && self.armed.get() && self.active.borrow().is_none() {
            start();
        }
        for note in notes {
            self.shortcut_status(&note);
        }
    }
    fn shortcut_status(&self, message: &str) {
        let recovery_notice = matches!(
            message,
            hold_to_type::UNCERTAIN
                | hold_to_type::RECOVERY_FULL
                | hold_to_type::PARTIAL
                | hold_to_type::UNSENT
        );
        if recovery_notice
            || matches!(
                message,
                "Shortcut disarmed before delivery."
                    | "Dictation cancelled before delivery."
                    | "Focus changed; pending delivery cancelled."
            )
            || message.starts_with("Dictation cancelled:")
        {
            if let Some(head) = self
                .recovered
                .borrow()
                .as_ref()
                .and_then(|(src, _)| src.recovery_head())
            {
                self.recovery_warning(head.warning());
                return;
            }
            if recovery_notice
                || matches!(
                    self.delivery_status.text().as_str(),
                    hold_to_type::DRAFT_STOPPED | hold_to_type::DRAFT_WRITTEN
                )
            {
                return;
            }
        }
        self.delivery_status.set_text(message);
        self.feedback_error("delivery", message);
        if !self.settings_open.get() {
            self.status.set_text(message);
        }
    }
    fn receive(&self) {
        let before = (
            self.has_transcript(),
            self.active.borrow().is_some(),
            self.confirmed_text_exists(),
        );
        let shortcuts = self.controller.borrow().as_ref().map(|c| c.source());
        if let Some(src) = shortcuts {
            self.receive_shortcut(&src, || self.begin(true));
        }
        let mut next = None;
        loop {
            let pop = || {
                self.active.borrow().as_ref().and_then(|s| {
                    s.updates.try_iter().find_map(|(epoch, event)| {
                        epoch
                            .is_none_or(|v| v == self.transcript_boundary.load(Ordering::Acquire))
                            .then_some(event)
                    })
                })
            };
            let event = next.take().or_else(pop);
            match event {
                Some(Update::Delivery(message)) => self.shortcut_status(&message),
                Some(Update::Backend(name)) => self.backend.set_text(&format!("Local · {name}")),
                Some(Update::Language(name)) => self
                    .transcript_label
                    .set_text(&format!("Transcript · {name}")),
                Some(Update::Ready) => {
                    if !self.stop_button.enabled() {
                        continue;
                    }
                    if self
                        .active
                        .borrow()
                        .as_ref()
                        .is_some_and(|s| s.shortcut_only)
                    {
                        self.source_badge("Dictating");
                        self.floating
                            .set_capture_status(Some("Dictating to a text field"));
                        self.status.set_text("");
                        continue;
                    }
                    self.source_badge("Listening");
                    self.floating
                        .set_capture_status(Some("Waiting for playback…"));
                    self.status.set_text("Waiting for playback…");
                }
                Some(Update::Finishing) => self.finishing(),
                Some(Update::Backlog(message)) => {
                    self.showing_backlog.set(!message.is_empty());
                    if self.stop_button.enabled() {
                        self.status.set_text(if message.is_empty() {
                            self.deferred_activity
                                .take()
                                .unwrap_or("Caught up. Listening for more audio...")
                        } else {
                            message
                        });
                    }
                }
                Some(Update::Activity(message)) => {
                    if self.stop_button.enabled() {
                        self.floating.set_capture_status(Some(message));
                        if self.showing_backlog.get() {
                            self.deferred_activity.set(Some(message));
                        } else {
                            self.status.set_text(message);
                        }
                    }
                }
                Some(Update::Draft(mut line, mut language)) => {
                    // A burst of tentative guesses needs only one paint. Never
                    // cross an activity, language, final, error or stop event.
                    loop {
                        match pop() {
                            Some(Update::Draft(newer, lang)) => {
                                line = newer;
                                language = lang;
                            }
                            other => {
                                next = other;
                                break;
                            }
                        }
                    }
                    if self.stop_button.enabled() {
                        self.draft.set_text(&line);
                        let revision = self.floating.draft(&line);
                        self.caption_draft
                            .replace((!line.trim().is_empty()).then_some((language, line)));
                        self.translate_current(revision);
                    }
                }
                Some(Update::Incomplete(line, stage)) => {
                    self.clear_pair();
                    match stage {
                        audio::CaptionStage::Final(paragraph) => {
                            if !self.append_final(&line, paragraph) {
                                continue;
                            }
                            if self.stop_button.enabled() {
                                self.floating.confirm(&line);
                            }
                        }
                        audio::CaptionStage::Draft if self.stop_button.enabled() => {
                            self.draft.set_text(&line);
                            self.floating.draft(&line);
                        }
                        _ => (),
                    }
                    if !self.display_failed.get() {
                        self.status
                            .set_text("Incomplete caption text marked with �.");
                    }
                }
                Some(Update::Text(line, paragraph, language)) => {
                    if !self.append_final(&line, paragraph) {
                        continue;
                    }
                    if self.stop_button.enabled() {
                        let revision = self.floating.confirm(&line);
                        self.caption_draft.take();
                        self.caption_final.replace(Some((language, line)));
                        self.translate_current(revision);
                    }
                    if self.stop_button.enabled() && !self.showing_backlog.get() {
                        self.status.set_text("");
                    }
                }
                Some(Update::Done(result)) => {
                    self.clear_pair();
                    self.floating.set_capture_status(None);
                    self.showing_backlog.set(false);
                    self.deferred_activity.take();
                    let automatic = self
                        .active
                        .borrow()
                        .as_ref()
                        .is_some_and(|s| s.shortcut_only);
                    if let Some(c) = self.controller.borrow().as_ref() {
                        c.source().finished();
                    }
                    self.draft.clear();
                    self.active.take();
                    if self.settings_open.get() {
                        self.appearance.layout(self);
                    }
                    self.stop_button.set_enabled(false);
                    self.selection();
                    self.register_shortcut();
                    match result {
                        Ok(()) if self.display_failed.get() => self.status.set_text("Stopped: the last text did not fit. Copy the transcript before restarting."),
                        Ok(()) if self.picker.selected.borrow().is_none() => self.status.set_text("Stopped. Choose an audio source."),
                        Ok(()) => self
                            .status
                            .set_text("Stopped"),
                        Err(e) => {
                            self.status.set_text("Capture stopped.");
                            if automatic {self.shortcut_status(&format!("Shortcut capture stopped: {e:#}"));}
                            else if self.exit_state.get() == dictation_recovery::ExitState::Open {
                                nwg::modal_error_message(
                                    &self.window,
                                    "Cannot continue",
                                    &format!("{e:#}"),
                                );
                            }
                        }
                    }
                    if self.exit_state.get() == dictation_recovery::ExitState::Approved {
                        nwg::stop_thread_dispatch();
                    }
                }
                None => break,
            }
        }
        self.receive_translation();
        if before
            != (
                self.has_transcript(),
                self.active.borrow().is_some(),
                self.confirmed_text_exists(),
            )
        {
            self.appearance.layout(self);
        }
    }

    fn append_final(&self, line: &str, paragraph: bool) -> bool {
        self.draft.clear();
        if self.display_failed.get() {
            return false;
        }
        if self.append_confirmed(line, paragraph || self.first_session_line.get()) {
            if !line.is_empty() {
                self.first_session_line.set(false);
            }
            return true;
        }
        self.display_failed.set(true);
        self.stop();
        self.status
            .set_text("Transcript field is full. Capture is stopping.");
        false
    }

    fn sync_transcript_actions(&self) {
        let visible = !self.picker.open.get() && !self.settings_open.get();
        self.clear_button
            .set_enabled(visible && self.can_clear_transcript());
        self.all_button
            .set_enabled(visible && self.confirmed_text_exists());
        self.copy_button
            .set_enabled(visible && !self.text.selection().is_empty());
    }
    fn confirmed_text_exists(&self) -> bool {
        unsafe { GetWindowTextLengthW(appearance::hwnd(&self.text.handle)) > 0 }
    }
    fn has_transcript(&self) -> bool {
        unsafe {
            GetWindowTextLengthW(appearance::hwnd(&self.text.handle)) > 0
                || GetWindowTextLengthW(appearance::hwnd(&self.draft.handle)) > 0
        }
    }
    fn can_clear_transcript(&self) -> bool {
        // The decoder can still publish confirmed text when neither field has text.
        self.has_transcript()
            || self
                .active
                .borrow()
                .as_ref()
                .is_some_and(|s| !s.shortcut_only)
    }
    fn clear_transcript(&self) {
        if !self.can_clear_transcript() {
            return;
        }
        let restore_focus = self.clear_button.focus();
        if !self
            .active
            .borrow()
            .as_ref()
            .is_some_and(|s| s.shortcut_only)
        {
            let cut = hold_to_type::clock();
            if let Some(c) = self.controller.borrow().as_ref() {
                c.source().clear_history(cut);
            }
            self.transcript_boundary.store(cut, Ordering::Release);
        }
        self.clear_confirmed();
        self.draft.clear();
        self.clear_caption_text();
        self.deferred_activity.take();
        self.transcript_label.set_text("Transcript");
        self.display_failed.set(false);
        self.appearance.layout(self);
        if restore_focus && self.text.visible() {
            self.text.set_focus();
        } else if restore_focus {
            self.panel_button.set_focus();
        }
    }

    fn copy_selection(&self) {
        self.copy_original(false);
    }

    fn copy_all(&self) {
        self.copy_original(true);
    }
    fn copy_original(&self, all: bool) {
        self.copy_original_with(all, paragraph_copy::write_clipboard);
    }
    fn copy_original_with(
        &self,
        all: bool,
        write: impl FnOnce(windows_sys::Win32::Foundation::HWND, &[u16]) -> anyhow::Result<()>,
    ) {
        if let Err(e) = transcript_view::copy_text(&self.text, all, write) {
            let msg = format!("Could not copy transcript: {e:#}");
            self.status.set_text(&msg);
            self.feedback_error("copy", &msg);
        } else {
            if self.feedback.borrow().error_for("copy") == Some(self.status.text().as_str()) {
                self.status.set_text("");
            }
            self.feedback_clear("copy");
        }
    }

    fn close(&self, event: &nwg::EventData) {
        self.store_opacity();
        if let nwg::EventData::OnWindowClose(data) = event {
            data.close(false);
        }
        if self.exit_state.get() != dictation_recovery::ExitState::Open
            || !self.confirm_recovery_exit()
        {
            return;
        }
        self.floating.hide();
        if self.active.borrow().is_some() {
            self.stop();
        } else {
            nwg::stop_thread_dispatch();
        }
    }
}

fn main() {
    let start = || -> anyhow::Result<()> {
        let exe = std::env::current_exe()?;
        // Existing taskbar pins target this filename in the previous install directory.
        if exe
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("WindowTranscriber.exe"))
        {
            std::process::Command::new(exe.with_file_name("StolasCaptions.exe"))
                .args(std::env::args_os().skip(1))
                .spawn()?;
            return Ok(());
        }
        launch()
    };
    if let Err(e) = start() {
        nwg::error_message("Cannot open Stolas Captions", &format!("{e:#}"));
    }
}

#[cfg(test)]
mod backlog_ui_tests {
    use super::*;

    fn synthetic_session(app: &App) -> mpsc::Sender<(Option<u64>, Update)> {
        let (tx, updates) = mpsc::channel();
        app.open_session(Session {
            stop: Arc::new(AtomicBool::new(false)),
            updates,
            shortcut_only: false,
        });
        tx
    }

    #[test]
    fn clear_during_draft_only_stop_discards_buffered_final() {
        private_desktop();
        nwg::init().unwrap();
        let a = App::build_ui(Default::default()).unwrap();
        unsafe {
            ShowWindow(appearance::hwnd(&a.window.handle), SW_SHOWNOACTIVATE);
        }
        let tx = synthetic_session(&a);
        let epoch = a.transcript_boundary.load(Ordering::Acquire);
        let lang = engine::Language::English;
        tx.send((Some(epoch), Update::Draft("Pending".into(), lang)))
            .unwrap();
        a.receive();
        a.stop();
        assert!(!a.has_transcript());
        a.sync_transcript_actions();
        let available = a.clear_button.enabled();
        tx.send((
            Some(epoch),
            Update::Text("Buffered final".into(), false, lang),
        ))
        .unwrap();
        unsafe {
            SendMessageW(appearance::hwnd(&a.clear_button.handle), BM_CLICK, 0, 0);
        }
        tx.send((None, Update::Done(Ok(())))).unwrap();
        a.receive();
        assert_eq!((available, a.text.text()), (true, String::new()));
        assert!(!a.clear_button.enabled());
        let (_, updates) = mpsc::channel();
        a.open_session(Session {
            stop: Arc::new(AtomicBool::new(false)),
            updates,
            shortcut_only: true,
        });
        let before = a.transcript_boundary.load(Ordering::Acquire);
        a.clear_transcript();
        assert!(!a.clear_button.enabled());
        assert_eq!(a.transcript_boundary.load(Ordering::Acquire), before);
        a.text.set_text("Older transcript");
        a.clear_transcript();
        assert!(!a.has_transcript());
        assert_eq!(a.transcript_boundary.load(Ordering::Acquire), before);
    }

    #[test]
    fn capture_navigation_retains_confirmed_text_across_sessions() {
        private_desktop();
        nwg::init().unwrap();
        let app = App::build_ui(Default::default()).unwrap();
        let first = synthetic_session(&app);
        let en = engine::Language::English;
        first.send((None, Update::Ready)).unwrap();
        first.send((None, Update::Language("English"))).unwrap();
        first
            .send((None, Update::Text("First session.".into(), false, en)))
            .unwrap();
        first
            .send((None, Update::Draft("Old draft".into(), en)))
            .unwrap();
        app.receive();
        app.stop();
        first.send((None, Update::Done(Ok(())))).unwrap();
        app.receive();
        let second = synthetic_session(&app);
        assert!(first.send((None, Update::Language("English"))).is_err());
        second.send((None, Update::Ready)).unwrap();
        app.receive();
        assert_eq!(app.text.text(), "First session.");
        assert_eq!(app.draft.text(), "");
        assert_eq!(app.transcript_label.text(), "Transcript");
        assert!(app.caption_draft.borrow().is_none() && app.caption_final.borrow().is_none());
        second
            .send((
                None,
                Update::Text("Otra voz.".into(), false, engine::Language::Spanish),
            ))
            .unwrap();
        second
            .send((
                None,
                Update::Text("Sigue.".into(), false, engine::Language::Spanish),
            ))
            .unwrap();
        app.receive();
        assert_eq!(app.text.text(), "First session.\r\n\r\nOtra voz. Sigue.");
        app.clear_transcript();
        assert!(!app.has_transcript());
    }

    #[test]
    fn capture_navigation_refresh_after_whole_pc_stop() {
        private_desktop();
        nwg::init().unwrap();
        let app = App::build_ui(Default::default()).unwrap();
        app.picker.selected.replace(Some(AudioSource::EntirePc));
        let tx = synthetic_session(&app);
        app.stop();
        tx.send((None, Update::Done(Ok(())))).unwrap();
        app.receive();
        app.open_picker();
        assert!(app.refresh_button.enabled() && app.is_entire_pc());
    }

    #[test]
    #[ignore = "tools/private_ui.py supplies a non-input desktop, disposable profile and foreign fixture window"]
    fn picker_refresh_reveals_new_window_after_stop() -> anyhow::Result<()> {
        use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
        let expected = std::env::var("STOLAS_FIXTURE_DESKTOP")?;
        assert!(expected.starts_with("StolasAudit"));
        assert_eq!(
            std::env::var("LOCALAPPDATA")?,
            std::env::var("STOLAS_FIXTURE_ROOT")?
        );
        let new_window = std::env::var("STOLAS_FIXTURE_WINDOW")?.parse::<usize>()?
            as windows_sys::Win32::Foundation::HWND;
        let private = |tid| unsafe {
            let mut name = [0; 128];
            let mut used = 0;
            assert_ne!(
                GetUserObjectInformationW(
                    GetThreadDesktop(tid),
                    UOI_NAME,
                    name.as_mut_ptr().cast(),
                    256,
                    &mut used
                ),
                0
            );
            assert_eq!(
                String::from_utf16_lossy(&name[..(used as usize / 2) - 1]),
                expected
            );
        };
        private(unsafe { GetCurrentThreadId() });
        private(unsafe { GetWindowThreadProcessId(new_window, std::ptr::null_mut()) });
        assert_eq!(unsafe { IsWindowVisible(new_window) }, 0);
        nwg::init()?;
        let app = App::build_ui(Default::default())?;
        unsafe {
            ShowWindow(appearance::hwnd(&app.window.handle), SW_SHOWNOACTIVATE);
        }
        app.open_picker();
        app.pick_pc();
        assert!(app.is_entire_pc());
        let tx = synthetic_session(&app);
        tx.send((None, Update::Ready))?;
        app.receive();
        app.stop();
        tx.send((None, Update::Done(Ok(()))))?;
        app.receive();
        app.open_picker();
        assert!(app.refresh_button.enabled());
        unsafe {
            ShowWindow(new_window, SW_SHOWNOACTIVATE);
            SendMessageW(appearance::hwnd(&app.refresh_button.handle), BM_CLICK, 0, 0);
        }
        let card = app
            .cards()
            .into_iter()
            .find(|c| c.visible() && c.text() == "New playback fixture")
            .unwrap();
        unsafe {
            SendMessageW(appearance::hwnd(&card.handle), BM_CLICK, 0, 0);
        }
        assert!(
            matches!(app.selected_source(), Some(AudioSource::Window(t)) if t.hwnd() == new_window)
        );
        assert!(app.start_button.enabled() && app.active.borrow().is_none());
        Ok(())
    }

    #[test]
    fn capture_navigation_back_to_picker() {
        private_desktop();
        nwg::init().unwrap();
        let app = App::build_ui(Default::default()).unwrap();
        app.open_picker();
        app.settings_toggle();
        app.dictation_settings();
        app.settings_toggle();
        assert!(app.settings_open.get() && !app.dictation_page.get());
        app.settings_toggle();
        assert!(app.picker.open.get() && !app.settings_open.get());
        assert!(app.settings_button.focus());
    }

    #[test]
    fn capture_navigation_strip_tracks_the_stream_not_window_visibility() -> anyhow::Result<()> {
        private_desktop();
        nwg::init()?;
        let app = App::build_ui(Default::default())?;
        let class: Vec<_> = "StolasCaptions.FloatingCaptions\0".encode_utf16().collect();
        app.toggle_captions();
        let strip = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(strip, &mut pid);
        }
        assert_eq!(pid, std::process::id());
        let title = || {
            let mut buf = [0; 256];
            let n = unsafe { GetWindowTextW(strip, buf.as_mut_ptr(), buf.len() as i32) };
            String::from_utf16_lossy(&buf[..n as usize])
        };
        assert!(app.active.borrow().is_none());
        assert_eq!(title(), "Captions: Capture stopped");
        let tx = synthetic_session(&app);
        assert_eq!(title(), "Captions: Opening audio…");
        tx.send((None, Update::Ready))?;
        app.receive();
        assert_eq!(title(), "Captions: Waiting for playback…");
        for activity in [
            "Playback packets are silent or too quiet.",
            "Voice detected; no words recognized.",
        ] {
            tx.send((None, Update::Activity(activity)))?;
            app.receive();
            assert_eq!(title(), format!("Captions: {activity}"));
        }
        tx.send((
            None,
            Update::Draft("Synthetic voice".into(), engine::Language::English),
        ))?;
        app.receive();
        assert_eq!(title(), "Live draft: Synthetic voice");
        tx.send((None, Update::Finishing))?;
        tx.send((
            None,
            Update::Draft("Late".into(), engine::Language::English),
        ))?;
        app.receive();
        assert_eq!(title(), "Captions: Finishing buffered speech…");
        assert!(app.draft.text().is_empty());
        tx.send((None, Update::Done(Ok(()))))?;
        app.receive();
        assert_eq!(title(), "Captions: Capture stopped");
        let focus = unsafe { GetFocus() };
        for visible in [true, false] {
            if !visible {
                app.floating.hide();
            }
            let before = app.floating.paint_count();
            app.floating
                .set_translation_position(Some(floating_captions::TranslationPosition::Below));
            for i in 0..32 {
                let revision = app.floating.draft(&format!("Synthetic draft {i}"));
                assert!(
                    app.floating
                        .apply_translation(revision, &format!("Traducción {i}"))
                );
                unsafe {
                    windows_sys::Win32::Graphics::Gdi::UpdateWindow(strip);
                }
            }
            let paints = app.floating.paint_count() - before;
            assert_eq!(
                paints > 0,
                visible,
                "Unexpected caption render count: {paints}"
            );
            assert_eq!(unsafe { GetFocus() }, focus);
        }
        Ok(())
    }

    #[test]
    fn capture_navigation_reverse_tab_uses_a_visible_control() -> anyhow::Result<()> {
        private_desktop();
        nwg::init()?;
        let app = App::build_ui(Default::default())?;
        let root = appearance::hwnd(&app.window.handle);
        unsafe {
            ShowWindow(root, SW_SHOWNOACTIVATE);
            SetActiveWindow(root);
            assert_eq!(GetActiveWindow(), root);
            app.settings_toggle();
            let focus = GetFocus();
            assert_eq!(focus, appearance::hwnd(&app.dictation_button.handle));
            let expected = GetNextDlgTabItem(root, focus, 1);
            let mut previous = [0; 256];
            assert_ne!(GetKeyboardState(previous.as_mut_ptr()), 0);
            let mut shift = previous;
            shift[VK_SHIFT as usize] = 0x80;
            assert_ne!(SetKeyboardState(shift.as_ptr()), 0);
            let msg = MSG {
                hwnd: focus,
                message: WM_KEYDOWN,
                wParam: VK_TAB as usize,
                ..Default::default()
            };
            let handled = IsDialogMessageW(root, &msg);
            SetKeyboardState(previous.as_ptr());
            assert_ne!(handled, 0);
            assert_eq!(GetFocus(), expected);
            assert_ne!(IsWindowVisible(expected), 0);
            assert_ne!(IsWindowEnabled(expected), 0);
        }
        Ok(())
    }

    #[test]
    fn confirmed_text_follows_the_viewport_not_the_caret() -> anyhow::Result<()> {
        use windows_sys::Win32::UI::Controls::{
            EM_GETFIRSTVISIBLELINE, EM_LINESCROLL, EM_SETLIMITTEXT,
        };
        private_desktop();
        nwg::init()?;
        let app = App::build_ui(Default::default())?;
        let root = appearance::hwnd(&app.window.handle);
        let edit = appearance::hwnd(&app.text.handle);
        unsafe {
            ShowWindow(root, SW_SHOWNOACTIVATE);
            app.appearance.layout(&app);
            SendMessageW(edit, EM_SETLIMITTEXT, 500000, 0);
            app.settings_button.set_focus();
            let focus = GetFocus();
            assert_ne!(focus, edit);
            let top = || SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
            let bottom = || {
                SendMessageW(edit, WM_VSCROLL, SB_BOTTOM as usize, 0);
                top()
            };
            let assert_live = || {
                let actual = top();
                assert_eq!(actual, bottom(), "last wrapped line not visible");
            };
            let phrase = "Prueba de línea envuelta con palabras y acentos. ".repeat(40);
            for _ in 0..40 {
                assert!(app.append_final(&phrase, true));
                assert_live();
            }
            assert!(top() > 20);
            SendMessageW(edit, EM_LINESCROLL, 0, -1);
            let paused = top();
            assert!(app.append_final(&phrase, false));
            assert_eq!(top(), paused);
            bottom();
            assert!(app.append_final(&phrase, true));
            assert_live();
            app.text.set_selection(66000..66022);
            let selected_top = top();
            app.sync_transcript_actions();
            assert!(app.copy_button.enabled() && app.all_button.enabled());
            let expected: Vec<_> = app.text.text().encode_utf16().collect();
            transcript_view::copy_text(&app.text, false, |_, data| {
                assert_eq!(&data[..data.len() - 1], &expected[66000..66022]);
                Ok(())
            })?;
            assert!(app.append_final(&phrase, true));
            assert_eq!(app.text.selection(), 66000..66022);
            assert_eq!(top(), selected_top);
            let end = GetWindowTextLengthW(edit) as u32;
            let snippet = "🚆 Cafe\u{301} ¿Sí?";
            assert!(app.append_final(snippet, false));
            let utf16: Vec<_> = snippet.encode_utf16().chain([0]).collect();
            let range = end + 1..end + utf16.len() as u32;
            assert!(range.start > 65535);
            app.text.set_selection(range.clone());
            let line = top();
            app.draft.set_text("Not confirmed");
            app.copy_original_with(false, |_, data| {
                assert_eq!(data, utf16);
                anyhow::bail!("Synthetic clipboard busy")
            });
            assert!(
                app.status.text().contains("Could not copy")
                    && app
                        .settings_status
                        .text()
                        .contains("Synthetic clipboard busy")
            );
            app.copy_original_with(false, |_, data| {
                assert_eq!(data, utf16);
                Ok(())
            });
            assert!(
                !app.settings_status
                    .text()
                    .contains("Synthetic clipboard busy")
            );
            let mut times = Vec::new();
            for _ in 0..31 {
                let begin = std::time::Instant::now();
                assert!(
                    transcript_view::copy_text(&app.text, false, |_, data| {
                        assert_eq!(data, utf16);
                        anyhow::bail!("Synthetic clipboard busy")
                    })
                    .is_err()
                );
                times.push(begin.elapsed().as_micros());
            }
            times.sort_unstable();
            eprintln!(
                "Explicit selection copy incl. rejected in-memory sink: {} UTF-16 units, p50/p95 {} / {} us (n=31)",
                GetWindowTextLengthW(edit),
                times[15],
                times[29]
            );
            assert_eq!(app.text.selection(), range);
            assert_eq!(top(), line);
            app.text.set_selection(66000..66022);
            let expected: Vec<_> = app.text.text().encode_utf16().chain([0]).collect();
            assert!(
                transcript_view::copy_text(&app.text, true, |_, data| {
                    assert_eq!(data, expected);
                    anyhow::bail!("Clipboard busy")
                })
                .is_err()
            );
            assert_eq!(app.text.selection(), 66000..66022);
            assert_eq!(top(), selected_top);
            let anchor = SendMessageW(
                edit,
                windows_sys::Win32::UI::Controls::EM_LINEINDEX,
                top() as usize,
                0,
            ) as usize;
            app.appearance.zoom(&app, 1);
            assert_eq!(app.text.selection(), 66000..66022);
            assert_eq!(
                top(),
                SendMessageW(
                    edit,
                    windows_sys::Win32::UI::Controls::EM_LINEFROMCHAR,
                    anchor,
                    0
                )
            );
            app.text.set_selection(0..0);
            bottom();
            SetWindowPos(
                root,
                std::ptr::null_mut(),
                0,
                0,
                475,
                565,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            app.appearance.toggle(&app);
            assert_ne!(IsWindowVisible(edit), 0);
            assert_live();
            assert!(app.append_final(&phrase, true));
            assert_live();
            app.appearance.zoom(&app, -1);
            assert_live();
            SendMessageW(edit, EM_LINESCROLL, 0, -12);
            app.clear_transcript();
            assert!(app.append_final(&phrase, false));
            assert_live();
            assert_eq!(GetFocus(), focus);
        }
        Ok(())
    }

    #[test]
    fn clear_keeps_capture_and_rejects_pre_clear_results() {
        private_desktop();
        nwg::init().unwrap();
        let app = App::build_ui(Default::default()).unwrap();
        let root = appearance::hwnd(&app.window.handle);
        unsafe {
            ShowWindow(root, SW_SHOWNOACTIVATE);
            app.appearance.layout(&app);
            assert_ne!(
                IsWindowVisible(appearance::hwnd(&app.clear_button.handle)),
                0
            );
            assert!(!app.clear_button.enabled());
            app.text.set_text("Before clear");
            for (width, height) in [(1020, 660), (475, 565)] {
                SetWindowPos(
                    root,
                    std::ptr::null_mut(),
                    0,
                    0,
                    width,
                    height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                if width == 475 {
                    app.appearance.toggle(&app);
                }
                app.appearance.layout(&app);
                let button = appearance::hwnd(&app.clear_button.handle);
                assert_ne!(IsWindowVisible(button), 0);
                assert_ne!(GetWindowLongW(button, GWL_STYLE) as u32 & WS_TABSTOP, 0);
                let mut clear = windows_sys::Win32::Foundation::RECT::default();
                GetWindowRect(button, &mut clear);
                for ctrl in [
                    &app.all_button.handle,
                    &app.larger_button.handle,
                    &app.smaller_button.handle,
                    &app.draft.handle,
                ] {
                    let mut r = windows_sys::Win32::Foundation::RECT::default();
                    GetWindowRect(appearance::hwnd(ctrl), &mut r);
                    assert!(
                        clear.left >= r.right
                            || clear.right <= r.left
                            || clear.top >= r.bottom
                            || clear.bottom <= r.top
                    );
                }
            }
        }
        app.clear_transcript();
        app.clear_transcript(); // Empty is a no-op.
        app.text.set_text("Idle transcript");
        app.clear_transcript();
        assert!(!app.has_transcript() && app.active.borrow().is_none());
        app.copy_all(); // Empty copy must not access the clipboard.
        app.picker.selected.replace(Some(AudioSource::EntirePc));
        let (send, updates) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        app.active.replace(Some(Session {
            stop: stop.clone(),
            updates,
            shortcut_only: false,
        }));
        app.stop_button.set_enabled(true);
        app.toggle_translation();
        let lang = engine::Language::Spanish;
        let old = app.transcript_boundary.load(Ordering::Acquire);
        send.send((Some(old), Update::Text("Anterior".into(), false, lang)))
            .unwrap();
        send.send((Some(old), Update::Draft("Borrador".into(), lang)))
            .unwrap();
        app.receive();
        let token = app.floating.invalidate_translation();
        assert!(app.floating.apply_translation(token, "Draft"));
        send.send((Some(old), Update::Text("Buffered".into(), false, lang)))
            .unwrap();
        unsafe {
            SendMessageW(appearance::hwnd(&app.clear_button.handle), BM_CLICK, 0, 0);
        }
        assert!(!app.floating.apply_translation(token, "Late translation"));
        assert!(!app.has_transcript() && app.is_entire_pc() && !stop.load(Ordering::Acquire));
        let new = app.transcript_boundary.load(Ordering::Acquire);
        send.send((Some(old), Update::Draft("Late draft".into(), lang)))
            .unwrap();
        send.send((Some(new), Update::Text("Nueva frase.".into(), true, lang)))
            .unwrap();
        app.receive();
        assert_eq!(app.text.text(), "Nueva frase.");
        assert!(app.draft.text().is_empty() && app.active.borrow().is_some());
        unsafe {
            SendMessageW(appearance::hwnd(&app.stop_button.handle), BM_CLICK, 0, 0);
        }
        assert!(stop.load(Ordering::Acquire) && !app.stop_button.enabled());
        app.clear_transcript();
        send.send((Some(new), Update::Text("Stop tail".into(), false, lang)))
            .unwrap();
        send.send((None, Update::Done(Ok(())))).unwrap();
        app.receive();
        assert!(!app.has_transcript() && app.active.borrow().is_none() && app.is_entire_pc());
    }

    #[test]
    fn automatic_requests_work_visible_or_minimized_without_starting_idle_capture() {
        private_desktop();
        nwg::init().unwrap();
        let app = App::build_ui(Default::default()).unwrap();
        let hwnd = appearance::hwnd(&app.window.handle);
        let source = hold_to_type::Source::default();
        let wakes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = wakes.clone();
        source.setup(move || {
            count.fetch_add(1, Ordering::Relaxed);
        });
        app.armed.set(true);
        for mode in [SW_SHOWNOACTIVATE, SW_SHOWMINNOACTIVE] {
            unsafe {
                ShowWindow(hwnd, mode);
                if mode == SW_SHOWNOACTIVATE {
                    SetActiveWindow(hwnd);
                    assert_eq!(GetActiveWindow(), hwnd);
                }
            }
            assert_eq!(unsafe { IsIconic(hwnd) } != 0, mode == SW_SHOWMINNOACTIVE);
            source.select(None);
            assert_eq!(
                source.fixture_press().unwrap_err().to_string(),
                "Choose an audio source"
            );
            let starts = Cell::new(0);
            app.receive_shortcut(&source, || starts.set(1));
            assert_eq!(starts.get(), 0);
            source.select(Some(AudioSource::EntirePc));
            source.fixture_press().unwrap();
            app.receive_shortcut(&source, || starts.set(starts.get() + 1));
            app.receive_shortcut(&source, || starts.set(starts.get() + 1));
            assert_eq!(starts.get(), 1);
            let (_, updates) = mpsc::channel();
            app.active.replace(Some(Session {
                stop: Arc::new(AtomicBool::new(false)),
                updates,
                shortcut_only: false,
            }));
            source.fixture_press().unwrap();
            app.receive_shortcut(&source, || panic!("must reuse the continuous stream"));
            assert!(!app.active.take().unwrap().stop.load(Ordering::Acquire));
            source.seal(true);
            source.finished();
        }
        assert_eq!(wakes.load(Ordering::Relaxed), 4);
    }

    pub(crate) fn private_desktop() {
        use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
        // Never switch the input desktop. Attach this new test thread only;
        // if isolation is unavailable, fail before creating any UI.
        let name: Vec<_> = format!("StolasCaptions-test-{}-{}\0", std::process::id(), unsafe {
            GetCurrentThreadId()
        })
        .encode_utf16()
        .collect();
        unsafe {
            let original = GetThreadDesktop(GetCurrentThreadId());
            let isolated = CreateDesktopW(
                name.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS,
                std::ptr::null(),
            );
            assert!(!isolated.is_null());
            assert_ne!(SetThreadDesktop(isolated), 0);
            assert_ne!(GetThreadDesktop(GetCurrentThreadId()), original);
        }
    }

    #[test]
    #[ignore = "requires private test profile and non-input desktop; see Test-Translation.ps1"]
    fn startup_registers_saved_binding_without_capture_or_global_input() -> anyhow::Result<()> {
        let fixtures =
            std::env::var_os("STOLAS_TEST_PCM").expect("private fixture directory required");
        assert_eq!(std::env::var_os("LOCALAPPDATA"), Some(fixtures));
        private_desktop();
        nwg::init()?;
        let app = App::build_ui(Default::default())?;
        let dir = crate::profile::directory()?;
        std::fs::create_dir_all(&dir)?;
        assert!(preferences::load_source()?.is_none());
        preferences::save_source(&AudioSource::EntirePc)?;
        assert!(matches!(
            preferences::load_source()?,
            Some(AudioSource::EntirePc)
        ));
        std::fs::write(dir.join("shortcut-source.txt"), "window 0 0 0")?;
        assert!(preferences::load_source()?.is_none());
        let file = dir.join("hold-shortcut.txt");
        assert!(!preferences::phrase_start()?);
        let c = hold_to_type::Controller::open()?;
        assert_eq!(c.binding(), "F8");
        assert_eq!(c.mode(), hold_to_type::Mode::Hold);
        c.set_mode(hold_to_type::Mode::Toggle)?;
        std::fs::write(&file, "Alt+-")?;
        let c = hold_to_type::Controller::open()?;
        assert_eq!(c.mode(), hold_to_type::Mode::Toggle);
        assert_eq!(c.binding(), "Alt+-");
        c.set_mode(hold_to_type::Mode::Hold)?;
        std::fs::write(&file, "F8")?;
        app.init_shortcut_with(|c| {
            assert_eq!(c.binding(), "F8");
            anyhow::bail!("Occupied fixture")
        });
        assert!(!app.armed.get() && app.delivery_status.text().contains("Occupied fixture"));
        app.toggle_phrase_start();
        assert!(preferences::phrase_start()? && app.active.borrow().is_none());
        let source = app.controller.borrow().as_ref().unwrap().source();
        source.select(Some(AudioSource::EntirePc));
        source.continuous(true);
        source.ready();
        let start = hold_to_type::clock();
        std::thread::sleep(std::time::Duration::from_millis(12));
        let previous = 50i16.to_le_bytes().repeat(160);
        source.packet(start, &previous);
        assert_eq!(source.retained_phrase_bytes(), previous.len());
        app.text.set_text("Before reset");
        app.sync_transcript_actions();
        unsafe {
            SendMessageW(appearance::hwnd(&app.clear_button.handle), BM_CLICK, 0, 0);
        }
        source.packet(start, &previous);
        assert!(!app.has_transcript() && source.retained_phrase_bytes() == 0);
        source.continuous(false);
        source.seal(false);
        source.finished();
        app.toggle_phrase_start();
        assert!(!preferences::phrase_start()? && app.active.borrow().is_none());
        app.register_shortcut_with(|c| {
            assert_eq!(c.binding(), "F8");
            Ok(())
        });
        assert!(app.armed.get() && app.active.borrow().is_none());
        app.toggle_sounds();
        assert!(!preferences::sound_enabled()?);
        app.toggle_wave();
        assert!(!hold_to_type::indicator::Options::load()?.wave);
        app.move_indicator();
        app.placement_panel
            .borrow()
            .as_ref()
            .unwrap()
            .nudge(-2, -3)?;
        app.move_indicator();
        assert!(hold_to_type::indicator::Options::load()?.position.is_some());
        app.move_indicator();
        app.cancel_placement();
        assert!(hold_to_type::indicator::Options::load()?.position.is_some());
        app.reset_position();
        assert!(hold_to_type::indicator::Options::load()?.position.is_none());
        assert!(app.active.borrow().is_none());
        app.disarm();
        app.controller.borrow().as_ref().unwrap().configure("")?;
        app.init_shortcut_with(|_| panic!("disabled shortcut attempted registration"));
        assert!(
            !app.armed.get()
                && app.delivery_status.text() == "Shortcut off"
                && app.active.borrow().is_none()
        );
        Ok(())
    }

    #[test]
    fn version_footer_fits_settings_without_a_tab_stop() -> anyhow::Result<()> {
        use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::ClientToScreen};
        private_desktop();
        nwg::init()?;
        let app = App::build_ui(Default::default())?;
        let root = appearance::hwnd(&app.window.handle);
        let label = appearance::hwnd(&app.settings_version.handle);
        unsafe {
            ShowWindow(root, SW_SHOWNOACTIVATE);
            assert_eq!(IsWindowVisible(label), 0);
            assert_eq!(GetWindowLongW(label, GWL_STYLE) as u32 & WS_TABSTOP, 0);
            app.muted.set(true);
            app.test_sound();
            assert!(app.settings_status.text().contains("off"));
            app.muted.set(false);
            app.test_sound(); // Test builds validate the wave without submitting it to an audio device.
            assert!(app.settings_status.text().contains("unavailable"));
            assert!(app.active.borrow().is_none());
            app.feedback_error("translation", "Missing model.");
            app.feedback_error("opacity", "Disk unavailable.");
            app.feedback_success("position", "Saved.");
            assert_eq!(app.settings_status.text(), "Error: Missing model.");
            app.feedback_clear("translation");
            assert_eq!(app.settings_status.text(), "Error: Disk unavailable.");
            app.feedback_clear("opacity");
            assert_eq!(app.settings_status.text(), "Done: Saved.");
            app.contextual_help(appearance::hwnd(&app.phrase_button.handle));
            assert_eq!(app.settings_status.text(), crate::feedback::PHRASE_HELP);
            app.feedback_error("phrase", "Preferences unavailable.");
            app.leave_contextual_help();
            assert_eq!(
                app.settings_status.text(),
                "Error: Preferences unavailable."
            );
            app.feedback_clear("phrase");
            assert_eq!(app.settings_status.text(), "Done: Saved.");
            app.settings_open.set(true);
            let long = "Synthetic storage error: fixture could not write the setting. ".repeat(5);
            app.feedback_error("fixture", &long);
            app.feedback_clear("opacity");
            assert!(app.review_feedback.visible() && app.settings_status.text().contains(&long));
            app.feedback_clear("fixture");
            assert!(!app.review_feedback.visible());
            app.opacity.set(77);
            app.appearance.apply_effective_theme(&app, true); // Simulated policy, only this private HWND.
            assert!(!app.opacity_slider.enabled() && !app.opacity_reset.enabled());
            assert_eq!(app.opacity_value.text(), "100%");
            assert!(!app.style_text.enabled());
            assert_eq!(app.style_text.text(), "Text: system color");
            app.reset_opacity();
            assert_eq!(app.opacity.get(), 77);
            app.appearance.apply_effective_theme(&app, false);
            assert!(app.opacity_reset.enabled() && app.style_text.enabled());
            assert_eq!(app.opacity_value.text(), "77%");
            app.settings_open.set(true);
            for (width, height, dpi) in [(475, 565, 96), (475, 565, 144), (1020, 660, 192)] {
                let px = |dip| (dip * dpi + 48) / 96;
                SetWindowPos(
                    root,
                    std::ptr::null_mut(),
                    0,
                    0,
                    px(width),
                    px(height),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
                app.appearance.layout_at_dpi(&app, dpi);
                assert_ne!(IsWindowVisible(label), 0);
                let visible = |h: &nwg::ControlHandle| IsWindowVisible(appearance::hwnd(h)) != 0;
                assert!(
                    !visible(&app.recover_button.handle)
                        && visible(&app.translate_target.handle)
                        && !app.translate_target.enabled()
                        && !app.translate_position.enabled()
                );
                app.toggle_translation();
                assert!(
                    visible(&app.translate_target.handle)
                        && visible(&app.translate_position.handle)
                        && app.translate_position.enabled()
                );
                app.toggle_translation();
                let source = hold_to_type::Source::default();
                source.fixture_uncertain("Recovered fixture");
                app.sync_recovery(&source);
                app.appearance.layout_at_dpi(&app, dpi);
                assert!(visible(&app.recover_button.handle));
                app.review_fragment(
                    &source,
                    source.recovery_head().unwrap(),
                    dictation_recovery::Action::Append,
                );
                assert!(!visible(&app.recover_button.handle));
                app.feedback_error("layout", &long);
                app.appearance.layout_at_dpi(&app, dpi);
                app.review_feedback.set_focus();
                assert!(
                    visible(&app.review_feedback.handle)
                        && app.settings_status.text().contains(&long)
                );
                assert_eq!(
                    app.settings_version.text(),
                    format!("Version {}", env!("CARGO_PKG_VERSION"))
                );
                let mut footer = RECT::default();
                GetWindowRect(label, &mut footer);
                let mut client = RECT::default();
                GetClientRect(root, &mut client);
                let mut end = windows_sys::Win32::Foundation::POINT {
                    x: client.right,
                    y: client.bottom,
                };
                ClientToScreen(root, &mut end);
                assert!((px(16) - 2..=px(16) + 2).contains(&(end.x - footer.right)));
                assert!((px(6) - 2..=px(6) + 2).contains(&(end.y - footer.bottom)));
                let mut detail = RECT::default();
                GetWindowRect(appearance::hwnd(&app.review_feedback.handle), &mut detail);
                assert!(
                    detail.right <= end.x
                        && detail.bottom <= footer.top
                        && detail.left < detail.right
                );
                for control in [
                    &app.settings_status.handle,
                    &app.recover_button.handle,
                    &app.test_sound_button.handle,
                    &app.mode_button.handle,
                    &app.f8_button.handle,
                    &app.spoken_button.handle,
                ] {
                    let mut other = RECT::default();
                    GetWindowRect(appearance::hwnd(control), &mut other);
                    assert!(
                        footer.left >= other.right
                            || footer.top >= other.bottom
                            || footer.right <= other.left
                            || footer.bottom <= other.top
                    );
                }
                app.feedback_clear("layout");
            }
            app.settings_open.set(false);
            app.appearance.layout(&app);
            assert_eq!(IsWindowVisible(label), 0);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires private test profile and non-input desktop; see Test-Translation.ps1"]
    fn spoken_language_keyboard_and_persistence() {
        let profile =
            std::env::var_os("STOLAS_TEST_PCM").expect("Missing synthetic test directory");
        assert_eq!(std::env::var_os("LOCALAPPDATA"), Some(profile));
        private_desktop();
        nwg::init().unwrap();
        let app = App::build_ui(Default::default()).unwrap();
        unsafe {
            ShowWindow(appearance::hwnd(&app.window.handle), SW_SHOWNOACTIVATE);
        }
        assert_eq!(app.window.text(), "Stolas Captions");
        assert_eq!(app.brand.text(), "Stolas Captions");
        app.settings_toggle();
        let hwnd = appearance::hwnd(&app.spoken_button.handle);
        unsafe {
            assert_ne!(GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_TABSTOP, 0);
            assert_ne!(IsWindowVisible(hwnd), 0);
        }
        assert!(preferences::Spoken::load().unwrap() == preferences::Spoken::Auto);
        for expected in [
            preferences::Spoken::Spanish,
            preferences::Spoken::English,
            preferences::Spoken::Auto,
        ] {
            unsafe {
                SendMessageW(hwnd, WM_KEYDOWN, VK_SPACE as usize, 0);
                SendMessageW(hwnd, WM_KEYUP, VK_SPACE as usize, 0);
            }
            assert_eq!(
                app.spoken_button.text(),
                format!("Spoken language: {}", expected.label())
            );
            assert!(preferences::Spoken::load().unwrap() == expected);
            assert!(!app.target_en.get() && !app.translation_on.get());
        }
    }

    #[test]
    #[ignore = "uses a private, non-input desktop and synthetic events only"]
    fn stop_drops_late_captions_but_keeps_final_transcript() {
        private_desktop();
        nwg::init().unwrap();
        let app = App::build_ui(Default::default()).unwrap();
        let (tx, updates) = mpsc::channel();
        let send = |event| tx.send((None, event));
        app.active.replace(Some(Session {
            stop: Arc::new(AtomicBool::new(false)),
            updates,
            shortcut_only: false,
        }));
        app.stop_button.set_enabled(true);
        app.toggle_translation();
        send(Update::Ready).unwrap();
        send(Update::Activity("No playback packets from Windows.")).unwrap();
        app.receive();
        assert_eq!(app.status.text(), "No playback packets from Windows.");
        send(Update::Backlog("Catching up.")).unwrap();
        send(Update::Activity(
            "Playback packets are silent or too quiet.",
        ))
        .unwrap();
        app.receive();
        assert_eq!(app.status.text(), "Catching up.");
        send(Update::Backlog("")).unwrap();
        let src = engine::Language::Spanish;
        app.receive();
        assert_eq!(
            app.status.text(),
            "Playback packets are silent or too quiet."
        );
        // All three consumers see the same synthetic byte damage; none may
        // return that text for prompting, translation or external insertion.
        for stage in [
            audio::CaptionStage::Draft,
            audio::CaptionStage::Final(false),
            audio::CaptionStage::Shortcut,
        ] {
            let parts: &[&[u8]] = &[b"inicio \xff ", b"final"];
            let passage = engine::read_segments(2, |i| Ok(parts[i as usize])).unwrap();
            assert!(
                audio::clean_passage(passage, stage, &|update| send(update).unwrap()).is_none()
            );
            app.receive();
            match stage {
                audio::CaptionStage::Draft => assert_eq!(app.draft.text(), "inicio � final"),
                audio::CaptionStage::Final(_) => {
                    assert!(app.text.text().contains("inicio � final"))
                }
                audio::CaptionStage::Shortcut => {
                    assert!(app.delivery_status.text().contains("nothing typed"))
                }
            }
            assert!(app.active.borrow().is_some() && app.stop_button.enabled());
            assert!(
                app.caption_draft.borrow().is_none()
                    && app.caption_final.borrow().is_none()
                    && app.translation_worker.borrow().is_none()
            );
        }
        // Same target bypasses inference. No device or keyboard controller is opened.
        send(Update::Text("¿Qué hora es?".into(), false, src)).unwrap();
        app.receive();
        assert!(app.text.text().contains("¿Qué hora es?"));
        assert!(
            app.caption_final
                .borrow()
                .as_ref()
                .is_some_and(|(_, text)| text == "¿Qué hora es?")
        );
        assert!(app.translation_worker.borrow().is_none());
        let token = app.floating.invalidate_translation();
        assert!(app.floating.apply_translation(token, "What time is it?"));
        app.switch_position();
        app.stop();
        send(Update::Draft("Tarde".into(), src)).unwrap();
        send(Update::Text("Son las tres.".into(), false, src)).unwrap();
        app.receive();
        assert!(app.caption_draft.borrow().is_none() && app.caption_final.borrow().is_none());
        assert!(!app.floating.apply_translation(token, "Late"));
        assert!(app.text.text().contains("Son las tres."));
        send(Update::Done(Ok(()))).unwrap();
        app.receive();
        assert!(app.active.borrow().is_none() && app.translation_worker.borrow().is_none());
    }

    #[test]
    #[ignore = "native controls with synthetic text only"]
    fn full_field_does_not_report_success_or_replace_existing_text() {
        nwg::init().unwrap();
        let app = App::build_ui(Default::default()).unwrap();
        app.text.set_text("First");
        unsafe {
            SendMessageW(
                appearance::hwnd(&app.text.handle),
                windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT,
                6,
                0,
            );
        }
        assert!(transcript_view::append(&app.text, "second", false).is_none());
        assert_eq!(app.text.text(), "First");
    }

    #[test]
    #[ignore = "opens only a synthetic app window; no audio or registered shortcuts"]
    fn backlog_notice_survives_transcript_updates_then_recovers() {
        nwg::init().unwrap();
        let app = App::build_ui(Default::default()).unwrap();
        let (tx, updates) = mpsc::channel();
        let send = |event| tx.send((None, event));
        app.active.replace(Some(Session {
            stop: Arc::new(AtomicBool::new(false)),
            updates,
            shortcut_only: false,
        }));
        app.stop_button.set_enabled(true);
        send(Update::Backlog("Catching up.")).unwrap();
        send(Update::Text(
            "Primera frase.".into(),
            false,
            engine::Language::Spanish,
        ))
        .unwrap();
        send(Update::Activity("Listening")).unwrap();
        app.receive();
        assert_eq!(app.status.text(), "Catching up.");
        assert_eq!(app.text.text(), "Primera frase.");
        send(Update::Backlog("")).unwrap();
        app.receive();
        assert_eq!(app.status.text(), "Listening");
        send(Update::Text(
            "Second sentence.".into(),
            false,
            engine::Language::English,
        ))
        .unwrap();
        send(Update::Done(Ok(()))).unwrap();
        app.receive();
        assert_eq!(app.text.text(), "Primera frase. Second sentence.");
        assert!(app.status.text().starts_with("Stopped"));
    }
}

fn launch() -> anyhow::Result<()> {
    launch_with(|_| ())
}

fn launch_with(ready: impl FnOnce(&App)) -> anyhow::Result<()> {
    unsafe {
        windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    nwg::init()?;
    nwg::Font::set_global_family("Segoe UI Variable Text")?;
    let app = std::rc::Rc::new(App::build_ui(Default::default())?);
    let opacity = preferences::load();
    if let Err(ref e) = opacity {
        app.feedback_error(
            "opacity",
            &format!("Saved opacity unavailable: {e}. Using 100%."),
        );
    }
    app.opacity.set(opacity.unwrap_or(100));
    app.opacity_slider.set_pos(app.opacity.get() as usize);
    app.caption_controls();
    match preferences::Spoken::load() {
        Ok(mode) => {
            *app.spoken.lock().unwrap() = mode;
            app.spoken_button
                .set_text(&format!("Spoken language: {}", mode.label()));
        }
        Err(e) => app.feedback_error(
            "language",
            &format!("Using automatic spoken language: {e:#}"),
        ),
    }
    app.load_caption_style();
    app.appearance.initialize(&app)?;
    unsafe {
        let draft = appearance::hwnd(&app.draft.handle);
        SetWindowPos(
            draft,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        SetTimer(
            appearance::hwnd(&app.window.handle),
            picker::VALIDATE,
            800,
            None,
        );
    }
    app.init_shortcut();
    match hold_to_type::indicator::Options::load() {
        Ok(opts) => app.panel_options.set(opts),
        Err(e) => app.feedback_error(
            "position",
            &format!("Indicator settings unavailable: {e:#}"),
        ),
    }
    app.sync_panel();
    match preferences::load_source() {
        Ok(Some(target)) => {
            app.picker.selected.replace(Some(target));
            app.targets.set_text(&app.picker.source_title());
            app.scope.set_text(if app.is_entire_pc() {
                "All apps and notifications"
            } else {
                "Includes child processes"
            });
            app.status.set_text("");
        }
        Ok(None) => app.status.set_text(""),
        Err(e) => app
            .status
            .set_text(&format!("Choose an audio source: {e:#}")),
    }
    app.selection();
    let weak = std::rc::Rc::downgrade(&app);
    let recorder =
        nwg::bind_raw_event_handler(&app.shortcut.handle, 0x10001, move |_, msg, key, bits| {
            weak.upgrade()?.recorder_message(msg, key, bits)
        })?;
    let weak = std::rc::Rc::downgrade(&app);
    let root_handler =
        nwg::bind_raw_event_handler(&app.window.handle, 0x10002, move |_, m, w, l| {
            let a = weak.upgrade()?;
            a.appearance.message(&a, m, w, l)
        })?;
    let mut buttons = Vec::new();
    paragraph_copy::bind(&app, &mut buttons, paragraph_copy::write_clipboard)?;
    for label in [
        &app.title.handle,
        &app.scope.handle,
        &app.backend.handle,
        &app.status.handle,
        &app.transcript_label.handle,
        &app.draft_label.handle,
        &app.hold_label.handle,
        &app.delivery_status.handle,
        &app.source_state.handle,
        &app.picker_title.handle,
        &app.picker_note.handle,
        &app.picker_hint.handle,
        &app.brand.handle,
        &app.settings_title.handle,
        &app.settings_version.handle,
        &app.opacity_label.handle,
        &app.opacity_value.handle,
        &app.captions_label.handle,
        &app.settings_status.handle,
        &app.style_size.handle,
        &app.style_preview.handle,
        &app.style_error.handle,
    ] {
        buttons.push(nwg::bind_raw_event_handler(
            label,
            0x10004,
            move |h, msg, w, l| {
                if matches!(msg, WM_NCCALCSIZE | WM_NCPAINT) {
                    Some(unsafe { DefWindowProcW(h.cast(), msg, w, l) })
                } else {
                    None
                }
            },
        )?);
        unsafe {
            SetWindowPos(
                appearance::hwnd(label),
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
    for h in [
        &app.start_button.handle,
        &app.stop_button.handle,
        &app.refresh_button.handle,
        &app.copy_button.handle,
        &app.all_button.handle,
        &app.clear_button.handle,
        &app.sounds_button.handle,
        &app.save_button.handle,
        &app.smaller_button.handle,
        &app.larger_button.handle,
        &app.panel_button.handle,
        &app.entire_pc.handle,
        &app.targets.handle,
        &app.card0.handle,
        &app.settings_button.handle,
        &app.captions_button.handle,
        &app.opacity_reset.handle,
        &app.dictation_button.handle,
        &app.mode_button.handle,
        &app.f8_button.handle,
        &app.captions_lock.handle,
        &app.caption_lines.handle,
        &app.translate.handle,
        &app.translate_target.handle,
        &app.spoken_button.handle,
        &app.recover_button.handle,
        &app.translate_position.handle,
        &app.test_sound_button.handle,
        &app.style_button.handle,
        &app.position_button.handle,
        &app.wave_button.handle,
        &app.reset_position_button.handle,
        &app.cancel_position_button.handle,
        &app.review_feedback.handle,
        &app.phrase_button.handle,
        &app.style_text.handle,
        &app.style_outline.handle,
        &app.style_width.handle,
        &app.style_shadow.handle,
        &app.style_smaller.handle,
        &app.style_larger.handle,
        &app.style_reset.handle,
        &app.card1.handle,
        &app.card2.handle,
        &app.back.handle,
        &app.prev.handle,
        &app.next.handle,
        &app.cancel.handle,
        &app.shortcut.handle,
    ] {
        let weak = std::rc::Rc::downgrade(&app);
        buttons.push(nwg::bind_raw_event_handler(
            h,
            0x10003,
            move |h, m, w, l| {
                let a = weak.upgrade()?;
                if matches!(m, BM_CLICK | WM_SETFOCUS)
                    && unsafe { IsWindowVisible(h.cast()) == 0 || IsWindowEnabled(h.cast()) == 0 }
                {
                    if m == WM_SETFOCUS {
                        let previous = w as windows_sys::Win32::Foundation::HWND;
                        if unsafe {
                            GetParent(previous) == appearance::hwnd(&a.window.handle)
                                && IsWindowVisible(previous) != 0
                                && IsWindowEnabled(previous) != 0
                        } {
                            unsafe {
                                SetFocus(previous);
                            }
                        }
                    }
                    return Some(0);
                }
                if m == WM_SETFOCUS {
                    a.contextual_help(h.cast());
                }
                if m == WM_KILLFOCUS
                    && [
                        appearance::hwnd(&a.phrase_button.handle),
                        appearance::hwnd(&a.spoken_button.handle),
                    ]
                    .contains(&h.cast())
                {
                    a.leave_contextual_help();
                }
                if h.cast() == appearance::hwnd(&a.position_button.handle)
                    && let Some(panel) = a.placement_panel.borrow().as_ref()
                {
                    if m == WM_GETDLGCODE && (VK_LEFT as usize..=VK_DOWN as usize).contains(&w) {
                        return Some(1);
                    }
                    if m == WM_KEYDOWN {
                        let delta = match w as u16 {
                            VK_LEFT => Some((-1, 0)),
                            VK_RIGHT => Some((1, 0)),
                            VK_UP => Some((0, -1)),
                            VK_DOWN => Some((0, 1)),
                            _ => None,
                        };
                        if let Some((dx, dy)) = delta {
                            if let Err(e) = panel.nudge(dx, dy) {
                                a.feedback_error("position", &e.to_string());
                            }
                            return Some(0);
                        }
                    }
                }
                if w == VK_ESCAPE as usize {
                    if m == WM_GETDLGCODE {
                        return Some(4);
                    }
                    if m == WM_KEYDOWN {
                        if l & (1 << 30) == 0 {
                            a.escape();
                        }
                        return Some(0);
                    }
                }
                a.appearance.button_message(&a, h.cast(), m, w)
            },
        )?);
    }
    for h in [
        &app.text.handle,
        &app.draft.handle,
        &app.targets.handle,
        &app.shortcut.handle,
    ] {
        let transcript = h == &app.text.handle;
        buttons.push(nwg::bind_raw_event_handler(
            h,
            0x10006,
            move |h, msg, _, _| {
                if transcript
                    && matches!(
                        msg,
                        WM_KEYUP
                            | WM_LBUTTONUP
                            | WM_LBUTTONDBLCLK
                            | WM_SETFOCUS
                            | WM_SETTEXT
                            | windows_sys::Win32::UI::Controls::EM_SETSEL
                    )
                {
                    unsafe {
                        PostMessageW(GetParent(h.cast()), appearance::TRANSCRIPT_ACTIONS, 0, 0);
                    }
                }
                if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) {
                    unsafe {
                        use windows_sys::Win32::Graphics::Gdi::{
                            InflateRect, InvalidateRect, MapWindowPoints,
                        };
                        let handle = h.cast();
                        let parent = GetParent(handle);
                        let mut r = Default::default();
                        GetWindowRect(handle, &mut r);
                        MapWindowPoints(std::ptr::null_mut(), parent, (&raw mut r).cast(), 2);
                        InflateRect(&mut r, 4, 4);
                        InvalidateRect(parent, &r, 1);
                    }
                }
                None
            },
        )?);
    }
    // Let the edit control size its own non-client frame, rather than NWG's
    // light-colored vertical-centering bands.
    buttons.push(nwg::bind_raw_event_handler(
        &app.shortcut.handle,
        0x10005,
        |h, msg, w, l| {
            if matches!(msg, WM_NCCALCSIZE | WM_NCPAINT) {
                Some(unsafe { DefWindowProcW(h.cast(), msg, w, l) })
            } else {
                None
            }
        },
    )?);
    unsafe {
        SetWindowPos(
            appearance::hwnd(&app.shortcut.handle),
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
    let weak = std::rc::Rc::downgrade(&app);
    buttons.push(nwg::bind_raw_event_handler(
        &app.style_preview.handle,
        0x10007,
        move |h, msg, wp, _| {
            let a = weak.upgrade()?;
            if !a.appearance.high_contrast() && matches!(msg, WM_PAINT | WM_PRINTCLIENT) {
                a.paint_style_preview(h.cast(), msg, wp);
                return Some(0);
            }
            None
        },
    )?);
    app.window.set_visible(true);
    ready(&app);
    nwg::dispatch_thread_events();
    for handler in buttons {
        nwg::unbind_raw_event_handler(&handler)?;
    }
    nwg::unbind_raw_event_handler(&root_handler)?;
    nwg::unbind_raw_event_handler(&recorder)?;
    Ok(())
}
