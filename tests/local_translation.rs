#[path = "../src/engine.rs"]
mod engine;
#[path = "../src/translation.rs"]
mod translation;

use anyhow::{Result, ensure};
use engine::{Engine, Language};
use std::{path::Path, sync::mpsc, time::Duration};
use translation::{Worker, pair};

#[test]
#[ignore = "requires packaged models and synthetic PCM; see Test-Translation.ps1"]
fn synthetic_speech_and_latest_revision() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("portable-streaming");
    let mut asr = Engine::load(&root)?;
    println!("ASR: {}", asr.backend);
    // Signal above the capture threshold is not necessarily a voice.
    let chime: Vec<_> = (0..32_000)
        .flat_map(|i| {
            let t = i as f32 / 16_000.;
            let sample =
                (3000. * (-5. * t).exp() * (t * 740. * std::f32::consts::TAU).sin()) as i16;
            sample.to_le_bytes()
        })
        .collect();
    ensure!(
        matches!(
            asr.decode(&chime, None, None, "")?.1,
            engine::Passage::NoVoice
        ),
        "Synthetic chime was not classified as non-voice"
    );
    for (name, source, target, original, translated) in [
        ("en", Language::English, Language::Spanish, "train", "tren"),
        ("es", Language::Spanish, Language::English, "tren", "train"),
    ] {
        let pcm = std::fs::read(
            Path::new(&std::env::var("STOLAS_TEST_PCM")?).join(format!("{name}.pcm")),
        )?;
        let (detected, text) = asr.decode(&pcm, None, None, "")?;
        let text = text.require_clean()?;
        ensure!(
            detected == source && text.to_lowercase().contains(original),
            "Unexpected ASR: {text}"
        );
        ensure!(pair(detected, source).is_none());
        let (fixed, fixed_text) = asr.decode(&pcm, Some(source), Some(target), "")?;
        let fixed_text = fixed_text.require_clean()?;
        ensure!(
            fixed == source
                && !asr.language_confident
                && fixed_text.to_lowercase().contains(original),
            "Fixed language unexpectedly detected or changed: {fixed_text}"
        );
        let (signal, ready) = mpsc::channel();
        let worker = Worker::new(
            root.join("translation"),
            pair(detected, target).unwrap(),
            move || {
                let _ = signal.send(());
            },
        )?;
        // A slow first result must not build an unbounded queue of drafts.
        for revision in 1..=32 {
            worker.submit(revision, &text);
        }
        let mut count = 0;
        loop {
            ready.recv_timeout(Duration::from_secs(30))?;
            let (revision, result) = worker.results.recv()?;
            let result = result?;
            count += 1;
            if revision == 32 {
                ensure!(
                    count <= 2 && result.to_lowercase().contains(translated),
                    "Unexpected translation: {result}"
                );
                println!("{}: {text} => {result}", detected.label());
                if name == "en"
                    && let Some(dir) = std::env::var_os("STOLAS_DEMO_DIR")
                {
                    std::fs::write(
                        Path::new(&dir).join("decoded.txt"),
                        format!("{text}\n{result}\n"),
                    )?;
                }
                break;
            }
        }
    }
    Ok(())
}
