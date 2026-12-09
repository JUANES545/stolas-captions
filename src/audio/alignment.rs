use super::*;
use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
    sync::Mutex,
};

// Timed replay without a device: jobs call the production decoder and normalizer.
// Times are audio position at dispatch plus measured inference, not microphone latency.
#[test]
#[ignore = "file-only bilingual corpus; see tools/New-AlignmentFixtures.ps1"]
fn compare_paths_to_reference() -> Result<()> {
    let dir = std::env::var("STOLAS_ALIGNMENT_DIR")?;
    let dir = Path::new(&dir);
    let index = fs::read_to_string(dir.join("cases.tsv"))?;
    let runtime = std::env::var_os("STOLAS_ALIGNMENT_RUNTIME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("portable-streaming"));
    let mut engine = Engine::load(&runtime)?;
    let mut rows = String::new();
    for line in index.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        let id = fields[0];
        let pcm = fs::read(dir.join(format!("{id}.pcm")))?;
        let lo = fields[1].parse::<usize>()?;
        let hi = fields[2].parse::<usize>()?;
        let prior = fs::read(
            dir.join(if ["en", "english", "thanks", "long"].contains(&id) {
                "es.pcm"
            } else {
                "en.pcm"
            }),
        )?;
        for scenario in ["same", "interval", "drafted"] {
            for shortcut in [false, true] {
                let mut jobs = vec![];
                let mk = |audio: Vec<u8>, clip: Option<Clip>| Job {
                    audio,
                    delivery: clip,
                    boundary: 0,
                    final_text: true,
                    paragraph: false,
                };
                if shortcut {
                    // Earlier, unrelated dictation in a continuous caption session.
                    jobs.push((0, mk(vec![], Some(Clip::fixture(prior.clone())))));
                }
                let skip = jobs.len();
                if scenario == "same" {
                    let audio = pcm[lo..hi].to_vec();
                    jobs.push((
                        hi,
                        if shortcut {
                            mk(vec![], Some(Clip::fixture(audio)))
                        } else {
                            mk(audio, None)
                        },
                    ));
                } else if shortcut {
                    for (at, c) in Source::default().replay_interval(&pcm, lo, hi)? {
                        jobs.push((at, mk(vec![], Some(c))));
                    }
                } else {
                    // Same recording, complete caption window. Reproduce the
                    // packet-silence flush and 200 ms pre-roll for this <20 s corpus.
                    let mut buf = vec![];
                    let mut pre = vec![];
                    let mut last = 0;
                    for (i, p) in pcm.chunks(640).enumerate() {
                        let at = i * 640 + p.len();
                        if has_signal(p) {
                            if buf.is_empty() {
                                buf.append(&mut pre);
                            }
                            last = at;
                        }
                        if last > 0 {
                            buf.extend_from_slice(p);
                        } else {
                            pre.extend_from_slice(p);
                            pre.drain(..pre.len().saturating_sub(SECOND / 5));
                        }
                        if last > 0
                            && (at - last >= SECOND * PAUSE.as_millis() as usize / 1000
                                || at == pcm.len())
                        {
                            jobs.push((at, mk(mem::take(&mut buf), None)));
                            last = 0;
                        }
                    }
                }
                if scenario == "drafted" {
                    let mut with_drafts = Vec::new();
                    for (i, (pos, j)) in jobs.into_iter().enumerate() {
                        if i >= skip {
                            let audio = j.delivery.as_ref().map_or(&j.audio, |c| &c.pcm);
                            let step = if shortcut { SECOND } else { SECOND * 6 / 10 };
                            for end in (step..=audio.len()).step_by(step) {
                                let draft = match &j.delivery {
                                    Some(c) => mk(vec![], Some(c.fixture_prefix(end))),
                                    None => Job {
                                        final_text: false,
                                        ..mk(audio[..end].to_vec(), None)
                                    },
                                };
                                with_drafts.push((pos.saturating_sub(audio.len() - end), draft));
                            }
                        }
                        with_drafts.push((pos, j));
                    }
                    jobs = with_drafts;
                }
                let first = Cell::new(None);
                let first_correct = Cell::new(None);
                let tail = Cell::new(None);
                let text = RefCell::new(Vec::new());
                let begin = Cell::new(Instant::now());
                let at = Cell::new(0usize);
                let scored = Cell::new(false);
                let iter = jobs.into_iter().enumerate().map(|(i, (pos, j))| {
                    begin.set(Instant::now());
                    at.set(pos);
                    scored.set(i >= skip);
                    j
                });
                let reference = if shortcut || scenario == "same" {
                    fields[4]
                } else {
                    fields[3]
                };
                let first_word = |s: &str| {
                    s.split_whitespace()
                        .next()
                        .unwrap_or("")
                        .trim_matches(|c: char| !c.is_alphanumeric())
                        .to_lowercase()
                };
                let receipt = |s: String, final_text: bool| {
                    if scored.get() && !s.trim().is_empty() {
                        let t = at.get() as u128 / 32 + begin.get().elapsed().as_millis();
                        if text.borrow().is_empty()
                            && first_correct.get().is_none()
                            && first_word(&s) == first_word(reference)
                        {
                            first_correct.set(Some(t));
                        }
                        if !final_text {
                            return;
                        }
                        if first.get().is_none() {
                            first.set(Some(t));
                        }
                        tail.set(Some(t));
                        text.borrow_mut().push(s);
                    }
                };
                decode_jobs(
                    &mut engine,
                    iter,
                    &AtomicU64::new(0),
                    &Mutex::new(crate::preferences::Spoken::Auto),
                    &AtomicBool::new(false),
                    "600",
                    &|_, u| match u {
                        Update::Text(s, _, _) => receipt(s, true),
                        Update::Draft(s, _) => receipt(s, false),
                        _ => (),
                    },
                    |c, s| {
                        receipt(s, !c.provisional);
                        Ok(())
                    },
                )?;
                rows += &format!(
                    "{scenario}\t{id}\t{}\t{reference}\t{}\t{}\t{}\t{}\t{}\n",
                    if shortcut { "shortcut" } else { "panel" },
                    text.into_inner().join(" "),
                    first.get().map_or(-1, |t| t as i64
                        - if shortcut || scenario == "same" {
                            lo as i64 / 32
                        } else {
                            0
                        }),
                    tail.get().map_or(-1, |t| t as i64
                        - (if shortcut || scenario == "same" {
                            hi
                        } else {
                            pcm.len()
                        }) as i64
                            / 32),
                    skip,
                    first_correct.get().map_or(-1, |t| t as i64
                        - if shortcut || scenario == "same" {
                            lo as i64 / 32
                        } else {
                            0
                        })
                );
            }
        }
    }
    fs::write(dir.join("actual.tsv"), rows)?;
    Ok(())
}
