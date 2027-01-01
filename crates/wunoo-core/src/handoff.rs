//! Turning "what is playing here" into something another device can open at the
//! same spot.

use std::time::Duration;

use serde_json::Value;
use url::Url;

use crate::proto::{Handoff, Player};

const YT_ID: usize = 11;

/// The video id in any of the shapes YouTube links come in.
pub fn youtube_id(url: &str) -> Option<String> {
    let u = Url::parse(url).ok()?;
    let host = u.host_str()?.trim_start_matches("www.").trim_start_matches("m.");
    let id = match host {
        "youtu.be" => u.path_segments()?.next()?.to_string(),
        "youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => {
            let mut p = u.path_segments()?;
            match p.next()? {
                "watch" => u.query_pairs().find(|(k, _)| k == "v")?.1.into_owned(),
                "shorts" | "live" | "embed" => p.next()?.to_string(),
                _ => return None,
            }
        }
        _ => return None,
    };
    let ok = id.len() == YT_ID
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then_some(id)
}

/// Only web links and links to known media apps may be opened on request of
/// another device; never `file:`, `intent:`, `javascript:` and friends.
pub fn is_safe_to_open(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https") && u.host_str().is_some_and(|h| !h.is_empty())
            || u.scheme() == "spotify"
    })
}

/// Drops tracking parameters and any old timestamp.
pub fn clean(url: &str) -> String {
    let Ok(mut u) = Url::parse(url) else { return url.to_string() };
    if let Some(id) = youtube_id(url) {
        let music = u.host_str() == Some("music.youtube.com");
        let list = u.query_pairs().find(|(k, _)| k == "list").map(|(_, v)| v.into_owned());
        let host = if music { "music.youtube.com" } else { "www.youtube.com" };
        let mut out = Url::parse(&format!("https://{host}/watch")).unwrap();
        out.query_pairs_mut().append_pair("v", &id);
        // Auto-generated mixes (RD…) are personal and fail elsewhere.
        if let Some(l) = list.filter(|l| !l.starts_with("RD")) {
            out.query_pairs_mut().append_pair("list", &l);
        }
        return out.into();
    }
    let kept: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| !(k.starts_with("utm_") || matches!(&**k, "si" | "fbclid" | "gclid" | "igshid")))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.len() != u.query_pairs().count() {
        u.set_query(None);
        if !kept.is_empty() {
            u.query_pairs_mut().extend_pairs(kept);
        }
    }
    u.into()
}

/// The link to open so that playback starts at the right moment, for sites that
/// support it. For the rest, the receiver seeks once the player shows up.
pub fn link_at_position(h: &Handoff) -> String {
    let url = clean(&h.url);
    let Some(secs) = h.position_ms.map(|p| p / 1000).filter(|s| *s > 0) else { return url };
    let Ok(mut u) = Url::parse(&url) else { return url };
    if youtube_id(&url).is_some() {
        u.query_pairs_mut().append_pair("t", &format!("{secs}s"));
        return u.into();
    }
    match u.host_str().unwrap_or_default().trim_start_matches("www.") {
        "vimeo.com" => u.set_fragment(Some(&format!("t={secs}s"))),
        "twitch.tv" if u.path().starts_with("/videos/") => {
            let t = format!("{}h{}m{}s", secs / 3600, secs / 60 % 60, secs % 60);
            u.query_pairs_mut().append_pair("t", &t);
        }
        _ => {}
    }
    u.into()
}

/// Whether [`link_at_position`] already encodes the position.
pub fn link_carries_position(url: &str) -> bool {
    youtube_id(url).is_some()
        || Url::parse(url).is_ok_and(|u| {
            let h = u.host_str().unwrap_or_default().trim_start_matches("www.").to_string();
            h == "vimeo.com" || (h == "twitch.tv" && u.path().starts_with("/videos/"))
        })
}

/// Builds the handoff for a player. Blocking: may search the web when the player
/// does not say what it is playing, as mobile apps generally do not.
pub fn from_player(p: &Player) -> Option<Handoff> {
    let url = p.url.clone().filter(|u| is_safe_to_open(u)).or_else(|| find_url(p))?;
    Some(Handoff {
        id: new_id(),
        url: clean(&url),
        title: p.title.clone(),
        subtitle: p.artist.clone(),
        position_ms: p.position_ms,
        duration_ms: p.duration_ms,
        playing: p.playing,
        from: String::new(),
        waits: false,
        speed: p.speed,
    })
}

pub fn new_id() -> String {
    data_encoding::HEXLOWER.encode(&crate::pairing::random_bytes::<16>())
}

fn find_url(p: &Player) -> Option<String> {
    if p.title.is_empty() {
        return None;
    }
    let query = format!("{} {}", p.title, p.artist);
    let query = query.trim();
    let app = p.app.to_lowercase();
    if app.contains("youtube") {
        let music = app.contains("music");
        let host = if music { "music.youtube.com" } else { "www.youtube.com" };
        return Some(match search_youtube(query, p, false) {
            Some(id) => format!("https://{host}/watch?v={id}"),
            None => with_query("https://www.youtube.com/results", "search_query", query),
        });
    }
    if app.contains("spotify") {
        let mut u = Url::parse("https://open.spotify.com/search").unwrap();
        u.path_segments_mut().unwrap().push(query);
        return Some(u.into());
    }
    // A browser that does not say which page plays, or a player without public links.
    // The same thing is usually on YouTube; only accept it if it clearly is the same.
    p.duration_ms?;
    search_youtube(query, p, true).map(|id| format!("https://www.youtube.com/watch?v={id}"))
}

fn with_query(base: &str, key: &str, value: &str) -> String {
    let mut u = Url::parse(base).unwrap();
    u.query_pairs_mut().append_pair(key, value);
    u.into()
}

/// Cover art, from the web or from a local file as desktop players hand it out.
/// Blocking.
pub fn fetch_art(url: &str) -> Option<Vec<u8>> {
    const MAX: u64 = 300 * 1024;
    if let Ok(u) = Url::parse(url)
        && u.scheme() == "file"
    {
        let p = u.to_file_path().ok()?;
        return (std::fs::metadata(&p).ok()?.len() <= 8 << 20).then(|| std::fs::read(p).ok())?;
    }
    if !url.starts_with("https://") {
        return None;
    }
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(6))).build().into();
    agent.get(url).call().ok()?.body_mut().with_config().limit(MAX).read_to_vec().ok()
}

fn search_youtube(query: &str, p: &Player, strict: bool) -> Option<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .into();
    let html = agent
        .get(with_query("https://www.youtube.com/results", "search_query", query))
        // Skips the consent interstitial shown in some countries.
        .header("Cookie", "SOCS=CAI")
        .header("Accept-Language", "en")
        .header("User-Agent", "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/140 Safari/537.36")
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .inspect_err(|e| tracing::warn!("YouTube lookup failed: {e}"))
        .ok()?;
    pick_video(&html, p, strict)
}

struct Candidate {
    id: String,
    title: String,
    channel: String,
    secs: Option<u64>,
}

fn pick_video(html: &str, p: &Player, strict: bool) -> Option<String> {
    let start = html.find("ytInitialData = ")? + "ytInitialData = ".len();
    // The object is followed by more script; read exactly one JSON value.
    let data: Value =
        serde_json::Deserializer::from_str(&html[start..]).into_iter().next()?.ok()?;
    let mut found = vec![];
    collect_videos(&data, &mut found);
    let want = p.duration_ms.map(|d| d / 1000);
    let score = |c: &Candidate| {
        let mut s = 0;
        if normal(&c.title) == normal(&p.title) {
            s += 4;
        } else if normal(&c.title).contains(&normal(&p.title)) {
            s += 1;
        }
        // Also "ArtistVEVO" and "Artist - Topic".
        if !p.artist.is_empty() && normal(&c.channel).starts_with(&normal(&p.artist)) {
            s += 3;
        }
        let same_length = matches!((want, c.secs), (Some(a), Some(b)) if a.abs_diff(b) <= 2);
        if same_length {
            s += 4;
        } else if strict {
            return 0;
        }
        s
    };
    // A wrong video is worse than a search page: require two signals to agree.
    let (best, s) = found
        .iter()
        .map(|c| (c, score(c)))
        .fold(None, |acc: Option<(&Candidate, i32)>, x| match acc {
            Some(a) if a.1 >= x.1 => Some(a),
            _ => Some(x),
        })?;
    (s >= 5).then(|| best.id.clone())
}

fn collect_videos(v: &Value, out: &mut Vec<Candidate>) {
    match v {
        Value::Object(m) => {
            if let Some(r) = m.get("videoRenderer")
                && let Some(id) = r["videoId"].as_str()
            {
                out.push(Candidate {
                    id: id.into(),
                    title: r["title"]["runs"][0]["text"].as_str().unwrap_or_default().into(),
                    channel: r["ownerText"]["runs"][0]["text"].as_str().unwrap_or_default().into(),
                    secs: r["lengthText"]["simpleText"].as_str().and_then(parse_clock),
                });
            }
            m.values().for_each(|v| collect_videos(v, out));
        }
        Value::Array(a) => a.iter().for_each(|v| collect_videos(v, out)),
        _ => {}
    }
}

fn parse_clock(s: &str) -> Option<u64> {
    s.split(':').try_fold(0u64, |t, part| Some(t * 60 + part.trim().parse::<u64>().ok()?))
}

fn normal(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: &str = "dQw4w9WgXcQ";

    #[test]
    fn recognises_youtube_links() {
        for u in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=3",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://m.youtube.com/watch?app=x&v=dQw4w9WgXcQ",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ",
        ] {
            assert_eq!(youtube_id(u).as_deref(), Some(V), "{u}");
        }
        assert_eq!(youtube_id("https://evil.com/watch?v=dQw4w9WgXcQ"), None);
        assert_eq!(youtube_id("https://www.youtube.com/"), None);
    }

    #[test]
    fn resumes_at_the_same_second() {
        let h = |url: &str, ms| Handoff { url: url.into(), position_ms: Some(ms), ..Default::default() };
        assert_eq!(
            link_at_position(&h("https://youtu.be/dQw4w9WgXcQ?si=x&t=5", 83_900)),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=83s"
        );
        assert_eq!(
            link_at_position(&h("https://www.twitch.tv/videos/123", 3_725_000)),
            "https://www.twitch.tv/videos/123?t=1h2m5s"
        );
        assert_eq!(
            link_at_position(&h("https://open.spotify.com/track/abc?si=zz", 9000)),
            "https://open.spotify.com/track/abc"
        );
    }

    #[test]
    fn refuses_dangerous_schemes() {
        for u in ["file:///etc/passwd", "javascript:alert(1)", "intent://x", "data:text/html,x", "/bin/sh"] {
            assert!(!is_safe_to_open(u), "{u}");
        }
        assert!(is_safe_to_open("https://example.com/a"));
        assert!(is_safe_to_open("spotify:track:1"));
    }

    #[test]
    fn picks_only_a_confident_match() {
        let page = r#"var ytInitialData = {"a":[
          {"videoRenderer":{"videoId":"aaaaaaaaaaa","title":{"runs":[{"text":"Song (reaction)"}]},"ownerText":{"runs":[{"text":"Bob"}]},"lengthText":{"simpleText":"10:00"}}},
          {"videoRenderer":{"videoId":"bbbbbbbbbbb","title":{"runs":[{"text":"Song"}]},"ownerText":{"runs":[{"text":"Artist"}]},"lengthText":{"simpleText":"3:32"}}}
        ]};</script>"#;
        let mut p = Player {
            title: "Song".into(),
            artist: "Artist".into(),
            duration_ms: Some(212_400),
            ..Default::default()
        };
        assert_eq!(pick_video(page, &p, false).as_deref(), Some("bbbbbbbbbbb"));
        assert_eq!(pick_video(page, &p, true).as_deref(), Some("bbbbbbbbbbb"));
        // Another recording of the same song is not good enough when guessing.
        p.duration_ms = Some(300_000);
        assert_eq!(pick_video(page, &p, false).as_deref(), Some("bbbbbbbbbbb"));
        assert_eq!(pick_video(page, &p, true), None);
        p.title = "Something else".into();
        p.artist = "Nobody".into();
        assert_eq!(pick_video(page, &p, false), None);
    }

    /// Talks to YouTube: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn finds_a_real_video() {
        let p = Player {
            app: "YouTube".into(),
            title: "Rick Astley - Never Gonna Give You Up (Official Video) (4K Remaster)".into(),
            artist: "Rick Astley".into(),
            duration_ms: Some(213_000),
            ..Default::default()
        };
        assert_eq!(youtube_id(&from_player(&p).unwrap().url).as_deref(), Some(V));
    }
}
