//! Using a device by its screen: what a mouse or a finger does on the picture is done there.

use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use tokio::runtime::Handle;

use crate::{Node, proto::{MouseButton, Msg}};

/// A mouse may say more often where it is than anyone can see.
const EVERY: Duration = Duration::from_millis(16);
/// The same while it pulls or draws something, or is on its own there, without any pictures.
const EVERY_IF_HELD: Duration = Duration::from_millis(8);
/// The last place is said again, after so long each, as it may have got lost. Weak Wi-Fi loses all of some moments.
const AGAIN: [Duration; 4] = [Duration::from_millis(16), Duration::from_millis(34), Duration::from_millis(60), Duration::from_millis(125)];
/// How fast it is counts over so long, and only if it has not rested since.
const LATELY: Duration = Duration::from_millis(60);
const RESTS: Duration = Duration::from_millis(40);

/// Keys that phones have, by the numbers of X11.
pub const BACK: u32 = 0x1008_ff26;
pub const HOME: u32 = 0x1008_ff18;
pub const APPS: u32 = 0x1008_ff7f;

/// What is done here on the picture of a screen, for the device it belongs to. Places are in
/// parts of the picture. See [`Node::use_screen`](crate::Node::use_screen).
#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct Hand(Arc<Inner>);

struct Inner {
    id: String,
    /// It is made for fingers, and has none of the buttons that a mouse has.
    fingers: bool,
    /// The pointer itself is over there, see [`Msg::Visit`].
    visits: bool,
    send: Box<dyn Fn(Msg) + Send + Sync>,
    runtime: Handle,
    now: Mutex<Now>,
}

struct Now {
    n: u32,
    at: (f32, f32),
    // What happened since it was said last.
    moved: bool,
    pulled: (f32, f32),
    turned: (f32, f32),
    parted: bool,
    held: Vec<MouseButton>,
    /// Where two fingers are, if there are two.
    both: Option<[f32; 4]>,
    /// Keys that are held meanwhile.
    with: u8,
    /// Where it was lately.
    way: VecDeque<(Instant, (f32, f32))>,
    said: Instant,
    /// It will be said in a moment.
    due: bool,
}

impl Hand {
    /// For the mouse on something that is no device of the user, but understands `send`.
    pub fn elsewhere(runtime: Handle, send: impl Fn(Msg) + Send + Sync + 'static) -> Self {
        Self::new(String::new(), false, true, runtime, send)
    }

    pub(crate) fn new(id: String, fingers: bool, visits: bool, runtime: Handle, send: impl Fn(Msg) + Send + Sync + 'static) -> Self {
        let now = Now {
            n: 0,
            at: (0.5, 0.5),
            moved: false,
            pulled: (0.0, 0.0),
            turned: (0.0, 0.0),
            parted: false,
            held: vec![],
            both: None,
            with: 0,
            way: VecDeque::new(),
            // Long ago.
            said: Instant::now().checked_sub(EVERY).unwrap_or_else(Instant::now),
            due: false,
        };
        Self(Arc::new(Inner { id, fingers, visits, send: Box::new(send), runtime, now: Mutex::new(now) }))
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl Hand {
    /// Which keys are held while something is clicked, or the wheel turned, as in
    /// [`Msg::ScreenKey`].
    pub fn hold(&self, with: u8) {
        let mut now = self.0.now.lock();
        if now.with != with {
            // What was turned before was turned without them.
            if now.turned != (0.0, 0.0) {
                self.0.say(&mut now);
            }
            now.with = with;
        }
    }

    /// The mouse, or the finger, is there now.
    pub fn go(&self, x: f32, y: f32) {
        self.0.soon(|now, everywhere| {
            now.go((x, y), Instant::now());
            // A finger that is not down is nowhere.
            now.moved |= everywhere || !now.held.is_empty();
        });
    }

    /// A button of the mouse goes down or up there. The left one is the finger.
    pub fn touch(&self, x: f32, y: f32, button: MouseButton, down: bool) {
        if self.0.fingers && button != MouseButton::Left {
            // Phones have no such buttons, but keys for what is needed most.
            if down {
                self.press(if button == MouseButton::Right { BACK } else { HOME }, 0);
            }
            return;
        }
        self.0.touch((x, y), button, down, None);
    }

    /// The finger goes up there while it moves so fast, in parts of the picture per second. For
    /// those who know it better than what [`Hand::go`] saw.
    pub fn fling(&self, x: f32, y: f32, vx: f32, vy: f32) {
        self.0.touch((x, y), MouseButton::Left, false, Some((vx, vy)));
    }

    /// Two fingers are there at once now, on what is made for them. One of them may have been
    /// down before, and does not go up on its own any more.
    pub fn both(&self, x: f32, y: f32, x2: f32, y2: f32) {
        self.0.soon(|now, _| {
            now.held.clear();
            now.both = Some([x, y, x2, y2]);
            now.parted = true;
        });
    }

    /// They go up where they are.
    pub fn both_up(&self) {
        let mut now = self.0.now.lock();
        if let Some(at) = now.both {
            self.0.fingers(&mut now, at, false);
            (now.both, now.parted) = (None, false);
        }
    }

    /// Nothing is held any more, whatever else has been said of it. Nothing flies on, either.
    pub fn let_go(&self) {
        self.both_up();
        let (at, held) = { let now = self.0.now.lock(); (now.at, now.held.clone()) };
        held.into_iter().for_each(|b| self.0.touch(at, b, false, Some((0.0, 0.0))));
    }

    /// A finger pulls what is there by so much.
    pub fn pull(&self, x: f32, y: f32, dx: f32, dy: f32) {
        self.0.soon(|now, _| {
            now.at = (x, y);
            now.pulled = (now.pulled.0 + dx, now.pulled.1 + dy);
        });
    }

    /// The wheel turns by so many clicks, up or to the left if they are more than 0.
    pub fn turn(&self, x: f32, y: f32, dx: f32, dy: f32) {
        self.0.soon(|now, _| {
            now.at = (x, y);
            now.turned = (now.turned.0 + dx, now.turned.1 + dy);
        });
    }

    pub fn write(&self, text: String) {
        self.0.stroke(Msg::ScreenType { id: self.0.id.clone(), text });
    }

    /// One stroke of a key, see [`Msg::ScreenKey`].
    pub fn press(&self, key: u32, with: u8) {
        self.0.stroke(Msg::ScreenKey { id: self.0.id.clone(), key, with });
    }
}

impl Now {
    fn go(&mut self, to: (f32, f32), t: Instant) {
        self.at = to;
        self.way.push_back((t, to));
        while self.way.front().is_some_and(|(then, _)| t - *then > LATELY) {
            self.way.pop_front();
        }
    }

    /// In parts of the picture per second.
    fn speed(&self) -> (f32, f32) {
        let (Some((t0, from)), Some((t1, to))) = (self.way.front(), self.way.back()) else { return (0.0, 0.0) };
        let took = (*t1 - *t0).as_secs_f32();
        if took < 0.004 || t1.elapsed() > RESTS {
            return (0.0, 0.0);
        }
        ((to.0 - from.0) / took, (to.1 - from.1) / took)
    }
}

impl Inner {
    /// `speed`: how fast it goes when it goes up. Without one, it is as fast as it was lately.
    fn touch(self: &Arc<Self>, at: (f32, f32), button: MouseButton, down: bool, speed: Option<(f32, f32)>) {
        let mut now = self.now.lock();
        now.moved = false;
        self.say(&mut now);
        now.held.retain(|b| *b != button);
        if down {
            now.held.push(button);
            now.way.clear();
            now.at = at;
        } else if now.at != at {
            now.go(at, Instant::now());
        }
        let (vx, vy) = if down { (0.0, 0.0) } else { speed.unwrap_or_else(|| now.speed()) };
        now.n = now.n.wrapping_add(1);
        (self.send)(Msg::ScreenTouch { id: self.id.clone(), n: now.n, x: at.0, y: at.1, button, down, vx, vy, with: now.with });
    }

    /// A key does not overtake what the mouse did before it.
    fn stroke(self: &Arc<Self>, key: Msg) {
        let mut now = self.now.lock();
        if now.due {
            self.say(&mut now);
        }
        (self.send)(key);
    }

    /// Remembers what happened, and says it as soon as it is worth it.
    fn soon(self: &Arc<Self>, what: impl FnOnce(&mut Now, bool)) {
        let mut now = self.now.lock();
        what(&mut now, self.visits || !self.fingers);
        if now.due || !(now.moved || now.parted || now.pulled != (0.0, 0.0) || now.turned != (0.0, 0.0)) {
            return;
        }
        let every = if now.held.is_empty() && now.both.is_none() && !self.visits { EVERY } else { EVERY_IF_HELD };
        let wait = every.saturating_sub(now.said.elapsed());
        if wait.is_zero() {
            return self.say(&mut now);
        }
        now.due = true;
        let me = self.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            let mut now = me.now.lock();
            // Unless something else could not wait for that.
            if now.due {
                me.say(&mut now);
            }
        });
    }

    fn say(self: &Arc<Self>, now: &mut Now) {
        (now.due, now.said) = (false, Instant::now());
        let ((x, y), id) = (now.at, || self.id.clone());
        let (dx, dy) = std::mem::take(&mut now.pulled);
        if (dx, dy) != (0.0, 0.0) {
            (self.send)(Msg::ScreenPull { id: id(), x, y, dx, dy });
        }
        let (dx, dy) = std::mem::take(&mut now.turned);
        if (dx, dy) != (0.0, 0.0) {
            (self.send)(Msg::ScreenWheel { id: id(), x, y, dx, dy, with: now.with });
        }
        if !(std::mem::take(&mut now.moved) | std::mem::take(&mut now.parted)) {
            return;
        }
        self.place(now);
        let (me, mut n) = (self.clone(), now.n);
        self.runtime.spawn(async move {
            for rest in AGAIN {
                tokio::time::sleep(rest).await;
                let mut now = me.now.lock();
                // Something newer was said, or is about to be.
                if now.n != n || now.due {
                    return;
                }
                me.place(&mut now);
                n = now.n;
            }
        });
    }

    fn place(&self, now: &mut Now) {
        if let Some(at) = now.both {
            return self.fingers(now, at, true);
        }
        now.n = now.n.wrapping_add(1);
        (self.send)(Msg::ScreenMove { id: self.id.clone(), n: now.n, x: now.at.0, y: now.at.1 });
    }

    fn fingers(&self, now: &mut Now, [x, y, x2, y2]: [f32; 4], down: bool) {
        now.n = now.n.wrapping_add(1);
        (self.send)(Msg::ScreenFingers { id: self.id.clone(), n: now.n, x, y, x2, y2, down });
    }
}

/// Whoever gets something answers sooner than this, even over a slow link.
const SILENT: Duration = Duration::from_millis(2500);

impl Node {
    /// Waits until `peer` has not answered for a while. The connection lives on much longer without
    /// it, for a device that will be back. But nobody can do without a mouse for so long.
    pub async fn falls_silent(&self, peer: &str) {
        let mut silence = Silence::default();
        loop {
            tokio::time::sleep(SILENT / 10).await;
            let Some(c) = self.inner().connection(peer) else { return };
            let s = c.stats();
            // What has to be answered. The answers themselves get none.
            let said = s.frame_tx.datagram + s.frame_tx.stream + s.frame_tx.ping;
            if silence.is(Instant::now(), (c.stable_id(), s.udp_rx.datagrams), said) {
                return;
            }
        }
    }
}

#[derive(Default)]
struct Silence {
    heard: (usize, u64),
    said: u64,
    /// The first time that something was said and nothing heard.
    since: Option<Instant>,
}

impl Silence {
    /// `heard`: on which connection, and how much by now. `said`: the same for the other way.
    fn is(&mut self, now: Instant, heard: (usize, u64), said: u64) -> bool {
        if self.heard != heard {
            self.since = None;
        } else if self.said != said {
            self.since.get_or_insert(now);
        }
        (self.heard, self.said) = (heard, said);
        self.since.is_some_and(|t| now.duration_since(t) >= SILENT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Said = Arc<Mutex<Vec<Msg>>>;

    fn hand(fingers: bool) -> (Hand, Said) {
        let said = Said::default();
        let to = said.clone();
        (Hand::new("s".into(), fingers, false, Handle::current(), move |m| to.lock().push(m)), said)
    }

    async fn after(ms: u64, said: &Said) -> Vec<Msg> {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        std::mem::take(&mut *said.lock())
    }

    /// What has been said once `all` of it is there. A busy computer may take a while.
    async fn until(said: &Said, all: impl Fn(&[Msg]) -> bool) -> Vec<Msg> {
        for _ in 0..500 {
            if all(&said.lock()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        std::mem::take(&mut *said.lock())
    }

    fn at(n: u32, x: f32) -> Msg {
        Msg::ScreenMove { id: "s".into(), n, x, y: 0.5 }
    }

    #[tokio::test]
    async fn places_are_not_said_more_often_than_they_are_seen() {
        let (h, said) = hand(false);
        h.go(0.1, 0.5);
        // The first one does not wait.
        assert_eq!(after(0, &said).await, [at(1, 0.1)]);
        (2..50).for_each(|i| h.go(i as f32 / 100.0, 0.5));
        // Then only the last one counts, and it is said a few times.
        let mut all = until(&said, |all| all.len() > AGAIN.len()).await;
        all.extend(after(200, &said).await);
        assert_eq!(all, (2..=6).map(|n| at(n, 0.49)).collect::<Vec<_>>());
    }

    #[tokio::test]
    async fn a_click_waits_for_nothing_and_keeps_its_order() {
        let (h, said) = hand(false);
        h.pull(0.1, 0.5, 0.0, 0.1);
        h.pull(0.1, 0.5, 0.0, 0.2);
        h.go(0.2, 0.5);
        h.touch(0.3, 0.5, MouseButton::Left, true);
        let all = after(100, &said).await;
        let touch = Msg::ScreenTouch { id: "s".into(), n: 1, x: 0.3, y: 0.5, button: MouseButton::Left, down: true, vx: 0.0, vy: 0.0, with: 0 };
        assert!(matches!(all[..2], [Msg::ScreenPull { dy: 0.1, .. }, Msg::ScreenPull { dy: 0.2, .. }]), "{all:?}");
        assert_eq!(all[2..], [touch]);
        // Whatever becomes of the window.
        h.let_go();
        h.let_go();
        assert!(matches!(after(0, &said).await[..], [Msg::ScreenTouch { n: 2, down: false, .. }]));
    }

    #[tokio::test]
    async fn a_wheel_that_is_turned_with_ctrl_is_not_mixed_with_one_that_is_not() {
        let (h, said) = hand(false);
        // The first one is said at once, and the next ones wait a moment.
        h.turn(0.1, 0.5, 0.0, 1.0);
        h.turn(0.1, 0.5, 0.0, 1.0);
        h.hold(2);
        h.turn(0.1, 0.5, 0.0, 1.0);
        h.turn(0.1, 0.5, 0.0, 1.0);
        h.touch(0.1, 0.5, MouseButton::Left, true);
        h.hold(0);
        h.touch(0.1, 0.5, MouseButton::Left, false);
        let told = after(50, &said).await.into_iter().map(|m| match m {
            Msg::ScreenWheel { dy, with, .. } => (dy, with),
            Msg::ScreenTouch { down, with, .. } => (if down { 10.0 } else { -10.0 }, with),
            other => panic!("{other:?}"),
        });
        let told = told.collect::<Vec<_>>();
        let sum = |w: u8| told.iter().filter(|t| t.0.abs() < 10.0 && t.1 == w).map(|t| t.0).sum::<f32>();
        assert_eq!((sum(0), sum(2)), (2.0, 2.0), "{told:?}");
        assert_eq!(told[told.len() - 2..], [(10.0, 2), (-10.0, 0)]);
    }

    #[tokio::test]
    async fn a_key_does_not_overtake_the_wheel() {
        let (h, said) = hand(false);
        h.turn(0.1, 0.5, 0.0, 1.0);
        // This one waits a moment, unless a key is pressed.
        h.turn(0.1, 0.5, 0.0, 2.0);
        h.press(99, 0);
        h.turn(0.1, 0.5, 0.0, 3.0);
        h.write("a".into());
        let all = after(50, &said).await;
        use Msg::{ScreenKey as Key, ScreenType as Type, ScreenWheel as Wheel};
        assert!(matches!(all[..], [Wheel { dy: 1.0, .. }, Wheel { dy: 2.0, .. }, Key { .. }, Wheel { dy: 3.0, .. }, Type { .. }]), "{all:?}");
    }

    #[tokio::test]
    async fn what_is_thrown_has_a_speed_and_what_rested_has_none() {
        let speed = |rest: u64| async move {
            let (h, said) = hand(true);
            h.touch(0.5, 0.9, MouseButton::Left, true);
            // By a clock of its own, as a busy computer sleeps for longer than it was told. What is yet to come
            // has not rested.
            let start = if rest == 0 { Instant::now() + Duration::from_secs(60) } else { Instant::now() };
            let places = (0..8).map(|i| 0.8 - i as f32 / 20.0);
            for (i, y) in places.clone().enumerate() {
                h.0.now.lock().go((0.5, y), start + Duration::from_millis(10) * i as u32);
            }
            std::thread::sleep(Duration::from_millis(rest));
            h.touch(0.5, places.last().unwrap(), MouseButton::Left, false);
            match after(0, &said).await.last() {
                Some(&Msg::ScreenTouch { down: false, vx, vy, .. }) => (vx, vy),
                other => panic!("{other:?}"),
            }
        };
        // A twentieth of the picture in 10 ms.
        let (vx, vy) = speed(0).await;
        assert!(vx == 0.0 && (vy + 5.0).abs() < 0.01, "{vy}");
        assert_eq!(speed(130).await, (0.0, 0.0));
        // Android knows it better, and what is taken away from a finger does not fly.
        let (h, said) = hand(true);
        h.touch(0.5, 0.9, MouseButton::Left, true);
        h.go(0.5, 0.5);
        h.fling(0.5, 0.4, 0.0, -3.0);
        h.touch(0.5, 0.9, MouseButton::Left, true);
        h.go(0.5, 0.5);
        h.let_go();
        let ends = after(0, &said).await.into_iter().filter_map(|m| match m {
            Msg::ScreenTouch { down: false, y, vy, .. } => Some((y, vy)),
            _ => None,
        });
        assert_eq!(ends.collect::<Vec<_>>(), [(0.4, -3.0), (0.5, 0.0)]);
    }

    #[tokio::test]
    async fn a_phone_has_no_pointer_and_no_right_button() {
        let (h, said) = hand(true);
        h.go(0.1, 0.5);
        assert_eq!(after(30, &said).await, []);
        h.touch(0.1, 0.5, MouseButton::Right, true);
        h.touch(0.1, 0.5, MouseButton::Right, false);
        assert_eq!(after(30, &said).await, [Msg::ScreenKey { id: "s".into(), key: BACK, with: 0 }]);
        h.touch(0.1, 0.5, MouseButton::Left, true);
        h.go(0.2, 0.5);
        let all = until(&said, |all| all.len() > 1).await;
        assert!(matches!(all[..2], [Msg::ScreenTouch { down: true, .. }, Msg::ScreenMove { .. }]), "{all:?}");
    }

    #[tokio::test]
    async fn two_fingers_go_up_together() {
        let (h, said) = hand(true);
        let two = |n, x2, down| Msg::ScreenFingers { id: "s".into(), n, x: 0.4, y: 0.5, x2, y2: 0.5, down };
        // The first one was there a moment before.
        h.touch(0.4, 0.5, MouseButton::Left, true);
        assert_eq!(after(20, &said).await.len(), 1);
        h.both(0.4, 0.5, 0.6, 0.5);
        assert_eq!(after(0, &said).await, [two(2, 0.6, true)]);
        // Only the last place counts, and it is said a few times, as it may have got lost.
        (61..=80).for_each(|i| h.both(0.4, 0.5, i as f32 / 100.0, 0.5));
        // A busy computer may have said one or two others on the way.
        let last = |m: &Msg| matches!(m, Msg::ScreenFingers { x2, .. } if *x2 == 0.8);
        let mut all = until(&said, |all| all.iter().filter(|m| last(m)).count() > AGAIN.len()).await;
        // And then no more.
        all.extend(after(200, &said).await);
        let n = all.len() as u32 + 2;
        assert!((7..11).contains(&n) && all.ends_with(&(n - 4..=n).map(|n| two(n, 0.8, true)).collect::<Vec<_>>()), "{all:?}");
        h.both_up();
        h.let_go();
        assert_eq!(after(100, &said).await, [two(n + 1, 0.8, false)]);
        // Whatever becomes of the window.
        h.both(0.4, 0.5, 0.6, 0.5);
        h.let_go();
        assert_eq!(after(100, &said).await, [two(n + 2, 0.6, true), two(n + 3, 0.6, false)]);
    }

    #[test]
    fn only_who_does_not_answer_is_silent() {
        let began = Instant::now();
        let mut s = Silence::default();
        let mut is = |ms: u64, heard, said| s.is(began + Duration::from_millis(ms), (1, heard), said);
        // It answers a moment later. Then the pointer rests for long.
        assert!(!is(0, 5, 10) && !is(250, 5, 11) && !is(500, 6, 11) && !is(60_000, 6, 11));
        // Something is said, and again, and nothing comes back.
        assert!(!is(60_250, 6, 12) && !is(61_000, 6, 15) && !is(62_500, 6, 15));
        assert!(is(62_750, 6, 15));
        // Another connection.
        let mut is = |ms: u64, id, said| s.is(began + Duration::from_millis(ms), (id, 6), said);
        assert!(!is(63_000, 2, 1) && !is(66_000, 2, 1));
    }
}
