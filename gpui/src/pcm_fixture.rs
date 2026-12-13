use crate::{
    audio::Update,
    engine::{Engine, Language, Passage},
};
use anyhow::{Context, Result, ensure};
use std::path::Path;

pub fn run(
    root: &Path,
    samples: &Path,
    epoch: u64,
    emit: &impl Fn(Option<u64>, Update),
) -> Result<()> {
    let mut engine = Engine::load(root)?;
    emit(None, Update::Backend(engine.backend.clone()));
    let (_, silence) = engine.decode(&vec![0; 64000], Some(Language::English), None, "")?;
    ensure!(
        matches!(silence, Passage::NoVoice),
        "Expected the Silero gate to reject silence"
    );
    for (name, language) in [
        ("conversation.pcm", Language::Spanish),
        ("english.pcm", Language::English),
    ] {
        let pcm = std::fs::read(samples.join(name)).context("Read synthetic speech fixture")?;
        ensure!(
            pcm.len() % 2 == 0 && !pcm.is_empty(),
            "Expected 16 kHz PCM16 mono"
        );
        let (lang, passage) = engine.decode(&pcm, Some(language), None, "")?;
        let text = passage.require_clean()?;
        ensure!(!text.is_empty(), "No speech decoded in {name}");
        emit(Some(epoch), Update::Text(text, true, lang));
    }
    Ok(())
}
