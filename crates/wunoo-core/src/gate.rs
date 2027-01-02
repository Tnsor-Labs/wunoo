//! What a stranger from the internet sends is dropped before anything looks at it, see `door.rs`.
//!
//! It is not enough to refuse a link. QUIC answers some things by itself: whoever speaks another version is told
//! which ones there are, and whoever goes on with a link that is long gone is told so. Each of these would say
//! that there is something at this address.

use std::{
    collections::HashMap,
    fmt,
    io::{self, IoSliceMut},
    net::{SocketAddr, SocketAddrV4, UdpSocket},
    pin::Pin,
    sync::{Arc, OnceLock, atomic::{AtomicBool, Ordering::Relaxed}},
    task::{Context, Poll},
    time::Duration,
};

use parking_lot::Mutex;
use quinn::{AsyncUdpSocket, Runtime, UdpPoller, udp::{RecvMeta, Transmit}};
use quinn_proto::{ConnectionId, ConnectionIdGenerator, HashedConnectionIdGenerator};
use tokio::sync::oneshot;

use crate::bencode::B;

/// A question to somebody who speaks something else than QUIC.
type Asked = HashMap<(SocketAddr, [u8; 4]), oneshot::Sender<Vec<u8>>>;

/// Who it is from, and the number that it chose for a new link.
type Guest = dyn Fn(SocketAddr, Option<&[u8]>) -> bool + Send + Sync;

pub struct Gate {
    socket: Arc<dyn AsyncUdpSocket>,
    /// Tells the numbers of our links from others.
    ours: HashedConnectionIdGenerator,
    pub shut: AtomicBool,
    /// Whose answers are for `board.rs`.
    asked: Mutex<Asked>,
    may: OnceLock<Box<Guest>>,
}

impl fmt::Debug for Gate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.socket.fmt(f)
    }
}

/// A packet, as far as anybody can read it.
#[derive(Debug, PartialEq)]
enum Is<'a> {
    /// Of a link that there is. It has one of our numbers.
    Going(&'a [u8]),
    /// The first one of a new link.
    New(&'a [u8]),
    Nonsense,
}

const OURS: usize = 8;

fn read(p: &[u8]) -> Is<'_> {
    let Some(first) = p.first() else { return Is::Nonsense };
    if first & 0x80 == 0 {
        return p.get(1..=OURS).map_or(Is::Nonsense, Is::Going);
    }
    let Some(id) = p.get(5).and_then(|n| p.get(6..6 + usize::from(*n))) else { return Is::Nonsense };
    match (&p[1..5], first & 0x30) {
        ([0, 0, 0, 1], _) if id.len() == OURS => Is::Going(id),
        ([0, 0, 0, 1], 0) => Is::New(id),
        _ => Is::Nonsense,
    }
}

impl Gate {
    /// The socket for the endpoint, and how it gives its links their numbers.
    pub fn before(socket: UdpSocket) -> io::Result<(Arc<Self>, quinn::EndpointConfig)> {
        let key = rand::random();
        let mut config = quinn::EndpointConfig::default();
        config.cid_generator(move || Box::new(HashedConnectionIdGenerator::from_key(key)));
        let socket = quinn::TokioRuntime.wrap_udp_socket(socket)?;
        Ok((Arc::new(Self { socket, ours: HashedConnectionIdGenerator::from_key(key), shut: false.into(), asked: Mutex::default(), may: OnceLock::new() }), config))
    }

    /// Who is let in while it is shut.
    pub fn lets_in(&self, who: impl Fn(SocketAddr, Option<&[u8]>) -> bool + Send + Sync + 'static) {
        let _ = self.may.set(Box::new(who));
    }

    /// Sends something that is no link, from the port of the links. Whether it got there nobody knows.
    pub fn say(&self, to: SocketAddr, what: &[u8]) {
        let t = Transmit { destination: self.written(to), ecn: None, contents: what, segment_size: None, src_ip: None };
        if let Err(e) = self.socket.try_send(&t) {
            tracing::debug!("nothing goes to {to}: {e}");
        }
    }

    /// The same, and waits for the answer, which has the number `t`.
    pub async fn ask(&self, to: SocketAddrV4, t: [u8; 4], what: &[u8], most: Duration) -> Option<Vec<u8>> {
        struct Forget<'a>(&'a Gate, (SocketAddr, [u8; 4]));
        impl Drop for Forget<'_> {
            fn drop(&mut self) {
                self.0.asked.lock().remove(&self.1);
            }
        }
        let (tx, rx) = oneshot::channel();
        let key = (to.into(), t);
        self.asked.lock().insert(key, tx);
        let _forget = Forget(self, key);
        self.say(to.into(), what);
        tokio::time::timeout(most, rx).await.ok()?.ok()
    }

    /// A socket for both kinds of addresses knows only the newer one.
    fn written(&self, to: SocketAddr) -> SocketAddr {
        match (to, self.socket.local_addr()) {
            (SocketAddr::V4(v4), Ok(SocketAddr::V6(_))) => (v4.ip().to_ipv6_mapped(), v4.port()).into(),
            _ => to,
        }
    }

    /// Takes it, if somebody waits for it.
    fn is_answer(&self, from: SocketAddr, p: &[u8]) -> bool {
        if p.first() != Some(&b'd') {
            return false;
        }
        let from = SocketAddr::new(from.ip().to_canonical(), from.port());
        let mut asked = self.asked.lock();
        if !asked.keys().any(|(who, _)| *who == from) {
            return false;
        }
        let Some(t) = B::read(p).and_then(|b| b.text("t")?.try_into().ok()) else { return false };
        asked.remove(&(from, t)).is_some_and(|tx| tx.send(p.to_vec()).is_ok())
    }

    fn good(&self, from: SocketAddr, p: &[u8]) -> bool {
        let new = match read(p) {
            Is::Going(id) if self.ours.validate(&ConnectionId::new(id)).is_ok() => return true,
            Is::New(id) => Some(id),
            _ => None,
        };
        self.may.get().is_none_or(|may| may(from, new))
    }
}

impl AsyncUdpSocket for Gate {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        self.socket.clone().create_io_poller()
    }

    fn try_send(&self, t: &Transmit) -> io::Result<()> {
        self.socket.try_send(t)
    }

    fn poll_recv(&self, cx: &mut Context, bufs: &mut [IoSliceMut<'_>], meta: &mut [RecvMeta]) -> Poll<io::Result<usize>> {
        let got = self.socket.poll_recv(cx, bufs, meta);
        if let Poll::Ready(Ok(n)) = got {
            let (shut, asks) = (self.shut.load(Relaxed), !self.asked.lock().is_empty());
            if !shut && !asks {
                return got;
            }
            for (m, b) in meta.iter_mut().zip(bufs.iter()).take(n) {
                // Several of the same size may come as one, all of them from there.
                let all = || b[..m.len].chunks(m.stride.max(1));
                let answers = asks && all().filter(|p| self.is_answer(m.addr, p)).count() > 0;
                let bad = answers || (shut && all().any(|p| !self.good(m.addr, p)));
                if bad {
                    m.len = 0;
                }
            }
        }
        got
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    fn max_transmit_segments(&self) -> usize {
        self.socket.max_transmit_segments()
    }

    fn max_receive_segments(&self) -> usize {
        self.socket.max_receive_segments()
    }

    fn may_fragment(&self) -> bool {
        self.socket.may_fragment()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_a_packet_is() {
        let long = |first: u8, version: u32, id: &[u8]| [&[first][..], &version.to_be_bytes(), &[id.len() as u8], id, &[0; 30]].concat();
        assert_eq!(read(&long(0xc3, 1, &[7; 20])), Is::New(&[7; 20]));
        assert_eq!(read(&long(0xc3, 1, &[7; 8])), Is::Going(&[7; 8]));
        assert_eq!(read(&long(0xe3, 1, &[7; 8])), Is::Going(&[7; 8]));
        // Another version, and one that is no beginning.
        assert_eq!(read(&long(0xc3, 0x1a2a_3a4a, &[7; 20])), Is::Nonsense);
        assert_eq!(read(&long(0xe3, 1, &[7; 20])), Is::Nonsense);
        assert_eq!(read(&[0x43, 1, 2, 3, 4, 5, 6, 7, 8, 9]), Is::Going(&[1, 2, 3, 4, 5, 6, 7, 8]));
        for bad in [&[][..], &[0x43, 1, 2], &[0xc3, 0, 0, 0, 1], &[0xc3, 0, 0, 0, 1, 20, 1, 2]] {
            assert_eq!(read(bad), Is::Nonsense, "{bad:?}");
        }
    }
}
