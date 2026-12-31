//! What this Mac plays, for several devices that are all heard at the same moment, and this one
//! among them.
//!
//! Since 14.2 a Mac can hand over what all other programs play, and mute them for as long as somebody
//! takes it. What is ours is not in that, so the loudspeaker gets the same as the other devices, just
//! as late. If Wunoo ends for any reason, the Mac gives everybody their sound back by itself.
//!
//! Its user has to allow that once. A Mac says nothing if they did not, it only hands over silence. So
//! nobody is muted before something was heard.

use std::{
    ffi::{CStr, c_char, c_int, c_void},
    ptr,
    sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}},
    thread,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use objc2::{
    msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject},
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use wunoo_core::{Choir, Ear, say};

use super::{
    sound,
    volume::{ALL, SYSTEM, ask_with, four, tell},
};

/// It goes on for as long as this is there.
pub struct Together(#[allow(dead_code, reason = "what counts is that it is there")] How);

#[allow(dead_code, reason = "what counts is that it is there")]
enum How {
    /// In this order: programs are heard themselves again before the rest is quiet.
    Joins(Others, sound::Going),
    /// Older ones, or not allowed. This Mac is silent meanwhile.
    Silent(sound::Said),
}

impl Together {
    /// Waits for whoever has to allow it, so not to be called where others would wait for it. `failed`
    /// may come from any thread.
    pub fn start(choir: Arc<Choir>, failed: impl Fn(String) + Send + Sync + 'static) -> Result<Self> {
        let failed = Arc::new(failed);
        let f = failed.clone();
        // First, as the Mac does not know programs that have played nothing yet, and it could not leave out this one.
        let here = sound::hear_along(choir.own(), &say!("All devices"), move |why| tracing::warn!("this Mac cannot play: {why}"));
        match Others::hear(choir.clone()) {
            Ok(others) => Ok(Self(How::Joins(others, here))),
            Err(e) => {
                tracing::info!("this Mac does not join in: {e:#}");
                drop(here);
                Ok(Self(How::Silent(sound::say(choir, move |why| f(why)))))
            }
        }
    }

    /// This computer is heard itself, with the others.
    pub fn joins(&self) -> bool {
        matches!(self.0, How::Joins(..))
    }
}

#[repr(C)]
struct Piece {
    channels: u32,
    size: u32,
    data: *mut c_void,
}

#[repr(C)]
struct Pieces {
    count: u32,
    first: Piece,
}

type Came = extern "C" fn(u32, *const c_void, *const Pieces, *const c_void, *mut Pieces, *const c_void, *mut c_void) -> i32;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioHardwareCreateAggregateDevice(what: *const c_void, to: *mut u32) -> i32;
    fn AudioHardwareDestroyAggregateDevice(d: u32) -> i32;
    fn AudioDeviceCreateIOProcID(d: u32, came: Came, own: *mut c_void, id: *mut *mut c_void) -> i32;
    fn AudioDeviceDestroyIOProcID(d: u32, id: *mut c_void) -> i32;
    fn AudioDeviceStart(d: u32, id: *mut c_void) -> i32;
    fn AudioDeviceStop(d: u32, id: *mut c_void) -> i32;
}

unsafe extern "C" {
    fn dlopen(name: *const c_char, how: c_int) -> *mut c_void;
    fn dlsym(of: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// Something that not every Mac has. `T` is the kind of function that it is.
fn may_have<T: Copy>(library: Option<&CStr>, name: &CStr) -> Option<T> {
    assert_eq!(size_of::<T>(), size_of::<*mut c_void>());
    const LAZY: c_int = 1;
    // SAFETY: names that end, and a function is a pointer.
    unsafe {
        let f = dlsym(dlopen(library.map_or(ptr::null(), CStr::as_ptr), LAZY), name.as_ptr());
        (!f.is_null()).then(|| std::mem::transmute_copy(&f))
    }
}

fn good(e: i32, what: &str) -> Result<()> {
    if e != 0 {
        bail!("{what} ({e})");
    }
    Ok(())
}

/// What becomes of the sound of those that are heard: in the words of Apple, muted when tapped.
const MUTED: isize = 2;
const FORM: u32 = four(b"tdsc");
const HZ: u32 = four(b"nsrt");
const NUMBER_OF: u32 = four(b"id2p");
/// What `TCCAccessPreflight` says if somebody has said no.
const REFUSED: c_int = 1;

struct Takes {
    choir: Arc<Choir>,
    /// Something was heard, so it is allowed.
    heard: Arc<AtomicBool>,
}

/// What all programs play but this one.
struct Others {
    tap: u32,
    end: extern "C" fn(u32) -> i32,
    /// Only in a device can it be heard. This one is made for it, and nobody else sees it.
    device: u32,
    came: *mut c_void,
    own: *mut Takes,
    ends: Arc<AtomicBool>,
}
// SAFETY: any thread may end it, and what is in it is only used by the one that hands sound over.
unsafe impl Send for Others {}
// SAFETY: there is nothing to be done with it by more than one.
unsafe impl Sync for Others {}

impl Others {
    fn hear(choir: Arc<Choir>) -> Result<Self> {
        let kind = AnyClass::get(c"CATapDescription").context("this macOS cannot do that yet")?;
        let begin: extern "C" fn(*const AnyObject, *mut u32) -> i32 = may_have(None, c"AudioHardwareCreateProcessTap").context("nor this")?;
        let end = may_have(None, c"AudioHardwareDestroyProcessTap").context("nor this")?;
        let mut us = 0;
        for _ in 0..50 {
            us = ask_with::<u32>(SYSTEM, NUMBER_OF, ALL, &[std::process::id() as i32]).unwrap_or(0);
            if us != 0 {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        if us == 0 {
            bail!("the Mac does not know this program");
        }
        let without = NSArray::from_retained_slice(&[NSNumber::new_u32(us)]);
        let name = NSString::from_str("Wunoo");
        // SAFETY: as Apple describes them. Nobody is muted yet, that is what it begins with.
        let (what, word) = unsafe {
            let what: Allocated<AnyObject> = msg_send![kind, alloc];
            let what: Retained<AnyObject> = msg_send![what, initStereoGlobalTapButExcludeProcesses: &*without];
            let _: () = msg_send![&what, setPrivate: true];
            let _: () = msg_send![&what, setName: &*name];
            let word: Retained<AnyObject> = msg_send![&what, UUID];
            let word: Retained<NSString> = msg_send![&word, UUIDString];
            (what, word)
        };
        let heard = Arc::new(AtomicBool::new(false));
        let mut me = Self { tap: 0, end, device: 0, came: ptr::null_mut(), own: Box::into_raw(Box::new(Takes { choir, heard: heard.clone() })), ends: Arc::default() };
        good(begin(&*what, &mut me.tap), "the Mac does not hand over its sound")?;
        let all = device(&word);
        // SAFETY: what it is made of is there until it returns, and the rest until `me` is dropped.
        unsafe {
            good(AudioHardwareCreateAggregateDevice((&raw const *all).cast(), &mut me.device), "no device for it")?;
            tell(me.device, HZ, ALL, f64::from(Ear::HZ)).context("its sound is of another kind")?;
            good(AudioDeviceCreateIOProcID(me.device, came, me.own.cast(), &mut me.came), "nobody would take it")?;
            // Somebody may be asked here, and it waits for that.
            good(AudioDeviceStart(me.device, me.came), "the Mac does not begin with it")?;
        }
        let allowed: Option<extern "C" fn(*const NSString, *const c_void) -> c_int> =
            may_have(Some(c"/System/Library/PrivateFrameworks/TCC.framework/Versions/A/TCC"), c"TCCAccessPreflight");
        if allowed.is_some_and(|a| a(&*NSString::from_str("kTCCServiceAudioCapture"), ptr::null()) == REFUSED) {
            bail!("nobody has allowed it");
        }
        // It cannot be done where sound is handed over, as that would wait for itself.
        let (tap, ends, what) = (me.tap, me.ends.clone(), Mute(what));
        thread::Builder::new().name("mutes".into()).spawn(move || {
            let what = what;
            while !heard.load(Relaxed) {
                if ends.load(Relaxed) {
                    return;
                }
                thread::sleep(Duration::from_millis(5));
            }
            // SAFETY: one of its numbers.
            let _: () = unsafe { msg_send![&what.0, setMuteBehavior: MUTED] };
            if let Err(e) = tell(tap, FORM, ALL, ptr::from_ref::<AnyObject>(&what.0)) {
                tracing::warn!("other programs are heard twice: {e:#}");
            }
        })?;
        Ok(me)
    }
}

struct Mute(Retained<AnyObject>);
// SAFETY: only the thread that gets it uses it after that.
unsafe impl Send for Mute {}

impl Drop for Others {
    fn drop(&mut self) {
        self.ends.store(true, Relaxed);
        // SAFETY: once it has stopped, nobody uses the rest.
        unsafe {
            if !self.came.is_null() {
                AudioDeviceStop(self.device, self.came);
                AudioDeviceDestroyIOProcID(self.device, self.came);
            }
            if self.device != 0 {
                AudioHardwareDestroyAggregateDevice(self.device);
            }
            if self.tap != 0 {
                (self.end)(self.tap);
            }
            drop(Box::from_raw(self.own));
        }
    }
}

/// One that has nothing but what is heard, in the words of `AudioHardware.h`.
fn device(word: &Retained<NSString>) -> Retained<NSDictionary<NSString, AnyObject>> {
    let s = NSString::from_str;
    let n = |n: u32| -> Retained<AnyObject> { NSNumber::new_u32(n).into() };
    let of = |keys: &[&str], values: &[Retained<AnyObject>]| {
        let keys: Vec<_> = keys.iter().map(|k| s(k)).collect();
        NSDictionary::from_retained_objects(&keys.iter().map(|k| &**k).collect::<Vec<_>>(), values)
    };
    let heard = of(&["uid", "drift"], &[word.clone().into(), n(1)]);
    let heard = NSArray::from_retained_slice(&[heard]);
    of(&["uid", "name", "private", "stacked", "tapautostart", "taps"], &[s(&format!("app.wunoo.{}", std::process::id())).into(), s("Wunoo").into(), n(1), n(0), n(1), heard.into()])
}

/// There is something. It comes as numbers with a point, left and right in turn.
extern "C" fn came(_: u32, _: *const c_void, from: *const Pieces, _: *const c_void, _: *mut Pieces, _: *const c_void, own: *mut c_void) -> i32 {
    // SAFETY: both are there until this returns, and `own` is there until it has stopped.
    let (own, first) = unsafe { (&*own.cast::<Takes>(), (from.as_ref()).filter(|f| f.count > 0).map(|f| &f.first)) };
    let Some(p) = first.filter(|p| !p.data.is_null() && p.channels > 0) else { return 0 };
    // SAFETY: so much is in it.
    let b = unsafe { std::slice::from_raw_parts(p.data.cast::<f32>(), p.size as usize / 4) };
    if !own.heard.load(Relaxed) && b.iter().any(|v| *v != 0.0) {
        own.heard.store(true, Relaxed);
    }
    own.choir.say(words(b, p.channels as usize));
    0
}

/// In the form of [`Ear::next`].
fn words(b: &[f32], channels: usize) -> Vec<u8> {
    let word = |v: f32| ((v * 32767.0).clamp(-32767.0, 32767.0) as i16).to_le_bytes();
    b.chunks_exact(channels).flat_map(|c| [word(c[0]), word(c[c.len().min(2) - 1])]).flatten().collect()
}

#[cfg(test)]
mod tests {
    use std::{fs, process::Command, time::Instant};

    use parking_lot::Mutex;

    use super::*;
    use crate::mac::volume::usual;

    #[test]
    fn one_channel_is_heard_on_both_sides() {
        assert_eq!(words(&[1.0, -2.0], 1), [0xff, 0x7f, 0xff, 0x7f, 0x01, 0x80, 0x01, 0x80]);
        assert_eq!(words(&[0.0, 1.0, 9.0], 3), [0, 0, 0xff, 0x7f]);
    }

    /// When tones began, in samples, and how loud they are at most.
    #[derive(Default)]
    struct Tones {
        quiet: usize,
        n: usize,
        starts: Vec<usize>,
        most: f32,
    }

    extern "C" fn listens(_: u32, _: *const c_void, from: *const Pieces, _: *const c_void, _: *mut Pieces, _: *const c_void, own: *mut c_void) -> i32 {
        // SAFETY: both are there, in the form that this loudspeaker has.
        let (t, b) = unsafe {
            let p = &(*from).first;
            (&*own.cast::<Mutex<Tones>>(), std::slice::from_raw_parts(p.data.cast::<f32>(), p.size as usize / 4))
        };
        let mut t = t.lock();
        for s in b.chunks_exact(2) {
            t.most = t.most.max(s[0].abs());
            if s[0].abs() > 0.05 {
                if t.quiet > 4800 {
                    let n = t.n;
                    t.starts.push(n);
                }
                t.quiet = 0;
            } else {
                t.quiet += 1;
            }
            t.n += 1;
        }
        0
    }

    /// A program plays short tones. This Mac plays them again, later and just as loud, and the program
    /// itself is not heard. Afterwards it is again. The loudspeaker is one that can also be listened to.
    #[test]
    #[ignore = "needs the loudspeaker BlackHole, and to be allowed to hear others, see .github/workflows/apple.yml"]
    fn this_mac_joins_in() {
        let dir = std::env::temp_dir().join(format!("wunoo-together-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let choir = crate::pair::device(&dir, "a").0.choir();
        let wav = dir.join("tones.wav");
        fs::write(&wav, crate::pair::tones(90)).unwrap();
        let t: &'static Mutex<Tones> = Box::leak(Box::default());
        let (on, mut id) = (usual(four(b"outp")).unwrap(), ptr::null_mut());
        // SAFETY: what it is given stays for good.
        unsafe {
            good(AudioDeviceCreateIOProcID(on, listens, ptr::from_ref(t).cast_mut().cast(), &mut id), "listen").unwrap();
            good(AudioDeviceStart(on, id), "listen").unwrap();
        }
        let mut program = Command::new("afplay").arg(&wav).spawn().unwrap();
        thread::sleep(Duration::from_secs(2));
        // Seconds, whether what was heard in them is as it should be. A moment before each, as it changes then.
        // The Macs at GitHub lose a tone now and then, without Wunoo as well, so it is heard up to three times.
        let hear = |what: &str| {
            (0..3).any(|_| {
                thread::sleep(Duration::from_secs(2));
                *t.lock() = Tones::default();
                thread::sleep(Duration::from_secs(6));
                let t = std::mem::take(&mut *t.lock());
                println!("{what}: {} tones, {:.3} loud, {:?}", t.starts.len(), t.most, t.starts);
                (11..=13).contains(&t.starts.len()) && (t.most - 0.3).abs() < 0.03
            })
        };
        let before = hear("alone");
        let begun = Instant::now();
        let together = Together::start(choir.clone(), |why| panic!("{why}")).unwrap();
        println!("begins after {:?}", begun.elapsed());
        let joins = together.joins();
        let with = hear("together");
        drop(together);
        let after = hear("alone again");
        let _ = program.kill();
        let _ = program.wait();
        // SAFETY: not used after this.
        unsafe { AudioDeviceDestroyIOProcID(on, id) };
        let _ = fs::remove_dir_all(&dir);
        assert!(joins, "it is silent instead");
        assert_eq!([before, with, after], [true; 3], "alone, together, alone again");
    }
}
