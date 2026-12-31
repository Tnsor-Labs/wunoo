//! Local addresses and the UDP socket.

use std::{
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
};

use anyhow::{Context, Result};
use socket2::{Domain, Protocol, Socket, Type};

/// Preferred so that a single firewall rule is enough.
pub const DEFAULT_PORT: u16 = 47474;

/// Container and VM bridges. Peers can never reach us through these, and a
/// developer machine can have dozens of them.
pub fn is_virtual_interface(name: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "docker", "br-", "veth", "virbr", "vboxnet", "vmnet", "cni", "flannel", "cali", "lxc",
        "lxdbr", "podman", "kube", "dummy", "rmnet", "ccmni",
    ];
    PREFIXES.iter().any(|p| name.starts_with(p))
}

fn is_useful(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !v4.is_loopback() && !v4.is_link_local() && !v4.is_unspecified(),
        IpAddr::V6(v6) => {
            !v6.is_loopback() && !v6.is_unspecified() && (v6.segments()[0] & 0xffc0) != 0xfe80
        }
    }
}

/// Addresses worth telling other devices about, the most likely ones first.
pub fn local_addrs() -> Vec<IpAddr> {
    // Any address out there will do.
    let way = own_address((Ipv4Addr::new(1, 1, 1, 1), 53).into());
    let mut v: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !is_virtual_interface(&i.name) && is_useful(&i.ip()))
        .map(|i| (unlikely(&i.name, i.is_p2p, i.ip(), way), i.ip()))
        .collect();
    v.sort_by_key(|(n, _)| *n);
    let mut v: Vec<IpAddr> = v.into_iter().map(|(_, ip)| ip).collect();
    v.dedup();
    v
}

/// The larger, the less likely somebody beside gets here through it. A computer with virtual machines has many
/// networks that lead nowhere, and on Windows no name tells them for sure: one of them may even be the way to the
/// real one. So what counts first is where this device itself goes out.
fn unlikely(name: &str, tunnel: bool, ip: IpAddr, way: Option<IpAddr>) -> u8 {
    const TUNNELS: &[&str] = &["tun", "tap", "wg", "ppp", "utun", "ipsec", "tailscale", "zt"];
    const MACHINES: &[&str] = &["vEthernet", "VMware", "VirtualBox"];
    let IpAddr::V4(v4) = ip else { return 5 };
    if tunnel || TUNNELS.iter().any(|t| name.starts_with(t)) {
        4
    } else if Some(ip) == way {
        0
    } else if MACHINES.iter().any(|m| name.starts_with(m)) {
        3
    } else if v4.octets()[0] == 192 {
        // Hotspots and most homes.
        1
    } else {
        2
    }
}

/// The address of this device that is used on the way to that one.
pub fn own_address(to: SocketAddr) -> Option<IpAddr> {
    let to = SocketAddr::new(to.ip().to_canonical(), to.port());
    let any: IpAddr = if to.is_ipv4() { Ipv4Addr::UNSPECIFIED.into() } else { Ipv6Addr::UNSPECIFIED.into() };
    let s = UdpSocket::bind((any, 0)).ok()?;
    // This sends nothing. It only chooses the way.
    s.connect(to).ok()?;
    Some(s.local_addr().ok()?.ip())
}

/// The name of what leads to that address, such as "wlan0".
pub fn way_to(to: SocketAddr) -> Option<String> {
    let from = own_address(to)?;
    if_addrs::get_if_addrs().ok()?.into_iter().find(|i| i.ip() == from).map(|i| i.name)
}

/// Binds dual-stack, falling back to IPv4 and then to any free port.
pub fn bind(port: u16) -> Result<UdpSocket> {
    let taken = |e: &std::io::Error| matches!(e.kind(), ErrorKind::AddrInUse | ErrorKind::PermissionDenied);
    let v4 = |p| bind_one(SocketAddr::from((Ipv4Addr::UNSPECIFIED, p)));
    let both = |p| {
        // A Mac also gives out one that another program has for IPv4 alone, and then all that comes
        // that way goes there. So it has to be free for IPv4, too.
        let p = match v4(p) {
            Ok(s) => s.local_addr()?.port(),
            Err(e) if taken(&e) => return Err(e),
            Err(_) => p,
        };
        bind_one(SocketAddr::from((Ipv6Addr::UNSPECIFIED, p)))
    };
    both(port)
        // One that is in use is not tried for IPv4 alone: Windows would give it out again, and each
        // of both would get a part of what comes.
        .or_else(|e| if taken(&e) { Err(e) } else { v4(port) })
        // Somebody else may be quicker.
        .or_else(|e| (0..8).find_map(|_| both(0).ok()).ok_or(e))
        .or_else(|_| v4(0))
        .context("no UDP port available")
}

fn bind_one(addr: SocketAddr) -> std::io::Result<UdpSocket> {
    let s = Socket::new(Domain::for_address(addr), Type::DGRAM, Some(Protocol::UDP))?;
    if addr.is_ipv6() {
        s.set_only_v6(false)?;
    }
    // Default buffers overflow at Wi-Fi 6 speeds. Best effort: the OS caps them.
    let _ = s.set_recv_buffer_size(4 << 20);
    let _ = s.set_send_buffer_size(4 << 20);
    s.bind(&addr.into())?;
    s.set_nonblocking(true)?;
    Ok(s.into())
}

/// `host:port`, `[v6]:port` or a bare address.
pub fn parse_addr(s: &str) -> Option<SocketAddr> {
    let s = s.trim();
    s.parse().ok().or_else(|| s.parse::<IpAddr>().ok().map(|ip| (ip, DEFAULT_PORT).into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_what_people_type() {
        assert_eq!(parse_addr(" 10.0.0.2 ").unwrap().port(), DEFAULT_PORT);
        assert_eq!(parse_addr("10.0.0.2:9").unwrap().port(), 9);
        assert!(parse_addr("fe80::1").is_some());
        assert!(parse_addr("nonsense").is_none());
    }

    #[test]
    fn a_port_that_somebody_has_for_ipv4_alone_is_not_ours() {
        // Windows lets somebody else have it for this computer alone, and that takes nothing that comes from others.
        let of = [Ipv4Addr::UNSPECIFIED, Ipv4Addr::LOCALHOST];
        for at in &of[..if cfg!(windows) { 1 } else { 2 }] {
            let other = UdpSocket::bind((*at, 0)).unwrap();
            let port = other.local_addr().unwrap().port();
            let ours = bind(port).unwrap();
            assert_ne!(ours.local_addr().unwrap().port(), port, "{at}");
        }
        // One that is free is taken, and hears both.
        let port = bind(0).unwrap().local_addr().unwrap().port();
        let ours = bind(port).unwrap();
        ours.set_nonblocking(false).unwrap();
        ours.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
        let to = ours.local_addr().unwrap().port();
        UdpSocket::bind("127.0.0.1:0").unwrap().send_to(b"x", ("127.0.0.1", to)).unwrap();
        assert_eq!(ours.recv_from(&mut [0; 9]).unwrap().0, 1);
    }

    #[test]
    fn networks_that_lead_nowhere_come_last() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let first = |way: Option<&str>| {
            let mut all = [
                ("vEthernet (WSL)", false, "172.20.0.1"),
                ("OpenVPN", true, "10.8.0.6"),
                ("Ethernet 2", false, "192.168.56.1"),
                ("Wi-Fi", false, "10.0.0.7"),
                ("Wi-Fi", false, "fd00::7"),
            ];
            all.sort_by_key(|(name, tunnel, a)| unlikely(name, *tunnel, ip(a), way.map(ip)));
            all.map(|(_, _, a)| a)
        };
        assert_eq!(first(Some("10.0.0.7")), ["10.0.0.7", "192.168.56.1", "172.20.0.1", "10.8.0.6", "fd00::7"]);
        // A computer whose own network goes through the switch of its virtual machines.
        assert_eq!(first(Some("172.20.0.1"))[0], "172.20.0.1");
        // Whoever is in a VPN has the others at home.
        assert_eq!(first(Some("10.8.0.6"))[0], "192.168.56.1");
        // A hotspot without a network behind it.
        assert_eq!(first(None)[0], "192.168.56.1");
    }

    #[test]
    fn the_way_has_a_name() {
        let way = way_to((Ipv4Addr::LOCALHOST, 9).into()).unwrap();
        // "lo", "lo0" or "Loopback Pseudo-Interface 1"
        assert!(way.to_lowercase().starts_with("lo"), "{way}");
        assert_eq!(way_to("[::ffff:127.0.0.1]:9".parse().unwrap()), Some(way));
    }

    #[test]
    fn second_instance_gets_another_port() {
        let a = bind(0).unwrap();
        let port = a.local_addr().unwrap().port();
        assert_ne!(bind(port).unwrap().local_addr().unwrap().port(), port);
    }
}
