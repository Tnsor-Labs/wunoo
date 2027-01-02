//! A public notice board without an owner: what BitTorrent calls its DHT. Millions of programs keep a little of it each.
//!
//! On it a device leaves a slip that says where it is now, and only the one that it is meant for finds the slip and can read
//! it, see `node/meet.rs`. Whoever keeps it sees an address that asks for a number, and a few bytes that mean nothing to
//! anybody. Nothing else of Wunoo goes there.
//!
//! It is spoken through the socket of the links, so that every answer says under which address and port that one is seen from
//! outside. Others are only asked: Wunoo says that it keeps nothing itself (BEP 43). Notices are those of BEP 44.

use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use aws_lc_rs::{
    aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    digest::{SHA1_FOR_LEGACY_USE_ONLY, digest},
    signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey},
};
use parking_lot::Mutex;
use rand::{random, seq::SliceRandom};
use tokio::task::JoinSet;

use crate::{
    bencode::{B, put, put_int},
    door::is_global,
    gate::Gate,
};

/// Where somebody begins who knows nobody yet.
const START: &[&str] = &["router.bittorrent.com:6881", "dht.transmissionbt.com:6881", "router.utorrent.com:6881", "dht.libtorrent.org:25401"];
/// As many keep a notice.
const COPIES: usize = 8;
const AT_ONCE: usize = 6;
/// More than it ever takes, if nobody lies.
const MOST: usize = 90;
const ANSWER: Duration = Duration::from_millis(1500);
/// Many are gone for long. After this time others are asked as well, in place of who says nothing.
const SLOW: Duration = Duration::from_millis(400);
/// What is on a notice, so that its length says nothing.
const LONG: usize = 200;

pub type Number = [u8; 20];

/// Where a notice hangs, and how it is written and read. Whoever has the same secret comes to the same one, and nobody else.
pub struct Place {
    at: Number,
    pen: Ed25519KeyPair,
    ink: LessSafeKey,
}

impl Place {
    pub fn of(secret: &[u8; 32]) -> Self {
        let seed = blake3::derive_key("wunoo 2027 the pen for the board", secret);
        let ink = blake3::derive_key("wunoo 2027 the ink for the board", secret);
        let pen = Ed25519KeyPair::from_seed_unchecked(&seed).expect("any seed will do");
        let at = digest(&SHA1_FOR_LEGACY_USE_ONLY, pen.public_key().as_ref()).as_ref().try_into().unwrap();
        Self { at, pen, ink: LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &ink).unwrap()) }
    }

    fn write(&self, what: &[u8]) -> Vec<u8> {
        let nonce: [u8; NONCE_LEN] = random();
        let mut b = (what.len() as u16).to_be_bytes().to_vec();
        b.extend(what);
        b.resize(LONG, 0);
        self.ink.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut b).unwrap();
        [&nonce[..], &b].concat()
    }

    fn read(&self, b: &[u8]) -> Option<Vec<u8>> {
        let (nonce, b) = b.split_at_checked(NONCE_LEN)?;
        let mut b = b.to_vec();
        let b = self.ink.open_in_place(Nonce::try_assume_unique_for_key(nonce).ok()?, Aad::empty(), &mut b).ok()?;
        let (long, b) = b.split_at_checked(2)?;
        b.get(..u16::from_be_bytes([long[0], long[1]]).into()).map(<[u8]>::to_vec)
    }

    /// The newest that is there, if it is genuine.
    fn found(&self, r: &B) -> Option<(i64, Vec<u8>)> {
        let (v, seq, sig) = (r.text("v")?, r.int("seq")?, r.text("sig")?);
        UnparsedPublicKey::new(&ED25519, self.pen.public_key().as_ref()).verify(&signed(seq, v), sig).ok()?;
        Some((seq, self.read(v)?))
    }
}

fn signed(seq: i64, v: &[u8]) -> Vec<u8> {
    let mut s = b"3:seq".to_vec();
    put_int(&mut s, seq);
    put(&mut s, "v");
    put(&mut s, v);
    s
}

/// One that keeps a part of it.
#[derive(Clone)]
struct Keeper {
    at: SocketAddrV4,
    token: Vec<u8>,
}

/// How this device is seen from outside.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    pub at: SocketAddrV4,
    /// From everywhere the same. Otherwise nobody can know in advance which port a link will have.
    pub steady: bool,
}

pub struct Board {
    gate: Arc<Gate>,
    id: Number,
    /// Where to begin, and whether addresses that are not in the internet are fine, as in tests.
    start: Mutex<(Vec<String>, bool)>,
    /// They have answered, the last one first. They are kept for the next time.
    known: Mutex<VecDeque<SocketAddrV4>>,
    file: PathBuf,
    /// Whoever is responsible for a place.
    keepers: Mutex<HashMap<Number, (Instant, Vec<Keeper>)>>,
    /// Who has said it, and what.
    seen: Mutex<VecDeque<(SocketAddrV4, SocketAddrV4, Instant)>>,
}

impl Board {
    pub fn new(gate: Arc<Gate>, file: PathBuf) -> Self {
        // For development and tests, where there is another one. No test ever gets to the real one.
        let start = match std::env::var("WUNOO_BOARD") {
            _ if cfg!(test) => (vec![], true),
            Ok(s) => (s.split(',').map(str::to_owned).collect(), true),
            Err(_) => (START.iter().map(|s| (*s).to_owned()).collect(), false),
        };
        let known = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { gate, id: random(), start: Mutex::new(start), known: Mutex::new(known), file, keepers: Mutex::default(), seen: Mutex::default() }
    }

    #[cfg(test)]
    pub fn begin_at(&self, all: Vec<String>) {
        *self.start.lock() = (all, true);
    }

    /// Whether it is another board than the real one, where any address is fine.
    pub fn any(&self) -> bool {
        self.start.lock().1
    }

    /// Another network: nothing of what was seen holds any more.
    pub fn elsewhere(&self) {
        self.seen.lock().clear();
        self.keepers.lock().clear();
    }

    /// Nothing, as long as too few have said it: one alone may lie.
    pub fn seen(&self) -> Option<Seen> {
        let mut all = self.seen.lock();
        all.retain(|(_, _, when)| when.elapsed() < Duration::from_secs(15 * 60));
        let (mut ips, mut ports) = (HashMap::<_, usize>::new(), HashMap::<_, usize>::new());
        for (_, at, _) in all.iter() {
            *ips.entry(*at.ip()).or_default() += 1;
            *ports.entry(*at).or_default() += 1;
        }
        let (ip, of_ip) = ips.into_iter().max_by_key(|(_, n)| *n)?;
        let (at, n) = ports.into_iter().filter(|(at, _)| *at.ip() == ip).max_by_key(|(_, n)| *n)?;
        (of_ip >= 3 && of_ip * 3 > all.len() * 2).then_some(Seen { at, steady: n * 4 >= of_ip * 3 })
    }

    /// What hangs there. `than`: only what is newer. Quick, if it is known already who keeps it.
    pub async fn read(self: &Arc<Self>, p: &Place, than: i64) -> Option<(i64, Vec<u8>)> {
        let newer = |b: Option<(i64, Vec<u8>)>| b.filter(|(seq, _)| *seq > than);
        let near = self.keepers.lock().get(&p.at).filter(|(when, k)| when.elapsed() < Duration::from_secs(20 * 60) && k.len() >= 3).map(|(_, k)| k.clone());
        if let Some(mut near) = near {
            near.shuffle(&mut rand::rng());
            let (mut all, mut best, mut said) = (JoinSet::new(), None, 0);
            for k in near.into_iter().take(4) {
                let (me, at) = (self.clone(), p.at);
                all.spawn(async move { me.ask(k.at, &get(&me.id, &at)).await });
            }
            while let Some(r) = all.join_next().await {
                let Ok(Some(a)) = r else { continue };
                said += 1;
                best = best.max(a.with(|r| p.found(r)));
            }
            if said >= 2 {
                return newer(best);
            }
        }
        newer(self.look(p, 3).await.1)
    }

    /// Hangs it up, and says how many have taken it. `seq` has to be larger than before.
    pub async fn write(self: &Arc<Self>, p: &Place, seq: i64, what: &[u8]) -> usize {
        let v = p.write(what);
        let sig = p.pen.sign(&signed(seq, &v));
        let mut all = JoinSet::new();
        let mut near = self.look(p, usize::MAX).await.0.into_iter();
        let hang = |all: &mut JoinSet<bool>, k: Keeper| {
            let mut a = b"d2:id".to_vec();
            put(&mut a, self.id);
            put(&mut a, "k");
            put(&mut a, p.pen.public_key());
            put(&mut a, "seq");
            put_int(&mut a, seq);
            put(&mut a, "sig");
            put(&mut a, sig.as_ref());
            put(&mut a, "token");
            put(&mut a, &k.token);
            put(&mut a, "v");
            put(&mut a, &v);
            a.push(b'e');
            let (me, q) = (self.clone(), query("put", &a));
            // On a weak link one of them gets lost easily. Nothing happens if it comes twice.
            all.spawn(async move { me.ask(k.at, &q).await.is_some() || me.ask(k.at, &q).await.is_some() });
        };
        near.by_ref().take(COPIES).for_each(|k| hang(&mut all, k));
        let mut taken = 0;
        while let Some(r) = all.join_next().await {
            if r.unwrap_or(false) {
                taken += 1;
            } else if let Some(k) = near.next() {
                // Some answer everybody and keep nothing.
                hang(&mut all, k);
            }
        }
        tracing::debug!("{taken} keep a notice");
        taken
    }

    /// Goes from one to the next that is nearer, until it has those that are responsible, and some more. It ends earlier once
    /// `enough` had it.
    async fn look(self: &Arc<Self>, p: &Place, enough: usize) -> (Vec<Keeper>, Option<(i64, Vec<u8>)>) {
        enum Is {
            New,
            Asked,
            Good(Vec<u8>),
        }
        let any = self.start.lock().1;
        let far = |id: &[u8]| -> Number { std::array::from_fn(|i| id[i] ^ p.at[i]) };
        // The nearest first. Two cannot be equally near, and one that is at many numbers is asked once.
        let mut all: BTreeMap<Number, (SocketAddrV4, Is)> = BTreeMap::new();
        let mut asked: HashSet<SocketAddrV4> = HashSet::new();
        // Who has not answered yet, and since when.
        let mut open: HashMap<SocketAddrV4, Instant> = HashMap::new();
        let (mut runs, mut best, mut had) = (JoinSet::new(), None, vec![]);
        let ask = |runs: &mut JoinSet<_>, open: &mut HashMap<_, _>, at| {
            open.insert(at, Instant::now());
            let (me, q) = (self.clone(), get(&self.id, &p.at));
            runs.spawn(async move { (at, me.ask(at, &q).await) });
        };
        let mut first: Vec<SocketAddrV4> = self.known.lock().iter().take(2 * AT_ONCE).copied().collect();
        if first.len() < AT_ONCE {
            first.extend(self.starts().await);
        }
        for at in first {
            if asked.insert(at) {
                ask(&mut runs, &mut open, at);
            }
        }
        let mut started_over = false;
        loop {
            let slow: HashSet<_> = open.iter().filter(|(_, when)| when.elapsed() > SLOW).map(|(at, _)| *at).collect();
            while open.len() < AT_ONCE + slow.len() && asked.len() < MOST {
                let next = all.values_mut().filter(|(at, _)| !slow.contains(at)).take(COPIES).find(|(_, is)| matches!(is, Is::New));
                let Some((at, is)) = next else { break };
                *is = Is::Asked;
                if asked.insert(*at) {
                    ask(&mut runs, &mut open, *at);
                }
            }
            let nearest = all.values().filter(|(at, _)| !slow.contains(at)).take(COPIES);
            if nearest.filter(|(_, is)| matches!(is, Is::Good(_))).count() == COPIES {
                break;
            }
            let next = tokio::select! {
                r = runs.join_next() => r,
                () = tokio::time::sleep(SLOW / 4) => continue,
            };
            let Some(r) = next else {
                // All that were known are gone.
                if all.is_empty() && !started_over {
                    started_over = true;
                    for at in self.starts().await {
                        if asked.insert(at) {
                            ask(&mut runs, &mut open, at);
                        }
                    }
                    if !runs.is_empty() {
                        continue;
                    }
                }
                break;
            };
            let Ok((at, answer)) = r else { continue };
            open.remove(&at);
            let Some(a) = answer else {
                all.retain(|_, (o, _)| *o != at);
                continue;
            };
            a.with(|r| {
                if let Some(f) = p.found(r) {
                    had.push(Keeper { at, token: r.text("token").unwrap_or_default().to_vec() });
                    best = best.take().max(Some(f));
                }
                let id = r.text("id").filter(|i| i.len() == 20)?;
                all.retain(|_, (o, _)| *o != at);
                // Without this nothing can be left there.
                if let Some(token) = r.text("token").filter(|t| !t.is_empty()) {
                    all.insert(far(id), (at, Is::Good(token.to_vec())));
                }
                for n in r.text("nodes")?.chunks_exact(26).take(16) {
                    let to = compact(&n[20..])?;
                    if to.port() != 0 && (any || is_global((*to.ip()).into())) && !asked.contains(&to) {
                        all.entry(far(&n[..20])).or_insert((to, Is::New));
                    }
                }
                Some(())
            });
            if had.len() >= enough {
                break;
            }
        }
        let good = all.into_values().filter_map(|(at, is)| if let Is::Good(token) = is { Some(Keeper { at, token }) } else { None });
        let keepers: Vec<_> = good.collect();
        tracing::debug!("asked {} about a notice, found: {}", asked.len(), best.is_some());
        let mut k = self.keepers.lock();
        k.retain(|_, (when, _)| when.elapsed() < Duration::from_secs(60 * 60));
        // If it has ended early, those that had it are the ones to ask again.
        k.insert(p.at, (Instant::now(), if had.len() < enough { keepers.iter().take(COPIES).cloned().collect() } else { had }));
        drop(k);
        self.keep();
        (keepers, best)
    }

    async fn starts(&self) -> Vec<SocketAddrV4> {
        let (all, any) = self.start.lock().clone();
        let mut found = vec![];
        for s in all {
            let Ok(Ok(at)) = tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host(s)).await else { continue };
            found.extend(at.filter_map(|a| if let SocketAddr::V4(a) = a { (any || is_global((*a.ip()).into())).then_some(a) } else { None }).take(3));
        }
        found
    }

    /// An answer, if it is one. All others are as good as silence.
    async fn ask(&self, to: SocketAddrV4, q: &[u8]) -> Option<Answer> {
        // The place for it is in every question.
        let (t, mut q) = (random::<[u8; 4]>(), q.to_vec());
        let end = q.len();
        q[end - END.len() - 4..end - END.len()].copy_from_slice(&t);
        let a = Answer(self.gate.ask(to, t, &q, ANSWER).await?);
        let b = B::read(&a.0)?;
        if b.text("y") != Some(b"r") {
            tracing::debug!("{to} does not want to: {:?}", b.get("e"));
            return None;
        }
        if let Some(at) = b.text("ip").filter(|i| i.len() == 6).and_then(compact) {
            let (mut s, any) = (self.seen.lock(), self.any());
            // Somebody with many of them has one voice.
            s.retain(|(who, ..)| *who != to && (any || who.ip() != to.ip()));
            // The address at home has changed. Whoever said so before did not know it.
            s.retain(|(_, was, when)| was.ip() == at.ip() || when.elapsed() < Duration::from_secs(60));
            s.push_back((to, at, Instant::now()));
            if s.len() > 24 {
                s.pop_front();
            }
        }
        let mut known = self.known.lock();
        if !known.iter().take(40).any(|k| *k == to) {
            known.retain(|k| *k != to);
            known.push_front(to);
            known.truncate(80);
        }
        Some(a)
    }

    fn keep(&self) {
        let known: Vec<_> = self.known.lock().iter().copied().collect();
        if let Err(e) = crate::identity::write_private(&self.file, &serde_json::to_vec(&known).unwrap_or_default()) {
            tracing::debug!("{}: {e}", self.file.display());
        }
    }
}

struct Answer(Vec<u8>);

impl Answer {
    fn with<T>(&self, f: impl FnOnce(&B) -> Option<T>) -> Option<T> {
        f(B::read(&self.0)?.get("r")?)
    }
}

fn compact(b: &[u8]) -> Option<SocketAddrV4> {
    let b: &[u8; 6] = b.try_into().ok()?;
    Some(SocketAddrV4::new(Ipv4Addr::new(b[0], b[1], b[2], b[3]), u16::from_be_bytes([b[4], b[5]])))
}

/// What follows the number of a question.
const END: &[u8] = b"1:y1:qe";

fn query(what: &str, a: &[u8]) -> Vec<u8> {
    let mut q = b"d1:a".to_vec();
    q.extend(a);
    put(&mut q, "q");
    put(&mut q, what);
    // Nobody should count on this device.
    q.extend(b"2:roi1e1:t4:0000");
    q.extend(END);
    q
}

fn get(me: &Number, at: &Number) -> Vec<u8> {
    let mut a = b"d2:id".to_vec();
    put(&mut a, me);
    put(&mut a, "target");
    put(&mut a, at);
    a.push(b'e');
    query("get", &a)
}

#[cfg(test)]
#[path = "../tests/board/mod.rs"]
pub(crate) mod pretended;
#[cfg(test)]
use crate::bencode;

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        data_encoding::HEXLOWER.decode(hex.as_bytes()).unwrap()
    }

    fn board(start: &[SocketAddrV4]) -> (Arc<Board>, quinn::Endpoint, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let (gate, config) = Gate::before(crate::net::bind(0).unwrap()).unwrap();
        // It is this that reads the socket.
        let e = quinn::Endpoint::new_with_abstract_socket(config, None, gate.clone(), Arc::new(quinn::TokioRuntime)).unwrap();
        let b = Board::new(gate, dir.path().join("board.json"));
        b.begin_at(start.iter().map(ToString::to_string).collect());
        (Arc::new(b), e, dir)
    }

    #[test]
    fn signs_as_all_others_do() {
        // The example of BEP 44.
        let key = bytes("77ff84905a91936367c01360803104f92432fcd904a43511876df5cdf3e7e548");
        let sig = bytes("305ac8aeb6c9c151fa120f120ea2cfb923564e11552d06a5d856091e5e853cff1260d3f39e4999684aa92eb73ffd136e6f4f3ecbfda0ce53a1608ecd7ae21f01");
        assert_eq!(signed(1, b"Hello World!"), b"3:seqi1e1:v12:Hello World!");
        UnparsedPublicKey::new(&ED25519, &key).verify(&signed(1, b"Hello World!"), &sig).unwrap();
        assert_eq!(digest(&SHA1_FOR_LEGACY_USE_ONLY, &key).as_ref(), bytes("4a533d47ec9c7d95b1ad75f576cffc641853b750"));
    }

    #[test]
    fn only_the_right_one_reads_a_notice() {
        let (a, same, b) = (Place::of(&[1; 32]), Place::of(&[1; 32]), Place::of(&[2; 32]));
        assert!(a.at == same.at && a.at != b.at);
        let w = a.write(b"here");
        // It always looks different and is always as long.
        assert!(w != a.write(b"here") && w.len() == a.write(&[7; 190]).len());
        assert_eq!((same.read(&w).as_deref(), b.read(&w), a.read(&w[..40]), a.read(b"")), (Some(&b"here"[..]), None, None, None));
        let mut bent = w;
        bent[30] ^= 1;
        assert!(a.read(&bent).is_none());
    }

    #[tokio::test]
    async fn one_hangs_it_up_and_the_other_finds_it() {
        // On other systems there is only one address for that.
        let ips: Vec<_> = (1..if cfg!(target_os = "linux") { 10 } else { 2 }).map(|n| Ipv4Addr::new(127, 0, 0, n)).collect();
        let all = pretended::begin(&ips, 50);
        // Both begin somewhere else.
        let ((a, ea, home), (b, eb, _)) = (board(&all[..3]), board(&all[30..33]));
        let p = Place::of(&[9; 32]);
        assert_eq!(b.read(&p, 0).await, None);
        assert!(a.write(&p, 5, b"first").await >= 6);
        assert_eq!(b.read(&p, 0).await, Some((5, b"first".to_vec())));
        // By now it knows who keeps it, and only wants what is new.
        assert_eq!(b.read(&p, 5).await, None);
        assert!(a.write(&p, 6, b"second").await >= 6);
        assert_eq!(b.read(&p, 5).await, Some((6, b"second".to_vec())));
        assert_eq!(b.read(&Place::of(&[8; 32]), 0).await, None);
        // How it is seen, which here is as it is. One who lies is not believed.
        let here = SocketAddrV4::new(Ipv4Addr::LOCALHOST, ea.local_addr().unwrap().port());
        a.seen.lock().clear();
        for i in 1..9 {
            a.seen.lock().push_back((SocketAddrV4::new(Ipv4Addr::new(9, 9, 9, i), 9), if i == 1 { "6.6.6.6:6".parse().unwrap() } else { here }, Instant::now()));
        }
        assert_eq!(a.seen(), Some(Seen { at: here, steady: true }));
        for (i, s) in a.seen.lock().iter_mut().enumerate() {
            s.1.set_port(1000 + i as u16);
        }
        assert!(a.seen().is_some_and(|s| !s.steady));
        a.elsewhere();
        assert_eq!(a.seen(), None);
        // Next time it needs nobody to begin with.
        let again = Board::new(a.gate.clone(), home.path().join("board.json"));
        assert!(again.known.lock().len() >= 8);
        assert_eq!(Arc::new(again).read(&p, 0).await.map(|f| f.0), Some(6));
        drop((ea, eb));
    }

    /// Asks the real one, so it is only for a machine that nobody uses, such as one at GitHub.
    #[tokio::test]
    #[ignore]
    async fn the_real_board_keeps_a_notice() {
        let _ = tracing_subscriber::fmt().with_env_filter("wunoo_core=debug").with_test_writer().try_init();
        let ((a, _ea, _), (b, _eb, _)) = (board(&[]), board(&[]));
        for b in [&a, &b] {
            *b.start.lock() = (START.iter().map(|s| (*s).to_owned()).collect(), false);
        }
        let p = Place::of(&random());
        for (who, seq) in [(&a, 1), (&a, 2), (&b, 3)] {
            let begun = Instant::now();
            let n = who.write(&p, seq, format!("notice {seq}").as_bytes()).await;
            println!("{n} keep it, after {:?}; it is steady: {:?}", begun.elapsed(), who.seen().map(|s| s.steady));
            assert!(n >= 4);
            let other = if Arc::ptr_eq(who, &a) { &b } else { &a };
            for _ in 0..3 {
                let begun = Instant::now();
                let got = other.read(&p, 0).await;
                println!("found after {:?}: {}", begun.elapsed(), got.is_some());
                assert_eq!(got, Some((seq, format!("notice {seq}").into_bytes())));
            }
        }
    }

    #[tokio::test]
    async fn nobody_there_is_no_reason_to_wait() {
        let gone = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(at) = gone.local_addr().unwrap() else { unreachable!() };
        let (b, _e, _home) = board(&[at]);
        let begun = Instant::now();
        assert_eq!((b.read(&Place::of(&[9; 32]), 0).await, b.seen()), (None, None));
        assert!(begun.elapsed() < Duration::from_secs(5));
        // Nobody else can answer in place of whoever was asked.
        let (asked, other) = (std::net::UdpSocket::bind("127.0.0.1:0").unwrap(), std::net::UdpSocket::bind("127.0.0.1:0").unwrap());
        let (SocketAddr::V4(to), here) = (asked.local_addr().unwrap(), _e.local_addr().unwrap().port()) else { unreachable!() };
        let speaks = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            other.send_to(b"d1:t4:abcd1:y1:re", ("127.0.0.1", here)).unwrap();
            asked.send_to(b"d1:t4:abce1:y1:re", ("127.0.0.1", here)).unwrap();
        };
        let (a, ()) = tokio::join!(b.gate.ask(to, *b"abcd", b"?", Duration::from_millis(500)), speaks);
        assert_eq!(a, None);
    }
}
