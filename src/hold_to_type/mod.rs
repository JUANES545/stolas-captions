mod destination;
mod indicator;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, anyhow, bail, ensure};
use destination::Destination;
use indicator::{Indicator, Phase};
use std::{
    cell::Cell,
    collections::VecDeque,
    fs,
    path::PathBuf,
    ptr::null_mut,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use windows::Win32::{
    System::Com::*,
    UI::Accessibility::{CUIAutomation, IUIAutomation},
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const FRAME: u64 = 625; // 100 ns units per 16 kHz sample
const SECOND: u64 = 10_000_000;
const DEFAULT_SHORTCUT: &str = "Ctrl+Shift+-";

fn clock() -> u64 {
    let (mut ticks, mut freq) = (0, 0);
    unsafe {
        QueryPerformanceCounter(&mut ticks);
        QueryPerformanceFrequency(&mut freq);
    }
    (ticks as u128 * SECOND as u128 / freq as u128) as u64
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Binding {
    mods: u32,
    key: u32,
}

impl Binding {
    fn checked(key: u32, mods: u32) -> Result<Self> {
        let alnum = (0x30..=0x39).contains(&key) || (0x41..=0x5a).contains(&key);
        let function = key >= VK_F1 as u32 && key <= VK_F11 as u32;
        let bare = key == VK_F8 as u32 || (VK_F13 as u32..=VK_F24 as u32).contains(&key);
        ensure!(
            if mods == 0 {
                bare
            } else {
                (alnum || function || key == VK_OEM_MINUS as u32)
                    && mods & (MOD_CONTROL | MOD_ALT) != 0
                    && mods & !(MOD_CONTROL | MOD_ALT | MOD_SHIFT) == 0
            },
            "Use Ctrl or Alt with a letter, digit, hyphen or F1–F11; Shift is optional. F8 or F13–F24 can be used alone."
        );
        ensure!(
            !(key == VK_F4 as u32 && (mods & MOD_ALT != 0 || mods == MOD_CONTROL)),
            "Choose a shortcut other than Close."
        );
        Ok(Self { key, mods })
    }

    fn parse(s: &str) -> Result<Option<Self>> {
        if s.trim().is_empty() {
            return Ok(None);
        }
        let err = "Invalid shortcut. Press the combination again.";
        let mut parts = s
            .split('+')
            .map(|s| s.trim().to_ascii_lowercase())
            .collect::<Vec<_>>();
        let name = parts.pop().context(err)?;
        let key = match name.as_bytes() {
            b"-" => VK_OEM_MINUS as u32,
            [ch] if ch.is_ascii_alphanumeric() => ch.to_ascii_uppercase() as u32,
            _ => {
                VK_F1 as u32
                    + name
                        .strip_prefix('f')
                        .and_then(|n| n.parse::<u32>().ok())
                        .filter(|n| (1..=24).contains(n))
                        .context(err)?
                    - 1
            }
        };
        let mut mods = 0;
        for part in parts {
            let m = match part.as_str() {
                "ctrl" => MOD_CONTROL,
                "alt" => MOD_ALT,
                "shift" => MOD_SHIFT,
                _ => bail!(err),
            };
            ensure!(mods & m == 0, "{err}");
            mods |= m;
        }
        Ok(Some(Self::checked(key, mods)?))
    }

    pub fn shortcut_name(key: u32, mods: u32) -> Result<String> {
        Binding::checked(key, mods)?;
        let mut name = String::new();
        for (flag, label) in [
            (MOD_CONTROL, "Ctrl+"),
            (MOD_ALT, "Alt+"),
            (MOD_SHIFT, "Shift+"),
        ] {
            if mods & flag != 0 {
                name.push_str(label);
            }
        }
        if key == VK_OEM_MINUS as u32 {
            name.push('-');
        } else if key >= VK_F1 as u32 {
            name.push_str(&format!("F{}", key - VK_F1 as u32 + 1));
        } else {
            name.push(char::from(key as u8));
        }
        Ok(name)
    }

    fn register(self) -> Result<()> {
        ensure!(
            unsafe { RegisterHotKey(null_mut(), 1, self.mods | MOD_NOREPEAT, self.key) } != 0,
            "The shortcut is reserved or registered by another application."
        );
        Ok(())
    }

    fn held(self) -> bool {
        let down = |k| unsafe { GetAsyncKeyState(k) < 0 };
        down(self.key as i32)
            && [
                (MOD_CONTROL, VK_CONTROL),
                (MOD_SHIFT, VK_SHIFT),
                (MOD_ALT, VK_MENU),
            ]
            .iter()
            .all(|&(m, k)| self.mods & m == 0 || down(k as i32))
    }
}

struct Ticket {
    valid: AtomicBool,
}
type Tag = Arc<Ticket>;
struct Hold {
    tag: Tag,
    start: u64,
    confirmed: u64,
    closed: bool,
    packets: VecDeque<(u64, Vec<u8>)>,
    pcm: Vec<u8>,
    last_voice: u64,
}

#[derive(Default)]
struct State {
    holds: VecDeque<Hold>,
    notes: Vec<String>,
    output: Option<mpsc::Sender<Delivery>>,
}

#[derive(Clone, Default)]
pub struct Source(Arc<Mutex<State>>);

pub struct Clip {
    tag: Tag,
    pub pcm: Vec<u8>,
}
impl Clip {
    pub fn is_valid(&self) -> bool {
        self.tag.valid.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(crate) fn fixture(pcm: Vec<u8>) -> Self {
        Self {
            tag: Arc::new(Ticket {
                valid: AtomicBool::new(true),
            }),
            pcm,
        }
    }
}
struct Delivery {
    tag: Tag,
    text: String,
    reply: mpsc::SyncSender<Result<()>>,
}

impl Source {
    pub fn packet(&self, stamp: u64, bytes: &[u8]) {
        let end = stamp + (bytes.len() / 2) as u64 * FRAME;
        for h in &mut self.0.lock().unwrap().holds {
            if end > h.start
                && (!h.closed || stamp < h.confirmed)
                && h.tag.valid.load(Ordering::Acquire)
            {
                h.packets.push_back((stamp, bytes.to_vec()));
            }
        }
    }

    pub fn drain(&self, now: u64, finish: bool) -> (Vec<Clip>, Vec<String>) {
        let mut s = self.0.lock().unwrap();
        let mut clips = Vec::new();
        s.holds.retain_mut(|h| {
            if !h.tag.valid.load(Ordering::Acquire) {
                return false;
            }
            while let Some((stamp, bytes)) = h.packets.front_mut() {
                let frames = bytes.len() / 2;
                let from = (h.start.saturating_sub(*stamp).div_ceil(FRAME) as usize).min(frames);
                let to = ((h.confirmed.saturating_sub(*stamp) / FRAME) as usize).min(frames);
                if to > from {
                    let part = &bytes[from * 2..to * 2];
                    if super::audio::has_signal(part) {
                        h.last_voice = *stamp + to as u64 * FRAME;
                    }
                    h.pcm.extend_from_slice(part);
                    if h.last_voice == 0 {
                        // Pre-roll is clipped to the hold's timestamp range above.
                        let excess = h.pcm.len().saturating_sub(super::audio::SECOND / 5);
                        h.pcm.drain(..excess);
                    }
                }
                if to < frames && !h.closed && !finish {
                    bytes.drain(..to * 2);
                    *stamp += to as u64 * FRAME;
                    break;
                }
                h.packets.pop_front();
            }
            // Give the capture client time to drain the last timestamped packet after key-up.
            let done = finish || (h.closed && now.saturating_sub(h.confirmed) >= SECOND / 5);
            if done
                || h.pcm.len() >= 4 * 32_000
                || (h.last_voice != 0 && h.confirmed.saturating_sub(h.last_voice) >= SECOND / 2)
            {
                if super::audio::has_signal(&h.pcm) {
                    clips.push(Clip {
                        tag: h.tag.clone(),
                        pcm: std::mem::take(&mut h.pcm),
                    });
                } else {
                    h.pcm.clear();
                }
                h.last_voice = 0;
            }
            !done
        });
        (clips, std::mem::take(&mut s.notes))
    }

    pub fn deliver(&self, clip: Clip, text: String) -> Result<()> {
        if text.is_empty() || !clip.tag.valid.load(Ordering::Acquire) {
            return Ok(());
        }
        let tx = self.0.lock().unwrap().output.clone();
        if let Some(tx) = tx {
            let (reply, result) = mpsc::sync_channel(1);
            tx.send(Delivery {
                tag: clip.tag,
                text,
                reply,
            })
            .map_err(|_| anyhow!("Shortcut disarmed before delivery."))?;
            result
                .recv()
                .context("Shortcut disarmed before delivery.")??;
        }
        Ok(())
    }

    pub fn timestamp(&self) -> u64 {
        clock()
    }
}

pub struct Controller {
    file: PathBuf,
    binding: Mutex<String>,
    source: Source,
    worker: Mutex<Option<(Arc<AtomicBool>, thread::JoinHandle<()>)>>,
}

impl Controller {
    pub fn open() -> Result<Self> {
        let file = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing LocalAppData")?)
            .join("WindowTranscriber")
            .join("hold-shortcut.txt");
        let binding = match fs::read_to_string(&file) {
            Ok(s) => s.trim().to_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULT_SHORTCUT.to_owned(),
            Err(e) => return Err(e.into()),
        };
        Binding::parse(&binding)?;
        Ok(Self {
            file,
            binding: Mutex::new(binding),
            source: Source::default(),
            worker: Mutex::new(None),
        })
    }
    pub fn source(&self) -> Source {
        self.source.clone()
    }
    pub fn binding(&self) -> String {
        self.binding.lock().unwrap().clone()
    }
    pub fn configure(&self, s: &str) -> Result<()> {
        let binding = Binding::parse(s)?;
        if self.binding() == s.trim() {
            return Ok(());
        }
        ensure!(
            self.worker.lock().unwrap().is_none(),
            "Disarm the shortcut before changing it."
        );
        if let Some(b) = binding {
            // Use a separate thread so the probe cannot collide with UI-thread hotkey IDs.
            thread::spawn(move || {
                b.register()?;
                unsafe {
                    UnregisterHotKey(null_mut(), 1);
                }
                Ok::<_, anyhow::Error>(())
            })
            .join()
            .map_err(|_| anyhow!("Shortcut probe failed."))??;
        }
        fs::create_dir_all(self.file.parent().unwrap())?;
        let tmp = self
            .file
            .with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, s.trim())?;
        fs::rename(tmp, &self.file)?;
        *self.binding.lock().unwrap() = s.trim().to_owned();
        Ok(())
    }
    pub fn arm(&self, enabled: bool) -> Result<()> {
        let mut worker = self.worker.lock().unwrap();
        if !enabled {
            if let Some((stop, handle)) = worker.take() {
                stop.store(true, Ordering::Release);
                handle
                    .join()
                    .map_err(|_| anyhow!("Shortcut monitor failed."))?;
            }
        } else if worker.is_none() {
            let binding =
                Binding::parse(&self.binding())?.context("Choose a shortcut before arming.")?;
            let (ready, result) = mpsc::sync_channel(1);
            let stop = Arc::new(AtomicBool::new(false));
            let (flag, source) = (stop.clone(), self.source());
            let handle = thread::spawn(move || {
                if let Err(e) = listen(binding, &source, flag, &ready) {
                    let _ = ready.send(Err(e));
                }
            });
            result.recv()??;
            *worker = Some((stop, handle));
        }
        Ok(())
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        let _ = self.arm(false);
    }
}

thread_local! { static FOCUS_EPOCH: Cell<u64> = const { Cell::new(0) }; }
unsafe extern "system" fn focus_event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    FOCUS_EPOCH.set(FOCUS_EPOCH.get().wrapping_add(1));
}
struct Hooks(Vec<HWINEVENTHOOK>);
impl Drop for Hooks {
    fn drop(&mut self) {
        for hook in &self.0 {
            unsafe {
                UnhookWinEvent(*hook);
            }
        }
    }
}
struct Entry {
    tag: Weak<Ticket>,
    target: Destination,
    epoch: u64,
    wrote: bool,
    pending: String,
    pending_tag: Option<Tag>,
}
fn phase_for(ticket: &Weak<Ticket>, active: Option<&Tag>, same_focus: bool) -> Option<Phase> {
    let tag = ticket.upgrade()?;
    if !same_focus || !tag.valid.load(Ordering::Acquire) {
        return None;
    }
    Some(if active.is_some_and(|a| Arc::ptr_eq(a, &tag)) {
        Phase::Listening
    } else {
        Phase::Finishing
    })
}
struct Com;
impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

fn listen(
    binding: Binding,
    src: &Source,
    stop: Arc<AtomicBool>,
    ready: &mpsc::SyncSender<Result<()>>,
) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let _com = Com;
    let uia: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? };
    let mut hooks = Hooks(Vec::new());
    for event in [EVENT_OBJECT_FOCUS, EVENT_SYSTEM_FOREGROUND] {
        let hook = unsafe {
            SetWinEventHook(
                event,
                event,
                null_mut(),
                Some(focus_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        ensure!(!hook.is_null(), "Cannot monitor changes of focus safely.");
        hooks.0.push(hook);
    }
    binding.register()?;
    let mut indicator = Indicator::new()
        .map_err(|e| src.0.lock().unwrap().notes.push(e.to_string()))
        .ok();
    let (tx, rx) = mpsc::channel::<Delivery>();
    src.0.lock().unwrap().output = Some(tx);
    ready.send(Ok(()))?;
    let mut entries = Vec::<Entry>::new();
    let mut last_insert = None;
    let mut active: Option<Tag> = None;
    while !stop.load(Ordering::Acquire) {
        let mut msg = MSG::default();
        let mut press = false;
        while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if msg.message == WM_HOTKEY && msg.wParam == 1 {
                press = true;
            } else {
                unsafe {
                    DispatchMessageW(&msg);
                }
            }
        }
        entries.retain(|entry| {
            let Some(tag) = entry.tag.upgrade() else {
                return false;
            };
            if entry.epoch == FOCUS_EPOCH.get() {
                return true;
            }
            if tag.valid.swap(false, Ordering::AcqRel) {
                src.0
                    .lock()
                    .unwrap()
                    .notes
                    .push("Focus changed; pending delivery cancelled.".into());
            }
            false
        });
        let now = clock();
        let down = (active.is_some() || press) && binding.held();
        if let Some(tag) = active.as_ref() {
            let keep = down && !press && tag.valid.load(Ordering::Acquire);
            if let Some(h) = src
                .0
                .lock()
                .unwrap()
                .holds
                .iter_mut()
                .find(|h| Arc::ptr_eq(&h.tag, tag))
            {
                if keep {
                    h.confirmed = now;
                } else {
                    h.closed = true;
                }
            }
            if !keep {
                active = None;
            }
        }
        if press && down {
            let epoch = FOCUS_EPOCH.get();
            let tag = Arc::new(Ticket {
                valid: AtomicBool::new(true),
            });
            src.0.lock().unwrap().holds.push_back(Hold {
                tag: tag.clone(),
                start: now,
                confirmed: now,
                closed: false,
                packets: VecDeque::new(),
                pcm: Vec::new(),
                last_voice: 0,
            });
            match Destination::capture(&uia) {
                Ok(target)
                    if epoch == FOCUS_EPOCH.get() && binding.held() && {
                        #[cfg(test)]
                        {
                            target.belongs_to(tests::FIXTURE_PID.load(Ordering::Acquire))
                        }
                        #[cfg(not(test))]
                        {
                            true
                        }
                    } =>
                {
                    entries.push(Entry {
                        tag: Arc::downgrade(&tag),
                        target,
                        epoch,
                        wrote: false,
                        pending: String::new(),
                        pending_tag: None,
                    });
                    active = Some(tag);
                }
                Err(e) => {
                    tag.valid.store(false, Ordering::Release);
                    src.0.lock().unwrap().notes.push(format!("{e:#}"));
                }
                _ => {
                    tag.valid.store(false, Ordering::Release);
                }
            }
        }
        if let Some(badge) = indicator.as_mut() {
            // Entries own only weak tickets. The capture tail, a queued decode or a pending
            // browser insert keeps Finishing alive; the badge must never extend that lifetime.
            let next = entries.iter().rev().find_map(|e| {
                phase_for(&e.tag, active.as_ref(), e.epoch == FOCUS_EPOCH.get())
                    .map(|phase| (phase, e.target.field()))
            });
            if let Err(e) = badge.update(next) {
                src.0.lock().unwrap().notes.push(e.to_string());
                indicator = None;
            }
        }
        if let Ok(d) = rx.try_recv() {
            let result = if let Some(entry) = entries
                .iter_mut()
                .find(|e| e.tag.ptr_eq(&Arc::downgrade(&d.tag)))
            {
                let words = d.text.split_whitespace().collect::<Vec<_>>().join(" ");
                // Chromium can discard WM_CHAR while Ctrl/Alt is physically down.
                // Buffer text (not audio), then revalidate and insert on release.
                if entry.target.is_web() {
                    if entry.pending.len() + words.len() + 1 > 32_768 {
                        d.tag.valid.store(false, Ordering::Release);
                        entry.pending.clear();
                        entry.pending_tag = None;
                        let _ = d.reply.send(Err(anyhow!(
                            "Held browser text exceeded the delivery limit. Use a shorter hold."
                        )));
                    } else {
                        if !entry.pending.is_empty() {
                            entry.pending.push(' ');
                        }
                        entry.pending.push_str(&words);
                        entry.pending_tag = Some(d.tag.clone());
                        let _ = d.reply.send(Ok(()));
                    }
                    continue;
                }
                let adjacent = last_insert.as_ref().is_some_and(|(epoch, caret)| {
                    *epoch == entry.epoch && entry.target.continues(&uia, caret)
                });
                let text = if entry.wrote || adjacent {
                    format!(" {words}")
                } else {
                    words
                };
                let result = entry.target.insert(&uia, &text, || {
                    !stop.load(Ordering::Acquire)
                        && entry.epoch == FOCUS_EPOCH.get()
                        && d.tag.valid.load(Ordering::Acquire)
                });
                if result.is_err() {
                    d.tag.valid.store(false, Ordering::Release);
                } else {
                    entry.wrote = true;
                    last_insert = entry.target.caret().ok().map(|pos| (entry.epoch, pos));
                }
                result
            } else {
                Ok(())
            };
            let _ = d.reply.send(result);
        }
        if active.is_none()
            && ![VK_CONTROL, VK_MENU, VK_SHIFT]
                .iter()
                .any(|&k| unsafe { GetAsyncKeyState(k as i32) < 0 })
        {
            for entry in &mut entries {
                let Some(tag) = entry.pending_tag.take() else {
                    continue;
                };
                let mut words = std::mem::take(&mut entry.pending);
                if entry.wrote
                    || last_insert.as_ref().is_some_and(|(epoch, caret)| {
                        *epoch == entry.epoch && entry.target.continues(&uia, caret)
                    })
                {
                    words.insert(0, ' ');
                }
                let result = entry.target.insert(&uia, &words, || {
                    !stop.load(Ordering::Acquire)
                        && entry.epoch == FOCUS_EPOCH.get()
                        && tag.valid.load(Ordering::Acquire)
                });
                if let Err(e) = result {
                    tag.valid.store(false, Ordering::Release);
                    src.0.lock().unwrap().notes.push(format!("{e:#}"));
                } else {
                    entry.wrote = true;
                    last_insert = entry.target.caret().ok().map(|pos| (entry.epoch, pos));
                }
            }
        }
        thread::sleep(Duration::from_millis(4));
    }
    let mut s = src.0.lock().unwrap();
    for entry in entries {
        if let Some(tag) = entry.tag.upgrade() {
            tag.valid.store(false, Ordering::Release);
        }
    }
    s.holds.clear();
    s.output = None;
    unsafe {
        UnregisterHotKey(null_mut(), 1);
    }
    Ok(())
}
