//! Headless virtual monitor on Hyprland: creates a headless output (`hyprctl`), sizes and places
//! it via `zwlr_output_manager_v1`, and captures frames via `zwlr_screencopy_manager_v1`.

use std::{
    ffi::CStr,
    os::fd::{AsFd, AsRawFd, FromRawFd},
    os::unix::fs::FileExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_output::{self, WlOutput},
        wl_registry::{self, WlRegistry},
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
    },
};
use wayland_protocols_wlr::{
    output_management::v1::client::{
        zwlr_output_configuration_head_v1::ZwlrOutputConfigurationHeadV1,
        zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
        zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
        zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
        zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
    },
    screencopy::v1::client::{
        zwlr_screencopy_frame_v1::{self, Flags, ZwlrScreencopyFrameV1},
        zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
    },
};

use crate::{
    film::{Area, News, Source},
    linux::{outputs::Outputs, screen::{Film, Taken}},
};

const CREATE_WAIT: Duration = Duration::from_secs(2);
const IDLE_CHECK: Duration = Duration::from_millis(16);

/// Whether this Hyprland session can create and capture a headless virtual monitor.
pub fn can_add() -> bool {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none_or(|v| v.is_empty()) {
        return false;
    }
    if !Command::new("hyprctl").arg("version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
        return false;
    }
    let Ok(conn) = Connection::connect_to_env() else { return false };
    let Ok((globals, _)) = registry_queue_init::<Probe>(&conn) else { return false };
    globals.contents().with_list(|list| {
        let has = |iface: &str| list.iter().any(|g| g.interface == iface);
        has("wl_shm") && has("zwlr_output_manager_v1") && has("zwlr_screencopy_manager_v1")
    })
}

struct Probe;
impl Dispatch<WlRegistry, GlobalListContents> for Probe {
    fn event(_: &mut Self, _: &WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

struct CreatedGuard {
    name: String,
}

impl Drop for CreatedGuard {
    fn drop(&mut self) {
        let _ = Command::new("hyprctl")
            .args(["output", "remove", &self.name])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

struct ShmBuffer {
    file: std::fs::File,
    len: usize,
    pool: WlShmPool,
    buf: WlBuffer,
    w: u32,
    h: u32,
    stride: u32,
    format: wl_shm::Format,
}

impl ShmBuffer {
    fn new(shm: &WlShm, qh: &QueueHandle<State>, w: u32, h: u32, stride: u32, format: wl_shm::Format) -> Result<Self> {
        let len = (stride as usize).checked_mul(h as usize).context("screen too large")?;
        // SAFETY: valid static NUL-terminated name and `MFD_CLOEXEC`.
        let raw = unsafe { libc::memfd_create(CStr::from_bytes_with_nul_unchecked(b"wunoo-screen\0").as_ptr(), libc::MFD_CLOEXEC) };
        anyhow::ensure!(raw >= 0, "memfd_create failed: {}", std::io::Error::last_os_error());
        // SAFETY: `raw` is a fresh owned fd.
        let file = unsafe { std::fs::File::from_raw_fd(raw) };
        file.set_len(len as u64)?;
        let pool = shm.create_pool(file.as_fd(), len as i32, qh, ());
        let buf = pool.create_buffer(0, w as i32, h as i32, stride as i32, format, qh, ());
        Ok(Self { file, len, pool, buf, w, h, stride, format })
    }
}

impl Drop for ShmBuffer {
    fn drop(&mut self) {
        self.buf.destroy();
        self.pool.destroy();
    }
}

#[derive(Default)]
struct FrameEvent {
    formats: Vec<(wl_shm::Format, u32, u32, u32)>,
    buffer_done: bool,
    y_invert: bool,
    ready: bool,
    failed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConfigResult {
    Succeeded,
    Failed,
    Cancelled,
}

struct State {
    outputs: Outputs,
    config: Option<ConfigResult>,
    frame: FrameEvent,
}

impl State {
    fn new() -> Self {
        Self { outputs: Outputs::default(), config: None, frame: FrameEvent::default() }
    }
}

pub struct Headless {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
    shm: WlShm,
    screencopy: ZwlrScreencopyManagerV1,
    output: WlOutput,
    area: Area,
    size: (u32, u32),
    front: Vec<u8>,
    staging: Vec<u8>,
    back: Option<ShmBuffer>,
    pending: Option<ZwlrScreencopyFrameV1>,
    first: bool,
    resized: bool,
    last_unchanged: Option<Instant>,
    _guard: CreatedGuard,
}

impl Headless {
    pub fn new(want: (u32, u32)) -> Result<Self> {
        let size = (want.0.max(2), want.1.max(2));
        let conn = Connection::connect_to_env().context("no Wayland display")?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn).context("no Wayland registry")?;
        let qh = queue.handle();
        let shm: WlShm = globals.bind(&qh, 1..=1, ()).context("no wl_shm")?;
        let screencopy: ZwlrScreencopyManagerV1 = globals.bind(&qh, 1..=3, ()).context("no zwlr_screencopy_manager_v1")?;

        let mut state = State::new();
        globals.contents().with_list(|list| {
            for g in list {
                state.outputs.bind_global(globals.registry(), &qh, g.name, &g.interface, g.version);
            }
        });
        anyhow::ensure!(state.outputs.manager.is_some(), "no zwlr_output_manager_v1");
        let until = Instant::now() + CREATE_WAIT;
        while !state.outputs.done {
            anyhow::ensure!(Instant::now() < until, "timed out waiting for Wayland outputs");
            queue.blocking_dispatch(&mut state)?;
        }
        queue.roundtrip(&mut state)?;

        let name = next_output_name(&state.outputs);
        let right = state.outputs.right_edge();

        let created = Command::new("hyprctl").args(["output", "create", "headless", &name]).output().context("failed to run hyprctl")?;
        anyhow::ensure!(created.status.success(), "hyprctl output create failed: {}", String::from_utf8_lossy(&created.stderr));
        let guard = CreatedGuard { name: name.clone() };

        let until = Instant::now() + CREATE_WAIT;
        while state.outputs.head_by_name(&name).is_none() || state.outputs.output_by_name(&name).is_none() || state.outputs.serial.is_none() {
            anyhow::ensure!(Instant::now() < until, "timed out waiting for headless output {name}");
            queue.blocking_dispatch(&mut state)?;
        }

        configure_headless(&mut queue, &mut state, &qh, &name, size, right)?;
        let output = state.outputs.output_by_name(&name).context("headless output disappeared")?.proxy.clone();
        let area = (right.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16, 0, size.0 as u16, size.1 as u16);
        let len = size.0 as usize * size.1 as usize * 4;

        let mut me = Self {
            conn,
            queue,
            state,
            shm,
            screencopy,
            output,
            area,
            size,
            front: vec![0; len],
            staging: vec![0; len],
            back: None,
            pending: None,
            first: true,
            resized: false,
            last_unchanged: None,
            _guard: guard,
        };
        me.capture_initial()?;
        Ok(me)
    }

    fn capture_initial(&mut self) -> Result<()> {
        self.start_frame(false)?;
        let until = Instant::now() + CREATE_WAIT;
        while self.pending.is_some() {
            anyhow::ensure!(Instant::now() < until, "timed out waiting for initial headless frame");
            self.queue.blocking_dispatch(&mut self.state)?;
            self.finish_ready()?;
        }
        Ok(())
    }

    fn start_frame(&mut self, with_damage: bool) -> Result<()> {
        let qh = self.queue.handle();
        self.state.frame = FrameEvent::default();
        let frame = self.screencopy.capture_output(1, &self.output, &qh, ());
        let until = Instant::now() + CREATE_WAIT;
        while !self.state.frame.buffer_done && !self.state.frame.failed {
            if Instant::now() >= until {
                frame.destroy();
                bail!("timed out waiting for screencopy buffer parameters");
            }
            self.queue.blocking_dispatch(&mut self.state)?;
        }
        if self.state.frame.failed {
            frame.destroy();
            bail!("screencopy buffer negotiation failed");
        }
        let Some((fmt, w, h, stride)) = pick_format(&self.state.frame.formats) else {
            frame.destroy();
            bail!("no supported wl_shm format from screencopy");
        };
        if (w, h) != self.size {
            frame.destroy();
            self.resized = true;
            return Ok(());
        }
        if self.back.as_ref().is_none_or(|b| (b.w, b.h, b.stride, b.format) != (w, h, stride, fmt)) {
            self.back = Some(ShmBuffer::new(&self.shm, &qh, w, h, stride, fmt)?);
        }
        let buf = &self.back.as_ref().unwrap().buf;
        if with_damage && self.screencopy.version() >= 2 {
            frame.copy_with_damage(buf);
        } else {
            frame.copy(buf);
        }
        self.pending = Some(frame);
        self.conn.flush()?;
        Ok(())
    }

    fn finish_ready(&mut self) -> Result<Option<bool>> {
        if self.state.frame.failed {
            if let Some(f) = self.pending.take() {
                f.destroy();
            }
            bail!("the headless screen stopped");
        }
        if !self.state.frame.ready {
            return Ok(None);
        }
        if let Some(f) = self.pending.take() {
            f.destroy();
        }
        let back = self.back.as_ref().context("missing shm buffer")?;
        let swap_rb = matches!(back.format, wl_shm::Format::Abgr8888 | wl_shm::Format::Xbgr8888);
        if !swap_rb && !self.state.frame.y_invert && back.stride == back.w * 4 && back.len == self.staging.len() {
            back.file.read_exact_at(&mut self.staging, 0)?;
        } else {
            let mut raw = vec![0; back.len];
            back.file.read_exact_at(&mut raw, 0)?;
            normalize_pixels(&raw, back.w, back.h, back.stride, back.format, self.state.frame.y_invert, &mut self.staging);
        }
        let changed = self.first || self.staging != self.front;
        if changed {
            std::mem::swap(&mut self.front, &mut self.staging);
            self.first = false;
            self.last_unchanged = None;
        } else {
            self.last_unchanged = Some(Instant::now());
        }
        Ok(Some(changed))
    }

    fn pump_until(&mut self, wait: Duration) -> Result<()> {
        let _ = self.queue.dispatch_pending(&mut self.state);
        if self.state.frame.ready || self.state.frame.failed {
            return Ok(());
        }
        let _ = self.conn.flush();
        if let Some(guard) = self.conn.prepare_read() {
            let ms = if wait.is_zero() { 0 } else { wait.as_micros().div_ceil(1000).min(i32::MAX as u128) as i32 };
            let mut pfd = libc::pollfd { fd: self.conn.as_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: `pfd` holds a live fd for `self.conn`.
            let ready = unsafe { libc::poll(&mut pfd, 1, ms) } > 0 && (pfd.revents & libc::POLLIN) != 0;
            if ready {
                let _ = guard.read();
                let _ = self.queue.dispatch_pending(&mut self.state);
            } else {
                drop(guard);
            }
        }
        Ok(())
    }
}

impl Source for Headless {
    fn area(&self) -> Area {
        self.area
    }

    fn anew(self) -> Result<Self> {
        let size = self.size;
        drop(self);
        Self::new(size)
    }

    fn work_for(&mut self, _: &Film, _: (u32, u32)) -> Result<()> {
        Ok(())
    }

    fn changed(&mut self, wait: Duration) -> Result<News> {
        if self.resized {
            return Ok(News::Resized);
        }
        if self.pending.is_none() {
            if let Some(at) = self.last_unchanged
                && at.elapsed() < IDLE_CHECK
            {
                let rest = (IDLE_CHECK - at.elapsed()).min(wait);
                if !rest.is_zero() {
                    std::thread::sleep(rest);
                }
                return Ok(News::Nothing);
            }
            self.start_frame(true)?;
            if self.resized {
                return Ok(News::Resized);
            }
        }
        self.pump_until(wait)?;
        match self.finish_ready()? {
            Some(true) => Ok(News::Drawn),
            Some(false) | None => Ok(News::Nothing),
        }
    }

    fn take(&mut self) -> Result<Option<Taken<'_>>> {
        if self.resized {
            return Ok(None);
        }
        Ok(Some(Taken::Memory(&self.front)))
    }
}

impl Drop for Headless {
    fn drop(&mut self) {
        if let Some(f) = self.pending.take() {
            f.destroy();
        }
        self.back.take();
        self.screencopy.destroy();
        self.state.outputs.destroy(&self.conn);
    }
}

fn next_output_name(outputs: &Outputs) -> String {
    for n in 1u32.. {
        let name = format!("Wunoo-{n}");
        if outputs.head_by_name(&name).is_none() && outputs.output_by_name(&name).is_none() {
            return name;
        }
    }
    unreachable!()
}

fn configure_headless(
    queue: &mut EventQueue<State>,
    state: &mut State,
    qh: &QueueHandle<State>,
    name: &str,
    size: (u32, u32),
    right: i32,
) -> Result<()> {
    for _ in 0..2 {
        let mgr = state.outputs.manager.as_ref().context("no zwlr_output_manager_v1")?.clone();
        let serial = state.outputs.serial.context("no output manager serial")?;
        let head = state.outputs.head_by_name(name).context("headless output missing")?.proxy.clone();
        state.config = None;
        let cfg = mgr.create_configuration(serial, qh, ());
        for h in state.outputs.heads.values() {
            if !h.enabled || h.name == name {
                continue;
            }
            let ch = cfg.enable_head(&h.proxy, qh, ());
            if let Some(m) = h.mode_proxy() {
                ch.set_mode(m);
            }
            ch.set_position(h.pos.0, h.pos.1);
            ch.set_transform(h.transform);
            ch.set_scale(h.scale);
        }
        let ch = cfg.enable_head(&head, qh, ());
        ch.set_custom_mode(size.0 as i32, size.1 as i32, 60_000);
        ch.set_position(right, 0);
        ch.set_scale(1.0);
        cfg.apply();

        let until = Instant::now() + CREATE_WAIT;
        while state.config.is_none() {
            anyhow::ensure!(Instant::now() < until, "timed out configuring headless output");
            queue.blocking_dispatch(state)?;
        }
        cfg.destroy();
        match state.config {
            Some(ConfigResult::Succeeded) => return queue.roundtrip(state).map(|_| ()).map_err(Into::into),
            Some(ConfigResult::Cancelled) => continue,
            Some(ConfigResult::Failed) | None => bail!("compositor rejected headless output configuration"),
        }
    }
    bail!("compositor cancelled headless output configuration")
}

fn pick_format(formats: &[(wl_shm::Format, u32, u32, u32)]) -> Option<(wl_shm::Format, u32, u32, u32)> {
    const ORDER: [wl_shm::Format; 4] = [wl_shm::Format::Argb8888, wl_shm::Format::Xrgb8888, wl_shm::Format::Abgr8888, wl_shm::Format::Xbgr8888];
    ORDER.into_iter().find_map(|want| formats.iter().copied().find(|(fmt, _, _, _)| *fmt == want))
}

fn normalize_pixels(src: &[u8], w: u32, h: u32, stride: u32, format: wl_shm::Format, y_invert: bool, dst: &mut [u8]) {
    let (w, h, stride) = (w as usize, h as usize, stride as usize);
    let row_bytes = w * 4;
    let swap_rb = matches!(format, wl_shm::Format::Abgr8888 | wl_shm::Format::Xbgr8888);
    if !swap_rb && !y_invert && stride == row_bytes && dst.len() == src.len() {
        dst.copy_from_slice(src);
        return;
    }
    for y in 0..h {
        let src_y = if y_invert { h - 1 - y } else { y };
        let s = &src[src_y * stride..src_y * stride + row_bytes];
        let d = &mut dst[y * row_bytes..y * row_bytes + row_bytes];
        if swap_rb {
            for (sp, dp) in s.chunks_exact(4).zip(d.chunks_exact_mut(4)) {
                dp.copy_from_slice(&[sp[2], sp[1], sp[0], sp[3]]);
            }
        } else {
            d.copy_from_slice(s);
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(state: &mut Self, reg: &WlRegistry, event: wl_registry::Event, _: &GlobalListContents, _: &Connection, qh: &QueueHandle<Self>) {
        state.outputs.on_registry(reg, qh, event);
    }
}

impl Dispatch<WlOutput, u32> for State {
    fn event(state: &mut Self, _: &WlOutput, event: wl_output::Event, global: &u32, _: &Connection, _: &QueueHandle<Self>) {
        state.outputs.on_wl_output(*global, event);
    }
}

impl Dispatch<WlShm, ()> for State {
    fn event(_: &mut Self, _: &WlShm, _: wl_shm::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlShmPool, ()> for State {
    fn event(_: &mut Self, _: &WlShmPool, _: <WlShmPool as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlBuffer, ()> for State {
    fn event(_: &mut Self, _: &WlBuffer, _: <WlBuffer as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrOutputManagerV1, ()> for State {
    fn event(state: &mut Self, _: &ZwlrOutputManagerV1, event: zwlr_output_manager_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        state.outputs.on_manager(event);
    }

    event_created_child!(State, ZwlrOutputManagerV1, [
        zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for State {
    fn event(state: &mut Self, head: &ZwlrOutputHeadV1, event: zwlr_output_head_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        state.outputs.on_head(head, event);
    }

    event_created_child!(State, ZwlrOutputHeadV1, [
        zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputModeV1, ()> for State {
    fn event(state: &mut Self, mode: &ZwlrOutputModeV1, event: zwlr_output_mode_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        state.outputs.on_mode(mode, event);
    }
}

impl Dispatch<ZwlrOutputConfigurationV1, ()> for State {
    fn event(state: &mut Self, _: &ZwlrOutputConfigurationV1, event: zwlr_output_configuration_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        state.config = match event {
            zwlr_output_configuration_v1::Event::Succeeded => Some(ConfigResult::Succeeded),
            zwlr_output_configuration_v1::Event::Failed => Some(ConfigResult::Failed),
            zwlr_output_configuration_v1::Event::Cancelled => Some(ConfigResult::Cancelled),
            _ => return,
        };
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, ()> for State {
    fn event(_: &mut Self, _: &ZwlrOutputConfigurationHeadV1, _: <ZwlrOutputConfigurationHeadV1 as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrScreencopyManagerV1, ()> for State {
    fn event(_: &mut Self, _: &ZwlrScreencopyManagerV1, _: <ZwlrScreencopyManagerV1 as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for State {
    fn event(state: &mut Self, _: &ZwlrScreencopyFrameV1, event: zwlr_screencopy_frame_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            zwlr_screencopy_frame_v1::Event::Buffer { format: WEnum::Value(fmt), width, height, stride } => {
                state.frame.formats.push((fmt, width, height, stride));
            }
            zwlr_screencopy_frame_v1::Event::BufferDone => state.frame.buffer_done = true,
            zwlr_screencopy_frame_v1::Event::Flags { flags: WEnum::Value(f) } => state.frame.y_invert = f.contains(Flags::YInvert),
            zwlr_screencopy_frame_v1::Event::Ready { .. } => state.frame.ready = true,
            zwlr_screencopy_frame_v1::Event::Failed => state.frame.failed = true,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_format_prefers_bgra_layout() {
        let offered = [(wl_shm::Format::Xbgr8888, 4, 4, 16), (wl_shm::Format::Xrgb8888, 4, 4, 16)];
        assert_eq!(pick_format(&offered).map(|f| f.0), Some(wl_shm::Format::Xrgb8888));
    }

    #[test]
    fn normalize_pixels_swaps_abgr_and_y_inverts() {
        // 2x2 image, stride 12 (4 bytes padding), ABGR bytes [R, G, B, A]
        let src = [
            10, 20, 30, 255, 40, 50, 60, 255, 0, 0, 0, 0,
            70, 80, 90, 255, 100, 110, 120, 255, 0, 0, 0, 0,
        ];
        let mut dst = vec![0; 16];
        normalize_pixels(&src, 2, 2, 12, wl_shm::Format::Abgr8888, true, &mut dst);
        assert_eq!(dst, [
            90, 80, 70, 255, 120, 110, 100, 255,
            30, 20, 10, 255, 60, 50, 40, 255,
        ]);
    }
}
