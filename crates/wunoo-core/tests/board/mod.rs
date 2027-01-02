//! A board of our own, with as many nodes as one likes, all in this process. For tests, and for `examples/away.rs`.

use std::{
    collections::HashMap,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket},
    sync::{Arc, Mutex},
    thread,
};

use aws_lc_rs::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};

use super::bencode::{B, put, put_int};

type Number = [u8; 20];

fn sha1(b: &[u8]) -> Number {
    digest(&SHA1_FOR_LEGACY_USE_ONLY, b).as_ref().try_into().unwrap()
}

fn compact(a: SocketAddrV4) -> Vec<u8> {
    [&a.ip().octets()[..], &a.port().to_be_bytes()].concat()
}

/// What one of them keeps: the key, the number that grows, the signature and the text.
type Kept = HashMap<Number, (Vec<u8>, i64, Vec<u8>, Vec<u8>)>;

/// Begins `many`, at these addresses in turn, and says where they are. They know each other from the start. Every fifth one
/// is gone, and every seventh answers and keeps nothing, as with the real one.
pub fn begin(ips: &[Ipv4Addr], many: usize) -> Vec<SocketAddrV4> {
    let one = |i: usize| (sha1(format!("node {i}").as_bytes()), UdpSocket::bind((ips[i % ips.len()], 0)).unwrap());
    let socks: Vec<_> = (0..many).map(one).collect();
    let at = |s: &UdpSocket| if let SocketAddr::V4(a) = s.local_addr().unwrap() { a } else { unreachable!() };
    let all: Arc<Vec<(Number, SocketAddrV4)>> = Arc::new(socks.iter().map(|(n, s)| (*n, at(s))).collect());
    for (i, (id, s)) in socks.into_iter().enumerate() {
        if i % 5 == 4 {
            continue;
        }
        let (all, kept) = (all.clone(), Mutex::new(Kept::new()));
        thread::spawn(move || {
            let mut b = [0; 2000];
            loop {
                // Windows says here that somebody has not got an answer.
                let Ok((n, SocketAddr::V4(from))) = s.recv_from(&mut b) else { continue };
                let refuses = i % 7 == 6 && b[..n].windows(6).any(|w| w == b"3:put1");
                if refuses {
                    let _ = s.send_to(&refusal(&b[..n]), from);
                } else if let Some(a) = answer(&id, &all, &mut kept.lock().unwrap(), from, &b[..n]) {
                    let _ = s.send_to(&a, from);
                }
            }
        });
    }
    all.iter().map(|(_, a)| *a).collect()
}

fn refusal(q: &[u8]) -> Vec<u8> {
    let mut e = b"d1:eli203e13:invalid tokene".to_vec();
    put(&mut e, "t");
    put(&mut e, B::read(q).unwrap().text("t").unwrap());
    e.extend(b"1:y1:ee");
    e
}

fn answer(id: &Number, all: &[(Number, SocketAddrV4)], kept: &mut Kept, from: SocketAddrV4, q: &[u8]) -> Option<Vec<u8>> {
    let q = B::read(q)?;
    assert_eq!((q.text("y"), q.int("ro")), (Some(&b"q"[..]), Some(1)));
    let (a, t) = (q.get("a")?, q.text("t")?);
    let token = sha1(&compact(from));
    let mut r = b"d2:id".to_vec();
    put(&mut r, id);
    match q.text("q")? {
        b"get" => {
            let target: Number = a.text("target")?.try_into().ok()?;
            let has = kept.get(&target);
            if let Some((k, ..)) = has {
                put(&mut r, "k");
                put(&mut r, k);
            }
            let mut near = all.to_vec();
            near.sort_by_key(|(n, _)| -> Number { std::array::from_fn(|i| n[i] ^ target[i]) });
            put(&mut r, "nodes");
            put(&mut r, near.iter().take(8).flat_map(|(n, a)| [&n[..], &compact(*a)].concat()).collect::<Vec<_>>());
            if let Some((_, seq, sig, _)) = has {
                put(&mut r, "seq");
                put_int(&mut r, *seq);
                put(&mut r, "sig");
                put(&mut r, sig);
            }
            put(&mut r, "token");
            put(&mut r, token);
            if let Some((.., v)) = has {
                put(&mut r, "v");
                put(&mut r, v);
            }
        }
        b"put" => {
            let (k, v, seq) = (a.text("k")?, a.text("v")?, a.int("seq")?);
            assert!(v.len() < 990 && a.text("sig")?.len() == 64 && k.len() == 32);
            let at = sha1(k);
            if a.text("token")? != token || kept.get(&at).is_some_and(|(_, old, ..)| *old >= seq) {
                let mut e = b"d1:eli302e3:olde".to_vec();
                put(&mut e, "t");
                put(&mut e, t);
                e.extend(b"1:y1:ee");
                return Some(e);
            }
            kept.insert(at, (k.to_vec(), seq, a.text("sig")?.to_vec(), v.to_vec()));
        }
        _ => return None,
    }
    r.push(b'e');
    let mut o = b"d2:ip".to_vec();
    put(&mut o, compact(from));
    put(&mut o, "r");
    o.extend(r);
    put(&mut o, "t");
    put(&mut o, t);
    o.extend(b"1:y1:re");
    Some(o)
}
