use crate::{
    App,
    appearance::{hwnd, px},
    glyph::Glyph,
    nwg, palette, transcript_view,
};
use anyhow::{Result, ensure};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HWND, POINT, RECT},
    Graphics::Gdi::*,
    System::{DataExchange::*, Memory::*},
    UI::{Controls::*, Input::KeyboardAndMouse::*, Shell::DefSubclassProc, WindowsAndMessaging::*},
};

const REFRESH: u32 = WM_APP + 323;
const FEEDBACK: usize = 0x5031;
const LATEST: usize = 0;
const POINTED: usize = 1;

struct Paragraph {
    range: std::ops::Range<usize>,
    text: String,
}

#[derive(Default)]
pub struct ParagraphCopy {
    // Native edit offsets are UTF-16 code units, not bytes or wrapped line numbers.
    rows: RefCell<Vec<Paragraph>>,
    shown: [Cell<Option<(usize, bool)>>; 2],
    hover_y: Cell<Option<i32>>,
    held: Cell<Option<(usize, usize, usize)>>, // button, paragraph, byte length at press
    releasing: Cell<bool>,
    copied: Cell<Option<usize>>,
    pending: Cell<bool>,
    dpi: Cell<i32>,
}

impl App {
    pub(crate) fn append_confirmed(&self, text: &str, paragraph: bool) -> bool {
        if text.is_empty() {
            return true;
        }
        let Some(range) = transcript_view::append(&self.text, text, paragraph) else {
            return false;
        };
        let mut rows = self.paragraphs.rows.borrow_mut();
        if !paragraph && let Some(last) = rows.last_mut() {
            last.range.end = range.end;
            last.text.push(' ');
            last.text.push_str(text);
        } else {
            rows.push(Paragraph {
                range,
                text: text.to_owned(),
            });
        }
        drop(rows);
        self.queue_paragraph_refresh();
        true
    }

    pub(crate) fn clear_confirmed(&self) {
        if let Some((slot, _, _)) = self.paragraphs.held.take() {
            unsafe {
                SendMessageW(
                    hwnd(&self.paragraph_button(slot).handle),
                    WM_CANCELMODE,
                    0,
                    0,
                );
            }
        }
        self.paragraphs.rows.borrow_mut().clear();
        self.paragraphs.copied.set(None);
        self.paragraphs.hover_y.set(None);
        self.text.clear();
        self.refresh_paragraphs();
    }

    fn queue_paragraph_refresh(&self) {
        if !self.paragraphs.pending.replace(true) {
            unsafe {
                PostMessageW(hwnd(&self.window.handle), REFRESH, 0, 0);
            }
        }
    }

    fn paragraph_button(&self, slot: usize) -> &nwg::Button {
        if slot == LATEST {
            &self.latest_copy
        } else {
            &self.pointed_copy
        }
    }

    fn paragraph_at(&self, offset: usize) -> Option<usize> {
        let rows = self.paragraphs.rows.borrow();
        let idx = rows
            .partition_point(|r| r.range.start <= offset)
            .checked_sub(1)?;
        (offset <= rows[idx].range.end).then_some(idx)
    }

    pub(crate) fn layout_paragraphs(&self, dpi: i32) {
        self.paragraphs.dpi.set(dpi);
        self.refresh_paragraphs();
    }

    fn refresh_paragraphs(&self) {
        let state = &self.paragraphs;
        let edit = hwnd(&self.text.handle);
        let rows = state.rows.borrow();
        let last = rows.len().checked_sub(1);
        if !self.text.visible() || last.is_none() {
            drop(rows);
            for slot in [POINTED, LATEST] {
                self.place_paragraph(slot, None);
            }
            return;
        }
        if state.held.get().is_some() {
            return;
        }
        let last = last.unwrap();
        let layout = EditLines::new(edit);
        let d = state.dpi.get().max(96);
        let side = px(32, d);
        let locate = |idx: usize| {
            let start = layout.line(rows[idx].range.start);
            let end = layout.line(rows[idx].range.end - 1);
            let y = layout.y(start);
            if y >= layout.area.bottom
                || layout.y(end).saturating_add(layout.height) <= layout.area.top
            {
                return None;
            }
            let mut p = POINT {
                x: layout.area.right + 1,
                y: y.clamp(
                    layout.area.top,
                    (layout.area.bottom - side).max(layout.area.top),
                ),
            };
            unsafe {
                MapWindowPoints(edit, GetParent(edit), &mut p, 1);
            }
            Some(p)
        };
        let focus = unsafe { GetFocus() };
        let active = state
            .hover_y
            .get()
            .and_then(|y| layout.offset_at(y))
            .and_then(|offset| self.paragraph_at(offset))
            .or_else(|| {
                if focus == edit {
                    self.paragraph_at(self.text.selection().start as usize)
                } else if focus == hwnd(&self.pointed_copy.handle) {
                    state.shown[POINTED].get().map(|(id, _)| id)
                } else {
                    None
                }
            })
            .or(state.copied.get());
        let pointed = active
            .filter(|&idx| idx != last)
            .and_then(|idx| Some((idx, locate(idx)?)));
        let latest = locate(last)
            .filter(|p| pointed.is_none_or(|(_, q)| (p.y - q.y).abs() >= side))
            .unwrap_or_else(|| {
                let panel = hwnd(&self.panel_button.handle);
                let mut p = POINT::default();
                unsafe {
                    MapWindowPoints(panel, GetParent(panel), &mut p, 1);
                }
                p.x -= side + px(5, d);
                p
            });
        drop(rows);
        self.place_paragraph(POINTED, pointed.map(|(i, p)| (i, p, side)));
        self.place_paragraph(LATEST, Some((last, latest, side)));
    }

    fn place_paragraph(&self, slot: usize, placement: Option<(usize, POINT, i32)>) {
        let button = self.paragraph_button(slot);
        let h = hwnd(&button.handle);
        let old = &self.paragraphs.shown[slot];
        let Some((idx, p, side)) = placement else {
            old.set(None);
            if button.visible() {
                unsafe {
                    ShowWindow(h, SW_HIDE);
                }
            }
            return;
        };
        let checked = self.paragraphs.copied.get() == Some(idx);
        if old.replace(Some((idx, checked))) != Some((idx, checked)) {
            let action = if checked { "Copied" } else { "Copy" };
            let what = if slot == LATEST {
                "latest paragraph"
            } else {
                "paragraph"
            };
            button.set_text(&format!("{action} {what} {}", idx + 1));
            unsafe {
                InvalidateRect(h, null(), 0);
            }
        }
        unsafe {
            let mut r = RECT::default();
            GetWindowRect(h, &mut r);
            MapWindowPoints(null_mut(), GetParent(h), (&raw mut r).cast(), 2);
            if (r.left, r.top, r.right - r.left, r.bottom - r.top) != (p.x, p.y, side, side)
                || !button.visible()
            {
                SetWindowPos(
                    h,
                    null_mut(),
                    p.x,
                    p.y,
                    side,
                    side,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }

    fn copy_paragraph(
        &self,
        idx: usize,
        bytes: Option<usize>,
        write: &impl Fn(HWND, &[u16]) -> Result<()>,
    ) {
        let rows = self.paragraphs.rows.borrow();
        let Some(row) = rows.get(idx) else {
            return;
        };
        let text = &row.text[..bytes.unwrap_or(row.text.len())];
        let data: Vec<_> = text.encode_utf16().chain([0]).collect();
        drop(rows);
        let root = hwnd(&self.window.handle);
        let result = write(root, &data);
        self.paragraphs.copied.set(None);
        match result {
            Ok(()) => unsafe {
                self.feedback_clear("paragraph-copy");
                if SetTimer(root, FEEDBACK, 1200, None) != 0 {
                    self.paragraphs.copied.set(Some(idx));
                }
            },
            Err(e) => {
                let message = format!("Could not copy paragraph: {e}");
                self.status.set_text(&message);
                self.feedback_error("paragraph-copy", &message);
            }
        }
        self.queue_paragraph_refresh();
    }
}

struct EditLines {
    edit: HWND,
    area: RECT,
    first: i32,
    height: i32,
}
impl EditLines {
    fn new(edit: HWND) -> Self {
        unsafe {
            let mut area = RECT::default();
            SendMessageW(edit, EM_GETRECT, 0, (&raw mut area) as isize);
            let dc = GetDC(edit);
            let old = SelectObject(dc, SendMessageW(edit, WM_GETFONT, 0, 0) as _);
            let mut tm = TEXTMETRICW::default();
            GetTextMetricsW(dc, &mut tm);
            SelectObject(dc, old);
            ReleaseDC(edit, dc);
            Self {
                edit,
                area,
                first: SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0) as i32,
                height: tm.tmHeight.max(1),
            }
        }
    }
    fn line(&self, offset: usize) -> i32 {
        unsafe { SendMessageW(self.edit, EM_LINEFROMCHAR, offset, 0) as i32 }
    }
    fn y(&self, line: i32) -> i32 {
        self.area
            .top
            .saturating_add((line - self.first).saturating_mul(self.height))
    }
    fn offset_at(&self, y: i32) -> Option<usize> {
        if !(self.area.top..self.area.bottom).contains(&y) {
            return None;
        }
        let line = self.first + (y - self.area.top) / self.height;
        usize::try_from(unsafe { SendMessageW(self.edit, EM_LINEINDEX, line as usize, 0) }).ok()
    }
}

pub fn write_clipboard(owner: HWND, data: &[u16]) -> Result<()> {
    use std::io::Error;
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    unsafe {
        let mut mem = GlobalAlloc(GMEM_MOVEABLE, size_of_val(data));
        ensure!(!mem.is_null(), "{}", Error::last_os_error());
        let result = (|| -> Result<()> {
            let ptr = GlobalLock(mem).cast::<u16>();
            ensure!(!ptr.is_null(), "{}", Error::last_os_error());
            ptr.copy_from_nonoverlapping(data.as_ptr(), data.len());
            GlobalUnlock(mem);
            ensure!(OpenClipboard(owner) != 0, "{}", Error::last_os_error());
            let success =
                EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT.0 as u32, mem).is_null();
            let error = Error::last_os_error();
            if success {
                mem = null_mut();
            } // Ownership passed to Windows.
            let closed = CloseClipboard();
            ensure!(success, "{error}");
            ensure!(closed != 0, "{}", Error::last_os_error());
            Ok(())
        })();
        if !mem.is_null() {
            GlobalFree(mem);
        }
        result
    }
}

// Two ordinary buttons expose Invoke to UI Automation without a window per paragraph.
pub fn bind(
    app: &Rc<crate::app_ui::AppUi>,
    handlers: &mut Vec<nwg::RawEventHandler>,
    write: impl Fn(HWND, &[u16]) -> Result<()> + Clone + 'static,
) -> Result<()> {
    let weak = Rc::downgrade(app);
    let sink = write.clone();
    handlers.push(nwg::bind_raw_event_handler(
        &app.window.handle,
        0x10142,
        move |_, m, w, l| {
            let a = weak.upgrade()?;
            match m {
                REFRESH => {
                    a.paragraphs.pending.set(false);
                    a.refresh_paragraphs();
                }
                WM_TIMER if w == FEEDBACK => {
                    unsafe {
                        KillTimer(hwnd(&a.window.handle), FEEDBACK);
                    }
                    a.paragraphs.copied.set(None);
                    a.refresh_paragraphs();
                }
                WM_COMMAND
                    if l as HWND == hwnd(&a.text.handle) && w >> 16 == EN_VSCROLL as usize =>
                {
                    a.queue_paragraph_refresh();
                    return None;
                }
                WM_COMMAND if w >> 16 == BN_CLICKED as usize => {
                    let slot = [LATEST, POINTED]
                        .into_iter()
                        .find(|&s| hwnd(&a.paragraph_button(s).handle) == l as HWND)?;
                    let (idx, _) = a.paragraphs.shown[slot].get()?;
                    if !a.paragraph_button(slot).visible() {
                        return Some(0);
                    }
                    let len = a
                        .paragraphs
                        .held
                        .get()
                        .filter(|&(s, id, _)| (s, id) == (slot, idx))
                        .map(|(_, _, len)| len);
                    a.copy_paragraph(idx, len, &sink);
                }
                _ => return None,
            }
            Some(0)
        },
    )?);
    for (slot, control) in [
        (None, &app.text.handle),
        (Some(POINTED), &app.pointed_copy.handle),
        (Some(LATEST), &app.latest_copy.handle),
    ] {
        let weak = Rc::downgrade(app);
        let sink = write.clone();
        handlers.push(nwg::bind_raw_event_handler(
            control,
            0x10143,
            move |h, m, w, l| {
                let a = weak.upgrade()?;
                let h = h.cast();
                let state = &a.paragraphs;
                unsafe {
                    match m {
                        WM_MOUSEMOVE => {
                            let mut track = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: h,
                                ..Default::default()
                            };
                            TrackMouseEvent(&mut track);
                            if slot.is_none() {
                                let y = (l >> 16) as i16 as i32;
                                if state.hover_y.replace(Some(y)) != Some(y) {
                                    a.queue_paragraph_refresh();
                                }
                            }
                        }
                        WM_MOUSELEAVE => {
                            let mut p = POINT::default();
                            GetCursorPos(&mut p);
                            if WindowFromPoint(p) != hwnd(&a.pointed_copy.handle) {
                                state.hover_y.set(None);
                                a.queue_paragraph_refresh();
                            }
                        }
                        WM_KEYDOWN | WM_CHAR
                            if slot.is_none()
                                && ((m == WM_KEYDOWN && w == b'C' as usize)
                                    || (m == WM_CHAR && w == 3))
                                && GetKeyState(VK_CONTROL as i32) < 0
                                && GetKeyState(VK_SHIFT as i32) < 0 =>
                        {
                            if m == WM_KEYDOWN
                                && l & (1 << 30) == 0
                                && let Some(idx) = a.paragraph_at(a.text.selection().start as usize)
                            {
                                state.hover_y.set(None);
                                a.copy_paragraph(idx, None, &sink);
                            }
                            return Some(0);
                        }
                        WM_KEYDOWN if slot.is_none() => {
                            state.hover_y.set(None);
                            a.queue_paragraph_refresh();
                        }
                        WM_LBUTTONDOWN | WM_KEYDOWN
                            if slot.is_some()
                                && (m == WM_LBUTTONDOWN || w == VK_SPACE as usize) =>
                        {
                            let s = slot.unwrap();
                            if state.held.get().is_none()
                                && let Some((idx, _)) = state.shown[s].get()
                            {
                                if s == LATEST {
                                    state.hover_y.set(None);
                                }
                                state
                                    .held
                                    .set(Some((s, idx, state.rows.borrow()[idx].text.len())));
                            }
                        }
                        WM_LBUTTONUP | WM_KEYUP
                            if slot.is_some() && (m == WM_LBUTTONUP || w == VK_SPACE as usize) =>
                        {
                            if !state.held.get().is_some_and(|(s, _, _)| Some(s) == slot) {
                                return Some(0); // Canceled by Clear, capture loss or a page change.
                            }
                            state.releasing.set(true);
                            let result = DefSubclassProc(h, m, w, l);
                            state.releasing.set(false);
                            state.held.set(None);
                            a.queue_paragraph_refresh();
                            return Some(result);
                        }
                        WM_CAPTURECHANGED | WM_CANCELMODE | WM_KILLFOCUS if slot.is_some() => {
                            if !state.releasing.get()
                                && state.held.get().is_some_and(|(s, _, _)| Some(s) == slot)
                            {
                                state.held.set(None);
                            }
                            a.queue_paragraph_refresh();
                        }
                        WM_PAINT | WM_PRINTCLIENT if slot.is_some() => {
                            paint(&a, slot.unwrap(), h, m, w);
                            return Some(0);
                        }
                        WM_SETFOCUS | WM_KILLFOCUS | WM_KEYUP | WM_LBUTTONUP | WM_MOUSEWHEEL
                        | WM_VSCROLL | EM_LINESCROLL | EM_SCROLLCARET | EM_SETSEL | WM_SIZE
                        | WM_SETFONT | WM_SHOWWINDOW => a.queue_paragraph_refresh(),
                        _ => (),
                    }
                }
                None
            },
        )?);
    }
    Ok(())
}

fn paint(a: &App, slot: usize, h: HWND, m: u32, w: usize) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = if m == WM_PAINT {
            BeginPaint(h, &mut ps)
        } else {
            w as HDC
        };
        let saved = SaveDC(dc);
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        let checked = a.paragraphs.shown[slot]
            .get()
            .is_some_and(|(_, checked)| checked);
        let high = a.appearance.high_contrast();
        let pushed = SendMessageW(h, BM_GETSTATE, 0, 0) & BST_PUSHED as isize != 0;
        let bg = if high {
            GetSysColor(COLOR_BTNFACE)
        } else if pushed {
            palette::PRESSED
        } else {
            palette::FIELD
        };
        let ink = if high {
            GetSysColor(COLOR_BTNTEXT)
        } else if checked {
            palette::SUCCESS
        } else {
            palette::INK
        };
        let brush = GetStockObject(DC_BRUSH);
        SetDCBrushColor(dc, bg);
        FillRect(dc, &r, brush);
        let side = px(17, a.paragraphs.dpi.get().max(96));
        (if checked { Glyph::Save } else { Glyph::Copy }).draw(
            dc,
            (r.right - side) / 2,
            (r.bottom - side) / 2,
            side,
            ink,
        );
        if GetFocus() == h {
            InflateRect(&mut r, -1, -1);
            SetDCBrushColor(
                dc,
                if high {
                    GetSysColor(COLOR_HIGHLIGHT)
                } else {
                    palette::FOCUS
                },
            );
            FrameRect(dc, &r, brush);
        }
        RestoreDC(dc, saved);
        if m == WM_PAINT {
            EndPaint(h, &ps);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nwg::NativeUi;

    fn flush() {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), REFRESH, REFRESH, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
        }
    }

    #[test]
    fn paragraph_copy_tracks_native_lines_and_exposes_native_buttons() -> Result<()> {
        use windows::Win32::{
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            UI::Accessibility::{
                CUIAutomation, IUIAutomation, IUIAutomationInvokePattern, UIA_InvokePatternId,
            },
        };
        crate::backlog_ui_tests::private_desktop();
        nwg::init()?;
        let a = Rc::new(App::build_ui(Default::default())?);
        a.appearance.initialize(&a)?;
        let mut handlers = Vec::new();
        bind(&a, &mut handlers, |_, _| anyhow::bail!("read-only fixture"))?;
        let weak = Rc::downgrade(&a);
        handlers.push(nwg::bind_raw_event_handler(
            &a.window.handle,
            0x10144,
            move |_, m, w, l| {
                let a = weak.upgrade()?;
                a.appearance.message(&a, m, w, l)
            },
        )?);
        let edit = hwnd(&a.text.handle);
        let root = hwnd(&a.window.handle);
        let latest = hwnd(&a.latest_copy.handle);
        let pointed = hwnd(&a.pointed_copy.handle);
        let rect = |h| unsafe {
            let mut r = RECT::default();
            GetWindowRect(h, &mut r);
            MapWindowPoints(null_mut(), root, (&raw mut r).cast(), 2);
            r
        };
        unsafe {
            ShowWindow(root, SW_SHOWNOACTIVATE);
            a.appearance.layout(&a);
            a.settings_button.set_focus();
            for text in [
                "The night train leaves from platform four.",
                "The station café stays open until the last train departs.",
                "La próxima parada es el jardín botánico.",
            ] {
                assert!(a.append_final(text, true));
            }
            flush();
            assert!(a.latest_copy.visible() && !a.pointed_copy.visible());
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let native = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(edit) as i32;
            for (step, d) in [native, native, native, 144, 192].into_iter().enumerate() {
                if step == 1 {
                    a.appearance.zoom(&a, 2);
                } else if step == 2 {
                    SetWindowPos(
                        root,
                        null_mut(),
                        0,
                        0,
                        475,
                        565,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    flush();
                    assert!(!a.latest_copy.visible() && !a.pointed_copy.visible());
                    a.appearance.toggle(&a);
                } else if step >= 3 {
                    // Send the monitor-change message only to the fixture, not the input desktop.
                    let suggested = RECT {
                        right: px(475, d),
                        bottom: px(680, d),
                        ..Default::default()
                    };
                    SendMessageW(
                        root,
                        WM_DPICHANGED,
                        (d | d << 16) as usize,
                        (&raw const suggested) as isize,
                    );
                }
                let offset = a.paragraphs.rows.borrow()[1].range.end - 2;
                let pos = SendMessageW(edit, EM_POSFROMCHAR, offset, 0);
                assert_ne!(pos, -1);
                SendMessageW(edit, WM_MOUSEMOVE, 0, pos);
                flush();
                for (idx, h, expected) in [
                    (1, pointed, "Copy paragraph 2"),
                    (2, latest, "Copy latest paragraph 3"),
                ] {
                    let element = uia.ElementFromHandle(windows::Win32::Foundation::HWND(h))?;
                    assert_eq!(element.CurrentName()?.to_string(), expected);
                    let _: IUIAutomationInvokePattern =
                        element.GetCurrentPatternAs(UIA_InvokePatternId)?;
                    assert!(!element.CurrentIsOffscreen()?.as_bool());
                    let r = rect(h);
                    assert_eq!(
                        SendMessageW(edit, EM_GETMARGINS, 0, 0) >> 16,
                        px(40, d) as isize
                    );
                    let size = px(32, d);
                    assert_eq!((r.right - r.left, r.bottom - r.top), (size, size));
                    let row = a.paragraphs.rows.borrow()[idx].range.start;
                    let pos = SendMessageW(edit, EM_POSFROMCHAR, row, 0);
                    let mut line = POINT {
                        x: 0,
                        y: (pos >> 16) as i16 as i32,
                    };
                    MapWindowPoints(edit, root, &mut line, 1);
                    assert!(
                        (r.top - line.y).abs() <= 2,
                        "{expected}: button at {}, line at {}",
                        r.top,
                        line.y
                    );
                    let p = POINT {
                        x: (r.left + r.right) / 2,
                        y: (r.top + r.bottom) / 2,
                    };
                    assert_eq!(ChildWindowFromPointEx(root, p, CWP_SKIPINVISIBLE), h);
                }
                assert_eq!(GetNextDlgTabItem(root, edit, 1), pointed);
                assert_eq!(GetNextDlgTabItem(root, pointed, 1), latest);
            }
            for _ in 0..45 {
                assert!(a.append_final("A later service.", true));
            }
            SendMessageW(edit, WM_VSCROLL, SB_TOP as usize, 0);
            flush();
            assert!(
                rect(latest).bottom < rect(edit).top,
                "latest stays accessible from history"
            );
        }
        for h in handlers {
            nwg::unbind_raw_event_handler(&h)?;
        }
        Ok(())
    }

    #[test]
    fn paragraph_copy_uses_the_confirmed_row_under_pointer_or_caret() -> Result<()> {
        crate::backlog_ui_tests::private_desktop();
        nwg::init()?;
        let a = Rc::new(App::build_ui(Default::default())?);
        a.appearance.initialize(&a)?;
        let receipt = Rc::new(RefCell::new(Vec::new()));
        let written = receipt.clone();
        let reject = Rc::new(Cell::new(false));
        let fail = reject.clone();
        let mut handlers = Vec::new();
        bind(&a, &mut handlers, move |_, s| {
            ensure!(!fail.get(), "clipboard busy");
            written.borrow_mut().push(String::from_utf16(
                s.strip_suffix(&[0]).expect("CF_UNICODETEXT terminator"),
            )?);
            Ok(())
        })?;
        let root = hwnd(&a.window.handle);
        let edit = hwnd(&a.text.handle);
        let latest = hwnd(&a.latest_copy.handle);
        let pointed = hwnd(&a.pointed_copy.handle);
        let post = |h, m, w, l| unsafe { SendMessageW(h, m, w, l) };
        let hover = |idx: usize| {
            let pos = post(
                edit,
                EM_POSFROMCHAR,
                a.paragraphs.rows.borrow()[idx].range.start,
                0,
            );
            let y = ((pos >> 16) as i16 as i32) + 4;
            post(edit, WM_MOUSEMOVE, 0, (y as isize) << 16 | 20);
            flush();
        };
        unsafe {
            ShowWindow(root, SW_SHOWNOACTIVATE);
        }
        a.appearance.layout(&a);
        assert!(a.append_final(&"Wrapped fixture text. ".repeat(3400), true));
        assert!(a.append_final("¿Qué estación?", true));
        assert!(a.append_final("Cafe\u{301} 🚆.", false));
        assert!(a.append_final("The last train leaves at six.", true));
        a.draft.set_text("Provisional: not for copying.");
        flush();
        let start = a.paragraphs.rows.borrow()[1].range.start;
        assert!(start > 65535);
        a.text.set_selection(start as u32 + 3..start as u32 + 7);
        a.text.set_focus();
        hover(1);
        assert_eq!(a.pointed_copy.text(), "Copy paragraph 2");
        assert!(a.latest_copy.visible() && a.pointed_copy.visible());
        let sel = a.text.selection();
        let top = || post(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
        let anchor = top();
        post(pointed, BM_CLICK, 0, 0);
        flush();
        assert_eq!(&*receipt.borrow(), &["¿Qué estación? Cafe\u{301} 🚆."]);
        assert_eq!(a.pointed_copy.text(), "Copied paragraph 2");
        assert_eq!((a.text.selection(), top()), (sel.clone(), anchor));
        post(root, WM_TIMER, FEEDBACK, 0);
        assert_eq!(a.pointed_copy.text(), "Copy paragraph 2");

        post(latest, WM_LBUTTONDOWN, 1, (6 << 16) | 6);
        assert!(a.append_final("Additional words.", false));
        assert!(a.append_final("A new paragraph.", true));
        flush();
        post(latest, WM_LBUTTONUP, 0, (6 << 16) | 6);
        flush();
        assert_eq!(
            receipt.borrow().last().unwrap(),
            "The last train leaves at six."
        );
        assert_eq!((a.text.selection(), top()), (sel, anchor));
        assert_eq!(a.latest_copy.text(), "Copy latest paragraph 4");

        a.latest_copy.set_focus();
        post(latest, WM_KEYDOWN, VK_SPACE as usize, 0);
        assert!(a.append_final("Another train arrives.", true));
        flush();
        post(latest, WM_KEYUP, VK_SPACE as usize, 0);
        flush();
        assert_eq!(receipt.borrow().last().unwrap(), "A new paragraph.");
        reject.set(true);
        post(latest, BM_CLICK, 0, 0);
        flush();
        assert_eq!(receipt.borrow().len(), 3);
        assert_eq!(a.latest_copy.text(), "Copy latest paragraph 5");
        assert!(a.status.text().contains("clipboard busy"));
        reject.set(false);

        a.text.set_focus();
        unsafe {
            let mut keys = [0; 256];
            assert_ne!(GetKeyboardState(keys.as_mut_ptr()), 0);
            let mut mods = keys;
            mods[VK_CONTROL as usize] = 128;
            mods[VK_SHIFT as usize] = 128;
            assert_ne!(SetKeyboardState(mods.as_ptr()), 0); // This private GUI thread only.
            post(edit, WM_KEYDOWN, b'C' as usize, 0);
            assert_ne!(SetKeyboardState(keys.as_ptr()), 0);
        }
        assert_eq!(
            receipt.borrow().last().unwrap(),
            "¿Qué estación? Cafe\u{301} 🚆."
        );
        post(latest, WM_LBUTTONDOWN, 1, (4 << 16) | 4);
        a.clear_transcript();
        flush();
        assert!(!a.latest_copy.visible() && !a.pointed_copy.visible());
        assert!(a.append_final("After clear.", false));
        flush();
        post(latest, WM_LBUTTONUP, 0, (4 << 16) | 4);
        assert_eq!(receipt.borrow().len(), 4);
        a.text.set_limit("After clear.".len());
        assert!(!a.append_final("Must not enter the copy buffer.", false));
        post(latest, BM_CLICK, 0, 0);
        assert_eq!(receipt.borrow().last().unwrap(), "After clear.");
        for h in handlers {
            nwg::unbind_raw_event_handler(&h)?;
        }
        Ok(())
    }
}
