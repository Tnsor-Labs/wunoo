//! Everything Wunoo devices share, independent of platform and UI.
//!
//! Desktop links this crate directly. Android (and iOS, later) call the same
//! code through generated bindings (feature `ffi`), so there is exactly one
//! implementation of the protocol, the crypto and the transfer engine.
//!
//! Start at [`node::Node`].

mod bencode;
mod board;
mod change;
pub mod colours;
mod copied;
pub mod discovery;
mod door;
mod far;
#[cfg(feature = "ffi")]
mod ffi;
mod flow;
mod gate;
pub mod give;
pub mod folders;
pub mod handoff;
pub mod identity;
pub mod net;
pub mod node;
pub mod pairing;
mod pictures;
mod pipe;
pub mod proto;
pub mod screen;
pub mod store;
pub mod tint;
pub mod tls;
pub mod transfer;
pub mod wishes;
pub mod words;

pub use change::{COPIES, FarWriter};
pub use copied::copied_place;
pub use door::{Door, Shut};
pub use far::{FarFile, Keeper, Seen, Unread, Why, mark};
pub use pictures::MOST_COPIED;
pub use node::{Event, EventSink, FileSource, Node, NodeConfig, Peer, PeerStatus, Signal};
pub use proto::*;
pub use screen::{Choir, Ear, Hand, Picture, PointerShape, Room, Show, Turn, Viewer, Voice, Watched};
pub use transfer::{Direction, TransferState, TransferUpdate, safe_path};

#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!("wunoo");
