//! Messages exchanged with the browser extension (`apps/browser-extension`).

use std::time::Instant;

use serde::Deserialize;
use wunoo_core::Player;

use crate::app::LocalPlayer;

pub const ID_PREFIX: &str = "browser:";

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromBrowser {
    /// Every tab with media, replacing the previous list.
    Players { players: Vec<TabPlayer> },
    /// The user clicked "Send this page", or chose it for a link.
    SendPage { url: String, #[serde(default)] title: String, #[serde(default)] to: Option<String> },
    /// The user clicked "Continue" for a tab.
    ContinueTab { id: String, #[serde(default)] to: Option<String> },
    /// Answer to `get_active`.
    Active { url: String, #[serde(default)] title: String },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
pub struct TabPlayer {
    id: String,
    url: String,
    site: String,
    title: String,
    artist: String,
    album: String,
    art: Option<String>,
    playing: bool,
    /// Seconds, as the web counts.
    position: f64,
    duration: Option<f64>,
    can_next: bool,
    can_previous: bool,
    /// Extensions before this one do not say it.
    speed: f64,
}

impl TabPlayer {
    pub fn into_local(self) -> LocalPlayer {
        let ms = |s: f64| if s.is_finite() && s >= 0.0 { Some((s * 1000.0) as u64) } else { None };
        LocalPlayer {
            player: Player {
                id: format!("{ID_PREFIX}{}", self.id),
                app: self.site,
                title: self.title,
                artist: self.artist,
                album: self.album,
                playing: self.playing,
                position_ms: ms(self.position),
                duration_ms: self.duration.and_then(ms).filter(|d| *d > 0),
                can_seek: true,
                can_next: self.can_next,
                can_previous: self.can_previous,
                url: Some(self.url),
                art: None,
                speed: Player::speed_of(self.speed),
            },
            art_url: self.art,
            at: Instant::now(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_says_how_fast_it_plays() {
        let speed = |more: &str| {
            let m = format!(r#"{{"type":"players","players":[{{"id":"1:0","title":"A film","playing":true,"position":12.5,"duration":90{more}}}]}}"#);
            match serde_json::from_str(&m).unwrap() {
                FromBrowser::Players { players } => players.into_iter().next().unwrap().into_local().player.speed,
                m => panic!("{m:?}"),
            }
        };
        assert_eq!(speed(r#","speed":1.5"#), Some(1.5));
        assert_eq!(speed(r#","speed":1"#), None);
        // The extension may be older than the app.
        assert_eq!(speed(""), None);
    }
}
