use super::{TranslationPosition, last_lines, px, wide};
use anyhow::{Result, ensure};
use std::{
    fs,
    io::ErrorKind,
    mem::size_of,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT, SIZE},
    Graphics::Gdi::*,
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionShadow {
    Off,
    Soft,
    Strong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptionStyle {
    pub text_rgb: u32,
    pub outline_rgb: u32,
    pub outline_width: u8,
    pub shadow: CaptionShadow,
    pub size: u8,
}
impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            text_rgb: 0xffffff,
            outline_rgb: 0,
            outline_width: 2,
            shadow: CaptionShadow::Soft,
            size: 19,
        }
    }
}
impl CaptionStyle {
    fn path() -> Result<PathBuf> {
        Ok(crate::profile::directory()?.join("caption-style.txt"))
    }
    fn validate(self) -> Result<Self> {
        ensure!(
            self.text_rgb <= 0xffffff
                && self.outline_rgb <= 0xffffff
                && self.outline_width <= 4
                && (12..=36).contains(&self.size),
            "Invalid caption style."
        );
        Ok(self)
    }
    fn parse(s: &str) -> Result<Self> {
        let parts: Vec<_> = s.split_whitespace().collect();
        ensure!(
            parts.len() == 6 && parts[0] == "v1",
            "Invalid caption style file."
        );
        let color = |s: &str| -> Result<u32> {
            ensure!(
                s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit()),
                "Invalid caption color."
            );
            Ok(u32::from_str_radix(s, 16)?)
        };
        Self {
            text_rgb: color(parts[1])?,
            outline_rgb: color(parts[2])?,
            outline_width: parts[3].parse()?,
            shadow: match parts[4] {
                "off" => CaptionShadow::Off,
                "soft" => CaptionShadow::Soft,
                "strong" => CaptionShadow::Strong,
                _ => anyhow::bail!("Invalid caption shadow."),
            },
            size: parts[5].parse()?,
        }
        .validate()
    }
    fn encoded(self) -> String {
        let shadow = match self.shadow {
            CaptionShadow::Off => "off",
            CaptionShadow::Soft => "soft",
            CaptionShadow::Strong => "strong",
        };
        format!(
            "v1 {:06X} {:06X} {} {shadow} {}\n",
            self.text_rgb, self.outline_rgb, self.outline_width, self.size
        )
    }
    pub fn load() -> Result<Self> {
        match fs::read_to_string(Self::path()?) {
            Ok(s) => Self::parse(&s),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
    pub fn save(&self) -> Result<()> {
        self.validate()?;
        let file = Self::path()?;
        fs::create_dir_all(file.parent().unwrap())?;
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, self.encoded())?;
        fs::rename(tmp, file)?;
        Ok(())
    }
    pub fn draw_preview(&self, dc: HDC, rect: RECT, dpi: u32) {
        let result = Surface::render(
            rect.right - rect.left,
            rect.bottom - rect.top,
            dpi as i32,
            *self,
            2,
            "A new chapter begins.",
            false,
            false,
            high_contrast(),
        )
        .and_then(|surface| surface.blit(dc, rect));
        if result.is_err() {
            let mut r = rect;
            let text = wide("Caption preview unavailable");
            unsafe {
                DrawTextW(
                    dc,
                    text.as_ptr(),
                    -1,
                    &mut r,
                    DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                );
            }
        }
    }
}
pub(super) fn high_contrast() -> bool {
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    unsafe {
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0) == 0
            || hc.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}

pub(super) struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
const BLEND: BLENDFUNCTION = BLENDFUNCTION {
    BlendOp: AC_SRC_OVER as u8,
    BlendFlags: 0,
    SourceConstantAlpha: 255,
    AlphaFormat: AC_SRC_ALPHA as u8,
};
pub(super) fn secondary_points(primary: u8) -> u8 {
    ((primary as u16 * 85 + 50) / 100).max(12) as u8
}

impl Surface {
    pub(super) fn straight_bgra(&mut self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity((self.w * self.h * 4) as usize);
        for &p in self.pixels().iter() {
            let [b, g, r, a] = p.to_le_bytes();
            let straight = |v: u8| {
                if a == 0 {
                    0
                } else {
                    ((v as u32 * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
                }
            };
            bytes.extend_from_slice(&[straight(b), straight(g), straight(r), a]);
        }
        bytes
    }
    fn new(w: i32, h: i32) -> Result<Self> {
        ensure!(
            w > 0 && h > 0 && i64::from(w) * i64::from(h) <= 8_000_000,
            "Invalid caption surface dimensions."
        );
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            ensure!(!dc.is_null(), "Cannot allocate caption DC.");
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut raw = null_mut();
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut raw, null_mut(), 0);
            if bmp.is_null() {
                DeleteDC(dc);
                anyhow::bail!("Cannot allocate caption pixels.");
            }
            let previous = SelectObject(dc, bmp);
            if previous.is_null() {
                DeleteObject(bmp);
                DeleteDC(dc);
                anyhow::bail!("Cannot select caption bitmap.");
            }
            Ok(Self {
                dc,
                bmp,
                previous,
                bits: raw.cast(),
                w,
                h,
            })
        }
    }
    fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }
    pub(super) fn render(
        w: i32,
        h: i32,
        dpi: i32,
        style: CaptionStyle,
        lines: usize,
        text: &str,
        draft: bool,
        grabbable: bool,
        hc: bool,
    ) -> Result<Self> {
        Self::render_pair(w, h, dpi, style, lines, text, draft, grabbable, hc, None)
    }

    pub(super) fn render_pair(
        w: i32,
        h: i32,
        dpi: i32,
        style: CaptionStyle,
        lines: usize,
        text: &str,
        draft: bool,
        grabbable: bool,
        hc: bool,
        translation: Option<(TranslationPosition, &str)>,
    ) -> Result<Self> {
        let style = style.validate()?;
        let dpi = dpi.clamp(72, 768);
        let mut s = Self::new(w, h)?;
        s.pixels().fill(0);
        let draw_block =
            |text: &str, points: u8, weight: i32, top: i32, height: i32| -> Result<()> {
                if text.is_empty() {
                    return Ok(());
                }
                let font = unsafe {
                    CreateFontW(
                        -((points as i32 * dpi + 36) / 72),
                        0,
                        0,
                        0,
                        weight,
                        draft as u32,
                        0,
                        0,
                        DEFAULT_CHARSET as u32,
                        OUT_DEFAULT_PRECIS as u32,
                        CLIP_DEFAULT_PRECIS as u32,
                        ANTIALIASED_QUALITY as u32,
                        0,
                        wide("Segoe UI").as_ptr(),
                    )
                };
                ensure!(!font.is_null(), "Cannot allocate caption font.");
                let ok = unsafe {
                    let old = SelectObject(s.dc, font);
                    SetBkMode(s.dc, TRANSPARENT as i32);
                    SetTextColor(s.dc, 0xffffff);
                    let inset = px(12, dpi).min((w - 1) / 2);
                    let width = w - inset * 2;
                    let value: Vec<_> = text.encode_utf16().collect();
                    let rows = last_lines(s.dc, &value, width);
                    let mut tm = TEXTMETRICW::default();
                    GetTextMetricsW(s.dc, &mut tm);
                    let rows = &rows[rows.len().saturating_sub(lines.clamp(1, 2))..];
                    let mut y = top + (height - rows.len() as i32 * tm.tmHeight) / 2;
                    let mut success = true;
                    for row in rows {
                        let mut r = RECT {
                            left: inset,
                            top: y.max(top),
                            right: w - inset,
                            bottom: (y + tm.tmHeight).min(top + height),
                        };
                        success &= DrawTextW(
                            s.dc,
                            row.as_ptr(),
                            row.len() as i32,
                            &mut r,
                            DT_CENTER | DT_SINGLELINE | DT_NOPREFIX,
                        ) != 0;
                        y += tm.tmHeight;
                    }
                    SelectObject(s.dc, old);
                    DeleteObject(font);
                    success
                };
                ensure!(ok, "Cannot render caption text.");
                Ok(())
            };
        if let Some((pos, translated)) = translation {
            let secondary = secondary_points(style.size);
            let gap = px(6, dpi).min(h / 3);
            let main_h = (h - gap) * (style.size as i32) / (style.size as i32 + secondary as i32);
            let sub_h = h - gap - main_h;
            let (main_y, sub_y) = match pos {
                TranslationPosition::Above => (sub_h + gap, 0),
                TranslationPosition::Below => (0, main_h + gap),
            };
            draw_block(text, style.size, 700, main_y, main_h)?;
            draw_block(translated, secondary, 600, sub_y, sub_h)?;
        } else {
            draw_block(text, style.size, 700, 0, h)?;
        }
        unsafe {
            GdiFlush();
        }
        let mask: Vec<u8> = s.pixels().iter().map(|p| (*p & 255) as u8).collect();
        if hc {
            let rgb = |cr: u32| (cr >> 16 & 255) | (cr & 0xff00) | ((cr & 255) << 16);
            let (bg, fg) = unsafe {
                (
                    rgb(GetSysColor(COLOR_WINDOW)),
                    rgb(GetSysColor(COLOR_WINDOWTEXT)),
                )
            };
            for (p, a) in s.pixels().iter_mut().zip(mask) {
                *p = over(0xff000000 | bg, fg, a);
            }
        } else {
            let r = px(style.outline_width as i32, dpi);
            let edge = dilate(&mask, w as usize, h as usize, r);
            let (offset, strength, blur) = match style.shadow {
                CaptionShadow::Off => (0, 0, 0),
                CaptionShadow::Soft => (2, 145, 2),
                CaptionShadow::Strong => (3, 220, 3),
            };
            let shadow = if strength > 0 {
                let radius = px(blur, dpi).max(1) as usize;
                box_blur(&edge, w as usize, h as usize, radius)
            } else {
                Vec::new()
            };
            let dx = px(offset, dpi);
            let dy = px(offset + 1, dpi);
            for (i, p) in s.pixels().iter_mut().enumerate() {
                let x = i as i32 % w;
                let y = i as i32 / w;
                let a = if !shadow.is_empty() && x >= dx && y >= dy {
                    shadow[((y - dy) * w + x - dx) as usize] as u32 * strength / 255
                } else {
                    0
                };
                let mut pixel = if r > 0 {
                    over(a << 24, style.outline_rgb, edge[i])
                } else {
                    a << 24
                };
                pixel = over(pixel, style.text_rgb, mask[i]);
                // Layered-window hit testing skips zero alpha. One unit keeps empty space draggable;
                // locked windows use true transparency and WS_EX_TRANSPARENT.
                *p = if pixel == 0 && grabbable {
                    1 << 24
                } else {
                    pixel
                };
            }
        }
        Ok(s)
    }
    pub(super) fn present(&self, hwnd: HWND) -> Result<()> {
        let size = SIZE {
            cx: self.w,
            cy: self.h,
        };
        let origin = POINT::default();
        ensure!(
            unsafe {
                UpdateLayeredWindow(
                    hwnd,
                    null_mut(),
                    null(),
                    &size,
                    self.dc,
                    &origin,
                    0,
                    &BLEND,
                    ULW_ALPHA,
                )
            } != 0,
            "Cannot present floating captions: {}",
            std::io::Error::last_os_error()
        );
        Ok(())
    }
    pub(super) fn blit(&self, dc: HDC, r: RECT) -> Result<()> {
        ensure!(
            unsafe {
                AlphaBlend(
                    dc,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    self.dc,
                    0,
                    0,
                    self.w,
                    self.h,
                    BLEND,
                )
            } != 0,
            "Cannot blend caption preview."
        );
        Ok(())
    }
}

// Source-over in premultiplied BGRA, independent of the desktop background.
fn over(dst: u32, rgb: u32, a: u8) -> u32 {
    let a = a as u32;
    if a == 0 {
        return dst;
    }
    let mut out = (a + ((dst >> 24) * (255 - a) + 127) / 255) << 24;
    for shift in [0, 8, 16] {
        out |= ((((rgb >> shift) & 255) * a + ((dst >> shift) & 255) * (255 - a) + 127) / 255)
            << shift;
    }
    out
}
fn dilate(mask: &[u8], w: usize, h: usize, r: i32) -> Vec<u8> {
    let mut out = mask.to_vec();
    if r == 0 {
        return out;
    }
    for (i, &v) in mask.iter().enumerate() {
        if v == 0 {
            continue;
        }
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        if v == 255
            && x > 0
            && y > 0
            && x + 1 < w as i32
            && y + 1 < h as i32
            && [mask[i - 1], mask[i + 1], mask[i - w], mask[i + w]]
                .iter()
                .all(|n| *n == 255)
        {
            continue;
        }
        for dy in (-r).max(-y)..=r.min(h as i32 - 1 - y) {
            let span = ((r * r - dy * dy) as f32).sqrt() as i32;
            let row = (y + dy) as usize * w;
            for n in &mut out
                [row + (x - span).max(0) as usize..=row + (x + span).min(w as i32 - 1) as usize]
            {
                *n = (*n).max(v);
            }
        }
    }
    out
}
fn box_blur(mask: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let mut tmp = vec![0; mask.len()];
    let mut out = vec![0; mask.len()];
    let pass = |src: &[u8], dst: &mut [u8], len: usize, base: usize, step: usize| {
        let mut sum = (0..r.min(len))
            .map(|k| src[base + k * step] as u32)
            .sum::<u32>();
        for i in 0..len {
            if i + r < len {
                sum += src[base + (i + r) * step] as u32;
            }
            dst[base + i * step] = (sum / (2 * r + 1) as u32) as u8;
            if i >= r {
                sum -= src[base + (i - r) * step] as u32;
            }
        }
    };
    for y in 0..h {
        pass(mask, &mut tmp, w, y * w, 1);
    }
    for x in 0..w {
        pass(&tmp, &mut out, h, x, w);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bilingual_rows_swap_without_replacing_or_reflowing_the_original() -> Result<()> {
        let style = CaptionStyle {
            size: 24,
            ..CaptionStyle::default()
        };
        for dpi in [96, 144, 192] {
            for lines in [1, 2] {
                let (w, h) = (px(340, dpi), px(54 + 90 * lines as i32, dpi));
                let (src, t) = (
                    "Una frase suficientemente larga para que ocupe dos líneas.",
                    "Different words wrap independently.",
                );
                let render = |position, translation| {
                    Surface::render_pair(
                        w,
                        h,
                        dpi,
                        style,
                        lines,
                        src,
                        false,
                        false,
                        false,
                        Some((position, translation)),
                    )
                };
                let gap = px(6, dpi);
                let main_h = (h - gap) * 24 / (24 + secondary_points(24) as i32);
                let sub_h = h - gap - main_h;
                let mut pending = render(TranslationPosition::Below, "")?;
                let mut above = render(TranslationPosition::Above, t)?;
                let mut below = render(TranslationPosition::Below, t)?;
                let orig = &below.pixels()[..(w * main_h) as usize];
                assert!(orig.iter().any(|&p| p == 0xffffffff));
                assert_eq!(orig, &pending.pixels()[..(w * main_h) as usize]);
                assert_eq!(orig, &above.pixels()[((sub_h + gap) * w) as usize..]);
                let translated = &above.pixels()[..(w * sub_h) as usize];
                assert!(translated.iter().any(|&p| p == 0xffffffff));
                assert_eq!(translated, &below.pixels()[((main_h + gap) * w) as usize..]);
            }
        }
        Ok(())
    }
    #[test]
    fn style_roundtrip_and_invalid_values() {
        let s = CaptionStyle {
            text_rgb: 0xffe099,
            outline_rgb: 0x271c36,
            outline_width: 4,
            shadow: CaptionShadow::Strong,
            size: 34,
        };
        assert_eq!(CaptionStyle::parse(&s.encoded()).unwrap(), s);
        for bad in [
            "v2 ffffff 000000 2 soft 19",
            "v1 ffffff 000000 8 off 19",
            "v1 nope 000000 2 soft 19",
            "v1 ffffff 000000 2 soft 99",
        ] {
            assert!(CaptionStyle::parse(bad).is_err());
        }
    }

    #[test]
    #[ignore = "file-only release media fixture; requires the packaged offline engines"]
    fn release_caption_frame() -> Result<()> {
        let out = PathBuf::from(std::env::var("STOLAS_DEMO_DIR")?);
        let decoded = fs::read_to_string(out.join("decoded.txt"))?;
        let (text, translated) = decoded
            .trim_end()
            .split_once('\n')
            .ok_or_else(|| anyhow::anyhow!("Missing translated fixture"))?;
        for (name, pair) in [
            ("english", None),
            (
                "bilingual",
                Some((TranslationPosition::Below, translated.trim())),
            ),
        ] {
            let (w, h) = (970, 190);
            let mut s = Surface::render_pair(
                w,
                h,
                144,
                CaptionStyle::default(),
                2,
                &text,
                false,
                false,
                false,
                pair,
            )?;
            let mut rgba = Vec::with_capacity((4 * w * h) as usize);
            for &p in s.pixels().iter() {
                let a = p >> 24;
                let channel = |shift: u32| {
                    if a == 0 {
                        0
                    } else {
                        (((p >> shift) & 255) * 255 / a).min(255) as u8
                    }
                };
                rgba.extend([channel(16), channel(8), channel(0), a as u8]);
            }
            fs::write(out.join(format!("{name}.rgba")), rgba)?;
        }
        Ok(())
    }

    #[test]
    fn composited_caption_on_synthetic_backgrounds() -> Result<()> {
        let (w, h) = (700, 145);
        let s = CaptionStyle::default();
        let text = "¡Juntos! A new chapter begins.";
        let mut frame = Surface::render(w, h, 144, s, 2, text, false, false, false)?;
        let pixels = frame.pixels();
        assert!(pixels.iter().filter(|&&p| p == 0).count() > pixels.len() / 2);
        assert!(pixels.contains(&0xffffffff) && pixels.contains(&0xff000000));
        assert!(
            pixels
                .iter()
                .any(|&p| p >> 24 > 1 && p >> 24 < 254 && p & 0xffffff == 0)
        );
        let ink: Vec<_> = pixels
            .iter()
            .enumerate()
            .filter(|&(_, &p)| p == 0xffffffff)
            .map(|(i, _)| (i as i32) % w)
            .collect();
        assert!((ink.iter().max().unwrap() + ink.iter().min().unwrap() - w).abs() < 10);
        let style = CaptionStyle {
            text_rgb: 0xffdf83,
            outline_rgb: 0x341e41,
            outline_width: 4,
            shadow: CaptionShadow::Strong,
            size: 24,
        };
        let mut custom = Surface::render(w, h, 144, style, 2, text, false, true, false)?;
        assert!(custom.pixels().contains(&(0xff000000 | style.text_rgb)));
        assert!(custom.pixels().contains(&(0xff000000 | style.outline_rgb)));
        assert_eq!(custom.pixels()[0], 1 << 24);
        let mut hc = Surface::render(w, h, 144, s, 2, text, false, false, true)?;
        assert!(hc.pixels().iter().all(|p| p >> 24 == 255));
        let mut plain = Surface::render(
            w,
            h,
            144,
            CaptionStyle {
                outline_width: 0,
                shadow: CaptionShadow::Off,
                ..s
            },
            1,
            text,
            false,
            false,
            false,
        )?;
        assert!(!plain.pixels().contains(&0xff000000));
        // Exercise the same native alpha-blend path used in Settings. Never sample a desktop DC.
        for (name, bg) in [("light", 0xffedf0f5), ("dark", 0xff161821)] {
            let mut canvas = Surface::new(w, h * 2)?;
            canvas.pixels().fill(bg);
            frame.blit(
                canvas.dc,
                RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                },
            )?;
            custom.blit(
                canvas.dc,
                RECT {
                    left: 0,
                    top: h,
                    right: w,
                    bottom: h * 2,
                },
            )?;
            unsafe {
                GdiFlush();
            }
            assert_eq!(canvas.pixels()[0] & 0xffffff, bg & 0xffffff);
            if let Some(dir) = std::env::var_os("STOLAS_CAPTION_EVIDENCE") {
                let mut ppm = format!("P6\n{w} {}\n255\n", h * 2).into_bytes();
                for &p in canvas.pixels().iter() {
                    ppm.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
                }
                fs::write(PathBuf::from(dir).join(format!("caption-{name}.ppm")), ppm)?;
            }
        }
        Ok(())
    }
}
