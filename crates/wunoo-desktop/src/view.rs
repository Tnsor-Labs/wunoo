//! What the interface shows. Plain data, so the window, `wunoo status` and tests all
//! read the same thing.

use std::{path::PathBuf, sync::Arc, time::Instant};

use serde::Serialize;

use crate::{side::Side, system::reach::May};

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct View {
    /// Everything paired, reachable ones first.
    pub devices: Vec<Device>,
    pub nearby: Vec<Device>,
    /// They can be monitors of this computer.
    pub adds: bool,
    /// Playing here, most relevant first.
    pub here: Vec<Media>,
    /// Id of the device used for calls, texts and contacts.
    pub phone: Option<String>,
    /// Something waits for the user to choose a device.
    pub sending: Option<Sending>,
    pub chats: Vec<Chat>,
    pub alerts: Vec<Alert>,
    pub transfers: Vec<Transfer>,
    /// The folder on another device that is open here.
    pub folder: Option<Folder>,
    /// What is missing before a call can be talked through here.
    pub calls_need: Option<String>,
    pub calls_need_at: Needs,
    /// The latest pictures on the phones, newest first.
    pub photos: Vec<Photo>,
    /// Phones that do not let Wunoo see their pictures.
    pub no_photos: Vec<String>,
    /// Phones whose new photos could be kept here, or are.
    pub keeps: Vec<Keeps>,
    /// Phones somebody may leave with, which can lock this computer.
    pub carried: Vec<Carried>,
    pub call: Option<Call>,
    pub contacts: Vec<ContactRow>,
    pub pairing: Pairing,
    pub toast: Option<String>,
    /// A device that asks to see this screen.
    pub screen_asked: Option<String>,
    /// What it asks for: screen, camera or microphone. And the program that wants it there, if any.
    pub asked_for: (&'static str, String),
    /// The answer is to this one.
    pub asked_id: String,
    /// Those that see it.
    pub screen_shown: Vec<String>,
    /// That is not what is seen here, but one more monitor.
    pub screen_added: bool,
    /// Those that see through the camera of this computer.
    pub camera_shown: Vec<String>,
    /// And hear through its microphone.
    pub camera_heard: bool,
    /// The cameras here that could be lent.
    pub lenses: Vec<LensView>,
    /// They are out of reach, and see it again when they are back.
    pub screen_away: bool,
    /// And one of those hears this computer, or can use it.
    pub screen_heard: bool,
    pub screen_used: bool,
    /// With Wayland it takes another yes before a screen is seen.
    pub desktop_asks: bool,
    pub display: DisplayView,
    /// What programs here have of other devices.
    pub camera: Option<Lent>,
    pub microphone: Option<Lent>,
    pub along: Along,
    pub settings: SettingsView,
}

/// This computer as a wireless display for a phone.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct DisplayView {
    /// "starts", "password", "taken" (Windows itself is a display), "visible", "asks", "links",
    /// "shows" or nothing.
    pub state: String,
    pub name: String,
}

/// A camera of this computer.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct LensView {
    pub id: String,
    pub name: String,
    pub used: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub online: bool,
    pub battery: Option<u8>,
    pub charging: bool,
    /// How well it hears its mobile network, 0 to 4, and the kind of it.
    pub signal: Option<(u8, String)>,
    /// One can look through it from here.
    pub camera: bool,
    /// Programs can use its microphone, and all do that have not chosen one themselves.
    pub microphone: bool,
    pub hears: bool,
    /// It is there, but only by Bluetooth.
    pub bluetooth: bool,
    /// It is somewhere else, and there through the internet.
    pub outside: bool,
    /// What it plays.
    pub media: Option<Media>,
    /// How loud it is, of 100.
    pub volume: Option<u8>,
    /// What else can be done with it from here.
    pub abilities: Vec<Ability>,
    /// Where it lies beside this screen, if the pointer goes over to it.
    pub side: Option<Side>,
    /// It is a monitor of this computer.
    pub monitor: bool,
    /// Its folders can be among those of this computer, where they can also be changed if so. And
    /// where they are.
    pub lends: Option<bool>,
    pub folder: Option<PathBuf>,
}

/// See [`wunoo_core::Ability`].
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Ability {
    pub id: String,
    pub name: String,
    pub sign: String,
    pub on: bool,
    pub sure: bool,
    #[serde(skip)]
    pub picture: Option<Arc<Vec<u8>>>,
}

/// One sound on several devices at the same moment.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Along {
    /// This computer plays what that one does. Empty if not.
    pub with: String,
    /// What this one plays is heard on others.
    pub on: bool,
    /// And here as well.
    pub joins: bool,
    /// Those that could, by id and name, and whether they do.
    pub others: Vec<(String, String, bool)>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Lent {
    /// The program.
    pub app: String,
    /// Whose it is, if there is one.
    pub device: String,
    /// asks, on, muted, over, away
    pub state: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Folder {
    /// The device it is on. Empty if something is looked for on all of them.
    pub on: String,
    pub device: String,
    /// Relative to what that device shares; empty is the top.
    pub path: String,
    /// What is looked for below it, if anything.
    pub find: String,
    /// `None` until it has answered.
    pub entries: Option<Vec<FolderEntry>>,
    pub problem: Option<String>,
    /// There is more in it than can be shown.
    pub cut: bool,
    /// Those that still look for it, and then those that let nobody look.
    pub waits: Vec<String>,
    /// This computer still looks among its own files.
    pub looks_here: bool,
    pub closed: Vec<String>,
    /// It was found when this was looked for on all devices.
    pub found_by: Option<String>,
}

impl Folder {
    /// Which device has the entry with that key, and where.
    pub fn place(&self, key: &str) -> Option<(String, String, bool)> {
        let e = self.entries.iter().flatten().find(|e| e.key() == key)?;
        let place = if e.on.is_empty() { (self.on.clone(), self.full(&e.name)) } else { (e.on.clone(), e.name.clone()) };
        Some((place.0, place.1, e.folder))
    }

    /// The path of something in it.
    pub fn full(&self, name: &str) -> String {
        if self.path.is_empty() { name.into() } else { format!("{}/{name}", self.path) }
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct FolderEntry {
    /// The device it is on, if it was looked for on all of them.
    pub on: String,
    pub device: String,
    /// It is on this computer.
    pub here: bool,
    /// That device lets others open it where it is.
    pub lends: bool,
    /// What comes first among them.
    #[serde(skip)]
    pub rank: (bool, std::cmp::Reverse<u64>),
    /// With the folders above it, for what was found.
    pub name: String,
    pub folder: bool,
    pub detail: String,
    /// JPEG.
    #[serde(skip)]
    pub preview: Option<Arc<Vec<u8>>>,
}

impl FolderEntry {
    /// Two devices may have something of the same name.
    pub fn key(&self) -> String {
        if self.on.is_empty() { self.name.clone() } else { format!("{}/{}", self.on, self.name) }
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Photo {
    /// The device it is on.
    pub on: String,
    pub device: String,
    pub id: String,
    pub name: String,
    pub taken_ms: u64,
    #[serde(skip)]
    pub thumb: Arc<Vec<u8>>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Carried {
    pub id: String,
    pub name: String,
    pub on: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Keeps {
    pub id: String,
    pub name: String,
    /// Where they are, if they are kept.
    pub folder: Option<String>,
    /// So many are on their way.
    pub coming: u32,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Sending {
    /// "Send photo.jpg to"
    pub title: String,
    /// Ids of the devices to choose from.
    pub to: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Media {
    pub id: String,
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    pub can_seek: bool,
    pub can_next: bool,
    pub can_previous: bool,
    /// As in `wunoo_core::Player`.
    pub speed: Option<f32>,
    #[serde(skip)]
    pub art: Option<Arc<Vec<u8>>>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Line {
    pub sender: Option<String>,
    pub text: String,
    pub time_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Chat {
    pub id: String,
    /// The same conversation on the web, for history, photos and voice messages.
    pub web: Option<String>,
    pub app: String,
    /// Which phone it is on, if there are several.
    pub device: String,
    pub title: String,
    pub lines: Vec<Line>,
    pub unread: bool,
    pub can_reply: bool,
    #[serde(skip)]
    pub icon: Option<Arc<Vec<u8>>>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Alert {
    pub key: String,
    /// Which phone it is on, if there are several.
    pub device: String,
    pub app: String,
    pub title: String,
    pub text: String,
    pub time_ms: u64,
    pub actions: Vec<(String, String)>,
    #[serde(skip)]
    pub icon: Option<Arc<Vec<u8>>>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Transfer {
    pub id: String,
    pub title: String,
    pub outgoing: bool,
    /// waiting, active, paused, done, failed, cancelled
    pub state: String,
    pub progress: f32,
    pub detail: String,
    pub saved: Vec<String>,
}

/// Where to turn on what calls still need, before one can talk on this computer.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
pub enum Needs {
    /// In the Bluetooth settings of this computer.
    #[default]
    Bluetooth,
    /// In its sound settings.
    Sound,
    /// On the phone.
    Phone,
    /// Nowhere: Wunoo can do it, if the user agrees.
    #[cfg_attr(target_os = "linux", allow(dead_code, reason = "only Windows wants that"))]
    Setup,
}

/// Another device that can have the call, through this computer. `on`: it has it.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct CallPlace {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub on: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Call {
    pub ringing: bool,
    pub who: String,
    /// Name of the phone.
    pub device: String,
    /// Its sound is on this computer.
    pub here: bool,
    /// They talk on this device, by its name, and this computer carries the sound there.
    pub at: Option<String>,
    /// Another computer has the sound, by its id and the name of whoever hears it.
    #[serde(skip)]
    pub held: Option<(String, String)>,
    /// Where it can go besides the phone and this computer.
    pub others: Vec<CallPlace>,
    /// The sound is on its way.
    pub moving: bool,
    /// The microphone of this computer is off, as the user asked during this call.
    pub muted: bool,
    /// It was on before that, and will be again.
    #[serde(skip)]
    pub unmute: bool,
    /// Since when the user wants to talk here, but Bluetooth is off on the phone.
    #[serde(skip)]
    pub waits: Option<Instant>,
    /// The app it is in; empty if the phone itself is called.
    pub app: String,
    /// The number, if `who` is a name.
    pub number: String,
    #[serde(skip)]
    pub photo: Option<Arc<Vec<u8>>>,
    /// When they began to talk, if known.
    #[serde(skip)]
    pub since: Option<Instant>,
}

impl Call {
    /// They talk in an app, which can also show something.
    pub fn in_app(&self) -> bool {
        !self.ringing && !self.app.is_empty()
    }

    /// The phone gives its sound to this computer, or is about to.
    pub fn comes_here(&self) -> bool {
        self.here || self.moving || self.at.is_some()
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ContactRow {
    #[serde(skip)]
    pub photo: Option<Arc<Vec<u8>>>,
    pub name: String,
    pub number: String,
    pub label: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Pairing {
    pub link: Option<String>,
    pub code: Option<String>,
    pub code_name: String,
    /// We said yes and wait for the other side.
    pub waiting: bool,
    pub error: Option<String>,
    /// The app for phones came with this one.
    pub can_give: bool,
    /// It is given to one, and that is what the code is for.
    pub give: Option<Give>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Give {
    /// None without a network.
    pub link: Option<String>,
    /// There are other links.
    pub more: bool,
    pub says: String,
    /// How much of it is there, up to 1.
    pub part: f32,
}

/// Something that other devices may start here.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Start {
    pub id: String,
    pub name: String,
    /// Empty if it is a program.
    pub command: String,
    #[serde(skip)]
    pub picture: Option<Arc<Vec<u8>>>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct SettingsView {
    pub name: String,
    /// The language that was chosen, or empty for that of this computer.
    pub language: String,
    /// The one that all of this is in.
    pub spoken: &'static str,
    pub kind: String,
    pub download_dir: String,
    pub sync_clipboard: bool,
    pub show_notifications: bool,
    pub tell_news: bool,
    pub pause_on_call: bool,
    pub low_batteries: bool,
    pub microphones: bool,
    pub take_drags: bool,
    pub just_type: bool,
    pub unlock_by_phone: bool,
    pub phone_speaker: bool,
    pub cover_colors: bool,
    pub photos_first: bool,
    /// How large everything is, in percent.
    pub size: u16,
    /// Whether the Wi-Fi radio stays awake, if there is one.
    pub wifi_awake: Option<bool>,
    pub from_anywhere: bool,
    /// Whether there is a way in for it.
    pub door: wunoo_core::Door,
    pub shared_folder: Option<String>,
    pub shared_changes: bool,
    /// Whether the desktop lets the pointer leave this screen.
    pub may: Option<May>,
    pub starts: Vec<Start>,
    pub browser_connected: bool,
    /// Programs here can choose the camera of a phone.
    pub camera_ready: bool,
    pub camera_busy: bool,
}

/// What somebody has told this computer about how they see best.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sees {
    /// Things move to where they go, and are not simply there.
    pub moves: bool,
    /// All that is written is so much larger.
    pub text: f32,
    /// What is hard to tell apart is not good enough.
    pub strong: bool,
}

impl Default for Sees {
    fn default() -> Self {
        Self { moves: true, text: 1.0, strong: false }
    }
}
