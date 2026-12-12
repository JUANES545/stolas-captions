use super::*;
use crate::hold_to_type::{
    Controller, Mode, RecoveryHead, RecoveryKind,
    indicator::{Indicator, Options},
};
use anyhow::{Context as _, Result, ensure};
use gpui_kit::component::input::{Input, InputState};

pub(super) struct Dictation {
    recording: bool,
    restore_after_record: bool,
    record_focus: FocusHandle,
    recorder: super::record_key::Recorder,
    _record_events: Task<()>,
    _blur: Subscription,
    badge: Option<WindowHandle<crate::waveform::Badge>>,
    latest_field: Arc<Mutex<Option<isize>>>,
    target_field: Option<isize>,
    opening: bool,
    healthy: Arc<AtomicBool>,
    pub wave: Entity<crate::waveform::Wave>,
    controller: Controller,
    pub source: Source,
    pub armed: bool,
    auto_arm: bool,
    sound: bool,
    phrase: bool,
    panel: Options,
    placing: Option<Indicator>,
    binding: Entity<InputState>,
    pub review: Option<RecoveryHead>,
    _notifications: Task<()>,
}
impl Dictation {
    fn arm_monitor(&self, active: bool) -> Result<()> {
        self.arm_binding(active, &self.controller.binding())
    }
    fn arm_binding(&self, active: bool, value: &str) -> Result<()> {
        #[cfg(feature = "fixtures")]
        if std::env::args().any(|a| a == "--fixture")
            && std::env::var_os("STOLAS_FIXTURE_ARM").is_some()
        {
            use std::io::Write;
            let path = std::path::PathBuf::from(std::env::var_os("STOLAS_FIXTURE_ARM").unwrap());
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)?;
            if active
                && path.with_file_name("fail-registration").exists()
                && std::fs::read_to_string(path.with_file_name("fail-registration"))?
                    .lines()
                    .any(|v| v == value)
            {
                let persisted = std::fs::read_to_string(
                    crate::profile::directory()?.join("hold-shortcut.txt"),
                )?;
                writeln!(f, "failed {value}; persisted={persisted}")?;
                anyhow::bail!("Shortcut unavailable: {value}");
            }
            writeln!(f, "{active}")?;
            return Ok(());
        }
        self.controller.arm_using(active, value)
    }
    pub fn new(window: &mut Window, cx: &mut Context<Transcript>) -> Result<Self> {
        let auto_arm = match std::fs::read_to_string(
            crate::profile::directory()?.join("shortcut-enabled.txt"),
        ) {
            Ok(value) => value.trim().parse::<bool>()?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            Err(e) => return Err(e.into()),
        };
        let controller = Controller::open()?; // Opening does not register a binding.
        let source = controller.source();
        let sound = crate::preferences::sound_enabled()?;
        let phrase = crate::preferences::phrase_start()?;
        let panel = Options::load()?;
        source.mute(!sound);
        source.include_start(phrase);
        source.panel(panel, false);
        let binding = cx.new(|cx| InputState::new(window, cx).default_value(controller.binding()));
        let record_focus = cx.focus_handle();
        let recorder = super::record_key::Recorder::new(crate::appearance_settings::hwnd(window)?)?;
        let rx_keys = recorder.events.clone();
        let owner = cx.weak_entity();
        let record_events=window.spawn(cx,async move|acx|{
            while let Ok(event)=rx_keys.recv().await{
                if acx.update(|w,cx|owner.update(cx,|s,cx|{
                    let Some(d)=&mut s.dictation else{return};
                    if !d.recording{return}
                    match event{
                        super::record_key::Key::Cancel=>d.cancel_recording(w,cx),
                        super::record_key::Key::Value(Err(e))=>s.status=e.to_string(),
                        super::record_key::Key::Value(Ok(value))=>{
                            d.binding.update(cx,|v,cx|v.set_value(value,w,cx));
                            d.recording=false;
                            s.status=match d.restore_registration(){Ok(())=>"Unsaved shortcut".into(),Err(e)=>format!("Unsaved shortcut. Could not restore the previous shortcut: {e}")};
                        }
                    }
                    cx.notify();
                })).is_err(){break}
            }
        });
        let blur = cx.on_blur(&record_focus, window, |s, w, cx| {
            if let Some(d) = &mut s.dictation
                && d.recording
            {
                d.cancel_recording(w, cx);
                cx.notify();
            }
        });
        let (wake, rx) = async_channel::bounded(1);
        let latest_field = Arc::new(Mutex::new(None));
        let healthy = Arc::new(AtomicBool::new(true));
        if !std::env::args().any(|a| a == "--native-captions") {
            let latest = latest_field.clone();
            let notice = wake.clone();
            let notify = move |field| {
                *latest.lock().expect("indicator field") = field;
                let _ = notice.try_send(());
            };
            #[cfg(feature = "fixtures")]
            if std::env::args().any(|a| a == "--fixture")
                && std::env::var_os("STOLAS_FIXTURE_WAVE").is_some()
            {
                let anchor = crate::appearance_settings::hwnd(window)? as isize;
                let src = source.clone();
                let log =
                    std::path::PathBuf::from(std::env::var_os("STOLAS_FIXTURE_WAVE").unwrap());
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(450));
                    src.fixture_meter_packets(anchor, &log)
                        .expect("authorized packet fixture");
                });
            }
            source.set_badge_renderer(healthy.clone(), notify);
        }
        source.setup(move || {
            let _ = wake.try_send(());
        });
        let view = cx.weak_entity();
        let clock = cx.background_executor().clone();
        let notifications = window.spawn(cx, async move |async_cx| {
            while rx.recv().await.is_ok() {
                loop {
                    if matches!(
                        async_cx.update(|window, cx| view.update(cx, |s, cx| {
                            s.sync_badge(cx);
                            let Some(d) = s.dictation.as_ref() else {
                                return;
                            };
                            let (requested, notes) = d.source.events();
                            let run = requested && d.armed && s.receiver.is_none();
                            if let Some(head) = d.source.recovery_head() {
                                s.status = head.warning().into();
                            } else if let Some(note) = notes.last() {
                                s.status = note.clone();
                            }
                            if run {
                                s.start_mode(true, window, cx);
                            }
                            cx.notify();
                        })),
                        Ok(Ok(()))
                    ) {
                        break;
                    }
                    if view.upgrade().is_none() {
                        return;
                    }
                    clock.timer(std::time::Duration::from_millis(1)).await;
                }
            }
        });
        Ok(Self {
            recording: false,
            restore_after_record: false,
            record_focus,
            recorder,
            _record_events: record_events,
            _blur: blur,
            badge: None,
            latest_field,
            target_field: None,
            opening: false,
            healthy,
            wave: cx.new(|cx| crate::waveform::Wave::new(&source, cx)),
            controller,
            source,
            armed: false,
            auto_arm,
            sound,
            phrase,
            panel,
            placing: None,
            binding,
            review: None,
            _notifications: notifications,
        })
    }
    pub fn disarm(&mut self) -> Result<()> {
        if self.armed {
            self.arm_monitor(false)?;
            self.armed = false;
        }
        Ok(())
    }
    pub fn try_saved(&mut self) -> Result<()> {
        if self.auto_arm && !self.armed && !self.controller.binding().is_empty() {
            self.arm_monitor(true)?;
            self.armed = true;
        }
        Ok(())
    }
    pub fn state_label(&self, source: bool) -> String {
        let binding = self.controller.binding();
        if binding.is_empty() {
            return "Shortcut off".into();
        }
        if !source {
            return format!("{binding} · Choose an audio source");
        }
        format!(
            "{} · {} · {}",
            binding,
            self.controller.mode().label(),
            if self.armed { "Armed" } else { "Disarmed" }
        )
    }
    fn remember_arm(&mut self, enabled: bool) -> Result<()> {
        self.auto_arm = enabled;
        crate::preferences::save_value(
            crate::profile::directory()?.join("shortcut-enabled.txt"),
            if enabled { "true" } else { "false" },
        )
    }
    pub fn cancel_place(&mut self) {
        self.placing.take();
        self.source.panel(self.panel, false);
    }
    pub fn cancel_recording(&mut self, w: &mut Window, cx: &mut Context<Transcript>) {
        self.recorder.enable(false);
        if self.recording
            || self.restore_after_record
            || self.binding.read(cx).value().trim() != self.controller.binding()
        {
            self.recording = false;
            let value = self.controller.binding();
            self.binding.update(cx, |v, cx| v.set_value(value, w, cx));
            if let Err(e) = self.restore_registration() {
                let owner = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = owner.update(cx, move |s, cx| {
                        s.status = format!("Cannot restore shortcut: {e}");
                        cx.notify();
                    });
                });
            }
        }
    }
    pub(super) fn has_draft(&self, cx: &App) -> bool {
        self.recording || self.binding.read(cx).value().trim() != self.controller.binding()
    }
    fn restore_registration(&mut self) -> Result<()> {
        if std::mem::take(&mut self.restore_after_record) {
            self.try_saved()?;
        }
        Ok(())
    }
    fn save_recorded(&mut self, value: &str) -> Result<()> {
        self.recorder.enable(false);
        self.recording = false;
        if self.armed {
            self.disarm()?;
            self.restore_after_record = true;
        }
        let wanted = std::mem::take(&mut self.restore_after_record);
        let old = self.controller.binding();
        let result = (|| -> Result<()> {
            self.controller.check_binding(value)?;
            if wanted && !value.is_empty() {
                self.arm_binding(true, value)?;
                self.armed = true;
            }
            self.controller.persist_binding(value)
        })();
        if let Err(e) = result {
            if self.armed {
                self.disarm()
                    .context("Previous preference retained; could not stop replacement monitor")?;
            }
            if wanted && !old.is_empty() {
                if let Err(r) = self.arm_binding(true, &old) {
                    anyhow::bail!(
                        "{e}; previous shortcut preference retained but could not be rearmed: {r}"
                    );
                }
                self.armed = true;
            }
            anyhow::bail!("{e}; previous shortcut preference retained");
        }
        Ok(())
    }
}

impl Transcript {
    pub(super) fn restore_arm(&mut self, cx: &mut Context<Self>) {
        if self.receiver.is_some() || self.closing || !std::mem::take(&mut self.resume_arm) {
            return;
        }
        let Some(d) = &mut self.dictation else { return };
        if !self.source.as_ref().is_some_and(|s| s.window_present()) {
            self.status = "Shortcut not rearmed: choose an available audio source.".into();
        } else if !d.armed {
            match d.arm_monitor(true) {
                Ok(()) => d.armed = true,
                Err(e) => self.status = format!("Cannot restore shortcut: {e:#}"),
            }
        }
        cx.notify();
    }
    fn sync_badge(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &mut self.dictation else { return };
        let field = *d.latest_field.lock().expect("indicator field");
        if field == d.target_field && (d.badge.is_some() || d.opening || field.is_none()) {
            return;
        }
        d.target_field = field;
        if let Some(h) = d.badge.take() {
            let _ = h.update(cx, |_, w, _| w.remove_window());
        }
        let Some(field) = field else { return };
        if d.opening {
            return;
        }
        d.opening = true;
        d.wave.update(cx, |w, cx| {
            w.enabled = d.panel.wave;
            cx.notify();
        });
        let wave = d.wave.clone();
        let owner = cx.entity();
        let bounds = WindowBounds::centered(None, size(px(80.), px(44.)), cx);
        let opened = cx.open_window(
            WindowOptions {
                kind: WindowKind::PopUp,
                // This display never takes focus. Only a voiced, animated hold requests frames.
                inactive_frame_interval: None,
                titlebar: None,
                show: false,
                focus: false,
                window_bounds: Some(bounds),
                window_background: WindowBackgroundAppearance::Transparent,
                is_resizable: false,
                is_minimizable: false,
                ..Default::default()
            },
            move |w, cx| {
                w.set_window_title("Dictation indicator");
                cx.new(|cx| crate::waveform::Badge::new(wave, &owner, w, cx))
            },
        );
        cx.spawn(async move |weak, cx| {
            let result = opened.await;
            let _ = weak.update(cx, |s, cx| {
                let Some(d) = &mut s.dictation else { return };
                d.opening = false;
                let r = result.and_then(|h| {
                    let desired = *d.latest_field.lock().expect("indicator field");
                    if desired != Some(field) {
                        h.update(cx, |_, w, _| w.remove_window())?;
                        d.target_field = None;
                        return Ok(());
                    }
                    let r = h.update(cx, |_, w, cx| {
                        crate::overlay::reveal_badge(w, field, d.panel.position)?;
                        w.bounds_changed(cx);
                        Ok::<_, anyhow::Error>(())
                    })?;
                    if let Err(e) = r {
                        let _ = h.update(cx, |_, w, _| w.remove_window());
                        return Err(e);
                    }
                    d.badge = Some(h);
                    Ok(())
                });
                if let Err(e) = r {
                    d.healthy.store(false, Ordering::Release);
                    *d.latest_field.lock().expect("indicator field") = None;
                    s.status = format!("Using native indicator: {e}");
                }
                s.sync_badge(cx);
                cx.notify();
            });
        })
        .detach();
    }
    fn dict(&mut self) -> Result<&mut Dictation> {
        self.dictation.as_mut().context("Dictation unavailable")
    }
    pub(super) fn dict_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(d) = &self.dictation else {
            return div().child("Dictation unavailable").into_any_element();
        };
        let idle = self.receiver.is_none();
        div()
            .id("dictation-controls")
            .flex_1()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id("binding-state")
                    .role(accesskit::Role::Status)
                    .aria_label(d.state_label(self.source.is_some()))
                    .child(d.state_label(self.source.is_some())),
            )
            .child(
                div().id("record-scope").track_focus(&d.record_focus).child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Input::new(&d.binding)
                                .aria_label("Shortcut binding")
                                .disabled(d.armed || d.recording),
                        )
                        .child(Self::action(
                            cx,
                            "record",
                            "Record shortcut",
                            idle,
                            |s, w, cx| {
                                let d = s.dict()?;
                                if d.armed {
                                    d.disarm()?;
                                    d.restore_after_record = true;
                                }
                                d.recording = true;
                                d.record_focus.focus(w, cx);
                                d.recorder.enable(true);
                                s.status = "Press keys · Esc to cancel · Delete to clear".into();
                                Ok(())
                            },
                        )),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Self::action(
                        cx,
                        "save-shortcut",
                        "Save shortcut",
                        !d.armed || d.binding.read(cx).value().trim() != d.controller.binding(),
                        |s, _, cx| {
                            let d = s.dict()?;
                            let value = d.binding.read(cx).value();
                            d.save_recorded(value.trim())
                        },
                    ))
                    .child(Self::action(
                        cx,
                        "cancel-shortcut",
                        "Cancel shortcut",
                        d.recording || d.binding.read(cx).value().trim() != d.controller.binding(),
                        |s, w, cx| {
                            s.dict()?.cancel_recording(w, cx);
                            s.status = "Shortcut unchanged".into();
                            Ok(())
                        },
                    ))
                    .child(Self::action(
                        cx,
                        "use-f8",
                        "Use F8",
                        !d.armed,
                        |s, w, cx| {
                            let d = s.dict()?;
                            d.controller.configure("F8")?;
                            d.binding.update(cx, |b, cx| b.set_value("F8", w, cx));
                            Ok(())
                        },
                    ))
                    .child(Self::action(
                        cx,
                        "mode",
                        format!("Mode: {}", d.controller.mode().label()),
                        !d.armed,
                        |s, _, _| {
                            let d = s.dict()?;
                            d.controller.set_mode(match d.controller.mode() {
                                Mode::Hold => Mode::Toggle,
                                Mode::Toggle => Mode::Hold,
                            })
                        },
                    ))
                    .child(Self::action(
                        cx,
                        "arm",
                        if d.armed || self.resume_arm {
                            "Disarm shortcut"
                        } else {
                            "Arm shortcut"
                        },
                        self.resume_arm
                            || d.armed
                            || ((!self.fixture
                                || cfg!(feature = "fixtures")
                                    && std::env::var_os("STOLAS_FIXTURE_ARM").is_some())
                                && self.source.is_some()
                                && !d.has_draft(cx)
                                && !d.controller.binding().is_empty()
                                && d.placing.is_none()),
                        |s, _, cx| {
                            let source = s.source.clone();
                            if s.resume_arm {
                                s.resume_arm = false;
                                return s.dict()?.remember_arm(false);
                            }
                            let d = s.dict()?;
                            if d.armed {
                                d.disarm()?
                            } else {
                                ensure!(
                                    !d.has_draft(cx),
                                    "Save or cancel the edited shortcut first."
                                );
                                ensure!(
                                    source.as_ref().is_some_and(|s| s.window_present()),
                                    "Choose an available audio source"
                                );
                                d.source.select(source);
                                d.arm_monitor(true)?;
                                d.armed = true;
                            }
                            d.remember_arm(d.armed)
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Self::action(
                        cx,
                        "sounds",
                        format!("Shortcut sounds: {}", if d.sound { "on" } else { "off" }),
                        true,
                        |s, _, _| {
                            let d = s.dict()?;
                            let on = !d.sound;
                            crate::preferences::save_sound(on)?;
                            d.sound = on;
                            d.source.mute(!on);
                            Ok(())
                        },
                    ))
                    .child(Self::action(
                        cx,
                        "test-sound",
                        "Test sound",
                        d.sound,
                        |s, _, _| s.dict()?.source.preview_sounds(),
                    ))
                    .child(Self::action(
                        cx,
                        "phrase",
                        format!(
                            "Include phrase start: {}",
                            if d.phrase { "on" } else { "off" }
                        ),
                        true,
                        |s, _, _| {
                            let d = s.dict()?;
                            let on = !d.phrase;
                            if !on {
                                d.source.include_start(false);
                                d.phrase = false;
                            }
                            crate::preferences::save_phrase_start(on)?;
                            d.phrase = on;
                            d.source.include_start(on);
                            Ok(())
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Self::action(
                        cx,
                        "wave",
                        format!("Wave: {}", if d.panel.wave { "on" } else { "off" }),
                        true,
                        |s, _, _| {
                            let d = s.dict()?;
                            let mut opt = d.panel;
                            opt.wave = !opt.wave;
                            opt.save()?;
                            d.panel = opt;
                            d.source.panel(opt, d.placing.is_some());
                            Ok(())
                        },
                    ))
                    .child(Self::action(
                        cx,
                        "move",
                        if d.placing.is_some() {
                            "Save position"
                        } else {
                            "Move indicator"
                        },
                        idle && !d.armed,
                        |s, w, _| {
                            let d = s.dict()?;
                            if let Some(p) = &d.placing {
                                let mut opt = d.panel;
                                opt.position = Some(p.position()?);
                                opt.save()?;
                                d.panel = opt;
                                d.cancel_place();
                            } else {
                                d.placing = Some(Indicator::reposition(
                                    crate::appearance_settings::hwnd(w)?,
                                    d.panel,
                                )?);
                                d.source.panel(d.panel, true);
                            }
                            Ok(())
                        },
                    ))
                    .child(Self::action(
                        cx,
                        "cancel-move",
                        "Cancel move",
                        d.placing.is_some(),
                        |s, _, _| {
                            s.dict()?.cancel_place();
                            Ok(())
                        },
                    ))
                    .child(Self::action(
                        cx,
                        "auto-pos",
                        "Automatic position",
                        d.panel.position.is_some() && d.placing.is_none(),
                        |s, _, _| {
                            let d = s.dict()?;
                            let mut opt = d.panel;
                            opt.position = None;
                            opt.save()?;
                            d.panel = opt;
                            d.source.panel(opt, false);
                            Ok(())
                        },
                    )),
            )
            .into_any_element()
    }
    pub(super) fn resolve_fragment(
        &mut self,
        head: RecoveryHead,
        append: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let src = self.dict()?.source.clone();
        let resolved = src.resolve_recovery(head.id, |words| {
            if append {
                let text = if head.kind == RecoveryKind::PartialDraft {
                    format!("Partial draft: {words}")
                } else {
                    words.to_owned()
                };
                self.append_confirmed(&text, true, window, cx);
            }
            true
        });
        self.dict()?.review = None;
        self.page = Page::Settings;
        if self.closing {
            self.closing = false;
            self.restore_arm(cx);
        }
        ensure!(
            resolved == Some(true),
            "Fragment changed; review the current fragment"
        );
        self.status = if append {
            "Added to Transcript. The editor was not changed."
        } else {
            "Fragment discarded. The editor was not changed."
        }
        .into();
        Ok(())
    }
}
