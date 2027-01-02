//! Wire format.
//!
//! Messages are MessagePack maps with named fields, each prefixed by a
//! little-endian `u32` length. Compatibility rules, which every platform relies on:
//!
//! * fields may be added if they have a default; unknown fields are ignored;
//! * message types may be added; unknown ones decode to [`Msg::Unknown`];
//! * fields are never repurposed and types never renamed.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// TLS ALPN. Bump only for changes that the rules above cannot absorb.
pub const ALPN: &[u8] = b"wunoo/1";
pub const PROTOCOL_VERSION: u32 = 1;

/// Largest control message. Artwork is the only sizeable payload.
pub const MAX_FRAME: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Phone,
    Tablet,
    Laptop,
    #[default]
    #[serde(other)]
    Desktop,
}

/// Something that can be carried to another device: a video at a position, a
/// song, a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct Handoff {
    pub id: String,
    /// Canonical https URL. Receivers prefer the native app that claims it.
    pub url: String,
    pub title: String,
    /// Channel, artist or site.
    pub subtitle: String,
    /// Where to resume. `None` for things without a timeline.
    pub position_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    /// It was playing when it left, so it should be playing when it arrives.
    pub playing: bool,
    /// The name of the device it was on, if that is not the one that sends it.
    pub from: String,
    /// Nobody asked for it, and maybe nobody looks. It is only offered, and begins once somebody
    /// says so: nothing is to sound in a pocket.
    #[serde(skip_serializing_if = "is_false")]
    pub waits: bool,
    /// As in [`Player`]. It goes on like that where it arrives, if that can be.
    #[serde(deserialize_with = "sane_speed", skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct Player {
    /// Stable for the lifetime of the player on its device.
    pub id: String,
    /// Human-readable app name: "YouTube", "Spotify".
    pub app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    /// Position when the message was sent; receivers extrapolate while playing.
    pub position_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    pub can_seek: bool,
    pub can_next: bool,
    pub can_previous: bool,
    /// Known address of the content. Absent means it is looked up on handoff.
    pub url: Option<String>,
    /// JPEG or PNG, at most a few hundred pixels wide.
    #[serde(with = "serde_bytes")]
    pub art: Option<Vec<u8>>,
    /// How many seconds of it pass in one second, if that is not one. Older versions do not say it.
    #[serde(deserialize_with = "sane_speed", skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
}

impl Player {
    /// What a player says about its speed, for [`Player::speed`]. Some say nothing useful, such as 0 while
    /// they are paused.
    pub fn speed_of(says: f64) -> Option<f32> {
        ((0.05..=16.0).contains(&says) && (says - 1.0).abs() > 0.005).then_some(says as f32)
    }

    /// Where it is by now, if it was at `position_ms` so long ago.
    pub fn after(&self, ago: Duration) -> Option<u64> {
        let at = self.position_ms?;
        if !self.playing {
            return Some(at);
        }
        let t = at.saturating_add((ago.as_secs_f64() * 1000.0 * f64::from(self.speed.unwrap_or(1.0))) as u64);
        Some(self.duration_ms.map_or(t, |d| t.min(d)))
    }
}

/// Others may say anything, and it is reckoned with.
fn sane_speed<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f32>, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.and_then(Player::speed_of))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "snake_case")]
pub enum MediaAction {
    PlayPause,
    Play,
    Pause,
    Next,
    Previous,
    Seek { position_ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct NotificationAction {
    pub id: String,
    pub title: String,
    /// The action takes text, i.e. it is an inline reply.
    pub reply: bool,
}

/// One line of a conversation, when the app exposes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct ChatLine {
    /// `None` when sent by the owner of the device.
    pub sender: Option<String>,
    pub text: String,
    pub time_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct Notification {
    pub key: String,
    /// Package or bundle id.
    pub app_id: String,
    pub app: String,
    /// Stays the same for one conversation while titles change. Empty if unknown.
    pub chat_id: String,
    pub title: String,
    pub text: String,
    pub time_ms: u64,
    /// Already on screen before we connected, so do not alert again.
    pub silent: bool,
    pub is_call: bool,
    pub actions: Vec<NotificationAction>,
    pub conversation: Vec<ChatLine>,
    #[serde(with = "serde_bytes")]
    pub icon: Option<Vec<u8>>,
}

/// By what name a call that is carried as `id` comes back, see [`Msg::CallCarry`].
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn carried(id: &str) -> String {
    format!("{id}.call")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "snake_case")]
pub enum CallPhase {
    Ringing,
    Active,
    #[default]
    #[serde(other)]
    Idle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct Contact {
    pub name: String,
    pub number: String,
    pub label: String,
    #[serde(with = "serde_bytes")]
    pub photo: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "snake_case")]
pub enum SpecialKey {
    Backspace,
    Enter,
    Escape,
    Tab,
    Left,
    Right,
    Up,
    Down,
    VolumeUp,
    VolumeDown,
    /// Starts a slide show in most programs.
    F5,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct FileMeta {
    /// Relative, `/`-separated. Receivers sanitise it.
    pub name: String,
    pub size: u64,
    /// Changes with the content, so that what arrived of one version is never continued
    /// with another. 0 if unknown.
    pub version: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct FileProgress {
    pub offset: u64,
    pub done: bool,
}

/// Something in a folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    pub size: u64,
    pub modified_ms: u64,
}

/// A picture on a phone, small enough to look through many.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct Photo {
    pub id: String,
    pub name: String,
    pub taken_ms: u64,
    /// JPEG, square.
    #[serde(with = "serde_bytes")]
    pub thumb: Vec<u8>,
}

/// A device of the group, as one member describes it to another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub os: String,
    pub addrs: Vec<String>,
    /// When it was paired, in Unix milliseconds. The later of joining and leaving wins.
    pub since: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct Removed {
    pub id: String,
    pub at: u64,
}

/// Something that can be done with a device from the others, such as locking it or turning on its
/// light. That device says what there is and what it is called, so others need not know it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(default)]
pub struct Ability {
    pub id: String,
    /// What it says on the button.
    pub name: String,
    /// The picture on it: `lock`, `unlock`, `sleep`, `off`, `light` or `app`. There may be more
    /// one day.
    pub sign: String,
    /// It is on, and doing it once more ends that.
    pub on: bool,
    /// Nobody wants to do this by mistake, so ask once more.
    pub sure: bool,
    /// Only for the owner: whoever wants it shows with a finger or the code of their own device
    /// that they are. Devices that cannot ask for that do not offer it.
    pub prove: bool,
    /// A program's own picture, small, to be shown instead of the `sign`. PNG, or empty.
    #[serde(with = "serde_bytes", skip_serializing_if = "Vec::is_empty")]
    pub picture: Vec<u8>,
}

/// So that it need not be said.
fn is_false(b: &bool) -> bool {
    !b
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Msg {
    // Session
    Hello {
        name: String,
        #[serde(default)]
        kind: DeviceKind,
        #[serde(default)]
        os: String,
        version: u32,
        /// The sender has the receiver in its list of paired devices.
        trusts_you: bool,
        /// Port the sender accepts connections on, so it can be called back.
        #[serde(default)]
        port: u16,
        /// It has a camera, and answers `CameraAsk`.
        #[serde(default)]
        camera: bool,
        /// It has a microphone, and answers `MicAsk`.
        #[serde(default)]
        microphone: bool,
        /// It keeps the pictures it has seen, and knows them by name, see `pictures.rs`.
        #[serde(default)]
        names: bool,
        /// Somebody is about to pair the two by hand. So nobody waits any longer until the other
        /// one hears from a third device that they belong together.
        #[serde(default)]
        pairing: bool,
        /// It answers `PlayAlong`.
        #[serde(default)]
        along: bool,
    },
    /// Says nothing. That it gets there, and that this is confirmed, tells how the link is.
    Beat,
    /// The sender has a camera now that it had not when it said hello, or the other way around:
    /// those of computers are plugged in and out.
    Lends { camera: bool },
    /// Where this device is to be found. Said to one that no network leads to, but something else.
    Here {
        #[serde(default)]
        addrs: Vec<String>,
    },
    /// Where this device is to be found from anywhere, and the secret that opens it for the one that hears
    /// this, see `door.rs`. Nowhere any more, if there is no address.
    Outside {
        #[serde(default)]
        addrs: Vec<String>,
        #[serde(default)]
        secret: String,
    },
    Unpair,
    /// Who else belongs to the user. Pairing with one device pairs with all of them.
    Group {
        #[serde(default)]
        members: Vec<Member>,
        #[serde(default)]
        removed: Vec<Removed>,
    },

    // Pairing, see `pairing.rs`
    PairStart {
        #[serde(with = "serde_bytes")]
        commit: Vec<u8>,
    },
    PairNonce {
        #[serde(with = "serde_bytes")]
        nonce: Vec<u8>,
    },
    PairReveal {
        #[serde(with = "serde_bytes")]
        nonce: Vec<u8>,
    },
    PairSecret {
        secret: String,
    },
    PairConfirm {
        ok: bool,
    },

    // State that is mirrored
    Battery {
        percent: u8,
        charging: bool,
    },
    /// How well a phone hears its mobile network: 0 to 4 bars. The kind is what people call it, such as `5G`; empty if
    /// there is nothing to say about it.
    Signal {
        #[serde(default)]
        bars: u8,
        #[serde(default)]
        kind: String,
    },
    Clipboard {
        text: String,
    },
    /// A picture was copied. It stays where it is until somebody wants to paste it, and asks for it
    /// by its name, see `Node::copied`.
    Copied {
        #[serde(with = "serde_bytes")]
        name: Vec<u8>,
        /// Such as `image/png`.
        kind: String,
        /// In bytes, and in dots.
        #[serde(default)]
        size: u64,
        #[serde(default)]
        wide: u32,
        #[serde(default)]
        high: u32,
        /// It in small, for whoever has to choose what to paste.
        #[serde(default, with = "serde_bytes", skip_serializing_if = "Vec::is_empty")]
        glimpse: Vec<u8>,
        /// It is what is in the file that was copied with this id, see [`Msg::CopiedFiles`].
        #[serde(default, skip_serializing_if = "String::is_empty")]
        of: String,
    },
    /// Files or folders were copied. They stay where they are, too, and whoever pastes them reads
    /// them from there, see `copied.rs`.
    CopiedFiles {
        id: String,
        /// So many of them, and what the first one is called.
        #[serde(default)]
        count: u32,
        #[serde(default)]
        name: String,
        /// That was before this device was there. So it leaves alone what is in its clipboard.
        #[serde(default)]
        earlier: bool,
    },
    Media {
        players: Vec<Player>,
    },
    /// How loud the sender is, of 100.
    Volume {
        percent: u8,
    },

    // Handoff
    MediaCommand {
        player: String,
        action: MediaAction,
    },
    SetVolume {
        percent: u8,
    },
    /// "Take this." Answered with `HandoffResult`.
    Handoff {
        item: Handoff,
    },
    /// "Give me what you have." `None` asks for whatever is in front of the user.
    HandoffRequest {
        player: Option<String>,
    },
    HandoffResult {
        id: String,
        ok: bool,
        #[serde(default)]
        detail: String,
    },

    // Notifications and messages
    NotificationPosted {
        n: Notification,
    },
    NotificationRemoved {
        key: String,
    },
    NotificationDismiss {
        key: String,
    },
    NotificationAct {
        key: String,
        action: String,
        #[serde(default)]
        text: Option<String>,
    },
    /// The sender wants to hear of notifications here, or no longer. Computers always hear of those of phones.
    NewsAsk {
        #[serde(default)]
        on: bool,
    },
    SendSms {
        number: String,
        text: String,
    },

    // Calls
    Call {
        phase: CallPhase,
        #[serde(default)]
        number: String,
        #[serde(default)]
        name: String,
        /// The caller's picture in the contacts.
        #[serde(default, with = "serde_bytes")]
        photo: Option<Vec<u8>>,
        /// For how long they have talked. Not known for calls the phone made: it cannot
        /// tell when the other side picked up.
        #[serde(default)]
        talking_ms: Option<u64>,
        /// The app it is in, such as WhatsApp. Empty for calls of the phone itself.
        #[serde(default)]
        app: String,
    },
    CallAnswer,
    CallEnd,
    CallSilence,
    /// To a computer: bring the sound of this phone's call to you, or give it back.
    CallTalk {
        here: bool,
    },
    /// From a computer, to everyone: the sound of a phone's call is here now, or left.
    CallSound {
        phone: String,
        here: bool,
        /// The device on which they talk, if it is not the computer itself, see [`Msg::CallCarry`].
        #[serde(default)]
        at: String,
    },
    /// From a computer, to everyone: the phones whose calls it can bring to other devices, as it
    /// hears them by Bluetooth. Whoever cannot do that itself asks one that can.
    CallWays {
        phones: Vec<String>,
    },
    /// "Let me talk in the call of `phone`, through you." What the microphone of the sender hears
    /// goes there as `id`, and what is heard in the call comes back as [`carried`] says.
    CallCarry {
        id: String,
        phone: String,
    },
    /// First it says that it is ready to hear, and then, with `on`, that the call is there.
    CallCarried {
        id: String,
        on: bool,
    },
    /// From either side: it is over. `why` is for the user, and empty if they did it.
    CallCarryEnd {
        id: String,
        #[serde(default)]
        why: String,
    },
    /// From the computer to the phone, before it does any of that: may `who` talk in its call?
    CallGuest {
        id: String,
        who: String,
    },
    /// The phone says yes for those it is paired with, as they are told of its calls anyway.
    CallGuestMay {
        id: String,
        may: bool,
    },
    /// "Take this call over", to a device that then asks whoever holds it.
    CallOffer {
        phone: String,
    },
    /// Whether Bluetooth is on there: only that carries the sound of a call to a computer. From
    /// a phone, as soon as it is connected and whenever that changes.
    Bluetooth {
        on: bool,
    },
    /// "Turn it on, so that they can talk here." Whoever holds the phone is led to the switch.
    BluetoothAsk,
    /// How the sender is called in Bluetooth, and its `address` there if it knows that, which an
    /// app on Android does not. By this it is found where no network leads to it.
    InBluetooth {
        name: String,
        #[serde(default)]
        address: String,
    },
    CallDial {
        number: String,
    },
    ContactsQuery {
        id: u32,
        query: String,
    },
    ContactsResult {
        id: u32,
        contacts: Vec<Contact>,
    },

    // The latest pictures
    /// "Show me, and tell me about new ones." Answered with `Photos`.
    PhotosAsk,
    Photos {
        /// The user lets Wunoo see them.
        allowed: bool,
        #[serde(default)]
        photos: Vec<Photo>,
    },
    /// "Send me this one." It comes as a transfer.
    PhotoWant {
        id: String,
    },
    /// "Send me whatever you take from now on, by yourself", or no longer. Said again each time the
    /// two are connected. Whoever takes the photos knows which of them the other one has.
    PhotosKeep {
        on: bool,
    },
    /// "Keep what I take, please", or no longer. Whoever does so says it with `PhotosKeep`.
    PhotosKept {
        on: bool,
    },

    // Looking through folders, see `folders.rs`
    /// Relative to what the other device shares; empty is the top.
    FolderAsk {
        path: String,
        /// Look for this below it, rather than listing it.
        #[serde(default)]
        find: String,
    },
    Folder {
        path: String,
        #[serde(default)]
        find: String,
        /// The user lets the other devices look.
        allowed: bool,
        #[serde(default)]
        entries: Vec<Entry>,
        /// There is more than that.
        #[serde(default)]
        more: bool,
        /// Why there is nothing to show.
        #[serde(default)]
        error: Option<String>,
    },
    /// Whether the others may look through the files here, and read them where they are, see `far.rs`,
    /// and whether they may also change them. With the sender, as soon as it is connected and
    /// whenever that changes.
    Shares {
        files: bool,
        #[serde(default)]
        changes: bool,
    },
    /// A small picture of what is in a file, for those of `folders::has_preview`.
    PreviewAsk {
        path: String,
    },
    Preview {
        path: String,
        /// JPEG, square; empty if there is none.
        #[serde(with = "serde_bytes")]
        image: Vec<u8>,
    },
    /// "Send me this file or folder." It comes as a transfer.
    FileWant {
        path: String,
    },

    // Find my device
    Ring {
        on: bool,
    },

    // What else can be done with a device from the others
    /// With the sender, as soon as it is connected and whenever that changes.
    Abilities {
        #[serde(default)]
        list: Vec<Ability>,
    },
    /// "Do this." If it does not work, `Problem` says why.
    Do {
        id: String,
    },

    /// Whether the app took this reply to a notification. If not, `Problem` says why.
    ReplyDone {
        key: String,
        text: String,
        ok: bool,
    },

    // Screens, see `screen.rs`
    /// "Let me see your screen." Whoever is there has to agree. With the id of an offer it is
    /// the answer to that.
    ScreenAsk {
        id: String,
        /// HEVC can be seen there, which needs far less than H.264.
        #[serde(default)]
        hevc: bool,
        /// It draws the pointer itself, from [`Msg::ScreenPointer`].
        #[serde(default)]
        pointer: bool,
        /// It can do with [`crate::Picture::half`].
        #[serde(default)]
        halves: bool,
        /// How many dots its own screen has, lying on its longer side. A monitor that is made only for it
        /// gets that shape. 0 if it does not say.
        #[serde(default)]
        width: u32,
        #[serde(default)]
        height: u32,
    },
    /// "Let me see through your camera." Like `ScreenAsk` in everything else.
    CameraAsk {
        id: String,
        #[serde(default)]
        hevc: bool,
        #[serde(default)]
        halves: bool,
        /// What wants to use it there, such as a browser for a call. Empty if someone looks.
        #[serde(default)]
        app: String,
    },
    /// "Let me hear through your microphone." Whoever is there has to agree to this, too. It comes
    /// as a screen without a picture, with the sound that is marked as such.
    MicAsk {
        id: String,
        /// What wants to use it there.
        #[serde(default)]
        app: String,
    },
    /// "Look at my screen." Answered with `ScreenAsk`.
    ScreenOffer {
        id: String,
        /// It is not what is seen there, but one more monitor, which that device is asked to be.
        #[serde(default)]
        monitor: bool,
    },
    /// Refused, or over. From either side.
    ScreenEnd {
        id: String,
        #[serde(default)]
        reason: String,
    },
    /// Where the pointer is on the screen that is being shown, in parts of its width and height.
    /// The one with the highest `n` counts. Shape 0 is none.
    ScreenPointer {
        n: u32,
        x: f32,
        y: f32,
        shape: u32,
    },

    // Using a device whose screen is seen, by the one that sees it and for as long as it does.
    // `id` is that of the screen, and places are in parts of its width and height. `n` counts
    // them: one that comes after a later one no longer matters.
    /// Whether it can be used from there. From the one that is shown, as soon as it is and
    /// whenever that changes.
    ScreenHands {
        id: String,
        on: bool,
    },
    /// "I would like to use it." Whoever holds it is told how to allow that.
    ScreenHandsAsk {
        id: String,
    },
    /// Whether what is heard there can be heard here, too: `may` if nobody has to allow that
    /// there first, and `on` if it is on its way now. From the one that is shown, as soon as it
    /// is and whenever that changes.
    ScreenSound {
        id: String,
        may: bool,
        on: bool,
    },
    /// "I would like to hear it, too." Or no longer.
    ScreenSoundAsk {
        id: String,
        on: bool,
    },
    /// A fiftieth of a second of it, as Opus, see `sound.rs`. Nothing in it means that silence
    /// begins. `n` counts them.
    Sound {
        n: u32,
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
        /// The one before, if that may have got lost, or did not have a packet of its own.
        #[serde(default, with = "serde_bytes")]
        before: Vec<u8>,
        /// It is what the microphone hears, and not what the device plays.
        #[serde(default, skip_serializing_if = "is_false")]
        mic: bool,
        /// When it is to be heard, in microseconds of the clock of the device it comes from. 0 is
        /// as soon as it can be.
        #[serde(default, skip_serializing_if = "is_zero")]
        at: u64,
    },

    // One sound on several devices at the same moment, see `choir.rs`.
    /// "Play along with me." It comes as a screen without a picture. Answered with `PlaysAlong`
    /// or `ScreenEnd`, which also ends it later on, from either side.
    PlayAlong {
        id: String,
    },
    /// "I am ready to."
    PlaysAlong {
        id: String,
    },
    /// "What time is it?", with the one here, in microseconds. `spare`: so many milliseconds were
    /// left when the sound came that had the least.
    TimeAsk {
        asked: u64,
        #[serde(default)]
        spare: Option<i32>,
    },
    /// What was asked, and the time of the one that answers.
    Time {
        asked: u64,
        here: u64,
    },
    /// A finger, or a button of the mouse, goes down or up there.
    ScreenTouch {
        id: String,
        n: u32,
        x: f32,
        y: f32,
        button: MouseButton,
        down: bool,
        /// How fast it was when it went up, in parts of the picture per second: what it threw
        /// has to fly on, however unevenly its way got here.
        #[serde(default)]
        vx: f32,
        #[serde(default)]
        vy: f32,
        /// Keys that are held meanwhile, as in `ScreenKey`.
        #[serde(default)]
        with: u8,
    },
    /// Where it is now.
    ScreenMove {
        id: String,
        n: u32,
        x: f32,
        y: f32,
    },
    /// Two fingers are there at once, or were until now if they are not `down`. Only for what is
    /// made for fingers. One of them may have been there before, as a `ScreenTouch`, and is one
    /// of these then.
    ScreenFingers {
        id: String,
        n: u32,
        x: f32,
        y: f32,
        x2: f32,
        y2: f32,
        down: bool,
    },
    /// A finger pulls what is there by so much.
    ScreenPull {
        id: String,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    /// The wheel of a mouse turns there by so many clicks, or by parts of one. More than 0 is
    /// up, or to the left. With Ctrl it brings closer what is there, or takes it further away.
    ScreenWheel {
        id: String,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        #[serde(default)]
        with: u8,
    },
    ScreenType {
        id: String,
        text: String,
    },
    /// One stroke of a key that types nothing, or that is pressed with others: 1 for Shift, 2
    /// for Ctrl, 4 for Alt and 8 for the one with the logo. With 16 they are those of a Mac, where 2
    /// is Command and 8 is Control. `key` is the number that X11 has
    /// for it, also for those of phones.
    ScreenKey {
        id: String,
        key: u32,
        #[serde(default)]
        with: u8,
    },

    // The pointer of a computer can go on to the device that lies beside it, and mouse and
    // keyboard with it. No picture is needed for that. What they do there is said as if its screen
    // was seen, with the `id` of the visit.
    /// Whoever sits there has said where this device lies: at that side of their screen, "left",
    /// "right", "above" or "below", or no longer at any. Whoever holds it can say at once whether
    /// the pointer may come, and a computer knows where the other one lies.
    Beside {
        side: String,
    },
    /// "Can my pointer come over?"
    Visit {
        id: String,
    },
    /// Whether it can. Also said again if the display was turned.
    Visited {
        id: String,
        on: bool,
        /// How large the display is, in millimetres: the pointer should go as far there as it
        /// would here.
        #[serde(default)]
        wide: f32,
        #[serde(default)]
        high: f32,
        /// If it cannot, or not yet: in words for whoever has the mouse.
        #[serde(default)]
        why: String,
    },
    /// It is back, or it has to go. From either side.
    VisitEnd {
        id: String,
        #[serde(default)]
        why: String,
    },

    // Something the user asked for did not work, in words they can act on.
    Problem {
        text: String,
    },

    // Remote input
    PointerMove {
        dx: f32,
        dy: f32,
    },
    PointerButton {
        button: MouseButton,
        down: bool,
    },
    Scroll {
        dx: f32,
        dy: f32,
    },
    TypeText {
        text: String,
    },
    KeyPress {
        key: SpecialKey,
    },

    // Transfers, see `transfer.rs`
    TransferOffer {
        id: String,
        files: Vec<FileMeta>,
        /// They are photos that the other side wants to keep, see `PhotosKeep`.
        #[serde(default)]
        photos: bool,
    },
    TransferAccept {
        id: String,
        files: Vec<FileProgress>,
    },
    TransferCancel {
        id: String,
        #[serde(default)]
        reason: String,
    },
    TransferDone {
        id: String,
    },

    /// A message from a newer version. Never sent.
    #[serde(other)]
    Unknown,
}

impl Msg {
    /// Losing one of these is invisible, and a late one is worse than none.
    pub fn is_ephemeral(&self) -> bool {
        matches!(
            self,
            Msg::PointerMove { .. }
                | Msg::Scroll { .. }
                | Msg::ScreenPointer { .. }
                | Msg::ScreenMove { .. }
                | Msg::ScreenFingers { down: true, .. }
                | Msg::Sound { .. }
                | Msg::TimeAsk { .. }
                | Msg::Time { .. }
                | Msg::Beat
        )
    }

    /// The screen on which whoever sees it does something, if this says so.
    pub fn used_screen(&self) -> Option<&str> {
        match self {
            Msg::ScreenTouch { id, .. }
            | Msg::ScreenMove { id, .. }
            | Msg::ScreenFingers { id, .. }
            | Msg::ScreenPull { id, .. }
            | Msg::ScreenWheel { id, .. }
            | Msg::ScreenType { id, .. }
            | Msg::ScreenKey { id, .. } => Some(id),
            _ => None,
        }
    }

    /// Every picture in it that may well come again with the next one. Where it is left empty,
    /// there is none.
    pub(crate) fn each_picture(&mut self, mut f: impl FnMut(&mut Vec<u8>)) {
        let mut may = |p: &mut Option<Vec<u8>>| {
            if let Some(v) = p {
                f(v);
            }
            if p.as_ref().is_some_and(Vec::is_empty) {
                *p = None;
            }
        };
        match self {
            Msg::Media { players } => players.iter_mut().for_each(|p| may(&mut p.art)),
            Msg::NotificationPosted { n } => may(&mut n.icon),
            Msg::Call { photo, .. } => may(photo),
            Msg::ContactsResult { contacts, .. } => contacts.iter_mut().for_each(|c| may(&mut c.photo)),
            Msg::Photos { photos, .. } => photos.iter_mut().for_each(|p| f(&mut p.thumb)),
            Msg::Abilities { list } => list.iter_mut().for_each(|a| f(&mut a.picture)),
            _ => {}
        }
    }

    /// Allowed before the devices are paired.
    pub fn is_pairing(&self) -> bool {
        matches!(
            self,
            Msg::PairStart { .. }
                | Msg::PairNonce { .. }
                | Msg::PairReveal { .. }
                | Msg::PairSecret { .. }
                | Msg::PairConfirm { .. }
        )
    }
}

pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    rmp_serde::to_vec_named(value).context("encode")
}

pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    rmp_serde::from_slice(bytes).context("decode")
}

pub async fn write_frame<T: Serialize>(s: &mut quinn::SendStream, value: &T) -> Result<()> {
    write_raw_frame(s, &encode(value)?).await
}

pub async fn write_raw_frame(s: &mut quinn::SendStream, body: &[u8]) -> Result<()> {
    if body.len() > MAX_FRAME {
        bail!("message of {} bytes is over the limit", body.len());
    }
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(body);
    s.write_all(&frame).await?;
    Ok(())
}

/// Reads one frame without decoding it, so that a message we cannot parse does
/// not desynchronise the stream.
pub async fn read_raw_frame(r: &mut quinn::RecvStream) -> Result<Vec<u8>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).await?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        bail!("peer announced a {len} byte message");
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await?;
    Ok(body)
}

pub async fn read_frame<T: DeserializeOwned>(r: &mut quinn::RecvStream) -> Result<T> {
    decode(&read_raw_frame(r).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_binary_and_nested_enums() {
        let m = Msg::Media {
            players: vec![Player {
                id: "a".into(),
                art: Some(vec![0, 159, 255]),
                position_ms: Some(5),
                speed: Some(1.75),
                ..Default::default()
            }],
        };
        assert_eq!(decode::<Msg>(&encode(&m).unwrap()).unwrap(), m);

        let m = Msg::MediaCommand {
            player: "x".into(),
            action: MediaAction::Seek { position_ms: 9 },
        };
        assert_eq!(decode::<Msg>(&encode(&m).unwrap()).unwrap(), m);
    }

    #[test]
    fn time_goes_by_as_fast_as_it_plays() {
        let plays = |speed| Player { playing: true, position_ms: Some(60_000), duration_ms: Some(300_000), speed, ..Default::default() };
        let minute = Duration::from_secs(60);
        assert_eq!(plays(None).after(minute), Some(120_000));
        assert_eq!(plays(Some(1.5)).after(minute), Some(150_000));
        assert_eq!(plays(Some(0.5)).after(minute), Some(90_000));
        assert_eq!(plays(Some(2.0)).after(minute * 10), Some(300_000));
        assert_eq!(Player { playing: false, ..plays(Some(2.0)) }.after(minute), Some(60_000));
        assert_eq!(Player { position_ms: None, ..plays(Some(2.0)) }.after(minute), None);

        // The usual speed is not worth a word, and what makes no sense is none.
        assert_eq!([1.0, 0.0, -1.0, 1e9, f64::NAN, f64::INFINITY].map(Player::speed_of), [None; 6]);
        #[derive(Serialize)]
        struct Says {
            t: &'static str,
            players: Vec<std::collections::BTreeMap<&'static str, f32>>,
        }
        let read = |speed: f32| match decode::<Msg>(&encode(&Says { t: "media", players: vec![[("speed", speed)].into()] }).unwrap()).unwrap() {
            Msg::Media { players } => players[0].speed,
            m => panic!("{m:?}"),
        };
        assert_eq!([1.25, 1.0, f32::NAN, -2.0, 1e30].map(read), [Some(1.25), None, None, None, None]);
    }

    #[test]
    fn tolerates_messages_from_the_future() {
        #[derive(Serialize)]
        struct Future {
            t: &'static str,
            field: u32,
        }
        let b = encode(&Future { t: "teleport", field: 1 }).unwrap();
        assert_eq!(decode::<Msg>(&b).unwrap(), Msg::Unknown);

        #[derive(Serialize)]
        struct Extended {
            t: &'static str,
            text: &'static str,
            html: &'static str,
        }
        let b = encode(&Extended { t: "clipboard", text: "hi", html: "<b>" }).unwrap();
        assert_eq!(decode::<Msg>(&b).unwrap(), Msg::Clipboard { text: "hi".into() });

        // Something that can be done there, but not all is said about it.
        #[derive(Serialize)]
        struct Can {
            t: &'static str,
            list: Vec<std::collections::BTreeMap<&'static str, &'static str>>,
        }
        let b = encode(&Can { t: "abilities", list: vec![[("id", "x"), ("name", "Dance")].into()] }).unwrap();
        let a = Ability { id: "x".into(), name: "Dance".into(), ..Default::default() };
        assert_eq!(decode::<Msg>(&b).unwrap(), Msg::Abilities { list: vec![a] });
    }
}
