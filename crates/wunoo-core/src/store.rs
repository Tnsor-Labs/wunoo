//! Paired devices, on disk.

use std::{
    collections::BTreeMap,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use anyhow::Result;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    identity::{DeviceId, write_private},
    proto::DeviceKind,
};

pub const MAX_ADDRS: usize = 6;
const REMOVED: &str = "removed.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TrustedPeer {
    pub name: String,
    pub kind: DeviceKind,
    pub os: String,
    /// Where it was last reachable, most recent first.
    pub addrs: Vec<SocketAddr>,
    /// When it was paired, here or on another device of the group.
    pub since: u64,
    /// When another device introduced it, while the two have not met yet. Until then it
    /// may not know us either, which is no reason to forget it.
    pub introduced: Option<u64>,
    pub in_bluetooth: Option<InBluetooth>,
    /// How to get to it from anywhere, if it has a way in.
    pub outside: Option<Outside>,
}

/// See `door.rs`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outside {
    pub addrs: Vec<SocketAddr>,
    pub secret: String,
}

/// How a device is called in Bluetooth, which is often not what it is called here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct InBluetooth {
    pub name: String,
    /// Such as "AA:BB:CC:DD:EE:FF", or empty if it does not know that itself.
    pub address: String,
}

impl TrustedPeer {
    /// Returns whether anything changed.
    pub fn remember(&mut self, addr: SocketAddr) -> bool {
        if self.addrs.first() == Some(&addr) {
            return false;
        }
        self.addrs.retain(|a| *a != addr);
        self.addrs.insert(0, addr);
        self.addrs.truncate(MAX_ADDRS);
        true
    }
}

pub struct Store {
    path: PathBuf,
    pub peers: BTreeMap<DeviceId, TrustedPeer>,
    /// Devices that were removed, and when, so that nobody brings them back.
    pub removed: BTreeMap<DeviceId, u64>,
}

impl Store {
    pub fn load(path: PathBuf) -> Result<Self> {
        let peers = read(&path)?;
        let removed = read(&path.with_file_name(REMOVED))?;
        Ok(Self { path, peers, removed })
    }

    pub fn save(&self) {
        let r = write(&self.path, &self.peers)
            .and_then(|()| write(&self.path.with_file_name(REMOVED), &self.removed));
        if let Err(e) = r {
            tracing::error!("could not save paired devices: {e:#}");
        }
    }
}

fn read<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match std::fs::read(path) {
        Ok(b) => Ok(serde_json::from_slice(&b)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.into()),
    }
}

fn write<T: Serialize>(path: &Path, v: &T) -> Result<()> {
    write_private(path, &serde_json::to_vec_pretty(v)?)
}
