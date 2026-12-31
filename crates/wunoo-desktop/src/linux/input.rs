//! How others use the pointer and the keyboard of this computer: X11 does it for everybody, through
//! XTEST, and with Wayland the desktop does it for those that somebody has allowed to.

use std::{
    collections::HashMap,
    ffi::CStr,
    io::{Seek, Write},
    os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
    os::unix::fs::FileExt,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_keyboard::{self, KeyState, KeymapFormat, WlKeyboard},
        wl_output::{self, WlOutput},
        wl_pointer::{Axis, AxisSource, ButtonState},
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
    },
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_wlr::{
    output_management::v1::client::{
        zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
        zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
        zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
    },
    virtual_pointer::v1::client::{
        zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
        zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
    },
};
use wunoo_core::{MouseButton, say};
use x11rb::{
    connection::Connection as _,
    protocol::{
        xproto::{ConnectionExt as _, KEY_PRESS_EVENT, KEY_RELEASE_EVENT},
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
};

use super::{keyboard::Keyboard, letters::Letters, outputs::Outputs, portal::{self, Allowed}, straight::Keys};
use crate::{film::Area, input::{Fake, Lend, PULL_STEP, SHIFT, Steps, keysym}};

const BUTTON_PRESS: u8 = 4;
const BUTTON_RELEASE: u8 = 5;
const MOTION: u8 = 6;
const INSERT: u32 = 0xff63;

/// Whoever has nothing of their own.
pub fn everybody(lend: Lend) -> Result<Box<dyn Fake>> {
    if portal::is_needed() {
        Ok(Box::new(Wayland::new(lend)?))
    } else {
        Ok(Box::new(Display::new()?))
    }
}

/// With what the desktop gave away.
pub fn given(allowed: Arc<Allowed>, lend: Lend) -> Box<dyn Fake> {
    Box::new(Desktop::new(allowed, lend))
}

/// X11 does it for everybody.
struct Display {
    conn: RustConnection,
    root: u32,
    /// keysym -> (keycode, needs shift)
    keys: HashMap<u32, (u8, bool)>,
    /// A keycode without symbols, borrowed for characters not on the layout.
    spare: Option<(u8, u8)>,
    borrowed: Option<u32>,
    moves: Steps,
    clicks: Steps,
}

impl Display {
    fn new() -> Result<Self> {
        let (conn, screen) = x11rb::connect(None).context("no X11 display")?;
        conn.xtest_get_version(2, 2)?.reply().context("XTEST is not available")?;
        let root = conn.setup().roots[screen].root;
        let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
        let map = conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        let per = map.keysyms_per_keycode as usize;
        let mut keys = HashMap::new();
        let mut spare = None;
        for (i, syms) in map.keysyms.chunks(per).enumerate() {
            let code = min + i as u8;
            if syms.iter().all(|s| *s == 0) {
                spare = Some((code, map.keysyms_per_keycode));
            }
            for (level, s) in syms.iter().take(2).enumerate().filter(|(_, s)| **s != 0) {
                keys.entry(*s).or_insert((code, level == 1));
            }
        }
        Ok(Self { conn, root, keys, spare, borrowed: None, moves: Steps::default(), clicks: Steps::default() })
    }

    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) -> Result<()> {
        self.conn.xtest_fake_input(kind, detail, 0, self.root, x, y, 0)?;
        Ok(())
    }

    fn click(&self, button: u8, times: u32) -> Result<()> {
        for _ in 0..times {
            self.fake(BUTTON_PRESS, button, 0, 0)?;
            self.fake(BUTTON_RELEASE, button, 0, 0)?;
        }
        Ok(())
    }

    fn key(&mut self, sym: u32) -> Result<()> {
        let (code, shift) = match self.keys.get(&sym) {
            Some(k) => *k,
            None => {
                let Some((code, per)) = self.spare else { return Ok(()) };
                if self.borrowed != Some(sym) {
                    let syms = vec![sym; per as usize];
                    self.conn.change_keyboard_mapping(1, code, per, &syms)?;
                    self.conn.flush()?;
                    // Applications need a moment to notice the new layout.
                    thread::sleep(Duration::from_millis(25));
                    self.borrowed = Some(sym);
                }
                (code, false)
            }
        };
        let shift = shift.then(|| self.keys.get(&SHIFT)).flatten().map(|k| k.0);
        if let Some(s) = shift {
            self.fake(KEY_PRESS_EVENT, s, 0, 0)?;
        }
        self.fake(KEY_PRESS_EVENT, code, 0, 0)?;
        self.fake(KEY_RELEASE_EVENT, code, 0, 0)?;
        if let Some(s) = shift {
            self.fake(KEY_RELEASE_EVENT, s, 0, 0)?;
        }
        Ok(())
    }
}

impl Fake for Display {
    fn to(&mut self, (left, top, wide, high): Area, x: f32, y: f32) -> Result<()> {
        let at = |v: f32, from: i16, size: u16| from + (v.clamp(0.0, 1.0) * f32::from(size)).min(f32::from(size) - 1.0) as i16;
        // 0 says that this is a place and not a way to go.
        self.fake(MOTION, 0, at(x, left, wide), at(y, top, high))
    }

    fn by(&mut self, dx: f32, dy: f32) -> Result<()> {
        let (x, y) = self.moves.add(dx, dy);
        self.fake(MOTION, 1, x as i16, y as i16)
    }

    fn button(&mut self, button: MouseButton, down: bool) -> Result<()> {
        let b = match button {
            MouseButton::Left => 1,
            MouseButton::Middle => 2,
            MouseButton::Right => 3,
        };
        self.fake(if down { BUTTON_PRESS } else { BUTTON_RELEASE }, b, 0, 0)
    }

    fn wheel(&mut self, right: f32, down: f32, _: bool) -> Result<()> {
        let (x, y) = self.clicks.add(right, down);
        self.click(if y > 0 { 5 } else { 4 }, y.unsigned_abs())?;
        self.click(if x > 0 { 7 } else { 6 }, x.unsigned_abs())
    }

    fn hold(&mut self, sym: u32, down: bool) -> Result<()> {
        let Some((code, _)) = self.keys.get(&sym) else { return Ok(()) };
        self.fake(if down { KEY_PRESS_EVENT } else { KEY_RELEASE_EVENT }, *code, 0, 0)
    }

    fn stroke(&mut self, sym: u32, with: &[u32]) -> Result<()> {
        let held: Vec<u8> = with.iter().filter_map(|s| Some(self.keys.get(s)?.0)).collect();
        for k in &held {
            self.fake(KEY_PRESS_EVENT, *k, 0, 0)?;
        }
        let r = self.key(sym);
        for k in held.iter().rev() {
            self.fake(KEY_RELEASE_EVENT, *k, 0, 0)?;
        }
        r
    }

    fn done(&mut self) -> Result<()> {
        self.conn.flush()?;
        Ok(())
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        if let (Some(_), Some((code, per))) = (self.borrowed, self.spare) {
            let _ = self.conn.change_keyboard_mapping(1, code, per, &vec![0; per as usize]);
            let _ = self.conn.flush();
        }
    }
}

/// With Wayland the desktop does it.
struct Desktop {
    allowed: Arc<Allowed>,
    /// Where the pointer was put last, if the desktop only takes movements, and no places.
    at: Option<(f32, f32)>,
    clicks: Steps,
    letters: Letters,
    lend: Lend,
}

impl Desktop {
    fn new(allowed: Arc<Allowed>, lend: Lend) -> Self {
        Self { allowed, at: None, clicks: Steps::default(), letters: Letters::default(), lend }
    }
}

impl Fake for Desktop {
    fn begin(&mut self) {
        self.at = None;
    }

    fn to(&mut self, (.., wide, high): Area, x: f32, y: f32) -> Result<()> {
        let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
        if self.allowed.monitor.is_some() {
            return self.allowed.move_to((wide, high), x, y);
        }
        let (w, h) = (f32::from(wide), f32::from(high));
        let from = match self.at {
            Some(p) => p,
            // Nobody says where it is. From a corner the way is known.
            None => {
                let (way, at) = super::reach::known_place()?;
                way.into_iter().try_for_each(|(dx, dy)| self.allowed.move_by(dx.into(), dy.into()))?;
                (at.0 as f32, at.1 as f32)
            }
        };
        self.at = Some((x * w, y * h));
        // At an edge it goes on, and the desktop holds it there: so it stays right, even if
        // somebody has touched the mouse there meanwhile.
        let more = |v: f32, size: f32| if v <= 0.0 { -size } else if v >= 1.0 { size } else { 0.0 };
        self.allowed.move_by((x * w - from.0 + more(x, w)).into(), (y * h - from.1 + more(y, h)).into())
    }

    fn by(&mut self, dx: f32, dy: f32) -> Result<()> {
        self.allowed.move_by(dx.into(), dy.into())
    }

    fn button(&mut self, button: MouseButton, down: bool) -> Result<()> {
        let b = match button {
            MouseButton::Left => portal::LEFT,
            MouseButton::Middle => portal::MIDDLE,
            MouseButton::Right => portal::RIGHT,
        };
        self.allowed.button(b, down)
    }

    fn wheel(&mut self, right: f32, down: f32, fingers: bool) -> Result<()> {
        if fingers {
            return self.allowed.scroll((right * PULL_STEP).into(), (down * PULL_STEP).into());
        }
        let (x, y) = self.clicks.add(right, down);
        for (across, n) in [(false, y), (true, x)] {
            if n != 0 {
                self.allowed.wheel(across, n)?;
            }
        }
        Ok(())
    }

    fn hold(&mut self, sym: u32, down: bool) -> Result<()> {
        self.allowed.key(sym, down)
    }

    fn stroke(&mut self, sym: u32, with: &[u32]) -> Result<()> {
        for k in with {
            self.allowed.key(*k, true)?;
        }
        for s in self.letters.strokes(sym) {
            self.allowed.key(s, true)?;
            self.allowed.key(s, false)?;
        }
        with.iter().rev().try_for_each(|k| self.allowed.key(*k, false))
    }

    fn text(&mut self, text: &str) -> Result<()> {
        // What the keyboard does not have, such as 👍, would be lost. Shift and Insert paste it in
        // more programs than Ctrl and V do.
        if !self.letters.can(text)
            && let Some(lent) = (self.lend)(text)
        {
            self.stroke(INSERT, &[SHIFT])?;
            lent.wait();
            return Ok(());
        }
        text.chars().try_for_each(|c| self.stroke(keysym(c), &[]))
    }
}

/// Wayland virtual pointer and keyboard for wlroots compositors (Hyprland, Sway, etc.) when
/// `RemoteDesktop` is absent.
struct Wayland {
    conn: Connection,
    queue: EventQueue<WaylandState>,
    state: WaylandState,
    pointer_mgr: ZwlrVirtualPointerManagerV1,
    pointer: ZwlrVirtualPointerV1,
    output_pointers: HashMap<u32, ZwlrVirtualPointerV1>,
    active_output: Option<u32>,
    pressed_on: HashMap<u32, Option<u32>>,
    keyboard: ZwpVirtualKeyboardV1,
    seat_keyboard: WlKeyboard,
    seat: WlSeat,
    keys: Keys,
    letters: Letters,
    lend: Lend,
    clicks: Steps,
    last_keymap: Vec<u8>,
    mods: (u32, u32, u32, u32),
    since: Instant,
}

#[derive(Default)]
struct WaylandState {
    keymap: Option<Vec<u8>>,
    group: u32,
    outputs: Outputs,
    removed_outputs: Vec<u32>,
}

impl Wayland {
    fn new(lend: Lend) -> Result<Self> {
        let missing = || say!("This desktop does not let other devices use it");
        let conn = Connection::connect_to_env().with_context(missing)?;
        let (globals, mut queue) = registry_queue_init::<WaylandState>(&conn).with_context(missing)?;
        let qh = queue.handle();
        let seat: WlSeat = globals.bind(&qh, 1..=9, ()).with_context(missing)?;
        let pointer_mgr: ZwlrVirtualPointerManagerV1 = globals.bind(&qh, 1..=2, ()).with_context(missing)?;
        let keyboard_mgr: ZwpVirtualKeyboardManagerV1 = globals.bind(&qh, 1..=1, ()).with_context(missing)?;
        let seat_keyboard = seat.get_keyboard(&qh, ());
        let mut state = WaylandState::default();
        globals.contents().with_list(|list| {
            for g in list {
                state.outputs.bind_global(globals.registry(), &qh, g.name, &g.interface, g.version);
            }
        });
        queue.roundtrip(&mut state)?;
        if state.outputs.manager.is_some() && !state.outputs.done {
            queue.roundtrip(&mut state)?;
        }

        let (raw, board) = match state.keymap.take().and_then(|b| Keyboard::from_text(&b).ok().map(|k| (b, k))) {
            Some(pair) => pair,
            None => {
                let raw = Keyboard::default_text()?;
                let board = Keyboard::from_text(&raw)?;
                (raw, board)
            }
        };
        let pointer = pointer_mgr.create_virtual_pointer(Some(&seat), &qh, ());
        let keyboard = keyboard_mgr.create_virtual_keyboard(&seat, &qh, ());
        let mut me = Self {
            conn,
            queue,
            state,
            pointer_mgr,
            pointer,
            output_pointers: HashMap::new(),
            active_output: None,
            pressed_on: HashMap::new(),
            keyboard,
            seat_keyboard,
            seat,
            keys: Keys::new(board),
            letters: Letters::default(),
            lend,
            clicks: Steps::default(),
            last_keymap: vec![],
            mods: (0, 0, 0, 0),
            since: Instant::now(),
        };
        me.install_keymap(raw)?;
        me.conn.flush()?;
        Ok(me)
    }

    fn now(&self) -> u32 {
        self.since.elapsed().as_millis() as u32
    }

    fn install_keymap(&mut self, raw: Vec<u8>) -> Result<()> {
        let raw = nul_terminated(raw);
        let mut board = Keyboard::from_text(&raw)?;
        let group = self.state.group;
        board.told(0, 0, 0, group);
        self.keys = Keys::new(board);
        self.keys.look((0, group));
        self.letters.set(self.keys.syms());
        let fd = memfd(&raw)?;
        self.keyboard.keymap(KeymapFormat::XkbV1.into(), fd.as_fd(), raw.len() as u32);
        self.last_keymap = raw;
        self.mods = (0, 0, 0, group);
        if group != 0 {
            self.keyboard.modifiers(0, 0, 0, group);
        }
        Ok(())
    }

    /// Reads any compositor events (keymap, layout, or output changes) without blocking.
    fn sync(&mut self) -> Result<()> {
        let _ = self.queue.dispatch_pending(&mut self.state);
        if let Some(guard) = self.conn.prepare_read() {
            let mut pfd = libc::pollfd { fd: self.conn.as_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: `pfd` points to a single valid `pollfd` with a live socket fd.
            let ready = unsafe { libc::poll(&mut pfd, 1, 0) } > 0 && (pfd.revents & libc::POLLIN) != 0;
            if ready {
                let _ = guard.read();
                let _ = self.queue.dispatch_pending(&mut self.state);
            } else {
                drop(guard);
            }
        }
        self.apply_state()
    }

    fn apply_state(&mut self) -> Result<()> {
        for id in self.state.removed_outputs.drain(..) {
            if let Some(p) = self.output_pointers.remove(&id) {
                p.destroy();
            }
            if self.active_output == Some(id) {
                self.active_output = None;
            }
        }
        if let Some(raw) = self.state.keymap.take() {
            let raw = nul_terminated(raw);
            if raw != self.last_keymap
                && let Err(e) = self.install_keymap(raw)
            {
                tracing::debug!("ignoring invalid compositor keymap update: {e:#}");
            }
        }
        if self.state.group != self.mods.3 && self.mods.0 == 0 && self.mods.1 == 0 {
            self.keys.board().told(0, 0, self.mods.2, self.state.group);
            self.keys.look((self.mods.2 as u16, self.state.group));
            self.letters.set(self.keys.syms());
            self.mods.3 = self.state.group;
            self.keyboard.modifiers(self.mods.0, self.mods.1, self.mods.2, self.mods.3);
        }
        Ok(())
    }

    fn pointer_for_area(&mut self, area: Area) -> Result<()> {
        self.sync()?;
        if area.2 > 0 && area.3 > 0 && self.pointer_mgr.version() >= 2 {
            if self.state.outputs.match_area(area).is_none() {
                // Newly added outputs arrive on roundtrip 1 (wl_registry.global) and report geometry/name on roundtrip 2.
                for _ in 0..2 {
                    if self.queue.roundtrip(&mut self.state).is_ok() {
                        self.apply_state()?;
                    }
                    if self.state.outputs.match_area(area).is_some() {
                        break;
                    }
                }
            }
            if let Some(id) = self.state.outputs.match_area(area) {
                if !self.output_pointers.contains_key(&id)
                    && let Some(out) = self.state.outputs.wl.get(&id)
                {
                    let ptr = self.pointer_mgr.create_virtual_pointer_with_output(Some(&self.seat), Some(&out.proxy), &self.queue.handle(), ());
                    self.output_pointers.insert(id, ptr);
                }
                self.active_output = Some(id);
                return Ok(());
            }
        }
        self.active_output = None;
        Ok(())
    }

    fn ptr(&self, id: Option<u32>) -> &ZwlrVirtualPointerV1 {
        id.and_then(|g| self.output_pointers.get(&g)).unwrap_or(&self.pointer)
    }

    fn send_key(&mut self, code: u32, down: bool) {
        let Some(evdev) = code.checked_sub(8) else { return };
        self.keyboard.key(self.now(), evdev, if down { KeyState::Pressed } else { KeyState::Released }.into());
        let next = self.keys.board().step(code, down);
        if next != self.mods {
            self.mods = next;
            self.keyboard.modifiers(next.0, next.1, next.2, next.3);
        }
    }

    fn press_raw(&mut self, sym: u32, down: bool) {
        for (code, d) in self.keys.strokes(sym, down) {
            self.send_key(code, d);
        }
    }
}

impl Fake for Wayland {
    fn to(&mut self, area: Area, x: f32, y: f32) -> Result<()> {
        const EXTENT: u32 = 10_000;
        self.pointer_for_area(area)?;
        let at = |v: f32| ((v.clamp(0.0, 1.0) * EXTENT as f32) as u32).min(EXTENT - 1);
        let p = self.ptr(self.active_output);
        p.motion_absolute(self.now(), at(x), at(y), EXTENT, EXTENT);
        p.frame();
        Ok(())
    }

    fn by(&mut self, dx: f32, dy: f32) -> Result<()> {
        self.active_output = None;
        self.pointer.motion(self.now(), dx.into(), dy.into());
        self.pointer.frame();
        Ok(())
    }

    fn button(&mut self, button: MouseButton, down: bool) -> Result<()> {
        let b = match button {
            MouseButton::Left => portal::LEFT,
            MouseButton::Middle => portal::MIDDLE,
            MouseButton::Right => portal::RIGHT,
        } as u32;
        let target = if down {
            self.pressed_on.insert(b, self.active_output);
            self.active_output
        } else {
            self.pressed_on.remove(&b).unwrap_or(self.active_output)
        };
        let p = self.ptr(target);
        p.button(self.now(), b, if down { ButtonState::Pressed } else { ButtonState::Released });
        p.frame();
        Ok(())
    }

    fn wheel(&mut self, right: f32, down: f32, fingers: bool) -> Result<()> {
        let t = self.now();
        if fingers {
            let (r, d) = (right * PULL_STEP, down * PULL_STEP);
            if r != 0.0 || d != 0.0 {
                let p = self.ptr(self.active_output);
                p.axis_source(AxisSource::Finger);
                if d != 0.0 {
                    p.axis(t, Axis::VerticalScroll, d.into());
                }
                if r != 0.0 {
                    p.axis(t, Axis::HorizontalScroll, r.into());
                }
                p.frame();
            }
            return Ok(());
        }
        let (x, y) = self.clicks.add(right, down);
        if x != 0 || y != 0 {
            let p = self.ptr(self.active_output);
            p.axis_source(AxisSource::Wheel);
            if y != 0 {
                p.axis_discrete(t, Axis::VerticalScroll, f64::from(y) * 15.0, y);
            }
            if x != 0 {
                p.axis_discrete(t, Axis::HorizontalScroll, f64::from(x) * 15.0, x);
            }
            p.frame();
        }
        Ok(())
    }

    fn hold(&mut self, sym: u32, down: bool) -> Result<()> {
        self.sync()?;
        self.press_raw(sym, down);
        Ok(())
    }

    fn stroke(&mut self, sym: u32, with: &[u32]) -> Result<()> {
        self.sync()?;
        for k in with {
            self.press_raw(*k, true);
        }
        for s in self.letters.strokes(sym) {
            self.press_raw(s, true);
            self.press_raw(s, false);
        }
        for k in with.iter().rev() {
            self.press_raw(*k, false);
        }
        Ok(())
    }

    fn text(&mut self, text: &str) -> Result<()> {
        self.sync()?;
        if !self.letters.can(text)
            && let Some(lent) = (self.lend)(text)
        {
            self.stroke(INSERT, &[SHIFT])?;
            lent.wait();
            return Ok(());
        }
        text.chars().try_for_each(|c| self.stroke(keysym(c), &[]))
    }

    fn done(&mut self) -> Result<()> {
        self.conn.flush()?;
        Ok(())
    }
}

impl Drop for Wayland {
    fn drop(&mut self) {
        for (_, p) in self.output_pointers.drain() {
            p.destroy();
        }
        self.pointer.destroy();
        self.pointer_mgr.destroy();
        self.keyboard.destroy();
        self.seat_keyboard.release();
        self.seat.release();
        self.state.outputs.destroy(&self.conn);
        let _ = self.conn.flush();
    }
}

fn nul_terminated(mut bytes: Vec<u8>) -> Vec<u8> {
    if bytes.last() != Some(&0) {
        bytes.push(0);
    }
    bytes
}

fn memfd(bytes: &[u8]) -> Result<OwnedFd> {
    // SAFETY: valid static C string name and flags.
    let raw = unsafe { libc::memfd_create(CStr::from_bytes_with_nul_unchecked(b"wunoo-keymap\0").as_ptr(), libc::MFD_CLOEXEC) };
    anyhow::ensure!(raw >= 0, "memfd_create failed: {}", std::io::Error::last_os_error());
    // SAFETY: `raw` is a newly created, owned file descriptor.
    let mut file = unsafe { std::fs::File::from_raw_fd(raw) };
    file.write_all(bytes)?;
    file.rewind()?;
    Ok(file.into())
}

impl Dispatch<WlRegistry, GlobalListContents> for WaylandState {
    fn event(state: &mut Self, reg: &WlRegistry, event: wl_registry::Event, _: &GlobalListContents, _: &Connection, qh: &QueueHandle<Self>) {
        if let Some(removed) = state.outputs.on_registry(reg, qh, event) {
            state.removed_outputs.push(removed);
        }
    }
}

impl Dispatch<WlOutput, u32> for WaylandState {
    fn event(state: &mut Self, _: &WlOutput, event: wl_output::Event, global: &u32, _: &Connection, _: &QueueHandle<Self>) {
        state.outputs.on_wl_output(*global, event);
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for WaylandState {
    fn event(state: &mut Self, _: &ZwlrOutputManagerV1, event: zwlr_output_manager_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        state.outputs.on_manager(event);
    }

    event_created_child!(WaylandState, ZwlrOutputManagerV1, [
        zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for WaylandState {
    fn event(state: &mut Self, head: &ZwlrOutputHeadV1, event: zwlr_output_head_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        state.outputs.on_head(head, event);
    }

    event_created_child!(WaylandState, ZwlrOutputHeadV1, [
        zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputModeV1, ()> for WaylandState {
    fn event(state: &mut Self, mode: &ZwlrOutputModeV1, event: zwlr_output_mode_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        state.outputs.on_mode(mode, event);
    }
}

impl Dispatch<WlSeat, ()> for WaylandState {
    fn event(_: &mut Self, _: &WlSeat, _: wayland_client::protocol::wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlKeyboard, ()> for WaylandState {
    fn event(state: &mut Self, _: &WlKeyboard, event: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_keyboard::Event::Keymap { format: WEnum::Value(KeymapFormat::XkbV1), fd, size } if size > 0 => {
                let mut buf = vec![0; size as usize];
                if std::fs::File::from(fd).read_exact_at(&mut buf, 0).is_ok() {
                    state.keymap = Some(buf);
                }
            }
            wl_keyboard::Event::Modifiers { group, .. } => state.group = group,
            _ => {}
        }
    }
}

impl Dispatch<ZwlrVirtualPointerManagerV1, ()> for WaylandState {
    fn event(_: &mut Self, _: &ZwlrVirtualPointerManagerV1, _: <ZwlrVirtualPointerManagerV1 as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrVirtualPointerV1, ()> for WaylandState {
    fn event(_: &mut Self, _: &ZwlrVirtualPointerV1, _: <ZwlrVirtualPointerV1 as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwpVirtualKeyboardManagerV1, ()> for WaylandState {
    fn event(_: &mut Self, _: &ZwpVirtualKeyboardManagerV1, _: <ZwpVirtualKeyboardManagerV1 as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwpVirtualKeyboardV1, ()> for WaylandState {
    fn event(_: &mut Self, _: &ZwpVirtualKeyboardV1, _: <ZwpVirtualKeyboardV1 as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
