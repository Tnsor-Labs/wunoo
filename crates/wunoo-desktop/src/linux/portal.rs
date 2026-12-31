//! With Wayland no program sees or does anything outside its own windows. The desktop itself does
//! it for those that somebody at the computer has allowed, through its portal.

use std::{
    collections::HashMap,
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::PathBuf,
    sync::{OnceLock, atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use futures_util::{Stream, StreamExt, stream};
use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;
use zbus::{
    Connection, MatchRule, MessageStream,
    message::Type,
    zvariant::{self, DynamicType, OwnedObjectPath, OwnedValue, Value},
};
use wunoo_core::say;

use super::straight::Straight;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const AT: &str = "/org/freedesktop/portal/desktop";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";
const SCREEN: &str = "org.freedesktop.portal.ScreenCast";
const HANDS: &str = "org.freedesktop.portal.RemoteDesktop";
const EDGES: &str = "org.freedesktop.portal.InputCapture";
/// Where GNOME tells everybody that a monitor has changed.
const MONITORS: &str = "org.gnome.Mutter.DisplayConfig";

const KEYBOARD: u32 = 1;
const POINTER: u32 = 2;
const MONITOR: u32 = 1;
/// One that exists only for whoever sees it.
const NEW_MONITOR: u32 = 4;
/// The picture without the pointer, which comes along as it is.
const POINTER_APART: u32 = 4;
const POINTER_IN_IT: u32 = 2;
/// Until somebody takes it back in the settings of the desktop.
const FOR_GOOD: u32 = 2;

/// It only has to pass something on.
const PATIENCE: Duration = Duration::from_secs(2);

/// As the kernel calls them.
pub const LEFT: i32 = 0x110;
pub const RIGHT: i32 = 0x111;
pub const MIDDLE: i32 = 0x112;

type More = HashMap<&'static str, Value<'static>>;
type Said = HashMap<String, OwnedValue>;

/// One monitor, as the desktop gives it away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    /// Its number in PipeWire.
    pub node: u32,
    /// As the desktop counts, which may differ from the dots that it has.
    pub size: (i32, i32),
}

/// What somebody has allowed, for as long as this is there.
pub struct Allowed {
    bus: Connection,
    rt: Handle,
    path: OwnedObjectPath,
    pub monitor: Option<Monitor>,
    /// Whether it can be used.
    pub hands: bool,
    /// Whether this desktop can let it be used at all.
    could: bool,
    /// Whoever has this need not ask the next time. It changes with each time.
    again: Option<String>,
    /// Where that is needed, see [`Allowed::go_straight`].
    straight: OnceLock<Straight>,
}

/// Whether only the desktop itself can do it.
pub fn is_needed() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// What spares the user the question the next time.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Again {
    screen: Option<String>,
    added: Option<String>,
    hands: Option<String>,
    edges: Option<String>,
}

impl Again {
    fn path() -> PathBuf {
        crate::settings::data_dir().join("allowed.json")
    }

    fn load() -> Self {
        std::fs::read(Self::path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Only this user may read it: whoever has it can see and use the computer.
    fn save(&self) {
        let r = serde_json::to_vec(self).map_err(Into::into).and_then(|b| wunoo_core::identity::write_private(&Self::path(), &b));
        if let Err(e) = r {
            tracing::warn!("the desktop will ask again: {e:#}");
        }
    }
}

/// A monitor, and if the desktop can do that and whoever is asked wants it, pointer and keyboard.
/// `apart`: the pointer is not to be in the picture.
pub async fn screen(apart: bool) -> Result<Allowed> {
    let a = ask_for(Some((MONITOR, apart)), Again::load().screen).await?;
    // Seen but not used may have been an oversight. So it is asked the next time, too.
    Again { screen: a.again.clone().filter(|_| a.hands || !a.could), ..Again::load() }.save();
    Ok(a)
}

/// A monitor more than there are, which the desktop makes. It is as large as whoever takes its pictures
/// wants to have it. Call [`Allowed::remember_added`] only once the stream starts.
pub async fn added(apart: bool) -> Result<Allowed> {
    ask_for(Some((NEW_MONITOR, apart)), Again::load().added).await
}

/// Drops a saved restore token for `added` after the desktop failed to back it with a stream.
pub fn forget_added() {
    let mut again = Again::load();
    if again.added.take().is_some() {
        again.save();
    }
}

static ADDS: AtomicBool = AtomicBool::new(false);
static ADDS_HEADLESS: AtomicBool = AtomicBool::new(false);
/// 0: unknown, 1: no RemoteDesktop hands, 2: RemoteDesktop has keyboard and pointer.
static HANDS_PORTAL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Whether this desktop can add a monitor, as far as is known. See [`look`].
pub fn adds() -> bool {
    ADDS.load(Relaxed)
}

/// Whether added monitors should use a wlroots headless output instead of the portal.
pub fn adds_headless() -> bool {
    ADDS_HEADLESS.load(Relaxed)
}

fn adds_for(desktop: Option<&str>, sources: Option<u32>) -> bool {
    // xdg-desktop-portal-hyprland sets bit 4 (VIRTUAL) for fixed-size region/workspace capture
    // rather than client-sized virtual outputs.
    sources.unwrap_or(0) & NEW_MONITOR != 0 && !is_desktop(desktop, "hyprland")
}

/// Whether `org.freedesktop.portal.RemoteDesktop` can inject pointer and keyboard events.
/// Returns `None` until [`look`] or [`hands`] checks.
pub fn has_hands() -> Option<bool> {
    match HANDS_PORTAL.load(Relaxed) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// Asks the desktop what it can do.
pub async fn look() {
    if is_needed() && let Ok(bus) = Connection::session().await {
        let sources = number(&bus, SCREEN, "AvailableSourceTypes").await;
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok();
        let via_portal = adds_for(desktop.as_deref(), sources);
        let headless = !via_portal && tokio::task::spawn_blocking(super::screen::can_add_headless).await.unwrap_or(false);
        ADDS_HEADLESS.store(headless, Relaxed);
        ADDS.store(via_portal || headless, Relaxed);
        match number(&bus, HANDS, "AvailableDeviceTypes").await {
            Some(hands) => HANDS_PORTAL.store(if hands & (KEYBOARD | POINTER) != 0 { 2 } else { 1 }, Relaxed),
            // Only conclude RemoteDesktop is missing if the portal actually answered ScreenCast.
            None if sources.is_some() => HANDS_PORTAL.store(1, Relaxed),
            None => {}
        }
    }
}

/// Whether [`screen`] is going to ask somebody.
pub fn asks_for_screen() -> bool {
    is_needed() && Again::load().screen.is_none()
}

/// Only pointer and keyboard.
pub async fn hands() -> Result<Allowed> {
    let a = ask_for(None, Again::load().hands).await?;
    if !a.hands {
        return Err(Refused.into());
    }
    Again { hands: a.again.clone(), ..Again::load() }.save();
    Ok(a)
}

/// Somebody at the computer said no.
#[derive(Debug)]
pub struct Refused;
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("It was not allowed on that computer")
    }
}
impl std::error::Error for Refused {}

/// The desktop portal has no `RemoteDesktop` interface for pointer and keyboard.
#[derive(Debug)]
pub struct NoHands;
impl std::fmt::Display for NoHands {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&say!("This desktop does not let other devices use it"))
    }
}
impl std::error::Error for NoHands {}

fn token() -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    format!("wunoo{}", N.fetch_add(1, Relaxed))
}

async fn number(bus: &Connection, interface: &str, name: &str) -> Option<u32> {
    let m = bus.call_method(Some(PORTAL), AT, Some("org.freedesktop.DBus.Properties"), "Get", &(interface, name)).await.ok()?;
    let v: OwnedValue = m.body().deserialize().ok()?;
    u32::try_from(&*v).ok()
}

/// A question that may be on the screen. It goes away if nobody waits for the answer any more.
struct Open<'a> {
    bus: &'a Connection,
    path: String,
    answered: bool,
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        if !self.answered {
            end(&Handle::current(), self.bus, std::mem::take(&mut self.path), REQUEST);
        }
    }
}

fn end(rt: &Handle, bus: &Connection, path: String, what: &'static str) {
    let bus = bus.clone();
    rt.spawn(async move { drop(bus.call_method(Some(PORTAL), path, Some(what), "Close", &()).await) });
}

/// Asks for something that somebody has to agree to first.
async fn ask<B: serde::Serialize + DynamicType>(bus: &Connection, interface: &str, method: &str, body: impl FnOnce(More) -> B) -> Result<Said> {
    let token = token();
    let me = bus.unique_name().context("not on the bus")?.trim_start_matches(':').replace('.', "_");
    let path = format!("{AT}/request/{me}/{token}");
    // Before it is asked, as the answer may come at once.
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(PORTAL)?.interface(REQUEST)?.member("Response")?.path(path.as_str())?.build();
    let mut answers = MessageStream::for_match_rule(rule, bus, Some(4)).await?;
    let body = body(More::from([("handle_token", token.into())]));
    let mut open = Open { bus, path, answered: false };
    bus.call_method(Some(PORTAL), AT, Some(interface), method, &body).await.with_context(|| format!("the desktop does not know {method}"))?;
    let m = answers.next().await.context("the desktop is gone")??;
    open.answered = true;
    let body = m.body();
    match body.deserialize::<(u32, Said)>()? {
        (0, said) => Ok(said),
        (1, _) => Err(Refused.into()),
        (n, _) => bail!("the desktop did not do it ({method}: {n})"),
    }
}

fn text(v: &OwnedValue) -> Option<String> {
    <&str>::try_from(&**v).ok().map(Into::into).or_else(|| zvariant::ObjectPath::try_from(&**v).ok().map(|p| p.to_string()))
}

/// Asks for a monitor (`screen`: which kind, and whether the pointer should come apart from it), for pointer and
/// keyboard, or both. `again` is from the last time. This may take as long as somebody needs to
/// find a button.
async fn ask_for(screen: Option<(u32, bool)>, again: Option<String>) -> Result<Allowed> {
    let bus = Connection::session().await?;
    // Not every desktop lets others use it.
    let got_hands = number(&bus, HANDS, "AvailableDeviceTypes").await;
    let sources = number(&bus, SCREEN, "AvailableSourceTypes").await;
    let hands = got_hands.unwrap_or(0) & (KEYBOARD | POINTER);
    if got_hands.is_some() {
        HANDS_PORTAL.store(if hands != 0 { 2 } else { 1 }, Relaxed);
    } else if sources.is_some() {
        HANDS_PORTAL.store(1, Relaxed);
    }
    let through = if hands != 0 { HANDS } else { SCREEN };
    if screen.is_none() && hands == 0 {
        if got_hands.is_some() || sources.is_some() {
            return Err(NoHands.into());
        }
        bail!(say!("This desktop does not let other devices use it"));
    }
    let kinds = sources.unwrap_or(0);
    if screen.is_some_and(|(kind, _)| kinds & kind == 0) {
        bail!(say!("This desktop does not let programs show the screen"));
    }
    let said = ask(&bus, through, "CreateSession", |mut more| {
        more.insert("session_handle_token", token().into());
        (more,)
    }).await?;
    let path = said.get("session_handle").and_then(text).context("no session")?;
    let path = OwnedObjectPath::try_from(path)?;
    let mut me = Allowed { bus, rt: Handle::current(), path: path.clone(), monitor: None, hands: false, could: hands != 0, again: None, straight: OnceLock::new() };
    // It is one of the two that remembers, see the description of the portal.
    let version = number(&me.bus, through, "version").await.unwrap_or(0);
    let remember = |more: &mut More| {
        if version >= if hands != 0 { 2 } else { 4 } {
            more.insert("persist_mode", FOR_GOOD.into());
            if let Some(t) = again.clone() {
                more.insert("restore_token", t.into());
            }
        }
    };
    if hands != 0 {
        ask(&me.bus, HANDS, "SelectDevices", |mut more| {
            more.insert("types", hands.into());
            remember(&mut more);
            (path.clone(), more)
        }).await?;
    }
    if let Some((kind, apart)) = screen {
        let can = number(&me.bus, SCREEN, "AvailableCursorModes").await.unwrap_or(0);
        ask(&me.bus, SCREEN, "SelectSources", |mut more| {
            more.insert("types", kind.into());
            more.insert("multiple", false.into());
            let how = if apart { [POINTER_APART, POINTER_IN_IT] } else { [POINTER_IN_IT, POINTER_IN_IT] };
            if let Some(m) = how.into_iter().find(|m| can & m != 0) {
                more.insert("cursor_mode", m.into());
            }
            if hands == 0 {
                remember(&mut more);
            }
            (path.clone(), more)
        }).await?;
    }
    let said = ask(&me.bus, through, "Start", |more| (path, "", more)).await?;
    me.again = said.get("restore_token").and_then(text);
    me.hands = said.get("devices").and_then(|v| u32::try_from(&**v).ok()).unwrap_or(0) & POINTER != 0;
    if let Some(v) = said.get("streams") {
        let all: Vec<(u32, Said)> = v.try_clone()?.try_into()?;
        if let Some((node, more)) = all.into_iter().next() {
            let size = more.get("size").and_then(|v| <(i32, i32)>::try_from(v.try_clone().ok()?).ok()).unwrap_or_default();
            let kind = more.get("source_type").and_then(|v| u32::try_from(&**v).ok());
            tracing::debug!(node, ?size, ?kind, "a monitor is given away");
            if screen.is_some_and(|(want, _)| want == NEW_MONITOR) && kind.is_some_and(|k| k != NEW_MONITOR) {
                forget_added();
                bail!(say!("The desktop of this computer cannot add a monitor"));
            }
            me.monitor = Some(Monitor { node, size });
        }
    }
    if screen.is_some() && me.monitor.is_none() {
        bail!("no monitor was chosen");
    }
    Ok(me)
}

impl Allowed {
    /// Why it cannot be used, if that is so. For whoever sees it.
    ///
    /// When the portal lacks `RemoteDesktop` (`!self.could`), returns `None` so callers can fall
    /// back to compositor virtual-input protocols.
    pub fn only_seen(&self) -> Option<String> {
        (!self.hands && self.could).then(|| say!("It can be seen, but not used: that was not allowed on that computer"))
    }

    /// Saves the restore token after a requested virtual monitor stream actually starts.
    pub fn remember_added(&self) {
        Again { added: self.again.clone().filter(|_| self.hands || !self.could), ..Again::load() }.save();
    }

    /// The way to PipeWire on which only this monitor is to be seen.
    pub async fn pipe(&self) -> Result<OwnedFd> {
        let m = self.bus.call_method(Some(PORTAL), AT, Some(SCREEN), "OpenPipeWireRemote", &(&self.path, More::new())).await?;
        let fd: zvariant::OwnedFd = m.body().deserialize()?;
        Ok(fd.into())
    }

    /// Is there until somebody ends it at the computer.
    pub fn over(&self) -> impl Future<Output = Result<()>> + Send + use<> {
        let (bus, path) = (self.bus.clone(), self.path.clone());
        async move {
            let rule = MatchRule::builder().msg_type(Type::Signal).sender(PORTAL)?.interface(SESSION)?.member("Closed")?.path(path)?.build();
            MessageStream::for_match_rule(rule, &bus, Some(1)).await?.next().await;
            Ok(())
        }
    }

    /// Not for the threads of the runtime itself. It waits until the portal has passed it on: what
    /// comes in there together is passed on in any order, and a letter would overtake its Ctrl.
    fn tell<B: serde::Serialize + DynamicType>(&self, what: &str, body: &B) -> Result<()> {
        let told = self.bus.call_method(Some(PORTAL), AT, Some(HANDS), what, body);
        match self.rt.block_on(async { tokio::time::timeout(PATIENCE, told).await }) {
            Ok(Ok(_)) => Ok(()),
            // Such as a key that no keyboard has. If all of it is over, the session says so.
            Ok(Err(zbus::Error::MethodError(name, why, _))) => {
                tracing::debug!("the desktop did not do it ({what}): {name}: {}", why.unwrap_or_default());
                Ok(())
            }
            Ok(Err(e)) => Err(e.into()),
            Err(_) => bail!("the desktop does not answer"),
        }
    }

    /// Mouse and keyboard go straight to the desktop from here on. The portal compares each place on a monitor with the
    /// size that it knows, and of one that was only made for this it knows none: it refuses them all. Only
    /// once there are pictures of it.
    pub async fn go_straight(&self) -> Result<()> {
        if !self.hands || self.monitor.is_some_and(|m| m.size.0 > 0 && m.size.1 > 0) {
            return Ok(());
        }
        let body = (&self.path, More::new());
        let told = self.bus.call_method(Some(PORTAL), AT, Some(HANDS), "ConnectToEIS", &body);
        let fd: zvariant::OwnedFd = tokio::time::timeout(PATIENCE, told).await.context("the desktop does not answer")??.body().deserialize()?;
        let line = UnixStream::from(OwnedFd::from(fd));
        line.set_nonblocking(true)?;
        let _ = self.straight.set(Straight::open(line).await?);
        Ok(())
    }

    pub fn move_by(&self, dx: f64, dy: f64) -> Result<()> {
        if let Some(s) = self.straight.get() {
            return s.by(dx as f32, dy as f32);
        }
        self.tell("NotifyPointerMotion", &(&self.path, More::new(), dx, dy))
    }

    /// To a place on the monitor, from 0 to 1. `dots`: how many of them its picture has.
    pub fn move_to(&self, dots: (u16, u16), x: f32, y: f32) -> Result<()> {
        if let Some(s) = self.straight.get() {
            return s.to(x, y);
        }
        let m = self.monitor.context("no monitor")?;
        // GNOME wants dots of the picture, whatever the portal says about it.
        let (w, h) = if m.size.0 > 0 && m.size.1 > 0 && !is_gnome() { m.size } else { (dots.0.into(), dots.1.into()) };
        let at = |v: f32, size: i32| (f64::from(v) * f64::from(size)).min(f64::from(size) - 1.0);
        self.tell("NotifyPointerMotionAbsolute", &(&self.path, More::new(), m.node, at(x, w), at(y, h)))
    }

    /// `button` as the kernel counts them.
    pub fn button(&self, button: i32, down: bool) -> Result<()> {
        if let Some(s) = self.straight.get() {
            return s.button(button as u32, down);
        }
        self.tell("NotifyPointerButton", &(&self.path, More::new(), button, u32::from(down)))
    }

    /// `across`: to the right, and otherwise down.
    pub fn wheel(&self, across: bool, clicks: i32) -> Result<()> {
        if let Some(s) = self.straight.get() {
            return s.wheel(across, clicks);
        }
        self.tell("NotifyPointerAxisDiscrete", &(&self.path, More::new(), u32::from(across), clicks))
    }

    /// As with fingers on a touchpad.
    pub fn scroll(&self, right: f64, down: f64) -> Result<()> {
        if let Some(s) = self.straight.get() {
            return s.scroll(right as f32, down as f32);
        }
        self.tell("NotifyPointerAxis", &(&self.path, More::new(), right, down))
    }

    /// `sym`: the number that X11 has for it.
    pub fn key(&self, sym: u32, down: bool) -> Result<()> {
        if let Some(s) = self.straight.get() {
            return s.key(sym, down);
        }
        self.tell("NotifyKeyboardKeysym", &(&self.path, More::new(), sym as i32, u32::from(down)))
    }
}

/// What has to happen before the desktop gives mouse and keyboard away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum First {
    Nothing,
    /// It asks somebody.
    Asks,
    /// It has no way for it.
    Never,
}

/// What has to happen before [`edges`].
pub async fn before_edges() -> First {
    let Ok(bus) = Connection::session().await else { return First::Never };
    let can = number(&bus, EDGES, "SupportedCapabilities").await.unwrap_or(0) & (KEYBOARD | POINTER);
    if can != KEYBOARD | POINTER {
        return First::Never;
    }
    // Older ones cannot remember what was allowed.
    let knows = Again::load().edges.is_some() && number(&bus, EDGES, "version").await.is_some_and(|v| v >= 2);
    if knows { First::Nothing } else { First::Asks }
}

/// Mouse and keyboard, from when the pointer gets to an edge of the screen until they are given
/// back. Somebody has allowed it, for as long as this is there.
pub struct Edges {
    bus: Connection,
    path: OwnedObjectPath,
}

/// What the desktop says of them.
#[derive(Debug, PartialEq)]
pub enum Told {
    /// They are here from now on. By which number, over which line, and where the pointer is.
    Given(u32, u32, (f64, f64)),
    /// The desktop has them again.
    Taken(u32),
    /// Nothing happens at the edges any more.
    Off,
    /// The monitors are others now.
    Rooms,
    /// Somebody has ended it.
    Over,
}

/// Asks for mouse and keyboard at the edges of the screen. This may take as long as somebody needs
/// to find a button.
pub async fn edges() -> Result<Edges> {
    let bus = Connection::session().await?;
    let both = KEYBOARD | POINTER;
    let handle = |said: &Said| -> Result<OwnedObjectPath> { Ok(OwnedObjectPath::try_from(said.get("session_handle").and_then(text).context("no session")?)?) };
    let (me, said) = if number(&bus, EDGES, "version").await.unwrap_or(0) >= 2 {
        let m = bus.call_method(Some(PORTAL), AT, Some(EDGES), "CreateSession2", &(More::from([("session_handle_token", token().into())]),)).await?;
        let path = handle(&m.body().deserialize()?)?;
        let me = Edges { bus, path: path.clone() };
        let said = ask(&me.bus, EDGES, "Start", |mut more| {
            more.insert("capabilities", both.into());
            more.insert("persist_mode", FOR_GOOD.into());
            if let Some(t) = Again::load().edges {
                more.insert("restore_token", t.into());
            }
            (path, "", more)
        }).await;
        // Whoever said no is asked again the next time.
        Again { edges: said.as_ref().ok().and_then(|s| s.get("restore_token")).and_then(text), ..Again::load() }.save();
        (me, said?)
    } else {
        let said = ask(&bus, EDGES, "CreateSession", |mut more| {
            more.insert("session_handle_token", token().into());
            more.insert("capabilities", both.into());
            ("", more)
        }).await?;
        (Edges { path: handle(&said)?, bus }, said)
    };
    // Those that say nothing about it give all that was asked for.
    if said.get("capabilities").and_then(|v| u32::try_from(&**v).ok()).unwrap_or(both) & POINTER == 0 {
        return Err(Refused.into());
    }
    Ok(me)
}

impl Edges {
    async fn call<B: serde::Serialize + DynamicType>(&self, what: &str, body: &B) -> Result<zbus::Message> {
        let told = self.bus.call_method(Some(PORTAL), AT, Some(EDGES), what, body);
        Ok(tokio::time::timeout(PATIENCE, told).await.context("the desktop does not answer")??)
    }

    /// On this the desktop tells what mouse and keyboard do. It can be had only once.
    pub async fn line(&self) -> Result<UnixStream> {
        let fd: zvariant::OwnedFd = self.call("ConnectToEIS", &(&self.path, More::new())).await?.body().deserialize()?;
        let s = UnixStream::from(OwnedFd::from(fd));
        s.set_nonblocking(true)?;
        Ok(s)
    }

    /// Each monitor from the left, from above, how wide and how high, as the desktop counts. And a
    /// number for all of that together.
    pub async fn rooms(&self) -> Result<(Vec<(i32, i32, i32, i32)>, u32)> {
        let said = ask(&self.bus, EDGES, "GetZones", |more| (&self.path, more)).await?;
        let state = said.get("zone_set").and_then(|v| u32::try_from(&**v).ok()).context("no monitors")?;
        let all: Vec<(u32, u32, i32, i32)> = said.get("zones").context("no monitors")?.try_clone()?.try_into()?;
        Ok((all.into_iter().map(|(w, h, x, y)| (x, y, w as i32, h as i32)).collect(), state))
    }

    /// Where the pointer can be pushed over: a number for each line, and the dots at its ends.
    /// Says which of them the desktop does not want.
    pub async fn lines(&self, lines: &[(u32, [i32; 4])], state: u32) -> Result<Vec<u32>> {
        let all: Vec<More> = lines.iter().map(|(n, [x1, y1, x2, y2])| More::from([("barrier_id", (*n).into()), ("position", (*x1, *y1, *x2, *y2).into())])).collect();
        let said = ask(&self.bus, EDGES, "SetPointerBarriers", |more| (&self.path, more, all, state)).await?;
        Ok(said.get("failed_barriers").and_then(|v| v.try_clone().ok()?.try_into().ok()).unwrap_or_default())
    }

    pub async fn on(&self, on: bool) -> Result<()> {
        self.call(if on { "Enable" } else { "Disable" }, &(&self.path, More::new())).await.map(drop)
    }

    /// The desktop has them again, with the pointer at that place. `n`: from [`Told::Given`].
    pub async fn give_back(&self, n: u32, at: (f64, f64)) -> Result<()> {
        let more = More::from([("activation_id", n.into()), ("cursor_position", at.into())]);
        self.call("Release", &(&self.path, more)).await.map(drop)
    }

    pub async fn told(&self) -> Result<impl Stream<Item = Told> + Unpin + use<>> {
        let rule = |by: &'static str, of: &'static str| -> Result<_> { Ok(MatchRule::builder().msg_type(Type::Signal).sender(by)?.interface(of)?) };
        let news = MessageStream::for_match_rule(rule(PORTAL, EDGES)?.path(AT)?.build(), &self.bus, Some(64)).await?;
        let end = MessageStream::for_match_rule(rule(PORTAL, SESSION)?.path(self.path.clone())?.member("Closed")?.build(), &self.bus, Some(1)).await?;
        // The portal of some versions keeps to itself that GNOME forgets the edges then.
        let rooms = MessageStream::for_match_rule(rule(MONITORS, MONITORS)?.member("MonitorsChanged")?.build(), &self.bus, Some(4)).await?;
        let path = self.path.clone();
        Ok(Box::pin(stream::select(stream::select(news, end), rooms).filter_map(move |m| {
            let told = m.ok().and_then(|m| told(&m, &path));
            async { told }
        })))
    }
}

fn told(m: &zbus::Message, mine: &OwnedObjectPath) -> Option<Told> {
    let (head, body) = (m.header(), m.body());
    match head.member()?.as_str() {
        "Closed" => return Some(Told::Over),
        "MonitorsChanged" => return Some(Told::Rooms),
        _ => {}
    }
    let (of, said) = body.deserialize::<(OwnedObjectPath, Said)>().ok()?;
    if of != *mine {
        return None;
    }
    let n = |name| said.get(name).and_then(|v| u32::try_from(&**v).ok());
    Some(match head.member()?.as_str() {
        "Activated" => {
            let at = said.get("cursor_position").and_then(|v| <(f64, f64)>::try_from(v.try_clone().ok()?).ok());
            // Whatever is missing: they are here now, and somebody has to give them back.
            Told::Given(n("activation_id").unwrap_or(0), n("barrier_id").unwrap_or(0), at.unwrap_or_default())
        }
        "Deactivated" => Told::Taken(n("activation_id").unwrap_or(0)),
        "Disabled" => Told::Off,
        "ZonesChanged" => Told::Rooms,
        _ => return None,
    })
}

impl Drop for Edges {
    fn drop(&mut self) {
        // Nobody is there to be told as the program ends, and then the desktop knows it anyway.
        if let Ok(rt) = Handle::try_current() {
            end(&rt, &self.bus, self.path.to_string(), SESSION);
        }
    }
}

/// What somebody has set in this desktop, if it is GNOME or one that does the same.
async fn set(bus: &Connection, of: &str, name: &str) -> Option<OwnedValue> {
    let m = bus.call_method(Some(PORTAL), AT, Some("org.freedesktop.portal.Settings"), "ReadOne", &(of, name)).await.ok()?;
    m.body().deserialize().ok()
}

/// Which layout is in use, counted from 0. GNOME says it only in its settings.
pub async fn layout() -> u32 {
    let read = async |name: &str| -> Option<Vec<(String, String)>> {
        set(&Connection::session().await.ok()?, "org.gnome.desktop.input-sources", name).await?.try_into().ok()
    };
    let (Some(all), Some(last)) = (read("sources").await, read("mru-sources").await) else { return 0 };
    which(&all, &last)
}

/// `last`: the one that was used last comes first.
fn which(all: &[(String, String)], last: &[(String, String)]) -> u32 {
    // The desktop has room for three of them at a time.
    last.first().and_then(|l| all.iter().filter(|s| s.0 == "xkb").position(|s| s == l)).map_or(0, |i| i as u32 % 3)
}

/// The number of GNOME's version, if it is GNOME.
pub async fn gnome() -> Option<u32> {
    let asked = async {
        let bus = Connection::session().await.ok()?;
        let m = bus.call_method(Some("org.gnome.Shell"), "/org/gnome/Shell", Some("org.freedesktop.DBus.Properties"), "Get", &("org.gnome.Shell", "ShellVersion")).await.ok()?;
        let v: OwnedValue = m.body().deserialize().ok()?;
        text(&v)?.split('.').next()?.parse().ok()
    };
    // One that does not say it is taken for an old one.
    if is_gnome() { Some(asked.await.unwrap_or(0)) } else { None }
}

pub fn is_gnome() -> bool {
    is_desktop(std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref(), "gnome")
}

fn is_desktop(desktop: Option<&str>, name: &str) -> bool {
    desktop.is_some_and(|d| d.split(':').any(|d| d.eq_ignore_ascii_case(name)))
}

impl Drop for Allowed {
    fn drop(&mut self) {
        end(&self.rt, &self.bus, self.path.to_string(), SESSION);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_for_rejects_hyprland_and_missing_virtual_bit() {
        assert!(adds_for(Some("GNOME"), Some(7)));
        assert!(adds_for(Some("KDE"), Some(4)));
        assert!(adds_for(None, Some(4)));
        assert!(!adds_for(Some("GNOME"), Some(1)));
        assert!(!adds_for(Some("GNOME"), None));
        assert!(!adds_for(Some("Hyprland"), Some(7)));
        assert!(!adds_for(Some("hyprland:wlroots"), Some(7)));
    }

    #[test]
    fn the_layout_in_use_is_the_one_used_last() {
        let s = |all: &[(&str, &str)]| all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        let all = s(&[("xkb", "us"), ("ibus", "mozc"), ("xkb", "pt"), ("xkb", "ru")]);
        assert_eq!(which(&all, &s(&[("xkb", "pt"), ("xkb", "us")])), 1);
        assert_eq!(which(&all, &s(&[("xkb", "us")])), 0);
        // Nothing was changed yet, or it is no layout.
        assert_eq!((which(&all, &[]), which(&all, &s(&[("ibus", "mozc")])), which(&[], &[])), (0, 0, 0));
    }
}
