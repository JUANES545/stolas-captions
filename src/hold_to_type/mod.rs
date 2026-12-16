mod composition;
mod cues;
mod destination;
pub(crate) mod indicator;
pub(crate) mod latest;
mod phrase_start;
mod paste_clipboard;
mod recovery;
pub(crate) use recovery::{
    DRAFT_STOPPED, DRAFT_WRITTEN, FULL as RECOVERY_FULL, Kind as RecoveryKind, PARTIAL,
    RecoveryHead, UNCERTAIN, UNSENT,
};
use recovery::{Fragment, Receipt};
#[cfg(test)]
mod phrase_tests;
#[cfg(test)]
mod tests;
mod wave;
#[allow(unused_imports)]
pub(crate) use wave::Level as AuthorizedLevel;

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
const DEFAULT_SHORTCUT: &str = "F8";
pub(crate) const DELIVERY_CONFIRMED: &str = "Final dictation delivery confirmed.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Hold,
    Toggle,
}
impl Mode {
    fn browser_ready(self, active: bool, own: bool, keys_clear: bool) -> bool {
        keys_clear && (!active || self == Self::Toggle && own)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Hold => "Hold",
            Self::Toggle => "Toggle",
        }
    }
    fn action(self, active: bool, press: bool, down: bool) -> (bool, bool) {
        match self {
            Self::Hold => (active && down && !press, press && down),
            Self::Toggle => (active && !press, !active && press),
        }
    }
}

pub(crate) fn clock() -> u64 {
    let (mut ticks, mut freq) = (0, 0);
    unsafe {
        QueryPerformanceCounter(&mut ticks);
        QueryPerformanceFrequency(&mut freq);
    }

    (ticks as u128 * SECOND as u128 / freq as u128) as u64
}

fn distinct_tap(previous: &mut Option<u32>, stamp: u32) -> bool {
    if previous.is_some_and(|last| stamp.wrapping_sub(last) < 20) {
        return false;
    }
    *previous = Some(stamp);
    true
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
        if unsafe { RegisterHotKey(null_mut(), 1, self.mods | MOD_NOREPEAT, self.key) } == 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(1409) {
                bail!(
                    "{} is in use. Disarm it in the other app or choose another shortcut.",
                    Self::shortcut_name(self.key, self.mods)?
                );
            }
            bail!(
                "Cannot register {}: {err}",
                Self::shortcut_name(self.key, self.mods)?
            )
        }
        Ok(())
    }
    fn matches_message(self, m: &MSG) -> bool {
        m.message == WM_HOTKEY
            && m.wParam == 1
            && m.hwnd.is_null()
            && (m.lParam as u32 >> 16) == self.key
            && (m.lParam as u32 & 0xffff & !MOD_NOREPEAT) == self.mods
    }

    fn held(self) -> bool {
        self.held_with(|k| unsafe { GetAsyncKeyState(k) < 0 })
    }
    fn held_with(self, down: impl Fn(i32) -> bool) -> bool {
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
    valid: Arc<AtomicBool>,
}
type Tag = Arc<Ticket>;
struct Hold {
    packet_floor: u64,
    tag: Tag,
    start: u64,
    confirmed: u64,
    closed: bool,
    packets: VecDeque<(u64, Vec<u8>)>,
    pcm: Vec<u8>,
    last_voice: u64,
    segment: u64,
    preview_bytes: usize,
    compose: bool,
}

#[derive(Default)]
struct State {
    include_start: bool,
    continuous: bool,
    history: phrase_start::History,
    prefixed: Vec<Weak<AtomicBool>>,
    panel: indicator::Options,
    level: wave::Level,
    level_listener: Option<Arc<dyn Fn(wave::Level) + Send + Sync>>,
    external_badge: Option<BadgeRoute>,
    placing: bool,
    recovery: recovery::Recovery,
    holds: VecDeque<Hold>,
    notes: Vec<String>,
    report_confirmed_delivery: bool,
    output: Option<mpsc::Sender<Delivery>>,
    selected: Option<crate::targets::AudioSource>,
    notify: Option<Arc<dyn Fn() + Send + Sync>>,
    requested: bool,
    ready: bool,
    draining: bool,
    muted: bool,
    tickets: Vec<Weak<AtomicBool>>,
}

#[derive(Clone, Default)]
pub struct Source(Arc<Mutex<State>>);

impl State {
    fn advance_hold(&mut self, tag: &Tag, keep: bool, now: u64) {
        if let Some(h) = self.holds.iter_mut().find(|h| Arc::ptr_eq(&h.tag, tag)) {
            if keep {
                h.confirmed = now;
            } else {
                h.closed = true;
            }
        }
        // Even a successful release fences late packets before the next admission.
        if !keep {
            self.history.reset(now);
        }
    }
}

pub struct Clip {
    tag: Tag,
    pub pcm: Vec<u8>,
    pub provisional: bool,
    generation: u64,
}
pub struct ClipKey(Weak<Ticket>, u64, usize);
impl Clip {
    pub fn key(&self) -> ClipKey {
        ClipKey(Arc::downgrade(&self.tag), self.generation, self.pcm.len())
    }
    pub fn matches(&self, key: &ClipKey) -> bool {
        key.0.ptr_eq(&Arc::downgrade(&self.tag))
            && self.generation == key.1
            && self.pcm.len() == key.2
    }
    pub(crate) fn follows(&self, key: &ClipKey) -> bool {
        key.0.ptr_eq(&Arc::downgrade(&self.tag)) && key.1.checked_add(1) == Some(self.generation)
    }
    #[cfg(test)]
    pub(crate) fn fixture_prefix(&self, len: usize) -> Self {
        Self {
            tag: self.tag.clone(),
            generation: self.generation,
            pcm: self.pcm[..len].to_vec(),
            provisional: true,
        }
    }
    pub fn cancel(&self) {
        self.tag.valid.store(false, Ordering::Release);
    }
    pub fn is_valid(&self) -> bool {
        self.tag.valid.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(crate) fn fixture(pcm: Vec<u8>) -> Self {
        Self {
            tag: Arc::new(Ticket {
                valid: Arc::new(AtomicBool::new(true)),
            }),
            pcm,
            provisional: false,
            generation: 0,
        }
    }
}
struct Delivery {
    tag: Tag,
    fragment: Fragment,
    provisional: bool,
    generation: u64,
    reply: mpsc::SyncSender<Result<()>>,
}

impl Source {
    #[cfg(test)]
    pub(crate) fn retained_phrase_bytes(&self) -> usize {
        self.0.lock().unwrap().history.len()
    }
    pub fn include_start(&self, on: bool) {
        let mut s = self.0.lock().unwrap();
        s.include_start = on;
        Self::invalidate_history(&mut s, clock());
    }
    fn invalidate_history(s: &mut State, cut: u64) {
        s.history.reset(cut);
        for flag in s.prefixed.drain(..).filter_map(|f| f.upgrade()) {
            flag.store(false, Ordering::Release);
        }
    }
    pub fn clear_history(&self, cut: u64) {
        Self::invalidate_history(&mut self.0.lock().unwrap(), cut);
    }
    pub fn continuous(&self, on: bool) {
        let mut s = self.0.lock().unwrap();
        s.continuous = on;
        Self::invalidate_history(&mut s, clock());
    }
    pub fn bad_stamp(&self) {
        self.0.lock().unwrap().history.reset(clock());
    }
    #[cfg(test)]
    pub(crate) fn replay_interval(
        &self,
        pcm: &[u8],
        start: usize,
        end: usize,
    ) -> Result<Vec<(usize, Clip)>> {
        let timestamp = |byte: usize| SECOND + (byte / 2) as u64 * FRAME;
        self.select(Some(crate::targets::AudioSource::EntirePc));
        self.accept(Clip::fixture(Vec::new()).tag, timestamp(start), false)?;
        let mut clips = Vec::new();
        for (i, frame) in pcm.chunks(640).enumerate() {
            let from = i * 640;
            let at = from + frame.len();
            self.packet(timestamp(from), frame);
            let mut s = self.0.lock().unwrap();
            let h = s.holds.back_mut().unwrap();
            h.confirmed = timestamp(at.clamp(start, end));
            h.closed = at >= end;
            drop(s);
            let done = at >= end;
            clips.extend(
                self.drain(timestamp(at), done)
                    .0
                    .into_iter()
                    .map(|c| (at, c)),
            );
            if done {
                break;
            }
        }
        Ok(clips)
    }
    fn cue(&self, start: bool) {
        if let Err(e) = cues::enqueue(self, start) {
            self.note(e.to_string());
        }
    }
    pub fn preview_sounds(&self) -> Result<()> {
        cues::enqueue(self, true)?;
        cues::enqueue(self, false)
    }
    pub fn panel(&self, options: indicator::Options, placing: bool) {
        let mut s = self.0.lock().unwrap();
        s.panel = options;
        s.placing = placing;
    }
    #[cfg(any(test, feature = "fixtures"))]
    pub(crate) fn fixture_press(&self) -> Result<()> {
        self.accept(
            Arc::new(Ticket {
                valid: Arc::new(AtomicBool::new(true)),
            }),
            self.timestamp(),
            false,
        )
    }
    pub fn setup(&self, notify: impl Fn() + Send + Sync + 'static) {
        self.0.lock().unwrap().notify = Some(Arc::new(notify));
    }
    pub fn select(&self, target: Option<crate::targets::AudioSource>) {
        let mut s = self.0.lock().unwrap();
        if s.selected.as_ref().map(|t| t.identity()) != target.as_ref().map(|t| t.identity()) {
            s.continuous = false;
            Self::invalidate_history(&mut s, clock());
            for h in &s.holds {
                h.tag.valid.store(false, Ordering::Release);
            }
            s.requested = false;
        }
        s.selected = target;
    }
    fn accept(&self, tag: Tag, now: u64, compose: bool) -> Result<()> {
        let mut s = self.0.lock().unwrap();
        ensure!(!s.placing, "Save the indicator position before dictating.");
        s.recovery.check_space()?;
        s.level = wave::Level::default();
        ensure!(
            s.selected.as_ref().is_some_and(|t| t.open_window().is_ok()),
            "Choose an audio source"
        );
        ensure!(!s.draining, "Finishing the previous hold.");
        s.tickets.retain(|w| w.strong_count() != 0);
        s.tickets.push(Arc::downgrade(&tag.valid));
        let mut packets = VecDeque::new();
        let seed = if s.include_start && s.continuous && s.ready {
            s.history.take(now)
        } else {
            None
        };
        let mut start = now;
        let mut packet_floor = 0;
        if let Some((stamp, bytes)) = seed {
            start = start.min(stamp);
            packet_floor = now.max(stamp + (bytes.len() / 2) as u64 * FRAME);
            packets.push_back((stamp, bytes));
            if start < now {
                s.prefixed.retain(|f| f.strong_count() > 0);
                s.prefixed.push(Arc::downgrade(&tag.valid));
            }
        }
        s.holds.push_back(Hold {
            packet_floor,
            tag,
            start,
            confirmed: now,
            closed: false,
            packets,
            pcm: Vec::new(),
            last_voice: 0,
            segment: 0,
            preview_bytes: 0,
            compose,
        });
        s.requested = true;
        if let Some(n) = &s.notify {
            n();
        }
        Ok(())
    }
    pub fn mute(&self, mute: bool) {
        self.0.lock().unwrap().muted = mute;
    }
    pub fn events(&self) -> (bool, Vec<String>) {
        let mut s = self.0.lock().unwrap();
        (
            std::mem::take(&mut s.requested)
                && s.holds
                    .iter()
                    .any(|h| !h.closed && h.tag.valid.load(Ordering::Acquire)),
            std::mem::take(&mut s.notes),
        )
    }
    pub(crate) fn report_confirmed_delivery(&self) {
        self.0.lock().unwrap().report_confirmed_delivery = true;
    }
    pub(crate) fn note(&self, message: String) {
        let mut s = self.0.lock().unwrap();
        s.notes.push(message);
        if let Some(n) = &s.notify {
            n();
        }
    }
    pub fn held(&self) -> bool {
        self.0
            .lock()
            .unwrap()
            .holds
            .iter()
            .any(|h| !h.closed && h.tag.valid.load(Ordering::Acquire))
    }
    pub fn ready(&self) {
        self.0.lock().unwrap().ready = true;
    }
    pub fn finish_if_empty(&self) -> bool {
        let mut s = self.0.lock().unwrap();
        if s.holds.is_empty() {
            s.ready = false;
            s.draining = true;
            true
        } else {
            false
        }
    }
    pub fn seal(&self, failed: bool) {
        let mut s = self.0.lock().unwrap();
        s.continuous = false;
        Self::invalidate_history(&mut s, clock());
        for h in s.holds.iter().filter(|h| !h.closed) {
            h.tag.valid.store(false, Ordering::Release);
        }
        if failed {
            for flag in s.tickets.iter().filter_map(Weak::upgrade) {
                flag.store(false, Ordering::Release);
            }
        }
        s.holds.clear();
        s.ready = false;
        s.draining = true;
        s.requested = false;
    }
    pub fn finished(&self) {
        self.0.lock().unwrap().draining = false;
    }
    pub fn packet(&self, stamp: u64, bytes: &[u8]) {
        let end = stamp + (bytes.len() / 2) as u64 * FRAME;
        let mut s = self.0.lock().unwrap();
        if s.include_start && s.ready && s.continuous {
            if s.holds.iter().any(|h| !h.closed) {
                s.history.reset(end);
            } else {
                s.history.packet(stamp, bytes);
            }
        }
        for h in &mut s.holds {
            if end > h.start.max(h.packet_floor)
                && (!h.closed || stamp < h.confirmed)
                && h.tag.valid.load(Ordering::Acquire)
            {
                let offset = (h.packet_floor.saturating_sub(stamp).div_ceil(FRAME) as usize)
                    .min(bytes.len() / 2);
                h.packets
                    .push_back((stamp + offset as u64 * FRAME, bytes[offset * 2..].to_vec()));
            }
        }
    }

    pub fn drain(&self, now: u64, finish: bool) -> (Vec<Clip>, Vec<String>) {
        let mut s = self.0.lock().unwrap();
        if s.continuous && s.include_start {
            s.history.expire(now);
        }
        let mut level = s.level;
        let mut fed = false;
        let meter = s.panel.wave && !s.placing;
        let clock = std::time::Instant::now();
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
                    if meter && !h.closed {
                        level.packet(part, clock);
                        fed = true;
                    }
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
                || (h.last_voice != 0
                    && h.confirmed.saturating_sub(h.last_voice)
                        >= super::audio::PAUSE.as_millis() as u64 * SECOND / 1000)
            {
                if super::audio::has_signal(&h.pcm) {
                    clips.push(Clip {
                        tag: h.tag.clone(),
                        pcm: std::mem::take(&mut h.pcm),
                        provisional: false,
                        generation: h.segment,
                    });
                } else {
                    h.pcm.clear();
                }
                h.last_voice = 0;
                h.segment += 1;
                h.preview_bytes = 0;
            }
            !done
        });
        s.level = level;
        let notify = if fed { s.level_listener.clone() } else { None };
        // The GPUI observer consumes notes in receipt order, not through the audio mailbox.
        let notes = if s.report_confirmed_delivery {
            Vec::new()
        } else {
            std::mem::take(&mut s.notes)
        };
        drop(s);
        if let Some(notify) = notify {
            notify(level);
        }
        (clips, notes)
    }
    #[allow(dead_code)]
    pub(crate) fn on_authorized_level(&self, f: impl Fn(wave::Level) + Send + Sync + 'static) {
        self.0.lock().unwrap().level_listener = Some(Arc::new(f));
    }

    pub fn preview_clip(&self) -> Option<Clip> {
        let mut s = self.0.lock().unwrap();
        let h = s.holds.back_mut()?;
        if !h.compose
            || h.closed
            || h.last_voice == 0
            || !h.tag.valid.load(Ordering::Acquire)
            || h.pcm.len() < h.preview_bytes + 32_000
        {
            return None;
        }
        h.preview_bytes = h.pcm.len();
        Some(Clip {
            tag: h.tag.clone(),
            pcm: h.pcm.clone(),
            provisional: true,
            generation: h.segment,
        })
    }
    pub fn deliver(&self, clip: Clip, text: String) -> Result<()> {
        if clip.provisional && !clip.is_valid() {
            return Ok(());
        }
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let (reply, result) = mpsc::sync_channel(1);
        // Enqueue under the same lock as shutdown's output cutoff. After join there
        // can be no older handoff still waiting to materialize in the recovery count.
        let sent = {
            let mut s = self.0.lock().unwrap();
            let tx = s
                .output
                .clone()
                .context("Shortcut disarmed before delivery.")?;
            let fragment = s
                .recovery
                .stage(self, words, clip.provisional)
                .map_err(|e| {
                    clip.cancel();
                    anyhow!("{e} This fragment was not sent or saved.")
                })?;
            tx.send(Delivery {
                tag: clip.tag,
                fragment,
                provisional: clip.provisional,
                generation: clip.generation,
                reply,
            })
        };
        sent.map_err(|_| anyhow!("Shortcut disarmed before delivery."))?;
        result
            .recv()
            .context("Shortcut disarmed before delivery.")??;
        Ok(())
    }

    pub fn timestamp(&self) -> u64 {
        clock()
    }
    #[cfg(feature = "fixtures")]
    pub(crate) fn fixture_meter_packets(&self, field: isize, log: &std::path::Path) -> Result<()> {
        let tag = Arc::new(Ticket {
            valid: Arc::new(AtomicBool::new(true)),
        });
        let pcm: Vec<u8> = (0..320)
            .flat_map(|i| ((i % 40 * 550 - 11000) as i16).to_le_bytes())
            .collect();
        let report = log.with_extension("packets");
        let route = self
            .0
            .lock()
            .unwrap()
            .external_badge
            .clone()
            .context("missing GPUI badge route")?;
        self.select(Some(crate::targets::AudioSource::EntirePc)); // Model identity only; no capture or input registration.
        let mut stamp = self.timestamp();
        self.packet(stamp, &pcm);
        self.drain(stamp + FRAME * 320, false);
        ensure!(
            self.0.lock().unwrap().level.at(std::time::Instant::now()) == 0.,
            "unadmitted PCM reached meter"
        );
        self.accept(tag.clone(), stamp, false)?;
        let current = || phase_for(&Arc::downgrade(&tag), Some(&tag), true).map(|_| field);
        (route.send)(current());
        std::thread::sleep(Duration::from_millis(1500));
        for _ in 0..70 {
            self.packet(stamp, &pcm);
            stamp += FRAME * 320;
            self.0.lock().unwrap().advance_hold(&tag, true, stamp);
            self.drain(stamp, false);
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_secs(3));
        tag.valid.store(false, Ordering::Release);
        (route.send)(current());
        self.packet(stamp, &pcm);
        let (clips, _) = self.drain(stamp + 320 * FRAME, true);
        ensure!(
            clips.is_empty() && !self.held() && current().is_none(),
            "cancelled hold retained audio/indicator"
        );
        ensure!(
            route.healthy.load(Ordering::Acquire),
            "native indicator fallback occurred"
        );
        std::fs::write(
            report,
            "no hold: no level; admitted: 70 PCM packets; invalidated: no clip, badge hidden; GPUI route healthy",
        )?;
        Ok(())
    }
}

pub struct Controller {
    file: PathBuf,
    binding: Mutex<String>,
    mode: Cell<Mode>,
    source: Source,
    worker: Mutex<Option<(Arc<AtomicBool>, thread::JoinHandle<()>)>>,
}

impl Controller {
    #[cfg(test)]
    pub(crate) fn fixture_deferred_until_disarm(&self, words: &str) -> Result<()> {
        let mut buffer = BrowserBuffer::default();
        buffer.push(
            &Clip::fixture(Vec::new()).tag,
            self.source.stage(words, false)?,
        )?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let mut worker = self.worker.lock().unwrap();
        ensure!(worker.is_none());
        *worker = Some((
            stop,
            thread::spawn(move || {
                while !flag.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(4));
                }
                drop(buffer);
            }),
        ));
        Ok(())
    }

    pub(crate) fn saved_binding() -> Result<String> {
        let binding =
            match fs::read_to_string(crate::profile::directory()?.join("hold-shortcut.txt")) {
                Ok(s) => s.trim().to_owned(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULT_SHORTCUT.to_owned(),
                Err(e) => return Err(e.into()),
            };
        Binding::parse(&binding)?;
        Ok(binding)
    }
    pub fn open() -> Result<Self> {
        let file = crate::profile::directory()?.join("hold-shortcut.txt");
        let binding = Self::saved_binding()?;
        let mode = match fs::read_to_string(file.with_file_name("dictation-mode.txt")) {
            Ok(s) => match s.trim() {
                "Hold" => Mode::Hold,
                "Toggle" => Mode::Toggle,
                _ => bail!("Invalid saved dictation mode."),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Mode::Hold,
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            file,
            binding: Mutex::new(binding),
            mode: Cell::new(mode),
            source: Source::default(),
            worker: Mutex::new(None),
        })
    }
    pub fn source(&self) -> Source {
        self.source.clone()
    }
    pub fn mode(&self) -> Mode {
        self.mode.get()
    }
    pub fn set_mode(&self, mode: Mode) -> Result<()> {
        ensure!(
            self.worker.lock().unwrap().is_none(),
            "Disarm the shortcut before changing mode."
        );
        crate::preferences::save_value(
            self.file.with_file_name("dictation-mode.txt"),
            mode.label(),
        )?;
        self.mode.set(mode);
        Ok(())
    }
    pub fn binding(&self) -> String {
        self.binding.lock().unwrap().clone()
    }
    pub fn configure(&self, s: &str) -> Result<()> {
        self.check_binding(s)?;
        self.persist_binding(s)
    }
    pub(crate) fn check_binding(&self, s: &str) -> Result<()> {
        let binding = Binding::parse(s)?;
        if self.binding() == s.trim() {
            return Ok(());
        }
        ensure!(
            self.worker.lock().unwrap().is_none(),
            "Disarm the shortcut before changing it."
        );
        #[cfg(feature = "fixtures")]
        let fixture_probe = (std::env::args().any(|a| a == "--fixture")
            && std::env::var_os("STOLAS_FIXTURE_ARM").is_some())
            || std::env::args().any(|a| a == "--fixture-monitor");
        #[cfg(not(feature = "fixtures"))]
        let fixture_probe = false;
        if let Some(b) = binding
            && !fixture_probe
        {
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
        Ok(())
    }
    pub(crate) fn persist_binding(&self, s: &str) -> Result<()> {
        if self.binding() == s.trim() {
            return Ok(());
        }
        crate::preferences::save_value(self.file.clone(), s.trim())?;
        *self.binding.lock().unwrap() = s.trim().to_owned();
        Ok(())
    }
    pub fn arm(&self, enabled: bool) -> Result<()> {
        self.arm_using(enabled, &self.binding())
    }
    pub(crate) fn arm_using(&self, enabled: bool, candidate: &str) -> Result<()> {
        let mut worker = self.worker.lock().unwrap();
        if !enabled {
            if let Some((stop, handle)) = worker.take() {
                stop.store(true, Ordering::Release);
                handle
                    .join()
                    .map_err(|_| anyhow!("Shortcut monitor failed."))?;
            }
        } else if worker.is_none() {
            let binding = Binding::parse(candidate)?.context("Choose a shortcut before arming.")?;
            let (ready, result) = mpsc::sync_channel(1);
            let stop = Arc::new(AtomicBool::new(false));
            let (flag, source) = (stop.clone(), self.source());
            let mode = self.mode.get();
            let handle = thread::spawn(move || {
                #[cfg(feature = "fixtures")]
                if std::env::args().any(|a| a == "--fixture-monitor") {
                    if let Err(e) = fixture_queue(binding, mode, flag, &ready, &source) {
                        let _ = ready.send(Err(e));
                    }
                    return;
                }
                if let Err(e) = listen(binding, mode, &source, flag, &ready) {
                    let message = format!("{e:#}");
                    if ready.send(Err(e)).is_err() {
                        source.note(format!("Shortcut monitor stopped: {message}"));
                    }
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
thread_local! { static LAST_FOCUS_TIME: Cell<Option<u64>> = const { Cell::new(None) }; }
unsafe extern "system" fn focus_event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    time: u32,
) {
    let now = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
    LAST_FOCUS_TIME.set(Some(
        now.saturating_sub(u64::from((now as u32).wrapping_sub(time))),
    ));
    FOCUS_EPOCH.set(FOCUS_EPOCH.get().wrapping_add(1));
}
struct Hooks(Vec<HWINEVENTHOOK>);
impl Hooks {
    fn focus() -> Result<Self> {
        let mut hooks = Self(Vec::new());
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
        Ok(hooks)
    }
}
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
    pending: BrowserBuffer,
    sounded: bool,
    composition: Option<composition::Composition>,
    next_segment: u64,
    leading_space: Option<bool>,
}
#[derive(Default)]
struct BrowserBuffer(Option<(Tag, Fragment)>);
impl BrowserBuffer {
    fn push(&mut self, tag: &Tag, fragment: Fragment) -> Result<()> {
        let Some((_, current)) = self.0.as_mut() else {
            self.0 = Some((tag.clone(), fragment));
            return Ok(());
        };
        if current.words.len() + fragment.words.len() + 1 > recovery::FRAGMENT_BYTES {
            self.0 = None;
            bail!(UNSENT);
        }
        current.words.push(' ');
        current.words.push_str(&fragment.words);
        fragment.discard();
        Ok(())
    }

    fn take_ready(
        &mut self,
        mode: Mode,
        active: Option<&Tag>,
        keys_clear: impl FnOnce() -> bool,
    ) -> Option<(Tag, Fragment)> {
        let (tag, _) = self.0.as_ref()?;
        if mode.browser_ready(
            active.is_some(),
            active.is_some_and(|t| Arc::ptr_eq(t, tag)),
            keys_clear(),
        ) {
            self.0.take()
        } else {
            None
        }
    }
}
// Consume the held interval once. Decoder, browser delivery and key repeat
// can outlive it; none of them is a second release.
fn release_cue(
    active: &mut Option<Tag>,
    down: bool,
    repeated_press: bool,
    captured: bool,
    same_focus: bool,
    muted: bool,
) -> bool {
    let Some(tag) = active.take() else {
        return false;
    };
    !down
        && !repeated_press
        && captured
        && same_focus
        && tag.valid.load(Ordering::Acquire)
        && !muted
}
fn phase_for(ticket: &Weak<Ticket>, active: Option<&Tag>, same_focus: bool) -> Option<Phase> {
    let tag = ticket.upgrade()?;
    if !same_focus || !tag.valid.load(Ordering::Acquire) {
        return None;
    }
    active
        .is_some_and(|a| Arc::ptr_eq(a, &tag))
        .then_some(Phase::Listening)
}
struct Com;
#[cfg(feature = "fixtures")]
fn fixture_queue(
    binding: Binding,
    mode: Mode,
    stop: Arc<AtomicBool>,
    ready: &mpsc::SyncSender<Result<()>>,
    source: &Source,
) -> Result<()> {
    use std::io::Write;
    let dir = PathBuf::from(
        std::env::var_os("STOLAS_FIXTURE_THREAD").context("Missing private fixture path")?,
    );
    let mut output = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(dir.join("events"))?;
    let mut msg = MSG::default();
    unsafe {
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
    }
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    fs::write(dir.join("thread.tmp"), id.to_string())?;
    fs::rename(dir.join("thread.tmp"), dir.join("thread"))?;
    ready.send(Ok(()))?;
    let (mut active, mut stamp, mut mods, mut main_down) = (false, None, 0u32, false);
    while !stop.load(Ordering::Acquire) {
        if unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } == 0 {
            thread::sleep(Duration::from_millis(2));
            continue;
        }
        let press = binding.matches_message(&msg);
        if !press && msg.message != WM_APP + 77 {
            continue;
        }
        if press && mode == Mode::Toggle && !distinct_tap(&mut stamp, msg.time) {
            continue;
        }
        if !press {
            mods = msg.wParam as u32;
            main_down = msg.lParam != 0;
        }
        let down = binding.held_with(|v| match v as u16 {
            VK_CONTROL => mods & MOD_CONTROL != 0,
            VK_SHIFT => mods & MOD_SHIFT != 0,
            VK_MENU => mods & MOD_ALT != 0,
            _ => main_down,
        });
        let (keep, start) = mode.action(active, press, down);
        if active && !keep {
            active = false;
            writeln!(output, "stop")?;
        }
        if start {
            active = true;
            writeln!(output, "start")?;
        }
    }
    fs::write(
        dir.join("source-at-exit"),
        if source.0.lock().unwrap().selected.is_none() {
            "none"
        } else {
            "selected"
        },
    )?;
    fs::remove_file(dir.join("thread"))?;
    Ok(())
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

#[derive(Clone)]
struct BadgeRoute {
    healthy: Arc<AtomicBool>,
    send: Arc<dyn Fn(Option<isize>) + Send + Sync>,
}
#[allow(dead_code)]
impl Source {
    pub(crate) fn set_badge_renderer(
        &self,
        healthy: Arc<AtomicBool>,
        send: impl Fn(Option<isize>) + Send + Sync + 'static,
    ) {
        self.0.lock().unwrap().external_badge = Some(BadgeRoute {
            healthy,
            send: Arc::new(send),
        });
    }
}
struct BadgeState(Option<BadgeRoute>, Option<isize>);
impl Drop for BadgeState {
    fn drop(&mut self) {
        if let Some(route) = &self.0 {
            (route.send)(None);
        }
    }
}

fn listen(
    binding: Binding,
    mode: Mode,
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
    let _hooks = Hooks::focus()?;
    binding.register()?;
    let mut routed = BadgeState(
        src.0
            .lock()
            .unwrap()
            .external_badge
            .clone()
            .filter(|r| r.healthy.load(Ordering::Acquire)),
        None,
    );
    let native_badge = || Indicator::new().map_err(|e| src.note(e.to_string())).ok();
    let mut indicator = if routed.0.is_none() {
        native_badge()
    } else {
        None
    };
    let (tx, rx) = mpsc::channel::<Delivery>();
    src.0.lock().unwrap().output = Some(tx);
    ready.send(Ok(()))?;
    let mut entries = Vec::<Entry>::new();
    let mut last_insert = None;
    let mut active: Option<Tag> = None;
    let mut started = std::time::Instant::now();
    let mut inspected = started;
    let mut previous_tap = None;
    while !stop.load(Ordering::Acquire) {
        let mut msg = MSG::default();
        let mut press = false;
        while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if binding.matches_message(&msg) {
                if mode == Mode::Toggle && !distinct_tap(&mut previous_tap, msg.time) {
                    continue;
                }
                press = true;
                break; // MOD_NOREPEAT supplies one message per physical press; do not collapse two taps.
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
                src.clear_history(clock());
                src.note("Focus changed; pending delivery cancelled.".into());
            }
            false
        });
        let now = clock();
        let down = (active.is_some() || press) && binding.held();
        let (continuing, start) = mode.action(active.is_some(), press, down);
        if mode == Mode::Hold && press && !down {
            src.note("Shortcut released before the editor could be checked.".into());
        }
        if let Some(tag) = active.as_ref() {
            if continuing && inspected.elapsed() >= Duration::from_millis(250) {
                inspected = std::time::Instant::now();
                let check = (|| -> Result<()> {
                    ensure!(
                        mode != Mode::Toggle || started.elapsed() < Duration::from_secs(300),
                        "Toggle dictation timed out after five minutes."
                    );
                    ensure!(src.held(), "Capture stopped.");
                    let source = src
                        .0
                        .lock()
                        .unwrap()
                        .selected
                        .clone()
                        .context("Choose an audio source")?;
                    source.open_window()?;
                    entries
                        .iter()
                        .find(|e| e.tag.ptr_eq(&Arc::downgrade(tag)))
                        .context("Editor lost focus.")?
                        .target
                        .verify(&uia)
                })();
                if let Err(e) = check
                    && tag.valid.swap(false, Ordering::AcqRel)
                {
                    src.note(format!("Dictation cancelled: {e:#}"));
                }
            }
            let keep = continuing && tag.valid.load(Ordering::Acquire);
            let mut s = src.0.lock().unwrap();
            s.advance_hold(tag, keep, now);
            if !keep {
                let entry = entries.iter().find(|e| e.tag.ptr_eq(&Arc::downgrade(tag)));
                let captured = s.ready || entry.is_some_and(|e| e.sounded);
                let same_focus = entry.is_some_and(|e| e.epoch == FOCUS_EPOCH.get());
                let muted = s.muted;
                if !s.ready {
                    s.holds.retain(|h| !Arc::ptr_eq(&h.tag, tag));
                }
                drop(s);
                let ended = if mode == Mode::Toggle {
                    press
                } else {
                    !down && !press
                };
                if !captured && ended && same_focus {
                    src.note("Dictation ended before audio capture was ready.".into());
                }
                if release_cue(&mut active, !ended, false, captured, same_focus, muted) {
                    // Capture may have become ready since the last monitor tick.
                    if entry.is_some_and(|e| !e.sounded) {
                        src.cue(true);
                    }
                    src.cue(false);
                }
            }
        }
        if start {
            let epoch = FOCUS_EPOCH.get();
            if !src
                .0
                .lock()
                .unwrap()
                .selected
                .as_ref()
                .is_some_and(|t| t.open_window().is_ok())
            {
                src.note("Choose an audio source".into());
                continue;
            }
            let tag = Arc::new(Ticket {
                valid: Arc::new(AtomicBool::new(true)),
            });
            match Destination::capture(&uia) {
                Ok(mut target)
                    if epoch == FOCUS_EPOCH.get()
                        && (mode == Mode::Toggle || binding.held())
                        && {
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
                    if mode == Mode::Hold && !binding.held() {
                        src.note("Shortcut released before capture.".into());
                        continue;
                    }
                    if let Err(e) = target.verify_draft(&uia) {
                        src.bad_stamp();
                        src.note(format!("Cannot start dictation: {e:#}"));
                        continue;
                    }
                    if let Err(e) = src.accept(tag.clone(), now, target.prepared.is_some()) {
                        src.note(e.to_string());
                        continue;
                    }
                    entries.push(Entry {
                        composition: target.prepared.take(),
                        next_segment: 0,
                        leading_space: None,
                        sounded: false,
                        tag: Arc::downgrade(&tag),
                        target,
                        epoch,
                        wrote: false,
                        pending: BrowserBuffer::default(),
                    });
                    active = Some(tag);
                    started = std::time::Instant::now();
                    inspected = started;
                }
                Err(e) => {
                    tag.valid.store(false, Ordering::Release);
                    src.bad_stamp();
                    src.note(format!("{e:#}"));
                }
                _ => {
                    tag.valid.store(false, Ordering::Release);
                    src.bad_stamp();
                    src.note("Editor changed or shortcut released before capture.".into());
                }
            }
        }
        let (ready_now, muted) = {
            let s = src.0.lock().unwrap();
            (s.ready, s.muted)
        };
        if ready_now
            && let Some(tag) = &active
            && let Some(entry) = entries
                .iter_mut()
                .find(|e| e.tag.ptr_eq(&Arc::downgrade(tag)))
            && !entry.sounded
        {
            entry.sounded = true;
            if !muted {
                src.cue(true);
            }
        }
        if routed
            .0
            .as_ref()
            .is_some_and(|r| !r.healthy.load(Ordering::Acquire))
        {
            if let Some(route) = routed.0.take() {
                (route.send)(None);
            }
            indicator = native_badge();
        }
        let next = entries.iter().rev().find_map(|e| {
            phase_for(&e.tag, active.as_ref(), e.epoch == FOCUS_EPOCH.get())
                .map(|phase| (phase, e.target.field()))
        });
        if let Some(route) = &routed.0 {
            let field = next.map(|(_, h)| h as isize);
            if routed.1 != field {
                routed.1 = field;
                (route.send)(field);
            }
        }
        if let Some(badge) = indicator.as_mut() {
            let (options, level) = {
                let s = src.0.lock().unwrap();
                (s.panel, s.level)
            };
            badge.configure(options, level);
            if let Err(e) = badge.update(next) {
                src.note(e.to_string());
                indicator = None;
            }
        }
        if let Ok(d) = rx.try_recv() {
            let result = if let Some(entry) = entries
                .iter_mut()
                .find(|e| e.tag.ptr_eq(&Arc::downgrade(&d.tag)))
            {
                if d.generation < entry.next_segment {
                    d.fragment.discard();
                    let _ = d.reply.send(Ok(()));
                    continue;
                }
                if !d.tag.valid.load(Ordering::Acquire)
                    || d.provisional
                        && (!active.as_ref().is_some_and(|a| Arc::ptr_eq(a, &d.tag))
                            || mode == Mode::Hold && !binding.held())
                {
                    let _ = d.reply.send(if d.provisional {
                        Ok(())
                    } else {
                        Err(anyhow!(UNSENT))
                    });
                    continue;
                }
                if let Some(c) = entry.composition.as_mut() {
                    let adjacent = last_insert.as_ref().is_some_and(|(epoch, caret)| {
                        *epoch == entry.epoch && entry.target.continues(&uia, caret)
                    });
                    let space = *entry.leading_space.get_or_insert(entry.wrote || adjacent);
                    let nonempty = !d.fragment.words.is_empty();
                    let result = d.fragment.write(space, |chunk, awaiting| {
                        c.revise(chunk, !d.provisional, awaiting, || {
                            ensure!(
                                !stop.load(Ordering::Acquire)
                                    && entry.epoch == FOCUS_EPOCH.get()
                                    && d.tag.valid.load(Ordering::Acquire),
                                "Focus changed; draft cancelled."
                            );
                            entry.target.verify(&uia)
                        })
                    });
                    if result.is_err() {
                        d.tag.valid.store(false, Ordering::Release);
                    } else if !d.provisional {
                        entry.wrote |= nonempty;
                        entry.leading_space = None;
                        entry.next_segment = d.generation + 1;
                        last_insert = entry.target.caret(&uia).ok().map(|pos| (entry.epoch, pos));
                    }
                    let _ = d.reply.send(result);
                    continue;
                }
                if d.provisional {
                    let _ = d
                        .reply
                        .send(Err(anyhow!("Editor does not support live composition.")));
                    continue;
                }
                entry.next_segment = d.generation + 1;
                if d.fragment.words.is_empty() {
                    let _ = d.reply.send(Ok(()));
                    continue;
                }
                // Chromium can discard WM_CHAR while Ctrl/Alt is physically down.
                // Queue confirmed text until physical keys and the logical mode permit insertion.
                if entry.target.is_web() {
                    let result = entry.pending.push(&d.tag, d.fragment);
                    if result.is_err() {
                        d.tag.valid.store(false, Ordering::Release);
                    }
                    let _ = d.reply.send(result);
                    continue;
                }
                let adjacent = last_insert.as_ref().is_some_and(|(epoch, caret)| {
                    *epoch == entry.epoch && entry.target.continues(&uia, caret)
                });
                let result = entry
                    .target
                    .insert(d.fragment, &uia, entry.wrote || adjacent, || {
                        !stop.load(Ordering::Acquire)
                            && entry.epoch == FOCUS_EPOCH.get()
                            && d.tag.valid.load(Ordering::Acquire)
                    });
                if result.is_err() {
                    d.tag.valid.store(false, Ordering::Release);
                } else {
                    entry.wrote = true;
                    last_insert = entry.target.caret(&uia).ok().map(|pos| (entry.epoch, pos));
                }
                result
            } else {
                if d.provisional {
                    Ok(())
                } else {
                    Err(anyhow!(UNSENT))
                }
            };
            let _ = d.reply.send(result);
        }
        for entry in &mut entries {
            let keys_clear = || {
                ![
                    binding.key as i32,
                    VK_CONTROL as i32,
                    VK_MENU as i32,
                    VK_SHIFT as i32,
                    VK_LWIN as i32,
                    VK_RWIN as i32,
                ]
                .iter()
                .any(|&k| unsafe { GetAsyncKeyState(k) < 0 })
            };
            let Some((tag, fragment)) = entry.pending.take_ready(mode, active.as_ref(), keys_clear)
            else {
                continue;
            };
            let space = entry.wrote
                || last_insert.as_ref().is_some_and(|(epoch, caret)| {
                    *epoch == entry.epoch && entry.target.continues(&uia, caret)
                });
            let result = entry.target.insert(fragment, &uia, space, || {
                !stop.load(Ordering::Acquire)
                    && keys_clear()
                    && entry.epoch == FOCUS_EPOCH.get()
                    && tag.valid.load(Ordering::Acquire)
            });
            if let Err(e) = result {
                tag.valid.store(false, Ordering::Release);
                src.note(e.to_string());
            } else {
                entry.wrote = true;
                last_insert = entry.target.caret(&uia).ok().map(|pos| (entry.epoch, pos));
            }
        }
        thread::sleep(Duration::from_millis(4));
    }
    let mut s = src.0.lock().unwrap();
    Source::invalidate_history(&mut s, clock());
    for entry in &entries {
        if let Some(tag) = entry.tag.upgrade() {
            tag.valid.store(false, Ordering::Release);
        }
    }
    s.holds.clear();
    s.output = None;
    drop(s);
    drop(entries);
    drop(rx);
    unsafe {
        UnregisterHotKey(null_mut(), 1);
    }
    Ok(())
}
