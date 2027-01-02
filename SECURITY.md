# Security

Wunoo reads messages, moves files and can use another device. So please tell us about a weakness before you
tell everybody: on GitHub under "Security", "Report a vulnerability". Say what one can do with it,
and how to see it. We answer there.

What matters most:

- Pairing, and who is let in afterwards (`crates/wunoo-core`: `pairing.rs`, `tls.rs`, `node.rs`)
- The way in from the internet, for whoever switches it on: who gets an answer there, and who gets in (`door.rs`, `gate.rs`)
- Whatever a paired device can do that nobody has said yes to
- `wunoo-display`, the only part that runs as root (`crates/wunoo-desktop/src/helper`)
- What anybody nearby can send without being paired: discovery, Bluetooth, and a phone that uses this
  computer as a wireless display

There has been no outside review yet. How it is meant to work is in
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/PROTOCOL.md](docs/PROTOCOL.md).
