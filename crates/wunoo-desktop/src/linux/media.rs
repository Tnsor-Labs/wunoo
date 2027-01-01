//! What is playing on this computer, through MPRIS. Event driven: nothing runs
//! while nothing changes.

use std::{collections::HashMap, time::Duration};

use anyhow::{Result, bail};
use futures_util::StreamExt;
use tokio::sync::mpsc::UnboundedSender;
use wunoo_core::{MediaAction, Player};
use zbus::{
    Connection, MatchRule, MessageStream, fdo,
    names::InterfaceName,
    zvariant::{ObjectPath, OwnedValue, Value},
};

use crate::app::{Input, LocalPlayer};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
/// What we publish ourselves, for players on other devices.
pub const OWN: &str = "org.mpris.MediaPlayer2.wunoo_";
/// These repeat players that are somewhere else, or already listed.
const MIRRORS: &[&str] = &[OWN, "org.mpris.MediaPlayer2.kdeconnect", "org.mpris.MediaPlayer2.playerctld"];
pub const PATH: &str = "/org/mpris/MediaPlayer2";
const IFACE: &str = "org.mpris.MediaPlayer2.Player";
const BROWSERS: &[&str] =
    &["chromium", "chrome", "edge", "brave", "vivaldi", "opera", "firefox", "zen", "librewolf"];

/// Browsers get their own handling: the extension knows more than MPRIS does.
pub fn is_browser(player_id: &str) -> bool {
    let name = player_id.trim_start_matches(PREFIX).to_lowercase();
    BROWSERS.iter().any(|b| name.starts_with(b))
}

pub async fn watch(tx: UnboundedSender<Input>) -> Result<()> {
    let conn = Connection::session().await?;
    let changes = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(PATH)?
        .build();
    let names = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .arg0ns("org.mpris.MediaPlayer2")?
        .build();
    let mut changes = MessageStream::for_match_rule(changes, &conn, None).await?;
    let mut names = MessageStream::for_match_rule(names, &conn, None).await?;
    loop {
        let players = snapshot(&conn).await;
        if tx.send(Input::LocalMedia(players)).is_err() {
            return Ok(());
        }
        tokio::select! {
            m = changes.next() => if m.is_none() { bail!("session bus closed") },
            m = names.next() => if m.is_none() { bail!("session bus closed") },
        }
        // Players emit bursts (metadata, status, position); take them as one.
        tokio::time::sleep(Duration::from_millis(120)).await;
        while let Ok(Some(_)) = tokio::time::timeout(Duration::ZERO, changes.next()).await {}
        while let Ok(Some(_)) = tokio::time::timeout(Duration::ZERO, names.next()).await {}
    }
}

async fn snapshot(conn: &Connection) -> Vec<LocalPlayer> {
    let Ok(dbus) = fdo::DBusProxy::new(conn).await else { return vec![] };
    let names = dbus.list_names().await.unwrap_or_default();
    let mut out = vec![];
    for n in names.iter().filter(|n| n.starts_with(PREFIX) && !MIRRORS.iter().any(|m| n.starts_with(m))) {
        // One hung player must not take the others down.
        match tokio::time::timeout(Duration::from_millis(800), read(conn, n.as_str())).await {
            Ok(Ok(p)) => out.extend(p),
            Ok(Err(e)) => tracing::debug!("skipping {n}: {e}"),
            Err(_) => tracing::debug!("skipping {n}: not responding"),
        }
    }
    out
}

type Props = HashMap<String, OwnedValue>;

fn text(p: &Props, k: &str) -> String {
    match p.get(k).map(|v| &**v) {
        Some(Value::Str(s)) => s.to_string(),
        Some(Value::ObjectPath(s)) => s.to_string(),
        Some(Value::Array(a)) => {
            let parts: Vec<String> = a
                .iter()
                .filter_map(|v| if let Value::Str(s) = v { Some(s.to_string()) } else { None })
                .filter(|s| !s.is_empty())
                .collect();
            parts.join(", ")
        }
        _ => String::new(),
    }
}

/// Players disagree on the integer type of times.
fn micros(p: &Props, k: &str) -> Option<u64> {
    match &**p.get(k)? {
        Value::I64(n) => u64::try_from(*n).ok(),
        Value::U64(n) => Some(*n),
        Value::I32(n) => u64::try_from(*n).ok(),
        Value::F64(n) if *n >= 0.0 => Some(*n as u64),
        _ => None,
    }
}

fn flag(p: &Props, k: &str) -> bool {
    matches!(p.get(k).map(|v| &**v), Some(Value::Bool(true)))
}

async fn read(conn: &Connection, bus: &str) -> Result<Option<LocalPlayer>> {
    let props = fdo::PropertiesProxy::builder(conn).destination(bus)?.path(PATH)?.build().await?;
    let p = props.get_all(InterfaceName::try_from(IFACE)?).await?;
    let app: String = props
        .get(InterfaceName::try_from("org.mpris.MediaPlayer2")?, "Identity")
        .await
        .ok()
        .and_then(|v| String::try_from(v).ok())
        .unwrap_or_else(|| bus.trim_start_matches(PREFIX).to_string());
    let status = text(&p, "PlaybackStatus");
    let meta: Props = match p.get("Metadata") {
        Some(v) => Props::try_from(v.try_clone()?).unwrap_or_default(),
        None => Props::new(),
    };
    let title = text(&meta, "xesam:title");
    if title.is_empty() || status == "Stopped" {
        return Ok(None);
    }
    let url = Some(text(&meta, "xesam:url")).filter(|u| u.starts_with("http"));
    Ok(Some(LocalPlayer {
        player: Player {
            id: bus.to_string(),
            app,
            title,
            artist: text(&meta, "xesam:artist"),
            album: text(&meta, "xesam:album"),
            playing: status == "Playing",
            position_ms: micros(&p, "Position").map(|u| u / 1000),
            duration_ms: micros(&meta, "mpris:length").map(|u| u / 1000).filter(|d| *d > 0),
            can_seek: flag(&p, "CanSeek"),
            can_next: flag(&p, "CanGoNext"),
            can_previous: flag(&p, "CanGoPrevious"),
            url,
            art: None,
            speed: match p.get("Rate").map(|v| &**v) {
                Some(Value::F64(r)) => Player::speed_of(*r),
                _ => None,
            },
        },
        art_url: Some(text(&meta, "mpris:artUrl")).filter(|u| !u.is_empty()),
        at: std::time::Instant::now(),
    }))
}

/// One that this keeps itself. Here players say where theirs is.
pub fn cover(_: &str) -> Option<Vec<u8>> {
    None
}

pub async fn command(bus: String, action: MediaAction) -> Result<()> {
    let conn = Connection::session().await?;
    let call = |m: &'static str| conn.call_method(Some(bus.as_str()), PATH, Some(IFACE), m, &());
    match action {
        MediaAction::PlayPause => call("PlayPause").await?,
        MediaAction::Play => call("Play").await?,
        MediaAction::Pause => call("Pause").await?,
        MediaAction::Next => call("Next").await?,
        MediaAction::Previous => call("Previous").await?,
        MediaAction::Seek { position_ms } => {
            let props =
                fdo::PropertiesProxy::builder(&conn).destination(bus.as_str())?.path(PATH)?.build().await?;
            let p = props.get_all(InterfaceName::try_from(IFACE)?).await?;
            let meta: Props = match p.get("Metadata") {
                Some(v) => Props::try_from(v.try_clone()?).unwrap_or_default(),
                None => Props::new(),
            };
            let target = position_ms as i64 * 1000;
            let track = text(&meta, "mpris:trackid");
            match ObjectPath::try_from(track.as_str()) {
                Ok(track) if !track.ends_with("/NoTrack") => {
                    conn.call_method(Some(bus.as_str()), PATH, Some(IFACE), "SetPosition", &(track, target))
                        .await?
                }
                _ => {
                    let now = micros(&p, "Position").unwrap_or(0) as i64;
                    conn.call_method(Some(bus.as_str()), PATH, Some(IFACE), "Seek", &(target - now,))
                        .await?
                }
            }
        }
    };
    Ok(())
}
