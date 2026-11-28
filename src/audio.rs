use crate::{
    engine::Engine,
    hold_to_type::{Clip, Source},
    preview::Preview,
    targets::{Target, exited},
};
use anyhow::{Context, Result, ensure};
use std::{
    mem,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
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
    delivery: Option<Clip>,
    audio: Vec<u8>,
    final_text: bool,
    paragraph: bool,
}

pub(crate) fn has_signal(pcm: &[u8]) -> bool {
    // Ignore near-zero PCM dither (roughly below -66 dBFS).
    pcm.chunks_exact(2)
        .any(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs() > 16)
}

pub enum Update {
    Ready,
    Backend(String),
    Language(&'static str),
    Delivery(String),
    Activity(&'static str),
    Draft(String),
    Text(String, bool),
    Done(Result<()>),
}

pub fn run(
    target: Target,
    stop: Arc<AtomicBool>,
    source: Source,
    emit: impl Fn(Update) + Sync,
) -> Result<()> {
    let root = std::env::current_exe()?
        .parent()
        .context("Missing application directory")?
        .to_owned();
    let model = root.join("ggml-base.bin");
    ensure!(
        root.join("engine").is_dir() && model.is_file(),
        "Keep the engine folder and ggml-base.bin beside WindowTranscriber.exe."
    );
    let mut engine = Engine::load(&root)?;
    let default_ms = if engine.backend.starts_with("CUDA:") {
        "600"
    } else {
        "1200"
    };
    emit(Update::Backend(engine.backend.clone()));
    let ms = std::env::args()
        .find_map(|s| s.strip_prefix("--draft-ms=").map(str::to_owned))
        .unwrap_or_else(|| default_ms.into())
        .parse::<usize>()?;
    ensure!(
        [600, 900, 1200].contains(&ms),
        "Draft interval must be 600, 900 or 1200 ms."
    );
    let step = SECOND * ms / 1000;
    let (tx, rx) = mpsc::sync_channel::<Job>(4);
    let draft_busy = AtomicBool::new(false);
    thread::scope(|s| {
        let capture_worker =
            s.spawn(|| capture(&target, &stop, tx, &draft_busy, step, &source, &emit));
        let decoded = (|| -> Result<()> {
            let mut context = String::new();
            let mut context_language = None;
            let mut draft_language = None;
            let mut trusted_language = None;
            let mut preview = Preview::default();
            for job in &rx {
                if let Some(clip) = job.delivery {
                    let (_, text) = engine.decode(&clip.pcm, None, None, "")?;
                    if let Err(e) = source.deliver(clip, text) {
                        emit(Update::Delivery(format!("{e:#}")));
                    }
                    continue;
                }
                if job.paragraph {
                    context.clear();
                }
                // A short fragment may not distinguish the languages. Wait for 1.2 s
                // for the first estimate and always reconsider on the final passage.
                let early = !job.final_text && job.audio.len() < SECOND * 6 / 5;
                if early && (trusted_language.is_none() || default_ms != "600") {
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
                let (language, text) = engine.decode(
                    &job.audio[start..end],
                    known,
                    context_language,
                    if early { "" } else { &context },
                )?;
                if !early {
                    emit(Update::Language(language.label()));
                }
                if job.final_text {
                    draft_language = None;
                    preview = Preview::default();
                    trusted_language = (engine.language_confident
                        && job.audio.len() >= 2 * SECOND
                        && text.split_whitespace().count() >= 3)
                        .then_some(language);
                    if text.is_empty() {
                        emit(Update::Draft(String::new()));
                        emit(Update::Activity(
                            "Audio received, but no speech recognized.",
                        ));
                    } else {
                        let words: Vec<_> = text.split_whitespace().collect();
                        context = words[words.len().saturating_sub(32)..].join(" ");
                        context_language = Some(language);
                        emit(Update::Text(text, job.paragraph));
                    }
                } else {
                    if job.audio.len() >= SECOND * 2 {
                        draft_language = Some(language);
                    }
                    if let Some(text) = preview.update(&text, end, cut) {
                        emit(Update::Draft(text));
                    }
                    draft_busy.store(false, Ordering::Release);
                }
            }
            Ok(())
        })();
        if decoded.is_err() {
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
    target: &Target,
    stop: &AtomicBool,
    tx: mpsc::SyncSender<Job>,
    draft_busy: &AtomicBool,
    step: usize,
    source: &Source,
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
    let process = target.open()?;
    let mut client = AudioClient::new_application_loopback_client(target.pid, true)
        .context("Cannot open this app's audio (Windows build 20348 or later required)")?;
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
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    ensure!(
        !exited(&process)?,
        "The selected app closed before capture started."
    );
    client.start_stream()?;
    emit(Update::Ready);
    let mut last_signal = None;
    let mut pending = Vec::with_capacity(BLOCK);
    let mut next_preview = step;
    let mut paragraph = false;
    let mut last_voice = None::<Instant>;
    let mut packet = Vec::new();
    let stopped_by_user = loop {
        if stop.load(Ordering::Acquire) {
            break true;
        }
        if exited(&process)? {
            break false;
        }
        match event.wait_for_event(100) {
            Ok(()) => {
                while let Some(n) = capture.get_next_packet_size()?.filter(|&n| n > 0) {
                    packet.resize(n as usize * 2, 0);
                    let (frames, info) = capture.read_from_device(&mut packet)?;
                    let bytes = &packet[..frames as usize * 2];
                    if !info.flags.timestamp_error && info.timestamp != 0 {
                        source.packet(info.timestamp, bytes);
                    }
                    let signal = has_signal(bytes);
                    if signal {
                        if pending.is_empty() {
                            paragraph =
                                last_voice.is_some_and(|t| t.elapsed() >= Duration::from_secs(2));
                        }
                        last_voice = Some(Instant::now());
                        if last_signal.is_none() {
                            emit(Update::Activity("Receiving app audio..."));
                        }
                        last_signal = Some(Instant::now());
                    }
                    if signal || !pending.is_empty() {
                        pending.extend_from_slice(bytes);
                    }
                    if pending.len() >= BLOCK {
                        // Prefer a quiet frame near the limit; carry subsequent audio into the next decode.
                        let split = (16 * SECOND..pending.len() - 320)
                            .step_by(320)
                            .rfind(|&i| !has_signal(&pending[i.saturating_sub(3200)..i + 320]))
                            .unwrap_or(BLOCK);
                        let rest = pending.split_off(split);
                        flush(&mut pending, &tx, paragraph)?;
                        pending = rest;
                        paragraph = false;
                        next_preview = pending.len() + step;
                    } else if pending.len() >= next_preview
                        && !draft_busy.swap(true, Ordering::AcqRel)
                    {
                        if tx
                            .try_send(Job {
                                delivery: None,
                                audio: pending.clone(),
                                final_text: false,
                                paragraph,
                            })
                            .is_err()
                        {
                            draft_busy.store(false, Ordering::Release);
                        }
                        next_preview = pending.len() + step;
                    }
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                }
            }
            Err(WasapiError::EventTimeout) => (),
            Err(e) => return Err(e.into()),
        }
        deliver_clips(source, false, &tx, &emit)?;
        if !pending.is_empty()
            && last_signal.is_some_and(|t| t.elapsed() >= Duration::from_millis(1100))
        {
            flush(&mut pending, &tx, paragraph)?;
            next_preview = step;
        }
        if last_signal.is_some_and(|t| t.elapsed() >= Duration::from_secs(5)) {
            last_signal = None;
            emit(Update::Activity(
                "No audio from this app. Check that the video is playing and unmuted.",
            ));
        }
    };
    client.stop_stream()?;
    deliver_clips(source, true, &tx, &emit)?;
    if has_signal(&pending) {
        tx.send(Job {
            delivery: None,
            audio: pending,
            final_text: true,
            paragraph,
        })
        .context("The transcription worker closed")?;
    }
    ensure!(
        stopped_by_user,
        "The selected app closed. Its final transcript is still available to copy."
    );
    Ok(())
}

fn flush(pending: &mut Vec<u8>, tx: &mpsc::SyncSender<Job>, paragraph: bool) -> Result<()> {
    if has_signal(pending) {
        tx.try_send(Job {
            delivery: None,
            audio: mem::take(pending),
            final_text: true,
            paragraph,
        })
        .map_err(|e| match e {
            mpsc::TrySendError::Full(_) => {
                anyhow::anyhow!("Transcription fell behind. Close CPU-intensive apps and restart.")
            }
            mpsc::TrySendError::Disconnected(_) => {
                anyhow::anyhow!("The transcription worker closed.")
            }
        })?;
    } else {
        pending.clear();
    }
    Ok(())
}

fn deliver_clips(
    source: &Source,
    finish: bool,
    tx: &mpsc::SyncSender<Job>,
    emit: &impl Fn(Update),
) -> Result<()> {
    let (clips, notes) = source.drain(source.timestamp(), finish);
    for note in notes {
        emit(Update::Delivery(note));
    }
    for clip in clips {
        tx.try_send(Job {
            audio: Vec::new(),
            paragraph: false,
            final_text: true,
            delivery: Some(clip),
        })
        .context("Transcription fell behind during shortcut delivery.")?;
    }
    Ok(())
}
