use crate::{
    App,
    appearance::hwnd,
    hold_to_type::{self, RecoveryHead, Source},
};
use anyhow::{Result, ensure};
use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};

pub(crate) enum Action {
    Append,
    Discard,
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExitState {
    #[default]
    Open,
    Reviewing,
    Approved,
}

impl App {
    pub(crate) fn sync_recovery(&self, source: &Source) {
        let next = source.recovery_head();
        let previous = self.recovered.borrow().as_ref().map(|(_, head)| *head);
        if previous == next {
            return;
        }
        self.recovered
            .replace(next.map(|head| (source.clone(), head)));
        if let Some(head) = next {
            self.recover_button
                .set_text(&format!("Review dictation ({})", head.count));
            if previous.is_none_or(|old| head.count > old.count) {
                self.recovery_warning(head.warning());
            }
        }

        self.appearance.layout(self); // Keep hidden recovery controls disabled for stale UIA references.
    }

    pub(crate) fn recovery_warning(&self, message: &str) {
        self.delivery_status.set_text(message);
        self.feedback_error("recovery", message);
        if !self.settings_open.get() {
            self.status.set_text(message);
        }
    }

    pub(crate) fn recover_text(&self) {
        if !self.recover_button.visible() || !self.recover_button.enabled() {
            return;
        }
        let Some((source, head)) = self.recovered.borrow().clone() else {
            return;
        };
        // The popup pumps messages. Clear or navigation can invalidate an open action.
        let boundary = self
            .transcript_boundary
            .load(std::sync::atomic::Ordering::Acquire);
        match self.recovery_menu(head.kind) {
            Ok(Some(action))
                if self.exit_state.get() == ExitState::Open
                    && self.recover_button.visible()
                    && boundary
                        == self
                            .transcript_boundary
                            .load(std::sync::atomic::Ordering::Acquire) =>
            {
                self.review_fragment(&source, head, action)
            }
            Ok(_) => (),
            Err(_) => self.feedback_error(
                "recovery",
                "Could not open recovery actions. Fragment kept.",
            ),
        }
    }

    fn recovery_menu(&self, kind: hold_to_type::RecoveryKind) -> Result<Option<Action>> {
        let mut rect = RECT::default();
        unsafe {
            ensure!(GetWindowRect(hwnd(&self.recover_button.handle), &mut rect) != 0);
            let menu = CreatePopupMenu();
            ensure!(!menu.is_null());
            let result = (|| {
                let (hint, add) = match kind {
                    hold_to_type::RecoveryKind::NotSent => {
                        ("Final text was not sent", "&Add to Transcript")
                    }
                    hold_to_type::RecoveryKind::Unconfirmed => {
                        ("Text may already be in the editor", "&Add to Transcript")
                    }
                    hold_to_type::RecoveryKind::PartialDraft => (
                        "Only a partial draft; check the editor",
                        "&Add partial draft to Transcript",
                    ),
                };
                let hint: Vec<_> = hint.encode_utf16().chain([0]).collect();
                ensure!(AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, hint.as_ptr()) != 0);
                ensure!(AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null()) != 0);
                for (id, label) in [(1, add), (2, "&Discard fragment")] {
                    let label: Vec<_> = label.encode_utf16().chain([0]).collect();
                    ensure!(AppendMenuW(menu, MF_STRING, id, label.as_ptr()) != 0);
                }
                Ok(
                    match TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_NONOTIFY,
                        rect.left,
                        rect.bottom,
                        0,
                        hwnd(&self.window.handle),
                        std::ptr::null(),
                    ) {
                        1 => Some(Action::Append),
                        2 => Some(Action::Discard),
                        _ => None,
                    },
                )
            })();
            DestroyMenu(menu);
            result
        }
    }

    pub(crate) fn review_fragment(&self, source: &Source, head: RecoveryHead, action: Action) {
        match source.resolve_recovery(head.id, |words| match action {
            Action::Append if head.kind == hold_to_type::RecoveryKind::PartialDraft => {
                self.append_confirmed(&format!("Partial draft: {words}"), true)
            }
            Action::Append => self.append_confirmed(words, true),
            Action::Discard => true,
        }) {
            None => (),
            Some(false) => self.feedback_error(
                "recovery",
                "Transcript is full. Fragment kept. Clear space and try again.",
            ),
            Some(true) => {
                let focus = self.recover_button.focus();
                self.sync_recovery(source);
                if focus && !self.recover_button.enabled() && self.spoken_button.visible() {
                    self.spoken_button.set_focus();
                }
                self.sync_transcript_actions();
                let message = match action {
                    Action::Append if head.kind == hold_to_type::RecoveryKind::PartialDraft => {
                        "Partial draft added to Transcript. The editor was not changed."
                    }
                    Action::Append => "Added to Transcript. The editor was not changed.",
                    Action::Discard => "Fragment discarded. The editor was not changed.",
                };
                self.feedback_success("recovery", message);
                if matches!(
                    self.delivery_status.text().as_str(),
                    hold_to_type::UNCERTAIN
                        | hold_to_type::RECOVERY_FULL
                        | hold_to_type::PARTIAL
                        | hold_to_type::UNSENT
                ) {
                    self.delivery_status
                        .set_text(source.recovery_head().map_or(message, |h| h.warning()));
                }
            }
        }
    }

    pub(crate) fn confirm_recovery_exit(&self) -> bool {
        self.exit_state.set(ExitState::Reviewing);
        let armed = self.armed.get();
        let stopping = self.active.borrow().is_some() && !self.stop_button.enabled();
        self.disarm(); // No receipt can arrive after this worker has joined.
        let source = self.controller.borrow().as_ref().map(|c| c.source());
        if let Some(source) = source {
            self.sync_recovery(&source);
            if let Some(head) = source.recovery_head() {
                let pending = if head.count == 1 {
                    "1 pending dictation fragment".into()
                } else {
                    format!("{} pending dictation fragments", head.count)
                };
                let prompt: Vec<_> = format!("Discard {pending} and exit?\n\nChoose No to keep pending dictation in this session.").encode_utf16().chain([0]).collect();
                if unsafe {
                    MessageBoxW(
                        hwnd(&self.window.handle),
                        prompt.as_ptr(),
                        windows::core::w!("Pending dictation").as_ptr(),
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
                    )
                } != IDYES
                {
                    self.exit_state.set(ExitState::Open);
                    if armed || (stopping && self.active.borrow().is_none()) {
                        self.register_shortcut();
                    }
                    self.feedback_error("recovery", head.warning());
                    return false;
                }
            }
        }
        self.exit_state.set(ExitState::Approved);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backlog_ui_tests::private_desktop,
        nwg::{self, NativeUi},
    };
    use windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT;

    #[test]
    #[ignore = "requires tools/private_recovery.py, a disposable profile and a non-input desktop"]
    fn private_recovery_settings() -> Result<()> {
        use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
        let expected = std::env::var("STOLAS_RECOVERY_DESKTOP")?;
        let profile = std::env::var("STOLAS_RECOVERY_PROFILE")?;
        ensure!(
            expected.starts_with("StolasRecovery") && std::env::var("LOCALAPPDATA")? == profile
        );
        ensure!(
            std::fs::read(
                std::path::Path::new(&profile)
                    .join("StolasCaptions")
                    .join("hold-shortcut.txt")
            )?
            .is_empty()
        );
        unsafe {
            let mut name = [0u16; 128];
            let mut bytes = 0;
            ensure!(
                GetUserObjectInformationW(
                    GetThreadDesktop(GetCurrentThreadId()),
                    UOI_NAME,
                    name.as_mut_ptr().cast(),
                    256,
                    &mut bytes
                ) != 0
                    && String::from_utf16_lossy(&name[..(bytes as usize / 2) - 1]) == expected
            );
        }
        crate::launch_with(|app| {
            assert!(!app.armed.get() && app.active.borrow().is_none());
            let controller = app.controller.borrow();
            let controller = controller.as_ref().unwrap();
            let source = controller.source();
            controller
                .fixture_deferred_until_disarm("Synthetic fragment A")
                .unwrap();
            app.armed.set(true); // Synthetic worker only; no hotkey registered.
            source.fixture_uncertain("Synthetic fragment B");
            assert!(
                source.recovery_head().is_none(),
                "Later failure overtook buffered final"
            );
            app.settings_toggle();
            app.receive();
        })
    }

    #[test]
    fn recovery_keeps_full_transcript_and_replays_each_id_once() {
        private_desktop();
        nwg::init().unwrap();
        let app = App::build_ui(Default::default()).unwrap();
        let source = Source::default();
        app.settings_open.set(true);
        app.text.set_text("Existing transcript.");
        unsafe {
            ShowWindow(hwnd(&app.window.handle), SW_SHOWNOACTIVATE);
            SendMessageW(hwnd(&app.text.handle), EM_SETLIMITTEXT, 20, 0);
        }
        source.fixture_uncertain("A");
        source.fixture_uncertain("B");
        app.receive_shortcut(&source, || panic!("recovery started capture"));
        let a = source.recovery_head().unwrap();
        assert!(app.recover_button.visible() && app.recover_button.text().contains("(2)"));
        app.review_fragment(&source, a, Action::Append);
        assert!(app.settings_status.text().contains("Transcript is full"));
        assert_eq!(app.text.text(), "Existing transcript.");
        app.clear_transcript();
        assert_eq!(source.recovery_head().unwrap().id, a.id);
        assert_eq!(app.text.text(), "");
        app.review_fragment(&source, a, Action::Append);
        app.review_fragment(&source, a, Action::Append);
        assert_eq!(app.text.text(), "A");
        assert!(app.recover_button.text().contains("(1)"));
        app.review_fragment(&source, source.recovery_head().unwrap(), Action::Append);
        assert_eq!(app.text.text(), "A\r\n\r\nB");
        assert!(!app.recover_button.visible() && !app.recover_button.enabled());
        source.fixture_uncertain("Discard me");
        app.receive_shortcut(&source, || panic!("recovery started capture"));
        app.review_fragment(&source, source.recovery_head().unwrap(), Action::Discard);
        assert_eq!(app.text.text(), "A\r\n\r\nB");
        assert!(source.recovery_head().is_none());
        source.fixture_partial_draft();
        app.receive_shortcut(&source, || panic!("partial draft started capture"));
        app.shortcut_status("Dictation cancelled before delivery.");
        assert_eq!(app.delivery_status.text(), hold_to_type::PARTIAL);
        assert!(app.settings_status.text().contains("partial draft"));
        app.clear_transcript();
        app.review_fragment(&source, source.recovery_head().unwrap(), Action::Append);
        assert_eq!(app.text.text(), "Partial draft: draft");
        app.shortcut_status(hold_to_type::DRAFT_STOPPED);
        app.shortcut_status("Shortcut disarmed before delivery.");
        assert_eq!(app.delivery_status.text(), hold_to_type::DRAFT_STOPPED);
    }
}
