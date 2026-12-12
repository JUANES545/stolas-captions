use crate::{
    audio::{self, Update},
    hold_to_type::Source,
    preferences::Spoken,
    targets::{self, AudioSource},
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        input::{RopeExt as _, Textarea, TextareaState},
    },
    *,
};
use std::{
    ops::Range,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
#[cfg(feature = "fixtures")]
use {crate::engine::Language, std::time::Duration};

type Message = (Option<u64>, Update);
const MAILBOX_FULL: &str = "Transcript updates backed up. Capture stopped after draining buffered audio.";
mod dictation;
mod mailbox;
mod record_key;
mod recovery;
mod transport;
use transport::Transport;
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Read,
    Sources,
    Settings,
    Style,
    Color(bool),
    Dictation,
    Recovery,
}

#[derive(Clone, Copy, PartialEq)]
enum ParagraphAction {
    Row,
    Latest,
    Caret,
}

pub struct Transcript {
    logo: Arc<Image>,
    backend: String,
    reading: bool,
    auto_reading: bool,
    narrow: bool,
    reading_group: FocusHandle,
    reader_focus: FocusHandle,
    zoom: i8,
    settings_from: Page,
    nav_focus: FocusHandle,
    back_focus: FocusHandle,
    source_focus: FocusHandle,
    read_focus: FocusHandle,
    dict_focus: FocusHandle,
    review_focus: FocusHandle,
    review_from: Page,
    style_focus: FocusHandle,
    colors_focus: [FocusHandle; 2],
    overlay: Option<WindowHandle<crate::overlay::Overlay>>,
    opening: bool,
    native_strip: bool,
    dictation: Option<dictation::Dictation>,
    dedicated: bool,
    appearance: crate::appearance_settings::Appearance,
    _slider: Subscription,
    _translation: Task<()>,
    edit: Entity<TextareaState>,
    reader: crate::native_reader::Reader,
    paragraphs: Vec<Range<usize>>,
    hovered: Option<usize>,
    paragraph_focus: std::cell::RefCell<std::collections::BTreeMap<usize, FocusHandle>>,
    copy_epoch: u64,
    press: Option<(u64, usize, Range<usize>, ParagraphAction)>,
    press_focus: Option<FocusHandle>,
    press_was_active: bool,
    field_origin: Option<gpui_kit::Point<Pixels>>,
    _watch: Subscription,
    _focused_copy: Subscription,
    page: Page,
    choices: Vec<targets::Target>,
    picker_page: usize,
    thumbnails: Vec<std::rc::Rc<std::cell::RefCell<crate::previews::Slot>>>,
    source: Option<AudioSource>,
    spoken: Arc<Mutex<Spoken>>,
    receiver: Option<Task<()>>,
    closing: bool,
    resume_arm: bool,
    color: Entity<gpui_kit::component::input::InputState>,
    stopping: bool,
    stop: Arc<AtomicBool>,
    boundary: Arc<AtomicU64>,
    first: bool,
    draft: String,
    status: String,
    transport: Transport,
    translation_issue: bool,
    dictation_issue: Option<&'static str>,
    dismissed_fragment: Option<crate::hold_to_type::RecoveryHead>,
    fixture: bool,
    copied: String,
    copy_feedback: Option<(Range<usize>, Task<()>)>,
    font_error: Option<String>,
}

impl Drop for Transcript {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Transcript {
    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let from = self.page;
        self.check_source();
        if from == Page::Recovery && self.closing {
            self.closing = false;
            self.restore_arm(cx);
        }
        if let Some(d) = &mut self.dictation {
            d.cancel_place();
            d.review = None;
            d.cancel_recording(w, cx);
        }
        self.page = match from {
            Page::Color(_) => Page::Style,
            Page::Style | Page::Dictation => Page::Settings,
            Page::Recovery => self.review_from,
            Page::Settings => self.settings_from,
            _ => Page::Read,
        };
        if self.page == Page::Sources {
            self.refresh();
        }
        let focus = match from {
            Page::Sources => &self.source_focus,
            Page::Recovery if matches!(self.page, Page::Read | Page::Settings)
                && self.dictation.as_ref().and_then(|d| d.source.recovery_head()).is_some() => &self.review_focus,
            Page::Recovery if self.page != Page::Read => &self.back_focus,
            Page::Dictation => &self.dict_focus,
            Page::Style => &self.style_focus,
            Page::Color(outline) => &self.colors_focus[usize::from(outline)],
            _ => &self.nav_focus,
        }
        .clone();
        w.on_next_frame(move |w, cx| focus.focus(w, cx));
        cx.notify();
    }
    fn action(
        cx: &mut Context<Self>,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        enabled: bool,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) -> anyhow::Result<()> + 'static,
    ) -> Button {
        Button::new(id)
            .label(label)
            .disabled(!enabled)
            .on_click(cx.listener(move |s, _, w, cx| {
                if let Err(e) = f(s, w, cx) {
                    s.status = format!("{e:#}");
                }
                cx.notify();
            }))
    }

    fn show_strip(&mut self, w: &Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        if let Some(handle) = self.overlay.take() {
            handle.update(cx, |_, window, _| window.remove_window())?;
            return Ok(());
        }
        if !self.native_strip {
            if self.opening {
                return Ok(());
            }
            let anchor = crate::appearance_settings::hwnd(w)?;
            let owner = cx.entity();
            let model = self.appearance.strip.clone();
            let height = model.snapshot_height();
            self.opening = true;
            let bounds = WindowBounds::centered(None, size(px(744.), px(height as f32)), cx);
            let opening = cx.open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    kind: WindowKind::PopUp,
                    titlebar: None,
                    show: false,
                    focus: false,
                    is_resizable: false,
                    is_minimizable: false,
                    window_background: WindowBackgroundAppearance::Transparent,
                    ..Default::default()
                },
                move |win, cx| cx.new(|cx| crate::overlay::Overlay::new(model, &owner, win, cx)),
            );
            cx.spawn(async move |weak, cx| {
                let result = opening.await;
                let _ = weak.update(cx, |s, cx| {
                    s.opening = false;
                    let result = result.and_then(|h| {
                        let r = h.update(cx, |_, w, cx| {
                            crate::overlay::reveal(
                                w,
                                anchor,
                                height,
                                s.appearance.strip.is_click_through(),
                            )?;
                            w.bounds_changed(cx);
                            Ok::<_, anyhow::Error>(())
                        })?;
                        if let Err(e) = r {
                            let _ = h.update(cx, |_, w, _| w.remove_window());
                            return Err(e);
                        }
                        s.overlay = Some(h);
                        Ok(())
                    });
                    if let Err(e) = result {
                        s.native_strip = true;
                        s.status = format!(
                            "GPUI captions unavailable: {e}. Show captions uses the native strip."
                        );
                    }
                    cx.notify();
                });
            })
            .detach();
            return Ok(());
        }
        if self.appearance.strip.is_visible() {
            self.appearance.strip.hide();
            Ok(())
        } else {
            self.appearance
                .strip
                .show(crate::appearance_settings::hwnd(w)?)
        }
    }
    fn strip_controls(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let a = &self.appearance;
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .items_center()
            .child(Self::action(
                cx,
                "through",
                if a.strip.is_click_through() {
                    "Unlock strip"
                } else {
                    "Click-through"
                },
                a.strip.is_visible() || self.overlay.is_some(),
                |s, _, cx| {
                    if let Some(h) = s.overlay {
                        h.update(cx, |_, w, _| {
                            crate::overlay::through(w, !s.appearance.strip.is_click_through())
                        })??;
                    }
                    s.appearance
                        .strip
                        .set_click_through(!s.appearance.strip.is_click_through())
                },
            ))
            .child(Self::action(
                cx,
                "lines",
                format!("Lines: {}", a.lines),
                true,
                |s, _, _| {
                    s.appearance.lines = 3 - s.appearance.lines;
                    s.appearance.strip.set_lines(s.appearance.lines);
                    Ok(())
                },
            ))
            .child(
                Self::action(cx, "style", "Subtitle style", true, |s, _, _| {
                    s.page = Page::Style;
                    Ok(())
                })
                .track_focus(&self.style_focus),
            )
    }
    fn translation_controls(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let a = &self.appearance;
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(Self::action(
                cx,
                "translate",
                if self.translation_issue && !a.translating {
                    "Retry translation"
                } else {
                    a.translation_label()
                },
                true,
                |s, _, _| {
                    s.appearance.translating = !s.appearance.translating;
                    s.change_translation();
                    Ok(())
                },
            ))
            .child(Self::action(
                cx,
                "destination",
                if a.english {
                    "Target: EN"
                } else {
                    "Target: ES"
                },
                a.translating,
                |s, _, _| {
                    s.appearance.english = !s.appearance.english;
                    s.change_translation();
                    Ok(())
                },
            ))
            .child(Self::action(
                cx,
                "position",
                if a.above { "Above" } else { "Below" },
                a.translating,
                |s, _, _| {
                    s.appearance.above = !s.appearance.above;
                    s.appearance.position();
                    Ok(())
                },
            ))
    }
    fn change_translation(&mut self) {
        if self.appearance.settings_changed().is_err() {
            self.appearance.disable_after_error();
            self.translation_issue = true;
        }
    }
    fn poll_translation(&mut self) {
        if self.appearance.receive().is_err() {
            self.appearance.disable_after_error();
            self.translation_issue = true;
        } else if self.appearance.translated {
            self.translation_issue = false;
        }
    }
    fn record_dictation_issue(&mut self, note: &str) {
        if note == crate::hold_to_type::DELIVERY_CONFIRMED {
            self.dictation_issue = None;
            return;
        }
        use crate::hold_to_type::{
            DRAFT_STOPPED, DRAFT_WRITTEN, PARTIAL, RECOVERY_FULL, UNCERTAIN, UNSENT,
        };
        self.dictation_issue = Some(match note {
            DRAFT_STOPPED => DRAFT_STOPPED,
            DRAFT_WRITTEN => DRAFT_WRITTEN,
            PARTIAL | RECOVERY_FULL | UNCERTAIN | UNSENT => return,
            message if message.ends_with("Protected editor; nothing captured.") => {
                "Protected editor. Choose an editable, non-password field."
            }
            "Incomplete speech text; nothing typed." => "Speech was incomplete. Nothing was typed.",
            "Focus changed; pending delivery cancelled." => {
                "Focus changed. Check the original editor before retrying."
            }
            "Choose an audio source" => "Choose an audio source before using the shortcut.",
            _ => {
                "Dictation needs attention. Check the target editor and Dictation settings before retrying."
            }
        });
    }
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        fixture: bool,
        font_error: Option<String>,
    ) -> Self {
        let edit = cx.new(|cx| TextareaState::new(window, cx));
        let owner = cx.weak_entity();
        let id = window.window_handle().window_id();
        let focused_copy = cx.intercept_keystrokes(move |e, w, cx| {
            let k = &e.keystroke;
            #[cfg(feature = "fixtures")]
            if fixture
                && std::env::var_os("STOLAS_FIXTURE_COPY_BUSY").is_some()
                && k.key == "f6"
                && w.window_handle().window_id() == id
            {
                cx.stop_propagation();
                w.defer(cx, |w, cx| {
                    w.dispatch_keystroke(
                        Keystroke::parse(
                            if std::env::var("STOLAS_FIXTURE_VIEW").as_deref() == Ok("copy-cancel")
                            {
                                "shift-enter"
                            } else {
                                "ctrl-c"
                            },
                        )
                        .expect("fixture keystroke"),
                        cx,
                    );
                });
                return;
            }
            if w.window_handle().window_id() != id
                || k.key != "c"
                || !k.modifiers.control
                || k.modifiers.alt
                || k.modifiers.shift
                || k.modifiers.platform
            {
                return;
            }
            let _ = owner.update(cx, |s: &mut Self, cx| {
                if s.page != Page::Read || s.narrow && !s.reading {
                    return;
                }
                let i = s
                    .paragraph_focus
                    .borrow()
                    .iter()
                    .find(|(_, f)| f.is_focused(w))
                    .map(|(i, _)| *i);
                let range = i.and_then(|i| s.paragraphs.get(i).cloned()).or_else(|| {
                    s.edit
                        .focus_handle(cx)
                        .is_focused(w)
                        .then(|| s.edit.read(cx).selected_range())
                });
                if let Some(range) = range {
                    s.copy(range, w, cx);
                    cx.stop_propagation();
                    w.prevent_default();
                }
                #[cfg(feature = "fixtures")]
                if s.fixture {
                    cx.stop_propagation();
                    w.prevent_default();
                }
            });
        });
        let color = cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx));
        use gpui_kit::component::slider::{SliderEvent, SliderState};
        let opacity = cx.new(|_| {
            SliderState::new()
                .min(70.)
                .max(100.)
                .step(1.)
                .default_value(100.)
        });
        let slider = cx.subscribe_in(&opacity, window, |s, _, e: &SliderEvent, w, cx| {
            if crate::appearance_settings::high_contrast() {
                return;
            }
            let (n, release) = match e {
                SliderEvent::Change(v) => (v.start() as u8, false),
                SliderEvent::Release(v) => (v.start() as u8, true),
            };
            let r = s.appearance.set_opacity(n, w).and_then(|_| {
                if release {
                    crate::preferences::save(n)
                } else {
                    Ok(())
                }
            });
            if let Err(e) = r {
                s.status = format!("Cannot change opacity: {e}");
                s.appearance.slider.update(cx, |v, cx| {
                    v.set_value(f32::from(s.appearance.opacity), w, cx)
                });
            }
            cx.notify();
        });
        let (wake, notices) = async_channel::bounded(1);
        let translation = cx.spawn(async move |weak, cx| {
            while notices.recv().await.is_ok() {
                loop {
                    if weak
                        .update(cx, |s, cx| {
                            s.poll_translation();
                            cx.notify();
                        })
                        .is_ok()
                    {
                        break;
                    }
                    if weak.upgrade().is_none() {
                        return;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(1))
                        .await;
                }
            }
        });
        let mut last = None;
        let watch = cx.observe(&edit, move |_, edit, cx| {
            let s = edit.read(cx);
            let metrics = (
                s.scroll_y_f64(),
                s.input_bounds(),
                s.selected_range(),
                s.visible_row_range(),
            );
            if last.as_ref() != Some(&metrics) {
                last = Some(metrics);
                cx.notify();
            }
        });
        let mut this = Self {
            logo: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../assets/stolas/stolas-margin.png").to_vec(),
            )),
            reading: false,
            auto_reading: false,
            narrow: f32::from(window.viewport_size().width) < 700.,
            reading_group: cx.focus_handle(),
            reader_focus: cx.focus_handle(),
            backend: "English / Spanish · Local".into(),
            zoom: 0,
            settings_from: Page::Read,
            nav_focus: cx.focus_handle(),
            back_focus: cx.focus_handle(),
            source_focus: cx.focus_handle(),
            read_focus: cx.focus_handle(),
            dict_focus: cx.focus_handle(),
            review_focus: cx.focus_handle(),
            review_from: Page::Read,
            style_focus: cx.focus_handle(),
            colors_focus: [cx.focus_handle(), cx.focus_handle()],
            closing: false,
            resume_arm: false,
            color,
            overlay: None,
            opening: false,
            native_strip: std::env::args().any(|a| a == "--native-captions"),
            dictation: None,
            dedicated: false,
            appearance: crate::appearance_settings::Appearance::new(opacity, wake),
            _slider: slider,
            _translation: translation,
            edit,
            reader: Default::default(),
            paragraphs: vec![],
            hovered: None,
            paragraph_focus: Default::default(),
            copy_epoch: 0,
            press: None,
            press_focus: None,
            press_was_active: false,
            field_origin: None,
            _watch: watch,
            _focused_copy: focused_copy,
            page: Page::Read,
            choices: vec![],
            picker_page: 0,
            thumbnails: vec![],
            source: None,
            spoken: Default::default(),
            receiver: None,
            stop: Default::default(),
            stopping: false,
            boundary: Default::default(),
            first: true,
            draft: String::new(),
            status: String::new(),
            transport: Transport::Idle,
            translation_issue: false,
            dictation_issue: None,
            dismissed_fragment: None,
            fixture,
            copied: String::new(),
            copy_feedback: None,
            font_error,
        };
        if !fixture {
            match (Spoken::load(), crate::preferences::load_source()) {
                (Ok(spoken), Ok(source)) => {
                    this.spoken = Arc::new(Mutex::new(spoken));
                    this.source = source;
                }
                (Err(e), _) | (_, Err(e)) => {
                    this.status = format!("Could not restore settings: {e}")
                }
            }
        }
        match dictation::Dictation::new(window, cx) {
            Ok(d) => {
                #[cfg(feature = "fixtures")]
                let mut d = d;
                #[cfg(feature = "fixtures")]
                if fixture && std::env::var_os("STOLAS_FIXTURE_ARM").is_some() {
                    this.source = Some(AudioSource::EntirePc);
                    d.armed = true;
                }
                d.source.select(this.source.clone());
                #[cfg(feature = "fixtures")]
                if fixture && std::env::var_os("STOLAS_FIXTURE_RECOVERY").is_some() {
                    if std::env::var_os("STOLAS_FIXTURE_PARTIAL").is_some() {
                        d.source.fixture_review_draft("Review marker C");
                    } else {
                        let source = d.source.clone();
                        std::thread::spawn(move || {
                            if let Some(gate) = std::env::var_os("STOLAS_FIXTURE_ENQUEUE") {
                                let start = std::time::Instant::now();
                                while !std::path::Path::new(&gate).is_file() {
                                    if start.elapsed() > Duration::from_secs(30) { return; }
                                    std::thread::sleep(Duration::from_millis(20));
                                }
                            }
                            source.fixture_uncertain("Review marker A");
                            if let Some(step) = std::env::var_os("STOLAS_FIXTURE_RECOVERY_COUNT") {
                                let step = std::path::Path::new(&step);
                                for count in 2..=8 {
                                    let deadline = std::time::Instant::now() + Duration::from_secs(30);
                                    while std::fs::read_to_string(step).ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0) < count {
                                        if std::time::Instant::now() >= deadline { return; }
                                        std::thread::sleep(Duration::from_millis(20));
                                    }
                                    source.fixture_unsent(&format!("Private fixture {count}")).expect("fixture recovery slot");
                                }
                                let error = source.fixture_press().expect_err("full queue must refuse dictation");
                                assert_eq!(error.to_string(),crate::hold_to_type::RECOVERY_FULL);
                                std::fs::write(step.with_extension("blocked"),b"full").expect("private capacity receipt");
                                return;
                            }
                            if std::env::var("STOLAS_FIXTURE_VIEW").as_deref()==Ok("notice-order") {
                                source.note(crate::hold_to_type::DELIVERY_CONFIRMED.into());
                                return;
                            }
                            source.fixture_unsent(&format!("{}Review marker B", "Bilingual text 👩‍💻. ".repeat(18))).expect("fixture B");
                        });
                    }
                }
                this.dictation = Some(d);
            }
            Err(e) => this.status = format!("Dictation unavailable: {e:#}"),
        }
        let weak = cx.weak_entity();
        if let Err(e) = this.appearance.load(window, cx) {
            this.status = format!("Cannot restore appearance: {e:#}");
        }
        match crate::appearance_settings::hwnd(window).and_then(crate::contrast::observe) {
            Ok(rx) => {
                let view = cx.weak_entity();
                let mut previous_contrast = crate::appearance_settings::high_contrast();
                window
                    .spawn(cx, async move |acx| {
                        while rx.recv().await.is_ok() {
                            let _ = acx.update(|w, cx| {
                                crate::apply_colors(cx);
                                let _ = view.update(cx, |v, cx| {
                                    let contrast = crate::appearance_settings::high_contrast();
                                    if contrast != previous_contrast {
                                        previous_contrast = contrast;
                                        let effective = if contrast {
                                            100
                                        } else {
                                            match crate::preferences::load() {
                                                Ok(n) => n,
                                                Err(e) => {
                                                    v.status =
                                                        format!("Cannot restore opacity: {e}");
                                                    100
                                                }
                                            }
                                        };
                                        if let Err(e) = v.appearance.set_opacity(effective, w) {
                                            v.status = e.to_string();
                                        } else {
                                            v.appearance.slider.update(cx, |state, cx| {
                                                state.set_value(f32::from(effective), w, cx)
                                            });
                                        }
                                    }
                                    if let Some(d) = &v.dictation {
                                        d.wave.update(cx, |_, cx| cx.notify());
                                    }
                                    cx.notify();
                                });
                                cx.refresh_windows();
                            });
                        }
                    })
                    .detach();
            }
            Err(e) => this.status = e.to_string(),
        }
        window.on_window_should_close(cx, move |w, cx| {
            weak.update(cx, |view, cx| {
                view.closing = true;
                if let Some(d) = &mut view.dictation {
                    view.resume_arm |= d.armed;
                    if let Err(e) = d.disarm() {
                        view.closing = false;
                        view.status = e.to_string();
                        cx.notify();
                        return false;
                    }
                    if d.source.recovery_head().is_some() && view.receiver.is_none()
                    {
                        view.pending_exit(w, cx);
                        cx.notify();
                        return false;
                    }
                }
                if view.receiver.is_some() {
                    view.stop(cx);
                    false
                } else {
                    true
                }
            })
            .unwrap_or(false)
        });
        if fixture {
            #[cfg(feature = "fixtures")]
            if std::env::var("STOLAS_FIXTURE_VIEW").as_deref() == Ok("reading-192")
                && let Ok(h) = crate::appearance_settings::hwnd(window)
            {
                use windows_sys::Win32::{
                    Foundation::{HWND, RECT},
                    UI::WindowsAndMessaging::*,
                };
                unsafe extern "system" fn scale(h: HWND, _: u32, timer: usize, _: u32) {
                    unsafe {
                        KillTimer(h, timer);
                        let mut r = RECT::default();
                        GetWindowRect(h, &mut r);
                        r.right = r.left + 2 * (r.right - r.left);
                        r.bottom = r.top + 2 * (r.bottom - r.top);
                        SendMessageW(h, WM_DPICHANGED, 192 | (192 << 16), (&raw const r) as isize);
                    }
                }
                unsafe {
                    SetTimer(h, 0xC405, 100, Some(scale));
                }
            }
            this.start(window, cx);
        } else {
            this.arm_for_source();
        }
        this
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_mode(false, window, cx);
    }
    fn start_mode(&mut self, dedicated: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.receiver.is_some() || (!self.fixture && self.source.is_none()) {
            return;
        }
        if self.source.as_ref().is_some_and(|s| !s.window_present()) {
            self.check_source();
            cx.notify();
            return;
        }
        self.stop = Default::default();
        self.appearance.clear();
        self.boundary = Default::default();
        self.first = true;
        self.stopping = false;
        self.draft.clear();
        self.status.clear();
        self.transport = Transport::Opening;
        let (tx, rx) = async_channel::bounded::<()>(1);
        let mailbox = Arc::new(mailbox::Mailbox::default());
        let producer = mailbox.clone();
        let (stop, boundary, spoken) = (
            self.stop.clone(),
            self.boundary.clone(),
            self.spoken.clone(),
        );
        let source = self.source.clone();
        self.dedicated = dedicated;
        let input = self
            .dictation
            .as_ref()
            .map(|d| d.source.clone())
            .unwrap_or_default();
        #[cfg(feature = "fixtures")]
        let fixture = self.fixture;
        std::thread::spawn(move || {
            let saturated = AtomicBool::new(false);
            let emit = |epoch, event| {
                if producer.publish(epoch, event) {
                    saturated.store(true, Ordering::Release);
                    stop.store(true, Ordering::Release);
                }
                if matches!(tx.try_send(()), Err(async_channel::TrySendError::Closed(_))) {
                    stop.store(true, Ordering::Release);
                }
            };
            #[cfg(feature = "fixtures")]
            if fixture {
                let epoch = boundary.load(Ordering::Acquire);
                emit(None, Update::Ready);
                if let Some(gate) = std::env::var_os("STOLAS_FIXTURE_TRANSPORT") {
                    for (step, event) in [
                        Update::Activity("Playback packets are silent or too quiet."),
                        Update::Backlog(
                            "Catching up. Confirmed audio is buffered; drafts may pause.",
                        ),
                        Update::Activity("Receiving playback audio..."),
                        Update::Backlog(""),
                        Update::Delivery("Focus changed; pending delivery cancelled.".into()),
                        Update::Text("Original confirmed.".into(), true, Language::English),
                        Update::Finishing,
                        Update::Done(Ok(())),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let deadline = std::time::Instant::now() + Duration::from_secs(30);
                        while std::fs::read_to_string(&gate)
                            .ok()
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or(0)
                            <= step
                        {
                            if std::time::Instant::now() >= deadline {
                                return;
                            }
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        emit(None, event);
                    }
                    return;
                }
                if std::env::var_os("STOLAS_FIXTURE_BURST").is_some() {
                    let count = if std::env::var_os("STOLAS_FIXTURE_HIGH_WATER").is_some() {
                        1200
                    } else {
                        400
                    };
                    for i in 0..count {
                        emit(None, Update::Backlog("Catching up"));
                        emit(None, Update::Activity("Listening"));
                        emit(
                            Some(epoch),
                            Update::Draft(format!("draft {i}"), Language::English),
                        );
                        emit(
                            Some(epoch),
                            Update::Text(format!("final {i:03}"), true, Language::English),
                        );
                        if i == 200 {
                            emit(None, Update::Delivery("Receipt retained".into()));
                        }
                    }
                    let result = if saturated.load(Ordering::Acquire) {
                        Err(anyhow::anyhow!(MAILBOX_FULL))
                    } else {
                        Ok(())
                    };
                    emit(None, Update::Done(result));
                    return;
                }
                if let Some(root) = std::env::var_os("STOLAS_FIXTURE_ENGINE") {
                    let result = std::env::var_os("STOLAS_FIXTURE_SAMPLES")
                        .ok_or_else(|| anyhow::anyhow!("Synthetic PCM directory missing"))
                        .and_then(|samples| {
                            crate::pcm_fixture::run(
                                std::path::Path::new(&root),
                                std::path::Path::new(&samples),
                                epoch,
                                &emit,
                            )
                        });
                    emit(None, Update::Done(result));
                    return;
                }
                emit(
                    Some(epoch),
                    Update::Draft("El tren".into(), Language::Spanish),
                );
                std::thread::sleep(Duration::from_millis(450));
                emit(
                    Some(epoch),
                    Update::Text("El tren llegó.".into(), true, Language::Spanish),
                );
                emit(
                    Some(epoch),
                    Update::Text("Next stop: Central.".into(), true, Language::English),
                );
                #[cfg(feature = "fixtures")]
                if let Some(gate) = std::env::var_os("STOLAS_FIXTURE_APPEND")
                    && (dedicated || std::env::var("STOLAS_FIXTURE_VIEW").as_deref()!=Ok("source-race")) {
                    let start = std::time::Instant::now();
                    while !std::path::Path::new(&gate).exists()
                        && start.elapsed() < Duration::from_secs(30)
                    {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    emit(
                        Some(epoch),
                        Update::Text("Doors opening.".into(), false, Language::English),
                    );
                    if std::env::var("STOLAS_FIXTURE_VIEW").as_deref() == Ok("copy-clear") {
                        let new_epoch = boundary.load(Ordering::Acquire);
                        for text in ["Replacement A.", "Replacement B."] {
                            emit(
                                Some(new_epoch),
                                Update::Text(text.into(), true, Language::English),
                            );
                        }
                    }
                }
                if let Some(gate) = std::env::var_os("STOLAS_FIXTURE_TAIL") {
                    for i in 0..300 {
                        let ending = if i == 254
                            && std::env::var("STOLAS_FIXTURE_VIEW").as_deref()
                                == Ok("reading-unicode")
                        {
                            "Cafe\u{301} 🚆"
                        } else {
                            ""
                        };
                        emit(
                            Some(epoch),
                            Update::Text(
                                format!("{i:03}. {}{ending}", "Palabras de prueba. ".repeat(13)),
                                true,
                                Language::Spanish,
                            ),
                        );
                    }
                    emit(
                        Some(epoch),
                        Update::Draft("Waiting for tail".into(), Language::English),
                    );
                    let start = std::time::Instant::now();
                    while !std::path::Path::new(&gate).is_file()
                        && start.elapsed() < Duration::from_secs(30)
                    {
                        std::thread::sleep(Duration::from_millis(30));
                    }
                    emit(
                        Some(epoch),
                        Update::Text("Buffered final.".into(), true, Language::English),
                    );
                }
                emit(None, Update::Done(Ok(())));
                return;
            }
            let result = {
                input.continuous(!dedicated);
                let result = audio::run(
                    source.expect("source required at start"),
                    boundary,
                    dedicated,
                    stop.clone(),
                    input.clone(),
                    spoken,
                    &|epoch, event| match event {
                        Update::Delivery(note) => input.note(note),
                        event => emit(epoch, event),
                    },
                );
                input.seal(result.is_err());
                result
            };
            let result = result.and_then(|_| {
                anyhow::ensure!(
                    !saturated.load(Ordering::Acquire),
                    MAILBOX_FULL
                );
                Ok(())
            });
            emit(None, Update::Done(result));
        });
        let weak = cx.weak_entity();
        let retry_clock = cx.background_executor().clone();
        self.receiver = Some(window.spawn(cx, async move |cx| {
            #[cfg(feature = "fixtures")]
            if fixture && std::env::var_os("STOLAS_FIXTURE_HIGH_WATER").is_some() {
                retry_clock.timer(std::time::Duration::from_secs(1)).await;
            }
            while rx.recv().await.is_ok() {
                loop {
                    let result = cx.update(|window, cx| {
                        weak.update(cx, |this, cx| {
                            let (events, more) = mailbox.batch();
                            let laid_out = events.iter().any(|(_, u)| {
                                matches!(
                                    u,
                                    Update::Text(..)
                                        | Update::Incomplete(_, audio::CaptionStage::Final(_))
                                )
                            });
                            for (epoch, event) in events {
                                if epoch.is_none_or(|e| e == this.boundary.load(Ordering::Acquire))
                                {
                                    this.receive(event, window, cx);
                                }
                            }
                            cx.notify();
                            if laid_out {
                                let owner = cx.weak_entity();
                                window.on_next_frame(move |_, cx| {
                                    let _ = owner.update(cx, |_, cx| cx.notify());
                                });
                            }
                            more
                        })
                    });
                    match result {
                        Ok(Ok(false)) => break,
                        Err(_) | Ok(Err(_)) if weak.upgrade().is_none() => return,
                        _ => retry_clock.timer(std::time::Duration::from_millis(1)).await,
                    }
                }
            }
        }));
        cx.notify();
    }

    fn receive(&mut self, event: Update, window: &mut Window, cx: &mut Context<Self>) {
        self.poll_translation();
        if !self.stopping {
            let result = match &event {
                Update::Draft(t, l) => self.appearance.caption(t, *l, true),
                Update::Text(t, _, l) => self.appearance.caption(t, *l, false),
                Update::Incomplete(t, audio::CaptionStage::Draft) => {
                    self.appearance.clear();
                    self.appearance.strip.draft(t);
                    Ok(())
                }
                Update::Incomplete(t, audio::CaptionStage::Final(_)) => {
                    self.appearance.clear();
                    self.appearance.strip.confirm(t);
                    Ok(())
                }
                _ => Ok(()),
            };
            if result.is_err() {
                self.appearance.disable_after_error();
                self.translation_issue = true;
            }
        }
        match event {
            Update::Backend(name) => self.backend = format!("Local · {name}"),
            Update::Ready if !self.stopping => self.transport.ready(self.dedicated),
            Update::Text(text, paragraph, _)
            | Update::Incomplete(text, audio::CaptionStage::Final(paragraph)) => {
                self.draft.clear();
                if !self.append_confirmed(&text, paragraph, window, cx) {
                    self.status = "Transcript could not append the final text.".into();
                }
            }
            Update::Draft(text, _) | Update::Incomplete(text, audio::CaptionStage::Draft)
                if !self.stopping =>
            {
                self.draft = text
            }
            Update::Activity(text) => self.transport.activity(text),
            Update::Backlog(text) => self.transport.backlog(text),
            Update::Finishing => {
                self.appearance.clear();
                self.stopping = true;
                self.draft.clear();
                self.transport = Transport::Finishing;
            }
            Update::Done(result) => {
                if result.is_err() || !self.fixture {
                    self.appearance.clear();
                }
                if let Some(d) = &self.dictation {
                    d.source.finished();
                }
                self.dedicated = false;
                self.receiver.take();
                self.stopping = false;
                self.draft.clear();
                self.transport = Transport::Stopped;
                if let Err(error) = result {
                    self.status = if error
                        .to_string()
                        .starts_with("Capture stopped at the buffer limit")
                        || error.to_string() == MAILBOX_FULL
                    {
                        "Capture stopped at the buffer limit. Buffered audio was processed."
                    } else {
                        "Capture ended early. Check the source and local speech engine."
                    }
                    .into();
                }
                if self.closing {
                    if self.dictation.as_ref().and_then(|d| d.source.recovery_head()).is_some()
                    {
                        if self.page != Page::Recovery || self.dictation.as_ref().is_none_or(|d| d.review.is_none()) {
                            self.pending_exit(window, cx);
                        }
                    } else {
                        window.remove_window();
                    }
                } else {
                    self.restore_arm(cx);
                }
            }
            Update::Delivery(text) => self.record_dictation_issue(&text),
            _ => {}
        }
    }

    fn append_confirmed(
        &mut self,
        text: &str,
        paragraph: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if text.is_empty() {
            return false;
        }
        let appended = self.edit.update(cx, |state, cx| {
            let before = state.text().clone();
            let end = before.len();
            let sep = if end == 0 {
                ""
            } else if self.first || paragraph {
                "\n\n"
            } else {
                " "
            };
            let selections = state.selections();
            let offset = state.scroll_offset();
            let height = f64::from(f32::from(state.input_bounds().size.height));
            let live = selections.iter().all(|(r, _)| r.is_empty())
                && state.content_height_f64() + state.scroll_y_f64() <= height + 1.;
            let suffix = format!("{sep}{text}");
            state.set_selected_range(end..end, cx);
            // Fixture sink can decline an append without modifying the textarea.
            #[cfg(feature = "fixtures")]
            let refused = self.fixture && std::env::var_os("STOLAS_FIXTURE_REFUSE_APPEND")
                .is_some_and(|p| std::path::Path::new(&p).is_file());
            #[cfg(not(feature = "fixtures"))]
            let refused = false;
            if !refused && state.selected_range() == (end..end) {
                state.insert(suffix.clone(), window, cx);
            }
            let wrote = state.text().len() == end + suffix.len()
                && state.text().try_slice(end..).is_ok_and(|tail| tail == suffix.as_str())
                && (self.page != Page::Recovery || state.text().try_slice(..end).is_ok_and(|prefix| prefix == before.slice(..)));
            if !wrote && state.text() != &before {
                state.set_value(before.to_string(), window, cx);
                if state.text() != &before && self.page == Page::Recovery
                    && let Some(d) = &mut self.dictation {
                    d.unverified_append = d.review.map(|h| h.id);
                }
            }
            state.set_selections(selections, cx);
            if live && wrote {
                state.set_scroll_y_f64(-f64::from(i32::MAX), cx);
            } else {
                state.set_scroll_offset(offset, cx);
            }
            if !wrote {
                return false;
            }
            if let Err(e) = self.reader.append(&suffix) {
                self.reader.close();
                self.status = e.to_string();
            }
            if self.first || paragraph || self.paragraphs.is_empty() {
                self.paragraphs.push(end + sep.len()..end + suffix.len());
            } else if let Some(last) = self.paragraphs.last_mut() {
                last.end = end + suffix.len();
            }
            true
        });
        if appended { self.first = false; }
        appended
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.poll_translation();
        self.appearance.clear();
        self.stop.store(true, Ordering::Release);
        self.stopping = true;
        self.draft.clear();
        self.transport = Transport::Finishing;
        if let Some(d) = &mut self.dictation {
            self.resume_arm |= d.armed;
            d.source.continuous(false);
            if let Err(e) = d.disarm() {
                self.status = e.to_string();
            }
        }
        cx.notify();
    }
    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.appearance.clear();
        self.reader.close();
        if !self.dedicated {
            let cut = crate::hold_to_type::clock();
            if let Some(d) = &self.dictation {
                d.source.clear_history(cut);
            }
            self.boundary.store(cut, Ordering::Release);
        }
        self.edit.update(cx, |s, cx| s.set_value("", window, cx));
        if self.edit.read(cx).text().len() == 0 && let Some(d) = &mut self.dictation {
            d.unverified_append = None;
        }
        self.paragraphs.clear();
        self.copy_feedback = None;
        self.copy_epoch = self.copy_epoch.wrapping_add(1);
        self.paragraph_focus.borrow_mut().clear();
        self.hovered = None;
        self.draft.clear();
        self.copied.clear();
        self.first = true;
        cx.notify();
    }
    fn copy(&mut self, range: Range<usize>, window: &Window, cx: &mut Context<Self>) {
        if range.is_empty() {
            return;
        }
        self.copy_feedback = None;
        let text = self.edit.read(cx).text().slice(range.clone()).to_string();
        if self.fixture {
            #[cfg(feature = "fixtures")]
            if std::env::var_os("STOLAS_FIXTURE_COPY_BUSY")
                .is_some_and(|p| std::path::Path::new(&p).is_file())
            {
                self.status = "Could not copy: clipboard busy".into();
                cx.notify();
                return;
            }
            self.copied = text;
        } else {
            let result = (|| -> anyhow::Result<()> {
                let handle = raw_window_handle::HasWindowHandle::window_handle(window)
                    .map_err(|e| anyhow::anyhow!("Window handle unavailable: {e}"))?;
                let raw_window_handle::RawWindowHandle::Win32(win) = handle.as_raw() else {
                    anyhow::bail!("Clipboard needs a Windows window");
                };
                let data: Vec<_> = text.encode_utf16().chain([0]).collect();
                crate::clipboard::write_clipboard(win.hwnd.get() as _, &data)
            })();
            if let Err(e) = result {
                self.status = format!("Could not copy: {e}");
                cx.notify();
                return;
            }
        }
        let timer = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(850));
        self.copy_feedback = Some((
            range,
            cx.spawn(async move |weak, cx| {
                timer.await;
                let _ = weak.update(cx, |s, cx| {
                    s.copy_feedback = None;
                    cx.notify();
                });
            }),
        ));
        cx.notify();
    }
    fn check_source(&mut self) {
        if self.source.as_ref().is_some_and(|s| !s.window_present()) {
            self.source = None;
            if self.receiver.is_none() {
                self.transport = Transport::Idle;
            }
            self.status = "Window closed. Choose a source.".into();
            if let Some(d) = &mut self.dictation {
                d.source.select(None);
                if let Err(e) = d.disarm() {
                    self.status = format!("Source closed; shortcut cleanup failed: {e}");
                }
            }
        }
    }
    fn refresh(&mut self) {
        self.thumbnails.clear();
        self.check_source();
        match targets::list() {
            Ok(items) => self.choices = items,
            Err(error) => {
                self.choices.clear();
                self.status = format!("{error:#}");
            }
        }
        self.picker_page = self
            .picker_page
            .min(self.choices.len().saturating_sub(1) / 3);
    }
    fn choose(&mut self, source: AudioSource, cx: &mut Context<Self>) {
        if self.receiver.is_some() || self.page != Page::Sources {
            return;
        }
        if !source.window_present() {
            self.refresh();
            self.status = "Window closed. Choose a source.".into();
        } else if let Err(e) = crate::preferences::save_source(&source) {
            self.status = format!("Could not save source: {e}");
        } else {
            self.source = Some(source);
            if let Some(d) = &self.dictation {
                d.source.select(self.source.clone());
            }
            self.page = Page::Read;
            self.status.clear();
            self.transport = Transport::Idle;
            self.arm_for_source();
        }
        cx.notify();
    }
    fn arm_for_source(&mut self) {
        let inhibit = std::env::args().any(|a| a == "--no-shortcut");
        #[cfg(feature = "fixtures")]
        let inhibit = inhibit && !std::env::args().any(|a| a == "--fixture-monitor");
        if !self.fixture
            && self.source.as_ref().is_some_and(|s| s.window_present())
            && !inhibit
            && let Some(d) = &mut self.dictation
            && let Err(e) = d.try_saved()
        {
            self.status = format!("Shortcut unavailable: {e:#}. Capture controls still work.");
        }
    }
    fn caret_paragraph(&self, cx: &App) -> Option<usize> {
        let at = self.edit.read(cx).cursor();
        // A caret in the separator still belongs to the preceding paragraph.
        self.paragraphs
            .partition_point(|r| r.start <= at)
            .checked_sub(1)
    }
    fn paragraph_action(
        &self,
        i: usize,
        kind: ParagraphAction,
        button: Button,
        cx: &mut Context<Self>,
    ) -> Div {
        let epoch = self.copy_epoch;
        let cut = self.boundary.clone();
        let stamp = cut.load(Ordering::Acquire);
        let range = self.paragraphs[i].clone();
        let snap = range.clone();
        div()
            .capture_any_mouse_down(cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                if e.button == MouseButton::Left {
                    s.press = Some((epoch, i, snap.clone(), kind));
                    s.press_focus = w.focused(cx);
                    s.press_was_active = w.is_window_active();
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |s, _, _, cx| {
                    if s.press
                        .as_ref()
                        .is_some_and(|(g, n, _, k)| (*g, *n, *k) == (epoch, i, kind))
                    {
                        s.press = None;
                        cx.notify();
                    }
                }),
            )
            .capture_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.modifiers.modified()
                    || !matches!(e.keystroke.key.as_str(), "enter" | "space")
                {
                    if s.press.take().is_some() {
                        cx.notify();
                    }
                } else if !e.is_held
                    && let Some(r) = s.paragraphs.get(i)
                {
                    s.press = Some((epoch, i, r.clone(), kind));
                    s.press_focus = w.focused(cx);
                    s.press_was_active = w.is_window_active();
                }
            }))
            .capture_key_up(cx.listener(move |s, e: &KeyUpEvent, _, cx| {
                if (e.keystroke.modifiers.modified()
                    || !matches!(e.keystroke.key.as_str(), "enter" | "space"))
                    && s.press.take().is_some()
                {
                    cx.notify();
                }
            }))
            .child(button.on_click(cx.listener(move |s, _, w, cx| {
                let selected = match s.press.take() {
                    Some((g, index, r, k))
                        if (g, index, k) == (epoch, i, kind) && s.press_focus == w.focused(cx) =>
                    {
                        r
                    }
                    _ => return,
                };
                if s.copy_epoch == epoch
                    && Arc::ptr_eq(&cut, &s.boundary)
                    && cut.load(Ordering::Acquire) == stamp
                    && s.paragraphs
                        .get(i)
                        .is_some_and(|p| p.start == selected.start && p.end >= selected.end)
                {
                    s.copy(selected, w, cx);
                }
            })))
    }

    fn editor(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (impl IntoElement + use<>, Option<Div>) {
        let mut field = div()
            .id("reading-field")
            .relative()
            .flex_1()
            .min_h_0()
            .bg(cx.theme().muted)
            .rounded_md()
            .pr(px(38.))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let state = this.edit.read(cx);
                let pos = point(
                    event.position.x.min(state.input_bounds().right() - px(1.)),
                    event.position.y,
                );
                let index = state.hit_test(pos).and_then(|hit| hit.row).and_then(|row| {
                    let offset = state.text().line_start_offset(row);
                    let i = this.paragraphs.partition_point(|r| r.end <= offset);
                    this.paragraphs
                        .get(i)
                        .filter(|r| r.contains(&offset))
                        .map(|_| i)
                });
                if index != this.hovered {
                    this.hovered = index;
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|this, over, _, cx| {
                if !over && this.hovered.take().is_some() {
                    cx.notify();
                }
            }))
            .child(
                Textarea::new(&self.edit)
                    .readonly(true)
                    .aria_label("Confirmed transcript")
                    .appearance(false)
                    .h_full()
                    .text_size(px(18. + f32::from(self.zoom) * 2.))
                    .p_3(),
            );
        let latest = self.paragraphs.len().checked_sub(1);
        let mut measured = Vec::with_capacity(2);
        let mut latest_tool = None;
        let focused = self
            .paragraph_focus
            .borrow()
            .iter()
            .find(|(_, f)| f.is_focused(window))
            .map(|(i, _)| *i);
        let caret = self
            .edit
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
            .then(|| self.caret_paragraph(cx))
            .flatten();
        let mut rows = Vec::new();
        let press = self
            .press
            .as_ref()
            .filter(|(epoch, _, _, _)| *epoch == self.copy_epoch);
        let held = press.map(|(_, i, _, _)| *i);
        let held_tool = press
            .filter(|(_, _, _, k)| *k == ParagraphAction::Latest)
            .map(|(_, i, _, _)| *i);
        for i in [held, focused, self.hovered, caret, latest]
            .into_iter()
            .flatten()
        {
            if i < self.paragraphs.len() && !rows.contains(&i) {
                rows.push(i);
            }
        }
        let mut rendered = Vec::new();
        let mut occupied = Vec::<Pixels>::new();
        for i in rows {
            let state = self.edit.read(cx);
            let range = &self.paragraphs[i];
            let row_index = state.text().offset_to_point(range.start).row;
            let rect = state.row_bounds(row_index);
            measured.push((row_index, rect));
            let bounds = state.input_bounds();
            let origin = self.field_origin.map_or(bounds.top(), |p| p.y);
            let top_inside = state
                .hit_test(point(bounds.left() + px(2.), bounds.top() + px(2.)))
                .and_then(|hit| hit.row)
                .is_some_and(|row| {
                    row_index <= row
                        && row
                            <= state
                                .text()
                                .offset_to_point(range.end.saturating_sub(1))
                                .row
                });
            let y = rect
                .filter(|r| r.bottom() > bounds.top() && r.top() < bounds.bottom())
                .map(|r| (r.top().max(bounds.top()) - origin - px(4.)).max(px(2.)))
                .or_else(|| top_inside.then_some(px(2.)));
            let max_y = (bounds.bottom() - origin - px(34.)).max(px(2.));
            let y = y.map(|v| v.min(max_y));
            let tool = held_tool == Some(i)
                || (held_tool.is_none()
                    && latest == Some(i)
                    && y.is_none_or(|v| occupied.iter().any(|a| (*a - v).abs() < px(32.))));
            if !tool && y.is_none_or(|v| occupied.iter().any(|a| (*a - v).abs() < px(32.))) {
                continue;
            }
            rendered.push((
                i,
                if tool {
                    ParagraphAction::Latest
                } else {
                    ParagraphAction::Row
                },
            ));
            let label = if tool {
                "Copy latest".into()
            } else if latest == Some(i) {
                format!("Copy latest paragraph {}", i + 1)
            } else {
                format!("Copy paragraph {}", i + 1)
            };
            let focus = self
                .paragraph_focus
                .borrow_mut()
                .entry(i)
                .or_insert_with(|| cx.focus_handle())
                .clone();
            let button = Button::new(format!("copy-{}-{i}", self.copy_epoch))
                .track_focus(&focus)
                .h(px(32.))
                .icon(
                    if self
                        .copy_feedback
                        .as_ref()
                        .is_some_and(|(r, _)| r.start == range.start && r.end <= range.end)
                    {
                        gpui_kit::assets::IconName::Check
                    } else {
                        gpui_kit::assets::IconName::Copy
                    },
                )
                .accessibility_label(label.clone())
                .tooltip(label);
            if tool {
                latest_tool = Some(self.paragraph_action(
                    i,
                    ParagraphAction::Latest,
                    button.label("Copy latest"),
                    cx,
                ));
            } else if let Some(y) = y {
                occupied.push(y);
                field = field.child(
                    self.paragraph_action(i, ParagraphAction::Row, button.w(px(32.)), cx)
                        .absolute()
                        .right(px(3.))
                        .top(y),
                );
            }
        }
        self.paragraph_focus
            .borrow_mut()
            .retain(|i, _| rendered.iter().any(|(n, _)| i == n));
        if self.press.as_ref().is_some_and(|(_, i, _, kind)| {
            *kind != ParagraphAction::Caret && !rendered.contains(&(*i, *kind))
        }) {
            self.press = None;
        }
        let owner = cx.weak_entity();
        let geometry = canvas(
            |_, _, _| (),
            move |field_bounds, (), _, cx| {
                // Textarea finalizes soft-wrap geometry during prepaint, after the parent rendered.
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |s, cx| {
                        let moved = s.field_origin.replace(field_bounds.origin)
                            != Some(field_bounds.origin);
                        if moved
                            || measured
                                .iter()
                                .any(|(row, old)| s.edit.read(cx).row_bounds(*row) != *old)
                        {
                            cx.notify();
                        }
                    });
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_0();
        (field.child(geometry), latest_tool)
    }
}

impl Transcript {
    fn home_view(
        &mut self,
        mut root: Div,
        heading: Div,
        rail: Hsla,
        narrow: bool,
        active: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let operational = self.transport.label(self.source.is_some() || self.fixture);
        let operational_label = || {
            div()
                .id("transport-status")
                .role(accesskit::Role::Status)
                .aria_label(operational)
                .child(operational)
        };
        let needs_source = !self.fixture && self.source.is_none();
        let rail_controls = div()
            .flex()
            .flex_col()
            .gap_3()
            .min_w_0()
            .p_3()
            .bg(rail)
            .child(
                div()
                    .font_family("Manrope")
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Audio source"),
            )
            .child(
                Button::new("source")
                    .icon(gpui_kit::component::Icon::default().data(include_bytes!(
                        "../../.ai-refs/gpui-kit/crates/assets/assets/icons/monitor.svg"
                    )))
                    .primary()
                    .bg(if !needs_source {
                        cx.theme().muted
                    } else {
                        cx.theme().primary
                    })
                    .text_color(if active {
                        cx.theme().muted_foreground
                    } else if !needs_source {
                        cx.theme().foreground
                    } else {
                        cx.theme().primary_foreground
                    })
                    .h(px(46.))
                    .track_focus(&self.source_focus)
                    .label(match &self.source {
                        Some(AudioSource::Window(t)) => t.to_string(),
                        Some(AudioSource::EntirePc) => "Entire PC".into(),
                        #[cfg(feature = "fixtures")]
                        None if self.fixture => "Sample playback".into(),
                        None => "Choose source".into(),
                    })
                    .disabled(active)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.picker_page = 0;
                        s.refresh();
                        s.page = Page::Sources;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(match self.source {
                        Some(AudioSource::EntirePc) => "All apps, including notifications",
                        Some(AudioSource::Window(_)) => "Window and child processes",
                        None if self.fixture => "Synthetic playback",
                        None => "Choose what to transcribe",
                    }),
            )
            .child("Read in this window")
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("start")
                            .icon(gpui_kit::assets::IconName::Play)
                            .label("Start")
                            .disabled(active || (!self.fixture && self.source.is_none()))
                            .on_click(cx.listener(|s, _, w, cx| s.start(w, cx))),
                    )
                    .child(
                        Button::new("stop")
                            .icon(gpui_kit::assets::IconName::Square)
                            .label("Stop")
                            .disabled(!active || self.stopping)
                            .on_click(cx.listener(|s, _, _, cx| s.stop(cx))),
                    ),
            )
            .child(operational_label())
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.backend.clone()),
            )
            .children(self.dictation.as_ref().map(|d| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child("Dictate to another editor")
                    .child(d.state_label(self.source.is_some() || self.fixture))
            }));
        let footer = div()
                    .flex()
                    .gap_2()
                    .items_end()
                    .child(img(self.logo.clone()).size(px(50.)))
                    .child(format!("Version {}", env!("CARGO_PKG_VERSION")));
        let rail_controls = rail_controls.children((!self.reading).then(|| self.recovery_link(cx)).flatten());
        let toggle = Button::new("reading")
            .track_focus(&self.read_focus)
            .label(if self.reading {
                "Capture controls"
            } else {
                "Reading view"
            })
            .on_click(cx.listener(|s, _, w, cx| {
                s.auto_reading = false;
                s.reading = !s.reading;
                s.read_focus.focus(w, cx);
                cx.notify();
            }));
        let (editor, latest) = self.editor(window, cx);
        let caret = if let Some((g, i, _, ParagraphAction::Caret)) = &self.press
            && *g == self.copy_epoch
        {
            Some(*i)
        } else {
            self.caret_paragraph(cx)
        };
        let caret_button = if let Some(i) = caret {
            self.paragraph_action(
                i,
                ParagraphAction::Caret,
                Button::new(format!("copy-caret-{}-{i}", self.copy_epoch)).label("Copy paragraph"),
                cx,
            )
        } else {
            div().child(
                Button::new("copy-paragraph")
                    .label("Copy paragraph")
                    .disabled(true),
            )
        };
        let read = div()
            .id("transcript-task")
            .track_focus(&self.reading_group)
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_2()
            .child(
                heading.child(
                    div()
                        .flex()
                        .gap_1()
                        .children(self.reading.then(|| self.reader_button(cx)))
                        .child(toggle),
                ),
            )
            .children(self.reading.then(operational_label))
            .child(
                div()
                    .id("draft")
                    .role(accesskit::Role::Paragraph)
                    .aria_label(self.draft.clone())
                    .text_center()
                    .min_h(px(24.))
                    .text_size(px(16. + f32::from(self.zoom) * 2.))
                    .text_color(cx.theme().muted_foreground)
                    .child(self.draft.clone()),
            )
            .child(editor)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .bg(rail)
                    .p_1()
                    .child(
                        Button::new("copy-selection")
                            .label("Copy selection")
                            .disabled(self.edit.read(cx).selected_range().is_empty())
                            .on_click(cx.listener(|s, _, w, cx| {
                                let range = s.edit.read(cx).selected_range();
                                s.copy(range, w, cx);
                            })),
                    )
                    .child(caret_button)
                    .children(latest)
                    .child(
                        Button::new("copy-all")
                            .label("Copy all")
                            .disabled(self.paragraphs.is_empty())
                            .on_click(cx.listener(|s, _, w, cx| {
                                let end = s.edit.read(cx).text().len();
                                s.copy(0..end, w, cx);
                            })),
                    )
                    .child(
                        Button::new("clear")
                            .label("Clear")
                            .disabled(
                                !active && self.paragraphs.is_empty() && self.draft.is_empty()
                                    && self.dictation.as_ref().is_none_or(|d| d.unverified_append.is_none()),
                            )
                            .on_click(cx.listener(|s, _, w, cx| s.clear(w, cx))),
                    )
                    .children(self.reading.then(|| self.recovery_link(cx)).flatten())
                    .child(div().flex_1())
                    .child(Self::action(
                        cx,
                        "zoom-out",
                        "A−",
                        self.zoom > -2,
                        |s, _, _| {
                            s.zoom = (s.zoom - 1).max(-2);
                            Ok(())
                        },
                    ))
                    .child(Self::action(
                        cx,
                        "zoom-in",
                        "A+",
                        self.zoom < 5,
                        |s, _, _| {
                            s.zoom = (s.zoom + 1).min(5);
                            Ok(())
                        },
                    )),
            );
        if self.reading {
            root = root.child(read);
        } else if narrow {
            root = root.child(
                rail_controls
                    .flex_1()
                    .id("compact-source-controls")
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        Button::new("open-reading")
                            .label("Reading view")
                            .track_focus(&self.read_focus)
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.auto_reading = false;
                                s.reading = true;
                                s.read_focus.focus(w, cx);
                                cx.notify();
                            })),
                    )
                    .child(footer),
            );
        } else {
            root = root.child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .child(
                        rail_controls
                            .child(div().flex_1()).child(footer)
                            .w(px(228.))
                            .id("source-controls")
                            .min_h_0()
                            .overflow_y_scroll(),
                    )
                    .child(read),
            );
        }

        root
    }
    fn settings_view(&self, mut root: Div, cx: &mut Context<Self>) -> Div {
        let panel = cx.theme().muted;
        let mut settings = div()
            .id("settings-sections")
            .flex_col()
            .flex()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_3()
            .w_full()
            .max_w(px(760.))
            .mx_auto();
        let lang = self.spoken.lock().expect("spoken language").label();
        settings = settings
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("spoken")
                            .label(format!("Spoken language: {lang}"))
                            .on_click(cx.listener(|s, _, _, cx| {
                                let mut spoken = s.spoken.lock().expect("spoken language");
                                let next = spoken.next();
                                if let Err(e) = next.save() {
                                    s.status = format!("Could not save language: {e}");
                                } else {
                                    *spoken = next;
                                }
                                cx.notify();
                            })),
                    )
                    .child("Used for speech recognition."),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Self::action(
                            cx,
                            "dictation",
                            "Dictation",
                            self.dictation.is_some(),
                            |s, _, _| {
                                s.page = Page::Dictation;
                                Ok(())
                            },
                        )
                        .track_focus(&self.dict_focus),
                    )
                    .children(self.recovery_link(cx)),
            );
        let hc = crate::appearance_settings::high_contrast();
        settings = settings
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .bg(panel)
                    .p_3()
                    .rounded_md()
                    .items_center()
                    .gap_2()
                    .child(format!("Window opacity: {}%", self.appearance.opacity))
                    .child(
                        gpui_kit::component::slider::Slider::new(&self.appearance.slider)
                            .accessibility_label("Window opacity")
                            .disabled(hc)
                            .w(px(160.)),
                    )
                    .child(Self::action(
                        cx,
                        "reset-opacity",
                        "Reset to 100%",
                        !hc && self.appearance.opacity != 100,
                        |s, w, cx| {
                            s.appearance.set_opacity(100, w)?;
                            s.appearance
                                .slider
                                .update(cx, |v, cx| v.set_value(100., w, cx));
                            crate::preferences::save(100)
                        },
                    )),
            )
            .child(
                div()
                    .bg(panel)
                    .p_3()
                    .rounded_md()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Floating captions"),
                    )
                    .child(self.strip_controls(cx))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Translation"))
                    .child(self.translation_controls(cx)),
            );
        settings = settings.child(self.reader_button(cx));

        root = root.child(settings).child(
            div()
                .flex()
                .justify_between()
                .items_end()
                .child(img(self.logo.clone()).size(px(56.)))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("Version {}", env!("CARGO_PKG_VERSION"))),
                ),
        );
        root
    }
    fn reader_button(&self, cx: &mut Context<Self>) -> Button {
        Button::new("reader")
            .track_focus(&self.reader_focus)
            .label("Open accessible transcript")
            .on_click(cx.listener(|s, _, w, cx| {
                let result = (|| -> anyhow::Result<()> {
                    use crate::native_reader::Position;
                    let state = s.edit.read(cx);
                    let text = state.text().to_string();
                    let mut range = state.selected_range();
                    let top = Self::top_byte(state).unwrap_or(range.start);
                    if range.is_empty()
                        && (range.start < top
                            || state
                                .range_to_bounds(&range)
                                .is_none_or(|b| b.top() >= state.input_bounds().bottom()))
                    {
                        range = top..top;
                    }
                    let position = Position {
                        start: range.start,
                        end: range.end,
                        top,
                        reversed: state.is_selection_reversed(),
                    }
                    .convert(&text, true);
                    let Some(exit) =
                        s.reader
                            .open(crate::appearance_settings::hwnd(w)?, &text, position)?
                    else {
                        return Ok(());
                    };
                    let generation = s.copy_epoch;
                    let owner = cx.weak_entity();
                    w.spawn(cx, async move |cx| {
                        let Ok((entered, left)) = exit.recv().await else {
                            return;
                        };
                        let _ = cx.update(|w, cx| {
                            let _ = owner.update(cx, |s, cx| {
                                if s.copy_epoch != generation {
                                    return;
                                }
                                if entered != left {
                                    s.edit.update(cx, |state, cx| {
                                        let target = left.convert(&state.text().to_string(), false);
                                        let offset = state.scroll_offset();
                                        if (entered.start, entered.end, entered.reversed)
                                            != (left.start, left.end, left.reversed)
                                        {
                                            state.set_selected_range_with_direction(
                                                target.start..target.end,
                                                target.reversed,
                                                cx,
                                            );
                                        }
                                        if entered.top != left.top {
                                            Self::scroll_to_byte(state, target.top, cx);
                                        } else {
                                            state.set_scroll_offset(offset, cx);
                                        }
                                    });
                                }
                                if s.page == Page::Settings || s.page == Page::Read && s.reading {
                                    s.reader_focus.focus(w, cx);
                                } else if s.page == Page::Read {
                                    s.read_focus.focus(w, cx);
                                }
                                cx.notify();
                            });
                        });
                    })
                    .detach();
                    Ok(())
                })();
                if let Err(e) = result {
                    s.status = e.to_string();
                    cx.notify();
                }
            }))
    }
    fn top_byte(state: &TextareaState) -> Option<usize> {
        let b = state.input_bounds();
        let hit = state.hit_test(point(b.left() + px(1.), b.top() + px(1.)))?;
        if let gpui_kit::component::input::InputHitArea::Text { offset, .. } = hit.area {
            Some(offset)
        } else {
            hit.row.map(|row| state.text().line_start_offset(row))
        }
    }

    fn scroll_to_byte(state: &mut TextareaState, byte: usize, cx: &mut Context<TextareaState>) {
        if let Some(height) = state.line_height() {
            let row = state
                .display_map()
                .offset_to_display_row(byte.min(state.text().len()), false);
            state.set_scroll_y_f64(-(row as f64) * f64::from(f32::from(height)), cx);
        }
    }
}
impl Render for Transcript {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.page != Page::Sources {
            self.thumbnails.clear();
        }
        let active = self.receiver.is_some();
        let narrow = f32::from(window.viewport_size().width) < 700.;
        if self.press.is_some()
            && (self.page != Page::Read
                || self.press_focus != window.focused(cx)
                || self.press_was_active && !window.is_window_active()
                || narrow && !self.reading && self.narrow == narrow)
        {
            self.press = None;
        }
        if self.narrow != narrow {
            let reading_task =
                self.page == Page::Read && self.reading_group.contains_focused(window, cx);
            if reading_task && let Some(byte) = Self::top_byte(self.edit.read(cx)) {
                let edit = self.edit.downgrade();
                window.on_next_frame(move |_, cx| {
                    let _ = edit.update(cx, |state, cx| Self::scroll_to_byte(state, byte, cx));
                });
            }
            if narrow && self.page == Page::Read && !self.reading && reading_task {
                self.auto_reading = true;
                self.reading = true;
            } else if !narrow && self.auto_reading {
                if self.page == Page::Read && self.reader_focus.is_focused(window) {
                    let focus = self.read_focus.clone();
                    window.on_next_frame(move |w, cx| focus.focus(w, cx));
                }
                self.reading = false;
                self.auto_reading = false;
            }
            self.narrow = narrow;
        }
        let rail: Hsla = if crate::appearance_settings::high_contrast() {
            cx.theme().background
        } else {
            rgb(0x252326).into()
        };
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .px_4()
            .pb_3()
            .gap_2()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground);
        root = root.on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
            if e.keystroke.key == "escape" && s.page != Page::Read {
                if s.page == Page::Dictation
                    && let Some(d) = &mut s.dictation
                    && d.has_draft(cx)
                {
                    d.cancel_recording(w, cx);
                    s.status = "Shortcut unchanged".into();
                    cx.notify();
                } else {
                    s.back(w, cx);
                }
                cx.stop_propagation();
            }
        }));
        let title = match self.page {
            Page::Read => "Transcript",
            Page::Sources => "Audio source",
            Page::Settings => "Settings",
            Page::Style => "Subtitle style",
            Page::Color(true) => "Outline color",
            Page::Color(false) => "Text color",
            Page::Dictation => "Dictation",
            Page::Recovery if self.closing && self.dictation.as_ref().is_none_or(|d| d.review.is_none()) => "Pending dictation",
            Page::Recovery => "Review dictation",
        };
        let mut header = div()
            .flex()
            .items_center()
            .justify_between()
            .bg(rail)
            .px_3()
            .py_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(img(self.logo.clone()).size(px(34.)))
                    .child(
                        div()
                            .font_family("Manrope")
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Stolas Captions"),
                    ),
            );
        let mut actions = div().flex().gap_2().items_center().child(Self::action(
            cx,
            "header-captions",
            if self.overlay.is_some() || self.appearance.strip.is_visible() {
                "Hide captions"
            } else {
                "Show captions"
            },
            !self.opening,
            |s, w, cx| s.show_strip(w, cx),
        ));
        if self.page == Page::Sources {
            actions = actions.child(
                Button::new("picker-settings")
                    .label("Settings")
                    .track_focus(&self.nav_focus)
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.settings_from = Page::Sources;
                        s.page = Page::Settings;
                        let f = s.back_focus.clone();
                        w.on_next_frame(move |w, cx| f.focus(w, cx));
                        cx.notify();
                    })),
            );
        }
        actions = actions.child(if self.page != Page::Read {
            Button::new("back")
                .label("Back")
                .track_focus(&self.back_focus)
                .on_click(cx.listener(|s, _, w, cx| s.back(w, cx)))
        } else {
            Button::new("settings")
                .label("Settings")
                .track_focus(&self.nav_focus)
                .on_click(cx.listener(|s, _, w, cx| {
                    s.settings_from = Page::Read;
                    s.page = Page::Settings;
                    let f = s.back_focus.clone();
                    w.on_next_frame(move |w, cx| f.focus(w, cx));
                    cx.notify();
                }))
        });
        header = header.child(actions);
        root = root.child(header);
        let heading = div().flex().justify_between().items_center().child(
            div()
                .id("page-title")
                .role(accesskit::Role::Heading)
                .aria_label(title)
                .font_family("Manrope")
                .text_2xl()
                .child(title),
        );
        let mut heading = Some(heading);
        if self.page != Page::Read {
            root = root.child(heading.take().unwrap());
        }
        if let Some(e) = &self.font_error {
            root = root.child(format!("Manrope unavailable: {e}"));
        }
        let status = self.status.clone();
        match self.page {
            Page::Read => {
                root = self.home_view(
                    root,
                    heading.take().unwrap(),
                    rail,
                    narrow,
                    active,
                    window,
                    cx,
                );
            }
            Page::Sources => {
                #[cfg(feature = "fixtures")]
                if self.fixture && std::env::var("STOLAS_FIXTURE_VIEW").as_deref()==Ok("source-race") {
                    root=root.child(Self::action(cx,"race-start","Start synthetic dictation",!active,|s,w,cx| {
                        s.start_mode(true,w,cx);Ok(())
                    })).child(Self::action(cx,"race-stale","Dispatch stale selection",active,|s,_,cx|{
                        s.choose(AudioSource::EntirePc,cx);Ok(())
                    }));
                }
                root=root.child("Choose one window and its child processes, or all apps including notifications.");
                root =
                    root.child(Button::new("refresh").label("Refresh windows").on_click(
                        cx.listener(|s, _, _, cx| {
                            s.refresh();
                            cx.notify();
                        }),
                    ))
                    .child(
                        Button::new("pc")
                            .disabled(active)
                            .label("Entire PC audio")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.choose(AudioSource::EntirePc, cx);
                            })),
                    );
                let pages = self.choices.len().div_ceil(3).max(1);
                let mut list = div().id("windows").flex_1().overflow_y_scroll();
                self.thumbnails.resize_with(3, Default::default);
                for (i, t) in self
                    .choices
                    .iter()
                    .skip(3 * self.picker_page)
                    .take(3)
                    .cloned()
                    .enumerate()
                {
                    list = list.child(
                        div()
                            .flex()
                            .gap_3()
                            .items_center()
                            .child(crate::previews::card(t.clone(), self.thumbnails[i].clone()))
                            .child(
                                Button::new(("source", t.hwnd() as usize))
                                    .disabled(active)
                                    .label(t.to_string())
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        let source = AudioSource::Window(t.clone());
                                        s.choose(source, cx);
                                    })),
                            ),
                    );
                }
                root = root.child(list);
                if pages > 1 {
                    root = root.child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Button::new("previous")
                                    .label("Previous")
                                    .disabled(self.picker_page == 0)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.picker_page = s.picker_page.saturating_sub(1);
                                        s.thumbnails.clear();
                                        cx.notify();
                                    })),
                            )
                            .child(format!("Page {} of {pages}", self.picker_page + 1))
                            .child(
                                Button::new("next")
                                    .label("Next")
                                    .disabled(self.picker_page + 1 >= pages)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.picker_page = (s.picker_page + 1)
                                            .min(s.choices.len().saturating_sub(1) / 3);
                                        s.thumbnails.clear();
                                        cx.notify();
                                    })),
                            ),
                    );
                }
            }
            Page::Dictation => {
                root = root.child(self.dict_controls(cx));
            }
            Page::Recovery => {
                root = self.recovery_view(root, cx);
            }
            Page::Color(outline) => {
                let draft = self.color.read(cx).value();
                let selected = u32::from_str_radix(draft.trim().trim_start_matches('#'), 16).ok();
                let mut colors = div().flex().flex_wrap().gap_2();
                for (id, name, rgb) in [
                    ("chalk", "Chalk", 0xFFFFFF),
                    ("ink", "Ink", 0x000000),
                    ("gold", "Gold", 0xFFD166),
                    ("sky", "Sky", 0x8ED8FF),
                ] {
                    colors = colors.child(
                        div()
                            .flex()
                            .gap_1()
                            .items_center()
                            .child(div().size(px(14.)).bg(gpui_kit::rgb(rgb)))
                            .child(Self::action(
                                cx,
                                id,
                                if selected == Some(rgb) {
                                    format!("{name} (selected)")
                                } else {
                                    name.into()
                                },
                                !crate::appearance_settings::high_contrast(),
                                move |s, w, cx| {
                                    s.color.update(cx, |v, cx| {
                                        v.set_value(format!("#{rgb:06X}"), w, cx)
                                    });
                                    Ok(())
                                },
                            )),
                    );
                }
                root = root
                    .child(colors)
                    .child("Custom hex color")
                    .child(
                        gpui_kit::component::input::Input::new(&self.color).aria_label("Hex color"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(Self::action(
                                cx,
                                "apply-color",
                                "Apply color",
                                !crate::appearance_settings::high_contrast(),
                                move |s, w, cx| {
                                    let v = s.color.read(cx).value();
                                    let hex = v.trim().strip_prefix('#').unwrap_or(v.trim());
                                    anyhow::ensure!(
                                        hex.len() == 6
                                            && hex.bytes().all(|v| v.is_ascii_hexdigit()),
                                        "Enter six hexadecimal digits."
                                    );
                                    let rgb = u32::from_str_radix(hex, 16)?;
                                    s.appearance.style(|style| {
                                        if outline {
                                            style.outline_rgb = rgb
                                        } else {
                                            style.text_rgb = rgb
                                        }
                                    })?;
                                    s.back(w, cx);
                                    Ok(())
                                },
                            ))
                            .child(Self::action(
                                cx,
                                "cancel-color",
                                "Cancel color",
                                true,
                                |s, w, cx| {
                                    s.back(w, cx);
                                    Ok(())
                                },
                            )),
                    );
            }
            Page::Style => {
                use crate::floating_captions::{CaptionShadow, CaptionStyle};
                let style = self.appearance.style;
                let custom = !crate::appearance_settings::high_contrast();
                if !custom {
                    root = root.child(
                        "System contrast colors are in use. Your saved colors are unchanged.",
                    );
                }
                root = root.child(match self.appearance.preview(window, cx) {
                    Ok(image) => div()
                        .w_full()
                        .h(px(70.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(cx.theme().muted)
                        .child(img(image).w(px(360.)).h(px(70.))),
                    Err(e) => div().child(format!("Preview unavailable: {e}")),
                });
                root = root
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Self::action(
                                    cx,
                                    "color",
                                    format!("Text: #{:06X}", style.text_rgb),
                                    custom,
                                    |s, w, cx| {
                                        s.color.update(cx, |v, cx| {
                                            v.set_value(
                                                format!("#{:06X}", s.appearance.style.text_rgb),
                                                w,
                                                cx,
                                            )
                                        });
                                        s.page = Page::Color(false);
                                        Ok(())
                                    },
                                )
                                .track_focus(&self.colors_focus[0]),
                            )
                            .child(
                                Self::action(
                                    cx,
                                    "outline",
                                    format!("Outline: #{:06X}", style.outline_rgb),
                                    custom,
                                    |s, w, cx| {
                                        s.color.update(cx, |v, cx| {
                                            v.set_value(
                                                format!("#{:06X}", s.appearance.style.outline_rgb),
                                                w,
                                                cx,
                                            )
                                        });
                                        s.page = Page::Color(true);
                                        Ok(())
                                    },
                                )
                                .track_focus(&self.colors_focus[1]),
                            )
                            .child(Self::action(
                                cx,
                                "width",
                                format!("Outline width: {}", style.outline_width),
                                custom,
                                |s, _, _| {
                                    s.appearance.style(|style| {
                                        style.outline_width = (style.outline_width + 1) % 5
                                    })
                                },
                            ))
                            .child(Self::action(
                                cx,
                                "shadow",
                                format!("Shadow: {:?}", style.shadow),
                                custom,
                                |s, _, _| {
                                    s.appearance.style(|style| {
                                        style.shadow = match style.shadow {
                                            CaptionShadow::Off => CaptionShadow::Soft,
                                            CaptionShadow::Soft => CaptionShadow::Strong,
                                            CaptionShadow::Strong => CaptionShadow::Off,
                                        }
                                    })
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(Self::action(
                                cx,
                                "smaller",
                                "Smaller",
                                style.size > 12,
                                |s, _, _| {
                                    s.appearance.style(|style| {
                                        style.size = style.size.saturating_sub(1).max(12)
                                    })
                                },
                            ))
                            .child(format!("Size: {} pt", style.size))
                            .child(Self::action(
                                cx,
                                "larger",
                                "Larger",
                                style.size < 36,
                                |s, _, _| {
                                    s.appearance
                                        .style(|style| style.size = (style.size + 1).min(36))
                                },
                            ))
                            .child(Self::action(
                                cx,
                                "reset-style",
                                "Restore defaults",
                                style != CaptionStyle::default(),
                                |s, _, _| {
                                    s.appearance.style(|style| *style = CaptionStyle::default())
                                },
                            )),
                    );
            }
            Page::Settings => {
                root = self.settings_view(root, cx);
            }
        }
        if self.page != Page::Read {
            let label = self.transport.label(self.source.is_some() || self.fixture);
            root = root.child(
                div()
                    .id("transport-status")
                    .role(accesskit::Role::Status)
                    .aria_label(label)
                    .child(label),
            );
        }
        use gpui_kit::component::live_region::LiveRegion;
        if self.translation_issue {
            root = root.child(div().flex().items_center().gap_2()
                .child(LiveRegion::new("translation-problem","Translation unavailable. Check the local language models, then retry in Settings."))
                .child(Self::action(cx,"dismiss-translation","Dismiss translation issue",true,|s,_,_| {
                    s.translation_issue=false; Ok(())
                })));
        }
        if let Some(message) = self.dictation_issue {
            root = root.child(div().flex().items_center().gap_2().child(LiveRegion::new("dictation-problem",message)).child(
                Self::action(
                    cx,
                    "dismiss-dictation",
                    "Dismiss dictation issue",
                    true,
                    |s, _, _| {
                        s.dictation_issue = None;
                        Ok(())
                    },
                ),
            ));
        }
        if let Some(head) = self.dictation.as_ref().and_then(|d| d.source.recovery_head())
            && self.dismissed_fragment != Some(head) && self.page != Page::Recovery {
            root = root.child(div().flex().items_center().gap_2()
                .child(LiveRegion::new("recovery-problem",head.warning()))
                .child(Self::action(cx,"dismiss-recovery","Dismiss recovery notice",true,move |s,_,_| {
                    s.dismissed_fragment=Some(head); Ok(())
                })));
        }
        if !status.is_empty() {
            root = root.child(
                div()
                    .id("status")
                    .role(accesskit::Role::Status)
                    .aria_label(status.clone())
                    .text_color(cx.theme().muted_foreground)
                    .child(status),
            );
        }
        #[cfg(feature = "fixtures")]
        if self.fixture && self.page == Page::Read && self.paragraphs.len() >= 302 {
            root = root.child(
                Button::new("fixture-select")
                    .label("Select sample range")
                    .on_click(cx.listener(|s, _, _, cx| {
                        let start = s.paragraphs[257].start;
                        let end = start + "255. Palabras de prueba.".len();
                        s.edit
                            .update(cx, |state, cx| state.set_selected_range(start..end, cx));
                    })),
            );
        }
        #[cfg(feature = "fixtures")]
        if self.fixture && !self.copied.is_empty() {
            let text = format!("Test buffer: {}", self.copied);
            root = root.child(
                div()
                    .id("fixture-copy")
                    .role(accesskit::Role::Status)
                    .aria_label(text.clone())
                    .child(text),
            );
        }
        root
    }
}
