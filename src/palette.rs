//! Win32 COLORREF values (BGR in memory-independent numeric notation).
pub(crate) const fn color(hex: u32) -> u32 {
    ((hex & 255) << 16) | (hex & 0xff00) | ((hex >> 16) & 255)
}
pub const CANVAS: u32 = color(0x18171a);
pub const RAIL: u32 = color(0x252326);
pub const FIELD: u32 = color(0x353639);
pub const BUTTON: u32 = color(0x403c40);
pub const INK: u32 = color(0xeae6e1);
pub const MUTED: u32 = color(0xbcb7b4);
pub const EDGE: u32 = color(0x928c88);
pub const PIGMENT: u32 = color(0xce423e);
pub const ACCENT: u32 = color(0xf77f73);
pub const ACCENT_HOVER: u32 = color(0xff998d);
pub const FOCUS: u32 = color(0xffe2c2);
pub const SELECTED: u32 = color(0x543735);
pub const HOVER: u32 = color(0x50464a);
pub const PRESSED: u32 = color(0x635053);
pub const DISABLED: u32 = color(0xaaa3a0);
pub const ERROR: u32 = color(0xff9690);
pub const WARNING: u32 = color(0xefc575);
pub const SUCCESS: u32 = color(0x9ed0b3);
pub const INFO: u32 = color(0xa5cfe0);
pub fn fade_selection(elapsed_ms: u32) -> u32 {
    let t = elapsed_ms.min(160);
    [0, 8, 16]
        .into_iter()
        .map(|s| ((((SELECTED >> s) & 255) * (160 - t) + ((BUTTON >> s) & 255) * t) / 160) << s)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn luminance(c: u32) -> f64 {
        [0, 8, 16]
            .into_iter()
            .zip([0.2126, 0.7152, 0.0722])
            .map(|(shift, k)| {
                let x = f64::from((c >> shift) & 255) / 255.;
                k * if x <= 0.04045 {
                    x / 12.92
                } else {
                    ((x + 0.055) / 1.055).powf(2.4)
                }
            })
            .sum()
    }
    #[test]
    fn reading_and_interaction_contrast() {
        let ratio = |a, b| {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for fg in [INK, MUTED, ERROR, WARNING, SUCCESS, INFO, ACCENT] {
            assert!(ratio(fg, FIELD) >= 4.5);
        }
        for bg in [CANVAS, FIELD, SELECTED, HOVER, BUTTON] {
            assert!(ratio(FOCUS, bg) >= 3.);
        }
        assert!(ratio(CANVAS, ACCENT) >= 4.5 && ratio(EDGE, FIELD) >= 3.);
    }
}
