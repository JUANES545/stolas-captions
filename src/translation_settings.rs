use crate::{
    App,
    engine::Language,
    floating_captions::TranslationPosition,
    translation::{Worker, pair},
};
use anyhow::{Context, Result};

impl App {
    pub(crate) fn clear_pair(&self) {
        self.translation_worker.take();
        self.clear_caption_text();
    }

    pub(crate) fn clear_caption_text(&self) {
        if let Some(worker) = self.translation_worker.borrow().as_ref() {
            worker.discard_pending();
        }
        self.caption_draft.take();
        self.caption_final.take();
        self.floating.clear();
    }

    fn translation_position(&self) {
        self.floating
            .set_translation_position(self.translation_on.get().then(|| {
                if self.translation_above.get() {
                    TranslationPosition::Above
                } else {
                    TranslationPosition::Below
                }
            }));
    }
    pub(crate) fn switch_position(&self) {
        if !self.translation_on.get() {
            return;
        }
        let above = !self.translation_above.get();
        self.translation_above.set(above);
        self.translate_position
            .set_text(if above { "Above" } else { "Below" });
        self.translation_position();
    }
    pub(crate) fn toggle_translation(&self) {
        let on = !self.translation_on.get();
        self.translation_on.set(on);
        self.translate.set_text(if on {
            "Translation: on"
        } else {
            "Translation: off"
        });
        self.translation_position();
        if on {
            self.feedback_clear("translation");
        }
        self.retranslate();
        self.appearance.layout(self);
    }
    pub(crate) fn switch_target(&self) {
        if !self.translation_on.get() {
            return;
        }
        let en = !self.target_en.get();
        self.target_en.set(en);
        self.translate_target
            .set_text(if en { "Target: EN" } else { "Target: ES" });
        self.retranslate();
    }
    fn retranslate(&self) {
        self.translation_worker.take();
        let revision = self.floating.invalidate_translation();
        self.translate_current(revision);
    }
    pub(crate) fn translate_current(&self, revision: u64) {
        if !self.translation_on.get() {
            return;
        }
        let draft = self.caption_draft.borrow();
        let confirmed = self.caption_final.borrow();
        let Some((language, text)) = draft.as_ref().or(confirmed.as_ref()) else {
            return;
        };
        let target = if self.target_en.get() {
            Language::English
        } else {
            Language::Spanish
        };
        let Some(direction) = pair(*language, target) else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        let result = (|| -> Result<()> {
            let mut slot = self.translation_worker.borrow_mut();
            if slot.is_none() {
                let exe = std::env::current_exe()?;
                let dir = exe
                    .parent()
                    .context("Application directory unavailable")?
                    .join("translation");
                let notice = self.notice.sender();
                *slot = Some(Worker::new(dir, direction, move || notice.notice())?);
            }
            slot.as_ref().unwrap().submit(revision, text);
            Ok(())
        })();
        if let Err(e) = result {
            self.translation_error(e);
        }
    }
    fn translation_error(&self, err: anyhow::Error) {
        let restore_focus = self.translate_target.focus() || self.translate_position.focus();
        self.translation_worker.take();
        self.translation_on.set(false);
        self.translate.set_text("Translation: off");
        self.translation_position();
        let message = format!("Translation off: {err:#}");
        self.feedback_error("translation", &message);
        self.status.set_text(&message);
        self.appearance.layout(self);
        if restore_focus {
            self.translate.set_focus();
        }
    }
    pub(crate) fn receive_translation(&self) {
        loop {
            let item = self
                .translation_worker
                .borrow()
                .as_ref()
                .and_then(|w| w.results.try_recv().ok());
            match item {
                Some((revision, Ok(text))) => {
                    self.floating.apply_translation(revision, &text);
                }
                Some((_, Err(err))) => self.translation_error(err),
                None => break,
            }
        }
    }
}
