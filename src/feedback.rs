use crate::{App, appearance::hwnd};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
pub const PHRASE_HELP: &str =
    "Includes up to 2 s from the same source, only while already transcribing.";
pub const LANGUAGE_HELP: &str =
    "Recognition language for captions and dictation. Translation has its own target.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Info,
    Success,
    Error,
}

#[derive(Default)]
pub(crate) struct Feedback {
    errors: Vec<(&'static str, String)>,
    notice: Option<(&'static str, Tone, String)>,
    help: Option<&'static str>,
}
impl Feedback {
    pub fn error_for(&self, key: &str) -> Option<&str> {
        self.errors
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, text)| text.as_str())
    }
    fn set(&mut self, key: &'static str, tone: Tone, text: &str) {
        if tone == Tone::Error {
            if let Some((_, msg)) = self.errors.iter_mut().find(|(k, _)| *k == key) {
                *msg = text.into();
            } else {
                self.errors.push((key, text.into()));
            }
        } else {
            self.clear(key);
            self.notice = Some((key, tone, text.into()));
        }
    }
    fn clear(&mut self, key: &str) {
        self.errors.retain(|(k, _)| *k != key);
        if self.notice.as_ref().is_some_and(|(k, _, _)| *k == key) {
            self.notice = None;
        }
    }
    pub fn current(&self) -> (Tone, &str) {
        if let Some((_, text)) = self.errors.first() {
            (Tone::Error, text)
        } else if let Some(help) = self.help {
            (Tone::Info, help)
        } else if let Some((_, tone, text)) = &self.notice {
            (*tone, text)
        } else {
            (Tone::Info, "")
        }
    }
}
impl App {
    fn render_feedback(&self) {
        let (tone, text) = {
            let f = self.feedback.borrow();
            let (tone, text) = f.current();
            (tone, text.to_owned())
        };
        self.settings_status.set_text(&match tone {
            Tone::Error => format!("Error: {text}"),
            Tone::Success => format!("Done: {text}"),
            Tone::Info => text,
        });
        let show = tone == Tone::Error && self.settings_open.get() && !self.style_page.get();
        if self.review_feedback.visible() != show {
            self.review_feedback.set_visible(show);
            self.appearance.layout(self);
        }
    }
    pub(crate) fn feedback_clear(&self, key: &'static str) {
        self.feedback.borrow_mut().clear(key);
        self.render_feedback();
    }
    fn feedback_set(&self, key: &'static str, tone: Tone, text: &str) {
        self.feedback.borrow_mut().set(key, tone, text);
        self.render_feedback();
    }
    pub(crate) fn feedback_error(&self, key: &'static str, text: &str) {
        self.feedback_set(key, Tone::Error, text);
    }
    pub(crate) fn feedback_success(&self, key: &'static str, text: &str) {
        self.feedback_set(key, Tone::Success, text);
    }
    pub(crate) fn feedback_info(&self, key: &'static str, text: &str) {
        self.feedback_set(key, Tone::Info, text);
    }
    pub(crate) fn review_error(&self) {
        let Some((key, text)) = self.feedback.borrow().errors.first().cloned() else {
            return;
        };
        let msg: Vec<u16> = format!("{text}\n\nDismiss this message?\0")
            .encode_utf16()
            .collect();
        if unsafe {
            MessageBoxW(
                hwnd(&self.window.handle),
                msg.as_ptr(),
                windows::core::w!("Settings error").as_ptr(),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
            )
        } == IDYES
        {
            // A nested dialog loop can deliver a newer failure for the same operation.
            if self
                .feedback
                .borrow()
                .errors
                .first()
                .is_some_and(|(k, t)| *k == key && *t == text)
            {
                self.feedback_clear(key);
            }
            if !self.review_feedback.visible() {
                self.settings_button.set_focus();
            }
        }
    }
    pub(crate) fn contextual_help(&self, h: windows_sys::Win32::Foundation::HWND) {
        let text = if h == hwnd(&self.phrase_button.handle) {
            PHRASE_HELP
        } else if h == hwnd(&self.spoken_button.handle) {
            LANGUAGE_HELP
        } else {
            return;
        };
        self.feedback.borrow_mut().help = Some(text);
        self.render_feedback();
    }
    pub(crate) fn leave_contextual_help(&self) {
        if self.feedback.borrow_mut().help.take().is_some() {
            self.render_feedback();
        }
    }
}
