//! A way in from the internet, for the devices of the user and for nobody else.
//!
//! There is no server. The router at home is asked to let one port through to this computer, and the devices of
//! the group are told where that is while they are connected. Somewhere else they come straight to it.
//!
//! What is open to the internet is found within hours by those who try every address. So nobody else is to see it:
//! the first packet of a link has a number in it that whoever calls may choose. Ours is made with a secret that
//! only the two devices have. Whoever calls without it hears nothing, as if nothing was there (`gate.rs`). Behind that there is
//! the same encryption as at home, and only the device that the secret was for gets through.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use parking_lot::Mutex;
use quinn_proto::ConnectionId;
use rand::random;
use tokio::{net::UdpSocket, time::timeout};

use crate::net;

// Who may come in

/// The secret of two devices. It follows from the key of the one that has the door, so nothing has to be kept, and
/// it is worth nothing any more once the other one was removed.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret([u8; 32]);

const NONCE: usize = 8;
/// As long as the number may be.
const KNOCK: usize = 20;

impl Secret {
    pub fn of(private: &[u8], guest: &str) -> Self {
        let mine = blake3::derive_key("wunoo 2027 who may come in from outside", private);
        Self(*blake3::keyed_hash(&mine, guest.as_bytes()).as_bytes())
    }

    pub fn read(s: &str) -> Option<Self> {
        Some(Self(data_encoding::HEXLOWER.decode(s.as_bytes()).ok()?.try_into().ok()?))
    }

    /// The place on the board where one of the two leaves word for the other one, see `board.rs`. Each day it is another
    /// one, so that nobody who keeps notices can tell for long that they belong together.
    pub fn place(&self, by_host: bool, day: u64) -> [u8; 32] {
        let what = [&[u8::from(by_host)][..], &day.to_be_bytes()].concat();
        *blake3::keyed_hash(&blake3::derive_key("wunoo 2027 where we leave word", &self.0), &what).as_bytes()
    }

    pub fn written(&self) -> String {
        data_encoding::HEXLOWER.encode(&self.0)
    }

    fn seal(&self, nonce: &[u8]) -> [u8; KNOCK - NONCE] {
        blake3::keyed_hash(&self.0, nonce).as_bytes()[..KNOCK - NONCE].try_into().unwrap()
    }

    /// Another one each time.
    pub fn knock(&self) -> ConnectionId {
        let nonce: [u8; NONCE] = random();
        let mut k = [0; KNOCK];
        k[..NONCE].copy_from_slice(&nonce);
        k[NONCE..].copy_from_slice(&self.seal(&nonce));
        ConnectionId::new(&k)
    }

    pub fn is_knock(&self, k: &[u8]) -> bool {
        use subtle::ConstantTimeEq;
        k.len() == KNOCK && bool::from(self.seal(&k[..NONCE]).ct_eq(&k[NONCE..]))
    }
}

/// Whether it is an address in the internet. Those of a provider that gives one to many homes are not.
pub fn is_global(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            !(v4.is_private() || v4.is_loopback() || v4.is_link_local() || a == 0 || a >= 224 || (a == 100 && (64..128).contains(&b)))
        }
        IpAddr::V6(v6) => v6.segments()[0] & 0xe000 == 0x2000,
    }
}

/// Whether somebody there is not in the network of this device. With IPv6 everybody has an address of the internet.
pub fn is_outside(ip: IpAddr) -> bool {
    /// Strangers may send a lot, and it is asked for each packet of theirs.
    static NETWORKS: Mutex<Option<(Instant, Vec<if_addrs::Interface>)>> = Mutex::new(None);
    let ip = ip.to_canonical();
    if !is_global(ip) {
        return false;
    }
    let mut all = NETWORKS.lock();
    if all.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(5)) {
        *all = Some((Instant::now(), if_addrs::get_if_addrs().unwrap_or_default()));
    }
    !all.iter().flat_map(|(_, all)| all).any(|i| match (&i.addr, ip) {
        (if_addrs::IfAddr::V4(o), IpAddr::V4(ip)) => {
            let mask = u32::from(o.netmask);
            mask != 0 && u32::from(o.ip) & mask == u32::from(ip) & mask
        }
        (if_addrs::IfAddr::V6(o), IpAddr::V6(ip)) => o.ip.segments()[..4] == ip.segments()[..4],
        _ => false,
    })
}

/// Addresses of this device that are good everywhere, if nothing in between forbids it.
pub fn own_global() -> Vec<Ipv6Addr> {
    let all = net::local_addrs().into_iter();
    all.filter_map(|a| if let IpAddr::V6(a) = a { is_global(a.into()).then_some(a) } else { None }).take(3).collect()
}

// The router

/// Why there is no way in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Shut {
    /// No router answers, or it lets no program ask for that.
    NoRouter,
    /// The router has no address of its own in the internet. The provider gives one to many homes.
    Shared,
    /// It was asked, and does not want to.
    Refused,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Door {
    #[default]
    Off,
    Looking,
    /// Where the others come in.
    Open { at: String },
    /// There is none, but it can be met halfway: both call each other at the same moment.
    Meets,
    Shut { why: Shut },
}

impl std::fmt::Display for Shut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Shut {}

/// Whom to ask. Another one in tests.
#[derive(Debug, Clone)]
pub struct Ways {
    /// Where the router listens, or might.
    pub routers: Vec<SocketAddrV4>,
    /// Where all are asked who the router is.
    pub all: SocketAddr,
    /// An address of this network is as good as one in the internet.
    pub anywhere: bool,
}

const PORT_OF_ROUTERS: u16 = 5351;

impl Ways {
    pub fn usual() -> Self {
        let routers = routers().into_iter().map(|r| SocketAddrV4::new(r, PORT_OF_ROUTERS)).collect();
        Self { routers, all: (Ipv4Addr::new(239, 255, 255, 250), 1900).into(), anywhere: false }
    }
}

/// The router of this network, or where most of them are.
fn routers() -> Vec<Ipv4Addr> {
    #[cfg(target_os = "linux")]
    if let Some(r) = std::fs::read_to_string("/proc/net/route").ok().and_then(|t| by_table(&t)) {
        return vec![r];
    }
    let Some(IpAddr::V4(me)) = net::own_address((Ipv4Addr::new(1, 1, 1, 1), 53).into()) else { return vec![] };
    if !me.is_private() {
        return vec![];
    }
    let [a, b, c, d] = me.octets();
    [1, 254].into_iter().filter(|n| *n != d).map(|n| Ipv4Addr::new(a, b, c, n)).collect()
}

/// The way to everywhere, in what Linux says of its ways. With several, that of the smallest number.
#[cfg(any(target_os = "linux", test))]
fn by_table(t: &str) -> Option<Ipv4Addr> {
    let hex = |s: &str| u32::from_str_radix(s, 16).ok().map(|n| Ipv4Addr::from(n.to_ne_bytes()));
    t.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<_> = l.split_whitespace().collect();
            (f.get(1) == Some(&"00000000") && f.get(7) == Some(&"00000000")).then(|| Some((f[6].parse::<u32>().ok()?, hex(f[2])?)))?
        })
        .filter(|(_, r)| !r.is_unspecified())
        .min()
        .map(|(_, r)| r)
}

/// How it was opened, which is how it is closed.
#[derive(Debug, Clone)]
enum How {
    Pcp { router: SocketAddrV4, nonce: [u8; 12] },
    NatPmp { router: SocketAddrV4 },
    Upnp { control: String, service: String },
}

#[derive(Debug, Clone)]
pub struct Opened {
    pub at: SocketAddrV4,
    how: How,
    /// The port of this device.
    port: u16,
}

impl Opened {
    pub fn router(&self) -> Option<Ipv4Addr> {
        match &self.how {
            How::Pcp { router, .. } | How::NatPmp { router } => Some(*router.ip()),
            How::Upnp { control, .. } => url::Url::parse(control).ok()?.host_str()?.parse().ok(),
        }
    }
}

/// It is asked again long before that, so it only matters if this device is gone.
const LEASE: u32 = 2 * 60 * 60;
/// How long a router may think.
const ANSWER: Duration = Duration::from_secs(3);

/// Lets what comes to a port of the router through to `port` here. `outer` is the port to ask for. `before`: what
/// there is already, to have it for longer.
pub async fn open(ways: &Ways, port: u16, outer: u16, before: Option<&Opened>) -> Result<Opened, Shut> {
    let mut why = Shut::NoRouter;
    let mut good = |o: Result<Opened>| match o {
        Ok(o) if ways.anywhere || is_global(o.at.ip().to_owned().into()) => Some(o),
        Ok(o) => {
            tracing::debug!("the router is at {}, which is no address in the internet", o.at.ip());
            why = Shut::Shared;
            // It is of no use, and is not left there.
            tokio::spawn(async move { close(&o).await });
            None
        }
        Err(e) => {
            tracing::debug!("no way in: {e:#}");
            if let (Some(w), Shut::NoRouter) = (e.downcast_ref::<Shut>(), why) {
                why = *w;
            }
            None
        }
    };
    if let Some(b) = before {
        let again = match &b.how {
            How::Pcp { router, nonce } => pcp(*router, port, b.at.port(), *nonce, LEASE).await,
            How::NatPmp { router } => nat_pmp(*router, port, b.at.port(), LEASE).await,
            How::Upnp { control, service } => upnp(control.clone(), service.clone(), port, b.at.port()).await,
        };
        if let Some(o) = good(again) {
            return Ok(o);
        }
    }
    for r in &ways.routers {
        let asked = match pcp(*r, port, outer, random(), LEASE).await {
            // It has never heard of that, but maybe of what was before it.
            Err(e) if e.is::<Old>() => nat_pmp(*r, port, outer, LEASE).await,
            r => r,
        };
        if let Some(o) = good(asked) {
            return Ok(o);
        }
    }
    for (control, service) in gateways(ways.all).await.unwrap_or_default() {
        if let Some(o) = good(upnp(control, service, port, outer).await) {
            return Ok(o);
        }
    }
    Err(why)
}

pub async fn close(o: &Opened) {
    let r = match &o.how {
        How::Pcp { router, nonce } => pcp(*router, o.port, 0, *nonce, 0).await.map(drop),
        How::NatPmp { router } => nat_pmp(*router, o.port, 0, 0).await.map(drop),
        How::Upnp { control, service } => {
            let words = format!("<NewRemoteHost></NewRemoteHost><NewExternalPort>{}</NewExternalPort><NewProtocol>UDP</NewProtocol>", o.at.port());
            soap(control.clone(), service.clone(), "DeletePortMapping", words).await.map(drop)
        }
    };
    if let Err(e) = r {
        tracing::debug!("the router still has the way in: {e:#}");
    }
}

/// A router that knows only the older one of two languages.
#[derive(Debug)]
struct Old;
impl std::fmt::Display for Old {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("it speaks an older language")
    }
}
impl std::error::Error for Old {}

/// Asks until something comes back from there that `fits`.
async fn ask<T>(router: SocketAddrV4, what: &[u8], fits: impl Fn(&[u8]) -> Option<T>) -> Result<(T, Ipv4Addr)> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    s.connect(router).await?;
    let IpAddr::V4(me) = s.local_addr()?.ip() else { bail!("no address here") };
    let mut b = [0; 1100];
    let mut wait = Duration::from_millis(250);
    for _ in 0..4 {
        // The address of this device is a part of it in the newer language.
        let mut what = what.to_vec();
        if what.len() >= 24 {
            what[8..24].copy_from_slice(&me.to_ipv6_mapped().octets());
        }
        s.send(&what).await?;
        let heard = timeout(wait, async {
            loop {
                let n = s.recv(&mut b).await?;
                if let Some(t) = fits(&b[..n]) {
                    return anyhow::Ok(t);
                }
            }
        });
        match heard.await {
            Ok(r) => return Ok((r.context("nobody is there")?, me)),
            Err(_) => wait *= 2,
        }
    }
    bail!("the router at {router} says nothing")
}

fn be16(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}

/// The Port Control Protocol, RFC 6887. `lease` 0 closes it.
async fn pcp(router: SocketAddrV4, port: u16, outer: u16, nonce: [u8; 12], lease: u32) -> Result<Opened> {
    let mut q = vec![0; 60];
    (q[0], q[1]) = (2, 1);
    q[4..8].copy_from_slice(&lease.to_be_bytes());
    q[24..36].copy_from_slice(&nonce);
    q[36] = 17;
    q[40..42].copy_from_slice(&port.to_be_bytes());
    q[42..44].copy_from_slice(&outer.to_be_bytes());
    q[44..60].copy_from_slice(&Ipv4Addr::UNSPECIFIED.to_ipv6_mapped().octets());
    let (said, _) = ask(router, &q, |b| match b {
        // What is older answers in its own way, and some newer ones say so as well.
        [0, ..] | [2, 0x81, _, 1, ..] if b.len() >= 4 => Some(None),
        [2, 0x81, ..] if b.len() >= 60 && b[24..36] == nonce => {
            Some(Some((b[3], be16(&b[42..44]), <[u8; 16]>::try_from(&b[44..60]).unwrap())))
        }
        [2, 0x81, _, code, ..] if *code != 0 => Some(Some((*code, 0, [0; 16]))),
        _ => None,
    })
    .await?;
    let Some((code, outer, at)) = said else { bail!(Old) };
    if code != 0 {
        return Err(anyhow::Error::new(Shut::Refused).context(format!("the router says {code}")));
    }
    let IpAddr::V4(ip) = Ipv6Addr::from(at).to_canonical() else { bail!("only for IPv6") };
    Ok(Opened { at: SocketAddrV4::new(ip, outer), how: How::Pcp { router, nonce }, port })
}

/// What was before it, RFC 6886.
async fn nat_pmp(router: SocketAddrV4, port: u16, outer: u16, lease: u32) -> Result<Opened> {
    let refused = |code: u16| match code {
        0 => Ok(()),
        // It has no address itself.
        3 => Err(anyhow::Error::new(Shut::Shared)),
        c => Err(anyhow::Error::new(Shut::Refused).context(format!("the router says {c}"))),
    };
    let ((code, ip), _) = ask(router, &[0, 0], |b| {
        (b.len() >= 12 && b[..2] == [0, 128]).then(|| (be16(&b[2..4]), Ipv4Addr::new(b[8], b[9], b[10], b[11])))
    })
    .await?;
    refused(code)?;
    let mut q = [0; 12];
    q[1] = 1;
    q[4..6].copy_from_slice(&port.to_be_bytes());
    q[6..8].copy_from_slice(&outer.to_be_bytes());
    q[8..].copy_from_slice(&lease.to_be_bytes());
    let ((code, outer), _) = ask(router, &q, |b| {
        (b.len() >= 16 && b[..2] == [0, 129] && be16(&b[8..10]) == port).then(|| (be16(&b[2..4]), be16(&b[10..12])))
    })
    .await?;
    refused(code)?;
    Ok(Opened { at: SocketAddrV4::new(ip, outer), how: How::NatPmp { router }, port })
}

// UPnP, which most routers in homes have.

/// More than any router says of itself.
const MOST: u64 = 256 << 10;

/// Where to ask, and for what: each router that has answered.
async fn gateways(all: SocketAddr) -> Result<Vec<(String, String)>> {
    let me = net::own_address((Ipv4Addr::new(1, 1, 1, 1), 53).into()).filter(|a| a.is_ipv4() && !all.ip().is_loopback());
    let s = UdpSocket::bind((me.unwrap_or(Ipv4Addr::UNSPECIFIED.into()), 0)).await?;
    let mut found: Vec<(String, String)> = vec![];
    for _ in 0..2 {
        for kind in ["InternetGatewayDevice:1", "InternetGatewayDevice:2"] {
            let q = format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: urn:schemas-upnp-org:device:{kind}\r\n\r\n");
            s.send_to(q.as_bytes(), all).await?;
        }
        let mut seen: Vec<String> = vec![];
        let _ = timeout(Duration::from_millis(1500), async {
            let mut b = vec![0; 2048];
            while let Ok((n, from)) = s.recv_from(&mut b).await {
                let said = String::from_utf8_lossy(&b[..n]).into_owned();
                let Some(at) = header(&said, "location").filter(|l| is_of(l, from.ip())) else { continue };
                if seen.len() < 8 && !seen.contains(&at) {
                    seen.push(at);
                }
            }
        })
        .await;
        for at in seen {
            if let Ok(Some(w)) = tokio::task::spawn_blocking(move || get(&at).ok().and_then(|x| service(&at, &x))).await
                && !found.contains(&w)
            {
                found.push(w);
            }
        }
        if !found.is_empty() {
            break;
        }
    }
    Ok(found)
}

fn header(said: &str, name: &str) -> Option<String> {
    said.lines().find_map(|l| l.split_once(':').filter(|(n, _)| n.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_owned()))
}

/// Anybody in the network may answer. Nobody gets this device to ask somebody else with that.
fn is_of(link: &str, who: IpAddr) -> bool {
    url::Url::parse(link).is_ok_and(|u| {
        u.scheme() == "http" && u.host_str().and_then(|h| h.parse::<IpAddr>().ok()) == Some(who.to_canonical()) && !is_global(who)
    })
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(ANSWER)).max_redirects(0).http_status_as_error(false).proxy(None).build().into()
}

fn get(at: &str) -> Result<String> {
    Ok(agent().get(at).call()?.body_mut().with_config().limit(MOST).read_to_string()?)
}

/// What is between the first `<name>` and its end.
fn inside<'a>(x: &'a str, name: &str) -> Option<&'a str> {
    let from = x.find(&format!("<{name}>"))? + name.len() + 2;
    let to = x[from..].find(&format!("</{name}>"))? + from;
    Some(x[from..to].trim())
}

/// Where that router is asked for a way in, and under which name, in what it says of itself.
fn service(at: &str, x: &str) -> Option<(String, String)> {
    let all: Vec<&str> = x.split("<service>").skip(1).filter_map(|s| s.split("</service>").next()).collect();
    let (kind, control) = ["WANIPConnection", "WANPPPConnection"].iter().find_map(|k| {
        all.iter().find_map(|s| {
            let kind = inside(s, "serviceType").filter(|t| t.contains(k))?;
            Some((kind, inside(s, "controlURL")?))
        })
    })?;
    let good = |c: char| c.is_ascii_alphanumeric() || ":-._".contains(c);
    let base = url::Url::parse(at).ok()?;
    let to = base.join(control).ok()?;
    // Here as well: the router, and nobody else.
    (kind.chars().all(good) && to.host_str() == base.host_str() && to.scheme() == "http").then(|| (to.into(), kind.to_owned()))
}

async fn soap(control: String, service: String, what: &'static str, words: String) -> Result<String> {
    tokio::task::spawn_blocking(move || {
        let body = format!(
            "<?xml version=\"1.0\"?>\r\n<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
             <s:Body><u:{what} xmlns:u=\"{service}\">{words}</u:{what}></s:Body></s:Envelope>\r\n"
        );
        let mut r = agent()
            .post(&control)
            .header("Content-Type", "text/xml; charset=\"utf-8\"")
            .header("SOAPAction", format!("\"{service}#{what}\""))
            .send(body)?;
        let said = r.body_mut().with_config().limit(MOST).read_to_string()?;
        if !r.status().is_success() {
            let code = inside(&said, "errorCode").and_then(|c| c.parse::<u16>().ok()).unwrap_or_default();
            return Err(anyhow::Error::new(Fault(code)).context(format!("{what}: the router says {} {code}", r.status())));
        }
        Ok(said)
    })
    .await?
}

#[derive(Debug)]
struct Fault(u16);
impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "fault {}", self.0)
    }
}
impl std::error::Error for Fault {}

async fn upnp(control: String, service: String, port: u16, outer: u16) -> Result<Opened> {
    /// Somebody else has that port.
    const TAKEN: u16 = 718;
    /// It knows only ways that stay for good.
    const FOR_GOOD: u16 = 725;
    let said = soap(control.clone(), service.clone(), "GetExternalIPAddress", String::new()).await?;
    let ip: Ipv4Addr = inside(&said, "NewExternalIPAddress").and_then(|a| a.parse().ok()).ok_or(Shut::Shared)?;
    let router: SocketAddr = {
        let u = url::Url::parse(&control)?;
        (u.host_str().and_then(|h| h.parse::<IpAddr>().ok()).context("no router")?, u.port().unwrap_or(80)).into()
    };
    let me = net::own_address(router).context("no way to the router")?;
    let mut lease = LEASE;
    let mut outer = outer;
    for _ in 0..6 {
        let words = format!(
            "<NewRemoteHost></NewRemoteHost><NewExternalPort>{outer}</NewExternalPort><NewProtocol>UDP</NewProtocol><NewInternalPort>{port}</NewInternalPort>\
             <NewInternalClient>{me}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>Wunoo</NewPortMappingDescription><NewLeaseDuration>{lease}</NewLeaseDuration>"
        );
        match soap(control.clone(), service.clone(), "AddPortMapping", words).await {
            Ok(_) => return Ok(Opened { at: SocketAddrV4::new(ip, outer), how: How::Upnp { control, service }, port }),
            Err(e) => match e.downcast_ref::<Fault>() {
                Some(Fault(FOR_GOOD)) if lease != 0 => lease = 0,
                Some(Fault(TAKEN)) => outer = outer.checked_add(1).unwrap_or(20_000),
                Some(_) => return Err(anyhow::Error::new(Shut::Refused).context(format!("{e:#}"))),
                None => return Err(e),
            },
        }
    }
    ensure!(false, "every port is taken");
    unreachable!()
}

/// Which port of the router to ask for: always the same one, and another one for each computer in a home.
pub fn outer_port(id: &str) -> u16 {
    let h = blake3::hash(id.as_bytes());
    20_000 + be16(h.as_bytes()) % 40_000
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{
        io::{Read, Write},
        net::{TcpListener, UdpSocket as Udp},
        sync::{Arc, atomic::{AtomicUsize, Ordering::Relaxed}},
        thread,
    };

    use super::*;

    /// A router, as far as it is asked for a way in. It lets all through to the same port.
    pub struct Router {
        pub at: SocketAddr,
        open: Arc<AtomicUsize>,
    }

    const LOCAL: [u8; 4] = [127, 0, 0, 1];

    impl Router {
        fn new(answer: impl Fn(&[u8], &AtomicUsize) -> Option<Vec<u8>> + Send + 'static) -> Self {
            let s = Udp::bind("127.0.0.1:0").unwrap();
            let (at, open) = (s.local_addr().unwrap(), Arc::new(AtomicUsize::new(0)));
            let o = open.clone();
            thread::spawn(move || {
                let mut b = [0; 2000];
                while let Ok((n, from)) = s.recv_from(&mut b) {
                    if let Some(a) = answer(&b[..n], &o) {
                        s.send_to(&a, from).unwrap();
                    }
                }
            });
            Self { at, open }
        }

        pub fn pcp() -> Self {
            Self::new(|q, open| {
                assert_eq!((q.len(), q[0], q[1], q[36]), (60, 2, 1, 17));
                assert_eq!(q[8..24], Ipv4Addr::from(LOCAL).to_ipv6_mapped().octets());
                open.store(usize::from(q[4..8] != [0; 4]), Relaxed);
                let mut a = q.to_vec();
                (a[1], a[3]) = (0x81, 0);
                // The same port outside as inside.
                a.copy_within(40..42, 42);
                a[44..60].copy_from_slice(&Ipv4Addr::from(LOCAL).to_ipv6_mapped().octets());
                Some(a)
            })
        }

        /// One that knows only what was before that. `ip` is its own address.
        fn nat_pmp(ip: [u8; 4]) -> Self {
            Self::new(move |q, open| match q {
                [0, 0] => Some([&[0, 128, 0, 0, 0, 0, 0, 9][..], &ip].concat()),
                [0, 1, _, _, a, b, c, d, lease @ ..] => {
                    open.store(usize::from(lease != [0; 4]), Relaxed);
                    Some([&[0, 129, 0, 0, 0, 0, 0, 9, *a, *b, *c, *d][..], lease].concat())
                }
                [2, ..] => Some(vec![0, 129, 0, 1, 0, 0, 0, 9]),
                _ => panic!("{q:?}"),
            })
        }

        pub fn open(&self) -> usize {
            self.open.load(Relaxed)
        }
    }

    fn ways(r: SocketAddr, all: SocketAddr, anywhere: bool) -> Ways {
        let SocketAddr::V4(r) = r else { unreachable!() };
        Ways { routers: vec![r], all, anywhere }
    }

    fn nobody() -> SocketAddr {
        (Ipv4Addr::LOCALHOST, 9).into()
    }

    #[test]
    fn only_the_right_one_knocks_like_that() {
        let (a, b) = (Secret::of(b"my key", "phone"), Secret::of(b"my key", "tablet"));
        let k = a.knock();
        assert!(k.len() == 20 && a.is_knock(&k) && !b.is_knock(&k) && !Secret::of(b"another key", "phone").is_knock(&k));
        assert_ne!(k, a.knock());
        let mut bent = k.to_vec();
        bent[19] ^= 1;
        assert!(!a.is_knock(&bent) && !a.is_knock(&k[..19]) && !a.is_knock(&[]));
        // It is the same after a restart, and on the way.
        assert!(Secret::read(&a.written()).is_some_and(|s| s.is_knock(&k)));
        assert!(Secret::read("nonsense").is_none() && Secret::read("ab").is_none());
    }

    #[test]
    fn knows_what_is_in_the_internet() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        for a in ["8.8.8.8", "197.249.3.4", "::ffff:8.8.8.8", "2001:db8::1", "100.128.0.1", "172.32.0.1"] {
            assert!(is_global(ip(a)), "{a}");
        }
        for a in ["10.0.0.1", "192.168.1.1", "172.20.0.1", "127.0.0.1", "169.254.1.1", "100.64.0.1", "100.127.9.9", "0.0.0.0", "239.1.1.1", "fd00::1", "fe80::1", "::1"] {
            assert!(!is_global(ip(a)), "{a}");
        }
        assert!(is_outside(ip("8.8.8.8")) && !is_outside(ip("127.0.0.1")) && !is_outside(ip("::ffff:192.168.1.20")));
    }

    #[test]
    fn finds_the_router() {
        let t = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
                 docker0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0\n\
                 wwan0\t00000000\t0100000A\t0003\t0\t0\t700\t00000000\t0\t0\t0\n\
                 wlp44s0\t00000000\t0102A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n";
        // As the kernel writes it, which depends on the machine.
        if cfg!(target_endian = "little") {
            assert_eq!(by_table(t), Some(Ipv4Addr::new(192, 168, 2, 1)));
        }
        assert_eq!(by_table("Iface\n"), None);
    }

    #[tokio::test]
    async fn asks_in_the_newer_and_in_the_older_way() {
        for r in [Router::pcp(), Router::nat_pmp(LOCAL)] {
            let w = ways(r.at, nobody(), true);
            let o = open(&w, 4000, 4000, None).await.unwrap();
            assert_eq!((o.at.to_string().as_str(), r.open()), ("127.0.0.1:4000", 1));
            // And once more, as it goes on.
            let again = open(&w, 4000, 5000, Some(&o)).await.unwrap();
            assert_eq!(again.at, o.at);
            close(&again).await;
            assert_eq!(r.open(), 0);
        }
    }

    #[tokio::test]
    async fn says_why_not() {
        // The provider gives one address to many homes.
        let r = Router::nat_pmp([100, 70, 1, 2]);
        assert_eq!(open(&ways(r.at, nobody(), false), 4000, 4000, None).await.unwrap_err(), Shut::Shared);
        // It was opened all the same, and is not left so.
        tokio::time::timeout(Duration::from_secs(9), async { while r.open() != 0 { tokio::time::sleep(Duration::from_millis(20)).await } }).await.unwrap();
        let r = Router::new(|q, _| {
            let mut a = q.to_vec();
            (a[1], a[3]) = (0x81, 2);
            Some(a)
        });
        assert_eq!(open(&ways(r.at, nobody(), true), 4000, 4000, None).await.unwrap_err(), Shut::Refused);
        let r = Router::new(|_, _| None);
        assert_eq!(open(&ways(r.at, nobody(), true), 4000, 4000, None).await.unwrap_err(), Shut::NoRouter);
    }

    /// A router of the kind that stands in most homes. It knows only ways for good, and one port is taken.
    fn upnp_router(asked: Arc<Mutex<Vec<String>>>) -> SocketAddr {
        let web = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = web.local_addr().unwrap();
        thread::spawn(move || {
            for c in web.incoming() {
                let mut c = c.unwrap();
                let (mut all, mut b) = (String::new(), [0; 4096]);
                let whole = |s: &str| {
                    let Some((head, body)) = s.split_once("\r\n\r\n") else { return false };
                    body.len() >= header(head, "content-length").map_or(0, |l| l.parse().unwrap())
                };
                while !whole(&all) {
                    let n = c.read(&mut b).unwrap();
                    all.push_str(std::str::from_utf8(&b[..n]).unwrap());
                }
                let fault = |n: u16| ("500 Internal Server Error", format!("<s:Fault><detail><UPnPError><errorCode>{n}</errorCode></UPnPError></detail></s:Fault>"));
                let what = header(&all, "soapaction").and_then(|a| Some(a.trim_matches('"').split_once('#')?.1.to_owned())).unwrap_or_default();
                let port = inside(&all, "NewExternalPort").unwrap_or_default();
                let (status, body) = match what.as_str() {
                    "" => ("200 OK", format!("<root><serviceList><service><serviceType>urn:x:service:Layer3Forwarding:1</serviceType><controlURL>/no</controlURL></service>\
                        <service>\n <serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType>\n <controlURL>/ctl/IPConn</controlURL></service></serviceList></root>{}", " ".repeat(5000))),
                    "GetExternalIPAddress" => ("200 OK", "<NewExternalIPAddress>127.0.0.1</NewExternalIPAddress>".into()),
                    "AddPortMapping" if inside(&all, "NewLeaseDuration") != Some("0") => fault(725),
                    "AddPortMapping" if port == "4000" => fault(718),
                    _ => ("200 OK", String::new()),
                };
                asked.lock().push(format!("{} {what} {port}", all.split(' ').nth(1).unwrap()).trim().to_owned());
                write!(c, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let all = Udp::bind("127.0.0.1:0").unwrap();
        let of = all.local_addr().unwrap();
        thread::spawn(move || {
            let mut b = [0; 2000];
            while let Ok((n, from)) = all.recv_from(&mut b) {
                assert!(b[..n].starts_with(b"M-SEARCH * HTTP/1.1\r\n"));
                // Somebody who would like this device to ask another one, and then the real one.
                for to in ["http://192.0.2.1/x".to_owned(), format!("http://{at}/root.xml")] {
                    all.send_to(format!("HTTP/1.1 200 OK\r\nST: x\r\nLocation: {to}\r\n\r\n").as_bytes(), from).unwrap();
                }
            }
        });
        of
    }

    #[tokio::test]
    async fn asks_the_routers_in_most_homes() {
        let asked = Arc::new(Mutex::new(vec![]));
        let all = upnp_router(asked.clone());
        let w = Ways { routers: vec![], all, anywhere: true };
        let o = open(&w, 3000, 4000, None).await.unwrap();
        assert_eq!((o.at.to_string().as_str(), o.router()), ("127.0.0.1:4001", Some(Ipv4Addr::LOCALHOST)));
        close(&o).await;
        let ctl = |w: &str| format!("/ctl/IPConn {w}");
        assert_eq!(*asked.lock(), [
            "/root.xml".into(), ctl("GetExternalIPAddress"), ctl("AddPortMapping 4000"), ctl("AddPortMapping 4000"), ctl("AddPortMapping 4001"), ctl("DeletePortMapping 4001"),
        ]);
    }

    #[test]
    fn a_router_sends_nobody_elsewhere() {
        let x = |c: &str| format!("<service><serviceType>urn:schemas-upnp-org:service:WANPPPConnection:1</serviceType><controlURL>{c}</controlURL></service>");
        assert_eq!(service("http://192.168.1.1:5000/a/b.xml", &x("ctl")).unwrap().0, "http://192.168.1.1:5000/a/ctl");
        assert!(service("http://192.168.1.1/b.xml", &x("http://192.168.1.9/ctl")).is_none());
        let me = "192.168.1.1".parse().unwrap();
        assert!(is_of("http://192.168.1.1:49152/d.xml", me));
        for l in ["http://192.168.1.2/d.xml", "https://192.168.1.1/", "http://router.example/", "file:///etc/passwd"] {
            assert!(!is_of(l, me), "{l}");
        }
        assert!(!is_of("http://8.8.8.8/", "8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn two_computers_of_one_home_have_two_ports() {
        let (a, b) = (outer_port("one"), outer_port("two"));
        assert!(a != b && a == outer_port("one") && (20_000..60_000).contains(&a) && (20_000..60_000).contains(&b));
    }
}
