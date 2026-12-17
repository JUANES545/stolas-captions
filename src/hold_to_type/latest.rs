use super::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

pub const DEFAULT: &str = "Ctrl+Alt+V";
pub const FILE: &str = "paste-latest-shortcut.txt";

pub fn canonical(value: &str) -> Result<String> {
    Binding::parse(value)?.map_or_else(
        || Ok(String::new()),
        |b| Binding::shortcut_name(b.key, b.mods),
    )
}

#[derive(Default)]
pub struct Latest {
    paragraph: usize,
    words: Arc<String>,
    changed: Option<u64>,
    recent: VecDeque<(u64, usize, Option<Arc<String>>)>,
}
impl Latest {
    pub fn appended(&mut self, paragraph: usize, words: &str, confirmed: bool) {
        if !confirmed {
            return;
        }
        self.confirmed_at(paragraph, words, unsafe { GetTickCount64() });
    }
    fn confirmed_at(&mut self, paragraph: usize, words: &str, now: u64) {
        if words.trim().is_empty() {
            return;
        }
        // WM_HOTKEY carries the press time. Finals can arrive between that time and dispatch.
        self.recent
            .retain(|(ended, ..)| now.saturating_sub(*ended) < 250);
        if self.changed != Some(now) {
            self.recent.push_back((now, self.words.len(), None));
            self.changed = Some(now);
        }
        if self.paragraph != paragraph || self.words.is_empty() {
            // Within a paragraph a length is enough; retain its bytes only on a boundary.
            for (_, _, prior) in &mut self.recent {
                if prior.is_none() {
                    *prior = Some(self.words.clone());
                }
            }
            self.paragraph = paragraph;
            self.words = Arc::new(words.to_owned());
        } else {
            let out = Arc::make_mut(&mut self.words);
            out.push(' ');
            out.push_str(words);
        }
    }
    fn snapshot(&self, press: u64) -> Result<Arc<String>> {
        let prior = self.recent.iter().find(|(ended, ..)| *ended > press);
        let (words, len) = prior.map_or((&self.words, self.words.len()), |(_, len, previous)| {
            (previous.as_ref().unwrap_or(&self.words), *len)
        });
        ensure!(len != 0, "No confirmed paragraph yet.");
        Ok(if len == words.len() {
            words.clone()
        } else {
            Arc::new(words[..len].to_owned())
        })
    }
}

pub struct Listener {
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Listener {
    pub fn start(
        value: &str,
        latest: Arc<Mutex<Latest>>,
        report: impl Fn(String) + Send + 'static,
    ) -> Result<Option<Self>> {
        let Some(binding) = Binding::parse(value)? else {
            return Ok(None);
        };
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let (ready, rx) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("paste-latest".into())
            .spawn(move || {
                let run = || -> Result<()> {
                    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
                    let _com = Com;
                    use windows::{
                        Win32::UI::Accessibility::{CUIAutomation8, IUIAutomation2},
                        core::Interface,
                    };
                    let uia: IUIAutomation =
                        unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)? };
                    let limits: IUIAutomation2 = uia.cast()?;
                    unsafe {
                        limits.SetConnectionTimeout(500)?;
                        limits.SetTransactionTimeout(500)?;
                    }
                    let _hooks = Hooks::focus()?;
                    binding.register()?;
                    ready.send(Ok(()))?;
                    let mut last = None;
                    while !flag.load(Ordering::Acquire) {
                        let mut msg = MSG::default();
                        if unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } == 0 {
                            unsafe {
                                MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 50, QS_ALLINPUT)
                            };
                            continue;
                        }
                        if !binding.matches_message(&msg) {
                            unsafe { DispatchMessageW(&msg) };
                            continue;
                        }
                        if !distinct_tap(&mut last, msg.time) {
                            continue;
                        }
                        let insert = || -> Result<()> {
                            let now = unsafe { GetTickCount64() };
                            let age = (now as u32).wrapping_sub(msg.time);
                            ensure!(age < 250, "Paste shortcut expired. Press it again.");
                            ensure!(
                                !LAST_FOCUS_TIME
                                    .get()
                                    .is_some_and(|t| t >= now.saturating_sub(u64::from(age))),
                                "Focus changed. Nothing inserted."
                            );
                            let text = latest
                                .lock()
                                .expect("latest paragraph")
                                .snapshot(now.saturating_sub(u64::from(age)))?;
                            let epoch = FOCUS_EPOCH.get();
                            let valid = || {
                                // Deliver pending out-of-context focus hooks without consuming another hotkey.
                                unsafe {
                                    PeekMessageW(&mut MSG::default(), null_mut(), 0, 0, PM_NOREMOVE)
                                };
                                !flag.load(Ordering::Acquire) && FOCUS_EPOCH.get() == epoch
                            };
                            let mut dest = Destination::capture(&uia)?;
                            let until = std::time::Instant::now() + Duration::from_secs(3);
                            while [
                                binding.key as i32,
                                VK_CONTROL as i32,
                                VK_MENU as i32,
                                VK_SHIFT as i32,
                                VK_LWIN as i32,
                                VK_RWIN as i32,
                            ]
                            .iter()
                            .any(|k| unsafe { GetAsyncKeyState(*k) < 0 })
                            {
                                ensure!(
                                    valid() && std::time::Instant::now() < until,
                                    "Paste cancelled. Release the shortcut in the same editor."
                                );
                                thread::sleep(Duration::from_millis(8));
                            }
                            dest.insert_once(&uia, &text, valid)
                        };
                        report(match insert() {
                            Ok(()) => String::new(),
                            Err(e) => {
                                format!("Paste latest: {e} Check the editor before retrying.")
                            }
                        });
                    }
                    // Thread-owned hotkeys and hooks never outlive this listener.
                    unsafe { UnregisterHotKey(null_mut(), 1) };
                    Ok(())
                };
                if let Err(e) = run() {
                    let _ = ready.send(Err(e));
                }
            })?;
        let listener = Self {
            stop,
            thread: Some(thread),
        };
        rx.recv()??;
        Ok(Some(listener))
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshots_do_not_follow_future_finals_or_cross_paragraphs() {
        let mut text = Latest::default();
        assert!(text.snapshot(10).is_err());
        text.confirmed_at(1, "Café", 11);
        let first = text.snapshot(12).unwrap();
        text.confirmed_at(1, "mañana.", 13);
        text.appended(2, "unfinished draft", false);
        assert_eq!(first.as_str(), "Café");
        assert_eq!(text.snapshot(12).unwrap().as_str(), "Café");
        assert_eq!(text.snapshot(14).unwrap().as_str(), "Café mañana.");
        text.confirmed_at(2, " ", 15);
        assert_eq!(text.snapshot(16).unwrap().as_str(), "Café mañana.");
        text.confirmed_at(3, "Sí.", 17);
        assert_eq!(text.snapshot(18).unwrap().as_str(), "Sí.");
        assert_eq!(text.snapshot(16).unwrap().as_str(), "Café mañana.");
    }

    #[test]
    fn a_queued_press_before_clear_cannot_pick_up_the_replacement() {
        let mut text = Latest::default();
        text.confirmed_at(1, "Before", 100);
        text = Latest::default();
        text.confirmed_at(1, "After", 112);
        assert!(text.snapshot(108).is_err());
        assert_eq!(text.snapshot(113).unwrap().as_str(), "After");
    }
}
