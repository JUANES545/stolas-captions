use crate::targets::{Target, exited};
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::Write,
    mem,
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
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

pub enum Update {
    Ready,
    Text(String),
    Done(Result<()>),
}

pub fn run(target: Target, stop: Arc<AtomicBool>, emit: impl Fn(Update) + Sync) -> Result<()> {
    let root = std::env::current_exe()?
        .parent()
        .context("Missing application directory")?
        .to_owned();
    let cli = root.join("engine").join("whisper-cli.exe");
    let model = root.join("ggml-base.bin");
    ensure!(
        cli.is_file() && model.is_file(),
        "Keep the engine folder and ggml-base.bin beside WindowTranscriber.exe."
    );
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(4);
    thread::scope(|s| {
        let decoder = s.spawn(|| -> Result<()> {
            for block in rx {
                match decode(&cli, &model, block) {
                    Ok(text) if !text.is_empty() => emit(Update::Text(text)),
                    Ok(_) => (),
                    Err(e) => {
                        stop.store(true, Ordering::Release);
                        return Err(e);
                    }
                }
            }
            Ok(())
        });
        let result = capture(&target, &stop, tx, || emit(Update::Ready));
        decoder
            .join()
            .map_err(|_| anyhow::anyhow!("The transcription worker stopped unexpectedly."))??;
        result
    })
}

fn capture(
    target: &Target,
    stop: &AtomicBool,
    tx: mpsc::SyncSender<Vec<u8>>,
    ready: impl FnOnce(),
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
    ready();
    let mut pending = Vec::with_capacity(BLOCK);
    let mut last = Instant::now();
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
                    pending.extend_from_slice(&packet[..frames as usize * 2]);
                    if pending.len() >= BLOCK {
                        flush(&mut pending, &tx)?;
                        last = Instant::now();
                    }
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                }
            }
            Err(WasapiError::EventTimeout) => (),
            Err(e) => return Err(e.into()),
        }
        if last.elapsed() >= Duration::from_secs(5) {
            flush(&mut pending, &tx)?;
            last = Instant::now();
        }
    };
    client.stop_stream()?;
    if pending.iter().any(|&b| b != 0) {
        tx.send(pending)
            .context("The transcription worker closed")?;
    }
    ensure!(
        stopped_by_user,
        "The selected app closed. Its final transcript is still available to copy."
    );
    Ok(())
}

fn flush(pending: &mut Vec<u8>, tx: &mpsc::SyncSender<Vec<u8>>) -> Result<()> {
    if pending.iter().any(|&b| b != 0) {
        tx.try_send(mem::take(pending)).map_err(|e| match e {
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

fn decode(cli: &Path, model: &Path, mut pcm: Vec<u8>) -> Result<String> {
    pcm.resize(pcm.len().max(RATE as usize * 2 + 3200), 0);
    let len = u32::try_from(pcm.len())?;
    let mut header = Vec::with_capacity(44);
    header.extend(b"RIFF");
    header.extend((len + 36).to_le_bytes());
    header.extend(b"WAVEfmt ");
    header.extend(16u32.to_le_bytes());
    header.extend(1u16.to_le_bytes());
    header.extend(1u16.to_le_bytes());
    header.extend(RATE.to_le_bytes());
    header.extend((RATE * 2).to_le_bytes());
    header.extend(2u16.to_le_bytes());
    header.extend(16u16.to_le_bytes());
    header.extend(b"data");
    header.extend(len.to_le_bytes());
    debug_assert_eq!(header.len(), 44);
    let mut child = Command::new(cli)
        .arg("-m")
        .arg(model)
        .args(["-l", "es", "-nt", "-np", "-ng", "-f", "-"])
        .current_dir(cli.parent().context("Missing engine directory")?)
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Cannot start the local whisper.cpp engine")?;
    let mut input = child
        .stdin
        .take()
        .context("Cannot open the local audio pipe")?;
    let sent = input.write_all(&header).and_then(|_| input.write_all(&pcm));
    drop(input);
    let output = child.wait_with_output()?;
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() || diagnostics.lines().any(|line| line.starts_with("error:")) {
        bail!(
            "Local transcription failed ({}): {}",
            output.status,
            diagnostics.trim()
        );
    }
    sent.context("Could not send audio to the local engine")?;
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}
