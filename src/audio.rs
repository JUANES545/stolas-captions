use crate::{
    engine::Engine,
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
const BLOCK: usize = RATE as usize * 2 * 5;
const PREVIEW_STEP: usize = RATE as usize * 2 * 6 / 5;

struct Job {
    audio: Vec<u8>,
    final_text: bool,
}

fn has_signal(pcm: &[u8]) -> bool {
    // Ignore near-zero PCM dither (roughly below -66 dBFS).
    pcm.chunks_exact(2)
        .any(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs() > 16)
}

pub enum Update {
    Ready,
    Activity(&'static str),
    Draft(String),
    Text(String),
    Done(Result<()>),
}

pub fn run(target: Target, stop: Arc<AtomicBool>, emit: impl Fn(Update) + Sync) -> Result<()> {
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
    let (tx, rx) = mpsc::sync_channel::<Job>(4);
    let draft_busy = AtomicBool::new(false);
    thread::scope(|s| {
        let capture_worker = s.spawn(|| capture(&target, &stop, tx, &draft_busy, &emit));
        let decoded = (|| -> Result<()> {
            for job in &rx {
                let text = engine.decode(&job.audio)?;
                if job.final_text {
                    if text.is_empty() {
                        emit(Update::Draft(String::new()));
                        emit(Update::Activity(
                            "Audio received, but no speech recognized.",
                        ));
                    } else {
                        emit(Update::Text(text));
                    }
                } else {
                    emit(Update::Draft(text));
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
    let mut next_preview = PREVIEW_STEP;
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
                    let (frames, _) = capture.read_from_device(&mut packet)?;
                    let bytes = &packet[..frames as usize * 2];
                    let signal = has_signal(bytes);
                    if signal {
                        if last_signal.is_none() {
                            emit(Update::Activity("Receiving app audio..."));
                        }
                        last_signal = Some(Instant::now());
                    }
                    if signal || !pending.is_empty() {
                        pending.extend_from_slice(bytes);
                    }
                    if pending.len() >= BLOCK {
                        flush(&mut pending, &tx)?;
                        next_preview = PREVIEW_STEP;
                    } else if pending.len() >= next_preview
                        && !draft_busy.swap(true, Ordering::AcqRel)
                    {
                        if tx
                            .try_send(Job {
                                audio: pending.clone(),
                                final_text: false,
                            })
                            .is_err()
                        {
                            draft_busy.store(false, Ordering::Release);
                        }
                        next_preview = pending.len() + PREVIEW_STEP;
                    }
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                }
            }
            Err(WasapiError::EventTimeout) => (),
            Err(e) => return Err(e.into()),
        }
        if !pending.is_empty()
            && last_signal.is_some_and(|t| t.elapsed() >= Duration::from_millis(550))
        {
            flush(&mut pending, &tx)?;
            next_preview = PREVIEW_STEP;
        }
        if last_signal.is_some_and(|t| t.elapsed() >= Duration::from_secs(5)) {
            last_signal = None;
            emit(Update::Activity(
                "No audio from this app. Check that the video is playing and unmuted.",
            ));
        }
    };
    client.stop_stream()?;
    if has_signal(&pending) {
        tx.send(Job {
            audio: pending,
            final_text: true,
        })
        .context("The transcription worker closed")?;
    }
    ensure!(
        stopped_by_user,
        "The selected app closed. Its final transcript is still available to copy."
    );
    Ok(())
}

fn flush(pending: &mut Vec<u8>, tx: &mpsc::SyncSender<Job>) -> Result<()> {
    if has_signal(pending) {
        tx.try_send(Job {
            audio: mem::take(pending),
            final_text: true,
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
