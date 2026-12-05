use crate::palette;
use anyhow::{Result, ensure};
use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Phase {
    Listening,
    Finishing,
    ChooseSource,
    Preview,
}
impl Phase {
    fn label(self) -> &'static str {
        match self {
            Self::Listening => "Listening",
            Self::Finishing => "Finishing…",
            Self::ChooseSource => "Choose an audio source",
            Self::Preview => "Preview",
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

fn placement(work: RECT, field: RECT, cursor: Option<POINT>, dpi: i32, phase: Phase) -> RECT {
    let margin = px(16, dpi);
    let w = px(
        if phase == Phase::Preview {
            320
        } else if phase == Phase::ChooseSource {
            202
        } else {
            130
        },
        dpi,
    )
    .min(work.right - work.left);
    let h = px(if phase == Phase::Preview { 76 } else { 36 }, dpi).min(work.bottom - work.top);
    if phase == Phase::Preview {
        let x = field.left.clamp(work.left, work.right - w);
        let y1 = (field.bottom + margin / 2).clamp(work.top, work.bottom - h);
        let y2 = (field.top - h - margin / 2).clamp(work.top, work.bottom - h);
        for y in [y1, y2] {
            let hit = cursor.is_some_and(|p| p.x >= x && p.x < x + w && p.y >= y && p.y < y + h);
            if !hit && (y >= field.bottom || y + h <= field.top) {
                return RECT {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                };
            }
        }
    }
    let xs = [
        (work.right - margin - w).max(work.left),
        (work.left + margin).min(work.right - w),
    ];
    let ys = [
        (work.top + margin).min(work.bottom - h),
        (work.bottom - margin - h).max(work.top),
    ];
    ys.into_iter()
        .flat_map(|y| {
            xs.map(|x| RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            })
        })
        .min_by_key(|r| {
            let overlap = i64::from((r.right.min(field.right) - r.left.max(field.left)).max(0))
                * i64::from((r.bottom.min(field.bottom) - r.top.max(field.top)).max(0));
            let near = cursor.is_some_and(|p| {
                p.x >= r.left - margin
                    && p.x < r.right + margin
                    && p.y >= r.top - margin
                    && p.y < r.bottom + margin
            });
            (near, overlap)
        })
        .unwrap()
}

pub(super) struct Indicator {
    hwnd: HWND,
    shown: Option<(Phase, HWND)>,
    preview: String,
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
                hwnd,
                shown: None,
                preview: String::new(),
            };
            ensure!(
                SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) != 0,
                "Cannot initialize shortcut indicator."
            );
            Ok(indicator)
        }
    }
    pub fn update(&mut self, next: Option<(Phase, HWND)>) -> Result<()> {
        self.update_at(next, || {
            #[cfg(test)]
            {
                None
            }
            #[cfg(not(test))]
            {
                let mut cursor = POINT::default();
                (unsafe { GetCursorPos(&mut cursor) } != 0).then_some(cursor)
            }
        })
    }
    pub fn draft(&mut self, field: HWND, text: &str) -> Result<()> {
        if self.preview == text && self.shown == Some((Phase::Preview, field)) {
            return Ok(());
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
    fn update_at(
        &mut self,
        next: Option<(Phase, HWND)>,
        pointer: impl FnOnce() -> Option<POINT>,
    ) -> Result<()> {
        if self.shown == next {
            return Ok(());
        }
        unsafe {
            if let Some((phase, field)) = next {
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let mut field_rect = RECT::default();
                let monitor = MonitorFromWindow(field, MONITOR_DEFAULTTONEAREST);
                ensure!(
                    GetWindowRect(field, &mut field_rect) != 0
                        && GetMonitorInfoW(monitor, &mut info) != 0,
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
                    field_rect,
                    pointer(),
                    dpi.max(96) as i32,
                    phase,
                );
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, phase as isize);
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
        }
        Ok(())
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
    fn indicator_avoids_cursor_and_edit_on_scaled_secondary_monitor() {
        let work = RECT {
            left: -1600,
            top: -900,
            right: 0,
            bottom: 0,
        };
        let field = RECT {
            left: -1600,
            top: -900,
            right: -900,
            bottom: 0,
        };
        let cursor = POINT { x: -45, y: -860 };
        let r = placement(work, field, Some(cursor), 144, Phase::Listening);
        assert!(r.left >= field.right && r.top > cursor.y && r.bottom <= work.bottom);
        assert_eq!((r.right - r.left, r.bottom - r.top), (195, 54));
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
                    b.update_at(Some((phase, field)), || None)?;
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

unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            WM_NCHITTEST => HTTRANSPARENT as isize,
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut r = RECT::default();
                GetClientRect(h, &mut r);
                let mut hc = HIGHCONTRASTW {
                    cbSize: size_of::<HIGHCONTRASTW>() as u32,
                    ..Default::default()
                };
                let system =
                    SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0)
                        == 0
                        || hc.dwFlags & HCF_HIGHCONTRASTON != 0;
                let phase = if GetWindowLongPtrW(h, GWLP_USERDATA) == Phase::Preview as isize {
                    Phase::Preview
                } else if GetWindowLongPtrW(h, GWLP_USERDATA) == Phase::ChooseSource as isize {
                    Phase::ChooseSource
                } else if GetWindowLongPtrW(h, GWLP_USERDATA) == Phase::Finishing as isize {
                    Phase::Finishing
                } else {
                    Phase::Listening
                };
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
                let accent = if system {
                    GetSysColor(COLOR_WINDOWTEXT)
                } else if phase == Phase::Listening {
                    palette::ACCENT
                } else {
                    palette::INFO
                };
                SetDCBrushColor(dc, accent);
                let bar = RECT {
                    left: px(12, d),
                    right: px(16, d),
                    top: r.bottom / 4,
                    bottom: r.bottom * 3 / 4,
                };
                FillRect(dc, &bar, brush);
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
                r.left = px(24, d);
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
                EndPaint(h, &ps);
                0
            }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}
