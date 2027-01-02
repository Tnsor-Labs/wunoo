//! What the programs here tell whoever sits at this computer, for the other devices while nobody does.
//!
//! Windows lets a program read that if its user has not forbidden it, in the settings under "Notifications" of
//! privacy. It tells only apps from the store when there is something new. Wunoo has to look by itself, and does
//! so only while another device wants to know and nobody is here.

use std::{
    collections::{HashSet, VecDeque},
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use tokio::sync::mpsc::UnboundedSender;
use windows::{
    ApplicationModel::AppInfo,
    Foundation::Size,
    Storage::Streams::{DataReader, InputStreamOptions},
    UI::Notifications::{
        KnownNotificationBindings,
        Management::{UserNotificationListener, UserNotificationListenerAccessStatus as May},
        NotificationKinds, UserNotification,
    },
    Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    },
};
use wunoo_core::{Notification, say};

use super::{ID, programs, soon};
use crate::app::Input;

pub enum News {
    Posted(Notification),
    /// The one with this key.
    Gone(String),
    /// Somebody is here again, and sees all of it here.
    Back,
}

/// Nobody is here if nobody has touched anything for that long.
const AWAY: Duration = Duration::from_secs(120);
/// How often to look, for somebody and for news.
const LOOK: Duration = Duration::from_secs(4);
/// More than that in a minute is not meant to be read.
const MANY: usize = 30;
const PICTURE: u32 = 96;

/// What nobody wants to hear elsewhere: a disk was put in, Windows asks whether it asks too much, and what
/// Microsoft's own program brought here from a phone.
const NOT: [&str; 4] = ["Windows.SystemToast.AutoPlay", "Windows.ActionCenter.SmartOptOut", "Microsoft.YourPhone", "MicrosoftWindows.CrossDevice"];

/// One in the list of Windows, as far as it is looked at each time.
struct One {
    id: u32,
    /// In milliseconds since 1970.
    came: u64,
    it: UserNotification,
}

/// Tells of what comes in while nobody is here. `locked` is known from elsewhere.
pub async fn listen(tx: UnboundedSender<Input>, locked: Arc<AtomicBool>) -> Result<()> {
    if !tokio::task::spawn_blocking(may).await?? {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            let _ = tx.send(Input::Say(say!("Your phone wants to show what comes in here, but Windows does not let Wunoo read it. You can allow it in the settings of Windows, in Privacy & security under Notifications.")));
        }
        bail!("the user does not want it");
    }
    let mut told = Told::default();
    let mut look = tokio::time::interval(LOOK);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        look.tick().await;
        let still = untouched(&Desk).await.unwrap_or_default();
        let news: Vec<News> = if locked.load(Relaxed) || still >= AWAY {
            let since = told.left(now().saturating_sub(still.as_millis() as u64));
            let all = match tokio::task::spawn_blocking(all).await? {
                Ok(all) => all,
                // What is told stays told, and the next look is soon.
                Err(e) => {
                    tracing::debug!("cannot see what came in: {e:#}");
                    continue;
                }
            };
            let news = told.hears(&all.iter().map(|o| (o.id, o.came)).collect::<Vec<_>>(), since);
            if news.is_empty() {
                continue;
            }
            // Pictures take their time, so only new ones are read.
            tokio::task::spawn_blocking(move || {
                news.into_iter().filter_map(|n| match n {
                    News::Posted(n) => all.iter().find(|o| key(o.id) == n.key).and_then(about).map(News::Posted),
                    n => Some(n),
                }).collect()
            })
            .await?
        } else {
            told.back().into_iter().collect()
        };
        for n in news {
            if tx.send(Input::News(n)).is_err() {
                return Ok(());
            }
        }
    }
}

/// What others know by now.
#[derive(Default)]
struct Told {
    /// Since when nobody has been here.
    left: Option<u64>,
    told: HashSet<u32>,
    last: VecDeque<Instant>,
}

impl Told {
    /// `touched`: when somebody last was. Whoever tries to unlock it in vain is not back.
    fn left(&mut self, touched: u64) -> u64 {
        *self.left.get_or_insert(touched)
    }

    /// All that is there now, with the time at which it came. What came right after somebody has left is new
    /// as well: nobody has seen it.
    fn hears(&mut self, all: &[(u32, u64)], since: u64) -> Vec<News> {
        let mut news: Vec<News> = vec![];
        self.told.retain(|t| {
            let there = all.iter().any(|(id, _)| id == t);
            if !there {
                news.push(News::Gone(key(*t)));
            }
            there
        });
        let mut new: Vec<_> = all.iter().filter(|(id, came)| *came > since && !self.told.contains(id)).collect();
        new.sort_by_key(|(id, came)| (*came, *id));
        for (id, _) in new {
            while self.last.front().is_some_and(|t| t.elapsed() > Duration::from_secs(60)) {
                self.last.pop_front();
            }
            // Later it is not news any more.
            self.told.insert(*id);
            if self.last.len() < MANY {
                self.last.push_back(Instant::now());
                news.push(News::Posted(Notification { key: key(*id), ..Default::default() }));
            }
        }
        news
    }

    fn back(&mut self) -> Option<News> {
        self.left = None;
        let any = !self.told.is_empty();
        self.told.clear();
        any.then_some(News::Back)
    }
}

fn key(id: u32) -> String {
    format!("w{id}")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

/// Whether the user lets programs read it. Windows asks nobody: it is in its settings.
fn may() -> Result<bool> {
    let all = UserNotificationListener::Current().context("this Windows does not tell")?;
    Ok(soon("who may read what comes in", all.RequestAccessAsync(), 20)? == May::Allowed)
}

fn all() -> Result<Vec<One>> {
    let all = soon("what came in", UserNotificationListener::Current()?.GetNotificationsAsync(NotificationKinds::Toast), 10)?;
    Ok(all.into_iter().filter_map(|it| {
        // In steps of 100 ns since 1601.
        let came = (it.CreationTime().ok()?.UniversalTime / 10_000 - 11_644_473_600_000).max(0) as u64;
        Some(One { id: it.Id().ok()?, came, it })
    }).collect())
}

/// What it says, or nothing if it is not for others.
fn about(o: &One) -> Option<Notification> {
    let by = o.it.AppInfo().ok();
    let app_id = by.as_ref().and_then(|a| a.AppUserModelId().ok()).unwrap_or_default().to_string();
    if app_id == ID || NOT.iter().any(|n| app_id.starts_with(n)) {
        return None;
    }
    let app = by.as_ref().and_then(|a| a.DisplayInfo().ok()?.DisplayName().ok()).unwrap_or_default().to_string();
    let words = o.it.Notification().ok()?.Visual().ok()?.GetBinding(&KnownNotificationBindings::ToastGeneric().ok()?).ok()?.GetTextElements().ok()?;
    let mut words = words.into_iter().filter_map(|t| Some(t.Text().ok()?.to_string().trim().to_owned())).filter(|t| !t.is_empty());
    let title = words.next()?;
    let text = words.collect::<Vec<_>>().join("\n");
    let icon = by.as_ref().and_then(logo).or_else(|| programs::all().into_iter().find(|p| p.name == app)?.picture());
    Some(Notification { key: key(o.id), app_id, app, title, text, time_ms: o.came, icon, ..Default::default() })
}

/// The picture of a program, small.
fn logo(a: &AppInfo) -> Option<Vec<u8>> {
    let size = Size { Width: PICTURE as f32, Height: PICTURE as f32 };
    let s = soon("the picture of a program", a.DisplayInfo().ok()?.GetLogo(size).ok()?.OpenReadAsync(), 3).ok()?;
    let long = u32::try_from(s.Size().ok()?).ok().filter(|l| (1..4 << 20).contains(l))?;
    let r = DataReader::CreateDataReader(&s).ok()?;
    r.SetInputStreamOptions(InputStreamOptions::None).ok()?;
    let wait = Instant::now();
    let loads = r.LoadAsync(long).ok()?;
    while loads.Status().ok()? == windows_future::AsyncStatus::Started {
        if wait.elapsed() > Duration::from_secs(3) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut all = vec![0; loads.GetResults().ok()? as usize];
    r.ReadBytes(&mut all).ok()?;
    let mut png = Cursor::new(vec![]);
    image::load_from_memory(&all).ok()?.thumbnail(PICTURE, PICTURE).write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// Somebody has dealt with it elsewhere.
pub async fn close(key: String) -> Result<()> {
    let Some(id) = key.strip_prefix('w').and_then(|n| n.parse::<u32>().ok()) else { return Ok(()) };
    tokio::task::spawn_blocking(move || Ok(UserNotificationListener::Current()?.RemoveNotification(id)?)).await?
}

/// Who knows when anything was last touched. On Windows, everybody.
pub struct Desk;

pub async fn desk() -> Option<Desk> {
    Some(Desk)
}

/// Since nobody has touched anything here.
pub async fn untouched(_: &Desk) -> Option<Duration> {
    let mut l = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: writes into a place of its kind.
    unsafe {
        GetLastInputInfo(&mut l).as_bool().then(|| Duration::from_millis(GetTickCount().wrapping_sub(l.dwTime).into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        Data::Xml::Dom::XmlDocument,
        UI::Notifications::{ToastNotification, ToastNotificationManager},
        core::{HSTRING, h},
    };

    fn said(news: Vec<News>) -> String {
        news.into_iter().map(|n| match n {
            News::Posted(n) => format!("+{}", n.key),
            News::Gone(k) => format!("-{k}"),
            News::Back => "back".into(),
        }).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn tells_what_nobody_has_seen() {
        let mut t = Told::default();
        let since = t.left(1000);
        // The first one was there before somebody went, and the next ones came right after.
        assert_eq!(said(t.hears(&[(1, 900), (3, 1300), (2, 1200)], since)), "+w2 +w3");
        assert_eq!(said(t.hears(&[(1, 900), (3, 1300), (2, 1200)], since)), "");
        // Somebody tries a wrong password. That is not being back.
        assert_eq!(t.left(5000), 1000);
        assert_eq!(said(t.hears(&[(1, 900), (3, 1300), (4, 2000)], since)), "-w2 +w4");
        assert_eq!(said(t.back().into_iter().collect()), "back");
        assert!(t.back().is_none());
        // And gone once more: what was there is known.
        let since = t.left(9000);
        assert_eq!(said(t.hears(&[(1, 900), (3, 1300), (4, 2000)], since)), "");
    }

    #[test]
    fn a_program_that_never_ends_is_not_told() {
        let mut t = Told::default();
        let all: Vec<_> = (1..=100).map(|n| (n, 2000 + u64::from(n))).collect();
        assert_eq!(t.hears(&all, 1000).len(), MANY);
        assert!(t.hears(&all, 1000).is_empty());
    }

    /// Another program shows a message, and it is read here, and taken away.
    #[tokio::test(flavor = "multi_thread")]
    async fn reads_what_another_program_shows() {
        if !may().unwrap() {
            // As somebody has chosen it. A Windows for servers comes that way.
            println!("nobody may read what comes in on this Windows");
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            assert!(listen(tx, Arc::new(AtomicBool::new(true))).await.is_err());
            assert!(matches!(rx.recv().await, Some(Input::Say(_))));
            return;
        }
        let x = XmlDocument::new().unwrap();
        x.LoadXml(h!("<toast><visual><binding template=\"ToastGeneric\"><text>Ana</text><text>Lunch at one?</text><text>At the corner</text></binding></visual><audio silent=\"true\"/></toast>")).unwrap();
        // The one that is on every Windows.
        let by = HSTRING::from(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe");
        // It is locked, as far as this knows, so nobody is here.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let listens = tokio::spawn(listen(tx, Arc::new(AtomicBool::new(true))));
        tokio::time::sleep(Duration::from_secs(1)).await;
        ToastNotificationManager::CreateToastNotifierWithId(&by).unwrap().Show(&ToastNotification::CreateToastNotification(&x).unwrap()).unwrap();
        let mut hear = async |what: &str, is: &dyn Fn(&News) -> bool| {
            tokio::time::timeout(Duration::from_secs(40), async {
                loop {
                    match rx.recv().await {
                        Some(Input::News(n)) if is(&n) => return n,
                        Some(_) => {}
                        None => panic!("it has ended"),
                    }
                }
            }).await.unwrap_or_else(|_| panic!("never heard: {what}"))
        };
        let News::Posted(n) = hear("the message", &|n| matches!(n, News::Posted(n) if n.title == "Ana")).await else { unreachable!() };
        println!("from {} ({}), with a picture: {}", n.app, n.app_id, n.icon.is_some());
        assert_eq!(n.text, "Lunch at one?\nAt the corner");
        assert!(n.app.contains("PowerShell") && now().abs_diff(n.time_ms) < 60_000, "{} {}", n.app, n.time_ms);
        // On the phone somebody wipes it away.
        close(n.key.clone()).await.unwrap();
        hear("that it is gone", &|g| matches!(g, News::Gone(k) if *k == n.key)).await;
        listens.abort();
    }
}
