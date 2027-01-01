//! How others use the mouse and the keyboard of this computer. Windows takes what they do as if it
//! came from here. It does so for everybody, only not in windows of an administrator.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Result, bail};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, POINT},
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::{
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::{
            GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON,
            SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WindowFromPoint,
        },
    },
};
use wunoo_core::{MouseButton, say};

use super::portal::Allowed;
use crate::{film::Area, input::{Fake, Lend, Steps}};

/// What Windows calls one click of the wheel.
const CLICK: f32 = 120.0;
/// Nobody wants to be told the same again and again.
const NOT_AGAIN: Duration = Duration::from_secs(20);

pub fn everybody(_: Lend) -> Result<Box<dyn Fake>> {
    Ok(Box::new(Hands { out: vec![], moves: Steps::default(), clicks: Steps::default(), at: None, refused: None, told: None }))
}

/// Windows gives nothing away for one screen alone.
pub fn given(_: Arc<Allowed>, _: Lend) -> Box<dyn Fake> {
    unreachable!("there is no such thing on Windows")
}

struct Hands {
    /// What happens with the next [`Fake::done`], all at once.
    out: Vec<INPUT>,
    moves: Steps,
    clicks: Steps,
    /// Where the pointer goes with that.
    at: Option<(i32, i32)>,
    refused: Option<String>,
    told: Option<Instant>,
}

impl Hands {
    fn mouse(&mut self, how: MOUSE_EVENT_FLAGS, (dx, dy): (i32, i32), data: i32) {
        self.out.push(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: how, ..Default::default() } } });
    }

    fn key(&mut self, vk: VIRTUAL_KEY, down: bool) {
        // SAFETY: only asks.
        let scan = unsafe { MapVirtualKeyW(vk.0.into(), MAPVK_VK_TO_VSC) } as u16;
        let mut how = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
        if is_extended(vk) {
            how |= KEYEVENTF_EXTENDEDKEY;
        }
        self.out.push(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: how, ..Default::default() } } });
    }

    fn press(&mut self, vk: VIRTUAL_KEY) {
        self.key(vk, true);
        self.key(vk, false);
    }

    /// One that has no key here.
    fn letter(&mut self, c: char) {
        for unit in c.encode_utf16(&mut [0; 2]) {
            for up in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
                self.out.push(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: *unit, dwFlags: KEYEVENTF_UNICODE | up, ..Default::default() } } });
            }
        }
    }

    /// To a dot of the whole desktop.
    fn go(&mut self, (x, y): (i32, i32)) {
        // SAFETY: only asks.
        let [left, top, w, h] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| unsafe { GetSystemMetrics(m) });
        let (x, y) = (x.clamp(left, left + w - 1), y.clamp(top, top + h - 1));
        self.at = Some((x, y));
        self.mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, (part(x - left, w), part(y - top, h)), 0);
    }

    /// Whether the program that would get it is one of those that Windows guards.
    fn is_guarded(&mut self, window: HWND) {
        if self.told.is_some_and(|t| t.elapsed() < NOT_AGAIN) || !is_above(window) {
            return;
        }
        self.told = Some(Instant::now());
        self.refused = Some(say!("Windows does not let other devices use a program that runs as administrator"));
    }
}

/// Where a dot is, as Windows wants to know it: of 65536 parts, and in the middle of the dot.
fn part(at: i32, of: i32) -> i32 {
    ((i64::from(at) * 2 + 1) * 65536 / (i64::from(of.max(1)) * 2)) as i32
}

/// Whether that window belongs to an administrator, and Wunoo does not.
pub(super) fn is_above(window: HWND) -> bool {
    /// `None` if it is not even told.
    fn elevated(process: HANDLE) -> Option<bool> {
        // SAFETY: writes to places that are there, and gives the token back.
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
            let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0);
            let r = GetTokenInformation(token, TokenElevation, Some((&raw mut e).cast()), size_of::<TOKEN_ELEVATION>() as u32, &mut n);
            let _ = CloseHandle(token);
            r.ok()?;
            Some(e.TokenIsElevated != 0)
        }
    }
    // SAFETY: only asks, and gives back what it opened.
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(window, Some(&mut id));
        if id == 0 || elevated(GetCurrentProcess()) != Some(false) {
            return false;
        }
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else { return false };
        let is = elevated(p).unwrap_or(true);
        let _ = CloseHandle(p);
        is
    }
}

/// The key for a number of X11, which is how devices tell each other of keys, if it is not a
/// character.
pub(super) fn named(sym: u32) -> Option<VIRTUAL_KEY> {
    Some(match sym {
        0xff08 => VK_BACK,
        0xff09 => VK_TAB,
        0xff0d => VK_RETURN,
        0xff13 => VK_PAUSE,
        0xff14 => VK_SCROLL,
        0xff1b => VK_ESCAPE,
        0xff50 => VK_HOME,
        0xff51 => VK_LEFT,
        0xff52 => VK_UP,
        0xff53 => VK_RIGHT,
        0xff54 => VK_DOWN,
        0xff55 => VK_PRIOR,
        0xff56 => VK_NEXT,
        0xff57 => VK_END,
        0xff61 => VK_SNAPSHOT,
        0xff63 => VK_INSERT,
        0xff67 => VK_APPS,
        0xff7f => VK_NUMLOCK,
        0xff8d => VK_RETURN,
        0xffaa => VK_MULTIPLY,
        0xffab => VK_ADD,
        0xffad => VK_SUBTRACT,
        0xffae => VK_DECIMAL,
        0xffaf => VK_DIVIDE,
        0xffb0..=0xffb9 => VIRTUAL_KEY(VK_NUMPAD0.0 + (sym - 0xffb0) as u16),
        0xffbe..=0xffd5 => VIRTUAL_KEY(VK_F1.0 + (sym - 0xffbe) as u16),
        0xffe1 => VK_LSHIFT,
        0xffe2 => VK_RSHIFT,
        0xffe3 => VK_LCONTROL,
        0xffe4 => VK_RCONTROL,
        0xffe5 => VK_CAPITAL,
        0xffe9 => VK_LMENU,
        0xffea | 0xfe03 => VK_RMENU,
        0xffeb => VK_LWIN,
        0xffec => VK_RWIN,
        0xffff => VK_DELETE,
        0x1008_ff11 => VK_VOLUME_DOWN,
        0x1008_ff12 => VK_VOLUME_MUTE,
        0x1008_ff13 => VK_VOLUME_UP,
        0x1008_ff14 => VK_MEDIA_PLAY_PAUSE,
        0x1008_ff15 => VK_MEDIA_STOP,
        0x1008_ff16 => VK_MEDIA_PREV_TRACK,
        0x1008_ff17 => VK_MEDIA_NEXT_TRACK,
        0x1008_ff26 => VK_BROWSER_BACK,
        0x1008_ff27 => VK_BROWSER_FORWARD,
        _ => return None,
    })
}

fn character(sym: u32) -> Option<char> {
    match sym {
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(sym),
        0x0100_0000..=0x0110_ffff => char::from_u32(sym - 0x0100_0000),
        _ => None,
    }
}

/// Windows tells these from those of the number pad only by that.
fn is_extended(vk: VIRTUAL_KEY) -> bool {
    [
        VK_HOME, VK_LEFT, VK_UP, VK_RIGHT, VK_DOWN, VK_PRIOR, VK_NEXT, VK_END, VK_INSERT, VK_DELETE, VK_SNAPSHOT, VK_APPS, VK_NUMLOCK, VK_DIVIDE, VK_RCONTROL,
        VK_RMENU, VK_LWIN, VK_RWIN, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_STOP, VK_MEDIA_PREV_TRACK, VK_MEDIA_NEXT_TRACK,
        VK_BROWSER_BACK, VK_BROWSER_FORWARD,
    ]
    .contains(&vk)
}

/// The key that makes this character here, and which others have to be held with it: 1 for Shift, 2
/// for Ctrl and 4 for Alt. With `alone` it has to make it at once, and not wait for the next one, as
/// accents do.
fn on_keyboard(c: char, alone: bool) -> Option<(VIRTUAL_KEY, u8)> {
    let unit = u16::try_from(u32::from(c)).ok()?;
    // SAFETY: only asks, and the last one changes nothing with 4.
    unsafe {
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        let r = VkKeyScanExW(unit, layout);
        let (vk, with) = (VIRTUAL_KEY((r & 0xff) as u16), (r >> 8) as u8);
        if r == -1 || with > 7 {
            return None;
        }
        if alone {
            let mut state = [0; 256];
            for (bit, k) in [(1, VK_SHIFT), (2, VK_CONTROL), (4, VK_MENU)] {
                state[usize::from(k.0)] = if with & bit != 0 { 0x80 } else { 0 };
            }
            state[usize::from(VK_CAPITAL.0)] = GetKeyState(VK_CAPITAL.0.into()) as u8 & 1;
            let mut made = [0; 8];
            let scan = MapVirtualKeyExW(vk.0.into(), MAPVK_VK_TO_VSC, Some(layout));
            if ToUnicodeEx(vk.0.into(), scan, &state, &mut made, 4, Some(layout)) != 1 || made[0] != unit {
                return None;
            }
        }
        Some((vk, with))
    }
}

impl Fake for Hands {
    fn to(&mut self, (left, top, wide, high): Area, x: f32, y: f32) -> Result<()> {
        let at = |v: f32, from: i16, size: u16| i32::from(from) + (v.clamp(0.0, 1.0) * f32::from(size)).min(f32::from(size) - 1.0) as i32;
        self.go((at(x, left, wide), at(y, top, high)));
        Ok(())
    }

    /// Windows would make fast ones even faster, but whoever moves it has done so already.
    fn by(&mut self, dx: f32, dy: f32) -> Result<()> {
        let (x, y) = self.moves.add(dx, dy);
        let mut p = POINT::default();
        // SAFETY: writes there.
        if self.at.is_none() && unsafe { GetCursorPos(&mut p) }.is_err() {
            return Ok(());
        }
        let from = self.at.unwrap_or((p.x, p.y));
        self.go((from.0 + x, from.1 + y));
        Ok(())
    }

    fn button(&mut self, button: MouseButton, down: bool) -> Result<()> {
        // SAFETY: only asks. Those who use the left hand have told Windows so.
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        let how = match (button, down) {
            (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
            (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
            (b, true) => if (b == MouseButton::Right) != swapped { MOUSEEVENTF_RIGHTDOWN } else { MOUSEEVENTF_LEFTDOWN },
            (b, false) => if (b == MouseButton::Right) != swapped { MOUSEEVENTF_RIGHTUP } else { MOUSEEVENTF_LEFTUP },
        };
        if down {
            let mut p = self.at.map(|(x, y)| POINT { x, y }).unwrap_or_default();
            // SAFETY: only asks, and writes there.
            let window = unsafe {
                if self.at.is_none() {
                    let _ = GetCursorPos(&mut p);
                }
                WindowFromPoint(p)
            };
            self.is_guarded(window);
        }
        self.mouse(how, (0, 0), 0);
        Ok(())
    }

    fn wheel(&mut self, right: f32, down: f32, fingers: bool) -> Result<()> {
        // Windows knows less than a click, as from a touchpad.
        let each = if fingers { 1.0 } else { CLICK };
        let (x, y) = self.clicks.add(right * CLICK / each, down * CLICK / each);
        if y != 0 {
            self.mouse(MOUSEEVENTF_WHEEL, (0, 0), -y * each as i32);
        }
        if x != 0 {
            self.mouse(MOUSEEVENTF_HWHEEL, (0, 0), x * each as i32);
        }
        Ok(())
    }

    fn hold(&mut self, sym: u32, down: bool) -> Result<()> {
        if let Some(vk) = named(sym) {
            self.key(vk, down);
        }
        Ok(())
    }

    fn stroke(&mut self, sym: u32, with: &[u32]) -> Result<()> {
        // SAFETY: only asks.
        self.is_guarded(unsafe { GetForegroundWindow() });
        let mut held: Vec<VIRTUAL_KEY> = with.iter().filter_map(|s| named(*s)).collect();
        // With Ctrl and such it is the key that counts, and without them what comes of it.
        let alone = held.iter().all(|k| *k == VK_LSHIFT);
        let key = named(sym).map(|k| (k, 0)).or_else(|| on_keyboard(character(sym)?, alone));
        let Some((vk, needs)) = key else {
            if let Some(c) = character(sym).filter(|_| alone) {
                self.letter(c);
            }
            return Ok(());
        };
        if character(sym).is_some() && alone {
            // It is that character already, whatever was held to make it.
            held.clear();
        }
        for (bit, k) in [(1, VK_LSHIFT), (2, VK_LCONTROL), (4, VK_LMENU)] {
            if needs & bit != 0 && !held.contains(&k) {
                held.push(k);
            }
        }
        held.iter().for_each(|k| self.key(*k, true));
        self.press(vk);
        held.iter().rev().for_each(|k| self.key(*k, false));
        Ok(())
    }

    fn done(&mut self) -> Result<()> {
        self.at = None;
        let out = std::mem::take(&mut self.out);
        if out.is_empty() {
            return Ok(());
        }
        // SAFETY: as many as there are.
        let n = unsafe { SendInput(&out, size_of::<INPUT>() as i32) } as usize;
        if n < out.len() {
            // Such as while the computer is locked, or asks for an administrator.
            if self.told.is_none_or(|t| t.elapsed() > NOT_AGAIN) {
                self.told = Some(Instant::now());
                self.refused = Some(say!("Windows is locked, or asks something that can only be answered there"));
            }
            if n > 0 {
                bail!(say!("Windows took only {} of {}", n, out.len()));
            }
        }
        Ok(())
    }

    fn refused(&mut self) -> Option<String> {
        self.refused.take()
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use windows::{
        Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, ES_AUTOVSCROLL, ES_MULTILINE, GetForegroundWindow, GetWindowTextW, MSG, PM_REMOVE, PeekMessageW, SetForegroundWindow, TranslateMessage,
            WINDOW_STYLE, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
        },
        core::w,
    };

    use super::*;
    use crate::input::keysym;

    /// Whoever uses the machine these run on sees the mouse jump, so they are together in one.
    #[test]
    fn what_is_done_elsewhere_happens_here() {
        let _mouse = super::super::MOUSE.lock();
        let mut h = everybody(Arc::new(|_| None)).unwrap();
        // SAFETY: a window of this thread, that is gone at the end.
        unsafe {
            let style = WS_POPUP | WS_VISIBLE | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL) as u32);
            let field = CreateWindowExW(WS_EX_TOPMOST, w!("EDIT"), None, style, 40, 40, 400, 300, None, None, None, None).unwrap();
            let goes_on = || {
                for _ in 0..40 {
                    let mut m = MSG::default();
                    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&m);
                        DispatchMessageW(&m);
                    }
                    thread::sleep(Duration::from_millis(5));
                }
            };
            goes_on();
            let area: Area = (40, 40, 400, 300);
            for (x, y, at) in [(0.0, 0.0, (40, 40)), (0.5, 0.5, (240, 190)), (1.0, 1.0, (439, 339)), (0.25, 0.1, (140, 70))] {
                h.to(area, x, y).unwrap();
                h.done().unwrap();
                goes_on();
                let mut p = POINT::default();
                GetCursorPos(&mut p).unwrap();
                assert_eq!((p.x, p.y), at);
            }
            h.by(10.4, -5.0).unwrap();
            h.by(0.7, 0.0).unwrap();
            h.done().unwrap();
            goes_on();
            let mut p = POINT::default();
            GetCursorPos(&mut p).unwrap();
            assert_eq!((p.x, p.y), (151, 65));

            // A click there brings it to the front. A program that begins at that moment may come before it,
            // and what is typed then goes there, as with any keyboard. A click brings it back.
            let _ = SetForegroundWindow(field);
            for _ in 0..3 {
                h.button(MouseButton::Left, true).unwrap();
                h.button(MouseButton::Left, false).unwrap();
                h.done().unwrap();
                goes_on();
                if GetForegroundWindow() == field {
                    break;
                }
            }
            assert!(GetForegroundWindow() == field, "a click does not bring it to the front");
            let says = || {
                let mut b = [0; 200];
                let n = GetWindowTextW(field, &mut b) as usize;
                String::from_utf16_lossy(&b[..n])
            };
            h.text("Olá, Wunoo! ^~ 你好 👍\n2").unwrap();
            h.done().unwrap();
            goes_on();
            assert_eq!(says(), "Olá, Wunoo! ^~ 你好 👍\r\n2", "there is {}", super::super::whose(p.x, p.y).1);
            // Two keys that only move, and one that takes away.
            for sym in [0xff51, 0xff08] {
                h.stroke(sym, &[]).unwrap();
            }
            h.stroke(keysym('Z'), &[0xffe1]).unwrap();
            h.done().unwrap();
            goes_on();
            assert_eq!(says(), "Olá, Wunoo! ^~ 你好 👍Z2");
            // Ctrl and a key: all of it is marked, and gone with the next one.
            h.stroke(keysym('a'), &[0xffe3]).unwrap();
            h.stroke(0xffff, &[]).unwrap();
            h.done().unwrap();
            goes_on();
            assert_eq!(says(), "");
            assert!(h.refused().is_none());
            let _ = DestroyWindow(field);
        }
    }

    #[test]
    fn places_are_in_the_middle_of_their_dots() {
        // As Windows turns them back.
        for of in [1024, 1366, 1920, 5760] {
            assert!((0..of).all(|at| (i64::from(part(at, of)) * i64::from(of) / 65536) as i32 == at), "{of}");
        }
    }

    #[test]
    fn numbers_of_x11_find_their_keys() {
        assert_eq!(named(0xffbe), Some(VK_F1));
        assert_eq!(named(0xffb7), Some(VK_NUMPAD7));
        assert_eq!(named(keysym('a')), None);
        for c in ['a', 'é', '€', '👍'] {
            assert_eq!(character(keysym(c)), Some(c));
        }
    }
}
