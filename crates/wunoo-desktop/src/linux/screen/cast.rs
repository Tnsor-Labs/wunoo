//! Pictures of one monitor from PipeWire, where the desktop puts them once somebody has allowed it.

use std::{
    collections::HashMap,
    ffi::{CStr, c_char, c_int, c_void},
    os::fd::OwnedFd,
    ptr,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use parking_lot::{Condvar, Mutex};
use wunoo_core::say;

use super::{Film, grab::Taken, va::{Chip, Surface}};
use crate::film::{Area, News, Source, pointer::{self, Mouse, Shape}};
use crate::linux::pipewire::*;

/// The ways in which graphics chips store pictures that video can be made of, as the kernel calls
/// them: those of Intel, the best one first, and line by line, which all can.
const STORED: [u64; 4] = [0x0100_0000_0000_0009, 0x0100_0000_0000_0002, 0x0100_0000_0000_0001, 0];

#[repr(C)]
#[derive(Clone, Copy)]
struct CursorMeta {
    id: u32,
    flags: u32,
    at: (i32, i32),
    hot: (i32, i32),
    bitmap: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BitmapMeta {
    format: u32,
    size: (u32, u32),
    stride: i32,
    offset: u32,
}

static EVENTS: Events = Events::new(on_state, Some(on_param), Some(on_remove), on_process);

// The numbers are those of its headers.
pub(super) const BUFFERS: u32 = 5;
const META: u32 = 6;

pub(super) const VIDEO: u32 = 2;
pub(super) const PIXELS: u32 = 0x20001;
const MODIFIER: u32 = 0x20002;
pub(super) const SIZE: u32 = 0x20003;
pub(super) const RATE: u32 = 0x20004;
const MOST_RATE: u32 = 0x20005;

const RGBX: u32 = 7;
const BGRX: u32 = 8;
const RGBA: u32 = 11;
const BGRA: u32 = 12;

const HEADER_META: u32 = 1;
const CURSOR_META: u32 = 5;
pub(super) const MEMORY: u32 = 1;
pub(super) const MEMORY_FD: u32 = 2;
pub(super) const DMABUF: u32 = 3;
const CORRUPTED: i32 = 1;

const MANDATORY: u32 = 1 << 3;
const LEFT_OPEN: u32 = 1 << 4;

/// Pointers are not larger than that.
const LARGEST: u32 = 1024;

/// What one with such sides takes, with what is said about it.
const fn pointer_bytes(side: u32) -> u32 {
    size_of::<CursorMeta>() as u32 + size_of::<BitmapMeta>() as u32 + side * side * 4
}

fn long(v: u64) -> [u32; 2] {
    let b = v.to_ne_bytes();
    [u32::from_ne_bytes(b[..4].try_into().unwrap()), u32::from_ne_bytes(b[4..].try_into().unwrap())]
}

/// Which pictures can be used here: those that stay in the card, stored in one of these ways, or
/// any in memory. A monitor that is only made for this gets the size that is wanted here.
fn format(modifiers: &[u64], size: Option<(u32, u32)>, most: u32) -> Vec<u64> {
    let mut p = Pod::new(A_FORMAT, FORMATS).with(MEDIA, 0, &one(ID, &[VIDEO])).with(SUBTYPE, 0, &one(ID, &[RAW]));
    if modifiers.is_empty() {
        p = p.with(PIXELS, 0, &choice(ONE_OF, ID, &[&[BGRX], &[BGRX], &[BGRA], &[RGBX], &[RGBA]]));
    } else {
        p = p.with(PIXELS, 0, &choice(ONE_OF, ID, &[&[BGRX], &[BGRX], &[BGRA]]));
        let all: Vec<[u32; 2]> = modifiers.first().into_iter().chain(modifiers).map(|m| long(*m)).collect();
        let all: Vec<&[u32]> = all.iter().map(|m| &m[..]).collect();
        p = p.with(MODIFIER, MANDATORY | LEFT_OPEN, &choice(ONE_OF, LONG, &all));
    }
    // Where both sides name a range, the desktop's own wish counts.
    let (size, most) = match size {
        Some((w, h)) => (one(RECTANGLE, &[w, h]), one(FRACTION, &[most, 1])),
        None => (choice(RANGE, RECTANGLE, &[&[1920, 1080], &[1, 1], &[16384, 16384]]), choice(RANGE, FRACTION, &[&[most, 1], &[1, 1], &[1000, 1]])),
    };
    p.with(SIZE, 0, &size)
        .with(RATE, 0, &choice(RANGE, FRACTION, &[&[0, 1], &[0, 1], &[1000, 1]]))
        .with(MOST_RATE, 0, &most)
        .done()
}

/// What to know of a format that was agreed on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Agreed {
    pub size: (u32, u32),
    pub pixels: u32,
    pub modifier: Option<u64>,
    /// How they are packed, if they are.
    pub subtype: u32,
}

/// SAFETY: `p` is an object of theirs.
pub(super) unsafe fn agreed(p: *const c_void) -> Option<Agreed> {
    // SAFETY: it says itself how long it is.
    let all = unsafe {
        let p = p.cast::<u32>();
        std::slice::from_raw_parts(p, (*p as usize + 8) / 4)
    };
    let (mut size, mut pixels, mut modifier, mut subtype, mut i) = (None, 0, None, RAW, 4);
    while i + 4 <= all.len() {
        let (key, len, kind) = (all[i], all[i + 2] as usize, all[i + 3]);
        let mut v = all.get(i + 4..i + 4 + len / 4)?;
        if kind == CHOICE {
            v = v.get(4..)?;
        }
        match key {
            SIZE => size = Some((*v.first()?, *v.get(1)?)),
            PIXELS => pixels = *v.first()?,
            SUBTYPE => subtype = *v.first()?,
            MODIFIER => modifier = Some(u64::from(*v.first()?) | u64::from(*v.get(1)?) << 32),
            _ => {}
        }
        i += 4 + len.next_multiple_of(8) / 4;
    }
    Some(Agreed { size: size?, pixels, modifier, subtype })
}

/// Where the pointer is, and what it looks like.
#[derive(Default)]
struct Pointer {
    /// In dots of the picture; none if it is on another monitor.
    at: Option<(i32, i32)>,
    shape: Option<Shape>,
    /// Counts the changes, and those of its shape.
    n: u64,
    shapes: u64,
}

#[derive(Default)]
struct State {
    agreed: Option<Agreed>,
    /// How often that has changed.
    times: u32,
    /// One that nobody has looked at yet.
    latest: Option<*mut Buffer>,
    /// When the last one came.
    came: Option<Instant>,
    /// The one that is looked at.
    held: Option<*mut Buffer>,
    /// They do not exist any more.
    gone: Vec<usize>,
    failed: Option<String>,
    pointer: Pointer,
}
// SAFETY: the pointers in it are only followed while the loop of PipeWire stands still.
unsafe impl Send for State {}

struct Shared {
    lib: &'static Lib,
    stream: Mutex<*mut c_void>,
    state: Mutex<State>,
    told: Condvar,
}
// SAFETY: `stream` is only used from the loop, or while it stands still.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

extern "C" fn on_state(d: *mut c_void, _: c_int, now: c_int, why: *const c_char) {
    // SAFETY: `d` is what was given with the listener, which lives longer than the stream.
    let me = unsafe { &*d.cast::<Shared>() };
    if now != FAILED && now != STOPPED {
        return;
    }
    let why = if why.is_null() { "it has ended".into() } else { unsafe { CStr::from_ptr(why) }.to_string_lossy().into_owned() };
    me.state.lock().failed.get_or_insert(why);
    me.told.notify_all();
}

extern "C" fn on_param(d: *mut c_void, id: u32, p: *const c_void) {
    if id != FORMAT || p.is_null() {
        return;
    }
    // SAFETY: as above, and `p` is an object as long as this runs.
    let (me, Some(a)) = (unsafe { &*d.cast::<Shared>() }, unsafe { agreed(p) }) else { return };
    {
        let mut s = me.state.lock();
        s.agreed = Some(a);
        s.times += 1;
    }
    tracing::debug!(?a, "screen: agreed on pictures");
    let kinds = if a.modifier.is_some() { 1 << DMABUF } else { 1 << MEMORY | 1 << MEMORY_FD };
    let all = [
        Pod::new(0x40004, BUFFERS)
            // One is looked at, one is the next, and one is drawn. Each move of the pointer takes one, too, and GNOME
            // leaves out what has changed for good if there is none for it at that moment.
            .with(1, 0, &choice(RANGE, INT, &[&[8], &[3], &[16]]))
            .with(6, 0, &choice(FLAGS, INT, &[&[kinds]]))
            .done(),
        Pod::new(0x40005, META).with(1, 0, &one(ID, &[HEADER_META])).with(2, 0, &one(INT, &[32])).done(),
        Pod::new(0x40005, META)
            .with(1, 0, &one(ID, &[CURSOR_META]))
            .with(2, 0, &choice(RANGE, INT, &[&[pointer_bytes(64)], &[pointer_bytes(1)], &[pointer_bytes(LARGEST)]]))
            .done(),
    ];
    let mut at: Vec<*const c_void> = all.iter().map(|p| p.as_ptr().cast()).collect();
    let stream = *me.stream.lock();
    // SAFETY: they are copied before it returns.
    unsafe { (me.lib.pw_stream_update_params)(stream, at.as_mut_ptr(), at.len() as u32) };
}

extern "C" fn on_remove(d: *mut c_void, b: *mut Buffer) {
    // SAFETY: as above.
    let me = unsafe { &*d.cast::<Shared>() };
    let s = &mut *me.state.lock();
    s.gone.push(b as usize);
    for place in [&mut s.latest, &mut s.held] {
        // Only taken out: it must not be given back.
        place.take_if(|p| *p == b);
    }
}

extern "C" fn on_process(d: *mut c_void) {
    // SAFETY: as above.
    let me = unsafe { &*d.cast::<Shared>() };
    let stream = *me.stream.lock();
    let mut s = me.state.lock();
    let mut news = false;
    loop {
        // SAFETY: what it gives is there until it is given back.
        let b = unsafe { (me.lib.pw_stream_dequeue_buffer)(stream) };
        if b.is_null() {
            break;
        }
        let whole = unsafe {
            news |= s.pointer.learn(&*(*b).is);
            (*(*b).is).is_picture()
        };
        let back = if whole { s.latest.replace(b) } else { Some(b) };
        if whole {
            s.came = Some(Instant::now());
            tracing::trace!(b = ?b, "screen: a picture comes");
        }
        news |= whole;
        if let Some(b) = back {
            unsafe { (me.lib.pw_stream_queue_buffer)(stream, b) };
        }
    }
    drop(s);
    if news {
        me.told.notify_all();
    }
}

impl Parts {
    unsafe fn is_picture(&self) -> bool {
        let Some(d) = unsafe { self.data() }.first() else { return false };
        let c = unsafe { *d.chunk };
        // Only the pointer has moved.
        c.flags & CORRUPTED == 0 && (c.size > 0 || d.kind == DMABUF)
    }
}

/// SAFETY: `T` is made of numbers only.
unsafe fn read<T: Copy>(b: &[u8], at: usize) -> Option<T> {
    let part = b.get(at..at.checked_add(size_of::<T>())?)?;
    Some(unsafe { ptr::read_unaligned(part.as_ptr().cast()) })
}

impl Pointer {
    /// SAFETY: as for `Parts::data`.
    unsafe fn learn(&mut self, b: &Parts) -> bool {
        let Some(m) = (unsafe { b.meta(CURSOR_META) }) else { return false };
        let Some(c) = (unsafe { read::<CursorMeta>(m, 0) }) else { return false };
        let at = (c.id != 0).then_some(c.at);
        let mut news = std::mem::replace(&mut self.at, at) != at;
        if c.id != 0 && c.bitmap != 0
            && let Some(p) = unsafe { read::<BitmapMeta>(m, c.bitmap as usize) }
        {
            self.shape = shape(m, c, p);
            self.shapes += 1;
            news = true;
        }
        self.n += u64::from(news);
        news
    }
}

fn shape(all: &[u8], c: CursorMeta, p: BitmapMeta) -> Option<Shape> {
    let ((w, h), line) = (p.size, p.stride.unsigned_abs() as usize);
    if p.offset == 0 || w == 0 || h == 0 || w > LARGEST || h > LARGEST || line < w as usize * 4 || !matches!(p.format, RGBA | BGRA) {
        return None;
    }
    let from = c.bitmap as usize + p.offset as usize;
    let mut dots = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        dots.extend_from_slice(all.get(from + y * line..from + y * line + w as usize * 4)?);
    }
    if p.format == BGRA {
        dots.chunks_exact_mut(4).for_each(|d| d.swap(0, 2));
    }
    let hot = |v: i32, most: u32| v.clamp(0, most as i32) as u16;
    Some(Shape { size: (w as u16, h as u16), hot: (hot(c.hot.0, w), hot(c.hot.1, h)), dots })
}

/// How a picture that stays in the card is stored there.
struct Card {
    key: usize,
    fd: c_int,
    bytes: u32,
    modifier: u64,
    /// Where each part begins, and how long its lines are.
    planes: Vec<(u32, u32)>,
}

enum Got {
    Card(Card),
    /// It is in `copy`.
    Memory,
    /// They have another size by now.
    Other,
}

pub struct Cast {
    line: Line,
    stream: *mut c_void,
    shared: Arc<Shared>,
    _hook: Box<Hook>,
    copy: Vec<u8>,
    /// The size that everybody who works with them expects.
    size: (u32, u32),
    wants: Option<(u32, u32)>,
    chip: Option<Arc<Chip>>,
    /// Those in the card, as the chip knows them. There are a few that take turns.
    known: HashMap<usize, Surface>,
    /// The latest one, if the desktop has got it back already.
    own: Option<Surface>,
    /// And nobody has looked at it yet.
    waits: bool,
}
// SAFETY: whatever it shares with the loop is only used while that stands still, or has a lock.
unsafe impl Send for Cast {}
unsafe impl Sync for Cast {}

/// GNOME gives a picture away before it has told the chip to draw it, and nothing says when that is done. Whoever looks
/// at once sees what was there before.
const DRAWS: Duration = Duration::from_millis(3);
/// So long a picture may stay here. After that the desktop has drawn, or shown the pointer elsewhere, two or three times.
const LENT: Duration = Duration::from_millis(40);

/// So many pictures a second at most.
const EACH: u32 = 60;
/// A monitor that the desktop makes for this shows as many as were agreed on first. GNOME leaves out those that come
/// sooner after the last one than that, often the very last of a movement, and nobody sees it until something else
/// changes. So more are allowed as soon as the monitor is there, and it still shows as many as before.
const ANY: u32 = 1000;

impl Cast {
    /// `fd` and `node` are what the desktop gave away. Waits for the first picture.
    /// `wants`: the size of a monitor that the desktop makes for this.
    pub fn new(fd: OwnedFd, node: u32, wants: Option<(u32, u32)>) -> Result<Self> {
        // It says so itself if it is not there, and this is what it is needed for.
        let line = Line::new(c"screen", Some(fd)).with_context(|| say!("The screen cannot be shown under Wayland"))?;
        let shared = Arc::new(Shared { lib: line.lib, stream: Mutex::new(ptr::null_mut()), state: Mutex::default(), told: Condvar::new() });
        let mut me = Self {
            line, stream: ptr::null_mut(), shared, _hook: Box::default(), copy: vec![],
            size: (0, 0), wants, chip: None, known: HashMap::new(), own: None, waits: false,
        };
        let still = me.line.still();
        let stream = me.line.stream("Wunoo", "media.type=Video media.category=Capture media.role=Screen")?;
        *me.shared.stream.lock() = stream;
        let hook: *const Hook = &*me._hook;
        // Of a monitor that it makes for this, GNOME is late with the last picture in the card, and not with one in memory.
        let all = if wants.is_some() { vec![format(&[], wants, EACH)] } else { vec![format(&STORED, wants, EACH), format(&[], wants, EACH)] };
        let mut at: Vec<*const c_void> = all.iter().map(|p| p.as_ptr().cast()).collect();
        // SAFETY: as its headers say, and what it is given stays until the stream is gone.
        let r = unsafe {
            (me.line.lib.pw_stream_add_listener)(stream, hook.cast_mut(), &EVENTS, Arc::as_ptr(&me.shared).cast_mut().cast());
            (me.line.lib.pw_stream_connect)(stream, INPUT, node, AUTOCONNECT | MAP, at.as_mut_ptr(), at.len() as u32)
        };
        drop(still);
        me.stream = stream;
        if r < 0 {
            bail!(say!("PipeWire does not give away the screen ({})", r));
        }
        me.until(Duration::from_secs(5), |s| s.agreed.is_some() && s.latest.is_some())?;
        if wants.is_some() {
            let before = me.shared.state.lock().times;
            me.go(false);
            me.ask_for(&[format(&[], wants, ANY)]);
            // It paints everything anew when it begins again, and nothing before that.
            me.go(true);
            me.until(Duration::from_secs(5), |s| s.times > before && s.latest.is_some())?;
        }
        Ok(me)
    }

    /// The pointer, as it comes with the pictures.
    pub fn mouse(&self) -> There {
        There { shared: self.shared.clone(), n: 0, shapes: 0 }
    }

    fn until(&self, wait: Duration, f: impl Fn(&State) -> bool) -> Result<()> {
        let end = Instant::now() + wait;
        let mut s = self.shared.state.lock();
        while !f(&s) {
            s.check_for(self.wants)?;
            if self.shared.told.wait_until(&mut s, end).timed_out() && !f(&s) {
                bail!("no picture of the screen came");
            }
        }
        Ok(())
    }

    fn go(&self, on: bool) {
        let _still = self.line.still();
        // SAFETY: the loop stands still.
        unsafe { (self.line.lib.pw_stream_set_active)(self.stream, on) };
    }

    /// From now on they come in one of these ways.
    fn ask_for(&self, formats: &[Vec<u64>]) {
        let mut at: Vec<*const c_void> = formats.iter().map(|p| p.as_ptr().cast()).collect();
        let _still = self.line.still();
        // Whatever it is, it came the other way.
        let old = self.shared.state.lock().latest.take();
        // SAFETY: the loop stands still, and what it is given is copied before it returns.
        unsafe {
            if let Some(b) = old {
                (self.line.lib.pw_stream_queue_buffer)(self.stream, b);
            }
            (self.line.lib.pw_stream_update_params)(self.stream, at.as_mut_ptr(), at.len() as u32);
        }
    }

    /// From now on they come through memory.
    fn through_memory(&mut self) -> Result<()> {
        self.known.clear();
        self.own = None;
        let memory = format(&[], self.wants, if self.wants.is_some() { ANY } else { EACH });
        self.ask_for(&[memory]);
        self.until(Duration::from_secs(5), |s| s.agreed.is_some_and(|a| a.modifier.is_none()) && s.latest.is_some())
    }

    /// Which picture is the next: the number of one in the card, or none for the copy in memory.
    fn bring(&mut self) -> Result<Option<Option<usize>>> {
        loop {
            let (gone, got) = self.next()?;
            for k in gone {
                self.known.remove(&k);
            }
            let card = match got {
                Got::Card(c) => c,
                Got::Memory => return Ok(Some(None)),
                Got::Other => return Ok(None),
            };
            if !self.known.contains_key(&card.key) {
                let chip = self.chip.as_ref().context("nobody to take pictures for")?;
                match chip.shared(self.size, card.fd, card.bytes, card.modifier, &card.planes) {
                    Ok(s) => drop(self.known.insert(card.key, s)),
                    Err(e) => {
                        tracing::info!("pictures of the screen take the long way: {e:#}");
                        self.through_memory()?;
                        continue;
                    }
                }
            }
            return Ok(Some(Some(card.key)));
        }
    }

    /// The desktop gets back what it has lent for long. It takes them in turn, also for the pointer alone, and
    /// where it comes to one that is still held here it leaves out what it has just drawn: nobody sees that until
    /// something else changes.
    fn settle(&mut self) -> Result<()> {
        let (waits, held) = {
            let s = self.shared.state.lock();
            if s.came.is_none_or(|t| t.elapsed() < LENT) || s.agreed.is_none_or(|a| a.size != self.size) {
                return Ok(());
            }
            (s.latest.is_some(), s.held.is_some())
        };
        if !waits && !held {
            return Ok(());
        }
        let Some(which) = self.bring()? else { return Ok(()) };
        // Also one that was looked at already: it may have been too early, see `DRAWS`.
        self.waits = true;
        tracing::trace!(?which, waits, "screen: a picture goes back");
        if let (Some(key), Some(chip)) = (which, &self.chip) {
            let own = match self.own.take() {
                Some(o) => o,
                None => chip.canvas(self.size)?,
            };
            chip.copy(&self.known[&key], &own)?;
            self.own = Some(own);
            let _still = self.line.still();
            if let Some(b) = self.shared.state.lock().held.take() {
                // SAFETY: the loop stands still.
                unsafe { (self.line.lib.pw_stream_queue_buffer)(self.stream, b) };
            }
        }
        Ok(())
    }

    /// The latest picture, which stays as it is until the next one is taken, and those that are
    /// gone since.
    fn next(&mut self) -> Result<(Vec<usize>, Got)> {
        let mut copy = std::mem::take(&mut self.copy);
        let r = self.next_to(&mut copy);
        self.copy = copy;
        r
    }

    fn next_to(&self, copy: &mut Vec<u8>) -> Result<(Vec<usize>, Got)> {
        let _still = self.line.still();
        let mut s = self.shared.state.lock();
        s.check()?;
        let gone = std::mem::take(&mut s.gone);
        if s.agreed.is_none_or(|a| a.size != self.size) {
            return Ok((gone, Got::Other));
        }
        if let Some(b) = s.latest.take()
            && let Some(old) = s.held.replace(b)
        {
            // SAFETY: the loop stands still.
            unsafe { (self.line.lib.pw_stream_queue_buffer)(self.stream, old) };
        }
        let (Some(b), Some(a)) = (s.held, s.agreed) else {
            // It was looked at before, and there is no other one.
            if copy.is_empty() {
                bail!("no picture of the screen");
            }
            return Ok((gone, Got::Memory));
        };
        // SAFETY: it is there until it is given back.
        let all = unsafe { (*(*b).is).data() };
        let first = all.first().context("an empty picture")?;
        if first.kind == DMABUF {
            // SAFETY: as above, and after that it only asks for the size.
            let (planes, bytes) = unsafe {
                (all.iter().map(|d| ((*d.chunk).offset, (*d.chunk).stride as u32)).collect(), libc::lseek(first.fd as c_int, 0, libc::SEEK_END))
            };
            let c = Card { key: b as usize, fd: first.fd as c_int, bytes: bytes.max(0) as u32, modifier: a.modifier.unwrap_or(0), planes };
            return Ok((gone, Got::Card(c)));
        }
        // SAFETY: as above.
        let c = unsafe { *first.chunk };
        let ((w, h), line) = ((a.size.0 as usize * 4, a.size.1 as usize), c.stride.max(0) as usize);
        if first.at.is_null() || line < w || c.offset as usize + line * (h - 1) + w > first.most as usize {
            bail!("a picture in an unknown form");
        }
        copy.clear();
        copy.reserve(w * h);
        for y in 0..h {
            // SAFETY: inside of what it says it has.
            copy.extend_from_slice(unsafe { std::slice::from_raw_parts(first.at.add(c.offset as usize + y * line), w) });
        }
        if matches!(a.pixels, RGBX | RGBA) {
            copy.chunks_exact_mut(4).for_each(|d| d.swap(0, 2));
        }
        // It can be drawn on again.
        s.held = None;
        // SAFETY: the loop stands still.
        unsafe { (self.line.lib.pw_stream_queue_buffer)(self.stream, b) };
        Ok((gone, Got::Memory))
    }
}

impl State {
    fn check(&self) -> Result<()> {
        match &self.failed {
            Some(why) => bail!("the desktop does not show the screen any more: {why}"),
            None => Ok(()),
        }
    }

    /// Before any format is agreed for a requested virtual monitor, a PipeWire failure means the
    /// desktop could not create a monitor of that size.
    fn check_for(&self, wants: Option<(u32, u32)>) -> Result<()> {
        if wants.is_some() && self.agreed.is_none() && let Some(why) = &self.failed {
            tracing::debug!(?wants, "the desktop could not add a monitor: {why}");
            bail!(say!("The desktop of this computer cannot add a monitor"));
        }
        self.check()
    }
}

impl Source for Cast {
    fn area(&self) -> Area {
        let (w, h) = self.shared.state.lock().agreed.map_or((0, 0), |a| a.size);
        (0, 0, w as u16, h as u16)
    }

    /// It goes on with another size by itself.
    fn anew(self) -> Result<Self> {
        Ok(self)
    }

    fn work_for(&mut self, film: &Film, size: (u32, u32)) -> Result<()> {
        let chip = film.chip();
        self.known.clear();
        self.copy.clear();
        (self.own, self.waits) = (None, false);
        (self.chip, self.size) = (chip.cloned(), size);
        let in_card = self.shared.state.lock().agreed.is_some_and(|a| a.modifier.is_some());
        if chip.is_none() && in_card {
            self.through_memory()?;
        }
        Ok(())
    }

    fn rest(&mut self) {
        if let Err(e) = self.settle() {
            tracing::debug!("the desktop does not get its picture back yet: {e:#}");
            self.shared.state.lock().came = None;
        }
    }

    fn changed(&mut self, wait: Duration) -> Result<News> {
        self.rest();
        let end = Instant::now() + wait;
        let mut s = self.shared.state.lock();
        loop {
            s.check()?;
            if s.agreed.is_none_or(|a| a.size != self.size) {
                return Ok(News::Resized);
            }
            if s.latest.is_some() || self.waits {
                return Ok(News::Drawn);
            }
            // The pointer may have been what woke it.
            if self.shared.told.wait_until(&mut s, end).timed_out() {
                return Ok(if s.latest.is_some() { News::Drawn } else { News::Nothing });
            }
        }
    }

    fn take(&mut self) -> Result<Option<Taken<'_>>> {
        self.waits = false;
        let early = self.shared.state.lock().came.and_then(|t| DRAWS.checked_sub(t.elapsed()));
        if let Some(t) = early {
            std::thread::sleep(t);
        }
        let given_back = {
            let s = self.shared.state.lock();
            s.check()?;
            s.latest.is_none() && s.held.is_none() && s.agreed.is_some_and(|a| a.size == self.size)
        };
        if given_back && self.own.is_some() {
            return Ok(self.own.as_ref().map(Taken::Card));
        }
        Ok(self.bring()?.map(|which| match which {
            Some(key) => Taken::Card(&self.known[&key]),
            None => Taken::Memory(&self.copy),
        }))
    }
}

/// The pointer, as it comes with the pictures.
pub struct There {
    shared: Arc<Shared>,
    n: u64,
    shapes: u64,
}

impl Mouse for There {
    fn shape(&mut self) -> Result<Option<Shape>> {
        let s = self.shared.state.lock();
        if std::mem::replace(&mut self.shapes, s.pointer.shapes) == s.pointer.shapes {
            return Ok(None);
        }
        Ok(s.pointer.shape.clone())
    }

    fn at(&mut self) -> Result<Option<(f32, f32)>> {
        let s = self.shared.state.lock();
        s.check()?;
        self.n = s.pointer.n;
        let (Some(a), Some((x, y))) = (s.agreed, s.pointer.at) else { return Ok(None) };
        Ok(Some((x as f32 / a.size.0 as f32, y as f32 / a.size.1 as f32)).filter(pointer::is_on))
    }

    fn wait(&mut self, at_most: Duration) -> Result<()> {
        let mut s = self.shared.state.lock();
        if s.pointer.n == self.n && !at_most.is_zero() {
            self.shared.told.wait_for(&mut s, at_most);
        }
        Ok(())
    }
}

impl Drop for Cast {
    fn drop(&mut self) {
        self.line.stop();
        let stream = *self.shared.stream.lock();
        if !stream.is_null() {
            // SAFETY: once, and nothing is told any more. The line goes after it.
            unsafe { (self.line.lib.pw_stream_destroy)(stream) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_and_understands_formats() {
        let p = Pod::new(A_FORMAT, FORMAT)
            .with(MEDIA, 0, &one(ID, &[VIDEO]))
            .with(PIXELS, 0, &one(ID, &[BGRX]))
            .with(MODIFIER, MANDATORY, &choice(0, LONG, &[&long(0x0100_0000_0000_0002)]))
            .with(SIZE, 0, &one(RECTANGLE, &[2560, 1440]))
            .done();
        let a = unsafe { agreed(p.as_ptr().cast()) }.unwrap();
        assert_eq!(a, Agreed { size: (2560, 1440), pixels: BGRX, modifier: Some(0x0100_0000_0000_0002), subtype: RAW });
    }

    #[test]
    fn initial_rejection_of_wanted_size_reports_cannot_add_monitor() {
        let s = State { failed: Some("no more input formats".into()), ..Default::default() };
        let err = s.check_for(Some((1080, 2400))).unwrap_err().to_string();
        assert_eq!(err, "The desktop of this computer cannot add a monitor");
        assert!(s.check_for(None).unwrap_err().to_string().contains("no more input formats"));

        let after_agree = State {
            agreed: Some(Agreed { size: (1080, 2400), pixels: BGRX, modifier: None, subtype: RAW }),
            failed: Some("no more input formats".into()),
            ..Default::default()
        };
        assert!(after_agree.check_for(Some((1080, 2400))).unwrap_err().to_string().contains("no more input formats"));
    }
}
