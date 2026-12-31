//! Files that were copied on another device, for whoever pastes them here. Nothing comes over before
//! that. Windows can take files that are not on any disk: it asks for their names first, and then
//! reads one after the other, and shows how far it is. So what is pasted is only written once, where it
//! is wanted. Programs that take nothing but files on a disk cannot paste them.

use std::{
    ffi::c_void,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    thread,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use parking_lot::Mutex;
use windows::{
    Win32::{
        Foundation::{
            CLIPBRD_E_CANT_OPEN, DV_E_FORMATETC, DV_E_LINDEX, E_FAIL, E_NOTIMPL, E_POINTER, FILETIME, GlobalFree, HGLOBAL, LRESULT, OLE_E_ADVISENOTSUPPORTED,
            S_FALSE, S_OK, STG_E_ACCESSDENIED, STG_E_INVALIDFUNCTION, STG_E_READFAULT,
        },
        Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL},
        System::{
            Com::{
                CoTaskMemAlloc, DATADIR_GET, DVASPECT_CONTENT, FORMATETC, IAdviseSink, IBindCtx, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA,
                ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE, STATFLAG, STATFLAG_NONAME, STATSTG, STGC, STGM_READ, STGMEDIUM, STGMEDIUM_0,
                STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET, TYMED_HGLOBAL, TYMED_ISTREAM,
            },
            DataExchange::RegisterClipboardFormatW,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::{DROPEFFECT_COPY, OleInitialize, OleSetClipboard},
        },
        UI::{
            Shell::{
                CFSTR_FILECONTENTS, CFSTR_FILEDESCRIPTORW, CFSTR_PREFERREDDROPEFFECT, FD_ATTRIBUTES, FD_FILESIZE, FD_PROGRESSUI, FD_UNICODE, FD_WRITESTIME,
                FILEDESCRIPTORW, IDataObjectAsyncCapability, IDataObjectAsyncCapability_Impl, SHCreateStdEnumFmtEtc,
            },
            WindowsAndMessaging::WM_APP,
        },
    },
    core::{BOOL, HRESULT, PCWSTR, PWSTR, Ref, implement},
};
use wunoo_core::{FarFile, Node, copied_place, safe_path};

use super::post::{self, Post};

const PUT: u32 = WM_APP + 1;
/// Other programs may have the clipboard at the same moment.
const TRIES: u32 = 20;
const AGAIN: Duration = Duration::from_millis(30);
/// So long a device that was there may give no sign of life.
const PATIENCE: Duration = Duration::from_secs(15);
/// Windows wants to know all of them before it begins.
const MOST: usize = 20_000;
/// With the zero at the end.
const NAME: usize = 260;

/// Which files, and on which device.
#[derive(Clone, PartialEq)]
pub struct There {
    pub peer: String,
    pub device: String,
    pub id: String,
}

pub struct Pasted {
    node: Arc<Node>,
}

impl Pasted {
    /// There is no need for a place on a disk here.
    pub fn new(node: Arc<Node>, _: PathBuf) -> Arc<Self> {
        Arc::new(Self { node })
    }

    /// For the clipboard.
    pub fn promise(self: &Arc<Self>, there: There) -> Files {
        Files { node: self.node.clone(), there }
    }

    pub fn sleeps(&self, _: bool) {}
}

pub struct Files {
    node: Arc<Node>,
    there: There,
}

/// One of them, or a folder.
#[derive(Debug, Clone, PartialEq)]
struct One {
    /// On the other device.
    place: String,
    /// Here, with the folders above it.
    name: String,
    folder: bool,
    size: u64,
    modified_ms: u64,
}

impl Files {
    /// A folder comes before what is in it.
    fn all(&self) -> Result<Vec<One>> {
        let top = copied_place(&self.there.id);
        let mut all = vec![];
        let mut left = vec![(top, String::new())];
        while let Some((place, within)) = left.pop() {
            let seen = self.node.runtime().block_on(self.node.look_there(&self.there.peer, &place, 0, PATIENCE))?;
            let seen = seen.context("the device said nothing about them")?;
            for e in seen.entries {
                // A device may give names that Windows does not know, or that lead somewhere else.
                let own = safe_path(&e.name).join("_");
                let name = if within.is_empty() { own } else { format!("{within}\\{own}") };
                ensure!(name.encode_utf16().count() < NAME, "its name is too long for Windows: {name}");
                ensure!(all.len() < MOST, "there are more than {MOST} of them");
                let place = format!("{place}/{}", e.name);
                if e.folder {
                    left.push((place.clone(), name.clone()));
                }
                all.push(One { place, name, folder: e.folder, size: e.size, modified_ms: e.modified_ms });
            }
        }
        ensure!(!all.is_empty(), "nothing is there any more");
        Ok(all)
    }
}

/// The clipboard of the shell. It belongs to one thread, which also answers whoever pastes.
pub struct Board {
    to: mpsc::Sender<Files>,
    post: Post,
}

impl Board {
    pub fn open() -> Result<Self> {
        let (to, new) = mpsc::channel::<Files>();
        let post = post::open("clipboard-files", move |_| {
            // SAFETY: for this thread, which stays as long as the program runs.
            unsafe { OleInitialize(None)? };
            Ok(Box::new(move |_, what, _, _| {
                if what != PUT {
                    return None;
                }
                if let Some(files) = new.try_iter().last()
                    && let Err(e) = put(files)
                {
                    tracing::warn!("cannot set the clipboard: {e:#}");
                }
                Some(LRESULT(0))
            }))
        })?;
        Ok(Self { to, post })
    }

    pub fn put(&self, files: Files) {
        if self.to.send(files).is_ok() {
            self.post.tell(PUT);
        }
    }
}

/// As every program of Windows takes it.
pub(super) fn promise(files: Files) -> IDataObject {
    Promise { files, formats: Formats::new(), all: Mutex::default(), busy: AtomicBool::new(false) }.into()
}

fn put(files: Files) -> Result<()> {
    let o = promise(files);
    let mut n = 0;
    loop {
        // SAFETY: in the thread that has called OleInitialize.
        match unsafe { OleSetClipboard(&o) } {
            Err(e) if e.code() == CLIPBRD_E_CANT_OPEN && n < TRIES => n += 1,
            r => return Ok(r?),
        }
        thread::sleep(AGAIN);
    }
}

#[derive(Clone, Copy)]
struct Formats {
    names: u16,
    contents: u16,
    effect: u16,
}

impl Formats {
    fn new() -> Self {
        // SAFETY: only words that stay. The numbers are always below 65536.
        let of = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) } as u16;
        Self { names: of(CFSTR_FILEDESCRIPTORW), contents: of(CFSTR_FILECONTENTS), effect: of(CFSTR_PREFERREDDROPEFFECT) }
    }

    fn all(&self) -> [FORMATETC; 3] {
        [(self.names, TYMED_HGLOBAL.0), (self.contents, TYMED_ISTREAM.0), (self.effect, TYMED_HGLOBAL.0)].map(|(format, how)| FORMATETC {
            cfFormat: format,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: how as u32,
        })
    }
}

#[implement(IDataObject, IDataObjectAsyncCapability)]
struct Promise {
    files: Files,
    formats: Formats,
    /// Once somebody has asked.
    all: Mutex<Option<Arc<Vec<One>>>>,
    busy: AtomicBool,
}

impl Promise {
    fn known(&self) -> windows::core::Result<Arc<Vec<One>>> {
        let mut all = self.all.lock();
        if let Some(a) = &*all {
            return Ok(a.clone());
        }
        let new = self.files.all().map(Arc::new).map_err(|e| {
            tracing::warn!("what was copied on {} cannot be pasted: {e:#}", self.files.there.device);
            E_FAIL
        })?;
        Ok(all.insert(new).clone())
    }
}

/// Memory that whoever gets it gives back.
fn memory(bytes: &[u8]) -> windows::core::Result<STGMEDIUM> {
    // SAFETY: as much as is written, and only while it is held.
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let p = GlobalLock(h).cast::<u8>();
        if p.is_null() {
            let _ = GlobalFree(Some(h));
            return Err(E_FAIL.into());
        }
        p.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        let _ = GlobalUnlock(h);
        Ok(medium(TYMED_HGLOBAL.0, STGMEDIUM_0 { hGlobal: HGLOBAL(h.0) }))
    }
}

fn medium(how: i32, u: STGMEDIUM_0) -> STGMEDIUM {
    STGMEDIUM { tymed: how as u32, u, pUnkForRelease: std::mem::ManuallyDrop::new(None) }
}

/// Windows counts tenths of a microsecond since 1601.
fn time(ms: u64) -> FILETIME {
    let t = (ms + 11_644_473_600_000).saturating_mul(10_000);
    FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }
}

/// How many there are, and then one after the other.
fn names(all: &[One]) -> Vec<u8> {
    let mut out = (all.len() as u32).to_ne_bytes().to_vec();
    for o in all {
        let mut d = FILEDESCRIPTORW {
            dwFlags: (FD_UNICODE.0 | FD_PROGRESSUI.0 | FD_ATTRIBUTES.0) as u32,
            dwFileAttributes: if o.folder { FILE_ATTRIBUTE_DIRECTORY.0 } else { FILE_ATTRIBUTE_NORMAL.0 },
            ..Default::default()
        };
        if !o.folder {
            d.dwFlags |= FD_FILESIZE.0 as u32;
            (d.nFileSizeHigh, d.nFileSizeLow) = ((o.size >> 32) as u32, o.size as u32);
        }
        if o.modified_ms > 0 {
            d.dwFlags |= FD_WRITESTIME.0 as u32;
            d.ftLastWriteTime = time(o.modified_ms);
        }
        let mut name = [0; NAME];
        name.iter_mut().zip(o.name.encode_utf16().take(NAME - 1)).for_each(|(to, c)| *to = c);
        d.cFileName = name;
        // SAFETY: plain numbers with nothing between them.
        out.extend_from_slice(unsafe { std::slice::from_raw_parts((&raw const d).cast::<u8>(), size_of::<FILEDESCRIPTORW>()) });
    }
    out
}

impl IDataObject_Impl for Promise_Impl {
    fn GetData(&self, what: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        // SAFETY: whoever asks gives one.
        let what = unsafe { what.as_ref() }.ok_or(E_POINTER)?;
        let f = self.formats;
        let how = |t: i32| what.tymed & t as u32 != 0;
        if what.cfFormat == f.effect && how(TYMED_HGLOBAL.0) {
            return memory(&DROPEFFECT_COPY.0.to_ne_bytes());
        }
        if what.cfFormat == f.names && how(TYMED_HGLOBAL.0) {
            return memory(&names(&self.known()?));
        }
        if what.cfFormat == f.contents && how(TYMED_ISTREAM.0) {
            let all = self.known()?;
            // Some do not say which one if there is only one.
            let one = all.get(what.lindex.max(0) as usize).filter(|o| !o.folder).ok_or(DV_E_LINDEX)?;
            let file = self.files.node.open_there(&self.files.there.peer, &one.place);
            let s: IStream = Reading { node: self.files.node.clone(), peer: self.files.there.peer.clone(), file, one: one.clone(), at: Mutex::new(0) }.into();
            return Ok(medium(TYMED_ISTREAM.0, STGMEDIUM_0 { pstm: std::mem::ManuallyDrop::new(Some(s)) }));
        }
        Err(DV_E_FORMATETC.into())
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows::core::Result<()> {
        Err(DV_E_FORMATETC.into())
    }

    fn QueryGetData(&self, what: *const FORMATETC) -> HRESULT {
        // SAFETY: whoever asks gives one.
        let Some(what) = (unsafe { what.as_ref() }) else { return E_POINTER };
        if self.formats.all().iter().any(|f| f.cfFormat == what.cfFormat && f.tymed & what.tymed != 0) { S_OK } else { DV_E_FORMATETC }
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, out: *mut FORMATETC) -> HRESULT {
        // SAFETY: whoever asks gives room for it.
        if let Some(out) = unsafe { out.as_mut() } {
            out.ptd = std::ptr::null_mut();
        }
        E_NOTIMPL
    }

    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, way: u32) -> windows::core::Result<IEnumFORMATETC> {
        if way != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        // SAFETY: it makes a copy.
        unsafe { SHCreateStdEnumFmtEtc(&self.formats.all()) }
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> windows::core::Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _: u32) -> windows::core::Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

/// So the window in which somebody pastes them does not stand still until all are there.
impl IDataObjectAsyncCapability_Impl for Promise_Impl {
    fn SetAsyncMode(&self, _: BOOL) -> windows::core::Result<()> {
        Ok(())
    }

    fn GetAsyncMode(&self) -> windows::core::Result<BOOL> {
        Ok(true.into())
    }

    fn StartOperation(&self, _: Ref<IBindCtx>) -> windows::core::Result<()> {
        self.busy.store(true, Relaxed);
        Ok(())
    }

    fn InOperation(&self) -> windows::core::Result<BOOL> {
        Ok(self.busy.load(Relaxed).into())
    }

    fn EndOperation(&self, _: HRESULT, _: Ref<IBindCtx>, _: u32) -> windows::core::Result<()> {
        self.busy.store(false, Relaxed);
        Ok(())
    }
}

/// A file over there, as it is read.
#[implement(IStream)]
struct Reading {
    node: Arc<Node>,
    peer: String,
    file: FarFile,
    one: One,
    at: Mutex<u64>,
}

impl Reading {
    /// As much as fits, unless the file ends. One that ends before it should is not taken for whole.
    fn fill(&self, to: &mut [u8]) -> windows::core::Result<usize> {
        let mut at = self.at.lock();
        let much = (self.one.size.saturating_sub(*at)).min(to.len() as u64) as usize;
        let mut n = 0;
        while n < much {
            let got = self.node.runtime().block_on(self.file.read_within(*at, much - n, PATIENCE));
            let got = got.map_err(|e| {
                tracing::warn!("{} cannot be read any further: {e}", self.one.name);
                STG_E_READFAULT
            })?;
            if got.is_empty() {
                return Err(STG_E_READFAULT.into());
            }
            to[n..n + got.len()].copy_from_slice(&got);
            n += got.len();
            *at += got.len() as u64;
        }
        Ok(n)
    }
}

impl ISequentialStream_Impl for Reading_Impl {
    fn Read(&self, to: *mut c_void, much: u32, done: *mut u32) -> HRESULT {
        if to.is_null() {
            return E_POINTER;
        }
        // SAFETY: whoever asks has as much room as they say.
        let r = self.fill(unsafe { std::slice::from_raw_parts_mut(to.cast(), much as usize) });
        if let Some(done) = unsafe { done.as_mut() } {
            *done = *r.as_ref().unwrap_or(&0) as u32;
        }
        match r {
            Ok(n) if n < much as usize => S_FALSE,
            Ok(_) => S_OK,
            Err(e) => e.code(),
        }
    }

    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for Reading_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, now: *mut u64) -> windows::core::Result<()> {
        let mut at = self.at.lock();
        let from = match from {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => *at,
            STREAM_SEEK_END => self.one.size,
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        *at = from.checked_add_signed(by).ok_or(STG_E_INVALIDFUNCTION)?;
        // SAFETY: room for it, or none.
        if let Some(now) = unsafe { now.as_mut() } {
            *now = *at;
        }
        Ok(())
    }

    fn SetSize(&self, _: u64) -> windows::core::Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }

    fn CopyTo(&self, to: Ref<IStream>, much: u64, read: *mut u64, written: *mut u64) -> windows::core::Result<()> {
        let to = to.ok()?;
        let mut room = vec![0; 256 * 1024];
        let mut all = 0u64;
        while all < much {
            let n = self.fill(&mut room[..(much - all).min(256 * 1024) as usize])?;
            if n == 0 {
                break;
            }
            let mut from = 0;
            while from < n {
                let mut done = 0;
                // SAFETY: as much as is there.
                unsafe { to.Write(room[from..n].as_ptr().cast(), (n - from) as u32, Some(&mut done)) }.ok()?;
                if done == 0 {
                    return Err(E_FAIL.into());
                }
                from += done as usize;
            }
            all += n as u64;
        }
        for out in [read, written] {
            // SAFETY: room for it, or none.
            if let Some(out) = unsafe { out.as_mut() } {
                *out = all;
            }
        }
        Ok(())
    }

    fn Commit(&self, _: &STGC) -> windows::core::Result<()> {
        Ok(())
    }

    fn Revert(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> windows::core::Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> windows::core::Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn Stat(&self, out: *mut STATSTG, how: &STATFLAG) -> windows::core::Result<()> {
        let mut name = PWSTR::null();
        if *how != STATFLAG_NONAME {
            let w: Vec<u16> = self.one.name.encode_utf16().chain([0]).collect();
            // SAFETY: as much as is written. Whoever asked gives it back.
            unsafe {
                let p = CoTaskMemAlloc(w.len() * 2).cast::<u16>();
                if p.is_null() {
                    return Err(E_FAIL.into());
                }
                p.copy_from_nonoverlapping(w.as_ptr(), w.len());
                name = PWSTR(p);
            }
        }
        let s = STATSTG {
            pwcsName: name,
            r#type: STGTY_STREAM.0 as u32,
            cbSize: self.one.size,
            mtime: time(self.one.modified_ms),
            grfMode: STGM_READ,
            ..Default::default()
        };
        // SAFETY: whoever asks gives room for it.
        unsafe { out.as_mut() }.map(|out| *out = s).ok_or(E_POINTER.into())
    }

    fn Clone(&self) -> windows::core::Result<IStream> {
        let file = self.node.open_there(&self.peer, &self.one.place);
        Ok(Reading { node: self.node.clone(), peer: self.peer.clone(), file, one: self.one.clone(), at: Mutex::new(*self.at.lock()) }.into())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use windows::Win32::{
        Foundation::CLIPBRD_E_CANT_OPEN,
        System::{
            DataExchange::{CountClipboardFormats, GetClipboardOwner, GetClipboardSequenceNumber},
            Ole::{OleGetClipboard, ReleaseStgMedium},
        },
        UI::WindowsAndMessaging::GetClassNameW,
    };

    use super::*;
    use crate::pair::two;

    /// As the Explorer does it, only quicker. Nothing else copies something meanwhile, see
    /// `clipboard.rs`.
    #[test]
    fn what_was_copied_there_can_be_pasted_here() {
        let _one = super::super::COPIES.lock();
        let t = std::env::temp_dir().join(format!("wunoo-paste-{}", std::process::id()));
        let work = t.join("work");
        fs::create_dir_all(work.join("in/deep")).unwrap();
        fs::create_dir_all(t.join("shared")).unwrap();
        let big: Vec<u8> = (0..3_000_001u64).map(|i| (i.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as u8).collect();
        fs::write(work.join("in/a ä b.bin"), &big).unwrap();
        fs::write(work.join("none.txt"), "").unwrap();
        let (a, b) = two(&t, false);
        let there = |id| There { peer: b.id(), device: "Desk".into(), id };
        let id = b.copy_files(&[work.clone(), work.join("none.txt")]).unwrap();
        let pasted = Pasted::new(a.clone(), PathBuf::new());
        let board = Board::open().unwrap();
        board.put(pasted.promise(there(id)));

        // SAFETY: this thread is only for this test, and gives back what it gets.
        unsafe {
            OleInitialize(None).unwrap();
            let f = Formats::new();
            let ask = |format, how: i32, i| FORMATETC { cfFormat: format, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: i, tymed: how as u32 };
            let end = std::time::Instant::now() + Duration::from_secs(10);
            let o = loop {
                if let Ok(o) = OleGetClipboard()
                    && o.QueryGetData(&ask(f.names, TYMED_HGLOBAL.0, -1)) == S_OK
                {
                    break o;
                }
                assert!(std::time::Instant::now() < end, "nothing to paste");
                thread::sleep(AGAIN);
            };
            // Another program may just be looking at it. Everybody asks again then. Twice Windows also
            // said that there are no files, right after it had said that there are. Nobody knows why, so
            // it is told whose the clipboard is by then, and whether that is still the same one.
            let number = GetClipboardSequenceNumber();
            let get = |what: &FORMATETC| loop {
                match OleGetClipboard().and_then(|o| o.GetData(what)) {
                    Err(e) if [CLIPBRD_E_CANT_OPEN, DV_E_FORMATETC].contains(&e.code()) && std::time::Instant::now() < end => {
                        let mut class = [0; 64];
                        let n = GetClipboardOwner().map_or(0, |w| GetClassNameW(w, &mut class)) as usize;
                        let (now, owner) = (GetClipboardSequenceNumber(), String::from_utf16_lossy(&class[..n]));
                        println!("asks again for {} of {}: {:x}, it was number {number} and is {now}, of {owner:?} with {} formats", what.lindex, what.cfFormat, e.code().0, CountClipboardFormats());
                        thread::sleep(AGAIN);
                    }
                    m => break m.unwrap(),
                }
            };
            let mut m = get(&ask(f.names, TYMED_HGLOBAL.0, -1));
            let p = GlobalLock(m.u.hGlobal).cast::<u8>();
            let n = p.cast::<u32>().read_unaligned() as usize;
            let all: Vec<_> = (0..n)
                .map(|i| {
                    let d = p.add(4 + i * size_of::<FILEDESCRIPTORW>()).cast::<FILEDESCRIPTORW>().read_unaligned();
                    let name = d.cFileName;
                    let name = String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap()]);
                    (name, d.dwFileAttributes == FILE_ATTRIBUTE_DIRECTORY.0, d.nFileSizeLow)
                })
                .collect();
            let _ = GlobalUnlock(m.u.hGlobal);
            ReleaseStgMedium(&mut m);
            let mut names: Vec<_> = all.iter().map(|(n, folder, size)| (n.as_str(), *folder, *size)).collect();
            names.sort();
            let want = [("none.txt", false, 0), ("work", true, 0), ("work\\in", true, 0), ("work\\in\\a ä b.bin", false, 3_000_001), ("work\\in\\deep", true, 0), ("work\\none.txt", false, 0)];
            assert_eq!(names, want);
            // Folders are made before anything is put into them.
            let at = |name: &str| all.iter().position(|a| a.0 == name).unwrap();
            assert!(at("work") < at("work\\in") && at("work\\in") < at("work\\in\\deep"));

            let mut m = get(&ask(f.contents, TYMED_ISTREAM.0, at("work\\in\\a ä b.bin") as i32));
            let s = (*m.u.pstm).clone().unwrap();
            let mut got = vec![];
            let mut room = vec![0u8; 700_000];
            loop {
                let mut n = 0;
                s.Read(room.as_mut_ptr().cast(), room.len() as u32, Some(&mut n)).ok().unwrap();
                got.extend_from_slice(&room[..n as usize]);
                if n == 0 {
                    break;
                }
            }
            assert!(got == big, "{} bytes", got.len());
            s.Seek(-1, STREAM_SEEK_END, None).unwrap();
            s.Read(room.as_mut_ptr().cast(), 10, None).ok().unwrap();
            assert_eq!(room[0], big[3_000_000]);
            ReleaseStgMedium(&mut m);
            assert!(o.GetData(&ask(f.contents, TYMED_ISTREAM.0, at("work") as i32)).is_err());
        }
        // What nobody knows any more is not pasted as something empty.
        assert!(pasted.promise(there("other".into())).all().is_err());
        fs::remove_dir_all(t).unwrap_or_default();
    }

    #[test]
    fn days_are_the_same_here() {
        let t = time(1_000);
        // The first second of 1970, as Windows counts.
        assert_eq!((u64::from(t.dwHighDateTime) << 32) + u64::from(t.dwLowDateTime), 116_444_736_010_000_000);
    }
}
