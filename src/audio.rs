use crate::{
    engine::{Engine, Language, Passage},
    hold_to_type::{Clip, Source},
    preview::Preview,
    targets::{AudioSource, exited},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::VecDeque,
    mem,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use wasapi::{AudioClient, Direction, SampleType, StreamMode, WasapiError, WaveFormat};

const RATE: u32 = 16000;
pub(crate) const SECOND: usize = RATE as usize * 2;
const BLOCK: usize = SECOND * 20;

struct Job {
    boundary: u64,
    delivery: Option<Clip>,
    audio: Vec<u8>,
    final_text: bool,
    paragraph: bool,
}

// Only the capture thread owns this buffer. The zero-slot channel hands jobs
// directly to an idle decoder, so drafts never queue behind other work.
struct Backlog {
    boundary: u64,
    tx: mpsc::SyncSender<Job>,
    required: VecDeque<(Job, Instant)>,
    bytes: usize,
}

impl Job {
    fn bytes(&self) -> usize {
        self.audio.capacity() + self.delivery.as_ref().map_or(0, |clip| clip.pcm.capacity())
    }
}

impl Backlog {
    fn new(tx: mpsc::SyncSender<Job>) -> Self {
        Self {
            boundary: 0,
            tx,
            required: VecDeque::new(),
            bytes: 0,
        }
    }

    fn push(&mut self, mut job: Job) {
        job.boundary = self.boundary;
        debug_assert!(job.final_text);
        self.bytes += job.bytes();
        self.required.push_back((job, Instant::now()));
    }

    fn pump(&mut self) -> Result<()> {
        while let Some((job, arrived)) = self.required.pop_front() {
            let bytes = job.bytes();
            match self.tx.try_send(job) {
                Ok(()) => self.bytes -= bytes,
                Err(mpsc::TrySendError::Full(job)) => {
                    self.required.push_front((job, arrived));
                    break;
                }
                Err(mpsc::TrySendError::Disconnected(_)) => {
                    anyhow::bail!("The transcription worker closed.")
                }
            }
        }
        Ok(())
    }

    fn full(&self) -> bool {
        self.bytes >= 8 * 1024 * 1024 || self.required.len() >= 128
    }

    fn advance_boundary(&mut self, cut: u64) -> bool {
        if cut == self.boundary {
            return false;
        }
        self.boundary = cut;
        self.required.retain(|(job, _)| job.delivery.is_some());
        self.bytes = self.required.iter().map(|(job, _)| job.bytes()).sum();
        true
    }

    fn delayed(&self) -> bool {
        self.required
            .front()
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(2))
    }

    fn draft(&self, audio: &[u8], paragraph: bool) -> Result<bool> {
        if !self.required.is_empty() {
            return Ok(false);
        }
        match self.tx.try_send(Job {
            boundary: self.boundary,
            audio: audio.to_vec(),
            final_text: false,
            paragraph,
            delivery: None,
        }) {
            Ok(()) => Ok(true),
            Err(mpsc::TrySendError::Full(_)) => Ok(false),
            Err(mpsc::TrySendError::Disconnected(_)) => {
                anyhow::bail!("The transcription worker closed.")
            }
        }
    }

    // Blocking delivery is safe only AFTER WASAPI has stopped.
    fn finish(self) -> Result<()> {
        for (job, _) in self.required {
            self.tx
                .send(job)
                .context("The transcription worker closed")?;
        }
        Ok(())
    }
}

pub(crate) fn has_signal(pcm: &[u8]) -> bool {
    // Ignore near-zero PCM dither (roughly below -66 dBFS).
    pcm.chunks_exact(2)
        .any(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs() > 16)
}

#[derive(Default)]
struct PlaybackMonitor {
    packet: Option<Instant>,
    signal: Option<Instant>,
    reported: Option<&'static str>,
}

impl PlaybackMonitor {
    fn observe(&mut self, now: Instant, signal: bool) {
        self.packet = Some(now);
        if signal {
            self.signal = Some(now);
        }
    }

    fn transition(&mut self, start: Instant, now: Instant) -> Option<&'static str> {
        let window = Duration::from_secs(5);
        let recent = |t: Option<Instant>| t.is_some_and(|t| now.duration_since(t) < window);
        let state = if recent(self.signal) {
            "Receiving playback audio..."
        } else if now.duration_since(start) < window {
            return None;
        } else if recent(self.packet) {
            "Playback packets are silent or too quiet."
        } else {
            "No playback packets from Windows."
        };
        (self.reported.replace(state) != Some(state)).then_some(state)
    }
}

pub enum Update {
    Ready,
    Backend(String),
    Language(&'static str),
    Delivery(String),
    Activity(&'static str),
    Backlog(&'static str),
    Draft(String, Language),
    Text(String, bool, Language),
    Incomplete(String, CaptionStage),
    Done(Result<()>),
}

#[derive(Clone, Copy)]
pub enum CaptionStage {
    Draft,
    Final(bool),
    Shortcut,
}

pub fn clean_passage(
    passage: Passage,
    stage: CaptionStage,
    emit: &impl Fn(Update),
) -> Option<String> {
    match passage {
        Passage::NoVoice => Some(String::new()),
        Passage::Clean(text) => Some(text),
        Passage::DisplayOnly(text) => {
            match stage {
                CaptionStage::Shortcut => emit(Update::Delivery(
                    "Incomplete speech text; nothing typed.".into(),
                )),
                _ => emit(Update::Incomplete(text, stage)),
            }
            None
        }
    }
}

pub fn run(
    target: AudioSource,
    boundary: Arc<AtomicU64>,
    shortcut_only: bool,
    stop: Arc<AtomicBool>,
    source: Source,
    spoken: std::sync::Arc<std::sync::Mutex<crate::preferences::Spoken>>,
    publish: impl Fn(Option<u64>, Update) + Sync,
) -> Result<()> {
    let emit = |update| publish(None, update);
    let root = std::env::current_exe()?
        .parent()
        .context("Missing application directory")?
        .to_owned();
    let model = root.join("ggml-base.bin");
    ensure!(
        root.join("engine").is_dir() && model.is_file(),
        "Keep the engine folder and ggml-base.bin beside StolasCaptions.exe."
    );
    let mut engine = if shortcut_only {
        None
    } else {
        Some(Engine::load(&root)?)
    };
    let default_ms = if engine
        .as_ref()
        .is_some_and(|e| e.backend.starts_with("CUDA:"))
    {
        "600"
    } else {
        "1200"
    };
    let ms = std::env::args()
        .find_map(|s| s.strip_prefix("--draft-ms=").map(str::to_owned))
        .unwrap_or_else(|| default_ms.into())
        .parse::<usize>()?;
    ensure!(
        [600, 900, 1200].contains(&ms),
        "Draft interval must be 600, 900 or 1200 ms."
    );
    let step = SECOND * ms / 1000;
    let (tx, rx) = mpsc::sync_channel::<Job>(0);
    let draft_busy = AtomicBool::new(false);
    thread::scope(|s| {
        let capture_worker = s.spawn(|| {
            capture(
                &target,
                &boundary,
                &stop,
                tx,
                &draft_busy,
                step,
                &source,
                shortcut_only,
                &emit,
            )
        });
        let decoded = (|| -> Result<()> {
            // Dedicated holds buffer timestamped clips while the decoder initializes.
            let mut engine = match engine.take() {
                Some(e) => e,
                None => Engine::load(&root)?,
            };
            emit(Update::Backend(engine.backend.clone()));
            let mut context = String::new();
            let mut context_language = None;
            let mut draft_language = None;
            let mut last_estimate = None;
            let mut trusted_language = None;
            let mut preview = Preview::default();
            let mut last_mode = None;
            let mut shortcut_language = None;
            let mut last_hold_decode: Option<(crate::hold_to_type::ClipKey, Language, String)> =
                None;
            let mut last_empty_draft = None;
            let mut previous_boundary = 0;
            for job in &rx {
                let current = boundary.load(Ordering::Acquire);
                if job.delivery.is_none() && job.boundary != current {
                    if !job.final_text {
                        draft_busy.store(false, Ordering::Release);
                    }
                    continue;
                }
                let mode = *spoken
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Spoken-language setting unavailable"))?;
                let mode_changed = last_mode.replace(mode) != Some(mode);
                if mode_changed || previous_boundary != current {
                    last_empty_draft = None;
                    context.clear();
                    context_language = None;
                    if mode_changed {
                        shortcut_language = None;
                        last_hold_decode = None;
                    }
                    previous_boundary = current;
                    draft_language = None;
                    last_estimate = None;
                    trusted_language = None;
                    preview = Preview::default();
                }
                if let Some(clip) = job.delivery {
                    if !clip.is_valid() {
                        continue;
                    }
                    // A release with no additional samples needs no second model pass.
                    let cached = last_hold_decode
                        .take()
                        .filter(|(k, _, _)| !clip.provisional && clip.matches(k));
                    let decoded = if let Some((_, lang, text)) = cached {
                        Ok((lang, Passage::Clean(text)))
                    } else {
                        engine.decode(
                            &clip.pcm,
                            mode.fixed(),
                            shortcut_language.or(context_language),
                            "",
                        )
                    };
                    if decoded.is_err() {
                        clip.cancel();
                    }
                    let (language, text) = decoded?;
                    if clip.provisional && matches!(text, Passage::DisplayOnly(_)) {
                        continue;
                    }
                    if matches!(text, Passage::DisplayOnly(_)) {
                        clip.cancel();
                    }
                    let Some(text) = clean_passage(text, CaptionStage::Shortcut, &emit) else {
                        continue;
                    };
                    if !clip.provisional && !text.is_empty() {
                        shortcut_language = Some(language);
                    }
                    if clip.provisional {
                        last_hold_decode = Some((clip.key(), language, text.clone()));
                    }
                    if let Err(e) = source.deliver(clip, text) {
                        emit(Update::Delivery(format!("{e:#}")));
                    }
                    continue;
                }
                if job.paragraph {
                    context.clear();
                }
                let emit = |update| publish(Some(job.boundary), update);
                // A short fragment may not distinguish the languages. Wait for 1.2 s
                // for the first estimate and always reconsider on the final passage.
                let early = !job.final_text && job.audio.len() < SECOND * 6 / 5;
                if early
                    && mode.fixed().is_none()
                    && (trusted_language.is_none() || default_ms != "600")
                {
                    draft_busy.store(false, Ordering::Release);
                    continue;
                }
                let known = if job.final_text {
                    None
                } else if early {
                    trusted_language
                } else {
                    draft_language
                };
                let window = if job.final_text {
                    Some((0, job.audio.len(), false))
                } else {
                    preview.window(&job.audio)
                };
                let Some((start, end, cut)) = window else {
                    draft_busy.store(false, Ordering::Release);
                    continue;
                };
                let prior = last_estimate.or(context_language);
                let (language, text) = engine.decode(
                    &job.audio[start..end],
                    mode.fixed().or(known),
                    prior,
                    if early || prior != context_language {
                        ""
                    } else {
                        &context
                    },
                )?;
                let stage = if job.final_text {
                    CaptionStage::Final(job.paragraph)
                } else {
                    CaptionStage::Draft
                };
                let no_voice = matches!(text, Passage::NoVoice);
                let empty_status = if no_voice {
                    "Playback received; no voice detected."
                } else {
                    "Voice detected; no words recognized."
                };
                let Some(text) = clean_passage(text, stage, &emit) else {
                    if job.final_text {
                        preview = Preview::default();
                        draft_language = None;
                        last_estimate = None;
                        trusted_language = None;
                        context.clear();
                    } else {
                        preview = Preview::default();
                        draft_busy.store(false, Ordering::Release);
                    }
                    continue;
                };
                if !early && !text.is_empty() {
                    emit(Update::Language(language.label()));
                }
                if job.final_text {
                    last_empty_draft = None;
                    draft_language = None;
                    last_estimate = None;
                    preview = Preview::default();
                    trusted_language = (engine.language_confident
                        && job.audio.len() >= 2 * SECOND
                        && text.split_whitespace().count() >= 3)
                        .then_some(language);
                    if text.is_empty() {
                        emit(Update::Draft(String::new(), language));
                        emit(Update::Activity(empty_status));
                    } else {
                        let words: Vec<_> = text.split_whitespace().collect();
                        context = words[words.len().saturating_sub(32)..].join(" ");
                        context_language = Some(language);
                        emit(Update::Text(text, job.paragraph, language));
                    }
                } else {
                    if text.is_empty() {
                        if last_empty_draft.replace(empty_status) != Some(empty_status) {
                            emit(Update::Activity(empty_status));
                        }
                    } else if last_empty_draft.take().is_some() {
                        emit(Update::Activity("Receiving playback audio..."));
                    }
                    if !text.is_empty() && !early {
                        last_estimate = Some(language);
                    }
                    if job.audio.len() >= SECOND * 2
                        && engine.language_confident
                        && !text.is_empty()
                    {
                        draft_language = Some(language);
                    }
                    if let Some(text) = preview.update(&text, end, cut) {
                        emit(Update::Draft(text, language));
                    }
                    draft_busy.store(false, Ordering::Release);
                }
            }
            Ok(())
        })();
        if decoded.is_err() {
            source.seal(true);
            stop.store(true, Ordering::Release);
        }
        drop(rx);
        let captured = capture_worker
            .join()
            .map_err(|_| anyhow::anyhow!("Capture worker stopped unexpectedly."))?;
        decoded.and(captured)
    })
}

fn capture(
    target: &AudioSource,
    boundary: &AtomicU64,
    stop: &AtomicBool,
    tx: mpsc::SyncSender<Job>,
    draft_busy: &AtomicBool,
    step: usize,
    source: &Source,
    shortcut_only: bool,
    emit: impl Fn(Update),
) -> Result<()> {
    wasapi::initialize_mta()
        .ok()
        .context("Cannot initialize Windows audio")?;
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            wasapi::deinitialize();
        }
    }
    let _apartment = Apartment;
    let process = target.open_window()?;
    let window_exited = || {
        process
            .as_ref()
            .map(exited)
            .transpose()
            .map(|v| v.unwrap_or(false))
    };
    let (pid, include_tree) = target.loopback_tree();
    let mut client = AudioClient::new_application_loopback_client(pid, include_tree).context(
        "Cannot open the selected playback source (Windows build 20348 or later required)",
    )?;
    let format = WaveFormat::new(16, 16, SampleType::Int, RATE as usize, 1, None);
    client
        .initialize_client(
            &format,
            Direction::Capture,
            StreamMode::EventsShared {
                autoconvert: false,
                buffer_duration_hns: 200_000,
            },
            None,
        )
        .context("Windows refused 16 kHz mono app capture")?;
    let event = client.set_get_eventhandle()?;
    let capture = client.get_audiocaptureclient()?;
    if stop.load(Ordering::Acquire) || shortcut_only && !source.held() {
        return Ok(());
    }
    ensure!(
        !window_exited()?,
        "The selected app closed before capture started."
    );
    client.start_stream()?;
    source.ready();
    emit(Update::Ready);
    let start = Instant::now();
    let mut monitor = PlaybackMonitor::default();
    let mut pending = Vec::with_capacity(BLOCK);
    let mut next_preview = step;
    let mut paragraph = false;
    let mut last_voice = None::<Instant>;
    let mut packet = Vec::new();
    let mut pre_roll = VecDeque::<u8>::new();
    let mut backlog = Backlog::new(tx);
    let mut discard_unstamped = false;
    let mut delayed = false;
    let mut capacity_stop = false;
    let captured = (|| -> Result<bool> {
        Ok(loop {
            if stop.load(Ordering::Acquire) {
                break true;
            }
            if window_exited()? {
                break false;
            }
            match event.wait_for_event(100) {
                Ok(()) => {
                    while let Some(n) = capture.get_next_packet_size()?.filter(|&n| n > 0) {
                        packet.resize(n as usize * 2, 0);
                        let (frames, info) = capture.read_from_device(&mut packet)?;
                        if frames == 0 {
                            break;
                        }
                        let bytes = &packet[..frames as usize * 2];
                        if !info.flags.timestamp_error && info.timestamp != 0 {
                            source.packet(info.timestamp, bytes);
                        }
                        if shortcut_only {
                            if stop.load(Ordering::Acquire) {
                                break;
                            }
                            continue;
                        }
                        let cut = boundary.load(Ordering::Acquire);
                        if backlog.advance_boundary(cut) {
                            pending.clear();
                            pre_roll.clear();
                            last_voice = None;
                            monitor = PlaybackMonitor::default();
                            next_preview = step;
                            paragraph = false;
                            discard_unstamped = true;
                        }
                        let bytes = after_boundary(
                            bytes,
                            cut,
                            info.timestamp,
                            !info.flags.timestamp_error,
                            discard_unstamped,
                        );
                        if bytes.is_empty() {
                            continue;
                        }
                        let signal = has_signal(bytes);
                        monitor.observe(Instant::now(), signal);
                        if signal {
                            if pending.is_empty() {
                                pending.extend(pre_roll.drain(..));
                                paragraph = last_voice
                                    .is_some_and(|t| t.elapsed() >= Duration::from_secs(2));
                            }
                            last_voice = Some(Instant::now());
                        }
                        if signal || !pending.is_empty() {
                            pending.extend_from_slice(bytes);
                        } else {
                            let keep = SECOND / 5;
                            pre_roll.extend(&bytes[bytes.len().saturating_sub(keep)..]);
                            pre_roll.drain(..pre_roll.len().saturating_sub(keep));
                        }
                        if pending.len() >= BLOCK {
                            // Prefer a quiet frame near the limit; carry subsequent audio into the next decode.
                            let split = (16 * SECOND..pending.len() - 320)
                                .step_by(320)
                                .rfind(|&i| !has_signal(&pending[i.saturating_sub(3200)..i + 320]))
                                .unwrap_or(BLOCK);
                            let rest = pending.split_off(split);
                            flush(&mut pending, &mut backlog, paragraph);
                            pending = rest;
                            paragraph = false;
                            next_preview = pending.len() + step;
                        } else if pending.len() >= next_preview
                            && !draft_busy.swap(true, Ordering::AcqRel)
                        {
                            if !backlog.draft(&pending, paragraph)? {
                                draft_busy.store(false, Ordering::Release);
                            }
                            next_preview = pending.len() + step;
                        }
                        if stop.load(Ordering::Acquire) || backlog.full() {
                            break;
                        }
                    }
                    discard_unstamped = false;
                }
                Err(WasapiError::EventTimeout) => (),
                Err(e) => return Err(e.into()),
            }
            deliver_clips(source, false, &mut backlog, &emit)?;
            if shortcut_only && source.finish_if_empty() {
                break true;
            }
            if !pending.is_empty()
                && monitor
                    .signal
                    .is_some_and(|t| t.elapsed() >= Duration::from_millis(1100))
            {
                flush(&mut pending, &mut backlog, paragraph);
                next_preview = step;
            }
            backlog.pump()?;
            if backlog.full() {
                capacity_stop = true;
                break false;
            }
            let now_delayed = backlog.delayed();
            if now_delayed != delayed {
                delayed = now_delayed;
                emit(Update::Backlog(if delayed {
                    "Catching up. Confirmed audio is buffered; drafts may pause."
                } else {
                    ""
                }));
            }
            if let Some(message) = monitor.transition(start, Instant::now()) {
                emit(Update::Activity(message));
            }
        })
    })();
    let stopped = client.stop_stream();
    drop(capture);
    drop(client);
    if capacity_stop {
        emit(Update::Backlog(
            "Capture stopped at the buffer limit. Finishing already captured audio.",
        ));
    }
    deliver_clips(source, true, &mut backlog, &emit)?;
    flush(&mut pending, &mut backlog, paragraph);
    backlog.finish()?;
    let stopped_by_user = captured?;
    stopped?;
    ensure!(
        !capacity_stop,
        "Capture stopped at the buffer limit. Buffered audio was processed; no new audio was captured after that point."
    );
    ensure!(
        stopped_by_user,
        "The selected app closed. Its final transcript is still available to copy."
    );
    Ok(())
}

// WASAPI timestamps and the reset cursor use 100 ns units. Preserve the
// suffix of a packet spanning Clear, without clipping hold-to-type deliveries.
fn after_boundary(pcm: &[u8], cut: u64, stamp: u64, valid: bool, draining: bool) -> &[u8] {
    if cut == 0 {
        return pcm;
    }
    if !valid || stamp == 0 {
        return if draining { &[] } else { pcm };
    }
    let skip = cut
        .saturating_sub(stamp)
        .div_ceil(10_000_000 / u64::from(RATE))
        .min((pcm.len() / 2) as u64);
    &pcm[skip as usize * 2..]
}

fn flush(pending: &mut Vec<u8>, queue: &mut Backlog, paragraph: bool) {
    if has_signal(pending) {
        queue.push(Job {
            boundary: queue.boundary,
            delivery: None,
            audio: mem::take(pending),
            final_text: true,
            paragraph,
        });
    } else {
        pending.clear();
    }
}

fn deliver_clips(
    source: &Source,
    finish: bool,
    queue: &mut Backlog,
    emit: &impl Fn(Update),
) -> Result<()> {
    let (clips, notes) = source.drain(source.timestamp(), finish);
    for note in notes {
        emit(Update::Delivery(note));
    }
    for clip in clips {
        queue.push(Job {
            boundary: queue.boundary,
            audio: Vec::new(),
            paragraph: false,
            final_text: true,
            delivery: Some(clip),
        });
    }
    if !finish
        && queue.required.is_empty()
        && let Some(clip) = source.preview_clip()
    {
        // No draft backlog: if the decoder is busy, try the next fresh snapshot.
        if let Err(mpsc::TrySendError::Disconnected(_)) = queue.tx.try_send(Job {
            boundary: queue.boundary,
            delivery: Some(clip),
            audio: Vec::new(),
            final_text: false,
            paragraph: false,
        }) {
            anyhow::bail!("The transcription worker closed.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod overload_tests {
    use super::*;

    #[test]
    fn reset_splits_packets_at_the_first_new_frame() {
        let pcm = [10, 0, 20, 0, 30, 0, 40, 0];
        assert_eq!(after_boundary(&pcm, 1001, 375, true, false), &pcm[4..]);
        assert!(after_boundary(&pcm, 3000, 375, true, false).is_empty());
        assert!(after_boundary(&pcm, 1000, 0, false, true).is_empty());
        assert_eq!(after_boundary(&pcm, 1000, 0, false, false), &pcm);
        let (tx, rx) = mpsc::sync_channel(2);
        let mut queue = Backlog::new(tx);
        flush(&mut vec![9; 4000], &mut queue, false);
        queue.push(Job {
            boundary: 0,
            delivery: Some(Clip::fixture(vec![1; 16])),
            audio: Vec::new(),
            final_text: true,
            paragraph: false,
        });
        assert!(queue.advance_boundary(1000));
        flush(&mut vec![8; 4000], &mut queue, false);
        queue.finish().unwrap();
        assert!(rx.recv().unwrap().delivery.is_some());
        let next = rx.recv().unwrap();
        assert_eq!((next.boundary, next.audio[0]), (1000, 8));
        assert!(rx.recv().is_err());
    }

    #[test]
    fn startup_silence_is_reported_without_prior_signal_and_recovers() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut m = PlaybackMonitor::default();
        assert_eq!(m.transition(start, at(4)), None);
        assert_eq!(
            m.transition(start, at(5)),
            Some("No playback packets from Windows.")
        );
        m.observe(at(6), has_signal(&[0, 0, 8, 0]));
        assert_eq!(
            m.transition(start, at(6)),
            Some("Playback packets are silent or too quiet.")
        );
        assert_eq!(m.transition(start, at(7)), None);
        m.observe(at(8), has_signal(&[0, 64]));
        assert_eq!(
            m.transition(start, at(8)),
            Some("Receiving playback audio...")
        );
        assert_eq!(
            m.transition(start, at(13)),
            Some("No playback packets from Windows.")
        );
    }

    #[test]
    fn burst_survives_stalled_decoder() {
        let (tx, rx) = mpsc::sync_channel(0);
        let mut backlog = Backlog::new(tx);
        for id in 1u8..=12 {
            if id % 2 == 0 {
                backlog.push(Job {
                    boundary: backlog.boundary,
                    delivery: Some(Clip::fixture(vec![id; 3200])),
                    audio: vec![],
                    final_text: true,
                    paragraph: false,
                });
            } else {
                flush(&mut vec![id; 3200], &mut backlog, false);
            }
            backlog.pump().unwrap();
            assert!(!backlog.draft(&[0; 32], false).unwrap());
        }
        flush(&mut vec![0; 3200], &mut backlog, false);
        assert_eq!(backlog.bytes, 12 * 3200);
        backlog.required.front_mut().unwrap().1 -= Duration::from_secs(3);
        assert!(backlog.delayed());
        let reader = thread::spawn(move || {
            rx.iter()
                .map(|j| {
                    (
                        j.final_text,
                        j.delivery.map_or_else(|| j.audio[0], |c| c.pcm[0]),
                    )
                })
                .collect::<Vec<_>>()
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while !backlog.required.is_empty() {
            backlog.pump().unwrap();
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        assert_eq!(backlog.bytes, 0);
        assert!(!backlog.delayed());
        while !backlog.draft(&[13; 32], false).unwrap() {
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        flush(&mut vec![14; 32], &mut backlog, false);
        backlog.finish().unwrap();
        let mut expected = (1..=12).map(|id| (true, id)).collect::<Vec<_>>();
        expected.extend([(false, 13), (true, 14)]);
        assert_eq!(reader.join().unwrap(), expected);
    }

    #[test]
    fn both_capacity_limits_preserve_the_triggering_job_and_stop_tail() {
        for size in [2, BLOCK] {
            let (tx, rx) = mpsc::sync_channel(0);
            let mut queue = Backlog::new(tx);
            let mut n = 0;
            while !queue.full() {
                n += 1;
                flush(&mut vec![n; size], &mut queue, false);
            }
            assert_eq!(
                n as usize,
                if size == 2 {
                    128
                } else {
                    (8usize * 1024 * 1024).div_ceil(size)
                }
            );
            flush(&mut vec![200; 16], &mut queue, false);
            let worker = thread::spawn(move || rx.iter().map(|j| j.audio[0]).collect::<Vec<_>>());
            queue.finish().unwrap();
            assert_eq!(
                worker.join().unwrap(),
                (1..=n).chain([200]).collect::<Vec<_>>()
            );
        }
    }
}
