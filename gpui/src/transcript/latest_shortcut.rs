use super::*;
use crate::hold_to_type::latest::{self, Latest, Listener};
use anyhow::{Result, ensure};
use gpui_kit::component::input::{Input, InputState};

pub(super) struct PasteShortcut {
    pub text: Arc<Mutex<Latest>>,
    listener: Option<Listener>,
    binding: String,
    input: Entity<InputState>,
    enabled: bool,
    pub paused_for_recording: bool,
    sender: async_channel::Sender<String>,
    _reports: Task<()>,
    notice: String,
}

impl PasteShortcut {
    pub fn new(enabled: bool, w: &mut Window, cx: &mut Context<Transcript>) -> Self {
        let preference = (|| -> Result<String> {
            match std::fs::read_to_string(crate::profile::directory()?.join(latest::FILE)) {
                Ok(v) => latest::canonical(&v),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(latest::DEFAULT.into()),
                Err(e) => Err(e.into()),
            }
        })();
        let (binding, notice) = match preference {
            Ok(value) => (value, String::new()),
            Err(error) => (
                String::new(),
                format!("Cannot read paste shortcut: {error}"),
            ),
        };
        let (sender, rx) = async_channel::bounded(1);
        let reports = cx.spawn(async move |owner, cx| {
            while let Ok(message) = rx.recv().await {
                if owner
                    .update(cx, |s, cx| {
                        s.paste.notice = message;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            input: cx.new(|cx| InputState::new(w, cx).default_value(binding.clone())),
            text: Default::default(),
            listener: None,
            binding,
            notice,
            enabled,
            paused_for_recording: false,
            sender,
            _reports: reports,
        }
    }
    fn register(&self, value: &str, dictation: &str) -> Result<Option<Listener>> {
        ensure!(
            value.is_empty() || (value != "Ctrl+V" && latest::canonical(dictation)? != "Ctrl+V"),
            "Leave Ctrl+V available for the editor's Paste command."
        );
        ensure!(
            value.is_empty() || value != latest::canonical(dictation)?,
            "Choose a different shortcut from dictation."
        );
        if !self.enabled {
            return Ok(None);
        }
        let sender = self.sender.clone();
        Listener::start(value, self.text.clone(), move |s| {
            let _ = sender.force_send(s);
        })
    }
    pub fn pause(&mut self) {
        self.paused_for_recording = true;
        self.listener.take();
    }
    pub fn resume(&mut self, dictation: &str) {
        self.paused_for_recording = false;
        if self.listener.is_some() || self.binding.is_empty() {
            return;
        }
        match self.register(&self.binding, dictation) {
            Ok(l) => {
                self.listener = l;
                if self.notice.starts_with("Paste shortcut unavailable:") {
                    self.notice.clear();
                }
            }
            Err(e) => self.notice = format!("Paste shortcut unavailable: {e}"),
        }
    }
    pub fn reserved(&self, value: &str) -> Result<()> {
        ensure!(
            self.binding.is_empty() || latest::canonical(value)? != "Ctrl+V",
            "Paste latest paragraph needs Ctrl+V available in the editor."
        );
        ensure!(
            value.trim().is_empty() || latest::canonical(value)? != self.binding,
            "That shortcut is assigned to Paste latest paragraph."
        );
        Ok(())
    }
    fn save(
        &mut self,
        dictation: &str,
        w: &mut Window,
        cx: &mut Context<Transcript>,
    ) -> Result<()> {
        let value = latest::canonical(self.input.read(cx).value().trim())?;
        if value != self.binding || self.listener.is_none() {
            // Register before dropping the old listener or changing the saved preference.
            let replacement = self.register(&value, dictation)?;
            crate::preferences::save_value(
                crate::profile::directory()?.join(latest::FILE),
                &value,
            )?;
            self.listener = replacement;
            self.binding = value.clone();
        }
        self.input.update(cx, |v, cx| v.set_value(value, w, cx));
        self.notice.clear();
        Ok(())
    }
}
impl Transcript {
    fn dictation_binding(&self) -> Result<String> {
        self.dictation
            .as_ref()
            .map_or_else(crate::hold_to_type::Controller::saved_binding, |d| {
                Ok(d.saved_binding())
            })
    }
    pub(super) fn paste_setting(&self, cx: &mut Context<Self>) -> Div {
        let state = if self.paste.listener.is_some() {
            format!("Active: {}", self.paste.binding)
        } else if self.paste.binding.is_empty() {
            "Off".into()
        } else {
            "Not active".into()
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child("Paste latest paragraph")
            .child("Insert confirmed text in the focused editor. Leave blank to turn off.")
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .child(
                        Input::new(&self.paste.input)
                            .aria_label("Paste latest paragraph shortcut")
                            .w(px(160.)),
                    )
                    .child(Self::action(
                        cx,
                        "save-paste-latest",
                        "Save paste shortcut",
                        true,
                        |s, w, cx| {
                            let other = s.dictation_binding()?;
                            let result = s.paste.save(&other, w, cx);
                            if let Err(e) = result {
                                s.paste.notice = format!("Paste shortcut unchanged: {e}");
                            }
                            Ok(())
                        },
                    ))
                    .child(
                        div()
                            .id("paste-binding-state")
                            .role(accesskit::Role::Status)
                            .aria_label(state.clone())
                            .child(state),
                    ),
            )
    }
    pub(super) fn resume_paste(&mut self) {
        match self.dictation_binding() {
            Ok(other) => self.paste.resume(&other),
            Err(e) => {
                self.paste.paused_for_recording = false;
                self.paste.notice =
                    format!("Paste shortcut unavailable: cannot verify dictation binding: {e}");
            }
        }
    }
    pub(super) fn paste_notice(&self) -> Option<impl IntoElement + use<>> {
        (!self.paste.notice.is_empty()).then(|| {
            gpui_kit::component::live_region::LiveRegion::new(
                "paste-notice",
                self.paste.notice.clone(),
            )
        })
    }
}
