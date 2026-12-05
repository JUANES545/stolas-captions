use anyhow::{Result, ensure};
use std::sync::OnceLock;

fn wave(start: bool) -> Vec<u8> {
    let rate = 22050u32;
    let n = rate * 135 / 1000;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + n * 2).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((n * 2).to_le_bytes());
    let mut phase = 0f32;
    for i in 0..n {
        let t = i as f32 / (n - 1) as f32;
        let hz = if start {
            480. + 160. * t
        } else {
            560. - 190. * t
        };
        phase += std::f32::consts::TAU * hz / rate as f32;
        let envelope = (std::f32::consts::PI * t).sin().powi(2);
        wav.extend(((phase.sin() * envelope * 3200.) as i16).to_le_bytes());
    }
    wav
}

pub(super) fn play(start: bool) -> Result<()> {
    static WAVES: OnceLock<[Vec<u8>; 2]> = OnceLock::new();
    let data = &WAVES.get_or_init(|| [wave(false), wave(true)])[start as usize];
    #[cfg(not(test))]
    {
        #[link(name = "winmm")]
        unsafe extern "system" {
            fn PlaySoundW(sound: *const u8, module: usize, flags: u32) -> i32;
        }

        // SND_MEMORY | SND_ASYNC | SND_NODEFAULT. A quick release intentionally
        // replaces the attack tone rather than waiting for it or dropping the release.
        ensure!(
            unsafe { PlaySoundW(data.as_ptr(), 0, 7) } != 0,
            "Shortcut sound unavailable."
        );
    }
    #[cfg(test)]
    ensure!(data.starts_with(b"RIFF"), "Invalid shortcut sound");
    Ok(())
}

#[test]
fn cues_are_distinct_short_quiet_pcm_without_playback() {
    let a = wave(true);
    let b = wave(false);
    assert_ne!(a, b);
    for wav in [a, b] {
        let data = &wav[44..];
        assert_eq!(
            u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize,
            data.len()
        );
        assert!(
            data.len() < 6600
                && data
                    .chunks_exact(2)
                    .all(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() <= 3200)
        );
    }
}
