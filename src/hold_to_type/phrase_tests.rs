use super::*;
use std::time::Instant;

#[test]
fn history_expires_by_clock_even_without_new_packets() {
    let mut ring = phrase_start::History::default();
    let start = 5 * SECOND;
    ring.packet(start, &tone(35, 32_000));
    let press = start + 2 * SECOND + 160 * FRAME;
    let (begin, data) = ring.take(press).unwrap();
    assert_eq!(begin, press - 2 * SECOND);
    assert_eq!(data.len(), (32_000 - 160) * 2);
    ring.packet(press, &tone(90, 160));
    ring.expire(press + 3 * SECOND);
    assert!(ring.take(press + 3 * SECOND).is_none());
}

fn setup(enabled: bool, continuous: bool) -> (Source, u64) {
    let s = Source::default();
    s.select(Some(crate::targets::AudioSource::EntirePc));
    s.include_start(enabled);
    s.continuous(continuous);
    s.ready();
    let t = s.timestamp() + FRAME;
    (s, t)
}
fn finish(s: &Source, press: u64, from: u64, after: &[u8]) -> Result<Clip> {
    let tag = Clip::fixture(vec![]).tag;
    s.accept(tag, press, false)?;
    s.packet(from, after);
    {
        let mut state = s.0.lock().unwrap();
        let h = state.holds.back_mut().unwrap();
        h.confirmed = from + (after.len() / 2) as u64 * FRAME;
        h.closed = true;
    }
    s.drain(from + SECOND, true).0.pop().context("missing clip")
}
fn tone(value: i16, n: usize) -> Vec<u8> {
    value.to_le_bytes().repeat(n)
}

#[test]
fn history_requires_opt_in_and_explicit_continuous_capture_and_splices_once() -> Result<()> {
    let samples = (0..36_000)
        .map(|i| (20 + (i % 2000)) as i16)
        .flat_map(i16::to_le_bytes)
        .collect::<Vec<_>>();
    for (enabled, continuous) in [(true, true), (false, true), (true, false), (false, false)] {
        let (s, t) = setup(enabled, continuous);
        let press = t + 35_000 * FRAME;
        s.packet(t, &samples[..70_080]); // 40 future samples already arrived during verification
        let clip = finish(&s, press, t + 35_000 * FRAME, &samples[70_000..])?;
        if enabled && continuous {
            assert_eq!(clip.pcm, &samples[6080..]); // 32,000 retained including those 40 samples
        } else {
            assert_eq!(clip.pcm, &samples[70_000..]);
        }
    }
    Ok(())
}
#[test]
fn clear_during_accumulation_rejects_late_packets_and_previous_prefixed_delivery() -> Result<()> {
    let (s, t) = setup(true, true);
    let old = tone(90, 1600);
    let fresh = tone(33, 1600);
    let tail = tone(27, 160);
    s.packet(t, &old);
    let cut = t + 1600 * FRAME;
    s.clear_history(cut);
    s.packet(t, &old);
    // The device can deliver a single old/new packet after the reset.
    s.packet(t, &[old, fresh.clone()].concat());
    let press = cut + 1600 * FRAME;
    let clip = finish(&s, press, press, &tail)?;
    assert_eq!(clip.pcm, [fresh, tail].concat());
    s.clear_history(press + 160 * FRAME);
    assert!(!clip.is_valid());
    Ok(())
}

#[test]
fn restarted_continuous_session_splices_only_its_own_audio() -> Result<()> {
    let (s, t) = setup(true, true);
    let old = tone(90, 160);
    s.packet(t, &old);
    assert_eq!(s.retained_phrase_bytes(), old.len());
    s.continuous(false);
    s.seal(false);
    s.finished();
    s.continuous(true);
    s.ready();
    let fresh = tone(33, 320);
    let tail = tone(27, 160);
    let start = s.timestamp() + FRAME;
    s.packet(start.saturating_sub(SECOND), &old);
    s.packet(start, &fresh);
    let press = start + 320 * FRAME;
    assert_eq!(finish(&s, press, press, &tail)?.pcm, [fresh, tail].concat());
    Ok(())
}

#[test]
fn delayed_packet_crossing_release_is_partitioned_between_two_holds() -> Result<()> {
    let (s, t) = setup(true, true);
    let tag = Clip::fixture(vec![]).tag;
    s.accept(tag.clone(), t, false)?;
    let release = t + 160 * FRAME;
    {
        let mut st = s.0.lock().unwrap();
        st.advance_hold(&tag, true, release);
        st.advance_hold(&tag, false, release);
    }
    let samples = (100i16..580).flat_map(i16::to_le_bytes).collect::<Vec<_>>();
    // Both sides of the physical keyup arrive together, before the first hold is drained.
    s.packet(t, &samples[..640]);
    let next = release + 160 * FRAME;
    let second = Clip::fixture(vec![]).tag;
    s.accept(second.clone(), next, false)?;
    s.packet(next, &samples[640..]);
    {
        let mut st = s.0.lock().unwrap();
        st.advance_hold(&second, true, next + 160 * FRAME);
        st.advance_hold(&second, false, next + 160 * FRAME);
    }
    let clips = s.drain(next + SECOND, true).0;
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0].pcm, samples[..320]);
    assert_eq!(clips[1].pcm, samples[320..]);
    Ok(())
}
#[test]
fn pause_lost_stamp_closed_source_disable_and_repeated_hold_never_replay() -> Result<()> {
    let old = tone(75, 3200);
    let fresh = tone(24, 480);
    let tail = tone(29, 160);
    for event in [
        "pause", "clear", "source", "stop", "disable", "missing", "gap", "previous",
    ] {
        let (s, t) = setup(true, true);
        s.packet(t, &old);
        let end = t + 3200 * FRAME;
        let mut next = end;
        match event {
            "pause" => {
                s.packet(end, &tone(0, 4000));
                next += 4000 * FRAME;
            }
            "clear" => s.clear_history(end),
            "source" => {
                s.select(None);
                s.select(Some(crate::targets::AudioSource::EntirePc));
            }
            "stop" => {
                s.continuous(false);
                s.seal(false);
                s.finished();
                s.ready();
            }
            "disable" => s.include_start(false),
            "missing" => s.bad_stamp(),
            "gap" => next += SECOND,
            "previous" => {
                finish(&s, end, end, &tail)?;
                next += 160 * FRAME;
            }
            _ => unreachable!(),
        }
        s.packet(next, &fresh);
        let press = next + 480 * FRAME;
        let c = finish(&s, press, press, &tail)?;
        let expected = if matches!(event, "stop" | "source" | "disable") {
            tail.clone()
        } else {
            [fresh.clone(), tail.clone()].concat()
        };
        assert_eq!(c.pcm, expected, "{event}");
        assert!(
            !c.pcm.windows(2).any(|p| p == 75i16.to_le_bytes()),
            "{event}"
        );
    }
    let (s, t) = setup(true, true);
    s.packet(t, &old);
    s.packet(t + 3200 * FRAME, &tone(0, 4000));
    let at = t + 7200 * FRAME;
    assert_eq!(finish(&s, at, at, &tail)?.pcm, tail);
    Ok(())
}

#[test]
#[ignore = "file-only bilingual fixture; STOLAS_ALIGNMENT_DIR and packaged runtime required"]
fn phrase_start_reference_replay() -> Result<()> {
    use crate::engine::{Engine, Language};
    let dir = PathBuf::from(std::env::var("STOLAS_ALIGNMENT_DIR")?);
    let mut engine = Engine::load(&PathBuf::from(std::env::var("STOLAS_ALIGNMENT_RUNTIME")?))?;
    let warmup = fs::read(dir.join("en.pcm"))?;
    engine.decode(&warmup, Some(Language::English), None, "")?;
    for (id, lang) in [
        ("en", Language::English),
        ("es", Language::Spanish),
        ("quiet", Language::Spanish),
        ("repeat", Language::Spanish),
    ] {
        let bytes = fs::read(dir.join(format!("{id}.pcm")))?;
        let onset = bytes
            .chunks_exact(320)
            .position(crate::audio::has_signal)
            .context("no speech")?
            * 320;
        let mid = onset + 22_400; // 700 ms after onset, deliberately mid-sentence
        for enabled in [false, true] {
            let (s, t) = setup(enabled, true);
            for (i, frame) in bytes[..mid].chunks(320).enumerate() {
                s.packet(t + (i * 160) as u64 * FRAME, frame);
            }
            let press = t + (mid / 2) as u64 * FRAME;
            let clip = finish(&s, press, press, &bytes[mid..])?;
            if !enabled {
                assert_eq!(clip.pcm, bytes[mid..]);
            }
            let begin = Instant::now();
            let words = engine
                .decode(&clip.pcm, Some(lang), None, "")?
                .1
                .require_clean()?;
            println!(
                "phrase\t{id}\t{enabled}\t{}\t{}\t{words}",
                clip.pcm.len() / 32,
                begin.elapsed().as_millis()
            );
            if !enabled {
                let baseline = engine
                    .decode(&bytes[mid..], Some(lang), None, "")?
                    .1
                    .require_clean()?;
                assert_eq!(baseline, words);
            }
        }
    }
    Ok(())
}
