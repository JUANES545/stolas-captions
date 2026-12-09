use windows_sys::Win32::Graphics::Gdi::*;

/// Open outlines on a 24-unit grid; never replace the native accessible name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Window,
    Monitor,
    Play,
    Stop,
    Captions,
    Settings,
    Back,
    Next,
    Refresh,
    Read,
    Copy,
    Selection,
    Clear,
    Move,
    Keyboard,
    Edit,
    Save,
    Cancel,
    Lock,
    Unlock,
    Lines,
    Reset,
}
impl Glyph {
    pub fn draw(self, dc: HDC, x: i32, y: i32, side: i32, ink: u32) {
        let paths: &[&[(i32, i32)]] = match self {
            Self::Window => &[
                &[(2, 5), (21, 5), (21, 19), (2, 19), (2, 5)],
                &[(3, 9), (20, 9)],
            ],
            Self::Monitor => &[
                &[(2, 4), (22, 4), (22, 17), (2, 17), (2, 4)],
                &[(4, 11), (8, 11), (10, 8), (13, 14), (15, 10), (19, 10)],
                &[(12, 17), (12, 21)],
                &[(7, 21), (17, 21)],
            ],
            Self::Play => &[&[(6, 4), (20, 12), (6, 20), (6, 4)]],
            Self::Stop => &[&[(5, 5), (19, 5), (19, 19), (5, 19), (5, 5)]],
            Self::Clear => &[
                &[(3, 14), (13, 4), (20, 11), (11, 20), (9, 20), (3, 14)],
                &[(8, 10), (15, 17)],
                &[(11, 20), (22, 20)],
            ],
            Self::Move => &[
                &[(3, 12), (21, 12)],
                &[(12, 3), (12, 21)],
                &[(6, 9), (3, 12), (6, 15)],
                &[(18, 9), (21, 12), (18, 15)],
                &[(9, 6), (12, 3), (15, 6)],
                &[(9, 18), (12, 21), (15, 18)],
            ],
            Self::Captions => &[
                &[(2, 5), (22, 5), (22, 19), (2, 19), (2, 5)],
                &[(5, 11), (12, 11)],
                &[(5, 15), (18, 15)],
            ],
            Self::Settings => &[
                &[(3, 7), (21, 7)],
                &[(9, 3), (9, 11)],
                &[(3, 17), (21, 17)],
                &[(15, 13), (15, 21)],
            ],
            Self::Back => &[&[(15, 4), (7, 12), (15, 20)]],
            Self::Next => &[&[(9, 4), (17, 12), (9, 20)]],
            Self::Refresh | Self::Reset => &[
                &[
                    (20, 10),
                    (18, 6),
                    (13, 4),
                    (8, 5),
                    (5, 8),
                    (4, 13),
                    (6, 17),
                    (10, 20),
                    (16, 19),
                    (19, 16),
                ],
                &[(20, 4), (20, 10), (14, 10)],
            ],
            Self::Read => &[
                &[(3, 4), (21, 4), (21, 20), (3, 20), (3, 4)],
                &[(9, 5), (9, 19)],
            ],
            Self::Copy => &[
                &[(8, 8), (20, 8), (20, 21), (8, 21), (8, 8)],
                &[(15, 4), (4, 4), (4, 16)],
            ],
            Self::Selection => &[
                &[(3, 9), (3, 4), (9, 4)],
                &[(15, 4), (21, 4), (21, 9)],
                &[(21, 15), (21, 20), (15, 20)],
                &[(9, 20), (3, 20), (3, 15)],
                &[(7, 12), (17, 12)],
            ],
            Self::Keyboard => &[
                &[(2, 6), (22, 6), (22, 18), (2, 18), (2, 6)],
                &[(5, 10), (8, 10)],
                &[(11, 10), (14, 10)],
                &[(17, 10), (19, 10)],
                &[(7, 14), (17, 14)],
            ],
            Self::Edit => &[
                &[(4, 16), (15, 5), (19, 9), (8, 20), (3, 21), (4, 16)],
                &[(13, 7), (17, 11)],
            ],
            Self::Save => &[&[(3, 12), (9, 18), (21, 5)]],
            Self::Cancel => &[&[(5, 5), (19, 19)], &[(19, 5), (5, 19)]],
            Self::Lock | Self::Unlock => &[
                &[(4, 10), (20, 10), (20, 21), (4, 21), (4, 10)],
                &[(8, 10), (8, 6), (10, 3), (14, 3), (16, 6)],
                &[(12, 14), (12, 17)],
            ],
            Self::Lines => &[&[(3, 8), (21, 8)], &[(3, 16), (16, 16)]],
        };
        unsafe {
            let pen = CreatePen(PS_SOLID, ((side + 7) / 12).max(1), ink);
            if pen.is_null() {
                return;
            }
            let old = SelectObject(dc, pen);
            let pos = |n: i32| (n * side + 12) / 24;
            for path in paths {
                MoveToEx(
                    dc,
                    x + pos(path[0].0),
                    y + pos(path[0].1),
                    std::ptr::null_mut(),
                );
                for &(xx, yy) in &path[1..] {
                    LineTo(dc, x + pos(xx), y + pos(yy));
                }
            }
            if self == Self::Lock {
                MoveToEx(dc, x + pos(16), y + pos(6), std::ptr::null_mut());
                LineTo(dc, x + pos(16), y + pos(10));
            }
            SelectObject(dc, old);
            DeleteObject(pen);
        }
    }
}
