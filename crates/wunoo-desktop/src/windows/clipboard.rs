//! The clipboard, both ways. Windows tells when something was copied.

use std::{
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use anyhow::Result;
use arboard::ImageData;
use parking_lot::Mutex;
use tokio::sync::mpsc::UnboundedSender;
use windows::{
    Win32::{
        Foundation::HGLOBAL,
        System::{
            DataExchange::{AddClipboardFormatListener, CloseClipboard, GetClipboardData, GetClipboardOwner, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW},
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        },
        UI::WindowsAndMessaging::{GetClassNameW, GetWindowThreadProcessId, WM_CLIPBOARDUPDATE},
    },
    core::w,
};

use super::{
    drag::DRAGS,
    paste::{Board, Files},
    post,
};
use crate::{app::Input, copies};

/// Longer than anything a person copies on purpose, and well under the frame limit.
const MAX_TEXT: usize = 512 * 1024;
/// Other programs may have the clipboard at the same moment.
const TRIES: u32 = 10;
const AGAIN: Duration = Duration::from_millis(30);

enum Copied {
    Text(String),
    /// As PNG.
    Picture(Vec<u8>),
    Dots((u32, u32), Arc<Vec<u8>>),
}

pub struct Clipboard {
    set: mpsc::Sender<Copied>,
    board: Board,
}

/// To know a picture again.
fn mark(dots: &[u8]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(dots, &mut h);
    std::hash::Hasher::finish(&h)
}

/// What came from another device, which must not be sent back.
#[derive(Default)]
struct Ours {
    text: Option<String>,
    picture: Option<u64>,
}

/// Lending it is for those who type here from elsewhere, which they cannot do yet.
#[derive(Clone)]
pub struct Lender;

/// A text that can be pasted now.
pub enum Lent {}

impl Lender {
    pub fn lend(&self, _: &str) -> Option<Lent> {
        None
    }
}

fn tries<T>(mut what: impl FnMut() -> Result<T, arboard::Error>) -> Result<T, arboard::Error> {
    let mut n = 0;
    loop {
        match what() {
            Err(arboard::Error::ClipboardOccupied) if n < TRIES => n += 1,
            r => return r,
        }
        thread::sleep(AGAIN);
    }
}

impl Clipboard {
    pub fn start(tx: UnboundedSender<Input>) -> Result<Self> {
        let (set, sets) = mpsc::channel::<Copied>();
        let ours: Arc<Mutex<Ours>> = Arc::default();
        let mut writer = arboard::Clipboard::new()?;
        let o = ours.clone();
        thread::Builder::new().name("clipboard-set".into()).spawn(move || {
            for c in sets {
                let r = match c {
                    Copied::Text(t) => {
                        *o.lock() = Ours { text: Some(t.clone()), picture: None };
                        tries(|| writer.set_text(t.clone())).map_err(Into::into)
                    }
                    Copied::Picture(png) => copies::unpack(&png).and_then(|(size, dots)| put(&mut writer, &o, size, &dots)),
                    Copied::Dots(size, dots) => put(&mut writer, &o, size, &dots),
                };
                if let Err(e) = r {
                    tracing::warn!("cannot set the clipboard: {e:#}");
                }
            }
        })?;
        // One thread hears of it, and another one looks: that can take a while, and what comes
        // meanwhile is only looked at once.
        let (news, new) = mpsc::channel::<()>();
        post::open("clipboard-news", move |at| {
            // SAFETY: a window of this thread.
            unsafe { AddClipboardFormatListener(at)? };
            Ok(Box::new(move |_, what, _, _| {
                if what == WM_CLIPBOARDUPDATE {
                    let _ = news.send(());
                }
                None
            }))
        })?;
        let mut reader = arboard::Clipboard::new()?;
        thread::Builder::new().name("clipboard-watch".into()).spawn(move || {
            while new.recv().is_ok() {
                // Programs put several things there, one after the other.
                thread::sleep(AGAIN);
                while new.try_recv().is_ok() {}
                if are_from_here() {
                    continue;
                }
                let Some(mut input) = look(&mut reader, &ours) else { continue };
                // Something secret may have taken its place just before it was read.
                if is_secret() {
                    input = Input::CopiedHere;
                }
                if tx.send(input).is_err() {
                    return;
                }
            }
        })?;
        Ok(Self { set, board: Board::open()? })
    }

    pub fn lender(&self) -> Lender {
        Lender
    }

    pub fn set(&self, text: String) {
        let _ = self.set.send(Copied::Text(text));
    }

    pub fn set_picture(&self, png: Vec<u8>) {
        let _ = self.set.send(Copied::Picture(png));
    }

    pub fn set_files(&self, files: Files) {
        self.board.put(files);
    }

    /// `dots`: four bytes for each.
    pub fn set_dots(&self, size: (u32, u32), dots: Arc<Vec<u8>>) {
        let _ = self.set.send(Copied::Dots(size, dots));
    }
}

fn put(to: &mut arboard::Clipboard, ours: &Mutex<Ours>, size: (u32, u32), dots: &[u8]) -> Result<()> {
    let image = || ImageData { width: size.0 as usize, height: size.1 as usize, bytes: dots.into() };
    tries(|| to.set_image(image()))?;
    // As it comes back from there.
    let m = tries(|| to.get_image()).ok().map(|i| mark(&i.bytes));
    *ours.lock() = Ours { text: None, picture: m };
    Ok(())
}

/// What was copied, if it is anything for the other devices.
fn look(c: &mut arboard::Clipboard, ours: &Mutex<Ours>) -> Option<Input> {
    if is_secret() {
        tracing::debug!("what was copied is only for this computer");
        return Some(Input::CopiedHere);
    }
    if let Ok(files) = tries(|| c.get().file_list())
        && !files.is_empty()
    {
        *ours.lock() = Ours::default();
        return Some(Input::CopiedFiles(files));
    }
    if let Ok(t) = tries(|| c.get_text())
        && !t.is_empty()
    {
        if t.len() > MAX_TEXT || ours.lock().text.as_deref() == Some(&t) {
            return None;
        }
        *ours.lock() = Ours::default();
        return Some(Input::Clipboard(t));
    }
    let i = tries(|| c.get_image()).ok()?;
    let m = Some(mark(&i.bytes));
    let was = std::mem::replace(&mut *ours.lock(), Ours { text: None, picture: m });
    (was.picture != m).then(|| Input::CopiedPicture((i.width as u32, i.height as u32), i.bytes.into_owned()))
}

/// That what is there are files of another device, which Wunoo has just put there itself.
///
/// They are not looked at. Programs ask for them right then, too. If somebody else has the clipboard open at that
/// moment, a program that keeps what Windows gave it first gets the names later, but never what is in the files.
pub(super) fn are_from_here() -> bool {
    // SAFETY: only asks, and writes there.
    unsafe {
        let Ok(w) = GetClipboardOwner() else { return false };
        let (mut whose, mut class) = (0, [0; 32]);
        GetWindowThreadProcessId(w, Some(&mut whose));
        let n = GetClassNameW(w, &mut class) as usize;
        whose == std::process::id() && String::from_utf16_lossy(&class[..n]) == DRAGS
    }
}

/// Password managers mark their entries with one of these.
fn is_secret() -> bool {
    // SAFETY: the clipboard is closed again, and only read while it is open.
    unsafe {
        let has = |name| {
            let f = RegisterClipboardFormatW(name);
            (f != 0 && IsClipboardFormatAvailable(f).is_ok()).then_some(f)
        };
        if has(w!("ExcludeClipboardContentFromMonitorProcessing")).is_some() || has(w!("Clipboard Viewer Ignore")).is_some() {
            return true;
        }
        // These two say with a number whether it may be kept, or go to other devices.
        [w!("CanIncludeInClipboardHistory"), w!("CanUploadToCloudClipboard")].into_iter().filter_map(has).any(|f| number(f) == Some(0))
    }
}

/// # Safety
/// Nobody else in this thread has the clipboard open.
unsafe fn number(format: u32) -> Option<u32> {
    // SAFETY: only reads as much as is there, while it is held.
    unsafe {
        let mut n = 0;
        while OpenClipboard(None).is_err() {
            n += 1;
            if n > TRIES {
                return None;
            }
            thread::sleep(AGAIN);
        }
        let v = GetClipboardData(format).ok().and_then(|h| {
            let h = HGLOBAL(h.0);
            let p = GlobalLock(h).cast::<u32>();
            let v = (!p.is_null() && GlobalSize(h) >= size_of::<u32>()).then(|| p.read_unaligned());
            let _ = GlobalUnlock(h);
            v
        });
        let _ = CloseClipboard();
        v
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;

    /// All in one, as there is only one clipboard.
    #[test]
    fn what_is_copied_goes_on_but_does_not_come_back() {
        let _one = super::super::COPIES.lock();
        let (tx, mut rx) = unbounded_channel();
        let ours = Clipboard::start(tx).unwrap();
        let mut other = arboard::Clipboard::new().unwrap();
        let mut next = || {
            let end = std::time::Instant::now() + Duration::from_secs(3);
            loop {
                match rx.try_recv() {
                    Ok(i) => return Some(i),
                    Err(_) if std::time::Instant::now() > end => return None,
                    Err(_) => thread::sleep(AGAIN),
                }
            }
        };
        tries(|| other.set_text("copied by somebody, ä 👍")).unwrap();
        assert!(matches!(next(), Some(Input::Clipboard(t)) if t == "copied by somebody, ä 👍"));

        ours.set("from the phone".into());
        assert!(next().is_none());
        assert_eq!(tries(|| other.get_text()).unwrap(), "from the phone");

        let dots: Vec<u8> = (0..4 * 6).map(|i| if i % 4 == 3 { 255 } else { i * 9 }).collect();
        tries(|| other.set_image(ImageData { width: 3, height: 2, bytes: (&dots).into() })).unwrap();
        assert!(matches!(next(), Some(Input::CopiedPicture((3, 2), d)) if d == dots));
        ours.set_dots((2, 1), Arc::new(vec![1, 2, 3, 255, 4, 5, 6, 255]));
        assert!(next().is_none());
        assert_eq!(tries(|| other.get_image()).unwrap().width, 2);

        use arboard::SetExtWindows;
        tries(|| other.set().exclude_from_monitoring().text("a password")).unwrap();
        assert!(matches!(next(), Some(Input::CopiedHere)));
        tries(|| other.set().exclude_from_cloud().text("another one")).unwrap();
        assert!(matches!(next(), Some(Input::CopiedHere)));
    }
}
