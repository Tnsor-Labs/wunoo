//! What plays on this computer. A Mac tells nobody about all of it, but its two most used players
//! say themselves when something changes. Browsers have the extension.

use std::{collections::BTreeMap, process::Command, ptr::NonNull, sync::LazyLock, time::Instant};

use anyhow::{Context, Result, bail};
use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSNumber, NSString};
use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use wunoo_core::{MediaAction, Player, say};

use crate::app::{Input, LocalPlayer};

/// What people and the Mac call them, and by which name they tell.
const PLAYERS: [(&str, &str); 2] = [("Spotify", "com.spotify.client.PlaybackStateChanged"), ("Music", "com.apple.Music.playerInfo")];

static NOW: LazyLock<Mutex<BTreeMap<&'static str, LocalPlayer>>> = LazyLock::new(Default::default);

/// They have the extension.
pub fn is_browser(_: &str) -> bool {
    false
}

pub fn cover(_: &str) -> Option<Vec<u8>> {
    None
}

/// What one of them has told. `None` if it plays nothing any more.
fn told(name: &str, text: impl Fn(&str) -> Option<String>, number: impl Fn(&str) -> Option<f64>) -> Option<LocalPlayer> {
    let playing = match text("Player State")?.as_str() {
        "Playing" => true,
        "Paused" => false,
        _ => return None,
    };
    let duration_ms = number("Duration").or_else(|| number("Total Time")).filter(|d| *d > 0.0).map(|d| d as u64);
    let player = Player {
        id: name.into(),
        app: name.into(),
        title: text("Name")?,
        artist: text("Artist").unwrap_or_default(),
        album: text("Album").unwrap_or_default(),
        playing,
        position_ms: number("Playback Position").map(|s| (s.max(0.0) * 1000.0) as u64),
        duration_ms,
        can_seek: duration_ms.is_some(),
        can_next: true,
        can_previous: true,
        url: text("Track ID").and_then(|t| Some(format!("https://open.spotify.com/track/{}", t.strip_prefix("spotify:track:")?))),
        art: None,
        // They play at one speed only.
        speed: None,
    };
    Some(LocalPlayer { player, art_url: None, at: Instant::now() })
}

pub async fn watch(tx: UnboundedSender<Input>) -> Result<()> {
    let (news, mut new) = unbounded_channel::<()>();
    {
        let all = NSDistributedNotificationCenter::defaultCenter();
        for (name, tells) in PLAYERS {
            let news = news.clone();
            let hears = RcBlock::new(move |n: NonNull<NSNotification>| {
                autoreleasepool(|_| {
                    // SAFETY: it is there until this returns, and is asked what each thing in it is.
                    let about = unsafe { n.as_ref().userInfo() };
                    let get = |k: &str| about.as_ref()?.objectForKey(&NSString::from_str(k));
                    let p = told(name, |k| get(k)?.downcast::<NSString>().ok().map(|t| t.to_string()), |k| get(k)?.downcast::<NSNumber>().ok().map(|n| n.as_f64()));
                    match p {
                        Some(p) => drop(NOW.lock().insert(name, p)),
                        None => drop(NOW.lock().remove(name)),
                    }
                });
                let _ = news.send(());
            });
            // SAFETY: what it calls may be called by any thread. It listens for as long as Wunoo runs.
            std::mem::forget(unsafe { all.addObserverForName_object_queue_usingBlock(Some(&NSString::from_str(tells)), None, None, &hears) });
        }
    }
    while new.recv().await.is_some() {
        if tx.send(Input::LocalMedia(NOW.lock().values().cloned().collect())).is_err() {
            break;
        }
    }
    Ok(())
}

/// The Mac asks the user once whether Wunoo may do that.
pub async fn command(id: String, action: MediaAction) -> Result<()> {
    let name = PLAYERS.iter().find(|p| p.0 == id).context("it is not playing any more")?.0;
    let what = match action {
        MediaAction::PlayPause => "playpause".into(),
        MediaAction::Play => "play".into(),
        MediaAction::Pause => "pause".into(),
        MediaAction::Next => "next track".into(),
        MediaAction::Previous => "previous track".into(),
        MediaAction::Seek { position_ms } => format!("set player position to {}", position_ms / 1000),
    };
    // One that was closed meanwhile is not to begin again.
    let script = format!("if application \"{name}\" is running then tell application \"{name}\" to {what}");
    let o = tokio::task::spawn_blocking(move || Command::new("/usr/bin/osascript").args(["-e", &script]).output()).await??;
    if !o.status.success() {
        bail!(say!("{} does not do it: {}", name, String::from_utf8_lossy(&o.stderr).trim()));
    }
    if let MediaAction::Seek { position_ms } = action
        && let Some(p) = NOW.lock().get_mut(name)
    {
        (p.player.position_ms, p.at) = (Some(position_ms), Instant::now());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_player_tells_is_understood() {
        let texts = |state: &'static str| move |k: &str| match k {
            "Player State" => Some(state.to_string()),
            "Name" => Some("A song".into()),
            "Artist" => Some("Somebody".into()),
            "Track ID" => Some("spotify:track:abc".into()),
            _ => None,
        };
        let numbers = |k: &str| match k { "Duration" => Some(200_000.0), "Playback Position" => Some(12.5), _ => None };
        let p = told("Spotify", texts("Playing"), numbers).unwrap().player;
        assert_eq!((p.playing, p.position_ms, p.duration_ms, p.can_seek), (true, Some(12_500), Some(200_000), true));
        assert_eq!(p.url.as_deref(), Some("https://open.spotify.com/track/abc"));
        assert!(!told("Spotify", texts("Paused"), numbers).unwrap().player.playing);
        assert!(told("Spotify", texts("Stopped"), numbers).is_none());
    }
}
