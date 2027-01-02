//! What the app for HarmonyOS calls. Both sides speak JSON: the messages of the core have names for all
//! that is in them anyway, and so nothing has to be written twice when there is a new one. Pictures are
//! text in it, as in `data:` addresses.

use std::{io, ops::Deref, sync::Arc};

use anyhow::{Context, Result};
use data_encoding::BASE64;
use serde::{Deserialize, Serialize};
use serde_json::{Serializer, Value, json, ser::Formatter};
use wunoo_core::{
    handoff::{is_safe_to_open, link_at_position},
    DeviceKind, Event, EventSink, FileSource, Msg, Node, NodeConfig, Peer, PeerStatus, TransferState, TransferUpdate,
    Handoff,
};

#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
mod late;
#[cfg_attr(not(target_env = "ohos"), path = "no_media.rs")]
pub mod media;
#[cfg(target_env = "ohos")]
mod napi;
mod sight;

use sight::{Act, Sights};

/// Bytes as text, and not as a list of numbers, which would be four times as long.
struct Short;

impl Formatter for Short {
    fn write_byte_array<W: ?Sized + io::Write>(&mut self, to: &mut W, bytes: &[u8]) -> io::Result<()> {
        write!(to, "\"{}\"", BASE64.encode(bytes))
    }
}

fn written(it: &impl Serialize) -> Result<String> {
    let mut out = vec![];
    it.serialize(&mut Serializer::with_formatter(&mut out, Short))?;
    Ok(String::from_utf8(out)?)
}

fn peer(p: &Peer) -> Value {
    let status = match p.status {
        PeerStatus::Connected => "connected",
        PeerStatus::Offline => "offline",
        PeerStatus::Nearby => "nearby",
    };
    json!({
        "id": p.id, "name": p.name, "kind": p.kind, "os": p.os, "status": status, "battery": p.battery,
        "charging": p.charging, "camera": p.camera, "microphone": p.microphone, "bluetooth": p.bluetooth, "outside": p.outside,
    })
}

fn transfer(t: &TransferUpdate) -> Value {
    let state = match t.state {
        TransferState::Waiting => "waiting",
        TransferState::Active => "active",
        TransferState::Paused => "paused",
        TransferState::Done => "done",
        TransferState::Cancelled => "cancelled",
        TransferState::Failed => "failed",
    };
    json!({
        "e": "transfer", "id": t.id, "peer": t.peer, "outgoing": t.direction == wunoo_core::Direction::Outgoing, "state": state,
        "title": t.title, "count": t.file_count, "total": t.total_bytes, "done": t.done_bytes, "saved": t.saved, "error": t.error,
    })
}

/// `e` says what it is.
fn told(e: &Event) -> Result<String> {
    #[derive(Serialize)]
    struct Said<'a> {
        e: &'static str,
        peer: &'a str,
        msg: &'a Msg,
    }
    written(&match e {
        // Pictures are in here only, so it does not go through a `Value`, which knows no bytes.
        Event::Message { peer, msg } => return written(&Said { e: "message", peer, msg }),
        Event::Peers { peers } => json!({ "e": "peers", "peers": peers.iter().map(peer).collect::<Vec<_>>() }),
        Event::Connected { peer } => json!({ "e": "connected", "peer": peer }),
        Event::Disconnected { peer } => json!({ "e": "disconnected", "peer": peer }),
        Event::PairCode { peer, name, code } => json!({ "e": "pair_code", "peer": peer, "name": name, "code": code }),
        Event::PairFinished { peer, name, ok, reason } => json!({ "e": "pair_finished", "peer": peer, "name": name, "ok": ok, "reason": reason }),
        Event::Door { door } => json!({ "e": "door", "door": door }),
        Event::Joined { peer, name, through } => json!({ "e": "joined", "peer": peer, "name": name, "through": through }),
        Event::Transfer { update } => transfer(update),
    })
}

/// Hears of all that happens, in JSON and from threads of the core.
type Tell = Arc<dyn Fn(String) + Send + Sync>;

struct Sink(Tell);

impl EventSink for Sink {
    fn on_event(&self, event: Event) {
        if let Ok(s) = told(&event) {
            (self.0)(s);
        }
    }
}

#[derive(Deserialize)]
struct Config {
    data_dir: String,
    download_dir: String,
    name: String,
    kind: DeviceKind,
    os: String,
    #[serde(default)]
    port: u16,
}

/// The core, and what is looked at from here.
pub struct Core {
    node: Arc<Node>,
    tell: Tell,
    sights: Sights,
}

impl Deref for Core {
    type Target = Node;

    fn deref(&self) -> &Node {
        &self.node
    }
}

impl Core {
    pub fn end(&self) {
        self.sights.close_all(&self.node);
        self.node.shutdown();
    }
}

/// Starts the core. `on` hears of all that happens, from threads of the core.
pub fn start(config: &str, on: impl Fn(String) + Send + Sync + 'static) -> Result<Core> {
    let c: Config = serde_json::from_str(config).context("this is no configuration")?;
    let cfg = NodeConfig {
        data_dir: c.data_dir, download_dir: c.download_dir, name: c.name, kind: c.kind, os: c.os, port: c.port,
        discovery: true, on_battery: true, camera: false, microphone: false, along: true,
    };
    let tell: Tell = Arc::new(on);
    Ok(Core { node: Node::start(cfg, Arc::new(Sink(tell.clone())))?, tell, sights: Sights::default() })
}

#[derive(Deserialize)]
struct File {
    name: String,
    size: u64,
    /// Either is given: HarmonyOS lends what somebody has picked as an open file.
    path: Option<String>,
    fd: Option<i32>,
}

/// All that can be asked of it, by the name in `do`.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Ask {
    Id,
    /// All devices, as `peers` tells them. Nobody has to wait for that at the start.
    Peers,
    Link,
    CloseLink,
    /// A link, or an address on this network.
    PairWith { text: String },
    Pair { peer: String },
    Confirm { peer: String, matches: bool },
    Unpair { peer: String },
    Send { peer: String, msg: Msg },
    SendFiles { peer: String, files: Vec<File> },
    Cancel { id: String },
    SetName { name: String },
    /// What opens it at the right place, or `null` if nobody should open it.
    Open { item: Handoff },
    /// Another network, or the app is in front again.
    Awake,
    /// Whether it goes on through the internet where the others are not near.
    Away { on: bool },
    /// The screen of that device, or what its camera sees. `width` and `height` are the dots of this
    /// display. Answers whether it could be asked. What comes of it is told as `sight`.
    Look { peer: String, id: String, camera: bool, width: u32, height: u32 },
    /// Where to show it, by the number that HarmonyOS has for it. Nowhere for now if there is none.
    Surface { id: String, surface: Option<String> },
    /// Whether that device lets itself be used.
    Hands { id: String, on: bool },
    Act { id: String, act: Act },
    Hear { id: String, on: bool },
    /// Plays what that device does, together with all others. Answers whether it does. `sight` tells of
    /// its end, as with a screen, and `close` ends it.
    Along { peer: String, id: String },
    Close { id: String },
    /// What the card of something with this cover looks like: its colour, and that at its foot. `null` if the
    /// cover has none to lend.
    Card { art: String },
}

/// Both in one, as `#0a1b2c #0a1b2c`.
fn card(art: &str) -> Option<String> {
    let small = image::load_from_memory(&BASE64.decode(art.as_bytes()).ok()?).ok()?.thumbnail_exact(32, 32).to_rgb8();
    let (card, low) = wunoo_core::colours::card(wunoo_core::tint::of_cover(&small)?);
    Some(format!("#{card:06x} #{low:06x}"))
}

/// Does it, and answers in JSON: `null` where there is nothing to say.
pub fn ask(core: &Core, what: &str) -> Result<String> {
    let node = &core.node;
    let answer = match serde_json::from_str(what).context("nobody understands this")? {
        Ask::Id => json!(node.id()),
        Ask::Peers => json!(node.peers().iter().map(peer).collect::<Vec<_>>()),
        Ask::Link => json!(node.create_pair_link()),
        Ask::CloseLink => json!(node.close_pair_link()),
        Ask::PairWith { text } if text.trim().starts_with("wunoo:") => json!(node.pair_with_link(text.trim().to_owned())?),
        Ask::PairWith { text } => json!(node.pair_address(text.trim().to_owned())?),
        Ask::Pair { peer } => json!(node.pair(peer)),
        Ask::Confirm { peer, matches } => json!(node.pair_confirm(peer, matches)),
        Ask::Unpair { peer } => json!(node.unpair(peer)),
        Ask::Send { peer, msg } => json!(node.send(peer, msg)),
        Ask::SendFiles { peer, files } => {
            let files = files.into_iter().map(|f| FileSource { name: f.name, size: f.size, path: f.path, fd: f.fd }).collect();
            json!(node.send_files(peer, files)?)
        }
        Ask::Cancel { id } => json!(node.cancel_transfer(id)),
        Ask::SetName { name } => json!(node.set_name(name)),
        Ask::Open { item } => json!(is_safe_to_open(&item.url).then(|| link_at_position(&item))),
        Ask::Away { on } => json!(node.set_away(on)),
        Ask::Awake => {
            node.network_changed();
            json!(node.reconnect())
        }
        Ask::Look { peer, id, camera, width, height } => json!(core.sights.watch(node, &core.tell, peer, id, camera, (width, height))),
        Ask::Surface { id, surface } => {
            let surface = surface.map(|s| s.parse()).transpose().context("this is no surface")?;
            json!(core.sights.surface(node, &id, surface))
        }
        Ask::Hands { id, on } => json!(core.sights.hands(node, &id, on)),
        Ask::Act { id, act } => json!(core.sights.act(&id, act)),
        Ask::Hear { id, on } => json!(core.sights.hear(node, &id, on)?),
        Ask::Along { peer, id } => json!(core.sights.along(node, &core.tell, peer, id)),
        Ask::Close { id } => json!(core.sights.close(node, &id)),
        Ask::Card { art } => json!(card(&art)),
    };
    Ok(answer.to_string())
}
