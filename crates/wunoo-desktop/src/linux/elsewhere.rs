//! What plays on other devices, offered to this desktop as if it played here. That puts
//! it in the sound menu and on the lock screen, and under the media keys.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

use anyhow::Result;
use tokio::sync::mpsc::UnboundedSender;
use wunoo_core::MediaAction;
use zbus::{
    Connection, connection, interface,
    object_server::{InterfaceRef, SignalEmitter},
    zvariant::{ObjectPath, Value},
};

use super::media::{OWN, PATH};
use crate::app::{Action, Input, LocalPlayer};

/// Something paused may be picked up again; something forgotten should not linger.
const LINGER: Duration = Duration::from_secs(600);

struct Slot {
    _conn: Connection,
    player: InterfaceRef<Remote>,
    last_played: Instant,
    art: Option<Vec<u8>>,
}

pub struct Elsewhere {
    tx: UnboundedSender<Input>,
    dir: PathBuf,
    slots: HashMap<String, Slot>,
}

/// A device, its name, and what it is about.
pub type Now<'a> = (&'a str, &'a str, Option<&'a LocalPlayer>);

impl Elsewhere {
    pub fn new(tx: UnboundedSender<Input>, dir: PathBuf) -> Self {
        let _ = std::fs::remove_dir_all(&dir);
        Self { tx, dir, slots: HashMap::new() }
    }

    pub async fn sync(&mut self, devices: &[Now<'_>]) {
        self.slots.retain(|id, slot| {
            let now = devices.iter().find(|d| d.0 == id).and_then(|d| d.2);
            now.is_some_and(|p| p.player.playing || slot.last_played.elapsed() < LINGER)
        });
        for (id, name, player) in devices {
            let Some(p) = player else { continue };
            if !self.slots.contains_key(*id) {
                if !p.player.playing {
                    continue;
                }
                match self.open(id, name, p).await {
                    Ok(slot) => {
                        self.slots.insert(id.to_string(), slot);
                    }
                    Err(e) => {
                        tracing::warn!("cannot show the player of {name}: {e:#}");
                        continue;
                    }
                }
            }
            if let Err(e) = self.refresh(id, name, p).await {
                tracing::debug!("player of {name} not refreshed: {e:#}");
            }
        }
    }

    async fn open(&self, id: &str, name: &str, p: &LocalPlayer) -> Result<Slot> {
        let short = id.get(..8).unwrap_or(id);
        let remote = Remote {
            tx: self.tx.clone(),
            device: id.into(),
            name: name.into(),
            now: p.clone(),
            art: None,
        };
        let conn = connection::Builder::session()?
            .name(format!("{OWN}{short}"))?
            .serve_at(PATH, Root { tx: self.tx.clone(), title: format!("{} on {name}", p.player.app) })?
            .serve_at(PATH, remote)?
            .build()
            .await?;
        let player = conn.object_server().interface::<_, Remote>(PATH).await?;
        Ok(Slot { _conn: conn, player, last_played: Instant::now(), art: None })
    }

    async fn refresh(&mut self, id: &str, name: &str, p: &LocalPlayer) -> Result<()> {
        let Some(slot) = self.slots.get_mut(id) else { return Ok(()) };
        if p.player.playing {
            slot.last_played = Instant::now();
        }
        let art_changed = slot.art != p.player.art;
        let mut iface = slot.player.get_mut().await;
        let before = std::mem::replace(&mut iface.now, p.clone());
        iface.name = name.into();
        if art_changed {
            slot.art = p.player.art.clone();
            // A new name each time: desktops remember pictures by their address.
            iface.art = slot.art.as_ref().and_then(|b| {
                let f = self.dir.join(format!("{}-{:x}.jpg", id.get(..8)?, fingerprint(b)));
                std::fs::create_dir_all(&self.dir).ok()?;
                std::fs::write(&f, b).ok()?;
                Some(format!("file://{}", f.display()))
            });
        }
        let to = slot.player.signal_emitter();
        let (a, b) = (&before.player, &p.player);
        if a.playing != b.playing {
            iface.playback_status_changed(to).await?;
        }
        if art_changed || (&a.title, &a.artist, &a.album, a.duration_ms) != (&b.title, &b.artist, &b.album, b.duration_ms) {
            iface.metadata_changed(to).await?;
        }
        if (a.can_next, a.can_previous, a.can_seek) != (b.can_next, b.can_previous, b.can_seek) {
            iface.can_go_next_changed(to).await?;
            iface.can_go_previous_changed(to).await?;
            iface.can_seek_changed(to).await?;
        }
        if a.speed != b.speed {
            iface.rate_changed(to).await?;
            iface.minimum_rate_changed(to).await?;
            iface.maximum_rate_changed(to).await?;
        }
        let jump = |p: &LocalPlayer| p.now().position_ms.unwrap_or(0) as i64;
        if (jump(&before) - jump(p)).abs() > 2000 {
            Remote::seeked(to, jump(p) * 1000).await?;
        }
        Ok(())
    }
}

fn fingerprint(b: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

struct Root {
    tx: UnboundedSender<Input>,
    title: String,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        let _ = self.tx.send(Input::Ui(Action::Show));
    }
    fn quit(&self) {}
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        &self.title
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        "wunoo"
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec![]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec![]
    }
}

struct Remote {
    tx: UnboundedSender<Input>,
    device: String,
    name: String,
    now: LocalPlayer,
    art: Option<String>,
}

impl Remote {
    fn act(&self, action: MediaAction) {
        let player = self.now.player.id.clone();
        let _ = self.tx.send(Input::Ui(Action::Media { on: Some(self.device.clone()), player, action }));
    }

    fn at(&self) -> i64 {
        self.now.now().position_ms.unwrap_or(0) as i64 * 1000
    }

    fn seek_to(&self, micros: i64) {
        self.act(MediaAction::Seek { position_ms: micros.max(0) as u64 / 1000 });
    }
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Remote {
    fn next(&self) {
        self.act(MediaAction::Next);
    }
    fn previous(&self) {
        self.act(MediaAction::Previous);
    }
    fn pause(&self) {
        self.act(MediaAction::Pause);
    }
    fn play_pause(&self) {
        self.act(MediaAction::PlayPause);
    }
    fn stop(&self) {
        self.act(MediaAction::Pause);
    }
    fn play(&self) {
        self.act(MediaAction::Play);
    }
    fn seek(&self, offset: i64) {
        self.seek_to(self.at().saturating_add(offset));
    }
    fn set_position(&self, _track: ObjectPath<'_>, position: i64) {
        self.seek_to(position);
    }
    fn open_uri(&self, _uri: String) {}

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        if self.now.player.playing { "Playing" } else { "Paused" }
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<&'static str, Value<'_>> {
        let p = &self.now.player;
        let id = ObjectPath::from_static_str_unchecked("/app/wunoo/track");
        let mut m = HashMap::from([
            ("mpris:trackid", Value::from(id)),
            ("xesam:title", Value::from(p.title.as_str())),
            ("xesam:artist", Value::from(vec![if p.artist.is_empty() { &p.app } else { &p.artist }.as_str()])),
            ("xesam:album", Value::from(format!("{} on {}", p.app, self.name))),
        ]);
        if let Some(d) = p.duration_ms {
            m.insert("mpris:length", Value::from(d as i64 * 1000));
        }
        if let Some(a) = &self.art {
            m.insert("mpris:artUrl", Value::from(a.as_str()));
        }
        m
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.at()
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        self.now.player.speed.map_or(1.0, f64::from)
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        self.rate().min(1.0)
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        self.rate().max(1.0)
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.now.player.can_next
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.now.player.can_previous
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.now.player.can_seek
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
    #[zbus(signal)]
    async fn seeked(to: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;
}
