//! Notices when something is dragged with the mouse, in whatever program, and takes it if it is let go
//! over a place that stands for another device.
//!
//! Windows says what is dragged only to the window below the pointer. It does tell everybody when a
//! program begins: a window that all of them use for that gets hold of the mouse. Then a window that
//! nobody sees lies below the pointer for a moment, is told what it is, and goes away again. Whoever has
//! just begun does not let go within that moment.

use std::{
    cell::RefCell,
    ffi::OsString,
    fs::{File, OpenOptions},
    io::Write,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt},
    path::PathBuf,
    ptr::null_mut,
    rc::Rc,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use slint::winit_030::winit::{
    platform::windows::WindowAttributesExtWindows,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window, WindowAttributes, WindowLevel},
};
use windows::{
    Win32::{
        Foundation::{HWND, LRESULT, POINT, POINTL, S_OK},
        Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_TEMPORARY, FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_DELETE, FILE_SHARE_READ},
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL, TYMED_ISTREAM},
            DataExchange::RegisterClipboardFormatW,
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{
                CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop,
                ReleaseStgMedium,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::{
            Accessibility::HWINEVENTHOOK,
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
            Shell::{
                CFSTR_FILECONTENTS, CFSTR_FILEDESCRIPTORW, CFSTR_INETURLW, CLSID_DragDropHelper, FD_ATTRIBUTES, FD_FILESIZE, FILEDESCRIPTORW, IDropTargetHelper,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, Ref, implement},
};

use super::{
    post::{self, Post},
    reach::{Bare, Events, monitors, place_now},
    screen::Area,
};
use crate::goods::{Goods, MOST, Made, is_page, name, of_text};

/// The places are to be other ones.
const PLACES: u32 = WM_APP + 1;
/// It is known what is dragged, or nobody could say.
const KNOWN: u32 = WM_APP + 2;
/// Nobody wants to know any more.
const ENDS: u32 = WM_APP + 3;
const CLOCK: usize = 1;
/// As often it is looked where the pointer is, as long as something is dragged.
const LOOK: Duration = Duration::from_millis(16);
/// It has begun for so long before it is asked what it is.
const SOON: Duration = Duration::from_millis(60);
/// If nobody has said it after this, the program is busy. It is left alone for as long, and asked again.
const SAYS: Duration = Duration::from_millis(500);
/// If nobody has said it after so many times, nobody will.
const TIMES: u32 = 4;
/// After the button is up, so long the program has to say that it was let go here.
const LETS_GO: Duration = Duration::from_millis(600);
/// The window that has the mouse in all programs while they drag something. What they copy as objects is its, too.
pub(super) const DRAGS: &str = "CLIPBRDWNDCLASS";

pub enum News {
    /// Somebody drags something that another device could take, and the pointer is there. The monitors
    /// are without the taskbar.
    Begun { goods: Goods, at: (i32, i32), rooms: Vec<Area> },
    /// It is there now.
    At(i32, i32),
    /// It was let go over the place with this name.
    Dropped(Place, Goods),
    /// It is over, however it ended.
    Over,
}

/// A name for a place, for whoever makes them.
pub type Place = usize;

/// Makes a window that is over all others and never gets the focus.
pub fn apart(a: WindowAttributes) -> WindowAttributes {
    a.with_active(false).with_skip_taskbar(true).with_drag_and_drop(false).with_window_level(WindowLevel::AlwaysOnTop)
}

/// The same, for what cannot be said before it is there.
pub fn leave_alone(w: &Window) {
    let Ok(RawWindowHandle::Win32(h)) = w.window_handle().map(|h| h.as_raw()) else { return };
    let at = HWND(h.hwnd.get() as _);
    // SAFETY: a window of this thread.
    unsafe {
        let how = GetWindowLongPtrW(at, GWL_EXSTYLE);
        SetWindowLongPtrW(at, GWL_EXSTYLE, how | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW).0 as isize);
    }
}

/// Has a thread of its own.
pub struct Drags {
    to: mpsc::Sender<Vec<(Place, Area)>>,
    post: Post,
}

impl Drags {
    pub fn new(news: impl Fn(News) + Send + 'static) -> Result<Self> {
        let (to, rx) = mpsc::channel::<Vec<(Place, Area)>>();
        let post = post::open("drags", move |at| {
            // SAFETY: only for this thread, which stays as long as the program runs.
            let helper = unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                OleInitialize(None)?;
                CoCreateInstance::<_, IDropTargetHelper>(&CLSID_DragDropHelper, None, CLSCTX_ALL).ok()
            };
            let events = Events::new(EVENT_SYSTEM_CAPTURESTART..=EVENT_SYSTEM_CAPTUREEND, on_event).context("Windows does not tell when something is dragged")?;
            let asks = Spot::new(None, helper.clone())?;
            WORK.set(Some(Work { at, _events: events, news: Rc::new(news), helper, asks, spots: vec![], now: None }));
            Ok(Box::new(move |_, what, _, _| {
                if what == ENDS {
                    drop(WORK.take());
                    // SAFETY: ends this thread, and Windows takes its windows with it.
                    unsafe { PostQuitMessage(0) };
                }
                with(|w| match what {
                    PLACES => {
                        if let Some(all) = rx.try_iter().last()
                            && let Err(e) = w.put(&all)
                        {
                            tracing::warn!("nothing can be dropped on a device: {e:#}");
                        }
                    }
                    KNOWN => w.known(),
                    WM_TIMER => w.look(),
                    _ => {}
                });
                (what == WM_TIMER).then_some(LRESULT(0))
            }))
        })?;
        Ok(Self { to, post })
    }

    /// Where something can be let go from now on, in dots of the screen. They lie over all windows.
    pub fn places(&self, all: Vec<(Place, Area)>, _: Vec<u32>) {
        if self.to.send(all).is_ok() {
            self.post.tell(PLACES);
        }
    }
}

impl Drop for Drags {
    fn drop(&mut self) {
        self.post.tell(ENDS);
    }
}

thread_local! {
    static WORK: RefCell<Option<Work>> = const { RefCell::new(None) };
}

/// None if this thread is at it already: whoever waits for another program is told of other things
/// meanwhile.
fn with<T>(f: impl FnOnce(&mut Work) -> T) -> Option<T> {
    WORK.with(|w| w.try_borrow_mut().ok()?.as_mut().map(f))
}

struct Work {
    at: HWND,
    _events: Events,
    news: Rc<dyn Fn(News)>,
    helper: Option<IDropTargetHelper>,
    /// Is told what is dragged.
    asks: Spot,
    spots: Vec<Spot>,
    now: Option<Drag>,
}

/// Something is dragged.
struct Drag {
    since: Instant,
    /// Since when it is asked what it is.
    asked: Option<Instant>,
    /// So often nobody has said it, and since when it is left alone.
    silent: u32,
    alone: Option<Instant>,
    goods: Option<Goods>,
    at: Option<(i32, i32)>,
    /// Since when the button is up, or the program is done with it.
    up: Option<Instant>,
    ended: bool,
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, what: u32, from: HWND, _: i32, _: i32, _: u32, _: u32) {
    let mut class = [0; 32];
    // SAFETY: writes there.
    let n = unsafe { GetClassNameW(from, &mut class) } as usize;
    let class = String::from_utf16_lossy(&class[..n]);
    tracing::debug!("the mouse belongs to {class}: {}", what == EVENT_SYSTEM_CAPTURESTART);
    if class == DRAGS {
        with(|w| w.event(what == EVENT_SYSTEM_CAPTURESTART));
    }
}

fn is_held() -> bool {
    // SAFETY: only asks. Whoever uses the left hand has them the other way round.
    [VK_LBUTTON, VK_RBUTTON].iter().any(|b| unsafe { GetAsyncKeyState(b.0.into()) } < 0)
}

impl Work {
    fn event(&mut self, begins: bool) {
        if begins && self.now.as_ref().is_none_or(|d| d.ended) {
            self.over();
            self.now = Some(Drag { since: Instant::now(), asked: None, silent: 0, alone: None, goods: None, at: None, up: None, ended: false });
            // SAFETY: for a window of this thread.
            unsafe { SetTimer(Some(self.at), CLOCK, LOOK.as_millis() as u32, None) };
        } else if let Some(d) = self.now.as_mut().filter(|_| !begins) {
            // It may have been let go here, which is said only after this.
            d.ended = true;
        }
    }

    /// Where the pointer is, and whether it still drags something.
    fn look(&mut self) {
        let (Some(d), Some(at)) = (&mut self.now, place_now()) else { return };
        if d.ended || !is_held() {
            if d.up.get_or_insert_with(Instant::now).elapsed() > LETS_GO {
                self.over();
            }
            return;
        }
        d.up = None;
        let moved = d.at.replace(at) != Some(at);
        if d.goods.is_some() {
            if moved {
                (self.news)(News::At(at.0, at.1));
            }
            return;
        }
        match d.asked {
            None if d.since.elapsed() < SOON || d.alone.is_some_and(|t| t.elapsed() < SAYS) => {}
            Some(t) if t.elapsed() > SAYS => {
                d.silent += 1;
                tracing::debug!("nobody says what is dragged, {} of {TIMES}", d.silent);
                if d.silent < TIMES {
                    (d.asked, d.alone) = (None, Some(Instant::now()));
                    self.asks.hide();
                } else {
                    self.over();
                }
            }
            _ => {
                d.asked.get_or_insert_with(Instant::now);
                self.asks.over((at.0 as i16 - 3, at.1 as i16 - 3, 7, 7));
            }
        }
    }

    fn known(&mut self) {
        self.asks.hide();
        let Some(d) = &self.now else { return };
        match (&d.goods, d.at) {
            (Some(g), Some(at)) => {
                let kind = match g {
                    Goods::Files(_) => "files",
                    Goods::Page { .. } => "a page",
                    Goods::Text(_) => "a text",
                    Goods::Promise | Goods::Made(_) => "something that becomes a file",
                };
                tracing::debug!("somebody drags {kind}");
                let area = |r: windows::Win32::Foundation::RECT| (r.left as i16, r.top as i16, (r.right - r.left) as u16, (r.bottom - r.top) as u16);
                let rooms = monitors().into_iter().map(|(_, i)| area(i.rcWork)).collect();
                (self.news)(News::Begun { goods: g.clone(), at, rooms });
            }
            _ => self.over(),
        }
    }

    fn over(&mut self) {
        // SAFETY: for a window of this thread.
        let _ = unsafe { KillTimer(Some(self.at), CLOCK) };
        self.asks.hide();
        if self.now.take().is_some_and(|d| d.goods.is_some()) {
            (self.news)(News::Over);
        }
    }

    fn put(&mut self, all: &[(Place, Area)]) -> Result<()> {
        while self.spots.len() < all.len() {
            self.spots.push(Spot::new(Some(self.spots.len()), self.helper.clone())?);
        }
        for (i, s) in self.spots.iter().enumerate() {
            match all.get(i) {
                Some((place, at)) => {
                    s.place.set(*place);
                    s.over(*at);
                }
                None => s.hide(),
            }
        }
        Ok(())
    }
}

/// A place where something can be let go.
struct Spot {
    win: Bare,
    place: Rc<std::cell::Cell<Place>>,
}

impl Spot {
    /// `place`: nothing if it only wants to know what it is.
    fn new(place: Option<Place>, helper: Option<IDropTargetHelper>) -> Result<Self> {
        let win = Bare::unseen()?;
        let to = Rc::new(std::cell::Cell::new(place.unwrap_or_default()));
        let t: IDropTarget = Target { win: win.0, place: place.map(|_| to.clone()), helper, takes: std::cell::Cell::new(false) }.into();
        // SAFETY: a window of this thread, which stays as long as the thread.
        unsafe { RegisterDragDrop(win.0, &t)? };
        Ok(Self { win, place: to })
    }

    fn over(&self, (x, y, w, h): Area) {
        // SAFETY: a window of this thread.
        let r = unsafe { SetWindowPos(self.win.0, Some(HWND_TOPMOST), x.into(), y.into(), w.into(), h.into(), SWP_NOACTIVATE | SWP_SHOWWINDOW) };
        if let Err(e) = r {
            tracing::debug!("a place is missing: {e:#}");
        }
    }

    fn hide(&self) {
        let _ = self.win.hide();
    }
}

#[implement(IDropTarget)]
struct Target {
    win: HWND,
    place: Option<Rc<std::cell::Cell<Place>>>,
    /// Draws what Windows shows below the pointer meanwhile.
    helper: Option<IDropTargetHelper>,
    takes: std::cell::Cell<bool>,
}

impl Target {
    /// Only ever a copy. A program that wants to give something away for good would delete it.
    fn may(&self, how: *mut DROPEFFECT) -> DROPEFFECT {
        // SAFETY: whoever asks says what it allows, and wants to be told what comes of it.
        let Some(how) = (unsafe { how.as_mut() }) else { return DROPEFFECT_NONE };
        let allowed = *how;
        *how = match () {
            _ if self.place.is_none() || !self.takes.get() => DROPEFFECT_NONE,
            _ if allowed.0 & DROPEFFECT_COPY.0 != 0 => DROPEFFECT_COPY,
            _ => DROPEFFECT(allowed.0 & DROPEFFECT_LINK.0),
        };
        *how
    }
}

type Done = windows::core::Result<()>;

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, what: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, at: &POINTL, how: *mut DROPEFFECT) -> Done {
        let data = what.ok()?;
        let goods = look(data);
        self.takes.set(goods.is_some());
        let how = self.may(how);
        if let Some(h) = &self.helper {
            // SAFETY: what Windows has just given.
            let _ = unsafe { h.DragEnter(self.win, data, &POINT { x: at.x, y: at.y }, how) };
        }
        if self.place.is_none() {
            with(|w| {
                if let Some(d) = w.now.as_mut().filter(|d| d.goods.is_none()) {
                    d.goods = goods;
                    Post::of(w.at).tell(KNOWN);
                }
            });
        }
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, at: &POINTL, how: *mut DROPEFFECT) -> Done {
        let how = self.may(how);
        if let Some(h) = &self.helper {
            // SAFETY: only numbers.
            let _ = unsafe { h.DragOver(&POINT { x: at.x, y: at.y }, how) };
        }
        Ok(())
    }

    fn DragLeave(&self) -> Done {
        if let Some(h) = &self.helper {
            // SAFETY: after it has come.
            let _ = unsafe { h.DragLeave() };
        }
        Ok(())
    }

    fn Drop(&self, what: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, at: &POINTL, how: *mut DROPEFFECT) -> Done {
        let data = what.ok()?;
        let how_now = self.may(how);
        if let Some(h) = &self.helper {
            // SAFETY: what Windows has just given.
            let _ = unsafe { h.Drop(data, &POINT { x: at.x, y: at.y }, how_now) };
        }
        let Some(place) = &self.place else { return Ok(()) };
        let all = match look(data) {
            Some(Goods::Promise) => made(data),
            Some(g) => vec![g],
            None => vec![],
        };
        if all.is_empty() || how_now == DROPEFFECT_NONE {
            // SAFETY: as in `may`.
            if let Some(how) = unsafe { how.as_mut() } {
                *how = DROPEFFECT_NONE;
            }
        }
        // Others may have been told of something meanwhile, but whoever drags waits for this.
        with(|w| {
            all.into_iter().for_each(|g| (w.news)(News::Dropped(place.get(), g)));
            w.over();
        });
        Ok(())
    }
}

fn kind(name: PCWSTR) -> u16 {
    // SAFETY: only a word that stays. The numbers are always below 65536.
    unsafe { RegisterClipboardFormatW(name) as u16 }
}

fn wants(format: u16, i: i32, how: i32) -> FORMATETC {
    FORMATETC { cfFormat: format, ptd: null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: i, tymed: how as u32 }
}

/// What it has of this kind, all at once.
fn bytes(data: &IDataObject, format: u16) -> Option<Vec<u8>> {
    let f = wants(format, -1, TYMED_HGLOBAL.0);
    // SAFETY: what it gives is given back.
    unsafe {
        if data.QueryGetData(&f) != S_OK {
            return None;
        }
        let mut m = data.GetData(&f).ok()?;
        let all = of_memory(&m);
        ReleaseStgMedium(&mut m);
        all
    }
}

/// # Safety
/// It is what a program has given, and not given back yet.
unsafe fn of_memory(m: &STGMEDIUM) -> Option<Vec<u8>> {
    // SAFETY: as much as there is, for as long as it is held.
    unsafe {
        let h = (m.tymed == TYMED_HGLOBAL.0 as u32).then_some(m.u.hGlobal)?;
        let p = GlobalLock(h).cast::<u8>();
        if p.is_null() {
            return None;
        }
        let all = std::slice::from_raw_parts(p, GlobalSize(h)).to_vec();
        let _ = GlobalUnlock(h);
        Some(all)
    }
}

fn letters(all: &[u8]) -> Vec<u16> {
    all.as_chunks::<2>().0.iter().map(|c| u16::from_ne_bytes(*c)).collect()
}

fn text(all: &[u8]) -> String {
    let all = letters(all);
    String::from_utf16_lossy(all.split(|c| *c == 0).next().unwrap_or_default())
}

/// Files on this computer, as Windows writes a list of them: where it begins, a place, whether it is in
/// its own letters, and then one name after the other, each with a zero behind it.
fn files(all: &[u8]) -> Vec<PathBuf> {
    let number = |at: usize| all.get(at..at + 4).map(|b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]));
    let (Some(from), Some(1..)) = (number(0), number(16)) else { return vec![] };
    let list = letters(all.get(from as usize..).unwrap_or_default());
    list.split(|c| *c == 0).take_while(|n| !n.is_empty()).map(|n| OsString::from_wide(n).into()).collect()
}

/// Files that are nowhere yet: the name of each, how large it is if that is known, and its number.
fn promised(data: &IDataObject) -> Vec<(String, Option<u64>, i32)> {
    let Some(all) = bytes(data, kind(CFSTR_FILEDESCRIPTORW)) else { return vec![] };
    let count = all.first_chunk::<4>().map_or(0, |b| u32::from_ne_bytes(*b)) as usize;
    let one = |(i, d): (usize, &[u8])| {
        // SAFETY: as long as one of them, and all of it are plain numbers.
        let d = unsafe { d.as_ptr().cast::<FILEDESCRIPTORW>().read_unaligned() };
        let has = |f: i32| d.dwFlags & f as u32 != 0;
        if has(FD_ATTRIBUTES.0) && d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
            return None;
        }
        let letters = d.cFileName;
        let called = String::from_utf16_lossy(letters.split(|c| *c == 0).next().unwrap_or_default());
        let size = has(FD_FILESIZE.0).then_some(u64::from(d.nFileSizeHigh) << 32 | u64::from(d.nFileSizeLow));
        Some((called, size, i as i32))
    };
    all.get(4..).unwrap_or_default().chunks_exact(size_of::<FILEDESCRIPTORW>()).take(count).enumerate().filter_map(one).collect()
}

/// What it is, if another device could take it.
fn look(data: &IDataObject) -> Option<Goods> {
    let there: Vec<PathBuf> = files(&bytes(data, CF_HDROP.0).unwrap_or_default()).into_iter().filter(|f| f.exists()).collect();
    if !there.is_empty() {
        return Some(Goods::Files(there));
    }
    let promised = promised(data);
    // Browsers make a small file of an address, too, for those who drop it on the desktop.
    let link = promised.first().and_then(|p| p.0.strip_suffix(".url"));
    if !promised.is_empty() && link.is_none() {
        return Some(Goods::Promise);
    }
    if let Some(url) = bytes(data, kind(CFSTR_INETURLW)).map(|b| text(&b)).filter(|u| is_page(u)) {
        return Some(Goods::Page { title: link.filter(|t| *t != url).unwrap_or_default().into(), url });
    }
    let t = bytes(data, CF_UNICODETEXT.0).filter(|b| b.len() <= 2 * MOST)?;
    of_text(&text(&t))
}

/// All that was promised. What the program cannot give is left out.
fn made(data: &IDataObject) -> Vec<Goods> {
    let one = |(called, size, i): (String, Option<u64>, i32)| {
        let r = get(data, i, size);
        let file = r.inspect_err(|e| tracing::warn!("something that was dragged here could not be had: {e:#}")).ok()?;
        Some(Goods::Made(Made { name: name(&called), file: Arc::new(file) }))
    };
    promised(data).into_iter().filter_map(one).collect()
}

fn get(data: &IDataObject, i: i32, size: Option<u64>) -> Result<File> {
    let mut file = passing()?;
    // SAFETY: what it gives is given back.
    unsafe {
        let mut m = data.GetData(&wants(kind(CFSTR_FILECONTENTS), i, TYMED_ISTREAM.0 | TYMED_HGLOBAL.0))?;
        let r = write(&m, size, &mut file);
        ReleaseStgMedium(&mut m);
        r?;
    }
    Ok(file)
}

/// # Safety
/// It is what a program has given, and not given back yet.
unsafe fn write(m: &STGMEDIUM, size: Option<u64>, to: &mut File) -> Result<()> {
    // SAFETY: as `m` says what it is.
    unsafe {
        if m.tymed == TYMED_ISTREAM.0 as u32 {
            let from = (*m.u.pstm).as_ref().context("there is nothing in it")?;
            let mut part = vec![0u8; 256 * 1024];
            loop {
                let mut n = 0;
                from.Read(part.as_mut_ptr().cast(), part.len() as u32, Some(&mut n)).ok()?;
                if n == 0 {
                    return Ok(());
                }
                to.write_all(&part[..n as usize])?;
            }
        }
        let all = of_memory(m).context("it came in an unknown way")?;
        // There may be more room than it takes.
        let n = size.map_or(all.len(), |s| all.len().min(s as usize));
        Ok(to.write_all(&all[..n])?)
    }
}

/// A file that is gone as soon as nobody has it open any more.
fn passing() -> Result<File> {
    let at = std::env::temp_dir().join(format!("wunoo-{}", wunoo_core::handoff::new_id()));
    let how = FILE_FLAG_DELETE_ON_CLOSE.0 | FILE_ATTRIBUTE_TEMPORARY.0;
    let f = OpenOptions::new().read(true).write(true).create_new(true).share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0).custom_flags(how).open(at);
    f.context("there is no place for it")
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{Read, Seek},
        thread,
    };

    use windows::Win32::{
        Foundation::DRAGDROP_S_DROP,
        System::Ole::{DoDragDrop, IDropSource, IDropSource_Impl},
        UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput},
        UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName},
    };
    use windows::core::{BOOL, HRESULT};

    use super::{super::paste, *};
    use crate::pair::two;

    #[test]
    fn a_list_of_files_as_windows_has_it() {
        let names = "C:\\a b\\ç.txt\0D:\\x\0\0";
        let mut all = vec![0u8; 20];
        (all[0], all[16]) = (20, 1);
        all.extend(names.encode_utf16().flat_map(u16::to_ne_bytes));
        assert_eq!(files(&all), [PathBuf::from("C:\\a b\\ç.txt"), PathBuf::from("D:\\x")]);
        assert!(files(&[]).is_empty() && files(&all[..19]).is_empty());
    }

    /// Whoever drags something, as every program does.
    #[implement(IDropSource)]
    struct Drags2;

    impl IDropSource_Impl for Drags2_Impl {
        fn QueryContinueDrag(&self, gone: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
            use windows::Win32::{Foundation::DRAGDROP_S_CANCEL, System::SystemServices::MK_LBUTTON};
            match () {
                _ if gone.as_bool() => DRAGDROP_S_CANCEL,
                _ if keys.0 & MK_LBUTTON.0 == 0 => DRAGDROP_S_DROP,
                _ => S_OK,
            }
        }

        fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
            windows::Win32::Foundation::DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    fn mouse(how: MOUSE_EVENT_FLAGS, dx: i32, dy: i32) {
        let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, dwFlags: how, ..Default::default() } } };
        // SAFETY: one of them.
        unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
    }

    /// The next test needs the button as well, also if this one fails.
    struct Up;

    impl Drop for Up {
        fn drop(&mut self) {
            if thread::panicking() {
                mouse(MOUSEEVENTF_LEFTUP, 0, 0);
            }
        }
    }

    /// With the real mouse of whoever runs it: files that are there, and one that comes only then.
    #[test]
    fn what_is_dragged_is_known_and_can_be_let_go_here() {
        let _mouse = super::super::MOUSE.lock();
        let _up = Up;
        let _ = tracing_subscriber::fmt().with_env_filter("wunoo=debug").with_test_writer().try_init();
        let t = std::env::temp_dir().join(format!("wunoo-drag-{}", std::process::id()));
        fs::create_dir_all(t.join("shared")).unwrap();
        // The Explorer never says such names as RUNNER~1.
        let long = t.canonicalize().unwrap();
        let t = PathBuf::from(long.to_str().unwrap().trim_start_matches(r"\\?\"));
        let file = t.join("Olá.txt");
        fs::write(&file, "what is in it").unwrap();
        let (a, b) = two(&t, false);
        let id = b.copy_files(std::slice::from_ref(&file)).unwrap();
        let there = paste::Pasted::new(a.clone(), PathBuf::new()).promise(paste::There { peer: b.id(), device: "Desk".into(), id });

        let (tx, news) = mpsc::channel();
        let d = Drags::new(move |n| drop(tx.send(n))).unwrap();
        let from = file.clone();
        let (begin, begins) = mpsc::channel::<bool>();
        thread::spawn(move || {
            // SAFETY: a thread and a window for this alone.
            unsafe {
                OleInitialize(None).unwrap();
                let own = Bare::unseen().unwrap();
                SetWindowPos(own.0, Some(HWND_TOPMOST), 100, 100, 60, 60, SWP_SHOWWINDOW).unwrap();
                let mut there = Some(there);
                for promise in begins {
                    let data: IDataObject = if promise {
                        paste::promise(there.take().unwrap())
                    } else {
                        let i: IShellItem = SHCreateItemFromParsingName(&super::super::wide(&from), None).unwrap();
                        i.BindToHandler(None, &BHID_DataObject).unwrap()
                    };
                    // As every program does: only once it has heard of the button. A click that comes later
                    // would take the mouse away from what is dragged.
                    let mut m = MSG::default();
                    while GetMessageW(&mut m, None, 0, 0).as_bool() && m.message != WM_LBUTTONDOWN {
                        DispatchMessageW(&m);
                    }
                    println!("it begins, a promise: {promise}");
                    let from: IDropSource = Drags2.into();
                    let mut how = DROPEFFECT_NONE;
                    let r = DoDragDrop(&data, &from, DROPEFFECT_COPY, &mut how);
                    println!("it ended with {r:?} and {how:?}");
                }
            }
        });
        for promise in [false, true] {
            // SAFETY: only numbers.
            unsafe { SetCursorPos(130, 130).unwrap() };
            thread::sleep(Duration::from_millis(200));
            begin.send(promise).unwrap();
            mouse(MOUSEEVENTF_LEFTDOWN, 0, 0);
            let next = || {
                // Somebody who drags something never keeps quite still.
                for i in 0..400 {
                    if let Ok(n) = news.recv_timeout(Duration::from_millis(20)) {
                        return n;
                    }
                    mouse(MOUSEEVENTF_MOVE, if i % 2 == 0 { 1 } else { -1 }, 0);
                }
                mouse(MOUSEEVENTF_LEFTUP, 0, 0);
                panic!("no news");
            };
            let News::Begun { goods, rooms, .. } = next() else { panic!("something else") };
            assert!(!rooms.is_empty());
            if promise {
                assert_eq!(goods, Goods::Promise);
            } else {
                assert_eq!(goods, Goods::Files(vec![file.clone()]));
            }
            d.places(vec![(7, (300, 300, 200, 100)), (9, (300, 420, 200, 100))], vec![]);
            // Until it is there, which takes a slow computer a while.
            let begin = std::time::Instant::now();
            loop {
                let (whose, is) = super::super::whose(400, 460);
                if whose == std::process::id() {
                    break;
                }
                assert!(begin.elapsed() < Duration::from_secs(10), "the places are not there, but {is}");
                thread::sleep(Duration::from_millis(20));
            }
            for _ in 0..30 {
                mouse(MOUSEEVENTF_MOVE, 9, 11);
                thread::sleep(Duration::from_millis(15));
            }
            // SAFETY: only numbers.
            unsafe { SetCursorPos(400, 460).unwrap() };
            for i in 0..20 {
                mouse(MOUSEEVENTF_MOVE, if i % 2 == 0 { 1 } else { -1 }, 0);
                thread::sleep(Duration::from_millis(20));
            }
            mouse(MOUSEEVENTF_LEFTUP, 0, 0);
            let g = loop {
                match next() {
                    News::At(..) => {}
                    News::Dropped(place, g) => {
                        assert_eq!(place, 9);
                        break g;
                    }
                    _ => panic!("something else"),
                }
            };
            match g {
                Goods::Files(f) => assert_eq!(f, [file.clone()]),
                Goods::Made(m) => {
                    let mut s = String::new();
                    let mut f = m.file.try_clone().unwrap();
                    f.rewind().unwrap();
                    f.read_to_string(&mut s).unwrap();
                    assert_eq!((m.name.as_str(), s.as_str()), ("Olá.txt", "what is in it"));
                }
                g => panic!("{g:?}"),
            }
            assert!(matches!(next(), News::Over));
            d.places(vec![], vec![]);
        }
        drop((d, a, b));
        let _ = fs::remove_dir_all(t);
    }
}
