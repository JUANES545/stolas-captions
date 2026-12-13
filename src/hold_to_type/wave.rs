use crate::palette;
use std::time::{Duration, Instant};
use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*};

pub(super) const FRAME_MS: u32 = 34;
#[derive(Default, Copy, Clone)]
pub(crate) struct Level {
    value: f32,
    at: Option<Instant>,
}
impl Level {
    pub fn packet(&mut self, pcm: &[u8], now: Instant) {
        let n = pcm.len() / 2;
        if n == 0 {
            return;
        }
        let energy = pcm
            .chunks_exact(2)
            .map(|p| {
                let v = i16::from_le_bytes([p[0], p[1]]) as i64;
                (v * v) as u64
            })
            .sum::<u64>();
        let rms = (energy as f64 / n as f64).sqrt() as f32 / 32768.;
        let target = (rms * 4.).clamp(0., 1.);
        let old = self.at(now);
        let tau = if target > old { 0.030 } else { 0.090 };
        self.value = old + (target - old) * (1. - (-(n as f32 / 16000.) / tau).exp());
        self.at = Some(now);
    }
    pub fn at(self, now: Instant) -> f32 {
        let Some(t) = self.at else { return 0. };
        let age = now
            .saturating_duration_since(t)
            .saturating_sub(Duration::from_millis(40))
            .as_secs_f32();
        let v = self.value * (-age / 0.085).exp();
        if v < 0.008 { 0. } else { v }
    }
}

// Attenuated sinusoid adapted from SiriWave ClassicCurve; see licenses/SiriWave-MIT.txt.
pub(super) unsafe fn draw(dc: HDC, r: RECT, level: f32, phase: f32, hc: bool) {
    unsafe {
        // Fixed-size antialiased tile; its cost does not grow with monitor DPI.
        const W: usize = 80;
        const H: usize = 40;
        let bg = if hc {
            GetSysColor(COLOR_WINDOW)
        } else {
            palette::RAIL
        };
        let mut tile = [palette::color(bg); W * H];
        for (tint, gain, offset) in [(palette::PIGMENT, 0.54, 1.3), (palette::ACCENT, 1., 0.)] {
            let ink = palette::color(if hc {
                GetSysColor(COLOR_WINDOWTEXT)
            } else {
                tint
            });
            for x in 0..W {
                let t = 4. * x as f32 / (W - 1) as f32 - 2.;
                let y = (H - 1) as f32 * 0.5
                    + 17.
                        * level
                        * gain
                        * (4. / (4. + t.powi(4))).powi(4)
                        * (4.4 * t - phase + offset).sin();
                for j in (y as usize - 1)..=(y as usize + 2) {
                    let a = ((1.55 - (j as f32 - y).abs()).clamp(0., 1.) * 255.) as u32;
                    let p = &mut tile[j * W + x];
                    *p = [0, 8, 16]
                        .into_iter()
                        .map(|s| {
                            ((((*p >> s) & 255) * (255 - a) + ((ink >> s) & 255) * a) / 255) << s
                        })
                        .sum();
                }
            }
            if level == 0. {
                break;
            }
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: W as i32,
                biHeight: -(H as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // The default shrinking mode ANDs adjacent pixels, darkening the edges.
        let previous = SetStretchBltMode(dc, COLORONCOLOR);
        StretchDIBits(
            dc,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            0,
            0,
            W as i32,
            H as i32,
            tile.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        if previous != 0 {
            SetStretchBltMode(dc, previous);
        }
    }
}
