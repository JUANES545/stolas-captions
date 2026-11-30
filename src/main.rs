#![windows_subsystem = "windows"]

mod appearance;
mod audio;
mod engine;
mod hold_to_type;
mod picker;
mod preview;
mod targets;
mod transcript_view;

use audio::Update;
use native_windows_derive::NwgUi;
use native_windows_gui as nwg;
use nwg::NativeUi;
use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};
use targets::AudioSource;
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

struct Session {
    stop: Arc<AtomicBool>,
    updates: mpsc::Receiver<Update>,
    shortcut_only: bool,
}

#[derive(Default, NwgUi)]
pub struct App {
    #[nwg_control(size: (1020, 660), center: true, title: "Window Transcriber", flags: "MAIN_WINDOW")]
    #[nwg_events(OnWindowClose: [App::close(SELF, EVT_DATA)])]
    window: nwg::Window,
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
    #[nwg_control(text: "Hold to type")]
    hold_label: nwg::Label,
    #[nwg_control(position: (16, 561), size: (160, 26), readonly: true, placeholder_text: Some("Press shortcut"))]
    shortcut: nwg::TextInput,
    #[nwg_control(text: "Change", position: (185, 560), size: (120, 28))]
    #[nwg_events(OnButtonClick: [App::edit_or_save])]
    save_button: nwg::Button,
    #[nwg_control(text:"Cancel")]
    #[nwg_events(OnButtonClick:[App::cancel_edit])]
    cancel: nwg::Button,
    #[nwg_control(text: "Arm && listen", position: (314, 560), size: (140, 28), enabled: false)]
    #[nwg_events(OnButtonClick: [App::toggle_arm])]
    arm_button: nwg::Button,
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
    #[nwg_control(text: "")]
    draft_hint: nwg::Label,
    #[nwg_control(parent: window)]
    #[nwg_events(OnNotice: [App::receive])]
    notice: nwg::Notice,
    active: RefCell<Option<Session>>,
    controller: RefCell<Option<hold_to_type::Controller>>,
    armed: Cell<bool>,
    closing: Cell<bool>,
    showing_backlog: Cell<bool>,
    display_failed: Cell<bool>,
    appearance: appearance::Appearance,
    picker: picker::Picker,
    editing: Cell<bool>,
}

impl App {
    fn cards(&self) -> [&nwg::Button; 3] {
        [&self.card0, &self.card1, &self.card2]
    }
    fn open_picker(&self) {
        self.picker.show(self)
    }
    fn back(&self) {
        self.picker.close(self)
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
    fn edit_or_save(&self) {
        if self.editing.get() {
            self.save_shortcut();
            return;
        }
        self.editing.set(true);
        self.save_button.set_text("Save");
        self.arm_button.set_enabled(false);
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
        match hold_to_type::Controller::open() {
            Ok(controller) => {
                self.shortcut.set_text(&controller.binding());
                self.controller.replace(Some(controller));
            }
            Err(e) => {
                self.delivery_status
                    .set_text(&format!("Shortcut unavailable: {e:#}"));
                self.shortcut.set_enabled(false);
                self.save_button.set_enabled(false);
            }
        }
    }

    fn save_shortcut(&self) {
        if let Some(ctrl) = self.controller.borrow().as_ref() {
            match ctrl.configure(self.shortcut.text().trim()) {
                Ok(()) => {
                    self.shortcut.set_text(&ctrl.binding());
                    self.finish_edit(true);
                    self.save_button.set_focus();
                }
                Err(e) => {
                    self.shortcut.set_text(&ctrl.binding());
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
            self.arm_button.set_text("Arm && listen");
            self.shortcut.set_enabled(true);
            self.save_button.set_enabled(true);
            if self.active.borrow().is_some() {
                self.source_badge("Listening");
            }
        }
    }

    fn toggle_arm(&self) {
        if self.armed.get() {
            self.disarm();
            let shortcut_only = self
                .active
                .borrow()
                .as_ref()
                .is_some_and(|s| s.shortcut_only);
            if shortcut_only {
                self.stop();
            }
            return;
        }
        if self.selected_source().is_none() {
            return;
        }
        {
            let controller = self.controller.borrow();
            let Some(ctrl) = controller.as_ref() else {
                return;
            };
            if self.shortcut.text() != ctrl.binding() {
                self.delivery_status.set_text(
                    "Save the new shortcut first, or press Esc in the field to restore it.",
                );
                return;
            }
            if let Err(e) = ctrl.arm(true) {
                self.delivery_status
                    .set_text(&format!("Cannot arm shortcut: {e:#}"));
                return;
            }
            self.shortcut.set_text(&ctrl.binding());
            self.delivery_status
                .set_text("Armed · Hold in a text field");
        }
        self.armed.set(true);
        self.arm_button.set_text("Disarm");
        self.shortcut.set_enabled(false);
        self.save_button.set_enabled(false);
        if self.active.borrow().is_none() {
            self.begin(true);
        } else {
            self.source_badge("Listening");
        }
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
        let scope = if self.is_entire_pc() {
            "Entire PC audio"
        } else {
            "Window audio"
        };
        let shortcut = if self.armed.get() {
            " · Shortcut armed"
        } else {
            ""
        };
        self.source_state
            .set_text(&format!("{state} · {scope}{shortcut}"));
    }

    fn selection(&self) {
        let available = self.picker.selected.borrow().is_some();
        self.start_button
            .set_enabled(available && self.active.borrow().is_none());
        self.arm_button
            .set_enabled(available && !self.editing.get() && self.controller.borrow().is_some());
        if self.active.borrow().is_none() {
            self.source_badge("Idle");
        }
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
        self.active.replace(Some(Session {
            stop: stop.clone(),
            updates,
            shortcut_only,
        }));
        self.start_button.set_enabled(false);
        self.stop_button.set_enabled(true);
        self.targets.set_enabled(false);
        self.entire_pc.set_enabled(false);
        self.refresh_button.set_enabled(false);
        self.status.set_text(if self.is_entire_pc() {
            "Opening entire PC audio..."
        } else {
            "Opening app audio..."
        });
        self.source_badge("Starting");
        let source = self
            .controller
            .borrow()
            .as_ref()
            .map(|c| c.source())
            .unwrap_or_default();
        thread::spawn(move || {
            let emit = |event| {
                if send.send(event).is_ok() {
                    notice.notice();
                }
            };
            let result = audio::run(target, stop, source, &emit);
            emit(Update::Done(result));
        });
    }

    fn stop(&self) {
        self.disarm();
        self.arm_button.set_enabled(false);
        if let Some(s) = &*self.active.borrow() {
            s.stop.store(true, Ordering::Release);
            self.stop_button.set_enabled(false);
            self.source_badge("Finishing");
            self.status
                .set_text("Stopping capture and finishing buffered speech...");
        }
    }

    fn receive(&self) {
        let mut next = None;
        loop {
            let pop = || {
                self.active
                    .borrow()
                    .as_ref()
                    .and_then(|s| s.updates.try_recv().ok())
            };
            let event = next.take().or_else(pop);
            match event {
                Some(Update::Delivery(message)) => self.delivery_status.set_text(&message),
                Some(Update::Backend(name)) => self.backend.set_text(&format!("Local · {name}")),
                Some(Update::Language(name)) => self
                    .transcript_label
                    .set_text(&format!("Transcript · {name}")),
                Some(Update::Ready) => {
                    self.display_failed.set(false);
                    self.transcript_label.set_text("Transcript");
                    self.text.clear();
                    self.draft.clear();
                    if self.stop_button.enabled() {
                        self.source_badge("Listening");
                        self.status.set_text(if self.is_entire_pc() {
                            "Waiting for playback…"
                        } else {
                            "Waiting for playback…"
                        });
                    }
                }
                Some(Update::Backlog(message)) => {
                    self.showing_backlog.set(!message.is_empty());
                    if self.stop_button.enabled() {
                        self.status.set_text(if message.is_empty() {
                            "Caught up. Listening for more audio..."
                        } else {
                            message
                        });
                    }
                }
                Some(Update::Activity(message)) => {
                    if self.stop_button.enabled() && !self.showing_backlog.get() {
                        self.status.set_text(message);
                    }
                }
                Some(Update::Draft(mut line)) => {
                    // A burst of tentative guesses needs only one paint. Never
                    // cross an activity, language, final, error or stop event.
                    loop {
                        match pop() {
                            Some(Update::Draft(newer)) => line = newer,
                            other => {
                                next = other;
                                break;
                            }
                        }
                    }
                    self.draft.set_text(&line);
                }
                Some(Update::Text(line, paragraph)) => {
                    self.draft.clear();
                    if self.display_failed.get() {
                        continue;
                    }
                    if !transcript_view::append(&self.text, &line, paragraph) {
                        self.display_failed.set(true);
                        self.stop();
                        self.status
                            .set_text("Transcript field is full. Capture is stopping.");
                        continue;
                    }
                    if self.stop_button.enabled() && !self.showing_backlog.get() {
                        self.status.set_text("");
                    }
                }
                Some(Update::Done(result)) => {
                    self.showing_backlog.set(false);
                    self.disarm();
                    self.draft.clear();
                    self.active.take();
                    self.entire_pc.set_enabled(true);
                    self.targets.set_enabled(true);
                    self.refresh_button.set_enabled(!self.is_entire_pc());
                    self.stop_button.set_enabled(false);
                    self.selection();
                    match result {
                        Ok(()) if self.display_failed.get() => self.status.set_text("Stopped: the last text did not fit. Copy the transcript before restarting."),
                        Ok(()) => self
                            .status
                            .set_text("Stopped"),
                        Err(e) => {
                            self.status.set_text("Capture stopped.");
                            if !self.closing.get() {
                                nwg::modal_error_message(
                                    &self.window,
                                    "Cannot continue",
                                    &format!("{e:#}"),
                                );
                            }
                        }
                    }
                    if self.closing.get() {
                        nwg::stop_thread_dispatch();
                    }
                }
                None => break,
            }
        }
    }

    fn copy_selection(&self) {
        if let Some(hwnd) = self.text.handle.hwnd() {
            unsafe {
                SendMessageW(hwnd.cast(), WM_COPY, 0, 0);
            }
        }
    }

    fn copy_all(&self) {
        transcript_view::copy_all(&self.text);
    }

    fn close(&self, event: &nwg::EventData) {
        if self.active.borrow().is_some() {
            if let nwg::EventData::OnWindowClose(data) = event {
                data.close(false);
            }
            self.closing.set(true);
            self.stop();
        } else {
            nwg::stop_thread_dispatch();
        }
    }
}

fn main() {
    if let Err(e) = launch() {
        nwg::error_message("Cannot open Window Transcriber", &format!("{e:#}"));
    }
}

#[cfg(test)]
mod backlog_ui_tests {
    use super::*;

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
        assert!(!transcript_view::append(&app.text, "second", false));
        assert_eq!(app.text.text(), "First");
    }

    #[test]
    #[ignore = "opens only a synthetic app window; no audio or registered shortcuts"]
    fn backlog_notice_survives_transcript_updates_then_recovers() {
        nwg::init().unwrap();
        let app = App::build_ui(Default::default()).unwrap();
        let (send, updates) = mpsc::channel();
        app.active.replace(Some(Session {
            stop: Arc::new(AtomicBool::new(false)),
            updates,
            shortcut_only: false,
        }));
        app.stop_button.set_enabled(true);
        send.send(Update::Backlog("Catching up.")).unwrap();
        send.send(Update::Text("Primera frase.".into(), false))
            .unwrap();
        send.send(Update::Activity("Listening")).unwrap();
        app.receive();
        assert_eq!(app.status.text(), "Catching up.");
        assert_eq!(app.text.text(), "Primera frase.");
        send.send(Update::Backlog("")).unwrap();
        app.receive();
        assert!(app.status.text().starts_with("Caught up."));
        send.send(Update::Text("Second sentence.".into(), false))
            .unwrap();
        send.send(Update::Done(Ok(()))).unwrap();
        app.receive();
        assert_eq!(app.text.text(), "Primera frase. Second sentence.");
        assert!(app.status.text().starts_with("Stopped"));
    }
}

fn launch() -> anyhow::Result<()> {
    unsafe {
        windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    nwg::init()?;
    nwg::Font::set_global_family("Segoe UI")?;
    let app = std::rc::Rc::new(App::build_ui(Default::default())?);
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
    app.status.set_text("Choose an audio source.");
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
    for label in [
        &app.title.handle,
        &app.scope.handle,
        &app.backend.handle,
        &app.status.handle,
        &app.transcript_label.handle,
        &app.draft_label.handle,
        &app.draft_hint.handle,
        &app.hold_label.handle,
        &app.delivery_status.handle,
        &app.source_state.handle,
        &app.picker_title.handle,
        &app.picker_note.handle,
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
        &app.arm_button.handle,
        &app.save_button.handle,
        &app.smaller_button.handle,
        &app.larger_button.handle,
        &app.panel_button.handle,
        &app.entire_pc.handle,
        &app.targets.handle,
        &app.card0.handle,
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
            move |h, m, w, _| {
                let a = weak.upgrade()?;
                if a.picker.open.get() && m == WM_GETDLGCODE && w == VK_ESCAPE as usize {
                    return Some(4);
                }
                if a.picker.open.get() && m == WM_KEYDOWN && w == VK_ESCAPE as usize {
                    a.back();
                    return Some(0);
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
        buttons.push(nwg::bind_raw_event_handler(h, 0x10006, |h, msg, _, _| {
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
        })?);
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
    app.window.set_visible(true);
    nwg::dispatch_thread_events();
    for handler in buttons {
        nwg::unbind_raw_event_handler(&handler)?;
    }
    nwg::unbind_raw_event_handler(&root_handler)?;
    nwg::unbind_raw_event_handler(&recorder)?;
    Ok(())
}
