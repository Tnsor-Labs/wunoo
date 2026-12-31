//! What Wunoo can do only on Linux so far. Each of these has the same names as its part there. If
//! somebody asks for it, they are told; what works by itself elsewhere just does not happen.

#![allow(dead_code, reason = "they have all that their parts for Linux have")]

/// What plays on other devices, among the players of this computer.
pub mod elsewhere {
    use std::path::PathBuf;

    use tokio::sync::mpsc::UnboundedSender;

    use crate::app::{Input, LocalPlayer};

    pub struct Elsewhere;

    pub type Now<'a> = (&'a str, &'a str, Option<&'a LocalPlayer>);

    impl Elsewhere {
        pub fn new(_: UnboundedSender<Input>, _: PathBuf) -> Self {
            Self
        }

        pub async fn sync(&mut self, _: &[Now<'_>]) {}
    }
}

/// The sound of a call for another device.
pub mod relay {
    use std::sync::Arc;

    use anyhow::{Result, bail};
    use wunoo_core::{Ear, Voice};

    use crate::system::NAME;

    pub const CAN: bool = false;

    pub enum Relay {}

    impl Relay {
        pub fn new() -> Result<Self> {
            bail!("{NAME} gives the sound of a call to no other device")
        }

        pub fn leads(&self, _: Arc<Voice>, _: Arc<Ear>) {
            match *self {}
        }

        pub fn about(&self) -> String {
            match *self {}
        }
    }
}

/// Microphones of other devices for the programs here.
pub mod microphone {
    use std::sync::Arc;

    use anyhow::{Result, bail};
    use wunoo_core::Ear;

    use crate::system::NAME;

    pub enum News {
        Wanted(Option<String>),
        Gone,
    }

    pub enum Microphone {}

    impl Microphone {
        pub fn new(_: &str, _: &str, _: impl Fn(News) + Send + Sync + 'static) -> Result<Self> {
            bail!("Programs on {NAME} cannot use the microphone of another device yet")
        }

        pub fn plays(&self, _: Option<Arc<Ear>>) {
            match *self {}
        }

        pub fn about(&self) -> Option<String> {
            match *self {}
        }
    }
}

/// Devices without a network, by Bluetooth. On Windows there is that.
#[cfg(target_os = "macos")]
pub mod near {
    use anyhow::{Result, bail};
    use wunoo_core::store::InBluetooth;

    use crate::system::{NAME, session::System};

    pub use crate::nearby::{Address, Known, pick};
    pub type Stream = tokio::io::DuplexStream;

    pub async fn known(_: &System) -> Result<Vec<Known>> {
        Ok(vec![])
    }

    pub async fn me(_: &System) -> Result<InBluetooth> {
        bail!("not on {NAME} yet")
    }

    pub async fn open(_: &System, _: impl Fn(Stream) + Send + Sync + 'static) -> Result<()> {
        bail!("not on {NAME} yet")
    }

    pub fn not_open(_: &anyhow::Error) -> bool {
        true
    }

    pub async fn dial(_: Address) -> Result<Stream> {
        bail!("not on {NAME} yet")
    }
}

/// Two fingers on a touchpad.
pub mod pinch {
    use anyhow::{Result, bail};

    use crate::system::NAME;

    pub fn watch(_: u32, _: impl Fn(f32, f32, f32) + Send + 'static) -> Result<()> {
        bail!("not on {NAME} yet")
    }
}

/// What a desktop with Wayland has to allow. No other one asks for anything like that.
pub mod portal {
    use anyhow::{Result, bail};

    use crate::system::NAME;

    #[derive(Clone, Copy)]
    pub struct Monitor {
        pub node: u32,
        pub size: (i32, i32),
    }

    pub struct Allowed {
        pub monitor: Option<Monitor>,
        pub hands: bool,
    }

    impl Allowed {
        pub fn only_seen(&self) -> Option<String> {
            None
        }

        pub fn remember_added(&self) {}

        pub async fn go_straight(&self) -> Result<()> {
            Ok(())
        }

        pub async fn pipe(&self) -> Result<()> {
            bail!("there is no such thing on {NAME}")
        }

        pub fn over(&self) -> impl Future<Output = Result<()>> + Send + use<> {
            std::future::pending()
        }
    }

    #[derive(Debug)]
    pub struct Refused;

    impl std::fmt::Display for Refused {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("it was refused")
        }
    }

    impl std::error::Error for Refused {}

    pub fn is_needed() -> bool {
        false
    }

    pub fn asks_for_screen() -> bool {
        false
    }

    pub fn has_hands() -> Option<bool> {
        None
    }

    #[derive(Debug)]
    pub struct NoHands;
    impl std::fmt::Display for NoHands {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("no portal")
        }
    }
    impl std::error::Error for NoHands {}

    pub fn adds() -> bool {
        false
    }

    pub fn adds_headless() -> bool {
        false
    }

    pub fn forget_added() {}

    pub async fn look() {}

    pub async fn added(_: bool) -> Result<Allowed> {
        bail!("there is no such thing on {NAME}")
    }

    pub fn is_gnome() -> bool {
        false
    }

    pub async fn hands() -> Result<Allowed> {
        bail!("there is no such thing on {NAME}")
    }

    pub async fn screen(_: bool) -> Result<Allowed> {
        bail!("there is no such thing on {NAME}")
    }
}

/// What the Wi-Fi radio of this computer does.
pub mod radio {
    use std::io;

    use anyhow::{Result, bail};

    use crate::system::NAME;

    pub enum Who {
        Settings,
        Somebody,
    }

    /// Nobody asks about it any further if there is none.
    pub fn is_one(_: &str) -> bool {
        false
    }

    pub fn any() -> Option<String> {
        None
    }

    pub async fn searches(_: &str) -> bool {
        false
    }

    pub async fn watch(_: &str, _: impl Fn(Option<Who>) -> bool) -> Result<()> {
        Ok(())
    }

    pub async fn close_settings() -> Result<()> {
        Ok(())
    }

    pub fn may_sleep(_: &str) -> io::Result<bool> {
        Ok(false)
    }

    pub async fn stays_awake(_: &str) -> Result<bool> {
        bail!("nobody knows")
    }

    pub async fn keep_awake(_: &str, _: bool) -> Result<()> {
        bail!("this cannot be changed on {NAME} yet")
    }
}

/// The camera of a phone for the programs here.
pub mod webcam {
    use std::{path::PathBuf, sync::Arc};

    use anyhow::{Result, bail};
    use wunoo_core::Viewer;

    use crate::system::NAME;

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum Card {
        Asks,
        Away,
        Over,
        Lost,
    }

    pub enum Webcam {}

    impl Webcam {
        pub fn open(_: impl Fn(Option<String>) + Send + 'static) -> Result<Option<Self>> {
            Ok(None)
        }

        pub fn say(&self, _: Card) {
            match *self {}
        }

        pub fn feed(&self, _: impl Fn() + Send + Sync + 'static, _: impl Fn() + Send + Sync + 'static, _: impl Fn(bool) + Send + Sync + 'static) -> Arc<dyn Viewer> {
            match *self {}
        }
    }

    pub fn find() -> Option<PathBuf> {
        None
    }

    pub async fn set_up() -> Result<()> {
        bail!("Programs on {NAME} cannot use the camera of a phone yet")
    }

    pub async fn take_away() -> Result<()> {
        Ok(())
    }
}
