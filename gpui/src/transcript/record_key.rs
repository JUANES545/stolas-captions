use crate::hold_to_type::Binding;
use anyhow::{Result, ensure};
use std::{cell::Cell, rc::Rc};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

pub(super) enum Key {
    Cancel,
    Value(Result<String>),
}
pub(super) struct Recorder {
    active: Rc<Cell<bool>>,
    mods: Rc<Cell<u32>>,
    pub events: async_channel::Receiver<Key>,
}
impl Recorder {
    pub fn enable(&self, on: bool) {
        if on {
            let down = |k: u16| unsafe { GetKeyState(k as i32) < 0 };
            self.mods.set(
                (down(VK_CONTROL) as u32) * MOD_CONTROL
                    | (down(VK_MENU) as u32) * MOD_ALT
                    | (down(VK_SHIFT) as u32) * MOD_SHIFT,
            );
        }
        self.active.set(on)
    }
    pub fn new(hwnd: HWND) -> Result<Self> {
        type State = (Rc<Cell<bool>>, Rc<Cell<u32>>, async_channel::Sender<Key>);
        unsafe extern "system" fn proc(
            h: HWND,
            m: u32,
            w: WPARAM,
            l: LPARAM,
            id: usize,
            data: usize,
        ) -> LRESULT {
            unsafe {
                let ptr = data as *mut State;
                if m == WM_NCDESTROY {
                    RemoveWindowSubclass(h, Some(proc), id);
                    drop(Box::from_raw(ptr));
                    return DefSubclassProc(h, m, w, l);
                }
                let (active, mods, tx) = &*ptr;
                if active.get() {
                    if m == WM_KILLFOCUS {
                        active.set(false);
                        let _ = tx.try_send(Key::Cancel);
                    }
                    if matches!(m, WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP) {
                        let vk = w as u16;
                        let flag = match vk {
                            VK_CONTROL | VK_LCONTROL | VK_RCONTROL => MOD_CONTROL,
                            VK_MENU | VK_LMENU | VK_RMENU => MOD_ALT,
                            VK_SHIFT | VK_LSHIFT | VK_RSHIFT => MOD_SHIFT,
                            _ => 0,
                        };
                        let pressed = matches!(m, WM_KEYDOWN | WM_SYSKEYDOWN);
                        if flag != 0 {
                            mods.set(if pressed {
                                mods.get() | flag
                            } else {
                                mods.get() & !flag
                            });
                            return DefSubclassProc(h, m, w, l);
                        }
                        if !pressed {
                            return DefSubclassProc(h, m, w, l);
                        }
                        if vk == VK_TAB {
                            active.set(false);
                            let _ = tx.try_send(Key::Cancel);
                            return DefSubclassProc(h, m, w, l);
                        }
                        if l & (1 << 30) != 0 || matches!(vk, VK_CONTROL | VK_MENU | VK_SHIFT) {
                            return 0;
                        }
                        let down = |key: u16| GetKeyState(key as i32) < 0;
                        let mods = mods.get();
                        let key = if vk == VK_ESCAPE && mods == 0 {
                            Key::Cancel
                        } else if vk == VK_DELETE && mods == 0 {
                            Key::Value(Ok(String::new()))
                        } else if down(VK_LWIN) || down(VK_RWIN) {
                            Key::Value(Err(anyhow::anyhow!("Windows-key shortcuts are reserved.")))
                        } else {
                            Key::Value(Binding::shortcut_name(vk.into(), mods))
                        };
                        if matches!(&key, Key::Cancel | Key::Value(Ok(_))) {
                            active.set(false);
                        }
                        let _ = tx.try_send(key);
                        return 0;
                    }
                }
                DefSubclassProc(h, m, w, l)
            }
        }
        let (tx, events) = async_channel::unbounded();
        let active = Rc::new(Cell::new(false));
        let mods = Rc::new(Cell::new(0));
        let ptr = Box::into_raw(Box::new((active.clone(), mods.clone(), tx)));
        if unsafe { SetWindowSubclass(hwnd, Some(proc), 2, ptr as usize) } == 0 {
            unsafe {
                drop(Box::from_raw(ptr));
            }
            ensure!(false, "Cannot attach window-local shortcut recorder");
        }
        Ok(Self {
            active,
            mods,
            events,
        })
    }
}
