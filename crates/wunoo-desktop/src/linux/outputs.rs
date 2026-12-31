//! Shared Wayland output tracking (`wl_output` + `zwlr_output_manager_v1`) for headless
//! capture and multi-monitor virtual pointer routing.

use std::collections::HashMap;

use wayland_client::{
    Connection, Proxy, QueueHandle, WEnum,
    backend::ObjectId,
    protocol::{
        wl_output::{self, Transform, WlOutput},
        wl_registry::{self, WlRegistry},
    },
};
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};

use crate::film::Area;

pub struct HeadMode {
    pub proxy: ZwlrOutputModeV1,
    pub w: i32,
    pub h: i32,
}

pub struct Head {
    pub proxy: ZwlrOutputHeadV1,
    pub name: String,
    pub enabled: bool,
    pub pos: (i32, i32),
    pub scale: f64,
    pub transform: Transform,
    pub current_mode: Option<ObjectId>,
    pub modes: HashMap<ObjectId, HeadMode>,
}

impl Head {
    pub fn area(&self) -> Option<Area> {
        if !self.enabled {
            return None;
        }
        let id = self.current_mode.as_ref()?;
        let mode = self.modes.get(id)?;
        Some(logical_area(self.pos, (mode.w, mode.h), self.scale, self.transform))
    }

    pub fn mode_proxy(&self) -> Option<&ZwlrOutputModeV1> {
        self.current_mode.as_ref().and_then(|id| self.modes.get(id)).map(|m| &m.proxy)
    }
}

pub struct BoundOutput {
    pub proxy: WlOutput,
    pub name: Option<String>,
    pub pos: (i32, i32),
    pub size: (i32, i32),
    pub scale: i32,
    pub transform: Transform,
}

impl BoundOutput {
    fn fallback_area(&self) -> Option<Area> {
        (self.size.0 > 0 && self.size.1 > 0).then(|| logical_area(self.pos, self.size, f64::from(self.scale.max(1)), self.transform))
    }
}

#[derive(Default)]
pub struct Outputs {
    pub manager: Option<ZwlrOutputManagerV1>,
    pub serial: Option<u32>,
    pub done: bool,
    pub heads: HashMap<ObjectId, Head>,
    pub wl: HashMap<u32, BoundOutput>,
}

impl Outputs {
    pub fn bind_global<D>(&mut self, reg: &WlRegistry, qh: &QueueHandle<D>, name: u32, interface: &str, version: u32)
    where
        D: wayland_client::Dispatch<WlOutput, u32> + wayland_client::Dispatch<ZwlrOutputManagerV1, ()> + 'static,
    {
        match interface {
            "wl_output" => {
                let proxy = reg.bind::<WlOutput, _, _>(name, version.min(4), qh, name);
                self.wl.insert(name, BoundOutput { proxy, name: None, pos: (0, 0), size: (0, 0), scale: 1, transform: Transform::Normal });
            }
            "zwlr_output_manager_v1" if self.manager.is_none() => {
                self.manager = Some(reg.bind::<ZwlrOutputManagerV1, _, _>(name, version.min(4), qh, ()));
            }
            _ => {}
        }
    }

    pub fn on_registry<D>(&mut self, reg: &WlRegistry, qh: &QueueHandle<D>, event: wl_registry::Event) -> Option<u32>
    where
        D: wayland_client::Dispatch<WlOutput, u32> + wayland_client::Dispatch<ZwlrOutputManagerV1, ()> + 'static,
    {
        match event {
            wl_registry::Event::Global { name, interface, version } => {
                self.bind_global(reg, qh, name, &interface, version);
                None
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(out) = self.wl.remove(&name) {
                    out.proxy.release();
                    return Some(name);
                }
                None
            }
            _ => None,
        }
    }

    pub fn on_manager(&mut self, event: zwlr_output_manager_v1::Event) {
        match event {
            zwlr_output_manager_v1::Event::Head { head } => {
                let id = head.id();
                self.heads.insert(id, Head {
                    proxy: head,
                    name: String::new(),
                    enabled: false,
                    pos: (0, 0),
                    scale: 1.0,
                    transform: Transform::Normal,
                    current_mode: None,
                    modes: HashMap::new(),
                });
            }
            zwlr_output_manager_v1::Event::Done { serial } => {
                self.serial = Some(serial);
                self.done = true;
            }
            zwlr_output_manager_v1::Event::Finished => {
                self.manager = None;
            }
            _ => {}
        }
    }

    pub fn on_head(&mut self, head: &ZwlrOutputHeadV1, event: zwlr_output_head_v1::Event) {
        let id = head.id();
        if matches!(event, zwlr_output_head_v1::Event::Finished) {
            if let Some(h) = self.heads.remove(&id) {
                for (_, m) in h.modes {
                    m.proxy.release();
                }
                h.proxy.release();
            }
            return;
        }
        let Some(h) = self.heads.get_mut(&id) else { return };
        match event {
            zwlr_output_head_v1::Event::Name { name } => h.name = name,
            zwlr_output_head_v1::Event::Enabled { enabled } => h.enabled = enabled != 0,
            zwlr_output_head_v1::Event::Position { x, y } => h.pos = (x, y),
            zwlr_output_head_v1::Event::Scale { scale } => h.scale = scale.max(0.1),
            zwlr_output_head_v1::Event::Transform { transform } => {
                if let WEnum::Value(t) = transform {
                    h.transform = t;
                }
            }
            zwlr_output_head_v1::Event::Mode { mode } => {
                h.modes.insert(mode.id(), HeadMode { proxy: mode, w: 0, h: 0 });
            }
            zwlr_output_head_v1::Event::CurrentMode { mode } => h.current_mode = Some(mode.id()),
            _ => {}
        }
    }

    pub fn on_mode(&mut self, mode: &ZwlrOutputModeV1, event: zwlr_output_mode_v1::Event) {
        let mid = mode.id();
        if matches!(event, zwlr_output_mode_v1::Event::Finished) {
            for h in self.heads.values_mut() {
                if h.modes.remove(&mid).is_some() {
                    if h.current_mode.as_ref() == Some(&mid) {
                        h.current_mode = None;
                    }
                    break;
                }
            }
            mode.release();
            return;
        }
        let zwlr_output_mode_v1::Event::Size { width, height } = event else { return };
        for h in self.heads.values_mut() {
            if let Some(m) = h.modes.get_mut(&mid) {
                (m.w, m.h) = (width, height);
                break;
            }
        }
    }

    pub fn on_wl_output(&mut self, global: u32, event: wl_output::Event) {
        let Some(o) = self.wl.get_mut(&global) else { return };
        match event {
            wl_output::Event::Geometry { x, y, transform, .. } => {
                o.pos = (x, y);
                if let WEnum::Value(t) = transform {
                    o.transform = t;
                }
            }
            wl_output::Event::Mode { flags, width, height, .. } => {
                if let WEnum::Value(f) = flags && f.contains(wl_output::Mode::Current) {
                    o.size = (width, height);
                }
            }
            wl_output::Event::Scale { factor } => o.scale = factor,
            wl_output::Event::Name { name } => o.name = Some(name),
            _ => {}
        }
    }

    pub fn area_of(&self, global: u32) -> Option<Area> {
        let out = self.wl.get(&global)?;
        if let Some(name) = out.name.as_deref()
            && let Some(area) = self.heads.values().find(|h| h.name == name).and_then(Head::area)
        {
            return Some(area);
        }
        out.fallback_area()
    }

    pub fn match_area(&self, wanted: Area) -> Option<u32> {
        let areas: Vec<(u32, Area)> = self.wl.keys().filter_map(|&g| self.area_of(g).map(|a| (g, a))).collect();
        match_output_area(wanted, &areas)
    }

    pub fn right_edge(&self) -> i32 {
        let mut right = None::<i32>;
        for h in self.heads.values() {
            if let Some(a) = h.area() {
                let end = i32::from(a.0) + i32::from(a.2);
                right = Some(right.map_or(end, |r| r.max(end)));
            }
        }
        if let Some(r) = right {
            return r;
        }
        self.wl.values().filter_map(BoundOutput::fallback_area).map(|a| i32::from(a.0) + i32::from(a.2)).max().unwrap_or(0)
    }

    pub fn head_by_name(&self, name: &str) -> Option<&Head> {
        self.heads.values().find(|h| h.name == name)
    }

    pub fn output_by_name(&self, name: &str) -> Option<&BoundOutput> {
        self.wl.values().find(|o| o.name.as_deref() == Some(name))
    }

    pub fn destroy(&mut self, conn: &Connection) {
        for (_, h) in self.heads.drain() {
            for (_, m) in h.modes {
                m.proxy.release();
            }
            h.proxy.release();
        }
        for (_, o) in self.wl.drain() {
            o.proxy.release();
        }
        if let Some(mgr) = self.manager.take() {
            mgr.stop();
        }
        let _ = conn.flush();
    }
}

pub fn logical_area(pos: (i32, i32), mode: (i32, i32), scale: f64, transform: Transform) -> Area {
    let rotated = matches!(transform, Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270);
    let (w, h) = if rotated { (mode.1, mode.0) } else { mode };
    let scale = scale.max(0.1);
    let lw = ((f64::from(w) / scale).round() as i32).clamp(1, i32::from(u16::MAX)) as u16;
    let lh = ((f64::from(h) / scale).round() as i32).clamp(1, i32::from(u16::MAX)) as u16;
    (pos.0.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16, pos.1.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16, lw, lh)
}

pub fn match_output_area(wanted: Area, areas: &[(u32, Area)]) -> Option<u32> {
    if wanted.2 == 0 || wanted.3 == 0 {
        return None;
    }
    if let Some((g, _)) = areas.iter().find(|(_, a)| *a == wanted) {
        return Some(*g);
    }
    let mut same_size = areas.iter().filter(|(_, a)| a.2 == wanted.2 && a.3 == wanted.3).map(|(g, _)| *g);
    let first = same_size.next()?;
    same_size.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_area_accounts_for_scale_and_rotation() {
        assert_eq!(logical_area((1920, 0), (1440, 648), 1.0, Transform::Normal), (1920, 0, 1440, 648));
        assert_eq!(logical_area((0, 0), (3840, 2160), 1.5, Transform::Normal), (0, 0, 2560, 1440));
        assert_eq!(logical_area((0, 0), (1920, 1080), 1.0, Transform::_90), (0, 0, 1080, 1920));
    }

    #[test]
    fn match_output_area_prefers_exact_and_disambiguates_same_size() {
        let two_same = [(1, (0, 0, 1920, 1080)), (2, (1920, 0, 1920, 1080))];
        assert_eq!(match_output_area((1920, 0, 1920, 1080), &two_same), Some(2));
        assert_eq!(match_output_area((3840, 0, 1920, 1080), &two_same), None);

        let distinct = [(1, (0, 0, 1920, 1080)), (2, (1920, 0, 1440, 648))];
        assert_eq!(match_output_area((0, 0, 1440, 648), &distinct), Some(2));
    }
}
