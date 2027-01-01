//! What is playing on this computer, as Windows knows it from the players. Nothing runs while
//! nothing changes.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::LazyLock,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use windows::{
    Foundation::TypedEventHandler,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as About, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::{DataReader, InputStreamOptions},
};
use wunoo_core::{MediaAction, Player};

use super::soon;
use crate::app::{Input, LocalPlayer};

const BROWSERS: [&str; 12] = ["chrome", "msedge", "microsoftedge", "chromium", "brave", "vivaldi", "opera", "firefox", "zen", "librewolf", "arc", "308046b0af4a39cb"];
/// Nobody has a cover that is larger.
const MOST: u64 = 8 << 20;
/// Of those that were seen last.
const COVERS: usize = 60;
const COVER: &str = "cover:";

/// By what [`LocalPlayer`] says of them. Windows only gives them away together with the rest.
static KEPT: LazyLock<Mutex<HashMap<String, (Instant, Vec<u8>)>>> = LazyLock::new(Default::default);

/// Browsers get their own handling: the extension knows more than Windows does.
pub fn is_browser(player_id: &str) -> bool {
    let name = player_id.to_lowercase();
    BROWSERS.iter().any(|b| name.starts_with(b))
}

pub fn cover(url: &str) -> Option<Vec<u8>> {
    KEPT.lock().get(url).map(|c| c.1.clone())
}

/// People know them by another name than Windows does.
fn called(id: &str) -> String {
    let name = id.rsplit(['!', '\\', '/']).next().unwrap_or(id);
    let name = name.strip_suffix(".exe").or(name.strip_suffix(".EXE")).unwrap_or(name);
    match name.to_lowercase().as_str() {
        "msedge" | "microsoftedge" => "Microsoft Edge".into(),
        "chrome" => "Google Chrome".into(),
        "308046b0af4a39cb" => "Firefox".into(),
        "microsoft.zunemusic" => "Media Player".into(),
        "microsoft.zunevideo" => "Films & TV".into(),
        "vlc" => "VLC".into(),
        _ => {
            let mut c = name.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    }
}

pub async fn watch(tx: UnboundedSender<Input>) -> Result<()> {
    let all = Manager::RequestAsync()?.await.context("Windows does not tell")?;
    let (news, mut new) = unbounded_channel::<()>();
    let n = Mutex::new(news.clone());
    all.SessionsChanged(&TypedEventHandler::new(move |_, _| {
        let _ = n.lock().send(());
        Ok(())
    }))?;
    loop {
        // It listens to each of them for as long as these are there.
        let (players, _heard) = {
            let (all, news) = (all.clone(), news.clone());
            tokio::task::spawn_blocking(move || snapshot(&all, &news)).await?
        };
        if tx.send(Input::LocalMedia(players)).is_err() {
            return Ok(());
        }
        new.recv().await;
        // Players tell several things at once.
        tokio::time::sleep(Duration::from_millis(150)).await;
        while new.try_recv().is_ok() {}
    }
}

/// Hears what one player tells, until this is dropped.
struct Heard(Session, [i64; 3]);

impl Heard {
    fn of(s: &Session, news: &UnboundedSender<()>) -> windows::core::Result<Self> {
        let tell = || {
            let n = Mutex::new(news.clone());
            move || {
                let _ = n.lock().send(());
            }
        };
        let (a, b, c) = (tell(), tell(), tell());
        Ok(Self(s.clone(), [
            s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { a(); Ok(()) }))?,
            s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { b(); Ok(()) }))?,
            s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| { c(); Ok(()) }))?,
        ]))
    }
}

impl Drop for Heard {
    fn drop(&mut self) {
        let _ = self.0.RemoveMediaPropertiesChanged(self.1[0]);
        let _ = self.0.RemovePlaybackInfoChanged(self.1[1]);
        let _ = self.0.RemoveTimelinePropertiesChanged(self.1[2]);
    }
}

/// Each with the name that this gives it: some programs have several.
fn sessions(all: &Manager) -> Vec<(String, Session)> {
    let mut seen = HashMap::<String, u32>::new();
    let list = all.GetSessions().into_iter().flatten();
    list.filter_map(|s| {
        let id = s.SourceAppUserModelId().ok()?.to_string();
        let n = seen.entry(id.clone()).or_default();
        *n += 1;
        Some((if *n > 1 { format!("{id}#{n}") } else { id }, s))
    })
    .collect()
}

fn snapshot(all: &Manager, news: &UnboundedSender<()>) -> (Vec<LocalPlayer>, Vec<Heard>) {
    let (mut players, mut heard) = (vec![], vec![]);
    // What plays elsewhere stands among them as if it were a player of Wunoo, see `elsewhere.rs`.
    for (id, s) in sessions(all).into_iter().filter(|(id, _)| id.split('#').next() != Some(super::ID)) {
        heard.extend(Heard::of(&s, news));
        match read(&id, &s) {
            Ok(p) => players.extend(p),
            Err(e) => tracing::debug!("skipping {id}: {e:#}"),
        }
    }
    (players, heard)
}

fn read(id: &str, s: &Session) -> Result<Option<LocalPlayer>> {
    let play = s.GetPlaybackInfo()?;
    let status = play.PlaybackStatus()?;
    let about = soon("what is playing", s.TryGetMediaPropertiesAsync(), 2)?;
    let title = about.Title()?.to_string();
    if title.is_empty() || !matches!(status, Status::Playing | Status::Paused | Status::Changing) {
        return Ok(None);
    }
    let (can, time) = (play.Controls()?, s.GetTimelineProperties()?);
    let playing = status == Status::Playing;
    // All in tenths of a millionth of a second.
    let ms = |t: windows::Foundation::TimeSpan| u64::try_from(t.Duration / 10_000).unwrap_or(0);
    let (start, end) = (ms(time.StartTime()?), ms(time.EndTime()?));
    let duration = end.saturating_sub(start);
    // It says where it was at some moment, which may be a while ago.
    let speed = play.PlaybackRate().and_then(|r| r.Value()).ok().and_then(Player::speed_of);
    let since = if playing { ago(time.LastUpdatedTime()?.UniversalTime) } else { 0 };
    let since = (since as f64 * f64::from(speed.unwrap_or(1.0))) as u64;
    let position = (ms(time.Position()?) + since).saturating_sub(start);
    let artist = about.Artist()?.to_string();
    Ok(Some(LocalPlayer {
        player: Player {
            id: id.into(),
            app: called(id.split('#').next().unwrap_or(id)),
            artist: if artist.is_empty() { about.AlbumArtist()?.to_string() } else { artist },
            album: about.AlbumTitle()?.to_string(),
            playing,
            position_ms: (duration > 0).then(|| position.min(duration)),
            duration_ms: (duration > 0).then_some(duration),
            can_seek: can.IsPlaybackPositionEnabled()? && duration > 0,
            can_next: can.IsNextEnabled()?,
            can_previous: can.IsPreviousEnabled()?,
            url: None,
            art: None,
            speed,
            title,
        },
        art_url: picture(&about).ok(),
        at: Instant::now(),
    }))
}

/// In milliseconds. Windows counts from 1601, and may not have been told at all.
fn ago(then: i64) -> u64 {
    const TO_1970: i64 = 11_644_473_600_000;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) + TO_1970;
    let past = now - then / 10_000;
    if (0..6 * 60 * 60 * 1000).contains(&past) { past as u64 } else { 0 }
}

/// Keeps the cover, and says under which name.
fn picture(about: &About) -> Result<String> {
    let s = soon("the cover", about.Thumbnail()?.OpenReadAsync(), 2)?;
    let size = s.Size()?;
    ensure!((1..=MOST).contains(&size), "no cover");
    let r = DataReader::CreateDataReader(&s)?;
    r.SetInputStreamOptions(InputStreamOptions::None)?;
    let load = r.LoadAsync(size as u32)?;
    let begun = Instant::now();
    while load.Status()? == windows_future::AsyncStatus::Started {
        ensure!(begun.elapsed() < Duration::from_secs(2), "the cover does not come");
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut b = vec![0; load.GetResults()? as usize];
    r.ReadBytes(&mut b)?;
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    let name = format!("{COVER}{:016x}", h.finish());
    let mut kept = KEPT.lock();
    kept.insert(name.clone(), (Instant::now(), b));
    if kept.len() > COVERS {
        let oldest = kept.iter().min_by_key(|c| c.1.0).map(|c| c.0.clone());
        oldest.map(|o| kept.remove(&o));
    }
    Ok(name)
}

pub async fn command(id: String, action: MediaAction) -> Result<()> {
    let all = Manager::RequestAsync()?.await?;
    let s = sessions(&all).into_iter().find(|s| s.0 == id).context("it is not playing any more")?.1;
    let done = match action {
        MediaAction::PlayPause => s.TryTogglePlayPauseAsync()?,
        MediaAction::Play => s.TryPlayAsync()?,
        MediaAction::Pause => s.TryPauseAsync()?,
        MediaAction::Next => s.TrySkipNextAsync()?,
        MediaAction::Previous => s.TrySkipPreviousAsync()?,
        MediaAction::Seek { position_ms } => {
            let start = s.GetTimelineProperties()?.StartTime()?.Duration;
            s.TryChangePlaybackPositionAsync(start + position_ms as i64 * 10_000)?
        }
    };
    ensure!(done.await?, "the player does not do it");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_have_names_for_people() {
        assert_eq!(called("Spotify.exe"), "Spotify");
        assert_eq!(called("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(called("MSEdge"), "Microsoft Edge");
        assert_eq!(called("308046B0AF4A39CB"), "Firefox");
        assert!(is_browser("MSEdge") && is_browser("Chrome") && is_browser("308046B0AF4A39CB") && !is_browser("Spotify.exe"));
    }

    #[test]
    fn a_time_that_makes_no_sense_does_not_count() {
        assert_eq!((ago(0), ago(i64::MAX)), (0, 0));
    }
}
