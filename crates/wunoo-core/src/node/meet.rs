//! Two devices that nobody can call from outside, as whoever gives them the internet lets nothing in.
//!
//! Something that goes out opens the way for what comes back from there. So if both call each other at the same moment, each lets the
//! other one in. For that each has to know where the other one is just now, and that somebody calls. Both is on a slip on the board
//! (`board.rs`), which only the two can find and read. The one at home looks there every now and then.
//!
//! The same slip helps when the address at home has changed while somebody was out.

use serde::{Deserialize, Serialize};

use super::*;
use crate::board::Place;

/// What is on a slip.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Slip {
    addrs: Vec<SocketAddr>,
    /// Seconds since 1970.
    at: u64,
    /// Whoever wrote this looks for a slip of the other one, and calls back.
    meets: bool,
}

const DAY: u64 = 24 * 60 * 60;
/// Nobody has to keep a notice for longer than two hours.
const AGAIN: Duration = Duration::from_secs(50 * 60);
/// A slip that is older was written by somebody who is gone.
const STALE: u64 = 75 * 60;
/// How old a call may be. The clocks of two devices are not the same.
const CALLED: u64 = 5 * 60;
/// How long somebody calls. The other one has to find the slip first.
const CALLS: Duration = Duration::from_secs(75);
/// A device on a warm link says something more often than this. If not, it may have gone, long before the link ends.
const SILENT: Duration = Duration::from_secs(11);
/// Word is left for no more than this many.
const MOST: usize = 8;
/// What is at home gets so much time before the board is asked.
pub(super) const PATIENCE: Duration = Duration::from_secs(3);

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// What the one at home remembers of another device. Word is left before it goes, so that it finds it at once.
#[derive(Default)]
struct Word {
    /// Since when it is out.
    out: Option<Instant>,
    /// How much has come from it, and when last.
    heard: (u64, Option<Instant>),
    told: Option<(Instant, u64, Vec<SocketAddr>, bool)>,
    looked: Option<Instant>,
    last: i64,
}

impl Inner {
    /// Where this device can be called, as far as it knows.
    fn to_be_called(&self) -> Vec<SocketAddr> {
        let mut all: Vec<SocketAddr> = self.opened.lock().iter().map(|o| o.at.into()).collect();
        if all.is_empty() {
            all.extend(self.board.seen().map(|s| SocketAddr::from(s.at)));
        }
        all.extend(door::own_global().into_iter().map(|ip| SocketAddr::new(ip.into(), self.port)));
        all
    }

    async fn leave(&self, secret: &Secret, by_host: bool, slip: &Slip) -> bool {
        let p = Place::of(&secret.place(by_host, slip.at / DAY));
        let what = rmp_serde::to_vec_named(slip).unwrap_or_default();
        self.board.write(&p, slip.at as i64, &what).await >= 2
    }

    async fn find(&self, secret: &Secret, by_host: bool, than: i64) -> Option<(i64, Slip)> {
        let now = now();
        // The other one may be in the next day already, or still in the last one.
        let near = if now % DAY < DAY / 2 { now / DAY - 1 } else { now / DAY + 1 };
        let edge = (now % DAY).min(DAY - now % DAY) < STALE;
        for day in [now / DAY].into_iter().chain(edge.then_some(near)) {
            if let Some((seq, b)) = self.board.read(&Place::of(&secret.place(by_host, day)), than).await {
                let mut slip: Slip = rmp_serde::from_slice(&b).ok()?;
                let any = self.is_trial();
                slip.addrs.retain(|a| any || door::is_global(a.ip()));
                slip.addrs.truncate(MAX_ADDRS);
                return Some((seq, slip));
            }
        }
        None
    }

    /// Where no address leads: looks for the slip of the one at home, leaves one, and calls until it calls back.
    pub(super) async fn meet(self: &Arc<Self>, id: &DeviceId, secret: &Secret) -> Result<quinn::Connection> {
        let (_, slip) = self.find(secret, true, 0).await.context("it has left no word")?;
        if slip.at.abs_diff(now()) > STALE {
            bail!("it is gone for {} s", now().abs_diff(slip.at));
        }
        tracing::debug!(peer = %&id[..8], "it is at {:?}, meets: {}", slip.addrs, slip.meets);
        {
            let mut s = self.state.lock();
            if let Some(o) = s.store.peers.get_mut(id).and_then(|p| p.outside.as_mut()).filter(|o| o.addrs != slip.addrs) {
                o.addrs = slip.addrs.clone();
                s.store.save();
            }
        }
        if !slip.meets {
            return self.call(id, slip.addrs, secret, FAR_HANDSHAKE).await;
        }
        let mine = Slip { addrs: self.to_be_called(), at: now(), meets: true };
        if mine.addrs.is_empty() {
            bail!("nobody says how this device is seen from outside");
        }
        // The way back is open from the first word on, so this does not wait for the slip.
        let calls = async {
            let end = Instant::now() + CALLS;
            loop {
                // A new call each time, as one that hears nothing soon waits for long.
                match self.call(id, slip.addrs.clone(), secret, Duration::from_secs(5)).await {
                    Err(e) if Instant::now() > end => return Err(e.context("nobody called back")),
                    Err(_) => {}
                    ok => return ok,
                }
            }
        };
        let leaves = async {
            if !self.leave(secret, false, &mine).await {
                tracing::debug!("nobody keeps the slip");
            }
            std::future::pending::<()>().await
        };
        tokio::select! {
            r = calls => r,
            () = leaves => unreachable!(),
        }
    }

    /// Calls all of these at once. Whoever answers first is it.
    pub(super) async fn call(&self, id: &DeviceId, addrs: Vec<SocketAddr>, secret: &Secret, most: Duration) -> Result<quinn::Connection> {
        let config = tls::far_client_config(&self.identity, id.clone(), self.keeps_warm(Some(id)), secret.clone())?;
        let begun = Instant::now();
        let mut last = anyhow!("nobody is there");
        let mut attempts = JoinSet::new();
        for a in addrs {
            match self.endpoint.connect_with(config.clone(), a, "wunoo") {
                Ok(c) => {
                    attempts.spawn(async move { anyhow::Ok(timeout(most, c).await??) });
                }
                // This network has no IPv6, for example.
                Err(e) => last = e.into(),
            }
        }
        while let Some(r) = attempts.join_next().await {
            match r? {
                Ok(conn) => return Ok(conn),
                Err(e) => last = e,
            }
        }
        // Without any way out it would be asked again at once.
        tokio::time::sleep((most / 2).saturating_sub(begun.elapsed())).await;
        Err(last.context("from outside"))
    }

    /// The one at home. Leaves word for the others, and calls back whoever calls.
    pub(super) async fn board_loop(self: Arc<Self>) {
        let mut words: HashMap<DeviceId, Word> = HashMap::new();
        loop {
            // Nor as long as nobody knows yet whether there is a better way.
            if !self.away.load(Relaxed) || self.cfg.on_battery || matches!(*self.door.lock(), Door::Off | Door::Looking) {
                words.clear();
                tokio::select! {
                    _ = self.bell.notified() => continue,
                    _ = self.stop.cancelled() => return,
                }
            }
            let shut = self.opened.lock().is_none();
            {
                let s = self.state.lock();
                let mut there = |id: &DeviceId| {
                    let Some(l) = s.live.get(id).filter(|l| l.active && !l.pipe) else { return false };
                    let Some(w) = words.get_mut(id).filter(|_| !l.outside) else { return true };
                    let n = l.conn.stats().udp_rx.datagrams;
                    if w.heard.0 != n || w.heard.1.is_none() {
                        w.heard = (n, Some(Instant::now()));
                    }
                    w.heard.1.is_some_and(|h| h.elapsed() < SILENT)
                };
                let mut all: Vec<_> = s.store.peers.keys().map(|id| (there(id), id)).collect();
                // Those that are out come first.
                all.sort();
                all.truncate(MOST);
                words.retain(|id, _| all.iter().any(|(_, i)| *i == id));
                for (there, id) in all {
                    let w = words.entry(id.clone()).or_default();
                    w.out = if there { None } else { w.out.or_else(|| Some(Instant::now())) };
                }
            }
            // Nobody has said yet how this device is seen, or that has changed. Whoever is asked anything says so.
            if !shut || self.board.seen().is_none() {
                self.board.read(&Place::of(&self.secret_for(&self.id).place(true, 0)), 0).await;
                let open = self.opened.lock().as_ref().map(|o| *o.at.ip());
                if let (Some(was), Some(is)) = (open, self.board.seen())
                    && was != *is.at.ip()
                    && !words.is_empty()
                {
                    tracing::debug!("the address at home is {} now, not {was}", is.at.ip());
                    self.knob.notify_one();
                }
            }
            let closed = matches!(*self.door.lock(), Door::Shut { .. });
            if closed && self.is_met() {
                self.set_door(Door::Meets);
            }
            let mut next = Duration::from_secs(5 * 60);
            for (id, a) in &mut words {
                let secret = self.secret_for(id);
                let (addrs, day) = (self.to_be_called(), now() / DAY);
                let old = a.told.as_ref().is_none_or(|(when, d, to, s)| when.elapsed() > AGAIN || *d != day || *to != addrs || *s != shut);
                if old && !addrs.is_empty() {
                    let ok = self.leave(&secret, true, &Slip { addrs: addrs.clone(), at: now(), meets: shut }).await;
                    a.told = ok.then(|| (Instant::now(), day, addrs, shut));
                    if !ok {
                        next = next.min(Duration::from_secs(15));
                    }
                }
                let Some(since) = a.out.filter(|_| shut && a.told.is_some()) else {
                    if shut && a.heard.1.is_some() {
                        next = next.min(SILENT / 2);
                    }
                    continue;
                };
                // Somebody who has just left comes back soon.
                let each = Duration::from_secs(match since.elapsed().as_secs() {
                    0..120 => 5,
                    120..900 => 20,
                    900..86_400 => 45,
                    _ => 120,
                });
                let each = if self.is_trial() { Duration::from_secs(2) } else { each };
                if a.looked.is_none_or(|l| l.elapsed() >= each) {
                    a.looked = Some(Instant::now());
                    if let Some((seq, slip)) = self.find(&secret, false, a.last).await {
                        a.last = seq;
                        if slip.at.abs_diff(now()) < CALLED {
                            tracing::debug!(peer = %&id[..8], "it calls from {:?}", slip.addrs);
                            tokio::spawn(self.clone().call_back(id.clone(), slip.addrs));
                        }
                    }
                }
                next = next.min(each.saturating_sub(a.looked.map_or(each, |l| l.elapsed())));
            }
            tokio::select! {
                _ = tokio::time::sleep(next.max(Duration::from_millis(200))) => {}
                // Somebody came or left, or it is another network.
                _ = self.bell.notified() => tokio::time::sleep(Duration::from_millis(500)).await,
                _ = self.stop.cancelled() => return,
            }
        }
    }

    /// What goes out there lets in what comes from there. It says nothing, and nobody answers it.
    async fn call_back(self: Arc<Self>, id: DeviceId, addrs: Vec<SocketAddr>) {
        let begun = Instant::now();
        // The one that it had at home may still seem to be there.
        let old = self.state.lock().live.get(&id).map(|l| l.seq);
        let back = || self.state.lock().live.get(&id).is_some_and(|l| l.active && !l.pipe && Some(l.seq) != old);
        while begun.elapsed() < Duration::from_secs(25) && !back() {
            for a in &addrs {
                let mut b: [u8; 24] = rand::random();
                // Nothing that could be the first word of a link, or an answer of the board.
                b[0] &= 0x1f;
                self.gate.say(*a, &b);
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    }

    /// Whether somebody who calls at the same moment gets through, as far as one can know.
    pub(super) fn is_met(&self) -> bool {
        self.board.seen().is_some_and(|s| s.steady || !door::own_global().is_empty())
    }

    /// In tests all of the internet is on one machine.
    pub(super) fn is_trial(&self) -> bool {
        self.board.any()
    }
}
