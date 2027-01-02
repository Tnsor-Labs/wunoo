//! A running Wunoo device: finds peers, keeps one encrypted connection to each
//! paired device, and moves messages and files over it.
//!
//! The API is synchronous and never blocks on the network, so it can be called
//! from any UI thread and through bindings. Results arrive as [`Event`]s.

use crate::say;
use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use parking_lot::Mutex;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    runtime::Runtime,
    sync::{Notify, mpsc},
    task::JoinSet,
    time::timeout,
};
use tokio_util::sync::CancellationToken;

use crate::{
    board::Board,
    change::Done,
    copied::Copies,
    discovery::{self, Discovery, Found},
    door::{self, Door, Opened as WayIn, Secret, Ways},
    far::Shared,
    flow::Calm,
    gate::Gate,
    identity::{DeviceId, Identity, validate_id},
    net,
    pairing::{CodePairing, OpenLink, PairLink},
    pictures::Pictures,
    pipe::Pipe,
    proto::*,
    store::{InBluetooth, MAX_ADDRS, Outside, Store, TrustedPeer},
    tls,
    transfer::{TransferUpdate, Transfers},
};

mod meet;

const HANDSHAKE: Duration = Duration::from_secs(8);
/// A mobile network may have to wake up first.
const FAR_HANDSHAKE: Duration = Duration::from_secs(15);
/// What is at home is tried so much earlier than the way from outside.
const HEAD_START: Duration = Duration::from_millis(1500);
/// How long an unpaired device may stay connected.
const UNPAIRED_LIMIT: Duration = Duration::from_secs(180);
const MAX_UNPAIRED: usize = 8;
/// As long as this after a change of the network, others may follow.
const UNSETTLED: Duration = Duration::from_secs(30);
/// After so many tries a device is rather switched off, or somewhere else.
const HOPEFUL: u32 = 5;
/// So many links without a network at a time.
const MAX_PIPES: usize = 8;
/// Two connections this close together mean both sides dialled at once.
const SIMULTANEOUS: Duration = Duration::from_secs(3);
/// How long a connection that gave way to another may take to deliver what was said on it.
const LAST_WORDS: Duration = Duration::from_secs(3);
const MAX_GROUP: usize = 64;
const MAX_REMOVED: usize = 256;
/// How long an introduced device may refuse us before we conclude that it is right.
const UNMET_LIMIT: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct NodeConfig {
    pub data_dir: String,
    pub download_dir: String,
    pub name: String,
    pub kind: DeviceKind,
    pub os: String,
    /// 0 picks the default port, or any free one if that is taken.
    pub port: u16,
    pub discovery: bool,
    /// Retry less, and leave it to computers to keep a link warm.
    pub on_battery: bool,
    /// It has a camera that the other devices may ask for. See also [`Node::set_camera`].
    pub camera: bool,
    /// And a microphone.
    pub microphone: bool,
    /// It can play what another device plays, at the same moment as that and all others.
    pub along: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum PeerStatus {
    /// Paired and connected.
    Connected,
    /// Paired, not reachable right now.
    Offline,
    /// On this network, not paired.
    Nearby,
}

/// The mobile network of a phone.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Signal {
    /// 0 to 4.
    pub bars: u8,
    /// Such as `5G`.
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub os: String,
    pub status: PeerStatus,
    pub battery: Option<u8>,
    pub charging: bool,
    pub signal: Option<Signal>,
    /// It is connected, and its camera can be asked for.
    pub camera: bool,
    /// The same with its microphone.
    pub microphone: bool,
    /// It can play what others do, at the same moment.
    pub along: bool,
    /// It is connected, but no network leads there, only something slower such as Bluetooth.
    pub bluetooth: bool,
    /// It is connected through the internet: one of the two is not at home. What can wait should, as it may
    /// cost money.
    pub outside: bool,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Event {
    Peers { peers: Vec<Peer> },
    /// Session is up: send it whatever state it should mirror.
    Connected { peer: String },
    Disconnected { peer: String },
    /// Show the code; call `pair_confirm` with the user's answer.
    PairCode { peer: String, name: String, code: String },
    PairFinished { peer: String, name: String, ok: bool, reason: String },
    /// Another device of the group brought this one in.
    Joined { peer: String, name: String, through: String },
    Message { peer: String, msg: Msg },
    Transfer { update: TransferUpdate },
    /// Whether the others find a way in from outside, see [`Node::set_away`].
    Door { door: Door },
}

/// Called from network threads. Must return quickly, and not call the node from there.
#[cfg_attr(feature = "ffi", uniffi::export(with_foreign))]
pub trait EventSink: Send + Sync {
    fn on_event(&self, event: Event);
}

/// A file to send: a path, or an open seekable descriptor whose ownership moves
/// to the node (how Android hands over shared content).
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FileSource {
    pub name: String,
    pub size: u64,
    pub path: Option<String>,
    pub fd: Option<i32>,
}

#[derive(Debug, thiserror::Error)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error), uniffi(flat_error))]
pub enum WunooError {
    #[error("{0:#}")]
    Failed(anyhow::Error),
}

impl From<anyhow::Error> for WunooError {
    fn from(e: anyhow::Error) -> Self {
        Self::Failed(e)
    }
}

struct Live {
    seq: u64,
    conn: quinn::Connection,
    tx: mpsc::UnboundedSender<Msg>,
    dialed: bool,
    since: Instant,
    /// It goes through something else than a network, see `pipe.rs`.
    pipe: bool,
    /// It goes through the internet, see `door.rs`.
    outside: bool,
    /// The address of this device that it uses.
    from: Option<IpAddr>,
    /// Both sides trust each other; feature messages flow.
    active: bool,
    /// The app knows that it is connected.
    announced: bool,
    name: String,
    kind: DeviceKind,
    os: String,
    callback: SocketAddr,
    camera: bool,
    microphone: bool,
    along: bool,
    /// It knows pictures by their names.
    names: bool,
    battery: Option<(u8, bool)>,
    signal: Option<Signal>,
    code: Option<CodePairing>,
    /// We sent a link secret and await the verdict.
    awaiting_link: bool,
}

impl Node {
    /// What this device is called.
    pub(crate) fn called(&self) -> String {
        self.inner.state.lock().name.clone()
    }

    pub(crate) fn inner(&self) -> &Arc<Inner> {
        &self.inner
    }

    /// The name of what leads to that device from here, such as "wlan0", while it is there. `None`
    /// also if that is no network.
    pub fn way_to(&self, peer: &str) -> Option<String> {
        let to = {
            let s = self.inner.state.lock();
            s.live.get(peer).filter(|l| l.active && !l.pipe)?.conn.remote_address()
        };
        crate::net::way_to(to)
    }

    /// New photos of that device go into this folder, if it sends any, see [`Msg::PhotosKeep`].
    pub fn keep_photos(&self, peer: String, into: Option<PathBuf>) {
        let mut all = self.inner.photo_dirs.lock();
        match into {
            Some(dir) => all.insert(peer, dir),
            None => all.remove(&peer),
        };
    }

    /// What that device has said about how Bluetooth knows it.
    pub fn called_in_bluetooth(&self, peer: &str) -> Option<InBluetooth> {
        self.inner.state.lock().store.peers.get(peer)?.in_bluetooth.clone()
    }

    /// Where no network leads to a device, something else may, such as Bluetooth: `stream` carries
    /// bytes in both directions. `to` is the device it leads to, if this side has opened it. Returns
    /// once it has ended, or is of no more use, as there is something better by now.
    pub async fn through(&self, stream: impl AsyncRead + AsyncWrite, to: Option<String>) -> Result<()> {
        self.inner.clone().through(stream, to).await
    }

    /// Listens for `time`, while something tiny goes to that device again and again, and says how
    /// long nothing at all came back, each time that this took longer than it should. On a good
    /// link that hardly ever happens. `None` if there was no link, or not until the end.
    pub async fn silences(&self, peer: &str, time: Duration) -> Option<Vec<Duration>> {
        /// The other side confirms every second one at once.
        const EVERY: Duration = Duration::from_millis(8);
        const LONG: Duration = Duration::from_millis(50);
        let conn = self.inner.connection(peer)?;
        let came = || conn.stats().udp_rx.datagrams;
        let (begun, mut all) = (Instant::now(), vec![]);
        let (mut heard, mut count) = (begun, came());
        while begun.elapsed() < time {
            if conn.close_reason().is_some() {
                return None;
            }
            self.send(peer.into(), Msg::Beat);
            let before = Instant::now();
            tokio::time::sleep(EVERY).await;
            let (now, n) = (Instant::now(), came());
            // Or this device was busy with something else, and did not listen.
            let slept = now - before > LONG / 2;
            if n != count && !slept && now - heard > LONG {
                all.push(now - heard);
            }
            if n != count || slept {
                (heard, count) = (now, n);
            }
        }
        if heard.elapsed() > LONG {
            all.push(heard.elapsed());
        }
        Some(all)
    }

    /// As [`Self::copied`], without anybody waiting for it at an empty place.
    pub async fn fetch_copied(&self, peer: &str, name: &[u8]) -> Result<Vec<u8>> {
        self.inner.fetch_copied(peer, name, false).await
    }
}

/// A link that needs no network, see `pipe.rs`, for as long as it is there.
struct Opened<'a> {
    inner: &'a Inner,
    /// Its end here.
    port: u16,
}

impl Opened<'_> {
    fn conns(&self) -> Vec<quinn::Connection> {
        let s = self.inner.state.lock();
        let through = |l: &&Live| l.pipe && l.conn.remote_address().port() == self.port;
        s.live.values().filter(through).map(|l| l.conn.clone()).collect()
    }
}

impl Drop for Opened<'_> {
    fn drop(&mut self) {
        // In this order, see `establish`.
        self.inner.pipes.lock().remove(&self.port);
        // It would take long until anybody noticed that nothing comes any more.
        for c in self.conns() {
            end(&c, b"gone");
        }
    }
}

/// Closes it. If the other side has done that, why it did so stays known.
fn end(conn: &quinn::Connection, why: &[u8]) {
    if conn.close_reason().is_none() {
        conn.close(0u32.into(), why);
    }
}

/// The same at both ends of a connection, and another one for each.
fn mark(conn: &quinn::Connection) -> [u8; 8] {
    let mut m = [0; 8];
    let _ = conn.export_keying_material(&mut m, b"wunoo which", &[]);
    m
}

struct Redial {
    attempts: u32,
    next: Instant,
    busy: bool,
}

struct State {
    store: Store,
    nearby: HashMap<DeviceId, Found>,
    live: HashMap<DeviceId, Live>,
    redial: HashMap<DeviceId, Redial>,
    /// When each device was here last, and since when it is looked for the others.
    left: HashMap<DeviceId, Instant>,
    begun: Instant,
    link: Option<OpenLink>,
    name: String,
}

pub(crate) struct Inner {
    pub(crate) cfg: NodeConfig,
    pub(crate) id: DeviceId,
    identity: Identity,
    endpoint: quinn::Endpoint,
    port: u16,
    sink: Arc<dyn EventSink>,
    state: Mutex<State>,
    pub(crate) runtime: tokio::runtime::Handle,
    pub(crate) transfers: Mutex<Transfers>,
    /// Held while something is said of a transfer, see `tell` there.
    pub(crate) telling: Mutex<()>,
    /// As of now, see [`Node::set_camera`].
    camera: AtomicBool,
    pub(crate) screens: crate::screen::Screens,
    /// There is a link that was not there before.
    came: Notify,
    /// Those that somebody waits for right now, once for each who does, see [`Inner::another_way`].
    awaited: Mutex<Vec<DeviceId>>,
    pub(crate) ears: crate::screen::Ears,
    pub(crate) choirs: crate::screen::Choirs,
    pub(crate) pictures: Pictures,
    pub(crate) download_dir: Mutex<PathBuf>,
    /// The devices whose new photos are kept here, and where, see [`Msg::PhotosKeep`].
    pub(crate) photo_dirs: Mutex<HashMap<DeviceId, PathBuf>>,
    /// The folder that other devices may look through, see `far.rs`.
    pub(crate) shared: Mutex<Option<Shared>>,
    /// Files that were copied here.
    pub(crate) copies: Copies,
    /// What the others have changed there.
    pub(crate) done: Arc<Done>,
    wake: Notify,
    seq: AtomicU64,
    discovery: Mutex<Option<Discovery>>,
    /// Something has changed on the network, and more may follow until then.
    unsettled: Mutex<Instant>,
    /// The ports here by which others come in without a network.
    pipes: Mutex<HashSet<u16>>,
    /// The devices find each other from outside as well.
    away: AtomicBool,
    door: Mutex<Door>,
    gate: Arc<Gate>,
    /// What the router has opened.
    opened: Mutex<Option<WayIn>>,
    /// Another network, or it was turned on or off.
    knob: Notify,
    board: Arc<Board>,
    /// The same as `knob`, for `meet.rs`, and somebody came or left.
    bell: Notify,
    /// How often somebody was looked for on the board in vain, and when last.
    in_vain: Mutex<HashMap<DeviceId, (u32, Instant)>>,
    /// In tests everybody is on this machine, and no router is asked.
    #[cfg(test)]
    ways: Mutex<Option<Ways>>,
    stop: CancellationToken,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct Node {
    inner: Arc<Inner>,
    rt: Mutex<Option<Runtime>>,
    handle: tokio::runtime::Handle,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl Node {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn start(cfg: NodeConfig, sink: Arc<dyn EventSink>) -> Result<Arc<Self>, WunooError> {
        Ok(Self::start_inner(cfg, sink)?)
    }

    pub fn id(&self) -> String {
        self.inner.id.clone()
    }

    pub fn port(&self) -> u16 {
        self.inner.port
    }

    pub fn peers(&self) -> Vec<Peer> {
        self.inner.peers()
    }

    /// Changes the name other devices see.
    pub fn set_name(&self, name: String) {
        self.inner.state.lock().name = name;
        self.network_changed();
    }

    /// A camera was plugged in, or there is none any more.
    pub fn set_camera(&self, there: bool) {
        if self.inner.camera.swap(there, Relaxed) != there {
            self.broadcast(Msg::Lends { camera: there });
        }
    }

    /// Queues a message. False if that device is not connected.
    pub fn send(&self, peer: String, msg: Msg) -> bool {
        self.inner.send(&peer, msg)
    }

    /// Sends to every connected device; returns how many there were.
    pub fn broadcast(&self, msg: Msg) -> u32 {
        let ids: Vec<_> = {
            let s = self.inner.state.lock();
            s.live.iter().filter(|(_, l)| l.active).map(|(id, _)| id.clone()).collect()
        };
        ids.iter().filter(|id| self.inner.send(id, msg.clone())).count() as u32
    }

    // What was copied

    /// A picture was copied here. The others are told, and get it when somebody pastes it there.
    pub fn copy(&self, kind: String, wide: u32, high: u32, picture: Vec<u8>, glimpse: Vec<u8>) -> u32 {
        self.copy_from(kind, wide, high, picture, glimpse, String::new())
    }

    /// The picture that was copied on `peer`, see [`Msg::Copied`]. Waits for it, for `patience`
    /// milliseconds at most.
    pub fn copied(&self, peer: String, name: Vec<u8>, patience: u32) -> Result<Vec<u8>, WunooError> {
        let limit = Duration::from_millis(patience.into());
        let p = self.inner.runtime.block_on(async { timeout(limit, self.inner.fetch_copied(&peer, &name, true)).await });
        Ok(p.context("it takes too long")??)
    }

    // Pairing

    /// A fresh `wunoo://pair` link to show as a QR code. Replaces the previous one.
    pub fn create_pair_link(&self) -> String {
        let link = OpenLink::new();
        let mut s = self.inner.state.lock();
        let mut addrs: Vec<SocketAddr> =
            net::local_addrs().into_iter().take(6).map(|ip| (ip, self.inner.port).into()).collect();
        // For port forwards, VPNs and emulators.
        if let Ok(extra) = std::env::var("WUNOO_EXTRA_ADDRS") {
            addrs.extend(extra.split(',').filter_map(net::parse_addr));
        }
        let uri = PairLink {
            id: self.inner.id.clone(),
            name: s.name.clone(),
            secret: link.secret.clone(),
            addrs,
        }
        .to_uri();
        let secret = link.secret.clone();
        s.link = Some(link);
        drop(s);
        self.handle.spawn(self.inner.clone().greet_nearby(secret));
        uri
    }

    /// Stops accepting the link on screen.
    pub fn close_pair_link(&self) {
        self.inner.state.lock().link = None;
    }

    /// Pairs using a scanned or pasted link.
    pub fn pair_with_link(&self, link: String) -> Result<(), WunooError> {
        let l = PairLink::parse(&link)?;
        if l.id == self.inner.id {
            return Err(anyhow!("that is this device's own code").into());
        }
        let inner = self.inner.clone();
        self.handle.spawn(async move {
            let mut addrs = l.addrs.clone();
            if let Some(f) = inner.state.lock().nearby.get(&l.id) {
                addrs.extend(f.addrs.iter().copied());
            }
            if let Err(e) = inner.pair_by_secret(&l, addrs).await {
                inner.pair_failed(&l.id, &l.name, &e);
            }
        });
        Ok(())
    }

    /// Pairs with a nearby device by comparing a code.
    pub fn pair(&self, peer: String) {
        let inner = self.inner.clone();
        self.handle.spawn(async move {
            let found = inner.state.lock().nearby.get(&peer).cloned();
            let (name, addrs) = found.map(|f| (f.name, f.addrs)).unwrap_or_default();
            if let Err(e) = inner.pair_by_code(Some(peer.clone()), addrs).await {
                inner.pair_failed(&peer, &name, &e);
            }
        });
    }

    /// Same, for a device that discovery cannot see.
    pub fn pair_address(&self, address: String) -> Result<(), WunooError> {
        let addr = net::parse_addr(&address)
            .context("enter an address like 192.168.1.20 or 192.168.1.20:47474")?;
        let inner = self.inner.clone();
        self.handle.spawn(async move {
            if let Err(e) = inner.pair_by_code(None, vec![addr]).await {
                inner.pair_failed("", &addr.to_string(), &e);
            }
        });
        Ok(())
    }

    /// The user's verdict on the code from `Event::PairCode`.
    pub fn pair_confirm(&self, peer: String, matches: bool) {
        self.inner.confirm_code(&peer, matches);
    }

    /// Removes a device from the group: here, and on every other device in it.
    pub fn unpair(&self, peer: String) {
        self.inner.send(&peer, Msg::Unpair);
        self.inner.remove(&peer);
        let live = self.inner.state.lock().live.get(&peer).map(|l| (l.seq, l.conn.clone()));
        if let Some((_, conn)) = live {
            self.handle.spawn(async move {
                // Let the goodbye out first.
                tokio::time::sleep(Duration::from_millis(250)).await;
                conn.close(0u32.into(), b"unpaired");
            });
        }
    }

    // Connectivity

    /// Call when the device joins another network or wakes up: every address may
    /// have changed, so waiting for timeouts would only delay reconnecting.
    pub fn network_changed(&self) {
        let conns: Vec<_> = {
            let mut s = self.inner.state.lock();
            s.nearby.clear();
            s.live.values().filter(|l| !l.pipe).map(|l| l.conn.clone()).collect()
        };
        for c in conns {
            c.close(0u32.into(), b"network changed");
        }
        self.inner.board.elsewhere();
        self.inner.in_vain.lock().clear();
        self.inner.knob.notify_one();
        self.inner.bell.notify_one();
        let inner = self.inner.clone();
        self.handle.spawn_blocking(move || inner.restart_discovery());
        self.reconnect();
        let inner = self.inner.clone();
        self.handle.spawn(async move {
            // It may take a moment until this device has got its new address.
            for after in [0, 4] {
                tokio::time::sleep(Duration::from_secs(after)).await;
                inner.say_where(None);
            }
        });
    }

    /// Call when this device has got or lost an address. Unlike after [`Self::network_changed`],
    /// only what went through one that is gone has ended.
    pub fn addresses_changed(&self) {
        let Ok(all) = if_addrs::get_if_addrs() else { return };
        let gone = |ip: IpAddr| !all.iter().any(|i| i.ip() == ip);
        let conns: Vec<_> = {
            let s = self.inner.state.lock();
            s.live.values().filter(|l| !l.pipe && l.from.is_some_and(gone)).map(|l| l.conn.clone()).collect()
        };
        tracing::debug!("this device has got other addresses, and {} links were lost", conns.len());
        for c in conns {
            c.close(0u32.into(), b"network changed");
        }
        *self.inner.unsettled.lock() = Instant::now() + UNSETTLED;
        self.reconnect();
        self.inner.say_where(None);
    }

    /// For systems that look around on the network themselves and let no app do so, as iOS: that device
    /// is there. All it takes is in what it says of itself at `_wunoo._udp`. Without
    /// [`NodeConfig::discovery`].
    pub fn found(&self, id: String, name: String, kind: String, addrs: Vec<String>) {
        if id == self.inner.id || validate_id(&id).is_err() {
            return;
        }
        let addrs: Vec<SocketAddr> = addrs.iter().filter_map(|a| a.parse().ok()).take(MAX_ADDRS).collect();
        if !addrs.is_empty() {
            self.inner.on_found(Found { id, name, kind: discovery::parse_kind(&kind), addrs });
        }
    }

    /// It has said goodbye there. `label`: the beginning of its id, as it is called there.
    pub fn lost(&self, label: String) {
        self.inner.on_lost(&label);
    }

    /// Whether the devices find each other when one of them is not at home. A computer asks the router for a way
    /// in then, and tells the others where that is. A device on battery only goes to where others have one.
    /// Off until this is called.
    pub fn set_away(&self, on: bool) {
        if self.inner.away.swap(on, Relaxed) != on {
            self.inner.gate.shut.store(on, Relaxed);
            self.inner.knob.notify_one();
            self.inner.bell.notify_one();
            self.reconnect();
        }
    }

    /// Whether there is a way in. [`Event::Door`] tells when that changes.
    pub fn door(&self) -> Door {
        self.inner.door.lock().clone()
    }

    /// Try to reach every offline paired device now.
    pub fn reconnect(&self) {
        // Somebody has just looked at it, or it is another network. Then it is worth another try.
        self.inner.in_vain.lock().retain(|_, (_, when)| when.elapsed() < Duration::from_secs(2 * 60));
        let mut s = self.inner.state.lock();
        for r in s.redial.values_mut() {
            r.attempts = 0;
            r.next = Instant::now();
        }
        drop(s);
        self.inner.wake.notify_one();
    }

    // Transfers

    /// Sends files and returns the transfer id. If the device is offline the
    /// transfer waits for it.
    pub fn send_files(&self, peer: String, files: Vec<FileSource>) -> Result<String, WunooError> {
        Ok(self.inner.send_files(peer, files, false)?)
    }

    /// New photos for a device that keeps them, see [`Msg::PhotosKeep`]. It has a folder for them,
    /// and leaves out what is there already.
    pub fn send_photos(&self, peer: String, files: Vec<FileSource>) -> Result<String, WunooError> {
        Ok(self.inner.send_files(peer, files, true)?)
    }

    /// Applies to files that finish from now on.
    pub fn set_download_dir(&self, dir: String) {
        *self.inner.download_dir.lock() = dir.into();
    }

    pub fn cancel_transfer(&self, id: String) {
        self.inner.cancel_transfer(&id);
    }

    pub fn shutdown(&self) {
        let Some(rt) = self.rt.lock().take() else { return };
        // Before any link ends for another reason.
        self.inner.endpoint.close(0u32.into(), b"bye");
        self.inner.stop.cancel();
        self.inner.discovery.lock().take();
        let e = self.inner.endpoint.clone();
        let open = self.inner.opened.lock().take();
        // Must not run on a runtime thread, where blocking is not allowed.
        let _ = std::thread::spawn(move || {
            rt.block_on(async {
                let shuts = async {
                    if let Some(o) = open {
                        let _ = timeout(Duration::from_millis(1500), door::close(&o)).await;
                    }
                };
                let _ = tokio::join!(timeout(Duration::from_millis(500), e.wait_idle()), shuts);
            });
            // Whoever starts again right away must not meet somebody who still writes to a file or moves it.
            rt.shutdown_timeout(Duration::from_secs(2));
        })
        .join();
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl Node {
    fn start_inner(cfg: NodeConfig, sink: Arc<dyn EventSink>) -> Result<Arc<Self>> {
        let data = PathBuf::from(&cfg.data_dir);
        let identity = Identity::load_or_create(&data)?;
        let store = Store::load(data.join("peers.json")).context("reading paired devices")?;
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(if cfg.on_battery { 2 } else { 4 })
            .thread_name("wunoo-net")
            .enable_all()
            .build()?;
        let handle = rt.handle().clone();

        let socket = net::bind(if cfg.port == 0 { net::DEFAULT_PORT } else { cfg.port })?;
        let port = socket.local_addr()?.port();
        let (endpoint, gate) = {
            let _g = rt.enter();
            let (gate, config) = Gate::before(socket)?;
            let server = tls::server_config(&identity, !cfg.on_battery)?;
            (quinn::Endpoint::new_with_abstract_socket(config, Some(server), gate.clone(), Arc::new(quinn::TokioRuntime))?, gate)
        };
        let board = Arc::new(Board::new(gate.clone(), data.join("board.json")));
        let now = Instant::now();
        let redial = store
            .peers
            .keys()
            .map(|id| (id.clone(), Redial { attempts: 0, next: now, busy: false }))
            .collect();
        let inner = Arc::new(Inner {
            id: identity.id.clone(),
            identity,
            endpoint,
            port,
            sink,
            state: Mutex::new(State {
                store,
                nearby: HashMap::new(),
                live: HashMap::new(),
                redial,
                left: HashMap::new(),
                begun: now,
                link: None,
                name: cfg.name.clone(),
            }),
            runtime: handle.clone(),
            transfers: Mutex::default(),
            telling: Mutex::default(),
            camera: cfg.camera.into(),
            screens: Default::default(),
            came: Notify::new(),
            awaited: Mutex::default(),
            ears: Default::default(),
            choirs: Default::default(),
            pictures: Default::default(),
            download_dir: Mutex::new(PathBuf::from(&cfg.download_dir)),
            photo_dirs: Mutex::default(),
            shared: Mutex::new(None),
            copies: Copies::default(),
            done: Arc::new(Done::new(PathBuf::from(&cfg.data_dir).join("parts"))),
            wake: Notify::new(),
            seq: AtomicU64::new(0),
            discovery: Mutex::new(None),
            unsettled: Mutex::new(Instant::now() + UNSETTLED),
            pipes: Mutex::default(),
            away: AtomicBool::new(false),
            door: Mutex::new(Door::Off),
            gate,
            opened: Mutex::default(),
            knob: Notify::new(),
            board,
            bell: Notify::new(),
            in_vain: Mutex::default(),
            #[cfg(test)]
            ways: Mutex::default(),
            stop: CancellationToken::new(),
            cfg,
        });
        let weak = Arc::downgrade(&inner);
        inner.gate.lets_in(move |from, knock| {
            let Some(me) = weak.upgrade() else { return false };
            !me.comes_from_outside(from) || knock.is_some_and(|k| me.who_knocks(k).is_some())
        });
        inner.clean_stale_partials();
        inner.load_queue();
        handle.spawn(inner.clone().accept_loop());
        handle.spawn(inner.clone().redial_loop());
        handle.spawn(inner.clone().door_loop());
        handle.spawn(inner.clone().board_loop());
        let i = inner.clone();
        handle.spawn_blocking(move || i.restart_discovery());
        tracing::info!(id = %inner.id, port, "node started");
        Ok(Arc::new(Self { inner, rt: Mutex::new(Some(rt)), handle }))
    }

    pub fn runtime(&self) -> &tokio::runtime::Handle {
        &self.handle
    }
}

impl Inner {
    pub(crate) fn emit(&self, e: Event) {
        self.sink.on_event(e);
    }

    pub(crate) fn is_paired(&self, id: &str) -> bool {
        self.state.lock().store.peers.contains_key(id)
    }

    fn emit_peers(&self) {
        self.emit(Event::Peers { peers: self.peers() });
    }

    fn peers(&self) -> Vec<Peer> {
        let s = self.state.lock();
        let mut v: Vec<Peer> = s
            .store
            .peers
            .iter()
            .map(|(id, t)| {
                let live = s.live.get(id).filter(|l| l.active);
                Peer {
                    id: id.clone(),
                    name: t.name.clone(),
                    kind: t.kind,
                    os: t.os.clone(),
                    status: if live.is_some() { PeerStatus::Connected } else { PeerStatus::Offline },
                    battery: live.and_then(|l| l.battery).map(|b| b.0),
                    charging: live.and_then(|l| l.battery).is_some_and(|b| b.1),
                    signal: live.and_then(|l| l.signal.clone()),
                    camera: live.is_some_and(|l| l.camera),
                    microphone: live.is_some_and(|l| l.microphone),
                    along: live.is_some_and(|l| l.along),
                    bluetooth: live.is_some_and(|l| l.pipe),
                    outside: live.is_some_and(|l| l.outside),
                }
            })
            .collect();
        v.extend(s.nearby.values().filter(|f| !s.store.peers.contains_key(&f.id)).map(|f| Peer {
            id: f.id.clone(),
            name: f.name.clone(),
            kind: f.kind,
            os: String::new(),
            status: PeerStatus::Nearby,
            battery: None,
            charging: false,
            signal: None,
            camera: false,
            microphone: false,
            along: false,
            bluetooth: false,
            outside: false,
        }));
        let rank = |p: &Peer| match p.status {
            PeerStatus::Connected => 0,
            PeerStatus::Offline => 1,
            PeerStatus::Nearby => 2,
        };
        v.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name)));
        v
    }

    pub(crate) fn send(&self, peer: &str, mut msg: Msg) -> bool {
        if self.state.lock().live.get(peer).is_some_and(|l| l.active && l.names) {
            self.pictures.name_them(&mut msg);
        }
        let s = self.state.lock();
        let Some(l) = s.live.get(peer).filter(|l| l.active) else { return false };
        if msg.is_ephemeral()
            && let Ok(b) = encode(&msg)
        {
            return l.conn.send_datagram(b.into()).is_ok();
        }
        l.tx.send(msg).is_ok()
    }

    pub(crate) fn connection(&self, peer: &str) -> Option<quinn::Connection> {
        self.state.lock().live.get(peer).filter(|l| l.active).map(|l| l.conn.clone())
    }

    /// The link to that device, if it is another one than `old`.
    pub(crate) fn other_way(&self, peer: &str, old: &quinn::Connection) -> Option<quinn::Connection> {
        self.connection(peer).filter(|c| c.stable_id() != old.stable_id() && c.close_reason().is_none())
    }

    /// Waits until there is one. `None` if there will be none: that device was removed.
    pub(crate) async fn another_way(&self, peer: &str, old: &quinn::Connection) -> Option<quinn::Connection> {
        struct Awaits<'a>(&'a Inner, &'a str);
        impl Drop for Awaits<'_> {
            fn drop(&mut self) {
                let mut all = self.0.awaited.lock();
                if let Some(i) = all.iter().position(|p| p == self.1) {
                    all.swap_remove(i);
                }
            }
        }
        self.awaited.lock().push(peer.into());
        let _awaits = Awaits(self, peer);
        loop {
            let came = self.came.notified();
            if !self.is_paired(peer) {
                return None;
            }
            if let Some(c) = self.other_way(peer, old) {
                return Some(c);
            }
            came.await;
        }
    }

    /// Since when nothing leads to that device, if it is not there.
    pub(crate) fn away_since(&self, peer: &str) -> Option<Instant> {
        let s = self.state.lock();
        let here = s.live.get(peer).is_some_and(|l| l.active);
        (!here).then(|| s.left.get(peer).copied().unwrap_or(s.begun))
    }

    fn restart_discovery(self: &Arc<Self>) {
        let mut slot = self.discovery.lock();
        slot.take();
        if !self.cfg.discovery || self.stop.is_cancelled() {
            return;
        }
        let name = self.state.lock().name.clone();
        let (a, b) = (Arc::downgrade(self), Arc::downgrade(self));
        let started = Discovery::start(
            &self.id,
            &name,
            self.cfg.kind,
            self.port,
            move |f| {
                if let Some(i) = a.upgrade() {
                    i.on_found(f)
                }
            },
            move |label| {
                if let Some(i) = b.upgrade() {
                    i.on_lost(&label)
                }
            },
        );
        match started {
            Ok(d) => *slot = Some(d),
            Err(e) => tracing::warn!("discovery unavailable: {e:#}"),
        }
    }

    fn on_found(&self, f: Found) {
        let id = f.id.clone();
        {
            let mut s = self.state.lock();
            s.nearby.insert(id.clone(), f);
            // Or it is only there by something slower.
            let wanted = s.live.get(&id).is_none_or(|l| l.pipe || l.outside);
            if wanted && let Some(r) = s.redial.get_mut(&id) {
                r.attempts = 0;
                r.next = Instant::now();
            }
        }
        self.wake.notify_one();
        self.emit_peers();
    }

    fn on_lost(&self, label: &str) {
        if !label.is_empty() {
            self.state.lock().nearby.retain(|id, _| !id.starts_with(label));
            self.emit_peers();
        }
    }

    // Connections

    async fn accept_loop(self: Arc<Self>) {
        while let Some(incoming) = self.endpoint.accept().await {
            let me = self.clone();
            // Only from outside everybody is a stranger. Whoever does not know the secret hears nothing at all.
            let guest = if self.away.load(Relaxed) && self.comes_from_outside(incoming.remote_address()) {
                match self.who_knocks(&incoming.orig_dst_cid()) {
                    Some(id) => Some(id),
                    None => {
                        incoming.ignore();
                        continue;
                    }
                }
            } else {
                None
            };
            tokio::spawn(async move {
                let r = async {
                    let Some(guest) = guest else {
                        let conn = timeout(HANDSHAKE, incoming).await??;
                        return me.clone().establish(conn, false, false, false).await;
                    };
                    let config = tls::far_server_config(&me.identity, !me.cfg.on_battery)?;
                    let conn = timeout(FAR_HANDSHAKE, incoming.accept_with(Arc::new(config))?).await??;
                    if tls::peer_id(&conn)? != guest {
                        conn.close(0u32.into(), b"");
                        bail!("it came with the secret of another device");
                    }
                    me.clone().establish(conn, false, false, true).await
                };
                if let Err(e) = r.await {
                    tracing::debug!("incoming connection dropped: {e:#}");
                }
            });
        }
    }

    async fn redial_loop(self: Arc<Self>) {
        while !self.stop.is_cancelled() {
            let now = Instant::now();
            let mut soonest = now + Duration::from_secs(300);
            let mut due = vec![];
            // Somebody has just gone, or this device is on its own yet.
            let mut eager = false;
            {
                let awaited = self.awaited.lock().clone();
                let mut s = self.state.lock();
                let State { store, nearby, live, redial, .. } = &mut *s;
                eager |= redial.is_empty();
                for (id, r) in redial.iter_mut() {
                    // One that is near has a better way.
                    let detour = |l: &Live| l.outside && nearby.contains_key(id);
                    let there = live.get(id).is_some_and(|l| l.active && !l.pipe && !detour(l));
                    eager |= !there && r.attempts <= HOPEFUL;
                    if r.busy || there {
                        continue;
                    }
                    if r.next > now {
                        soonest = soonest.min(r.next);
                        continue;
                    }
                    let mut addrs = nearby.get(id).map(|f| f.addrs.clone()).unwrap_or_default();
                    for a in store.peers.get(id).map(|p| p.addrs.as_slice()).unwrap_or_default() {
                        if !addrs.contains(a) {
                            addrs.push(*a);
                        }
                    }
                    let far = store.peers.get(id).and_then(|p| p.outside.clone());
                    let far = far.filter(|_| self.away.load(Relaxed) && !live.get(id).is_some_and(|l| l.active && l.outside));
                    r.attempts += 1;
                    let cap = if awaited.contains(id) { 4 } else if self.cfg.on_battery { 300 } else { 45 };
                    r.next = now + Duration::from_secs((1u64 << r.attempts.min(8)).min(cap));
                    soonest = soonest.min(r.next);
                    if !addrs.is_empty() || far.is_some() {
                        r.busy = true;
                        due.push((id.clone(), addrs, far));
                    }
                }
            }
            let unsettled = *self.unsettled.lock();
            if unsettled > now {
                eager = true;
                soonest = soonest.min(unsettled);
            }
            match self.discovery.try_lock() {
                Some(mut d) => {
                    if let Some(d) = &mut *d {
                        d.pace(eager);
                    }
                }
                // It is just starting anew.
                None => soonest = soonest.min(now + Duration::from_secs(2)),
            }
            for (id, addrs, far) in due {
                let me = self.clone();
                tokio::spawn(async move {
                    tracing::debug!(me = %&me.id[..8], peer = %&id[..8], "dialling {addrs:?}");
                    // Whoever is gone for good is not looked for there all the time.
                    let board = me.in_vain.lock().get(&id).is_none_or(|(n, when)| *n < 4 || when.elapsed() > Duration::from_secs(20 * 60));
                    let tries = far.is_some() && board;
                    if let Err(e) = me.dial_from_anywhere(id.clone(), addrs, far, board).await {
                        tracing::debug!(peer = %&id[..8], "dial failed: {e:#}");
                        if tries {
                            let mut v = me.in_vain.lock();
                            let n = v.get(&id).map_or(0, |(n, _)| *n);
                            v.insert(id.clone(), (n + 1, Instant::now()));
                        }
                    } else {
                        me.in_vain.lock().remove(&id);
                    }
                    if let Some(r) = me.state.lock().redial.get_mut(&id) {
                        r.busy = false;
                    }
                    me.wake.notify_one();
                });
            }
            tokio::select! {
                _ = tokio::time::sleep_until(soonest.into()) => {}
                _ = self.wake.notified() => {}
                _ = self.stop.cancelled() => {}
            }
        }
    }

    /// While a pairing link is shown, connects to the devices around, so that whichever
    /// scans it can use that connection. Most firewalls block incoming connections, and
    /// the device that shows the link is usually the computer that has one.
    async fn greet_nearby(self: Arc<Self>, secret: String) {
        loop {
            let around: Vec<Found> = {
                let s = self.state.lock();
                if !s.link.as_ref().is_some_and(|l| l.secret == secret && !l.expired()) {
                    return;
                }
                let new = |id: &DeviceId| !s.live.contains_key(id) && !s.store.peers.contains_key(id);
                s.nearby.values().filter(|f| new(&f.id)).cloned().collect()
            };
            for f in around {
                let me = self.clone();
                tokio::spawn(async move {
                    if let Err(e) = me.dial(Some(f.id.clone()), f.addrs, true).await {
                        tracing::debug!(peer = %&f.id[..8], "greeting failed: {e:#}");
                    }
                });
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(3)) => {}
                _ = self.stop.cancelled() => return,
            }
        }
    }

    /// Whether it is up to this side to keep a link to that device warm. Between two phones it
    /// is the one that dials.
    fn keeps_warm(&self, id: Option<&str>) -> bool {
        let s = self.state.lock();
        let kind = |id| s.nearby.get(id).map(|f| f.kind).or_else(|| s.store.peers.get(id).map(|p| p.kind));
        !self.cfg.on_battery || !matches!(id.and_then(kind), Some(DeviceKind::Laptop | DeviceKind::Desktop))
    }

    /// The same as [`Self::dial`], and a little later where `far` leads to: at home that would be a detour, if
    /// the router knows that way at all. `board`: whether it may take longer, see `meet.rs`.
    async fn dial_from_anywhere(self: &Arc<Self>, id: DeviceId, addrs: Vec<SocketAddr>, far: Option<Outside>, board: bool) -> Result<DeviceId> {
        let Some(far) = far else { return self.dial(Some(id), addrs, false).await };
        let wait = if addrs.is_empty() { Duration::ZERO } else { HEAD_START };
        let goes = async {
            tokio::time::sleep(wait).await;
            let secret = Secret::read(&far.secret).context("no secret")?;
            let straight = self.call(&id, far.addrs, &secret, FAR_HANDSHAKE);
            if !board {
                return self.clone().establish(straight.await?, true, false, true).await;
            }
            let meets = async {
                tokio::time::sleep(meet::PATIENCE).await;
                self.meet(&id, &secret).await
            };
            tokio::pin!(straight, meets);
            let conn = tokio::select! {
                r = &mut straight => match r { Ok(c) => c, Err(_) => meets.await? },
                r = &mut meets => match r { Ok(c) => c, Err(e) => straight.await.map_err(|_| e)? },
            };
            self.clone().establish(conn, true, false, true).await
        };
        let near = self.dial(Some(id.clone()), addrs, false);
        tokio::pin!(goes, near);
        tokio::select! {
            r = &mut near => if r.is_ok() { r } else { goes.await },
            r = &mut goes => if r.is_ok() { r } else { near.await },
        }
    }

    /// Races all addresses; the first to complete a handshake wins. `by_hand`: somebody wants to
    /// pair the two.
    async fn dial(self: &Arc<Self>, id: Option<DeviceId>, addrs: Vec<SocketAddr>, by_hand: bool) -> Result<DeviceId> {
        if addrs.is_empty() {
            bail!("no known address for this device");
        }
        let warm = self.keeps_warm(id.as_deref());
        let config = tls::client_config(&self.identity, id, warm)?;
        let mut attempts = JoinSet::new();
        for a in addrs {
            let connecting = self.endpoint.connect_with(config.clone(), a, "wunoo")?;
            attempts.spawn(async move {
                let r = async { anyhow::Ok(timeout(HANDSHAKE, connecting).await??) }.await;
                r.with_context(|| format!("at {a}"))
            });
        }
        let mut last = anyhow!("could not reach the device");
        while let Some(r) = attempts.join_next().await {
            match r? {
                Ok(conn) => return self.clone().establish(conn, true, by_hand, false).await,
                Err(e) => {
                    tracing::debug!("no answer {e:#}");
                    last = e;
                }
            }
        }
        Err(last.context(say!("Could not reach the device. Check that both are on the same network, and that no firewall blocks UDP port 47474")))
    }

    pub(crate) async fn through(self: Arc<Self>, stream: impl AsyncRead + AsyncWrite, to: Option<DeviceId>) -> Result<()> {
        let pipe = Pipe::new(self.port)?;
        let at = pipe.address()?;
        {
            let mut p = self.pipes.lock();
            if p.len() >= MAX_PIPES {
                bail!("too many links without a network");
            }
            p.insert(at.port());
        }
        let opened = Opened { inner: &self, port: at.port() };
        let used = async {
            if let Some(id) = to {
                if self.is_active(&id) {
                    return anyhow::Ok(());
                }
                self.dial(Some(id), vec![at], false).await?;
            }
            let since = Instant::now();
            let conn = loop {
                if let Some(c) = opened.conns().pop() {
                    break c;
                }
                if since.elapsed() > HANDSHAKE {
                    bail!("nobody came");
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            };
            // Nobody knows yet what it can carry, but it is not much.
            let _calm = Calm::on(&conn);
            tracing::debug!(peer = %&tls::peer_id(&conn)?[..8], "connected without a network");
            conn.closed().await;
            // The other side has to hear of that, too.
            tokio::time::sleep(Duration::from_millis(300)).await;
            Ok(())
        };
        tokio::select! {
            r = pipe.carry(stream) => r.map_err(Into::into),
            r = used => r,
            () = async {
                self.stop.cancelled().await;
                tokio::time::sleep(Duration::from_millis(300)).await;
            } => Ok(()),
        }
    }

    /// Somebody who is not in the network of this device. Some routers say that all who come in are themselves.
    fn comes_from_outside(&self, who: SocketAddr) -> bool {
        #[cfg(test)]
        if self.ways.lock().as_ref().is_some_and(|w| w.anywhere) {
            return true;
        }
        let ip = who.ip().to_canonical();
        let router = self.opened.lock().as_ref().and_then(WayIn::router);
        door::is_outside(ip) || Some(ip) == router.map(IpAddr::V4)
    }

    fn secret_for(&self, guest: &str) -> Secret {
        Secret::of(self.identity.private_key().secret_der(), guest)
    }

    fn who_knocks(&self, k: &[u8]) -> Option<DeviceId> {
        let all: Vec<DeviceId> = self.state.lock().store.peers.keys().cloned().collect();
        all.into_iter().find(|id| self.secret_for(id).is_knock(k))
    }

    /// Keeps a way in for as long as somebody wants it, and asks the router for it again in time.
    async fn door_loop(self: Arc<Self>) {
        let mut tries = 0;
        loop {
            let on = self.away.load(Relaxed) && !self.cfg.on_battery;
            let wait = if on {
                let before = self.opened.lock().clone();
                if matches!(*self.door.lock(), Door::Off) {
                    self.set_door(Door::Looking);
                }
                #[cfg(test)]
                let ways = self.ways.lock().clone().unwrap_or_else(Ways::usual);
                #[cfg(not(test))]
                let ways = Ways::usual();
                let got = door::open(&ways, self.port, door::outer_port(&self.id), before.as_ref()).await;
                // It was turned off meanwhile.
                if !self.away.load(Relaxed) {
                    *self.opened.lock() = got.ok().or(before);
                    continue;
                }
                match got {
                    Ok(o) => {
                        tries = 0;
                        let at = o.at.to_string();
                        *self.opened.lock() = Some(o);
                        self.set_door(Door::Open { at });
                        // A router may have got another address, or has started anew and knows nothing any more.
                        Duration::from_secs(20 * 60)
                    }
                    Err(why) => {
                        *self.opened.lock() = None;
                        self.set_door(if self.is_met() { Door::Meets } else { Door::Shut { why } });
                        tries += 1;
                        Duration::from_secs(60 * (1 << tries.min(5)))
                    }
                }
            } else {
                tries = 0;
                let open = self.opened.lock().take();
                if let Some(o) = open {
                    door::close(&o).await;
                }
                self.set_door(Door::Off);
                Duration::from_secs(24 * 60 * 60)
            };
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = self.knob.notified() => {
                    // A new network takes a moment.
                    if on && self.away.load(Relaxed) { tokio::time::sleep(Duration::from_secs(2)).await; }
                }
                _ = self.stop.cancelled() => return,
            }
        }
    }

    fn set_door(&self, new: Door) {
        {
            let mut d = self.door.lock();
            if *d == new {
                return;
            }
            tracing::info!("from outside: {new:?}");
            *d = new.clone();
        }
        if !matches!(new, Door::Looking) {
            self.say_outside(None);
        }
        self.bell.notify_one();
        self.emit(Event::Door { door: new });
    }

    /// To that device, or to all of them.
    fn say_outside(&self, to: Option<&str>) {
        if self.cfg.on_battery {
            return;
        }
        let mut addrs = vec![];
        if self.away.load(Relaxed) {
            addrs.extend(self.opened.lock().as_ref().map(|o| o.at.to_string()));
            // Many routers let these in, or can be told to. Then it does not matter who shares an address.
            addrs.extend(door::own_global().into_iter().map(|ip| SocketAddr::new(ip.into(), self.port).to_string()));
        }
        let s = self.state.lock();
        // Not before nobody else can send it: what is said last has to be how it is.
        let on = self.away.load(Relaxed);
        for (id, l) in s.live.iter().filter(|(id, l)| l.active && to.is_none_or(|t| t == *id)) {
            let secret = if on { self.secret_for(id).written() } else { String::new() };
            let _ = l.tx.send(Msg::Outside { addrs: addrs.clone(), secret });
        }
    }

    fn on_outside(&self, id: &str, addrs: &[String], secret: String) {
        #[cfg(test)]
        let any = self.ways.lock().is_some();
        #[cfg(not(test))]
        let any = false;
        let addrs: Vec<SocketAddr> = addrs.iter().filter_map(|a| a.parse().ok()).filter(|a: &SocketAddr| any || door::is_global(a.ip())).take(MAX_ADDRS).collect();
        // Without an address there is still the board.
        let new = Secret::read(&secret).is_some().then_some(Outside { addrs, secret });
        let mut s = self.state.lock();
        if let Some(p) = s.store.peers.get_mut(id)
            && p.outside != new
        {
            p.outside = new;
            s.store.save();
        }
    }

    /// To a device that no network leads to, or to all of them: maybe one does by now, and it does
    /// not know how to find this one there.
    fn say_where(&self, to: Option<&str>) {
        if !self.cfg.discovery {
            return;
        }
        let addrs: Vec<_> = net::local_addrs().into_iter().take(MAX_ADDRS).map(|ip| SocketAddr::new(ip, self.port).to_string()).collect();
        let s = self.state.lock();
        for (id, l) in &s.live {
            if l.active && l.pipe && to.is_none_or(|t| t == id) && !addrs.is_empty() {
                let _ = l.tx.send(Msg::Here { addrs: addrs.clone() });
            }
        }
    }

    fn on_where(&self, id: &str, addrs: &[String]) {
        let addrs: Vec<SocketAddr> = addrs.iter().filter_map(|a| a.parse().ok()).take(MAX_ADDRS).collect();
        let mut s = self.state.lock();
        let State { store, live, redial, .. } = &mut *s;
        // As long as there is something better, that knows best.
        if !live.get(id).is_some_and(|l| l.active && l.pipe) {
            return;
        }
        if let (Some(p), Some(r)) = (store.peers.get_mut(id), redial.get_mut(id)) {
            p.addrs.retain(|a| !addrs.contains(a));
            p.addrs.splice(0..0, addrs);
            p.addrs.truncate(MAX_ADDRS);
            r.attempts = 0;
            r.next = Instant::now();
        }
        drop(s);
        self.wake.notify_one();
    }

    /// Exchanges hellos and registers the session. Returns once it is usable.
    async fn establish(self: Arc<Self>, conn: quinn::Connection, dialed: bool, by_hand: bool, outside: bool) -> Result<DeviceId> {
        let id = tls::peer_id(&conn)?;
        if id == self.id {
            conn.close(0u32.into(), b"self");
            bail!("that is this device");
        }
        let (mut send, mut recv) = timeout(HANDSHAKE, async {
            if dialed { conn.open_bi().await } else { conn.accept_bi().await }
        })
        .await??;
        let (since, name) = {
            let s = self.state.lock();
            (s.store.peers.get(&id).map(|p| p.since), s.name.clone())
        };
        let trusted = since.is_some();
        if outside && !trusted {
            conn.close(0u32.into(), b"");
            bail!("nobody gets to know a new device through the internet");
        }
        // Over another connection, while this one began.
        let paired_since = |s: &State| s.store.peers.get(&id).is_some_and(|p| Some(p.since) != since);
        let lends = self.camera.load(Relaxed);
        let hello = Msg::Hello {
            name,
            kind: self.cfg.kind,
            os: self.cfg.os.clone(),
            version: PROTOCOL_VERSION,
            trusts_you: trusted,
            port: self.port,
            camera: lends,
            microphone: self.cfg.microphone,
            along: self.cfg.along,
            names: true,
            pairing: by_hand,
        };
        write_frame(&mut send, &hello).await?;
        let Msg::Hello { name, kind, os, trusts_you, port, camera, microphone, names, pairing, along, .. } =
            timeout(HANDSHAKE, read_frame(&mut recv)).await??
        else {
            bail!("peer did not say hello");
        };
        let name = display_name(&name);

        let forgotten = trusted && !trusts_you && !paired_since(&self.state.lock());
        if forgotten {
            // It was unpaired on the other side while we were away. Or nobody has told it of us yet,
            // but then it is no use to wait for that if somebody pairs the two right now.
            let unmet = !by_hand && !pairing && self.state.lock().store.peers.get(&id).is_some_and(|p| {
                p.introduced.is_some_and(|at| now_ms().saturating_sub(at) < UNMET_LIMIT.as_millis() as u64)
            });
            if unmet {
                conn.close(0u32.into(), b"later");
                bail!("not introduced to it yet");
            }
            self.forget(&id);
        }
        // Then it is like any other that is near: somebody may be about to pair them again.
        let trusted = trusted && !forgotten;
        let active;
        tracing::debug!(me = %&self.id[..8], peer = %&id[..8], dialed, trusted, trusts_you, "hello");

        let remote = conn.remote_address();
        let ip = remote.ip().to_canonical();
        let is_pipe = |port| self.pipes.lock().contains(&port);
        let pipe = ip.is_loopback() && is_pipe(remote.port());
        let from = conn.local_ip().map(|ip| ip.to_canonical()).or_else(|| net::own_address(remote));
        let callback = SocketAddr::new(ip, if dialed || port == 0 { remote.port() } else { port });

        let (tx, mut rx) = mpsc::unbounded_channel::<Msg>();
        let seq = self.seq.fetch_add(1, Relaxed);
        {
            let mut pairing = (None, false);
            let mut known = (None, None);
            let mut s = self.state.lock();
            if trusted && !s.store.peers.contains_key(&id) {
                conn.close(0u32.into(), b"unpaired");
                bail!("removed while it was connecting");
            }
            if pipe && !is_pipe(remote.port()) {
                bail!("the way there has just ended");
            }
            active = trusted || paired_since(&s);
            if let Some(old) = s.live.get_mut(&id)
                && old.conn.close_reason().is_none()
            {
                // Both ends apply the same rule, so they keep the same connection: the one
                // dialled by the smaller id. When one dials twice, it has most likely lost the
                // first one. But not if somebody pairs it just as it looks for the other by itself.
                let worth = |pipe, outside| if pipe { 0 } else if outside { 1 } else { 2 };
                let (is, was) = (worth(pipe, outside), worth(old.pipe, old.outside));
                let loses = if is != was {
                    // The network at home is better than the internet, and that better than anything else.
                    is < was
                } else if old.dialed != dialed {
                    dialed != (self.id < id)
                } else {
                    !active && mark(&conn) < mark(&old.conn)
                };
                if loses && old.since.elapsed() < SIMULTANEOUS {
                    // The other side may have used it before it heard of the other one.
                    tokio::spawn(self.clone().hear_out(id.clone(), conn, send, recv));
                    return Ok(id);
                }
                // They may be in the middle of pairing.
                pairing = (old.code.take(), old.awaiting_link);
                known = (old.battery, old.signal.take());
                // Taking it off the list ends its queue; its reader closes it once both
                // sides have heard everything. This is for one that no longer answers.
                let old = old.conn.clone();
                tokio::spawn(async move {
                    let _ = timeout(LAST_WORDS, old.closed()).await;
                    old.close(0u32.into(), b"replaced");
                });
            }
            if !active && s.live.values().filter(|l| !l.active).count() >= MAX_UNPAIRED {
                conn.close(0u32.into(), b"busy");
                bail!("too many unpaired connections");
            }
            s.live.insert(
                id.clone(),
                Live {
                    seq,
                    conn: conn.clone(),
                    tx,
                    dialed,
                    since: Instant::now(),
                    pipe,
                    outside,
                    from,
                    // From the start, for messages still arriving on the one it replaces.
                    active,
                    announced: false,
                    name,
                    kind,
                    os,
                    callback,
                    camera,
                    microphone,
                    along,
                    names,
                    battery: known.0,
                    signal: known.1,
                    code: pairing.0,
                    awaiting_link: pairing.1,
                },
            );
        }

        self.came.notify_waiters();
        // It may have changed while the two said hello.
        let now = self.camera.load(Relaxed);
        if now != lends {
            self.send_unpaired(&id, Msg::Lends { camera: now });
        }

        let writer = tokio::spawn(async move {
            while let Some(m) = rx.recv().await {
                if let Err(e) = write_frame(&mut send, &m).await {
                    tracing::debug!("control stream closed: {e:#}");
                    return;
                }
            }
            let _ = send.finish();
            let _ = send.stopped().await;
        });
        if active {
            self.activate(&id, false);
        }
        tokio::spawn(self.clone().read_loop(id.clone(), seq, conn.clone(), recv, writer));
        tokio::spawn(self.clone().stream_loop(id.clone(), conn.clone()));
        tokio::spawn(self.clone().pictures_loop(id.clone(), conn.clone()));
        tokio::spawn(self.datagram_loop(id.clone(), conn));
        Ok(id)
    }

    /// Handles what was said on a connection that lost to another one.
    async fn hear_out(
        self: Arc<Self>,
        id: DeviceId,
        conn: quinn::Connection,
        _send: quinn::SendStream,
        mut recv: quinn::RecvStream,
    ) {
        let _ = timeout(LAST_WORDS, async {
            // The app hears of the device first, then from it.
            while self.state.lock().live.get(&id).is_some_and(|l| l.active && !l.announced) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            while let Ok(f) = read_raw_frame(&mut recv).await {
                if let Ok(m) = decode::<Msg>(&f)
                    && let Some(m) = self.with_pictures(&id, m).await
                {
                    self.clone().handle(&id, m);
                }
            }
        })
        .await;
        conn.close(0u32.into(), b"duplicate");
    }

    /// There is a connection that can be used, which one that was just closed cannot.
    fn is_there(&self, id: &str) -> bool {
        self.state.lock().live.get(id).is_some_and(|l| l.conn.close_reason().is_none())
    }

    fn is_current(&self, id: &str, seq: u64) -> bool {
        self.state.lock().live.get(id).is_some_and(|l| l.seq == seq)
    }

    async fn read_loop(
        self: Arc<Self>,
        id: DeviceId,
        seq: u64,
        conn: quinn::Connection,
        mut recv: quinn::RecvStream,
        writer: tokio::task::JoinHandle<()>,
    ) {
        let deadline = tokio::time::sleep(UNPAIRED_LIMIT);
        tokio::pin!(deadline);
        let mut check_deadline = true;
        loop {
            // `read_raw_frame` is not cancel safe, so the timer ends the session
            // rather than resuming the read.
            let frame = {
                let read = read_raw_frame(&mut recv);
                tokio::pin!(read);
                loop {
                    tokio::select! {
                        r = &mut read => break r,
                        _ = &mut deadline, if check_deadline => {
                            check_deadline = false;
                            if !self.is_active(&id) {
                                break Err(anyhow!("not paired in time"));
                            }
                        }
                    }
                }
            };
            let msg = match frame.map(|f| decode::<Msg>(&f)) {
                Ok(Ok(m)) => m,
                Ok(Err(e)) => {
                    tracing::warn!("ignoring malformed message: {e:#}");
                    continue;
                }
                Err(e) => {
                    tracing::debug!(peer = %&id[..8], "session ended: {e:#}");
                    // It has moved to another connection, which we are about to see too.
                    if matches!(e.downcast_ref(), Some(quinn::ReadExactError::FinishedEarly(0))) {
                        let _ = timeout(Duration::from_secs(1), async {
                            while self.is_current(&id, seq) {
                                tokio::time::sleep(Duration::from_millis(5)).await;
                            }
                        })
                        .await;
                    }
                    break;
                }
            };
            if let Some(msg) = self.with_pictures(&id, msg).await {
                self.clone().handle(&id, msg);
            }
        }
        if !self.is_current(&id, seq) {
            let _ = timeout(LAST_WORDS, writer).await;
        }
        end(&conn, b"done");

        let (ended, was_active, pairing) = {
            let mut s = self.state.lock();
            if s.live.get(&id).is_some_and(|l| l.seq == seq) {
                let l = s.live.remove(&id).unwrap();
                s.left.insert(id.clone(), Instant::now());
                if let Some(r) = s.redial.get_mut(&id) {
                    r.attempts = 0;
                    r.next = Instant::now() + Duration::from_millis(500);
                }
                (true, l.active, (l.code.is_some() || l.awaiting_link).then_some(l.name))
            } else {
                (false, false, None)
            }
        };
        if let Some(name) = pairing.filter(|_| !was_active) {
            self.pair_failed(&id, &name, &anyhow!("the other device went away"));
        }
        if ended && was_active {
            self.pause_transfers(&id);
            self.end_screens_of(&id, false);
            self.pictures.forget(&id);
            self.emit(Event::Disconnected { peer: id });
            self.bell.notify_one();
            self.emit_peers();
            self.wake.notify_one();
        }
    }

    async fn stream_loop(self: Arc<Self>, id: DeviceId, conn: quinn::Connection) {
        while let Ok(stream) = conn.accept_uni().await {
            if self.is_active(&id) {
                let (me, id) = (self.clone(), id.clone());
                tokio::spawn(async move { me.receive_file(id, stream).await });
            }
        }
    }

    /// Those of a screen, and questions for others.
    async fn pictures_loop(self: Arc<Self>, id: DeviceId, conn: quinn::Connection) {
        while let Ok((send, mut recv)) = conn.accept_bi().await {
            if self.is_active(&id) {
                let (me, id, conn) = (self.clone(), id.clone(), conn.clone());
                tokio::spawn(async move {
                    let Ok(first) = read_raw_frame(&mut recv).await else { return };
                    if let Ok(ask) = decode(&first) {
                        me.hand_over(&conn, ask, send).await;
                    } else if let Ok(want) = decode(&first) {
                        me.show_there(want, send, recv).await;
                    } else {
                        me.receive_screen(id, conn, send, recv, &first).await;
                    }
                });
            }
        }
    }

    async fn datagram_loop(self: Arc<Self>, id: DeviceId, conn: quinn::Connection) {
        while let Ok(b) = conn.read_datagram().await {
            if let Ok(msg) = decode::<Msg>(&b)
                && msg.is_ephemeral()
                && self.is_active(&id)
            {
                match msg {
                    Msg::ScreenPointer { n, x, y, shape } => self.pointed(&id, n, (x, y), shape),
                    Msg::Sound { n, data, before, mic, at } => self.ears.heard(&id, mic, at, n, data, before),
                    Msg::TimeAsk { asked, spare } => {
                        self.send(&id, Msg::Time { asked, here: crate::screen::here(Instant::now()) as u64 });
                        self.choirs.asked(&id, spare);
                    }
                    Msg::Time { asked, here } => self.choirs.answered(&id, asked, here),
                    // It was only there to be confirmed.
                    Msg::Beat => {}
                    msg => self.emit(Event::Message { peer: id.clone(), msg }),
                }
            }
        }
    }

    pub(crate) fn is_active(&self, id: &str) -> bool {
        self.state.lock().live.get(id).is_some_and(|l| l.active)
    }

    /// Marks the session as belonging to a paired device and remembers it. Only `pairing`
    /// may add one: it could have been removed while it was connecting.
    fn activate(self: &Arc<Self>, id: &str, pairing: bool) {
        let mut new;
        {
            let mut s = self.state.lock();
            let State { store, live, redial, .. } = &mut *s;
            let Some(l) = live.get_mut(id) else { return };
            if !pairing && !store.peers.contains_key(id) {
                l.active = false;
                return;
            }
            new = store.peers.get(id).is_none_or(|p| p.introduced.is_some());
            l.active = true;
            l.code = None;
            l.awaiting_link = false;
            let known = store.peers.contains_key(id);
            // Pairing again undoes an earlier removal, on every device.
            let undone = if known { None } else { store.removed.remove(id) };
            let since = now_ms().max(undone.map_or(0, |at| at + 1));
            let p = store
                .peers
                .entry(id.to_string())
                .or_insert_with(|| TrustedPeer { since, ..Default::default() });
            let changed = p.name != l.name || p.os != l.os || p.kind != l.kind || p.introduced.is_some();
            p.introduced = None;
            p.name = l.name.clone();
            p.kind = l.kind;
            p.os = l.os.clone();
            // Where somebody is in the internet says nothing about the next time.
            let moved = !l.pipe && !l.outside && p.remember(l.callback);
            // Others may be looking for it where it used to be.
            new |= moved;
            if changed || moved || !known {
                store.save();
            }
            redial
                .entry(id.to_string())
                .or_insert(Redial { attempts: 0, next: Instant::now(), busy: false })
                .attempts = 0;
        }
        self.emit(Event::Connected { peer: id.to_string() });
        if let Some(l) = self.state.lock().live.get_mut(id) {
            l.announced = true;
        }
        self.emit_peers();
        self.say_where(Some(id));
        self.say_outside(Some(id));
        self.bell.notify_one();
        self.tell_shares(id);
        self.resume_transfers(id);
        if new { self.share_group() } else { self.introduce_to(id) }
    }

    // The group. Every member tells the others who belongs to it; the latest news about
    // a device wins, so it does not matter who hears what first.

    fn share_group(&self) {
        let ids: Vec<_> = {
            let s = self.state.lock();
            s.live.iter().filter(|(_, l)| l.active).map(|(id, _)| id.clone()).collect()
        };
        for id in ids {
            self.introduce_to(&id);
        }
    }

    fn introduce_to(&self, id: &str) {
        let s = self.state.lock();
        let Some(l) = s.live.get(id).filter(|l| l.active) else { return };
        // An address on this machine means something else on another one.
        let near = !l.pipe && l.conn.remote_address().ip().to_canonical().is_loopback();
        let members: Vec<_> = s
            .store
            .peers
            .iter()
            .filter(|(m, _)| *m != id)
            .take(MAX_GROUP)
            .map(|(m, p)| Member {
                id: m.clone(),
                name: p.name.clone(),
                kind: p.kind,
                os: p.os.clone(),
                addrs: p.addrs.iter().filter(|a| near || !a.ip().is_loopback()).map(|a| a.to_string()).collect(),
                since: p.since,
            })
            .collect();
        let removed: Vec<_> =
            s.store.removed.iter().map(|(id, at)| Removed { id: id.clone(), at: *at }).collect();
        if !members.is_empty() || !removed.is_empty() {
            let _ = l.tx.send(Msg::Group { members, removed });
        }
    }

    fn on_group(self: &Arc<Self>, from: &str, members: Vec<Member>, removed: Vec<Removed>) {
        // Clocks differ, but a date far ahead could never be undone.
        let latest = now_ms() + 24 * 3600 * 1000;
        let mut gone = vec![];
        let mut joined = vec![];
        let mut found = false;
        let through;
        {
            let mut s = self.state.lock();
            let State { store, redial, live, .. } = &mut *s;
            through = live.get(from).map(|l| l.name.clone()).unwrap_or_default();
            for r in removed.into_iter().take(MAX_REMOVED) {
                let at = r.at.min(latest);
                if r.id == self.id || validate_id(&r.id).is_err() || store.removed.get(&r.id).is_some_and(|t| *t >= at) {
                    continue;
                }
                match store.peers.get(&r.id) {
                    Some(p) if p.since > at => continue,
                    Some(_) => gone.push((r.id, at)),
                    // Remembered all the same, in case someone else introduces it later.
                    None if store.removed.len() < MAX_REMOVED => {
                        store.removed.insert(r.id, at);
                    }
                    None => {}
                }
            }
            for m in members {
                if m.id == self.id || validate_id(&m.id).is_err() || gone.iter().any(|g| g.0 == m.id) {
                    continue;
                }
                let since = m.since.min(latest);
                if store.removed.get(&m.id).is_some_and(|at| *at >= since) {
                    continue;
                }
                let addrs = m.addrs.iter().filter_map(|a| a.parse::<SocketAddr>().ok());
                if let Some(p) = store.peers.get_mut(&m.id) {
                    p.since = p.since.max(since);
                    if live.get(&m.id).is_some_and(|l| l.active && !l.pipe) {
                        continue;
                    }
                    let fresh: Vec<_> = addrs.filter(|a| !p.addrs.contains(a)).take(MAX_ADDRS).collect();
                    if !fresh.is_empty() {
                        p.addrs.splice(0..0, fresh);
                        p.addrs.truncate(MAX_ADDRS);
                        found = true;
                        if let Some(r) = redial.get_mut(&m.id) {
                            r.attempts = 0;
                            r.next = Instant::now();
                        }
                    }
                    continue;
                }
                if store.peers.len() >= MAX_GROUP {
                    tracing::warn!("too many devices in the group");
                    break;
                }
                let name = display_name(&m.name);
                store.removed.remove(&m.id);
                store.peers.insert(
                    m.id.clone(),
                    TrustedPeer {
                        name: name.clone(),
                        kind: m.kind,
                        os: m.os,
                        addrs: addrs.take(MAX_ADDRS).collect(),
                        since,
                        introduced: Some(now_ms()),
                        in_bluetooth: None,
                        outside: None,
                    },
                );
                redial.insert(m.id.clone(), Redial { attempts: 0, next: Instant::now(), busy: false });
                joined.push((m.id, name));
            }
            store.save();
        }
        let news = !gone.is_empty() || !joined.is_empty();
        tracing::debug!(me = %&self.id[..8], from = %&from[..8], "group: {} joined, {} left", joined.len(), gone.len());
        for (id, at) in gone {
            self.remove_at(&id, at);
        }
        for (peer, name) in joined {
            self.emit(Event::Joined { peer, name, through: through.clone() });
        }
        if news || found {
            self.wake.notify_one();
        }
        if news {
            self.emit_peers();
            self.share_group();
        }
    }

    fn remove(&self, id: &str) {
        self.remove_at(id, now_ms());
        self.share_group();
    }

    /// Forgets a device for good: nobody in the group can bring it back but by pairing.
    fn remove_at(&self, id: &str, at: u64) {
        {
            let mut s = self.state.lock();
            let since = s.store.peers.get(id).map_or(0, |p| p.since);
            s.store.removed.insert(id.to_string(), at.max(since));
            s.store.save();
        }
        self.forget(id);
        let conn = self.state.lock().live.get(id).map(|l| (l.conn.clone(), l.tx.clone()));
        if let Some((conn, tx)) = conn {
            let _ = tx.send(Msg::Unpair);
            tokio::runtime::Handle::try_current().ok().map(|h| {
                h.spawn(async move {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    conn.close(0u32.into(), b"unpaired");
                })
            });
        }
    }

    fn forget(&self, id: &str) {
        {
            let mut s = self.state.lock();
            if s.store.peers.remove(id).is_none() {
                return;
            }
            s.redial.remove(id);
            s.store.save();
            if let Some(l) = s.live.get_mut(id) {
                l.active = false;
            }
        }
        self.drop_transfers(id);
        self.end_screens_of(id, true);
        self.came.notify_waiters();
        self.pictures.forget(id);
        self.emit(Event::Disconnected { peer: id.to_string() });
        self.bell.notify_one();
        self.emit_peers();
    }

    fn handle(self: Arc<Self>, id: &str, msg: Msg) {
        if msg.is_pairing() {
            self.handle_pairing(id, msg);
            return;
        }
        if !self.is_active(id) {
            tracing::warn!(peer = %&id[..8], "ignoring message from a device that is not paired");
            return;
        }
        match msg {
            Msg::Hello { .. } | Msg::Beat | Msg::Unknown => {}
            Msg::Group { members, removed } => self.on_group(id, members, removed),
            Msg::Here { addrs } => self.on_where(id, &addrs),
            Msg::Outside { addrs, secret } => self.on_outside(id, &addrs, secret),
            Msg::InBluetooth { name, address } => {
                let new = InBluetooth { name: name.chars().take(250).collect(), address: address.chars().take(17).collect() };
                let mut s = self.state.lock();
                if let Some(p) = s.store.peers.get_mut(id)
                    && p.in_bluetooth.as_ref() != Some(&new)
                {
                    p.in_bluetooth = Some(new);
                    s.store.save();
                }
            }
            Msg::Unpair => {
                // We are no longer in its group, so none of its other devices know us.
                let (all, conns): (Vec<_>, Vec<_>) = {
                    let s = self.state.lock();
                    let conns = s.live.values().filter(|l| l.active).map(|l| l.conn.clone()).collect();
                    (s.store.peers.keys().cloned().collect(), conns)
                };
                for p in all {
                    self.forget(&p);
                }
                for c in conns {
                    c.close(0u32.into(), b"unpaired");
                }
            }
            Msg::Battery { percent, charging } => {
                if let Some(l) = self.state.lock().live.get_mut(id) {
                    l.battery = Some((percent.min(100), charging));
                }
                self.emit_peers();
            }
            Msg::Lends { camera } => {
                if let Some(l) = self.state.lock().live.get_mut(id) {
                    l.camera = camera;
                }
                self.emit_peers();
            }
            Msg::Signal { bars, kind } => {
                if let Some(l) = self.state.lock().live.get_mut(id) {
                    l.signal = (!kind.is_empty()).then(|| Signal { bars: bars.min(4), kind: kind.chars().take(12).collect() });
                }
                self.emit_peers();
            }
            Msg::TransferOffer { id: t, files, photos } => self.on_offer(id, t, files, photos),
            Msg::TransferAccept { id: t, files } => self.on_accept(id, &t, files),
            Msg::TransferCancel { id: t, reason } => self.on_cancel(id, &t, reason),
            Msg::TransferDone { id: t } => self.on_done(id, &t),
            msg => self.emit(Event::Message { peer: id.to_string(), msg }),
        }
    }

    // Pairing

    fn send_unpaired(&self, id: &str, msg: Msg) {
        if let Some(l) = self.state.lock().live.get(id) {
            let _ = l.tx.send(msg);
        }
    }

    fn pair_failed(&self, id: &str, name: &str, e: &anyhow::Error) {
        self.emit(Event::PairFinished {
            peer: id.into(),
            name: name.into(),
            ok: false,
            reason: e.to_string(),
        });
    }

    fn pair_succeeded(self: &Arc<Self>, id: &str) {
        let name = {
            let s = self.state.lock();
            s.live.get(id).map(|l| l.name.clone()).unwrap_or_default()
        };
        self.activate(id, true);
        self.emit(Event::PairFinished {
            peer: id.into(),
            name,
            ok: true,
            reason: String::new(),
        });
    }

    async fn pair_by_secret(self: &Arc<Self>, l: &PairLink, addrs: Vec<SocketAddr>) -> Result<()> {
        if !self.is_there(&l.id) {
            self.dial(Some(l.id.clone()), addrs, true).await?;
        }
        if self.is_active(&l.id) {
            self.pair_succeeded(&l.id);
            return Ok(());
        }
        if let Some(live) = self.state.lock().live.get_mut(&l.id) {
            live.awaiting_link = true;
        }
        self.send_unpaired(&l.id, Msg::PairSecret { secret: l.secret.clone() });
        Ok(())
    }

    async fn pair_by_code(
        self: &Arc<Self>,
        id: Option<DeviceId>,
        addrs: Vec<SocketAddr>,
    ) -> Result<()> {
        let connected = id.clone().filter(|id| self.is_there(id));
        let id = match connected {
            Some(id) => id,
            None => self.dial(id, addrs, true).await?,
        };
        validate_id(&id)?;
        if self.is_active(&id) {
            self.pair_succeeded(&id);
            return Ok(());
        }
        let (p, commit) = CodePairing::initiate();
        {
            let mut s = self.state.lock();
            s.live.get_mut(&id).context("the other device went away")?.code = Some(p);
        }
        self.send_unpaired(&id, Msg::PairStart { commit });
        Ok(())
    }

    fn handle_pairing(self: &Arc<Self>, id: &str, msg: Msg) {
        if self.is_active(id) {
            return;
        }
        if let Err(e) = self.pairing_step(id, msg) {
            let name = {
                let mut s = self.state.lock();
                let Some(l) = s.live.get_mut(id) else { return };
                l.code = None;
                l.awaiting_link = false;
                l.name.clone()
            };
            self.send_unpaired(id, Msg::PairConfirm { ok: false });
            self.pair_failed(id, &name, &e);
        }
    }

    fn pairing_step(self: &Arc<Self>, id: &str, msg: Msg) -> Result<()> {
        let mut show = None;
        let mut done = false;
        {
            let mut s = self.state.lock();
            let State { live, link, .. } = &mut *s;
            let busy = live.iter().any(|(other, l)| other != id && l.code.is_some());
            let l = live.get_mut(id).context("the other device went away")?;
            match msg {
                Msg::PairStart { commit } => {
                    if busy {
                        let _ = l.tx.send(Msg::PairConfirm { ok: false });
                        return Ok(());
                    }
                    if l.code.is_some() && *self.id < *id {
                        // Both started at once; ours goes ahead.
                        return Ok(());
                    }
                    let (p, nonce) = CodePairing::respond(commit);
                    l.code = Some(p);
                    let _ = l.tx.send(Msg::PairNonce { nonce });
                }
                Msg::PairNonce { nonce } => {
                    let p = l.code.as_mut().context("unexpected pairing message")?;
                    let reveal = p.on_nonce(&self.id, id, &nonce)?;
                    show = p.code.clone().map(|c| (l.name.clone(), c));
                    let _ = l.tx.send(Msg::PairReveal { nonce: reveal });
                }
                Msg::PairReveal { nonce } => {
                    let p = l.code.as_mut().context("unexpected pairing message")?;
                    p.on_reveal(&self.id, id, &nonce)?;
                    show = p.code.clone().map(|c| (l.name.clone(), c));
                }
                Msg::PairSecret { secret } => {
                    if !link.as_mut().is_some_and(|o| o.accepts(&secret)) {
                        bail!("the code has expired; show a new one and scan again");
                    }
                    *link = None;
                    let _ = l.tx.send(Msg::PairConfirm { ok: true });
                    done = true;
                }
                Msg::PairConfirm { ok } => {
                    if !ok {
                        let was = l.code.take().is_some() || std::mem::take(&mut l.awaiting_link);
                        let name = l.name.clone();
                        drop(s);
                        if was {
                            let e = anyhow!(say!("{} did not accept", name));
                            self.pair_failed(id, &name, &e);
                        }
                        return Ok(());
                    }
                    if std::mem::take(&mut l.awaiting_link) {
                        done = true;
                    } else {
                        let p = l.code.as_mut().context("unexpected pairing message")?;
                        p.peer_accepts = true;
                        done = p.complete();
                    }
                }
                _ => {}
            }
        }
        if let Some((name, code)) = show {
            self.emit(Event::PairCode { peer: id.into(), name, code });
        }
        if done {
            self.pair_succeeded(id);
        }
        Ok(())
    }

    fn confirm_code(self: &Arc<Self>, id: &str, matches: bool) {
        let done = {
            let mut s = self.state.lock();
            let Some(l) = s.live.get_mut(id) else { return };
            let Some(p) = l.code.as_mut().filter(|p| p.code.is_some()) else { return };
            p.i_accept = matches;
            let done = p.complete();
            let _ = l.tx.send(Msg::PairConfirm { ok: matches });
            if !matches {
                l.code = None;
            }
            done
        };
        if done {
            self.pair_succeeded(id);
        }
    }
}

/// Names come from other devices and end up in windows and notifications.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn display_name(raw: &str) -> String {
    let s: String = raw.chars().filter(|c| !c.is_control()).take(40).collect();
    let s = s.trim();
    if s.is_empty() { say!("Unnamed device") } else { s.into() }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::*;

    struct Deaf;
    impl EventSink for Deaf {
        fn on_event(&self, _: Event) {}
    }

    #[test]
    fn it_has_stopped_only_when_nothing_is_written_any_more() {
        let t = tempfile::tempdir().unwrap();
        let p = |s: &str| t.path().join(s).display().to_string();
        let node = Node::start(
            NodeConfig {
                data_dir: p("data"),
                download_dir: p("downloads"),
                name: "one".into(),
                kind: DeviceKind::Desktop,
                os: "test".into(),
                port: std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port(),
                discovery: false,
                on_battery: false,
                camera: false,
                microphone: false,
                along: false,
            },
            Arc::new(Deaf),
        )
        .unwrap();
        let (begun, written) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (b, w) = (begun.clone(), written.clone());
        node.handle.spawn_blocking(move || {
            b.store(true, Relaxed);
            std::thread::sleep(Duration::from_millis(900));
            w.store(true, Relaxed);
        });
        while !begun.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(1));
        }
        node.shutdown();
        assert!(written.load(Relaxed));
    }

    struct Tells(Mutex<std::sync::mpsc::Sender<Event>>);
    impl EventSink for Tells {
        fn on_event(&self, e: Event) {
            let _ = self.0.lock().send(e);
        }
    }

    struct Dev {
        node: Arc<Node>,
        hears: std::sync::mpsc::Receiver<Event>,
        _home: tempfile::TempDir,
    }

    impl Dev {
        fn new(name: &str, on_battery: bool) -> Self {
            let home = tempfile::tempdir().unwrap();
            let p = |s: &str| home.path().join(s).display().to_string();
            let (tx, hears) = std::sync::mpsc::channel();
            let cfg = NodeConfig {
                data_dir: p("data"), download_dir: p("downloads"), name: name.into(), os: "test".into(), discovery: false, on_battery,
                kind: if on_battery { DeviceKind::Phone } else { DeviceKind::Desktop },
                port: std::net::UdpSocket::bind("[::]:0").unwrap().local_addr().unwrap().port(),
                camera: false, microphone: false, along: false,
            };
            Self { node: Node::start(cfg, Arc::new(Tells(Mutex::new(tx)))).unwrap(), hears, _home: home }
        }

        fn hear<T>(&self, what: &str, is: impl Fn(&Event) -> Option<T>) -> T {
            let end = Instant::now() + Duration::from_secs(60);
            loop {
                let e = self.hears.recv_timeout(end.saturating_duration_since(Instant::now())).unwrap_or_else(|_| panic!("never heard: {what}"));
                if let Some(t) = is(&e) {
                    return t;
                }
            }
        }

        fn sees(&self, other: &Dev) -> Option<Peer> {
            self.node.peers().into_iter().find(|p| p.id == other.node.id())
        }

        fn until(&self, what: &str, is: impl Fn() -> bool) {
            let end = Instant::now() + Duration::from_secs(60);
            while !is() {
                assert!(Instant::now() < end, "never: {what}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        /// It is not at home any more. Where the two were leads nowhere now.
        fn leaves(&self, other: &Dev) {
            for (a, b) in [(self, other), (other, self)] {
                a.node.inner.state.lock().store.peers.get_mut(&b.node.id()).unwrap().addrs.clear();
            }
            let conn = self.node.inner.state.lock().live.get(&other.node.id()).map(|l| l.conn.clone());
            conn.inspect(|c| c.close(0u32.into(), b"left"));
        }
    }

    /// Two that are paired. The router of the first one is `router`, and nobody here is at home.
    fn apart(router: SocketAddr) -> (Dev, Dev) {
        let (home, phone) = (Dev::new("home", false), Dev::new("phone", true));
        let link = home.node.create_pair_link();
        phone.node.pair_with_link(format!("{link}&a=127.0.0.1:{}", home.node.port())).unwrap();
        for (a, b) in [(&home, &phone), (&phone, &home)] {
            a.hear("the other one is there", |e| matches!(e, Event::Connected { peer } if *peer == b.node.id()).then_some(()));
            let SocketAddr::V4(router) = router else { unreachable!() };
            *a.node.inner.ways.lock() = Some(Ways { routers: vec![router], all: (std::net::Ipv4Addr::LOCALHOST, 9).into(), anywhere: true });
        }
        (home, phone)
    }

    #[test]
    fn it_comes_home_from_anywhere_and_nobody_else_sees_the_door() {
        let router = door::tests::Router::pcp();
        let (home, phone) = apart(router.at);
        assert!(!phone.sees(&home).unwrap().outside);
        home.node.set_away(true);
        let at = home.hear("it is open", |e| if let Event::Door { door: Door::Open { at } } = e { Some(at.clone()) } else { None });
        assert_eq!((home.node.door(), router.open()), (Door::Open { at: at.clone() }, 1));
        // A router that lets another port through to this one is not what is tried here.
        assert_eq!(at, format!("127.0.0.1:{}", home.node.port()));
        let id = home.node.id();
        phone.until("it knows where that is", || phone.node.inner.state.lock().store.peers[&id].outside.is_some());

        // Somewhere else. As long as nobody has turned it on there, it does not go that way.
        phone.leaves(&home);
        std::thread::sleep(Duration::from_secs(3));
        assert_eq!(phone.sees(&home).unwrap().status, PeerStatus::Offline);
        phone.node.set_away(true);
        phone.until("it is at home again", || phone.sees(&home).unwrap().status == PeerStatus::Connected);
        assert!(phone.sees(&home).unwrap().outside);
        home.until("and is seen there", || home.sees(&phone).unwrap().outside);
        assert!(phone.node.send(id.clone(), Msg::Ring { on: true }));
        home.hear("what it says", |e| matches!(e, Event::Message { msg: Msg::Ring { on: true }, .. }).then_some(()));
        // Where it is now is no place to look for it later.
        assert!(phone.node.inner.state.lock().store.peers[&id].addrs.is_empty());

        // Strangers: one that tries every address, one with a secret that is none, and one that was paired with
        // another device. None of them gets a single word.
        let stranger = Dev::new("stranger", false);
        let inner = &stranger.node.inner;
        let plain = tls::client_config(&inner.identity, None, true).unwrap();
        let wrong = tls::far_client_config(&inner.identity, id.clone(), true, stranger.node.inner.secret_for(&phone.node.id())).unwrap();
        // And one that has found the secret of the phone, but not its key. That one sees that there is something.
        let stolen = Secret::read(&phone.node.inner.state.lock().store.peers[&id].outside.clone().unwrap().secret).unwrap();
        let stolen = tls::far_client_config(&inner.identity, id.clone(), true, stolen).unwrap();
        let knocks = |config| {
            stranger.node.handle.block_on(async {
                let c = inner.endpoint.connect_with(config, at.parse().unwrap(), "wunoo").unwrap();
                match timeout(Duration::from_secs(4), c).await {
                    Err(_) => "silence".to_owned(),
                    Ok(Err(e)) => format!("error {e}"),
                    Ok(Ok(conn)) => match timeout(Duration::from_secs(4), conn.closed()).await {
                        Ok(_) => "thrown out".into(),
                        Err(_) => "it is in".into(),
                    },
                }
            })
        };
        assert_eq!((knocks(plain).as_str(), knocks(wrong).as_str(), knocks(stolen).as_str()), ("silence", "silence", "thrown out"));
        assert!(home.sees(&stranger).is_none());
        // What QUIC would answer by itself: to another version, and to a link that is none.
        let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        s.set_read_timeout(Some(Duration::from_millis(700))).unwrap();
        for first in [&[0xca, 0x1a, 0x2a, 0x3a, 0x4a, 8][..], &[0x43], &[0xc3, 0, 0, 0, 1, 8]] {
            s.send_to(&[first, &[7; 1200]].concat(), &at).unwrap();
            assert!(s.recv(&mut [0; 2000]).is_err(), "it has answered {first:?}");
        }

        // The phone is given away. What it knows opens nothing any more, as soon as it is removed.
        home.node.unpair(phone.node.id());
        let secret = Secret::of(home.node.inner.identity.private_key().secret_der(), &phone.node.id());
        assert!(home.node.inner.who_knocks(&secret.knock()).is_none());

        home.node.set_away(false);
        home.hear("it is closed", |e| matches!(e, Event::Door { door: Door::Off }).then_some(()));
        assert_eq!(router.open(), 0);
    }

    #[test]
    fn it_finds_home_where_nobody_lets_anybody_in() {
        // No router answers, and so nobody at home knows an address to tell.
        let (home, phone) = apart("127.0.0.1:9".parse().unwrap());
        let all = crate::board::pretended::begin(&[std::net::Ipv4Addr::LOCALHOST], 40);
        home.node.inner.board.begin_at(all[..3].iter().map(ToString::to_string).collect());
        phone.node.inner.board.begin_at(all[20..23].iter().map(ToString::to_string).collect());
        phone.node.set_away(true);
        home.node.set_away(true);
        home.hear("it can be met", |e| matches!(e, Event::Door { door: Door::Meets }).then_some(()));
        let id = home.node.id();
        let of_home = || phone.node.inner.state.lock().store.peers[&id].outside.clone();
        phone.until("it knows the secret", || of_home().is_some());
        // Whatever it knew is worth nothing any more.
        phone.leaves(&home);
        phone.node.inner.state.lock().store.peers.get_mut(&id).unwrap().outside.as_mut().unwrap().addrs.clear();
        phone.until("it is at home again", || phone.sees(&home).is_some_and(|p| p.status == PeerStatus::Connected && p.outside));
        // Nobody who is removed can find or read anything.
        home.node.set_away(false);
        home.hear("it is off", |e| matches!(e, Event::Door { door: Door::Off }).then_some(()));
        phone.until("it has forgotten it", || of_home().is_none());
    }

    #[test]
    fn what_is_closed_is_not_looked_for_any_more() {
        let router = door::tests::Router::pcp();
        let (home, phone) = apart(router.at);
        phone.node.set_away(true);
        home.node.set_away(true);
        let id = home.node.id();
        let knows = || phone.node.inner.state.lock().store.peers[&id].outside.is_some();
        phone.until("it knows the way", knows);
        home.node.set_away(false);
        phone.until("it has forgotten it", || !knows());
        // And what was open is closed when Wunoo ends.
        home.node.set_away(true);
        phone.until("it knows the way again", knows);
        assert_eq!(router.open(), 1);
        home.node.shutdown();
        assert_eq!(router.open(), 0);
    }
}
