//! File-only replay; built by Test-SpeechQuality.ps1 against the actual 0.8.0 decoder.
#[allow(dead_code)]
mod baseline {
    include!(env!("STOLAS_BASELINE_ENGINE"));
}
#[allow(dead_code)]
#[path = "../src/engine.rs"]
mod current;
use anyhow::Result;
use std::{path::Path, time::Instant};

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let root = Path::new(&args[0]);
    let fixtures = Path::new(&args[1]);
    let mode = &args[2];
    let mut old = if mode == "base" {
        Some(baseline::Engine::load(root)?)
    } else {
        None
    };
    let mut new = if old.is_none() {
        Some(current::Engine::load_with_detector(root, mode == "vad")?)
    } else {
        None
    };
    let mut prev_es = None;
    let mut trusted = false;
    let mut context = String::new();
    let warmup = std::fs::read(fixtures.join("conversation.pcm"))?;
    if let Some(e) = &mut old {
        e.decode(&warmup, None, None, "")?;
    }
    if let Some(e) = &mut new {
        e.decode(&warmup, None, None, "")?;
    }
    for row in std::fs::read_to_string(fixtures.join("index.tsv"))?.lines() {
        let (name, reference) = row.split_once('\t').unwrap();
        let pcm = std::fs::read(fixtures.join(format!("{name}.pcm")))?;
        let signalled = pcm
            .chunks_exact(2)
            .any(|p| i16::from_le_bytes([p[0], p[1]]).unsigned_abs() > 16);
        let mut decode = |buf: &[u8],
                          known: Option<bool>,
                          early: bool,
                          estimate: Option<bool>|
         -> Result<(bool, String, bool)> {
            let ctx = if early { "" } else { context.as_str() };
            if let Some(e) = &mut old {
                let lang = |es| {
                    if es {
                        baseline::Language::Spanish
                    } else {
                        baseline::Language::English
                    }
                };
                let (l, t) = e.decode(buf, known.map(lang), prev_es.map(lang), ctx)?;
                Ok((l == baseline::Language::Spanish, t, e.language_confident))
            } else {
                let e = new.as_mut().unwrap();
                let lang = |es| {
                    if es {
                        current::Language::Spanish
                    } else {
                        current::Language::English
                    }
                };
                let prior = estimate.or(prev_es);
                let (l, t) = e.decode(
                    buf,
                    known.map(lang),
                    prior.map(lang),
                    if prior == prev_es { ctx } else { "" },
                )?;
                Ok((
                    l == current::Language::Spanish,
                    t.require_clean()?,
                    e.language_confident,
                ))
            }
        };
        let first = reference
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_lowercase();
        let duration = pcm.len() as f64 / 32.;
        let mut first_ms = None;
        let mut busy_until = 0f64;
        let mut lock = None;
        let mut estimate = None;
        let mut false_draft = 0;
        if signalled {
            for cut in (19200..pcm.len()).step_by(19200) {
                let at = cut as f64 / 32.;
                let early = cut < 38400;
                if at < busy_until || (early && !trusted) {
                    continue;
                }
                let start = Instant::now();
                let (es, text, confident) = decode(
                    &pcm[..cut],
                    if early { prev_es } else { lock },
                    early,
                    estimate,
                )?;
                if !early && !text.is_empty() {
                    estimate = Some(es);
                }
                busy_until = at + start.elapsed().as_secs_f64() * 1000.;
                if cut >= 64000 && (mode == "base" || confident && !text.is_empty()) {
                    lock = Some(es);
                }
                if first.is_empty() {
                    false_draft += text.split_whitespace().count();
                }
                if first_ms.is_none() && !first.is_empty() && correct(&text, &first) {
                    first_ms = Some(busy_until);
                }
            }
        }
        let start = Instant::now();
        let (es, text, confident) = if signalled {
            decode(&pcm, None, false, estimate)?
        } else {
            (false, String::new(), false)
        };
        let cpu = start.elapsed().as_secs_f64() * 1000.;
        let final_ms = (duration + 1100.).max(busy_until) + cpu;
        if !first.is_empty() && first_ms.is_none() && correct(&text, &first) {
            first_ms = Some(final_ms);
        }
        if signalled {
            trusted = confident && duration >= 2000. && text.split_whitespace().count() >= 3;
            if !text.is_empty() {
                prev_es = Some(es);
                context = text
                    .split_whitespace()
                    .rev()
                    .take(32)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join(" ");
            }
        }
        println!(
            "{mode}\t{name}\t{reference}\t{text}\t{}\t{:.1}\t{cpu:.1}\t{false_draft}\t{}",
            first_ms.map(|n| format!("{n:.1}")).unwrap_or_default(),
            final_ms - duration,
            if es { "es" } else { "en" }
        );
    }
    Ok(())
}
fn correct(text: &str, first: &str) -> bool {
    text.split_whitespace().next().is_some_and(|w| {
        w.trim_matches(|c: char| !c.is_alphanumeric())
            .eq_ignore_ascii_case(first.trim_matches(|c: char| !c.is_alphanumeric()))
            || w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
                == first.trim_matches(|c: char| !c.is_alphanumeric())
    })
}
