//! A computer at home, and a phone that goes away and comes back. `scripts/away-try.sh` makes the networks.
//!
//!     away home DIR           prints a link to pair with, and stays until nothing is left to read
//!     away phone DIR LINK     pairs, and sends something each time that it is told where it is:
//!                             "here", "away"
//!     away board IP,IP,…      a board for the two, with nodes at each of these addresses; prints where to begin
use std::{
    io::BufRead,
    path::Path,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use wunoo_core::{DeviceKind, Door, Event, EventSink, Node, NodeConfig, PeerStatus, TransferState, transfer::sources_from_paths};

struct Sink(Mutex<mpsc::Sender<Event>>);
impl EventSink for Sink {
    fn on_event(&self, e: Event) {
        let _ = self.0.lock().unwrap().send(e);
    }
}

#[path = "../src/bencode.rs"]
mod bencode;
#[path = "../tests/board/mod.rs"]
mod board;

fn main() {
    let filter = tracing_subscriber::EnvFilter::from_default_env();
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a[0] == "board" {
        let ips: Vec<_> = a[1].split(',').map(|ip| ip.parse().unwrap()).collect();
        let all: Vec<String> = board::begin(&ips, 50).iter().map(ToString::to_string).collect();
        println!("{}", all[..4].join(","));
        loop {
            std::thread::park();
        }
    }
    let (home, dir) = (a[0] == "home", &a[1]);
    let (tx, events) = mpsc::channel();
    let cfg = NodeConfig {
        data_dir: format!("{dir}/data"), download_dir: format!("{dir}/gets"), name: a[0].clone(), os: "test".into(), port: 0, discovery: true, on_battery: !home,
        kind: if home { DeviceKind::Desktop } else { DeviceKind::Phone }, camera: false, microphone: false, along: false,
    };
    let node = Node::start(cfg, Arc::new(Sink(Mutex::new(tx)))).unwrap();
    let wait = |what: &str, is: &mut dyn FnMut(&Event) -> bool| {
        let (begun, most) = (Instant::now(), Duration::from_secs(120));
        while let Ok(e) = events.recv_timeout(most.saturating_sub(begun.elapsed())) {
            if is(&e) {
                return println!("ok: {what}, after {:.1} s", begun.elapsed().as_secs_f32());
            }
        }
        eprintln!("not in time: {what}");
        std::process::exit(1);
    };
    node.set_away(true);
    if home {
        wait("there is a way in", &mut |e| match e {
            Event::Door { door: Door::Open { at } } => {
                println!("door: {at}");
                true
            }
            Event::Door { door } => {
                println!("door: {door:?}");
                *door == Door::Meets
            }
            _ => false,
        });
        println!("link: {}", node.create_pair_link());
        for _ in std::io::stdin().lock().lines() {}
        return node.shutdown();
    }
    node.pair_with_link(a[2].clone()).unwrap();
    wait("paired", &mut |e| matches!(e, Event::PairFinished { ok: true, .. }));
    for (n, line) in std::io::stdin().lock().lines().map_while(Result::ok).enumerate() {
        let far = line == "away";
        node.network_changed();
        let begun = Instant::now();
        let peer = loop {
            if let Some(p) = node.peers().into_iter().find(|p| p.status == PeerStatus::Connected && p.outside == far) {
                break p;
            }
            if begun.elapsed() > Duration::from_secs(90) {
                eprintln!("not in time: connected, {line}");
                std::process::exit(1);
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        println!("ok: connected, {line}, after {:.1} s", begun.elapsed().as_secs_f32());
        let file = Path::new(dir).join(format!("{n} {line}.bin"));
        std::fs::write(&file, (0..5_000_000u32).map(|i| (i ^ (i >> 9)) as u8).collect::<Vec<_>>()).unwrap();
        node.send_files(peer.id, sources_from_paths(&[file]).unwrap()).unwrap();
        wait("sent", &mut |e| matches!(e, Event::Transfer { update } if update.state == TransferState::Done));
    }
    node.shutdown();
}
