#![windows_subsystem = "windows"]

mod audio;
mod engine;
mod targets;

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
use targets::Target;
use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_COPY};

struct Session {
    stop: Arc<AtomicBool>,
    updates: mpsc::Receiver<Update>,
}

#[derive(Default, NwgUi)]
pub struct App {
    #[nwg_control(size: (700, 541), center: true, title: "Window Transcriber", flags: "WINDOW|VISIBLE|MINIMIZE_BOX")]
    #[nwg_events(OnWindowClose: [App::close(SELF, EVT_DATA)])]
    window: nwg::Window,
    #[nwg_control(text: "Window to transcribe", position: (16, 14), size: (650, 22))]
    title: nwg::Label,
    #[nwg_control(position: (16, 40), size: (560, 118))]
    #[nwg_events(OnListBoxSelect: [App::selection])]
    targets: nwg::ListBox<Target>,
    #[nwg_control(text: "Refresh", position: (585, 40), size: (96, 27))]
    #[nwg_events(OnButtonClick: [App::refresh])]
    refresh_button: nwg::Button,
    #[nwg_control(text: "Captures this app and its child processes. In Chrome, this can include other tabs and windows.", position: (16, 164), size: (666, 38))]
    scope: nwg::Label,
    #[nwg_control(text: "", position: (16, 186), size: (665, 17))]
    backend: nwg::Label,
    #[nwg_control(text: "Start", position: (16, 204), size: (80, 28), enabled: false)]
    #[nwg_events(OnButtonClick: [App::start])]
    start_button: nwg::Button,
    #[nwg_control(text: "Stop", position: (104, 204), size: (80, 28), enabled: false)]
    #[nwg_events(OnButtonClick: [App::stop])]
    stop_button: nwg::Button,
    #[nwg_control(position: (197, 204), size: (484, 38))]
    status: nwg::Label,
    #[nwg_control(text: "Transcript (English / Spanish, automatic)", position: (16, 246), size: (650, 20))]
    transcript_label: nwg::Label,
    #[nwg_control(position: (16, 270), size: (665, 145), readonly: true, flags: "VISIBLE|VSCROLL|TAB_STOP")]
    text: nwg::TextBox,
    #[nwg_control(text: "Live draft (may change)", position: (16, 423), size: (665, 20))]
    draft_label: nwg::Label,
    #[nwg_control(position: (16, 446), size: (665, 40), readonly: true)]
    draft: nwg::TextBox,
    #[nwg_control(text: "Copy selection", position: (16, 496), size: (128, 30))]
    #[nwg_events(OnButtonClick: [App::copy_selection])]
    copy_button: nwg::Button,
    #[nwg_control(text: "Copy all confirmed", position: (153, 496), size: (160, 30))]
    #[nwg_events(OnButtonClick: [App::copy_all])]
    all_button: nwg::Button,
    #[nwg_control(parent: window)]
    #[nwg_events(OnNotice: [App::receive])]
    notice: nwg::Notice,
    active: RefCell<Option<Session>>,
    closing: Cell<bool>,
}

impl App {
    fn refresh(&self) {
        match targets::list() {
            Ok(items) => {
                let count = items.len();
                if count == 0 {
                    self.status
                        .set_text("No windows found. Open an app and refresh.");
                } else {
                    self.status.set_text(&format!(
                        "Available windows: {count}. Select one, then press Start."
                    ));
                }
                self.targets.set_collection(items);
                self.targets.set_selection(None);
            }
            Err(e) => {
                self.targets.set_collection(Vec::new());
                self.status.set_text(&e.to_string());
            }
        }
        self.selection();
    }

    fn selection(&self) {
        self.start_button
            .set_enabled(self.targets.selection().is_some() && self.active.borrow().is_none());
    }

    fn start(&self) {
        if self.active.borrow().is_some() {
            return;
        }
        let Some(target) = self
            .targets
            .selection()
            .and_then(|i| self.targets.collection().get(i).cloned())
        else {
            return;
        };
        let (send, updates) = mpsc::channel();
        let notice = self.notice.sender();
        let stop = Arc::new(AtomicBool::new(false));
        self.active.replace(Some(Session {
            stop: stop.clone(),
            updates,
        }));
        self.start_button.set_enabled(false);
        self.stop_button.set_enabled(true);
        self.targets.set_enabled(false);
        self.refresh_button.set_enabled(false);
        self.status.set_text("Opening app audio...");
        thread::spawn(move || {
            let emit = |event| {
                if send.send(event).is_ok() {
                    notice.notice();
                }
            };
            let result = audio::run(target, stop, &emit);
            emit(Update::Done(result));
        });
    }

    fn stop(&self) {
        if let Some(s) = &*self.active.borrow() {
            s.stop.store(true, Ordering::Release);
            self.stop_button.set_enabled(false);
            self.status
                .set_text("Stopping capture and finishing buffered speech...");
        }
    }

    fn receive(&self) {
        loop {
            let event = self
                .active
                .borrow()
                .as_ref()
                .and_then(|s| s.updates.try_recv().ok());
            match event {
                Some(Update::Backend(name)) => self.backend.set_text(&name),
                Some(Update::Language(name)) => self
                    .transcript_label
                    .set_text(&format!("Transcript ({name}, auto-detected)")),
                Some(Update::Ready) => {
                    self.transcript_label
                        .set_text("Transcript (English / Spanish, automatic)");
                    self.text.clear();
                    self.draft.clear();
                    if self.stop_button.enabled() {
                        self.status
                            .set_text("Waiting for audio from the selected app...");
                    }
                }
                Some(Update::Activity(message)) => {
                    if self.stop_button.enabled() {
                        self.status.set_text(message);
                    }
                }
                Some(Update::Draft(line)) => {
                    self.draft.set_text(&line);
                }
                Some(Update::Text(line, paragraph)) => {
                    self.draft.clear();
                    let selection = self.text.selection();
                    let sep = if self.text.text().is_empty() {
                        ""
                    } else if paragraph {
                        "\n\n"
                    } else {
                        " "
                    };
                    self.text.append(&format!("{sep}{line}"));
                    self.text.set_selection(selection);
                    if self.stop_button.enabled() {
                        self.status
                            .set_text("Transcript updated. Listening for more audio...");
                    }
                }
                Some(Update::Done(result)) => {
                    self.draft.clear();
                    self.active.take();
                    self.targets.set_enabled(true);
                    self.refresh_button.set_enabled(true);
                    self.stop_button.set_enabled(false);
                    self.selection();
                    match result {
                        Ok(()) => self
                            .status
                            .set_text("Stopped. You can still copy the transcript."),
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
        let previous = self.text.selection();
        self.text.set_selection(0..u32::MAX);
        self.copy_selection();
        self.text.set_selection(previous);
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

fn launch() -> anyhow::Result<()> {
    nwg::init()?;
    nwg::Font::set_global_family("Segoe UI")?;
    let app = App::build_ui(Default::default())?;
    app.refresh();
    nwg::dispatch_thread_events();
    Ok(())
}
