use crate::{
    audio::{self, Update},
    hold_to_type::Source,
    preferences::Spoken,
    targets::{self, AudioSource},
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::Button,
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
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Read,
    Sources,
    Settings,
}

pub struct Transcript {
    edit: Entity<TextareaState>,
    paragraphs: Vec<Range<usize>>,
    hovered: Option<usize>,
    field_origin: Option<gpui_kit::Point<Pixels>>,
    _watch: Subscription,
    page: Page,
    choices: Vec<targets::Target>,
    source: Option<AudioSource>,
    spoken: Arc<Mutex<Spoken>>,
    receiver: Option<Task<()>>,
    stopping: bool,
    stop: Arc<AtomicBool>,
    boundary: Arc<AtomicU64>,
    first: bool,
    draft: String,
    status: String,
    fixture: bool,
    copied: String,
    font_error: Option<String>,
}

impl Drop for Transcript {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Transcript {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        fixture: bool,
        font_error: Option<String>,
    ) -> Self {
        let edit = cx.new(|cx| TextareaState::new(window, cx));
        let mut last = None;
        let watch = cx.observe(&edit, move |_, edit, cx| {
            let s = edit.read(cx);
            let metrics = (
                s.scroll_y_f64(),
                s.input_bounds(),
                s.selected_range().is_empty(),
                s.visible_row_range(),
            );
            if last.as_ref() != Some(&metrics) {
                last = Some(metrics);
                cx.notify();
            }
        });
        let mut this = Self {
            edit,
            paragraphs: vec![],
            hovered: None,
            field_origin: None,
            _watch: watch,
            page: Page::Read,
            choices: vec![],
            source: None,
            spoken: Default::default(),
            receiver: None,
            stop: Default::default(),
            stopping: false,
            boundary: Default::default(),
            first: true,
            draft: String::new(),
            status: "No source selected".into(),
            fixture,
            copied: String::new(),
            font_error,
        };
        if !fixture {
            match (Spoken::load(), crate::preferences::load_source()) {
                (Ok(spoken), Ok(source)) => {
                    this.spoken = Arc::new(Mutex::new(spoken));
                    this.source = source;
                    if this.source.is_some() {
                        this.status = "Ready".into();
                    }
                }
                (Err(e), _) | (_, Err(e)) => {
                    this.status = format!("Could not restore settings: {e}")
                }
            }
        }
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |view, cx| {
                if view.receiver.is_some() {
                    view.stop(cx);
                    false
                } else {
                    true
                }
            })
            .unwrap_or(true)
        });
        if fixture {
            this.start(window, cx);
        }
        this
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.receiver.is_some() || (!self.fixture && self.source.is_none()) {
            return;
        }
        if self.source.as_ref().is_some_and(|s| !s.window_present()) {
            self.source = None;
            self.status = "Window closed. Choose a source.".into();
            cx.notify();
            return;
        }
        self.stop = Default::default();
        self.boundary = Default::default();
        self.first = true;
        self.stopping = false;
        self.draft.clear();
        self.status = "Opening audio…".into();
        let (tx, rx) = async_channel::bounded::<Message>(64);
        let (stop, boundary, spoken) = (
            self.stop.clone(),
            self.boundary.clone(),
            self.spoken.clone(),
        );
        let source = self.source.clone();
        #[cfg(feature = "fixtures")]
        let fixture = self.fixture;
        std::thread::spawn(move || {
            let saturated = AtomicBool::new(false);
            let emit = |epoch, event| {
                if matches!(event, Update::Activity(_)) {
                    let _ = tx.try_send((epoch, event));
                } else if matches!(event, Update::Backlog(_)) {
                    if tx.try_send((epoch, event)).is_err() {
                        saturated.store(true, Ordering::Release);
                        stop.store(true, Ordering::Release);
                    }
                } else if tx.send_blocking((epoch, event)).is_err() {
                    stop.store(true, Ordering::Release);
                }
            };
            #[cfg(feature = "fixtures")]
            if fixture {
                let epoch = boundary.load(Ordering::Acquire);
                emit(None, Update::Ready);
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
                if let Some(gate) = std::env::var_os("STOLAS_FIXTURE_TAIL") {
                    for i in 0..300 {
                        emit(
                            Some(epoch),
                            Update::Text(
                                format!("{i:03}. {}", "Palabras de prueba. ".repeat(13)),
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
                let input = Source::default();
                input.continuous(true);
                let result = audio::run(
                    source.expect("source required at start"),
                    boundary,
                    false,
                    stop.clone(),
                    input.clone(),
                    spoken,
                    &emit,
                );
                input.seal(result.is_err());
                result
            };
            let result = result.and_then(|_| {
                anyhow::ensure!(
                    !saturated.load(Ordering::Acquire),
                    "Transcript updates backed up. Capture stopped after draining buffered audio."
                );
                Ok(())
            });
            emit(None, Update::Done(result));
        });
        let weak = cx.weak_entity();
        self.receiver = Some(window.spawn(cx, async move |cx| {
            while let Ok(first) = rx.recv().await {
                let mut events = Vec::with_capacity(32);
                for item in
                    std::iter::once(first).chain(std::iter::from_fn(|| rx.try_recv().ok()).take(31))
                {
                    if matches!(item.1, Update::Draft(..))
                        && events
                            .last()
                            .is_some_and(|(e, u)| *e == item.0 && matches!(u, Update::Draft(..)))
                    {
                        events.pop();
                    }
                    events.push(item);
                }
                if !matches!(
                    cx.update(|window, cx| weak.update(cx, |this, cx| {
                        let laid_out = events.iter().any(|(_, u)| {
                            matches!(
                                u,
                                Update::Text(..)
                                    | Update::Incomplete(_, audio::CaptionStage::Final(_))
                            )
                        });
                        for (epoch, event) in events {
                            if epoch.is_none_or(|e| e == this.boundary.load(Ordering::Acquire)) {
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
                    })),
                    Ok(Ok(()))
                ) {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn receive(&mut self, event: Update, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Update::Ready if !self.stopping => self.status = "Listening".into(),
            Update::Text(text, paragraph, _)
            | Update::Incomplete(text, audio::CaptionStage::Final(paragraph)) => {
                self.draft.clear();
                if text.is_empty() {
                    return;
                }
                self.edit.update(cx, |state, cx| {
                    let end = state.text().len();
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
                    state.set_selected_range(end..end, cx);
                    state.insert(format!("{sep}{text}"), window, cx);
                    state.set_selections(selections, cx);
                    if live {
                        state.set_scroll_y_f64(-f64::from(i32::MAX), cx);
                    } else {
                        state.set_scroll_offset(offset, cx);
                    }
                    let new_end = end + sep.len() + text.len();
                    if self.first || paragraph || self.paragraphs.is_empty() {
                        self.paragraphs.push(end + sep.len()..new_end);
                    } else if let Some(last) = self.paragraphs.last_mut() {
                        last.end = new_end;
                    }
                });
                self.first = false;
            }
            Update::Draft(text, _) | Update::Incomplete(text, audio::CaptionStage::Draft)
                if !self.stopping =>
            {
                self.draft = text
            }
            Update::Activity(text) | Update::Backlog(text)
                if !self.stopping && !text.is_empty() =>
            {
                self.status = text.into()
            }
            Update::Finishing => self.stop(cx),
            Update::Done(result) => {
                self.receiver.take();
                self.stopping = false;
                self.draft.clear();
                self.status = result.map_or_else(|e| format!("{e:#}"), |_| "Stopped".into());
            }
            Update::Delivery(text) => self.status = text,
            _ => {}
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.stop.store(true, Ordering::Release);
        self.stopping = true;
        self.draft.clear();
        self.status = "Finishing buffered speech…".into();
        cx.notify();
    }
    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.boundary
            .store(crate::hold_to_type::clock(), Ordering::Release);
        self.edit.update(cx, |s, cx| s.set_value("", window, cx));
        self.paragraphs.clear();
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
        let text = self.edit.read(cx).text().slice(range).to_string();
        if self.fixture {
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
            }
        }
        cx.notify();
    }
    fn check_source(&mut self) {
        if self.source.as_ref().is_some_and(|s| !s.window_present()) {
            self.source = None;
            self.status = "Window closed. Choose a source.".into();
        }
    }
    fn refresh(&mut self) {
        self.check_source();
        match targets::list() {
            Ok(items) => self.choices = items,
            Err(error) => {
                self.choices.clear();
                self.status = format!("{error:#}");
            }
        }
    }
    fn choose(&mut self, source: AudioSource, cx: &mut Context<Self>) {
        if !source.window_present() {
            self.refresh();
            self.status = "Window closed. Choose a source.".into();
        } else if let Err(e) = crate::preferences::save_source(&source) {
            self.status = format!("Could not save source: {e}");
        } else {
            self.source = Some(source);
            self.page = Page::Read;
            self.status = "Ready".into();
        }
        cx.notify();
    }
    fn editor(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
                    .p_3(),
            );
        let latest = self.paragraphs.len().checked_sub(1);
        let mut measured = Vec::with_capacity(2);
        for i in [latest, self.hovered.filter(|h| Some(*h) != latest)]
            .into_iter()
            .flatten()
        {
            let state = self.edit.read(cx);
            let range = &self.paragraphs[i];
            let row_index = state.text().offset_to_point(range.start).row;
            let rect = state.row_bounds(row_index);
            measured.push((row_index, rect));
            let Some(row) = rect else {
                continue;
            };
            let bounds = state.input_bounds();
            if row.bottom() <= bounds.top() || row.top() >= bounds.bottom() {
                continue;
            }
            let range = range.clone();
            let cut = self.boundary.clone();
            let stamp = cut.load(Ordering::Acquire);
            let label = format!("Copy paragraph {}", i + 1);
            field = field.child(
                div()
                    .absolute()
                    .right(px(3.))
                    .top(
                        (row.top() - self.field_origin.map_or(bounds.top(), |p| p.y) - px(4.))
                            .max(px(2.))
                            .min((bounds.size.height - px(32.)).max(px(2.))),
                    )
                    .child(
                        Button::new(("copy-row", i))
                            .icon(gpui_kit::assets::IconName::Copy)
                            .accessibility_label(label.clone())
                            .tooltip(label)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if Arc::ptr_eq(&cut, &s.boundary)
                                    && cut.load(Ordering::Acquire) == stamp
                                    && s.paragraphs.get(i).is_some_and(|p| {
                                        p.start == range.start && p.end >= range.end
                                    })
                                {
                                    s.copy(range.clone(), w, cx);
                                }
                            })),
                    ),
            );
        }
        let owner = cx.weak_entity();
        field.child(
            canvas(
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
            .size_0(),
        )
    }
}

impl Render for Transcript {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.receiver.is_some();
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .p_4()
            .gap_3()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground);
        let title = match self.page {
            Page::Read => "Transcript",
            Page::Sources => "Audio source",
            Page::Settings => "Settings",
        };
        root = root.child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .id("page-title")
                        .role(accesskit::Role::Heading)
                        .aria_label(title)
                        .font_family("Manrope")
                        .text_2xl()
                        .child(title),
                )
                .child(if self.page != Page::Read {
                    Button::new("back")
                        .label("Back")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.check_source();
                            s.page = Page::Read;
                            cx.notify();
                        }))
                } else {
                    Button::new("settings")
                        .label("Settings")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.page = Page::Settings;
                            cx.notify();
                        }))
                }),
        );
        if let Some(e) = &self.font_error {
            root = root.child(format!("Manrope unavailable: {e}"));
        }
        let status = self.status.clone();
        match self.page {
            Page::Read => {
                root = root
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Button::new("source")
                                    .label(match &self.source {
                                        Some(AudioSource::Window(t)) => t.to_string(),
                                        Some(AudioSource::EntirePc) => "Entire PC".into(),
                                        #[cfg(feature = "fixtures")]
                                        None if self.fixture => "Sample playback".into(),
                                        None => "Choose source".into(),
                                    })
                                    .disabled(active || self.fixture)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.refresh();
                                        s.page = Page::Sources;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("start")
                                    .label("Start")
                                    .disabled(active || (!self.fixture && self.source.is_none()))
                                    .on_click(cx.listener(|s, _, w, cx| s.start(w, cx))),
                            )
                            .child(
                                Button::new("stop")
                                    .label("Stop")
                                    .disabled(!active || self.stopping)
                                    .on_click(cx.listener(|s, _, _, cx| s.stop(cx))),
                            )
                            .child(
                                Button::new("clear")
                                    .label("Clear")
                                    .on_click(cx.listener(|s, _, w, cx| s.clear(w, cx))),
                            ),
                    )
                    .child(self.editor(cx))
                    .child(
                        div()
                            .id("draft")
                            .role(accesskit::Role::Paragraph)
                            .aria_label(self.draft.clone())
                            .text_color(cx.theme().muted_foreground)
                            .child(self.draft.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("copy-selection")
                                    .label("Copy selection")
                                    .disabled(self.edit.read(cx).selected_range().is_empty())
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        let range = s.edit.read(cx).selected_range();
                                        s.copy(range, w, cx);
                                    })),
                            )
                            .child(
                                Button::new("copy-paragraph")
                                    .label("Copy paragraph")
                                    .disabled(self.paragraphs.is_empty())
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        let at = s.edit.read(cx).selected_range();
                                        let r = if at.is_empty() {
                                            s.paragraphs.last()
                                        } else {
                                            s.paragraphs.iter().find(|r| r.contains(&at.start))
                                        };
                                        if let Some(r) = r.cloned() {
                                            s.copy(r, w, cx);
                                        }
                                    })),
                            )
                            .child(
                                Button::new("copy-all")
                                    .label("Copy all")
                                    .disabled(self.paragraphs.is_empty())
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        let end = s.edit.read(cx).text().len();
                                        s.copy(0..end, w, cx);
                                    })),
                            ),
                    );
            }
            Page::Sources => {
                root =
                    root.child(Button::new("refresh").label("Refresh windows").on_click(
                        cx.listener(|s, _, _, cx| {
                            s.refresh();
                            cx.notify();
                        }),
                    ))
                    .child(
                        Button::new("pc")
                            .label("Entire PC audio")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.choose(AudioSource::EntirePc, cx);
                            })),
                    );
                let mut list = div().id("windows").flex_1().overflow_y_scroll();
                for (i, t) in self.choices.iter().cloned().enumerate() {
                    list = list.child(
                        div().child(Button::new(("source", i)).label(t.to_string()).on_click(
                            cx.listener(move |s, _, _, cx| {
                                let source = AudioSource::Window(t.clone());
                                s.choose(source, cx);
                            }),
                        )),
                    );
                }
                root = root.child(list);
            }
            Page::Settings => {
                let lang = self.spoken.lock().expect("spoken language").label();
                root = root.child(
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
                );
            }
        }
        root = root.child(
            div()
                .id("status")
                .role(accesskit::Role::Status)
                .aria_label(status.clone())
                .text_color(cx.theme().muted_foreground)
                .child(status),
        );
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
