#[path = "../src/floating_captions.rs"]
mod floating_captions;
#[path = "../src/glyph.rs"]
#[allow(dead_code)]
mod glyph;
#[path = "../src/palette.rs"]
#[allow(dead_code)]
mod palette;
#[path = "../src/profile.rs"]
mod profile;

use anyhow::{Result, ensure};
use floating_captions::{CaptionStyle, FloatingCaptions};
use std::{
    cell::Cell,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
thread_local! { static CLICKS: Cell<u32> = const { Cell::new(0) }; }
unsafe extern "system" fn black_button(h: HWND, m: u32, w: usize, l: isize) -> isize {
    unsafe {
        if m == WM_LBUTTONUP {
            CLICKS.set(CLICKS.get() + 1);
            return 0;
        }
        DefWindowProcW(h, m, w, l)
    }
}
fn pump(ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    unsafe {
        while Instant::now() < until {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}
struct Owned(HWND);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
fn title(h: HWND) -> String {
    let mut text = [0; 1024];
    let n = unsafe { GetWindowTextW(h, text.as_mut_ptr(), text.len() as i32) };
    String::from_utf16_lossy(&text[..n as usize])
}

#[test]
fn caption_state_is_opt_in() -> Result<()> {
    let c = FloatingCaptions::default();
    c.draft("provisional");
    c.confirm("final");
    c.set_style(CaptionStyle {
        size: 36,
        ..Default::default()
    });
    c.set_lines(1);
    c.set_click_through(true)?;
    ensure!(c.is_click_through() && !c.is_visible());
    c.clear();
    c.hide();
    c.set_click_through(false)?;
    ensure!(!c.is_click_through() && !c.is_visible());
    Ok(())
}

#[test]
#[ignore = "uses only a dedicated black counter window on an available interactive desktop"]
fn overlay_routes_clicks_and_preserves_focus() -> Result<()> {
    unsafe {
        let name = wide("WT.SyntheticCaptionCounter");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(black_button),
            lpszClassName: name.as_ptr(),
            hbrBackground: GetStockObject(BLACK_BRUSH) as _,
            ..Default::default()
        };
        ensure!(RegisterClassW(&wc) != 0);
        let target = Owned(CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            name.as_ptr(),
            wide("Synthetic caption counter").as_ptr(),
            WS_POPUP,
            40,
            40,
            200,
            140,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        ));
        ensure!(!target.0.is_null());
        let anchor = Owned(CreateWindowExW(
            WS_EX_TOOLWINDOW,
            name.as_ptr(),
            wide("Synthetic primary window").as_ptr(),
            WS_OVERLAPPEDWINDOW,
            40,
            40,
            160,
            120,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        ));
        ensure!(!anchor.0.is_null());
        ShowWindow(target.0, SW_SHOWNOACTIVATE);
        let fg = GetForegroundWindow();
        let overlay = FloatingCaptions::default();
        overlay.show(anchor.0)?;
        overlay.draft("primera hipótesis");
        overlay.draft("segunda hipótesis");
        let h = FindWindowW(
            wide("StolasCaptions.FloatingCaptions").as_ptr(),
            wide("Live draft: segunda hipótesis").as_ptr(),
        );
        ensure!(!h.is_null());
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        ensure!(pid == std::process::id());
        overlay.confirm("segunda hipótesis");
        ensure!(title(h) == "Confirmed: segunda hipótesis");
        overlay.draft("provisional");
        overlay.draft("");
        ensure!(title(h) == "Confirmed: segunda hipótesis");
        overlay.set_style(CaptionStyle {
            size: 24,
            ..Default::default()
        });
        let mut r = RECT::default();
        GetWindowRect(h, &mut r);
        overlay.set_lines(1);
        let mut compact = RECT::default();
        GetWindowRect(h, &mut compact);
        ensure!(compact.bottom - compact.top < r.bottom - r.top);
        overlay.set_lines(2);
        let window_rect = |hwnd| {
            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect);
            rect
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        ensure!(GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) != 0);
        ensure!(
            r.left >= info.rcWork.left
                && r.right <= info.rcWork.right
                && r.bottom <= info.rcWork.bottom
        );
        ensure!(
            SetWindowPos(
                target.0,
                h,
                r.left - 60,
                r.top - 60,
                r.right - r.left + 120,
                r.bottom - r.top + 120,
                SWP_NOACTIVATE
            ) != 0
        );
        ShowWindow(anchor.0, SW_SHOWMINNOACTIVE);
        ensure!(overlay.is_visible() && IsIconic(anchor.0) != 0 && GetForegroundWindow() == fg);
        let x = r.left + 80;
        let y = r.top + 35;
        let p = POINT { x, y };
        ensure!(
            WindowFromPoint(p) == h,
            "Synthetic overlay is obstructed; no input sent."
        );
        let mut original = POINT::default();
        GetCursorPos(&mut original);
        let click = |expected: HWND| -> Result<()> {
            ensure!(
                [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
                    .iter()
                    .all(|&k| GetAsyncKeyState(k as i32) >= 0)
            );
            ensure!(WindowFromPoint(p) == expected && SetCursorPos(x, y) != 0);
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor);
            ensure!(
                cursor.x == x && cursor.y == y && WindowFromPoint(cursor) == expected,
                "Synthetic hit changed; no click sent."
            );
            mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
            mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
            pump(80);
            Ok(())
        };
        click(h)?;
        ensure!(CLICKS.get() == 0 && GetForegroundWindow() == fg);
        overlay.set_click_through(true)?;
        pump(35);
        ensure!(overlay.is_click_through());
        click(target.0)?;
        ensure!(CLICKS.get() == 1);
        overlay.set_click_through(false)?;
        pump(35);
        ensure!(!overlay.is_click_through() && WindowFromPoint(p) == h);
        // Move only within the unobstructed test window and verify actual routed drag.
        ensure!(GetAsyncKeyState(VK_LBUTTON as i32) >= 0 && WindowFromPoint(p) == h);
        mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
        pump(40);
        let q = POINT {
            x: x + 30,
            y: y - 12,
        };
        if GetCapture() != h || WindowFromPoint(q) != h {
            mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
            anyhow::bail!("Synthetic drag target unavailable.")
        }
        SetCursorPos(q.x, q.y);
        pump(80);
        mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
        pump(30);
        let after = window_rect(h);
        ensure!(
            after.left == r.left + 30 && after.top == r.top - 12,
            "Caption did not move with drag."
        );
        let mut current = POINT::default();
        GetCursorPos(&mut current);
        if current.x == q.x && current.y == q.y {
            SetCursorPos(original.x, original.y);
        }
        let now = GetForegroundWindow();
        overlay.draft("We can follow the conversation here without switching windows.");
        pump(50);
        ensure!(GetForegroundWindow() == now);
        if std::env::var_os("STOLAS_CAPTION_FIXTURE_PAUSE").is_some() {
            pump(2500);
        }
        overlay.clear();
        ensure!(title(h) == "Captions: Waiting for speech…");
        overlay.hide();
        ensure!(!overlay.is_visible());
        overlay.draft("New synthetic words while hidden.");
        ensure!(
            title(h) == "Stolas Captions - Floating captions",
            "Hidden title exposed new speech."
        );
        overlay.show(anchor.0)?;
        ensure!(overlay.is_visible() && GetForegroundWindow() == now);
        ensure!(title(h) == "Live draft: New synthetic words while hidden.");
        drop(overlay);
        ensure!(IsWindow(h) == 0);
        eprintln!(
            "Verified: no focus change, minimize, draft/final replacement, bounds, 0→1 routed click, unlock, drag (+30,-12), clear, hide/show, destruction."
        );
    }
    Ok(())
}
