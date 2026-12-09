use super::wave::{self, Level};
use crate::palette;
use anyhow::{Result, ensure};
use std::{
    cell::Cell,
    mem::size_of,
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture},
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Phase {
    Listening,
    Finishing,
    ChooseSource,
    Preview,
    Place,
}
impl Phase {
    fn label(self) -> &'static str {
        match self {
            Self::Listening => "Listening",
            Self::Finishing => "Finishing…",
            Self::ChooseSource => "Choose an audio source",
            Self::Preview => "Preview",
            Self::Place => "Drag to position",
        }
    }
}
const EXTENDED: u32 =
    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn px(v: i32, d: i32) -> i32 {
    (v * d + 48) / 96
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub wave: bool,
    pub position: Option<(u16, u16)>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            wave: true,
            position: None,
        }
    }
}
impl Options {
    pub fn load() -> Result<Self> {
        let path = crate::profile::directory()?.join("indicator.txt");
        let text = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let parts: Vec<_> = text.split_whitespace().collect();
        let (&first, rest) = parts
            .split_first()
            .ok_or_else(|| anyhow::anyhow!("Empty indicator settings"))?;
        let position = match rest {
            ["auto"] => None,
            [x, y] => Some((x.parse()?, y.parse()?)),
            _ => anyhow::bail!("Invalid indicator position"),
        };
        Ok(Self {
            wave: first.parse()?,
            position,
        })
    }
    pub fn save(self) -> Result<()> {
        let pos = self
            .position
            .map_or_else(|| "auto".into(), |(x, y)| format!("{x} {y}"));
        crate::preferences::save_value(
            crate::profile::directory()?.join("indicator.txt"),
            &format!("{} {pos}", self.wave),
        )
    }
}
fn placement(work: RECT, pos: Option<(u16, u16)>, dpi: i32, phase: Phase) -> RECT {
    let margin = px(16, dpi);
    let w = px(
        if phase == Phase::Preview {
            320
        } else if phase == Phase::ChooseSource {
            270
        } else {
            216
        },
        dpi,
    )
    .min(work.right - work.left);
    let h = px(if phase == Phase::Preview { 80 } else { 44 }, dpi).min(work.bottom - work.top);
    let dx = work.right - work.left - w;
    let dy = work.bottom - work.top - h;
    let project = |v: u16, span: i32| ((i64::from(v) * i64::from(span) + 32767) / 65535) as i32;
    let (x, y) = pos.map_or((dx / 2, (dy - margin).max(0)), |(x, y)| {
        (project(x, dx), project(y, dy))
    });
    RECT {
        left: work.left + x,
        top: work.top + y,
        right: work.left + x + w,
        bottom: work.top + y + h,
    }
}

struct Paint {
    layout_dirty: Cell<bool>,
    drag: Cell<Option<(i32, i32)>>,
    #[cfg(test)]
    paints: Cell<u32>,
    #[cfg(test)]
    paint_ns: Cell<u128>,
    phase: Cell<Phase>,
    level: Cell<Level>,
    wave: Cell<bool>,
    motion: Cell<bool>,
    timer: Cell<bool>,
    origin: Instant,
}
impl Paint {
    fn animate(&self, now: Instant) -> bool {
        self.wave.get()
            && self.motion.get()
            && matches!(self.phase.get(), Phase::Listening | Phase::Preview)
            && self.level.get().at(now) > 0.
    }
}
pub(crate) struct Indicator {
    monitor: HMONITOR,
    checked: Instant,
    hwnd: HWND,
    shown: Option<(Phase, HWND)>,
    preview: String,
    options: Options,
    paint: Box<Paint>,
}
impl Indicator {
    pub fn new() -> Result<Self> {
        unsafe {
            let name = wide("StolasCaptions.HoldStatus");
            let cls = WNDCLASSW {
                lpfnWndProc: Some(proc),
                lpszClassName: name.as_ptr(),
                ..Default::default()
            };
            ensure!(
                RegisterClassW(&cls) != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS,
                "Cannot register shortcut indicator."
            );
            let hwnd = CreateWindowExW(
                EXTENDED,
                name.as_ptr(),
                wide("Hold to type").as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            ensure!(!hwnd.is_null(), "Cannot create shortcut indicator.");
            let indicator = Self {
                monitor: null_mut(),
                checked: Instant::now(),
                hwnd,
                shown: None,
                preview: String::new(),
                options: Options::default(),
                paint: Box::new(Paint {
                    layout_dirty: Cell::new(false),
                    drag: Cell::new(None),
                    #[cfg(test)]
                    paints: Cell::new(0),
                    #[cfg(test)]
                    paint_ns: Cell::new(0),
                    phase: Cell::new(Phase::Listening),
                    level: Cell::new(Level::default()),
                    wave: Cell::new(true),
                    motion: Cell::new(false),
                    timer: Cell::new(false),
                    origin: Instant::now(),
                }),
            };
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (&*indicator.paint as *const Paint) as isize,
            );
            ensure!(
                SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) != 0,
                "Cannot initialize shortcut indicator."
            );
            Ok(indicator)
        }
    }
    pub(super) fn configure(&mut self, options: Options, level: Level) {
        self.paint.level.set(level);
        if self.options != options {
            if self.options.position != options.position {
                self.paint.layout_dirty.set(true);
            }
            self.options = options;
            self.paint.wave.set(options.wave);
            if self.shown.is_some() {
                unsafe {
                    InvalidateRect(self.hwnd, null(), 0);
                }
            }
        }
    }
    pub(super) fn update(&mut self, next: Option<(Phase, HWND)>) -> Result<()> {
        self.update_at(next)
    }
    pub fn draft(&mut self, field: HWND, text: &str) -> Result<()> {
        if self.preview == text && self.shown == Some((Phase::Preview, field)) {
            return self.update(Some((Phase::Preview, field)));
        }
        self.preview.clear();
        self.preview.push_str(text);
        self.shown = None;
        self.update(Some((Phase::Preview, field)))
    }
    #[cfg(test)]
    pub(super) fn visible_label(&self) -> String {
        let mut title = [0u16; 192];
        unsafe {
            let n = GetWindowTextW(self.hwnd, title.as_mut_ptr(), 192);
            String::from_utf16_lossy(&title[..n as usize])
        }
    }
    fn update_at(&mut self, next: Option<(Phase, HWND)>) -> Result<()> {
        if self.shown == next
            && let Some((_, field)) = next
            && self.checked.elapsed().as_millis() >= 250
        {
            self.checked = Instant::now();
            if unsafe { MonitorFromWindow(field, MONITOR_DEFAULTTONEAREST) } != self.monitor {
                self.paint.layout_dirty.set(true);
            }
        }
        if self.shown == next && !self.paint.layout_dirty.replace(false) {
            return self.sync_timer();
        }
        unsafe {
            if let Some((phase, field)) = next {
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let monitor = MonitorFromWindow(field, MONITOR_DEFAULTTONEAREST);
                self.monitor = monitor;
                ensure!(
                    GetMonitorInfoW(monitor, &mut info) != 0,
                    "Cannot position shortcut indicator."
                );
                let (mut dpi_x, mut dpi_y) = (0, 0);
                let dpi =
                    if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) >= 0 {
                        dpi_x
                    } else {
                        GetDpiForWindow(field)
                    };
                let r = placement(
                    info.rcWork,
                    self.options.position,
                    dpi.max(96) as i32,
                    phase,
                );
                self.paint.phase.set(phase);
                let radius = px(16, dpi.max(96) as i32);
                let region = CreateRoundRectRgn(
                    0,
                    0,
                    r.right - r.left + 1,
                    r.bottom - r.top + 1,
                    radius,
                    radius,
                );
                if !region.is_null() && SetWindowRgn(self.hwnd, region, 0) == 0 {
                    DeleteObject(region);
                }
                self.paint.motion.set(motion_allowed());
                if phase == Phase::Preview {
                    SetWindowTextW(
                        self.hwnd,
                        wide(&format!("Preview\n{}", self.preview)).as_ptr(),
                    );
                } else {
                    self.preview.clear();
                    SetWindowTextW(self.hwnd, wide(phase.label()).as_ptr());
                }
                ensure!(
                    SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW
                    ) != 0,
                    "Cannot show shortcut indicator."
                );
                InvalidateRect(self.hwnd, null(), 0);
                UpdateWindow(self.hwnd);
            } else {
                ShowWindow(self.hwnd, SW_HIDE);
                self.preview.clear();
                SetWindowTextW(self.hwnd, wide("Hold to type").as_ptr());
            }
            self.shown = next;
            self.sync_timer()?;
        }
        Ok(())
    }
    fn sync_timer(&self) -> Result<()> {
        let wanted = self.shown.is_some() && self.paint.animate(Instant::now());
        unsafe {
            if wanted && !self.paint.timer.get() {
                ensure!(
                    SetTimer(self.hwnd, 1, wave::FRAME_MS, None) != 0,
                    "Cannot start indicator timer"
                );
                self.paint.timer.set(true);
            } else if !wanted && self.paint.timer.replace(false) {
                KillTimer(self.hwnd, 1);
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
        Ok(())
    }
    pub fn reposition(field: HWND, options: Options) -> Result<Self> {
        let mut panel = Self::new()?;
        panel.options = options;
        panel.paint.wave.set(options.wave);
        unsafe {
            SetWindowLongW(
                panel.hwnd,
                GWL_EXSTYLE,
                (EXTENDED & !WS_EX_TRANSPARENT) as i32,
            );
        }
        panel.update(Some((Phase::Place, field)))?;
        Ok(panel)
    }
    pub fn position(&self) -> Result<(u16, u16)> {
        unsafe {
            let mut r = RECT::default();
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            ensure!(
                GetWindowRect(self.hwnd, &mut r) != 0
                    && GetMonitorInfoW(
                        MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                        &mut info
                    ) != 0,
                "Cannot read indicator position"
            );
            let w = info.rcWork;
            let norm = |value: i32, span: i32| {
                if span <= 0 {
                    32768
                } else {
                    (i64::from(value.clamp(0, span)) * 65535 / i64::from(span)) as u16
                }
            };
            Ok((
                norm(r.left - w.left, w.right - w.left - (r.right - r.left)),
                norm(r.top - w.top, w.bottom - w.top - (r.bottom - r.top)),
            ))
        }
    }
    pub fn nudge(&self, dx: i32, dy: i32) -> Result<()> {
        unsafe {
            let mut r = RECT::default();
            let mut m = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            ensure!(
                GetWindowRect(self.hwnd, &mut r) != 0
                    && GetMonitorInfoW(
                        MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                        &mut m
                    ) != 0,
                "Cannot move indicator"
            );
            let d = GetDpiForWindow(self.hwnd).max(96) as i32;
            let a = m.rcWork;
            let x =
                (r.left + dx * px(8, d)).clamp(a.left, (a.right - (r.right - r.left)).max(a.left));
            let y =
                (r.top + dy * px(8, d)).clamp(a.top, (a.bottom - (r.bottom - r.top)).max(a.top));
            ensure!(
                SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER
                ) != 0,
                "Cannot move indicator"
            );
        }
        Ok(())
    }
}
unsafe fn motion_allowed() -> bool {
    unsafe {
        let mut anim = 0i32;
        let mut hc = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut anim).cast(), 0) != 0
            && anim != 0
            && SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0) != 0
            && hc.dwFlags & HCF_HIGHCONTRASTON == 0
    }
}
impl Drop for Indicator {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    #[test]
    fn indicator_tracks_work_area_at_different_scales() {
        let work = RECT {
            left: -1600,
            top: -900,
            right: 0,
            bottom: 0,
        };
        let r = placement(work, None, 144, Phase::Listening);
        assert_eq!(
            (r.left + r.right, r.bottom),
            (work.left + work.right, work.bottom - 24)
        );
        for dpi in [96, 144, 192] {
            let r = placement(work, Some((65535, 0)), dpi, Phase::Preview);
            assert_eq!((r.right, r.top), (work.right, work.top));
            assert_eq!(r.right - r.left, px(320, dpi));
        }
    }
    #[test]
    fn indicator_routes_through_on_non_input_desktop() -> Result<()> {
        use windows_sys::Win32::System::{
            StationsAndDesktops::*,
            Threading::{GetCurrentProcessId, GetCurrentThreadId},
        };
        std::thread::spawn(|| unsafe {
            let old = GetThreadDesktop(GetCurrentThreadId());
            let name = wide(&format!(
                "StolasCaptions-hold-test-{}-{}",
                GetCurrentProcessId(),
                GetCurrentThreadId()
            ));
            let desktop = CreateDesktopW(
                name.as_ptr(),
                null(),
                null(),
                0,
                DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS,
                null(),
            );
            ensure!(!desktop.is_null(), "Cannot create isolated test desktop.");
            ensure!(
                SetThreadDesktop(desktop) != 0 && GetThreadDesktop(GetCurrentThreadId()) != old,
                "Isolation unavailable; no window created."
            );
            let check = (|| -> Result<()> {
                let mut b = Indicator::new()?;
                let field = CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    wide("EDIT").as_ptr(),
                    wide("Synthetic edit host").as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    10,
                    10,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null(),
                );
                ensure!(!field.is_null());
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                ensure!(
                    GetMonitorInfoW(
                        MonitorFromWindow(field, MONITOR_DEFAULTTONEAREST),
                        &mut info
                    ) != 0
                );
                let r = info.rcWork;
                ensure!(
                    SetWindowPos(
                        field,
                        null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW
                    ) != 0
                );
                let active = GetActiveWindow();
                for phase in [Phase::Listening, Phase::Finishing, Phase::ChooseSource] {
                    b.update(Some((phase, field)))?;
                    ensure!(IsWindowVisible(b.hwnd) != 0 && GetActiveWindow() == active);
                    ensure!((GetWindowLongW(b.hwnd, GWL_EXSTYLE) as u32 & EXTENDED) == EXTENDED);
                    let mut bounds = RECT::default();
                    GetWindowRect(b.hwnd, &mut bounds);
                    let pt = POINT {
                        x: (bounds.left + bounds.right) / 2,
                        y: (bounds.top + bounds.bottom) / 2,
                    };
                    let hit = WindowFromPoint(pt);
                    ensure!(
                        hit == field,
                        "Private hit did not reach test edit: null={}, indicator={}.",
                        hit.is_null(),
                        hit == b.hwnd
                    );
                    let mut label = [0; 32];
                    let n = GetWindowTextW(b.hwnd, label.as_mut_ptr(), 32);
                    ensure!(String::from_utf16_lossy(&label[..n as usize]) == phase.label());
                }
                exercise_wave_and_drag(&mut b, field)?;
                b.update(None)?;
                ensure!(IsWindowVisible(b.hwnd) == 0 && GetActiveWindow() == active);
                let hwnd = b.hwnd;
                drop(b);
                ensure!(IsWindow(hwnd) == 0);
                DestroyWindow(field);
                Ok(())
            })();
            // End the worker on its private desktop; never reattach a UI thread to the user's.
            Ok::<_, anyhow::Error>((desktop as usize, check))
        })
        .join()
        .unwrap()
        .and_then(|(desktop, result)| {
            ensure!(unsafe { CloseDesktop(desktop as _) } != 0);
            result
        })
    }
}

#[cfg(test)]
fn exercise_wave_and_drag(b: &mut Indicator, field: HWND) -> Result<()> {
    use std::time::Duration;
    unsafe {
        let moving = Indicator::reposition(field, Options::default())?;
        let old = moving.position()?;
        ensure!(SendMessageW(moving.hwnd, WM_NCHITTEST, 0, 0) == HTCLIENT as isize);
        SendMessageW(moving.hwnd, WM_LBUTTONDOWN, 1, (10 << 16) | 10);
        SendMessageW(
            moving.hwnd,
            WM_MOUSEMOVE,
            1,
            ((-65i32 as u16 as isize) << 16) | (-70i32 as u16 as isize),
        );
        SendMessageW(moving.hwnd, WM_LBUTTONUP, 0, 0);
        let pos = moving.position()?;
        ensure!(old != pos && GetCapture() != moving.hwnd);
        drop(moving);
        let mut options = Options {
            wave: true,
            position: Some(pos),
        };
        b.configure(options, Level::default());
        b.update(Some((Phase::Listening, field)))?;
        let loaded = b.position()?;
        ensure!(loaded.0.abs_diff(pos.0) < 150 && loaded.1.abs_diff(pos.1) < 150);
        options.position = None;
        b.configure(options, Level::default());
        b.update(Some((Phase::Listening, field)))?;
        ensure!(b.position()? == old);
        let mut level = Level::default();
        let silence = vec![0; 640];
        let pcm: Vec<_> = (0..320)
            .flat_map(|i| ((i as f32 * 0.12).sin().mul_add(9200., 0.) as i16).to_le_bytes())
            .collect();
        let start = Instant::now();
        level.packet(&silence, start);
        ensure!(level.at(start) == 0.);
        // Force motion only inside the private fixture, never change the OS preference.
        b.paint.motion.set(true);
        let pump = || {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
        };
        let begin = b.paint.paints.get();
        let cost_start = b.paint.paint_ns.get();
        let folder = std::env::var_os("STOLAS_PANEL_FRAMES").map(std::path::PathBuf::from);
        let mut paint_us = Vec::new();
        for i in 0..45 {
            let now = Instant::now();
            level.packet(if (5..28).contains(&i) { &pcm } else { &silence }, now);
            b.configure(options, level);
            b.update(Some((Phase::Listening, field)))?;
            pump();
            let (time, pixels) = fixture_frame(b.hwnd)?;
            if let Some(dir) = &folder {
                std::fs::write(dir.join(format!("{i:02}.ppm")), pixels)?;
            }
            paint_us.push(time);
            std::thread::sleep(Duration::from_millis(34));
        }
        let elapsed = start.elapsed().as_secs_f64();
        let wave_paints = b.paint.paints.get() - begin;
        let average_us =
            (b.paint.paint_ns.get() - cost_start) / u128::from(wave_paints.max(1)) / 1000;
        paint_us.sort();
        ensure!(wave_paints > 0 && wave_paints as f64 <= elapsed * 30. + 2.);
        ensure!(level.at(Instant::now() + Duration::from_secs(1)) == 0.);
        b.draft(field, "Un ejemplo de voz local.")?;
        ensure!(b.visible_label() == "Preview\nUn ejemplo de voz local.");
        if let Some(dir) = &folder {
            std::fs::write(dir.join("preview.ppm"), fixture_frame(b.hwnd)?.1)?;
        }
        b.update(Some((Phase::Finishing, field)))?;
        ensure!(!b.paint.timer.get());
        b.update(Some((Phase::Listening, field)))?;
        b.paint.motion.set(false);
        level.packet(&pcm, Instant::now());
        b.configure(options, level);
        b.sync_timer()?;
        ensure!(
            !b.paint.timer.get(),
            "Reduced motion must suppress wave ticks"
        );
        options.wave = false;
        b.configure(options, level);
        b.update(Some((Phase::Listening, field)))?;
        pump();
        let base = b.paint.paints.get();
        let mut static_us = Vec::new();
        for _ in 0..45 {
            level.packet(&pcm, Instant::now());
            b.configure(options, level);
            b.update(Some((Phase::Listening, field)))?;
            pump();
            static_us.push(fixture_frame(b.hwnd)?.0);
        }
        static_us.sort();
        ensure!(!b.paint.timer.get() && b.paint.paints.get() == base);
        b.update(None)?;
        pump();
        let hidden = b.paint.paints.get();
        std::thread::sleep(Duration::from_millis(125));
        pump();
        ensure!(!b.paint.timer.get() && b.paint.paints.get() == hidden);
        eprintln!(
            "Wave: {wave_paints} WM_PAINT in {elapsed:.2}s (includes silent intervals); actual WM_PAINT mean {average_us} us; offscreen paint median/p95 {}/{} us. Static: 0 scheduled paints, median/p95 {}/{} us. Hidden: 0 scheduled paints.",
            paint_us[22], paint_us[42], static_us[22], static_us[42]
        );
        Ok(())
    }
}
#[cfg(test)]
fn fixture_frame(hwnd: HWND) -> Result<(u128, Vec<u8>)> {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r);
        let dc = CreateCompatibleDC(null_mut());
        ensure!(!dc.is_null());
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: r.right,
                biHeight: -r.bottom,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut ptr = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        ensure!(!bmp.is_null());
        let old = SelectObject(dc, bmp);
        let t = Instant::now();
        SendMessageW(hwnd, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
        GdiFlush();
        let cost = t.elapsed().as_micros();
        let mut ppm = format!("P6\n{} {}\n255\n", r.right, r.bottom).into_bytes();
        for p in std::slice::from_raw_parts(ptr.cast::<u8>(), (r.right * r.bottom * 4) as usize)
            .chunks_exact(4)
        {
            ppm.extend([p[2], p[1], p[0]]);
        }
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        Ok((cost, ppm))
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        let Some(state) = (GetWindowLongPtrW(h, GWLP_USERDATA) as *const Paint).as_ref() else {
            return DefWindowProcW(h, msg, w, l);
        };
        match msg {
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            WM_NCHITTEST => {
                if state.phase.get() == Phase::Place {
                    HTCLIENT as isize
                } else {
                    HTTRANSPARENT as isize
                }
            }
            WM_LBUTTONDOWN if state.phase.get() == Phase::Place => {
                state
                    .drag
                    .set(Some((l as i16 as i32, (l >> 16) as i16 as i32)));
                SetCapture(h);
                0
            }
            WM_MOUSEMOVE if GetCapture() == h && state.drag.get().is_some() => {
                let (dx, dy) = state.drag.get().unwrap();
                let mut pt = POINT {
                    x: l as i16 as i32,
                    y: (l >> 16) as i16 as i32,
                };
                ClientToScreen(h, &mut pt);
                let mut r = RECT::default();
                GetWindowRect(h, &mut r);
                let mut m = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut m) != 0 {
                    let a = m.rcWork;
                    let x = (pt.x - dx).clamp(a.left, (a.right - (r.right - r.left)).max(a.left));
                    let y = (pt.y - dy).clamp(a.top, (a.bottom - (r.bottom - r.top)).max(a.top));
                    SetWindowPos(
                        h,
                        null_mut(),
                        x,
                        y,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                    );
                }
                0
            }
            WM_LBUTTONUP if state.phase.get() == Phase::Place => {
                state.drag.set(None);
                if GetCapture() == h {
                    ReleaseCapture();
                }
                0
            }
            WM_CAPTURECHANGED => {
                state.drag.set(None);
                0
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                state.layout_dirty.set(true);
                0
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED => {
                state.layout_dirty.set(true);
                state.motion.set(motion_allowed());
                InvalidateRect(h, null(), 0);
                0
            }
            WM_TIMER if w == 1 => {
                if !state.timer.get() {
                    return 0;
                }
                if !state.animate(Instant::now()) || IsWindowVisible(h) == 0 {
                    KillTimer(h, 1);
                    state.timer.set(false);
                }
                InvalidateRect(h, null(), 0);
                0
            }
            WM_ERASEBKGND => 1,
            WM_PAINT | WM_PRINTCLIENT => {
                #[cfg(test)]
                let begin = Instant::now();
                #[cfg(test)]
                if msg == WM_PAINT {
                    state.paints.set(state.paints.get() + 1);
                }
                let mut ps = PAINTSTRUCT::default();
                let target = if msg == WM_PAINT {
                    BeginPaint(h, &mut ps)
                } else {
                    w as HDC
                };
                let mut r = RECT::default();
                GetClientRect(h, &mut r);
                let back = if msg == WM_PAINT {
                    CreateCompatibleDC(target)
                } else {
                    null_mut()
                };
                let bitmap = if back.is_null() {
                    null_mut()
                } else {
                    CreateCompatibleBitmap(target, r.right, r.bottom)
                };
                let dc = if bitmap.is_null() { target } else { back };
                let original = if bitmap.is_null() {
                    null_mut()
                } else {
                    SelectObject(back, bitmap)
                };
                let size = (r.right, r.bottom);
                let mut hc = HIGHCONTRASTW {
                    cbSize: size_of::<HIGHCONTRASTW>() as u32,
                    ..Default::default()
                };
                let system =
                    SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0)
                        == 0
                        || hc.dwFlags & HCF_HIGHCONTRASTON != 0;
                let phase = state.phase.get();
                let brush = GetStockObject(DC_BRUSH);
                SetDCBrushColor(
                    dc,
                    if system {
                        GetSysColor(COLOR_WINDOW)
                    } else {
                        palette::RAIL
                    },
                );
                FillRect(dc, &r, brush);
                let d = GetDpiForWindow(h).max(96) as i32;
                let graph = RECT {
                    left: px(12, d),
                    right: px(66, d),
                    top: px(7, d),
                    bottom: px(37, d),
                };
                let level = if state.motion.get()
                    && state.wave.get()
                    && matches!(phase, Phase::Listening | Phase::Preview)
                {
                    state.level.get().at(Instant::now())
                } else {
                    0.
                };
                wave::draw(
                    dc,
                    graph,
                    level,
                    state.origin.elapsed().as_secs_f32() * 6.,
                    system,
                );
                let font = CreateFontW(
                    -px(15, d),
                    0,
                    0,
                    0,
                    600,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    CLEARTYPE_QUALITY as u32,
                    0,
                    wide("Segoe UI").as_ptr(),
                );
                let old = SelectObject(
                    dc,
                    if font.is_null() {
                        GetStockObject(DEFAULT_GUI_FONT)
                    } else {
                        font
                    },
                );
                SetTextColor(
                    dc,
                    if system {
                        GetSysColor(COLOR_WINDOWTEXT)
                    } else {
                        palette::INK
                    },
                );
                SetBkMode(dc, TRANSPARENT as i32);
                r.left = px(78, d);
                let mut title = [0u16; 192];
                let count = GetWindowTextW(h, title.as_mut_ptr(), title.len() as i32);
                let flags = if phase == Phase::Preview {
                    r.top += px(5, d);
                    r.right -= px(6, d);
                    DT_WORDBREAK | DT_END_ELLIPSIS
                } else {
                    DT_SINGLELINE | DT_VCENTER
                };
                DrawTextW(dc, title.as_ptr(), count, &mut r, flags | DT_NOPREFIX);
                SelectObject(dc, old);
                if !font.is_null() {
                    DeleteObject(font);
                }
                if !bitmap.is_null() {
                    BitBlt(target, 0, 0, size.0, size.1, back, 0, 0, SRCCOPY);
                    SelectObject(back, original);
                    DeleteObject(bitmap);
                }
                if !back.is_null() {
                    DeleteDC(back);
                }
                if msg == WM_PAINT {
                    EndPaint(h, &ps);
                    #[cfg(test)]
                    state
                        .paint_ns
                        .set(state.paint_ns.get() + begin.elapsed().as_nanos());
                }
                0
            }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}
