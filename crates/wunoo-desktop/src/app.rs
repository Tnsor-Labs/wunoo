//! The application: one task that owns all state and handles one input at a time.
//! Everything else (network, desktop services, window) only sends it inputs.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use wunoo_core::{
    Ability, CallPhase, DeviceKind, Direction, Entry, Event, EventSink, FileSource, Handoff, MediaAction, Msg, Node,
    NodeConfig, Notification, Peer, PeerStatus, Picture, Player, PointerShape, TransferState, TransferUpdate, Viewer,
    folders, handoff, transfer::sources_from_paths,
};

use crate::{
    browser::{FromBrowser, ID_PREFIX},
    copies,
    goods::Goods,
    input::{self, Hands},
    ipc::{self, Reply, Request},
    kept::Still,
    system::{
        clipboard::{self, Clipboard}, elsewhere::Elsewhere, handsfree, lan, media, news, notify::Notifier, paste::{Pasted, There}, power, portal, programs, screen::{Found, Lens, has_camera, watch_cameras}, sees, session, thumbs, tray,
        volume,
    },
    popup::Popup,
    recent::Recent,
    settings::{self, Settings, Start, data_dir},
    side::Side,
    status,
    ui::{self, Crossing, What},
    view::{self, *},
};

mod along;
mod camera;
mod carry;
mod display;
mod give;
mod leaves;
mod microphone;
mod near;
mod photos;
mod radio;
mod reach;
mod screens;
pub mod shelves;
use along::Along;
use camera::Camera;
use carry::Carries;
use microphone::Microphones;
use reach::Reaching;
use screens::Screens;
use shelves::Shelves;
use wunoo_core::say;

/// In place of a name, when the number is withheld.
fn unknown() -> String {
    say!("Unknown number")
}

/// This computer, among the devices with players.
const HERE: &str = "";

#[derive(Debug, Clone)]
pub struct LocalPlayer {
    pub player: Player,
    pub art_url: Option<String>,
    /// When `position_ms` was true.
    pub at: Instant,
}

impl LocalPlayer {
    /// The player with its position brought up to date.
    pub fn now(&self) -> Player {
        Player { position_ms: self.player.after(self.at.elapsed()), ..self.player.clone() }
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    Show,
    /// This computer is a wireless display for any phone near it, no longer, or for the one that asks.
    BeDisplay,
    NoDisplay,
    /// Those of Windows about its own wireless display.
    DisplaySettings,
    AnswerDisplay { yes: bool },
    OpenChatOnWeb { chat: String },
    /// Which phone makes the calls, when there are several.
    UsePhone { id: String },
    /// Wherever `to` is missing and several devices would do, the user is asked.
    SendPaths { paths: Vec<PathBuf>, to: Option<String> },
    /// It was dragged to that device.
    Give { to: String, goods: Goods },
    PickFiles { to: Option<String> },
    PickFolder { to: Option<String> },
    ContinueThere { player: Option<String>, to: Option<String> },
    ContinueHere { from: String, player: Option<String> },
    /// From one device to another, neither of them this one.
    Pass { from: String, player: Option<String>, to: Option<String> },
    /// The answer to "where to?".
    Deliver { to: String },
    KeepIt,
    /// `on` is a device, or this one.
    Media { on: Option<String>, player: String, action: MediaAction },
    /// How loud another device is.
    SetVolume { on: String, percent: u8 },
    /// The latest pictures on the phones, from now on.
    LookAtPhotos,
    /// They have a place on the first page.
    GlanceAtPhotos,
    TogglePhotosFirst,
    /// New ones of that phone come here by themselves.
    KeepPhotos { of: String, on: bool },
    /// Where they are.
    ShowKept { of: String },
    FetchPhoto { on: String, id: String },
    /// Opens a folder on another device; an empty path is the top.
    Browse { on: String, path: String },
    /// Something in the folder that is open: it opens, and a file does so where it is if that can be.
    BrowseInto { name: String },
    /// A copy of a file in the folder that is open.
    GetCopy { name: String },
    BrowseUp,
    /// Looks for a name in the folder that is open and below; an empty one ends that.
    FindInFolder { text: String },
    /// A file of the folder that is open came into view.
    Preview { name: String },
    /// The whole folder that is open.
    FetchFolder,
    StopBrowsing,
    /// Opens the folders of a device in the file manager, where they stay from now on. Without
    /// one, the folder that is open.
    ShowShelf { on: Option<String> },
    /// They are no longer there.
    NoShelf { on: Option<String> },
    PickSharedFolder,
    /// They may also change what is in it if it says so. Otherwise that stays as it is.
    ShareFolder { dir: Option<PathBuf>, changes: Option<bool> },
    ToggleSharedChanges,
    /// Finds out whether calls could be talked through here.
    CheckCalls,
    CallSettings,
    /// The newest one, or the one with this name, wherever it is.
    GetPhoto { name: Option<String> },
    Reply { chat: String, text: String },
    ReadChat { chat: String },
    Act { key: String, action: String },
    Dismiss { key: String },
    Answer,
    Hangup,
    Silence,
    /// Brings the sound of the call here, answering first if it rings, or gives it back.
    Talk { here: bool },
    /// Asks on that device whether somebody there wants to go on with the call.
    OfferCall { to: String },
    Dial { number: String },
    FindContacts { query: String },
    Sms { number: String, text: String },
    StartPairing,
    StopPairing,
    /// Gives the app to a phone that does not have it.
    GiveApp,
    /// By another network.
    GiveOther,
    GiveBack,
    CopyLink,
    PairNearby { id: String },
    PairText { text: String },
    ConfirmCode { yes: bool },
    Unpair { id: String },
    Ring { peer: Option<String> },
    /// Something that can be done with another device, as it says itself.
    Do { on: String, id: String },
    CancelTransfer { id: String },
    OpenTransfer { id: String },
    OpenFile { path: String },
    ClearTransfers,
    SetName { name: String },
    /// Empty: that of this computer.
    Speak { language: String },
    PickDownloadDir,
    SetDownloadDir { dir: PathBuf },
    ToggleClipboard,
    ToggleNotifications,
    TogglePauseOnCall,
    ToggleLowBatteries,
    ToggleTakeDrags,
    ToggleJustType,
    /// Opens the field for everything, over whatever is in front.
    JustType,
    /// Says something to somebody who does not look at the window.
    Tell { text: String },
    ToggleWifiAwake,
    ToggleTellNews,
    ToggleFromAnywhere,
    ToggleUnlockByPhone,
    /// Once somebody has left with that phone.
    LockWithout { phone: String, on: bool },
    /// Other devices may start it from now on.
    LetStart(Start),
    NoLongerStart { id: String },
    TogglePhoneSpeaker,
    ToggleCoverColors,
    /// How large everything is, in percent.
    Size(u16),
    /// Turns the microphone off or on during a call that is talked through here.
    Mute,
    /// Asks to see the screen of another device.
    SeeScreen { on: String },
    /// Asks to see through its camera.
    SeeCamera { on: String },
    /// That device lies on this side of the screen, and the pointer goes over there. Or it does
    /// not any more.
    PutBeside { id: String, side: Option<Side> },
    /// The desktop may ask now whether the pointer may leave this screen.
    LetGoOver,
    /// Makes the camera of a phone one that all programs here can choose, or no longer.
    SetUpCamera { off: bool },
    /// For the program that wants it now.
    CameraOn,
    CameraOff,
    /// The same with the microphone of another device.
    MicrophoneOn,
    MicrophoneOff,
    /// For all programs that have not chosen one themselves.
    UseMicrophone { of: String, on: bool },
    ToggleMicrophones,
    /// What this computer plays is heard on that device as well at the same moment, or on all of
    /// them. Or no longer.
    PlayAlong { on: Option<String>, yes: bool },
    /// This computer no longer plays what another one does.
    NoLongerAlong,
    /// Shows this one there.
    ShowScreen { to: Option<String> },
    /// Or it is none any more.
    AddMonitor { on: String },
    /// Shows it to those one talks to in an app on the phone.
    ShowInCall,
    /// To the question with this id.
    AnswerScreen { id: String, yes: bool },
    /// The screen and the camera.
    StopShowing,
    /// Only the camera.
    StopLending,
    /// The camera to lend, or the next one.
    LendCamera { id: Option<String> },
    /// Stops looking.
    CloseScreen { id: String },
    /// Whoever holds the device that is seen there should allow that it is used from here.
    AskHands { id: String },
    /// What is heard on the device that is seen there is heard here, or no longer.
    HearScreen { id: String, on: bool },
    DismissToast,
    Quit,
}

pub enum Input {
    Node(Event),
    LocalMedia(Vec<LocalPlayer>),
    /// How loud this computer is now.
    Volume(u8),
    /// What the programs here tell while nobody is here.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "others tell nobody"))]
    News(news::News),
    /// How full its battery is, and whether it is plugged in.
    Battery((u8, bool)),
    Art { url: String, bytes: Option<Arc<Vec<u8>>> },
    BrowserUp(UnboundedSender<Value>),
    BrowserDown(UnboundedSender<Value>),
    Browser(FromBrowser),
    Clipboard(String),
    /// How wide and high it is, and its dots.
    CopiedPicture((u32, u32), Vec<u8>),
    CopiedFiles(Vec<PathBuf>),
    /// Something else was, such as a password, which stays here.
    CopiedHere,
    /// The one of another device is here, as PNG, with the number of `copies` when it was asked for.
    CopiedThere(u64, Vec<u8>),
    PopupAction { tag: String, action: String },
    PopupDismissed { tag: String },
    Ui(Action),
    Request(Request, Reply),
    /// A handoff was resolved and can leave, or could not be.
    HandoffReady { peer: String, player: Option<String>, item: Option<Handoff> },
    ToastExpired(u64),
    /// The sound of a call arrived here, left, or could not.
    Talking { peer: String, here: bool, error: Option<String> },
    /// Something connected by Bluetooth, or left.
    BluetoothNews,
    /// Somebody may be getting the app.
    Gives,
    /// That phone is out of reach of Bluetooth.
    SoundGone(String),
    BrowserSilent,
    CallsNeed { need: Option<String>, at: Needs },
    Say(String),
    /// By now the phone should have said that this reply was sent.
    ReplyDue(u64),
    /// This phone is back, and had time to say that its call goes on.
    CallOver(String),
    /// The first picture of another screen is there.
    ScreenBegun(String),
    /// About this computer as a wireless display, the time with this number.
    Display(u64, display::News),
    /// No more pictures of it come.
    ScreenGone(String),
    /// This screen is no longer seen.
    ScreenOver(String),
    /// Whoever sees this one is out of reach, or back.
    ScreenAway(String, bool),
    /// The desktop has asked somebody whether this screen may be seen.
    ScreenAllowed(String, anyhow::Result<screens::Given>),
    /// The camera of this computer that others may ask for now.
    Lens(Vec<Found>),
    /// It is on, for the one that asked with this id.
    LensOpen(String, anyhow::Result<Lens>),
    /// Whoever was asked should have answered by now.
    ScreenDue(String),
    /// The sound of the screen with this id does not work here, for this reason.
    NoSound(String, String),
    /// Somebody wants to keep what is to be seen of a screen or a camera now.
    Keep(Still),
    /// About others who use this computer.
    Hands(input::News),
    /// The pointer goes to another device, or comes back.
    Reach(crate::system::reach::News),
    /// About the folders of other devices on this computer.
    Shelves(shelves::News),
    /// By now that device should have said whether the pointer may come.
    VisitDue(String),
    VisitSilent(String),
    /// What can be done with this computer now.
    Session(session::State),
    /// Somebody leaves with that phone.
    Leaves(String, leaves::Leaves),
    /// How the programs look that others may start, by their ids.
    Pictures(HashMap<String, Arc<Vec<u8>>>),
    /// About the camera of a phone for the programs here.
    Camera(camera::News),
    /// About the call with this number that one device carries for another.
    Carry(String, carry::News),
    /// The phones whose calls this computer can bring to others.
    Ways(Vec<String>),
    /// About the microphone of this device for the programs here.
    Microphone(String, microphone::News),
    /// About one sound on several devices.
    Along(along::News),
    /// About what the Wi-Fi radio does besides.
    Radio(radio::News),
}

struct Sink(UnboundedSender<Input>, Hands);
impl EventSink for Sink {
    fn on_event(&self, e: Event) {
        match &e {
            Event::Message { peer, msg } if self.1.take(peer, msg) => {}
            _ => drop(self.0.send(Input::Node(e))),
        }
    }
}

/// Something to send, while it may not be decided yet where.
#[derive(Debug, Clone)]
enum Parcel {
    /// What plays on `from`, or here.
    Media { from: Option<String>, player: Option<String> },
    Files { paths: Vec<PathBuf> },
    Page { url: String, title: String },
    Screen,
}

struct ChatState {
    chat: Chat,
    peer: String,
    key: String,
    reply_action: String,
}

/// A reply on its way to the app it is for.
struct SentReply {
    n: u64,
    chat: String,
    peer: String,
    key: String,
    text: String,
}

/// The phone has nothing to wait for but the app.
const REPLY_TIME: Duration = Duration::from_secs(8);

struct Seek {
    title: String,
    position_ms: u64,
    until: Instant,
}

struct App {
    tx: UnboundedSender<Input>,
    node: Arc<Node>,
    settings: Settings,
    peers: Vec<Peer>,
    /// The phone used for calls, texts and contacts.
    chosen_phone: Option<String>,
    mpris: Vec<LocalPlayer>,
    tabs: Vec<LocalPlayer>,
    browser: Option<UnboundedSender<Value>>,
    art: HashMap<String, Option<Arc<Vec<u8>>>>,
    there: HashMap<String, Vec<LocalPlayer>>,
    chats: Vec<ChatState>,
    alerts: Vec<(String, Notification)>,
    transfers: Vec<(TransferUpdate, Instant)>,
    calls: Vec<(String, Call)>,
    paused_for_call: Vec<String>,
    contacts: Vec<ContactRow>,
    contact_query: u32,
    contact_reply: Option<Reply>,
    pairing: Pairing,
    gives: Option<give::Gives>,
    screens: Screens,
    display: display::Display,
    camera: Camera,
    microphones: Microphones,
    along: Along,
    reaching: Reaching,
    radio: radio::Radio,
    shelves: Shelves,
    code_peer: Option<String>,
    toast: Option<(u64, String)>,
    toast_seq: u64,
    /// Handoffs on their way out, and the local player to pause once they land.
    leaving: HashMap<String, Option<String>>,
    /// Waiting for the user to say where.
    sending: Option<Parcel>,
    /// Asked of the key, to be passed on to the value.
    passing: HashMap<String, (String, Instant)>,
    /// Handoffs passed on: id to where from, where to, and what.
    passed: HashMap<String, (String, String, String)>,
    /// Players of other devices, shown to this desktop.
    elsewhere: Elsewhere,
    /// To put the player first that people mean; here and, by device, elsewhere.
    recent: Recent,
    /// Names of the phones to keep a Bluetooth link to.
    near: tokio::sync::watch::Sender<Vec<String>>,
    /// These are looked for by Bluetooth.
    away: tokio::sync::watch::Sender<Vec<near::Away>>,
    /// Phones that went out of reach while their call was talked through here. Its sound
    /// comes by Bluetooth, so it goes on.
    lost_calls: Vec<String>,
    replies: Vec<SentReply>,
    reply_count: u64,
    /// Phones that say whether a reply was sent. Older versions of the app do not.
    confirms: HashSet<String>,
    volume: Option<u8>,
    volumes: HashMap<String, u8>,
    battery: Option<(u8, bool)>,
    /// Who wants to know what comes in here while nobody is here.
    ask_news: HashSet<String>,
    /// While this computer listens for them.
    listens: Option<tokio::task::AbortHandle>,
    /// What came in, until somebody is back, and who heard of it.
    news: Vec<(Notification, HashSet<String>)>,
    /// The same as in `session`, for whoever listens.
    locked: Arc<AtomicBool>,
    /// What was said last about the batteries that run low.
    low: HashMap<String, u8>,
    /// By device; `None` if it does not allow it.
    photos: HashMap<String, Option<Vec<Photo>>>,
    look_at_photos: bool,
    /// The same, but not over mobile data.
    glance_at_photos: bool,
    /// How many of those that are kept here are on their way, by phone.
    photos_coming: HashMap<String, u32>,
    folder: Option<Folder>,
    /// Files of that folder whose preview is on its way.
    previews: HashSet<String>,
    /// While its screen is seen elsewhere.
    awake: Option<session::Awake>,
    /// What can be done with this computer, if it has a screen that somebody uses.
    session: Option<session::State>,
    /// What watches whether somebody leaves with one of these phones.
    guards: HashMap<String, tokio::task::AbortHandle>,
    /// The phone somebody left with, when this computer locked behind them.
    left_with: Option<String>,
    /// They are back since then, with that phone.
    back_with: Option<(String, Instant)>,
    /// The programs that others may start, as they look.
    pictures: HashMap<String, Arc<Vec<u8>>>,
    /// What the others know of all that.
    told: Vec<Ability>,
    /// What can be done with them.
    abilities: HashMap<String, Vec<view::Ability>>,
    calls_need: Option<String>,
    calls_need_at: Needs,
    /// Phones on which Bluetooth is off, as they say.
    no_bluetooth: HashSet<String>,
    carries: Carries,
    /// To be fetched once the phones have told what they have.
    photo_wanted: Option<Option<String>>,
    /// Asked for here: opened when they arrive. Device and file name.
    fetching: Vec<(String, String, Instant)>,
    /// Someone could be listening here, and watching from another device.
    volume_wanted: tokio::sync::watch::Sender<bool>,
    seek: Option<Seek>,
    /// Who asked for the page in front of the user.
    page_wanted_by: Option<String>,
    clipboard: Option<Clipboard>,
    /// How often something was copied, here or there. Only the latest counts.
    copies: Arc<AtomicU64>,
    /// The latest one, on its way here.
    coming: Option<tokio::task::AbortHandle>,
    pasted: Arc<Pasted>,
    /// The same for [`Hands`].
    lender: Arc<OnceLock<clipboard::Lender>>,
    hands: Hands,
    notifier: Option<Arc<Notifier>>,
    tray: Option<tray::Handle>,
    in_tray: Vec<status::Playing>,
    shown_in_tray: (Vec<String>, Vec<String>),
    ui: Option<ui::Handle>,
    last_view: View,
    ringing: bool,
}

const MAX_LINES: usize = 200;
/// Enough to get up and turn something on there. Later it would no longer be expected.
const PATIENCE_WITH_PHONE: Duration = Duration::from_secs(90);
const MAX_ALERTS: usize = 60;
/// At these a battery runs low, and is nearly empty.
const LOW: [u8; 2] = [15, 5];
const MAX_PHOTOS: usize = 24;
const MAX_TRANSFERS: usize = 40;
const MAX_ABILITIES: usize = 40;
/// Before the id of a program that others may start.
const START: &str = "start:";

pub fn run(headless: bool, hidden: bool) -> Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let (tx, rx) = unbounded_channel();

    if let Err(e) = rt.block_on(ipc::serve(tx.clone())) {
        if !headless && rt.block_on(ipc::request(&Request::Show)).is_ok() {
            return Ok(());
        }
        return Err(e);
    }

    let dir = data_dir();
    let settings = Settings::load(&dir);
    let news = tx.clone();
    let lender = Arc::new(OnceLock::<clipboard::Lender>::new());
    let l = lender.clone();
    let lend = Arc::new(move |text: &str| l.get().and_then(|l| l.lend(text)));
    let hands = Hands::new(rt.handle().clone(), lend, move |n| drop(news.send(Input::Hands(n))))?;
    let node = Node::start(
        NodeConfig {
            data_dir: dir.display().to_string(),
            download_dir: settings.download_dir.display().to_string(),
            name: settings.name.clone(),
            kind: own_kind(),
            os: if cfg!(windows) { "Windows" } else if cfg!(target_os = "macos") { "macOS" } else { "Linux" }.into(),
            port: std::env::var("WUNOO_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(0),
            discovery: std::env::var_os("WUNOO_NO_DISCOVERY").is_none(),
            on_battery: false,
            // Somebody has to be able to agree. More about it in `on_lens`.
            camera: !headless && has_camera(),
            microphone: false,
            along: true,
        },
        Arc::new(Sink(tx.clone(), hands.clone())),
    )?;
    node.set_away(settings.from_anywhere);

    let window = if headless { None } else { Some(ui::Window::new(tx.clone())?) };
    let mut app = App {
        tx: tx.clone(),
        peers: node.peers(),
        node: node.clone(),
        settings,
        chosen_phone: None,
        mpris: vec![],
        tabs: vec![],
        browser: None,
        art: HashMap::new(),
        there: HashMap::new(),
        chats: vec![],
        alerts: vec![],
        transfers: vec![],
        calls: vec![],
        paused_for_call: vec![],
        contacts: vec![],
        contact_query: 0,
        contact_reply: None,
        pairing: Pairing::default(),
        gives: None,
        screens: Screens::default(),
        display: Default::default(),
        camera: Camera::default(),
        microphones: Microphones::default(),
        along: Along::default(),
        reaching: Reaching::default(),
        radio: Default::default(),
        shelves: Shelves::default(),
        code_peer: None,
        toast: None,
        toast_seq: 0,
        leaving: HashMap::new(),
        sending: None,
        passing: HashMap::new(),
        passed: HashMap::new(),
        elsewhere: Elsewhere::new(tx.clone(), data_dir().join("covers")),
        recent: Recent::default(),
        near: tokio::sync::watch::Sender::new(vec![]),
        away: tokio::sync::watch::Sender::new(vec![]),
        lost_calls: vec![],
        replies: vec![],
        reply_count: 0,
        confirms: HashSet::new(),
        volume: None,
        volumes: HashMap::new(),
        battery: None,
        ask_news: HashSet::new(),
        listens: None,
        news: vec![],
        locked: Arc::default(),
        low: HashMap::new(),
        photos: HashMap::new(),
        look_at_photos: false,
        glance_at_photos: false,
        photos_coming: HashMap::new(),
        folder: None,
        previews: HashSet::new(),
        awake: None,
        session: None,
        guards: HashMap::new(),
        left_with: None,
        back_with: None,
        pictures: HashMap::new(),
        told: vec![],
        abilities: HashMap::new(),
        calls_need: None,
        calls_need_at: Needs::default(),
        no_bluetooth: HashSet::new(),
        carries: Carries::default(),
        photo_wanted: None,
        fetching: vec![],
        volume_wanted: tokio::sync::watch::Sender::new(false),
        seek: None,
        page_wanted_by: None,
        clipboard: None,
        copies: Arc::default(),
        coming: None,
        pasted: Pasted::new(node.clone(), settings::pasted_dir()),
        lender,
        hands,
        notifier: None,
        tray: None,
        in_tray: vec![],
        shown_in_tray: Default::default(),
        ui: window.as_ref().map(|w| w.handle()),
        last_view: View::default(),
        ringing: false,
    };
    if let Some(w) = &window {
        // With nothing paired it opens on a code that is ready to be scanned.
        if app.paired().next().is_none() {
            app.pairing = Pairing { link: Some(app.node.create_pair_link()), ..Default::default() };
        }
        // Whatever is sent to the window comes after its first picture, and that would be an empty page.
        let v = app.view();
        w.fill(v.clone());
        app.last_view = v;
    }
    let main = rt.spawn(app.run(rx, headless));
    match window {
        Some(w) => {
            w.run(hidden)?;
            let _ = tx.send(Input::Ui(Action::Quit));
            // Made inside, because a timeout needs the runtime from the start.
            let _ = rt.block_on(async { tokio::time::timeout(Duration::from_secs(2), main).await });
        }
        None => rt.block_on(main)?,
    }
    node.shutdown();
    let _ = std::fs::remove_file(crate::settings::socket_path());
    rt.shutdown_background();
    Ok(())
}

fn own_kind() -> DeviceKind {
    static KIND: std::sync::LazyLock<DeviceKind> = std::sync::LazyLock::new(|| {
        // For development: how the others see this one.
        match std::env::var("WUNOO_KIND").as_deref() {
            Ok("phone") => DeviceKind::Phone,
            Ok("tablet") => DeviceKind::Tablet,
            _ if power::has_battery() => DeviceKind::Laptop,
            _ => DeviceKind::Desktop,
        }
    });
    *KIND
}

fn kind_name(k: DeviceKind) -> &'static str {
    match k {
        DeviceKind::Phone => "phone",
        DeviceKind::Tablet => "tablet",
        DeviceKind::Laptop => "laptop",
        DeviceKind::Desktop => "desktop",
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

impl App {
    async fn run(mut self, mut rx: UnboundedReceiver<Input>, headless: bool) {
        match Clipboard::start(self.tx.clone()) {
            Ok(c) => {
                let _ = self.lender.set(c.lender());
                self.clipboard = Some(c);
            }
            Err(e) => tracing::warn!("clipboard sync is off: {e:#}"),
        }
        self.open_webcam();
        let tx = self.tx.clone();
        watch_cameras(move |found| drop(tx.send(Input::Lens(found))));
        self.look_at_radio();
        portal::look().await;
        // Windows and the Mac keep there what programs have written for themselves.
        let own = [cfg!(windows).then_some("AppData"), cfg!(target_os = "macos").then_some("Library")];
        let own = own.into_iter().flatten().filter_map(|n| Some(dirs::home_dir()?.join(n)));
        folders::never_search(shelves::dir().into_iter().chain(own));
        self.share();
        self.go_on_keeping_photos();
        tokio::task::spawn_blocking(volume::undo_silence);
        tokio::spawn(volume::usual_microphone());
        tokio::task::spawn_blocking(volume::usual_loudspeaker);
        match Notifier::start(self.tx.clone()).await {
            Ok(n) => self.notifier = Some(n),
            Err(e) => tracing::warn!("desktop notifications are off: {e:#}"),
        }
        if !headless {
            match tray::start(self.tx.clone()).await {
                Ok(t) => self.tray = Some(t),
                Err(e) => tracing::warn!("no status icon: {e:#}"),
            }
        }
        let tx = self.tx.clone();
        tokio::spawn(async move {
            loop {
                if let Err(e) = media::watch(tx.clone()).await {
                    tracing::warn!("media watch stopped: {e:#}");
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        });
        tokio::spawn(handsfree::stay_near(self.near.subscribe()));
        tokio::spawn(near::look_for(self.node.clone(), self.away.subscribe()));
        let node = self.node.clone();
        std::thread::spawn(move || {
            let tell = || {
                node.addresses_changed();
                true
            };
            if let Err(e) = lan::watch(tell) {
                tracing::warn!("nobody tells about a changed network: {e}");
            }
        });
        if let Some(ui) = self.ui.clone() {
            tokio::spawn(async move {
                if let Err(e) = sees::watch(|s| ui.set_sees(s)).await {
                    tracing::debug!("no word on how somebody sees best: {e:#}");
                }
            });
        }
        let tx = self.tx.clone();
        tokio::spawn(async move {
            // Without Bluetooth there is nothing to watch, but it may be plugged in later.
            loop {
                if let Err(e) = handsfree::watch(|| tx.send(Input::BluetoothNews).is_ok()).await {
                    tracing::debug!("not watching bluetooth: {e:#}");
                }
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        });
        self.look_at_programs();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            // Nobody may be at the screen yet.
            loop {
                if let Err(e) = session::watch(tx.clone()).await {
                    tracing::debug!("cannot be locked from elsewhere: {e:#}");
                }
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        });
        let tx = self.tx.clone();
        tokio::spawn(async move {
            loop {
                if let Err(e) = session::sleeps(tx.clone()).await {
                    tracing::debug!("no word before this computer sleeps: {e:#}");
                }
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        });
        let tx = self.tx.clone();
        tokio::spawn(async move {
            loop {
                if let Err(e) = power::watch(tx.clone()).await {
                    tracing::debug!("no word on the battery: {e:#}");
                }
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        });
        let (tx, mut wanted) = (self.tx.clone(), self.volume_wanted.subscribe());
        tokio::spawn(async move {
            // No sound system says when this changes without a library of its own.
            while wanted.wait_for(|w| *w).await.is_ok() {
                if let Some(v) = volume::get().await && tx.send(Input::Volume(v)).is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
        self.render(true);
        while let Some(input) = rx.recv().await {
            if matches!(input, Input::Ui(Action::Quit)) {
                break;
            }
            self.handle(input).await;
            // Bursts (transfer progress, media) become one redraw.
            while let Ok(more) = rx.try_recv() {
                if matches!(more, Input::Ui(Action::Quit)) {
                    return self.quit().await;
                }
                self.handle(more).await;
            }
            self.show_elsewhere().await;
            self.stay_near();
            self.look_for_lost();
            self.let_hear();
            self.still_asks();
            self.ask_next();
            self.stay_awake();
            self.look_who_leaves();
            self.look_beside();
            self.mind_the_radio();
            self.keep_shelves();
            self.render(false);
        }
        self.quit().await;
    }

    /// Whoever looks at this screen from elsewhere does not move the pointer here.
    fn stay_awake(&mut self) {
        if !self.is_seen() {
            self.awake = None;
        } else if self.awake.is_none() {
            let (screen, camera) = (self.screen_shown(), self.camera_shown());
            self.awake = Some(session::Awake::begin(if screen.is_empty() {
                say!("Its camera is lent to {}", camera.join(", "))
            } else {
                say!("Its screen is seen on {}", screen.join(", "))
            }));
        }
    }

    /// For calls, the phones that are around are kept within reach.
    fn stay_near(&self) {
        // What comes by Bluetooth is within reach.
        let here = phones(&self.peers).filter(|p| is_online(p) && !p.bluetooth);
        let names: Vec<_> = here.map(|p| p.name.clone()).collect();
        self.near.send_if_modified(|now| *now != names && { *now = names; true });
    }

    async fn show_elsewhere(&mut self) {
        let now: Vec<_> = self
            .peers
            .iter()
            .filter(|p| is_online(p))
            .map(|p| (p.id.as_str(), p.name.as_str(), self.there.get(&p.id).and_then(|v| best(v))))
            .collect();
        let playing: Vec<_> = now
            .iter()
            .filter_map(|(id, name, p)| {
                let p = &p.filter(|p| !p.player.title.is_empty())?.player;
                Some(status::Playing {
                    on: id.to_string(),
                    name: name.to_string(),
                    player: p.id.clone(),
                    title: p.title.clone(),
                    playing: p.playing,
                })
            })
            .collect();
        self.elsewhere.sync(&now).await;
        let shown = (self.screen_shown(), self.camera_shown());
        if let Some(t) = &self.tray
            && (self.in_tray != playing || self.shown_in_tray != shown)
        {
            self.in_tray = playing.clone();
            self.shown_in_tray = shown.clone();
            t.update(move |i| {
                i.playing = playing;
                i.shown = shown;
            })
            .await;
        }
        let wanted = !now.is_empty() && self.players().any(|p| p.player.playing);
        self.volume_wanted.send_if_modified(|w| std::mem::replace(w, wanted) != wanted);
    }

    /// Asks for a copy of a file or folder, and says what it is called.
    fn fetch(&mut self, on: &str, path: String) -> Result<String> {
        let name = path.rsplit('/').next().unwrap_or_default().to_string();
        self.send(on, Msg::FileWant { path })?;
        self.toast(say!("Getting {} from {}", name, self.name_of(on)));
        Ok(name)
    }

    /// All devices look for that among their files, each for itself, and answer as soon as they can.
    fn find_everywhere(&mut self, find: String) {
        self.previews.clear();
        let mut f = Folder { find, ..Default::default() };
        if f.find.is_empty() {
            f.entries = Some(vec![]);
        } else {
            f.waits = self.online().map(|p| p.id.clone()).collect();
            for on in &f.waits {
                self.node.send(on.clone(), Msg::FolderAsk { path: String::new(), find: f.find.clone() });
            }
            // So does this computer, and it answers like the others.
            if let Some(home) = dirs::home_dir() {
                f.looks_here = true;
                let (tx, peer, find) = (self.tx.clone(), self.node.id(), f.find.clone());
                tokio::task::spawn_blocking(move || {
                    let folders::Look { entries, more } = folders::look(&home, "", &find).unwrap_or_default();
                    let msg = Msg::Folder { path: String::new(), find, allowed: true, entries, more, error: None };
                    let _ = tx.send(Input::Node(Event::Message { peer, msg }));
                });
            }
        }
        self.folder = Some(f);
    }

    /// One of them has looked.
    fn found_there(&mut self, on: &str, allowed: bool, entries: Vec<Entry>, more: bool) {
        let here = on == self.node.id();
        let device = if here { say!("This computer") } else { self.name_of(on) };
        let lends = self.lends(on).is_some();
        let Some(f) = &mut self.folder else { return };
        f.looks_here &= !here;
        f.waits.retain(|w| w != on);
        f.closed.retain(|c| *c != device);
        if !allowed {
            f.closed.push(device.clone());
        }
        f.cut |= more;
        // Those that have nothing need not say so while others still look.
        if entries.is_empty() && f.entries.is_none() && (f.looks_here || !f.waits.is_empty()) {
            return;
        }
        let all = f.entries.get_or_insert_default();
        let mut seen: HashMap<String, _> =
            all.extract_if(.., |e| e.on == on).filter_map(|e| Some((e.name, e.preview?))).collect();
        all.extend(entries.into_iter().map(|e| FolderEntry {
            on: on.into(),
            device: device.clone(),
            here,
            lends,
            rank: (!folders::begins_so(&e.name, &f.find), std::cmp::Reverse(e.modified_ms)),
            folder: e.folder,
            detail: if e.folder { String::new() } else { size(e.size) },
            preview: seen.remove(&e.name),
            name: e.name,
        }));
        all.sort_by_key(|e| e.rank);
    }

    /// The other devices may look through the folder that was chosen for them.
    fn share(&self) {
        match self.settings.shared_folder.clone() {
            Some(root) => self.node.share(root, Arc::new(shelves::Keeps), self.settings.shared_changes),
            None => self.node.share_nothing(),
        }
    }

    async fn quit(&mut self) {
        self.stop_showing();
        self.no_longer_with();
        self.end_along();
        let _ = tokio::task::spawn_blocking(volume::usual_loudspeaker).await;
        self.clear_shelves().await;
        // A call goes on without this app, and so does the microphone.
        if self.calls.iter().any(|c| c.1.unmute) {
            volume::mute_microphone(false).await;
        }
        volume::usual_microphone().await;
        if let Some(ui) = &self.ui {
            ui.quit();
        }
    }

    // Helpers

    fn paired(&self) -> impl Iterator<Item = &Peer> {
        paired(&self.peers)
    }

    fn online(&self) -> impl Iterator<Item = &Peer> {
        self.peers.iter().filter(|p| is_online(p))
    }

    fn phone(&self) -> Option<&Peer> {
        phone(&self.peers, self.chosen_phone.as_deref())
    }

    /// The one with the call, if there is one.
    fn phone_to_talk(&self) -> Option<&Peer> {
        self.call().and_then(|c| self.peers.iter().find(|p| p.id == c.0)).or_else(|| self.phone())
    }

    fn to_phone(&self, msg: Msg) -> Result<()> {
        let id = self.phone().with_context(|| say!("Pair a phone first"))?.id.clone();
        self.send(&id, msg)
    }

    fn peer_named(&self, name: Option<&str>) -> Result<String> {
        named(&self.peers, name)
    }

    /// Or a tablet: something for fingers.
    fn is_phone(&self, id: &str) -> bool {
        self.peers.iter().any(|p| p.id == id && matches!(p.kind, DeviceKind::Phone | DeviceKind::Tablet))
    }

    fn name_of(&self, id: &str) -> String {
        self.peers.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_else(|| say!("the other device"))
    }

    fn send(&self, id: &str, msg: Msg) -> Result<()> {
        if self.node.send(id.into(), msg) { Ok(()) } else { bail!(say!("{} is not reachable right now", self.name_of(id))) }
    }

    // What, then where

    /// Sends if there is one place to send to, and asks if there are more.
    fn offer(&mut self, parcel: Parcel, to: Option<String>) -> Result<()> {
        if let Some(to) = to {
            return self.deliver(parcel, to);
        }
        let ids: Vec<String> = targets(&self.peers, &parcel).iter().map(|p| p.id.clone()).collect();
        match ids.as_slice() {
            [] => match self.paired().next() {
                Some(p) if self.paired().count() == 1 => bail!(say!("{} is not reachable right now", p.name)),
                Some(_) => bail!(say!("No other device is reachable right now")),
                None => bail!(say!("Pair a device first")),
            },
            [one] => self.deliver(parcel, one.clone()),
            // Without a window there is nobody to ask.
            _ if self.ui.is_none() => {
                let to = self.peer_named(None)?;
                self.deliver(parcel, to)
            }
            _ => {
                self.sending = Some(parcel);
                self.show();
                Ok(())
            }
        }
    }

    fn deliver(&mut self, parcel: Parcel, to: String) -> Result<()> {
        match parcel {
            Parcel::Files { paths } => {
                self.send_paths(to, paths)?;
            }
            Parcel::Page { url, title } => self.send_link(to, url, title),
            Parcel::Screen => {
                self.show_screen(to.clone(), false)?;
                self.cross(What::Screen, "", &to);
            }
            Parcel::Media { from: None, player } => self.give(to, player),
            Parcel::Media { from: Some(from), player } => {
                if !self.online().any(|p| p.id == to) {
                    bail!(say!("{} is not reachable right now", self.name_of(&to)));
                }
                self.send(&from, Msg::HandoffRequest { player })?;
                self.cross(What::Plays, &from, &to);
                self.passing.insert(from, (to, Instant::now()));
            }
        }
        Ok(())
    }

    /// Hands what `from` gave us to the device it is meant for. The two need not know
    /// each other.
    fn pass_on(&mut self, from: String, to: String, item: Handoff) {
        let (id, title) = (item.id.clone(), item.title.clone());
        if self.node.send(to.clone(), Msg::Handoff { item }) {
            self.passed.insert(id, (from, to, title));
        } else {
            let detail = say!("{} is not reachable right now", self.name_of(&to));
            self.toast(detail.clone());
            self.node.send(from, Msg::HandoffResult { id, ok: false, detail });
        }
    }

    /// Shows that something leaves one device for another. No name is this computer.
    fn cross(&self, what: What, from: &str, to: &str) {
        self.show_crossing(what, from, to, false);
    }

    /// Nothing came of it: what went `from` one device `to` another comes back.
    fn cross_back(&self, from: &str, to: &str) {
        self.show_crossing(What::Plays, to, from, true);
    }

    fn show_crossing(&self, what: What, from: &str, to: &str, back: bool) {
        if let Some(ui) = &self.ui {
            ui.cross(Crossing { what, from: from.into(), to: to.into(), back });
        }
    }

    /// Something was copied, here or on another device. Nobody pastes what was copied before, and
    /// on a slow link it would be in the way for a long time.
    fn copied_anew(&mut self) -> u64 {
        if let Some(c) = self.coming.take().filter(|c| !c.is_finished()) {
            tracing::debug!("nobody waits any more for what was copied before");
            c.abort();
        }
        self.node.copied_else();
        self.copies.fetch_add(1, Relaxed) + 1
    }

    /// Whoever pastes it on another device gets it then.
    fn copied_picture(&mut self, size: (u32, u32), dots: Vec<u8>) {
        let n = self.copied_anew();
        if !self.settings.sync_clipboard || self.online().next().is_none() {
            return;
        }
        let (node, latest) = (self.node.clone(), self.copies.clone());
        tokio::task::spawn_blocking(move || match copies::pack(size, dots) {
            // Something else was copied while this was packed.
            Ok(_) if latest.load(Relaxed) != n => {}
            Ok(p) => drop(node.copy(p.kind.into(), p.size.0, p.size.1, p.bytes, p.glimpse)),
            Err(e) => tracing::warn!("a copied picture stays here: {e:#}"),
        });
    }

    /// Other computers read them from here once somebody pastes them there. Phones can only make
    /// something of a picture.
    fn copied_files(&mut self, files: Vec<PathBuf>) {
        let n = self.copied_anew();
        // All of what is on another device would come here for it, and go on from here.
        let elsewhere = shelves::dir().is_ok_and(|d| files.iter().any(|f| f.starts_with(&d)));
        if elsewhere || !self.settings.sync_clipboard || self.online().next().is_none() {
            return;
        }
        let (node, latest) = (self.node.clone(), self.copies.clone());
        tokio::task::spawn_blocking(move || {
            let (Some(id), [file, others @ ..]) = (node.copy_files(&files), &files[..]) else { return };
            if latest.load(Relaxed) != n {
                node.copied_else();
            }
            if !others.is_empty() {
                return;
            }
            match copies::pack_file(file) {
                Ok(_) if latest.load(Relaxed) != n => {}
                Ok(Some(p)) => drop(node.copy_from(p.kind.into(), p.size.0, p.size.1, p.bytes, p.glimpse, id)),
                Ok(None) => {}
                Err(e) => tracing::debug!("the picture in a copied file cannot be seen: {e:#}"),
            }
        });
    }

    /// File managers here can paste them from now on, and until something else is copied.
    fn copied_there(&mut self, peer: String, id: String) {
        if !self.settings.sync_clipboard || self.clipboard.is_none() {
            return;
        }
        self.copied_anew();
        let there = There { device: self.name_of(&peer), peer, id };
        if let Some(c) = &self.clipboard {
            c.set_files(self.pasted.promise(there));
        }
    }

    /// Programs here want to have it at once when they paste, so it comes over now.
    fn fetch_copied(&mut self, peer: String, name: Vec<u8>) {
        if !self.settings.sync_clipboard || self.clipboard.is_none() {
            return;
        }
        let (n, node, tx) = (self.copied_anew(), self.node.clone(), self.tx.clone());
        let coming = tokio::spawn(async move {
            let p = node.fetch_copied(&peer, &name).await;
            let p = tokio::task::spawn_blocking(move || p.and_then(copies::as_png)).await;
            match p.map_err(Into::into).flatten() {
                Ok(png) => drop(tx.send(Input::CopiedThere(n, png))),
                Err(e) => tracing::warn!("a picture that was copied elsewhere did not come: {e:#}"),
            }
        });
        self.coming = Some(coming.abort_handle());
    }

    fn toast(&mut self, text: impl Into<String>) {
        self.toast_seq += 1;
        let (seq, tx) = (self.toast_seq, self.tx.clone());
        self.toast = Some((seq, text.into()));
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(6)).await;
            let _ = tx.send(Input::ToastExpired(seq));
        });
    }

    fn popup(&self, p: Popup) {
        if let Some(n) = self.notifier.clone() {
            tokio::spawn(async move {
                if let Err(e) = n.show(p).await {
                    tracing::warn!("cannot show notification: {e:#}");
                }
            });
        }
    }

    fn close_popup(&self, tag: String) {
        if let Some(n) = self.notifier.clone() {
            tokio::spawn(async move { n.close(&tag).await });
        }
    }

    /// Into a file, and to be pasted.
    fn keep(&mut self, s: Still) {
        if let Some(c) = &self.clipboard {
            c.set_dots(s.size, s.dots.clone());
        }
        let (tx, ui, dir) = (self.tx.clone(), self.ui.clone(), self.settings.download_dir.clone());
        tokio::task::spawn_blocking(move || match (s.write(&dir, &ui::moment(" ", ".")), ui) {
            (Ok(path), Some(ui)) => ui.kept(s, path.display().to_string()),
            (Ok(_), None) => {}
            (Err(e), _) => {
                let _ = tx.send(Input::Say(say!("The picture could not be kept: {}", format!("{:#}", e))));
            }
        });
    }

    /// For those that asked, and only for as long as somebody does.
    fn listen_for_news(&mut self) {
        let wanted = self.settings.tell_news && !self.ask_news.is_empty();
        if wanted && self.listens.is_none() {
            let (tx, locked) = (self.tx.clone(), self.locked.clone());
            let t = tokio::spawn(async move {
                loop {
                    if let Err(e) = news::listen(tx.clone(), locked.clone()).await {
                        tracing::info!("cannot tell others what comes in here: {e:#}");
                    }
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
            });
            self.listens = Some(t.abort_handle());
        } else if !wanted && let Some(t) = self.listens.take() {
            t.abort();
            self.on_news(news::News::Back);
        }
    }

    fn on_news(&mut self, n: news::News) {
        match n {
            news::News::Posted(n) => {
                let to: HashSet<String> = self.online().map(|p| p.id.clone()).filter(|p| self.ask_news.contains(p)).collect();
                for p in &to {
                    self.node.send(p.clone(), Msg::NotificationPosted { n: n.clone() });
                }
                self.news.retain(|(o, _)| o.key != n.key);
                self.news.truncate(MAX_ALERTS);
                self.news.insert(0, (n, to));
            }
            news::News::Gone(key) => {
                self.news.retain(|(n, _)| n.key != key);
                self.untell(&key);
            }
            news::News::Back => {
                for (n, _) in std::mem::take(&mut self.news) {
                    self.untell(&n.key);
                }
            }
        }
    }

    fn untell(&self, key: &str) {
        for p in &self.ask_news {
            self.node.send(p.clone(), Msg::NotificationRemoved { key: key.into() });
        }
    }

    /// The phone in the other room says nothing before it goes off.
    fn look_at_batteries(&mut self) {
        let mut low = std::mem::take(&mut self.low);
        for p in self.online() {
            let Some(b) = p.battery else { continue };
            let tag = format!("battery:{}", p.id);
            if p.charging || b > LOW[0] + 5 {
                if low.remove(&p.id).is_some() {
                    self.close_popup(tag);
                }
                continue;
            }
            // Once for each step, however often it comes and goes.
            let Some(&step) = LOW.iter().rev().find(|l| b <= **l).filter(|l| low.get(&p.id).is_none_or(|said| *l < said)) else { continue };
            low.insert(p.id.clone(), step);
            if self.settings.low_batteries {
                let urgent = step == LOW[1];
                let body = if urgent { say!("It turns off soon if nobody plugs it in") } else { say!("Time to charge it") };
                self.popup(Popup { tag, title: say!("{} is at {}%", p.name, b), body, urgent, ..Default::default() });
            }
        }
        self.low = low;
    }

    /// Tabs replace the browser's MPRIS entry, which knows neither URL nor site.
    fn players(&self) -> impl Iterator<Item = &LocalPlayer> {
        let hide = !self.tabs.is_empty();
        self.tabs.iter().chain(self.mpris.iter().filter(move |p| !(hide && media::is_browser(&p.player.id))))
    }

    /// The one people mean comes first.
    fn ordered(&self) -> Vec<&LocalPlayer> {
        let mut v: Vec<_> = self.players().collect();
        v.sort_by_key(|p| self.recent.rank(HERE, &p.player.id, p.player.playing));
        v
    }

    fn find_player(&self, id: Option<&str>) -> Option<&LocalPlayer> {
        match id {
            Some(id) => self.players().find(|p| p.player.id == id),
            None => self.ordered().into_iter().next(),
        }
    }

    /// `player` on another device or on this one, or what plays there instead.
    fn plays_on(&self, device: Option<&str>, player: Option<&str>) -> Option<&LocalPlayer> {
        match device {
            None => self.find_player(player),
            Some(d) => self.there.get(d).and_then(|v| v.iter().find(|p| Some(p.player.id.as_str()) == player).or(best(v))),
        }
    }

    /// Nobody has to say any more where something goes on that has ended.
    fn still_asks(&mut self) {
        if let Some(Parcel::Media { from, player }) = &self.sending
            && self.plays_on(from.as_deref(), player.as_deref()).is_none()
        {
            self.sending = None;
        }
    }

    /// The one that plays, on whichever device, else the one heard last. As (device, player);
    /// this computer is `None`.
    fn meant(&self) -> Option<(Option<String>, String)> {
        let here = self
            .find_player(None)
            .map(|p| (self.recent.rank(HERE, &p.player.id, p.player.playing), (None, p.player.id.clone())));
        let there = self.there.iter().filter_map(|(on, v)| {
            let p = best(v)?;
            Some((self.recent.rank(on, &p.player.id, p.player.playing), (Some(on.clone()), p.player.id.clone())))
        });
        here.into_iter().chain(there).min_by(|a, b| a.0.cmp(&b.0)).map(|(_, v)| v)
    }

    fn control(&self, id: &str, action: MediaAction) {
        if let Some(tab) = id.strip_prefix(ID_PREFIX) {
            let (name, pos) = match action {
                MediaAction::PlayPause => ("play_pause", None),
                MediaAction::Play => ("play", None),
                MediaAction::Pause => ("pause", None),
                MediaAction::Next => ("next", None),
                MediaAction::Previous => ("previous", None),
                MediaAction::Seek { position_ms } => ("seek", Some(position_ms as f64 / 1000.0)),
            };
            self.to_browser(json!({ "type": "command", "id": tab, "action": name, "position": pos }));
            return;
        }
        let id = id.to_string();
        tokio::spawn(async move {
            if let Err(e) = media::command(id, action).await {
                tracing::warn!("media control failed: {e:#}");
            }
        });
    }

    fn to_browser(&self, v: Value) -> bool {
        self.browser.as_ref().is_some_and(|b| b.send(v).is_ok())
    }

    // Inputs

    async fn handle(&mut self, input: Input) {
        match input {
            Input::Node(e) => self.on_node(e).await,
            Input::Talking { peer, here, error } if self.carries.gives(&peer) => self.given(&peer, here, error),
            Input::Talking { peer, here, error } => {
                let failed = error.is_some();
                if let Some(e) = error {
                    // Whoever asked may be holding the phone.
                    self.node.send(peer.clone(), Msg::Problem { text: e.clone() });
                    self.toast(e);
                }
                let silent = here && !failed && !volume::microphone_on().await;
                match self.calls.iter_mut().find(|c| c.0 == peer) {
                    Some((_, c)) => {
                        c.moving = false;
                        c.at = None;
                        // It was off already: show it, and leave it to the user.
                        c.muted |= silent;
                        c.here = if failed { c.here } else { here };
                        c.held.take_if(|_| here && !failed);
                        let here = c.here;
                        if here && !failed && c.ringing && !c.app.is_empty() {
                            self.node.send(peer.clone(), Msg::CallAnswer);
                        }
                        self.node.broadcast(Msg::CallSound { phone: peer, here, at: String::new() });
                    }
                    // It ended on the way here.
                    None if here && !failed => {
                        let name = self.name_of(&peer);
                        tokio::spawn(async move { handsfree::talk(&name, false).await.ok() });
                    }
                    None => {}
                }
            }
            Input::ReplyDue(n) => {
                if let Some(i) = self.replies.iter().position(|r| r.n == n) {
                    self.reply_lost(i);
                }
            }
            Input::ScreenBegun(id) => self.screen_begun(&id),
            Input::Display(turn, n) => self.on_display(turn, n),
            Input::ScreenGone(id) => self.screen_gone(&id),
            Input::ScreenOver(id) => self.screen_over(&id),
            Input::ScreenAway(id, away) => self.screen_away_now(&id, away),
            Input::ScreenAllowed(id, given) => self.screen_allowed(&id, given),
            Input::Lens(found) => self.on_lens(found),
            Input::LensOpen(id, lens) => self.lens_open(&id, lens),
            Input::ScreenDue(id) => self.screen_due(&id),
            Input::NoSound(id, why) => self.no_sound(&id, why),
            Input::Keep(s) => self.keep(s),
            Input::Hands(n) => self.on_hands(n),
            Input::Reach(n) => self.on_reach(n),
            Input::Radio(n) => self.on_radio(n),
            Input::VisitDue(id) => self.visit_due(&id),
            Input::VisitSilent(id) => self.visit_silent(&id),
            Input::Shelves(n) => self.on_shelves(n),
            Input::Session(s) => {
                if s.locked {
                    self.call_back();
                } else if self.session.is_some_and(|old| old.locked) {
                    self.back_with = self.left_with.take().map(|phone| (phone, Instant::now()));
                    self.offer_back();
                }
                self.session = Some(s);
                self.locked.store(s.locked, Relaxed);
                self.tell_offered();
            }
            Input::Pictures(all) => {
                self.pictures = all;
                self.tell_offered();
            }
            Input::Camera(n) => self.on_camera(n),
            Input::Carry(id, n) => self.on_carry(id, n),
            Input::Ways(phones) => self.tell_ways(phones),
            Input::Microphone(of, n) => self.on_microphone(of, n),
            Input::Along(n) => self.on_along(n),
            Input::Say(text) => self.toast(text),
            Input::Gives => self.look_who_takes(),
            Input::BluetoothNews => {
                self.keep_sound_on_phones();
                self.look_for_ways();
                for (peer, c) in self.calls.iter().filter(|c| (c.1.here || c.1.at.is_some()) && !c.1.moving && !self.carries.takes(&c.0)) {
                    let (tx, peer, name) = (self.tx.clone(), peer.clone(), c.device.clone());
                    tokio::spawn(async move {
                        if handsfree::is_gone(&name).await {
                            let _ = tx.send(Input::SoundGone(peer));
                        }
                    });
                }
            }
            Input::SoundGone(peer) => self.sound_gone(&peer),
            Input::CallOver(peer) => {
                if self.lost_calls.contains(&peer) && self.online().any(|p| p.id == peer) {
                    self.end_call(&peer);
                }
            }
            Input::CallsNeed { need, at } => (self.calls_need, self.calls_need_at) = (need, at),
            Input::Volume(v) => {
                if self.volume.replace(v) != Some(v) {
                    self.node.broadcast(Msg::Volume { percent: v });
                }
            }
            Input::News(n) => self.on_news(n),
            Input::Leaves(phone, what) => self.on_leaves(phone, what),
            Input::Battery((percent, charging)) => {
                self.battery = Some((percent, charging));
                self.node.broadcast(Msg::Battery { percent, charging });
            }
            Input::LocalMedia(p) => {
                self.mpris = p;
                self.media_changed();
            }
            Input::Art { url, bytes } => {
                if self.art.len() > 100 {
                    self.art.clear();
                }
                self.art.insert(url, bytes);
                self.media_changed();
            }
            Input::BrowserUp(b) => {
                self.browser = Some(b);
                self.tell_browser_devices();
            }
            Input::BrowserDown(b) => {
                if self.browser.as_ref().is_some_and(|x| x.same_channel(&b)) {
                    self.browser = None;
                    self.tabs.clear();
                    self.media_changed();
                }
            }
            Input::Browser(m) => self.on_browser(m),
            Input::CopiedPicture(size, dots) => self.copied_picture(size, dots),
            Input::CopiedFiles(files) => self.copied_files(files),
            Input::CopiedHere => drop(self.copied_anew()),
            Input::CopiedThere(n, png) => {
                if n == self.copies.load(Relaxed) && let Some(c) = &self.clipboard {
                    c.set_picture(png);
                }
            }
            Input::Clipboard(text) => {
                self.copied_anew();
                if self.settings.sync_clipboard {
                    self.node.broadcast(Msg::Clipboard { text });
                }
            }
            Input::PopupAction { tag, action } => self.on_popup(tag, action).await,
            Input::PopupDismissed { tag } => {
                if let Some((peer, key)) = tag.strip_prefix("n:").and_then(|t| t.split_once('|')) {
                    self.node.send(peer.into(), Msg::NotificationDismiss { key: key.into() });
                }
            }
            Input::Ui(a) => {
                if let Err(e) = self.act(a).await {
                    self.toast(format!("{e:#}"));
                }
            }
            Input::Request(q, reply) => self.on_request(q, reply).await,
            Input::HandoffReady { peer, player, item } => self.on_handoff_ready(peer, player, item),
            Input::ToastExpired(seq) => {
                if self.toast.as_ref().is_some_and(|t| t.0 == seq) {
                    self.toast = None;
                }
            }
            Input::BrowserSilent => {
                if let Some(peer) = self.page_wanted_by.take() {
                    self.node.send(peer, Msg::Problem { text: say!("Nothing is open on {} to continue", self.settings.name) });
                }
            }
        }
    }

    async fn on_node(&mut self, e: Event) {
        match e {
            Event::Peers { peers } => {
                self.peers = peers;
                if let Some(t) = &self.tray {
                    let on = self.online().map(|p| (p.id.clone(), p.name.clone(), p.battery)).collect();
                    t.update(move |i| i.devices = on).await;
                }
                self.tell_browser_devices();
                self.look_at_batteries();
                // One that was removed has nothing to ask any more.
                let ours: HashSet<String> = self.paired().map(|p| p.id.clone()).collect();
                self.ask_news.retain(|p| ours.contains(p));
                self.keep_only_photos_of(&ours);
                self.listen_for_news();
                // A program may wait for one that is back.
                self.ask_camera();
                self.look_at_microphones();
            }
            // It is read where it is shown.
            Event::Door { .. } => {}
            Event::Joined { name, through, .. } => self.toast(say!("{} joined your devices, through {}", name, through)),
            Event::Connected { peer } => {
                // It may be another network than before.
                self.look_at_radio();
                self.say_how_bluetooth_knows_me(peer.clone());
                self.say_if_photos_are_kept(&peer);
                if let Some(percent) = self.volume {
                    self.node.send(peer.clone(), Msg::Volume { percent });
                }
                if let Some((percent, charging)) = self.battery {
                    self.node.send(peer.clone(), Msg::Battery { percent, charging });
                }
                let far = self.node.peers().iter().any(|p| p.id == peer && p.outside);
                if self.look_at_photos || (self.glance_at_photos && !far) {
                    self.node.send(peer.clone(), Msg::PhotosAsk);
                }
                // It may have changed, or its answer got lost.
                if let Some(f) = self.folder.as_mut().filter(|f| f.on == peer || (f.on.is_empty() && !f.find.is_empty())) {
                    self.node.send(peer.clone(), Msg::FolderAsk { path: f.path.clone(), find: f.find.clone() });
                    for (_, path, _) in self.previews.iter().filter_map(|k| f.place(k)).filter(|p| p.0 == peer) {
                        self.node.send(peer.clone(), Msg::PreviewAsk { path });
                    }
                    if f.on.is_empty() && !f.waits.contains(&peer) {
                        f.waits.push(peer.clone());
                    }
                }
                for (phone, _) in self.calls.iter().filter(|c| (c.1.here || c.1.at.is_some()) && !self.carries.takes(&c.0)) {
                    let at = self.carries.guest(phone).unwrap_or_default();
                    self.node.send(peer.clone(), Msg::CallSound { phone: phone.clone(), here: true, at });
                }
                self.ways_for(&peer);
                // A phone shows that there is something to get.
                if let Some(files) = self.node.copied_last().filter(|_| self.settings.sync_clipboard) {
                    self.node.send(peer.clone(), files);
                }
                self.node.send(peer.clone(), Msg::Media { players: self.shared_players() });
                self.node.send(peer.clone(), Msg::Abilities { list: self.offered() });
                self.shelf_back(&peer);
                self.ask_again(&peer);
                if self.lost_calls.contains(&peer) {
                    // It says at once if the call still goes on.
                    let tx = self.tx.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_secs(3)).await;
                        let _ = tx.send(Input::CallOver(peer));
                    });
                }
            }
            Event::Disconnected { peer } => {
                self.hands.gone();
                self.there.remove(&peer);
                self.volumes.remove(&peer);
                self.abilities.remove(&peer);
                self.photos.remove(&peer);
                self.passing.remove(&peer);
                self.no_bluetooth.remove(&peer);
                self.carries.lost(&peer);
                self.screens_lost(&peer);
                self.visits_lost(&peer);
                self.shelf_lost(&peer);
                while let Some(i) = self.replies.iter().position(|r| r.peer == peer) {
                    self.reply_lost(i);
                }
                let talking = self.calls.iter().any(|c| c.0 == peer && (c.1.here || c.1.at.is_some()));
                if talking && self.paired().any(|p| p.id == peer) {
                    self.lost_calls.push(peer);
                } else {
                    self.end_call(&peer);
                }
            }
            Event::PairCode { peer, name, code } => {
                self.code_peer = Some(peer);
                self.pairing.error = None;
                self.pairing.waiting = false;
                self.pairing.code_name = name.clone();
                self.pairing.code = Some(code.clone());
                self.popup(Popup {
                    tag: "pair".into(),
                    title: say!("{} wants to pair", name),
                    body: say!("Check that it shows {}", code),
                    actions: vec![("default".into(), say!("Open"))],
                    urgent: true,
                    ..Default::default()
                });
                self.show();
            }
            Event::PairFinished { ok, name, reason, peer } => {
                self.close_popup("pair".into());
                self.code_peer = None;
                self.pairing.code = None;
                self.pairing.waiting = false;
                if ok {
                    self.pairing = Pairing::default();
                    self.chosen_phone = Some(peer);
                    self.toast(say!("Paired with {}", name));
                } else {
                    self.pairing.error = Some(reason);
                }
            }
            Event::Transfer { update } => self.on_transfer(update),
            Event::Message { peer, msg } => self.on_message(peer, msg).await,
        }
    }

    async fn on_message(&mut self, peer: String, msg: Msg) {
        match msg {
            Msg::Clipboard { text } => {
                if self.settings.sync_clipboard && let Some(c) = &self.clipboard {
                    c.set(text);
                    self.copied_anew();
                }
            }
            Msg::CopiedFiles { id, earlier: false, .. } => self.copied_there(peer, id),
            Msg::CopiedFiles { .. } => {}
            // The file itself can be pasted here, see above.
            Msg::Copied { of, .. } if !of.is_empty() => {}
            Msg::Copied { name, .. } => self.fetch_copied(peer, name),
            Msg::Media { players } => {
                let at = Instant::now();
                self.recent.update(&peer, players.iter().map(|p| (p.id.as_str(), p.playing)), at);
                let v = players.into_iter().map(|player| LocalPlayer { player, art_url: None, at });
                self.there.insert(peer, v.collect());
                self.offer_back();
            }
            Msg::MediaCommand { player, action } => self.control(&player, action),
            Msg::Abilities { list } => {
                // This computer has no way to ask who is in front of it.
                let list = list.into_iter().filter(|a| !a.prove).take(MAX_ABILITIES).map(|a| view::Ability {
                    // It says that in its own language.
                    name: match a.id.as_str() {
                        "unlock" => say!("Unlock"),
                        "lock" => say!("Lock"),
                        "sleep" => say!("Sleep"),
                        "off" => say!("Turn off"),
                        "light" => say!("Light"),
                        _ => a.name,
                    },
                    id: a.id,
                    sign: a.sign,
                    on: a.on,
                    sure: a.sure,
                    picture: (!a.picture.is_empty()).then(|| Arc::new(a.picture)),
                });
                self.abilities.insert(peer, list.collect());
            }
            Msg::Do { id } => self.do_here(peer, id),
            Msg::Volume { percent } => {
                self.volumes.insert(peer, percent.min(100));
            }
            Msg::FolderAsk { path, find } => {
                let shared = self.settings.shared_folder.clone();
                let (node, allowed) = (self.node.clone(), shared.is_some());
                tokio::task::spawn_blocking(move || {
                    let list = shared.map(|root| folders::look(&root, &path, &find)).transpose();
                    let (look, error) = match list {
                        Ok(l) => (l.unwrap_or_default(), None),
                        Err(e) => (Default::default(), Some(capital(&format!("{e:#}")))),
                    };
                    let folders::Look { entries, more } = look;
                    node.send(peer, Msg::Folder { path, find, allowed, entries, more, error });
                });
            }
            Msg::FileWant { path } => {
                let (root, node) = (self.settings.shared_folder.clone(), self.node.clone());
                tokio::task::spawn_blocking(move || {
                    let picked = node.pick_copied(&path).or_else(|| Some(folders::pick(&root?, &path)));
                    let Some(picked) = picked else { return };
                    let sent = picked.and_then(|f| Ok(node.send_files(peer.clone(), f)?));
                    if let Err(e) = sent {
                        node.send(peer, Msg::Problem { text: capital(&format!("{e:#}")) });
                    }
                });
            }
            Msg::Folder { path, find, allowed, entries, more, error } => {
                if self.folder.as_ref().is_some_and(|f| f.on.is_empty() && !find.is_empty() && f.find == find) {
                    return self.found_there(&peer, allowed, entries, more);
                }
                let phone = self.is_phone(&peer);
                // Only the answer to the last question counts.
                let Some(f) = self.folder.as_mut().filter(|f| f.on == peer && f.path == path && f.find == find) else { return };
                f.problem = match (allowed, phone) {
                    (true, _) => error,
                    (false, true) => Some(say!("Allow \"All files\" in Wunoo's settings on {} first", f.device)),
                    (false, false) => Some(say!("Choose a folder to share in Wunoo's settings on {} first", f.device)),
                };
                let before = f.entries.take().unwrap_or_default();
                let mut seen: HashMap<String, _> =
                    before.into_iter().filter_map(|e| Some((e.name, e.preview?))).collect();
                let mut row = |e: Entry| FolderEntry {
                    preview: seen.remove(&e.name),
                    detail: if e.folder { String::new() } else { size(e.size) },
                    folder: e.folder,
                    name: e.name,
                    ..Default::default()
                };
                f.cut = more;
                f.entries = Some(entries.into_iter().map(&mut row).collect());
            }
            Msg::PreviewAsk { path } => {
                let Some(root) = self.settings.shared_folder.clone() else { return };
                let node = self.node.clone();
                tokio::spawn(async move {
                    let image = preview_in_turn(root, path.clone()).await;
                    node.send(peer, Msg::Preview { path, image });
                });
            }
            Msg::Preview { path, image } => {
                let Some(f) = self.folder.as_mut() else { return };
                let is_it = |k: &&String| f.place(k).is_some_and(|p| p.0 == peer && p.1 == path);
                let Some(key) = self.previews.iter().find(is_it).cloned() else { return };
                self.previews.remove(&key);
                if let Some(e) = f.entries.iter_mut().flatten().find(|e| e.key() == key) {
                    // An empty one stays, so that nobody asks again.
                    e.preview = Some(Arc::new(image));
                }
            }
            Msg::PhotosKept { on } => self.keep_photos(peer, on),
            Msg::Photos { allowed, photos } => {
                let device = self.name_of(&peer);
                let list = photos.into_iter().take(MAX_PHOTOS).map(|p| Photo {
                    on: peer.clone(),
                    device: device.clone(),
                    id: p.id,
                    name: p.name,
                    taken_ms: p.taken_ms,
                    thumb: Arc::new(p.thumb),
                });
                let list = list.collect();
                self.photos.insert(peer, allowed.then_some(list));
                if let Some(name) = self.photo_wanted.take()
                    && let Err(e) = self.get_photo(name).await
                {
                    self.toast(format!("{e:#}"));
                }
            }
            Msg::SetVolume { percent } => {
                self.volume = Some(percent.min(100));
                tokio::spawn(volume::set(percent));
            }
            Msg::Handoff { item } => self.receive_handoff(peer, item),
            Msg::HandoffRequest { player } => self.give(peer, player),
            Msg::HandoffResult { id, ok, detail } if self.passed.get(&id).is_some_and(|p| p.1 == peer) => {
                let (from, _, title) = self.passed.remove(&id).unwrap();
                let name = self.name_of(&peer);
                self.toast(match (ok, detail.is_empty(), title.is_empty()) {
                    (true, _, false) => say!("Continuing {} on {}", title, name),
                    (true, ..) => say!("Continuing on {}", name),
                    (false, true, _) => say!("{} could not open it", name),
                    (false, false, _) => detail.clone(),
                });
                if !ok {
                    self.cross_back(&from, &peer);
                }
                // Lets the first device pause.
                self.node.send(from, Msg::HandoffResult { id, ok, detail });
            }
            Msg::HandoffResult { id, ok, detail } => {
                let Some(player) = self.leaving.remove(&id) else { return };
                if ok {
                    if let Some(p) = player {
                        self.control(&p, MediaAction::Pause);
                    }
                    if !detail.is_empty() {
                        self.toast(detail);
                    }
                } else {
                    let name = self.name_of(&peer);
                    self.toast(if detail.is_empty() { say!("{} could not open it", name) } else { detail });
                    self.cross_back("", &peer);
                }
            }
            Msg::NotificationPosted { n } => self.on_notification(peer, n),
            Msg::NewsAsk { on } => {
                if on {
                    for (n, heard) in &mut self.news {
                        // What came while it was away is new to it.
                        let silent = n.silent || !heard.insert(peer.clone());
                        self.node.send(peer.clone(), Msg::NotificationPosted { n: Notification { silent, ..n.clone() } });
                    }
                    self.ask_news.insert(peer);
                } else {
                    self.ask_news.remove(&peer);
                }
                self.listen_for_news();
            }
            Msg::NotificationDismiss { key } => {
                if self.news.iter().any(|(n, _)| n.key == key) {
                    tokio::spawn(async move {
                        if let Err(e) = news::close(key).await {
                            tracing::debug!("cannot take a notification away here: {e:#}");
                        }
                    });
                }
            }
            Msg::NotificationRemoved { key } => {
                self.close_popup(format!("n:{peer}|{key}"));
                self.alerts.retain(|(p, n)| !(*p == peer && n.key == key));
            }
            Msg::Call { phase, number, name, photo, talking_ms, app } => {
                let named = !name.is_empty();
                let who = [name, number.clone()].into_iter().find(|s| !s.is_empty());
                let call = Call {
                    ringing: phase == CallPhase::Ringing,
                    who: who.unwrap_or_else(unknown),
                    device: self.name_of(&peer),
                    app,
                    number: if named { number } else { String::new() },
                    photo: photo.map(Arc::new),
                    since: talking_ms.and_then(|ms| Instant::now().checked_sub(Duration::from_millis(ms))),
                    ..Default::default()
                };
                self.on_call(peer, phase, call)
            }
            Msg::CallTalk { here } => self.talk(&peer, here),
            // Another computer took it over; the phone has already moved the sound.
            Msg::CallSound { phone, here: false, .. } => {
                if let Some((_, c)) = self.calls.iter_mut().find(|c| c.0 == phone) {
                    c.held.take_if(|h| h.0 == peer);
                }
            }
            Msg::CallSound { phone, here: true, at } => {
                let who = self.name_of(if at.is_empty() { &peer } else { &at });
                if at != self.node.id() && let Some((_, c)) = self.calls.iter_mut().find(|c| c.0 == phone) {
                    c.held = Some((peer, who));
                }
                if at != self.node.id() && self.calls.iter().any(|c| c.0 == phone && c.1.here) {
                    self.talk(&phone, false);
                }
            }
            Msg::CallWays { phones } => self.carries.know(peer, phones),
            Msg::CallCarry { id, phone } => self.carry(peer, id, phone),
            Msg::CallGuestMay { id, may } => self.on_guest_may(&peer, &id, may),
            Msg::CallCarried { id, on } => self.on_carried(&peer, &id, on),
            Msg::CallCarryEnd { id, why } => self.on_carry_end(&peer, &id, why),
            Msg::CallOffer { phone } => self.on_call_offer(&peer, &phone),
            Msg::Bluetooth { on } => self.on_bluetooth(&peer, on),
            Msg::ContactsResult { id, contacts } if id == self.contact_query => {
                self.contacts = contacts
                    .into_iter()
                    .map(|c| ContactRow { name: c.name, number: c.number, label: c.label, photo: c.photo.map(Arc::new) })
                    .collect();
                if let Some(r) = self.contact_reply.take() {
                    let _ = r.send(Ok(serde_json::to_value(&self.contacts).unwrap()));
                }
            }
            Msg::Ring { on } => self.ring_here(peer, on),
            Msg::ReplyDone { key, text, ok } => {
                self.confirms.insert(peer.clone());
                match self.replies.iter().position(|r| r.peer == peer && r.key == key && r.text == text) {
                    Some(i) if ok => {
                        self.replies.remove(i);
                    }
                    Some(i) => self.not_sent(i),
                    // Taken for lost already.
                    None => {}
                }
            }
            Msg::Problem { text } => {
                // Something was to come from there, and does not.
                let to = self.passing.remove(&peer).map(|p| p.0).unwrap_or_default();
                self.cross_back(&peer, &to);
                self.toast(text);
            }
            Msg::ScreenAsk { id, hevc, pointer, width, height, .. } => self.on_screen_ask(peer, id, (hevc, pointer), (width, height)),
            Msg::CameraAsk { id, hevc, app, .. } => self.on_camera_ask(peer, id, hevc, app),
            Msg::ScreenOffer { id, monitor } => self.on_screen_offer(peer, id, monitor),
            Msg::ScreenEnd { id, reason } => self.on_screen_end(&peer, &id, reason),
            Msg::ScreenHands { id, on } => self.on_screen_hands(&peer, &id, on),
            Msg::ScreenSound { id, may, on } => self.on_screen_sound(&peer, &id, may, on),
            Msg::ScreenSoundAsk { id, on } => self.on_sound_ask(&peer, &id, on),
            Msg::PlayAlong { id } => self.on_play_along(peer, id),
            Msg::PlaysAlong { id } => self.on_plays_along(&peer, &id),
            Msg::Beside { side } => self.on_beside(&peer, &side),
            Msg::Shares { files, changes } => self.on_shares(peer, files, changes),
            Msg::Visit { id } => self.on_visit(peer, id),
            Msg::Visited { id, on, wide, high, why } => self.on_visited(&peer, id, on, (wide, high), why),
            Msg::VisitEnd { id, why } => self.on_visit_end(&peer, &id, why),
            _ => {}
        }
    }

    // Media and handoff

    fn shared_players(&self) -> Vec<Player> {
        self.ordered()
            .into_iter()
            .map(|p| {
                let mut q = p.now();
                q.art = p.art_url.as_ref().and_then(|u| self.art.get(u)).cloned().flatten().map(|a| a.to_vec());
                q
            })
            .collect()
    }

    fn media_changed(&mut self) {
        let ids: Vec<_> = self.players().map(|p| (p.player.id.clone(), p.player.playing)).collect();
        self.recent.update(HERE, ids.iter().map(|(id, playing)| (id.as_str(), *playing)), Instant::now());
        // An evening of videos leaves many covers behind.
        if self.art.len() > 100 {
            let used: Vec<_> = self.players().filter_map(|p| p.art_url.clone()).collect();
            self.art.retain(|u, _| used.contains(u));
        }
        let wanted: Vec<String> = self
            .players()
            .filter_map(|p| p.art_url.clone())
            .filter(|u| !self.art.contains_key(u))
            .collect();
        for url in wanted {
            self.art.insert(url.clone(), None);
            let tx = self.tx.clone();
            tokio::task::spawn_blocking(move || {
                let bytes = media::cover(&url).or_else(|| handoff::fetch_art(&url)).and_then(|b| shrink(&b)).map(Arc::new);
                if bytes.is_some() {
                    let _ = tx.send(Input::Art { url, bytes });
                }
            });
        }
        self.node.broadcast(Msg::Media { players: self.shared_players() });
        self.finish_seek();
    }

    /// Something was opened here that could not start at a position by itself.
    fn finish_seek(&mut self) {
        let Some(s) = &self.seek else { return };
        if s.until < Instant::now() {
            self.seek = None;
            return;
        }
        let same = |a: &str, b: &str| {
            let (a, b) = (a.to_lowercase(), b.to_lowercase());
            !a.is_empty() && (a.contains(&b) || b.contains(&a))
        };
        let hit = self
            .players()
            .find(|p| p.player.playing && p.player.can_seek && same(&p.player.title, &s.title))
            .map(|p| p.player.id.clone());
        if let Some(id) = hit {
            let position_ms = s.position_ms;
            self.seek = None;
            self.control(&id, MediaAction::Seek { position_ms });
        }
    }

    /// Sends what is on this computer to `peer`.
    fn give(&mut self, peer: String, player: Option<String>) {
        if let Some(p) = self.find_player(player.as_deref()) {
            let (id, now) = (p.player.id.clone(), p.now());
            self.cross(What::Plays, "", &peer);
            let tx = self.tx.clone();
            tokio::task::spawn_blocking(move || {
                let item = handoff::from_player(&now);
                let _ = tx.send(Input::HandoffReady { peer, player: Some(id), item });
            });
        } else if self.to_browser(json!({ "type": "get_active" })) {
            self.page_wanted_by = Some(peer);
            let tx = self.tx.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(3)).await;
                let _ = tx.send(Input::BrowserSilent);
            });
        } else {
            let text = say!("Nothing is playing on {}", self.settings.name);
            self.toast(say!("Nothing is playing here"));
            self.node.send(peer, Msg::Problem { text });
        }
    }

    fn on_handoff_ready(&mut self, peer: String, player: Option<String>, item: Option<Handoff>) {
        let Some(mut item) = item else {
            let (here, there) = if self.browser.is_none() {
                let there = say!("Add the Wunoo extension to the browser on {} to continue this", self.settings.name);
                (say!("Add the Wunoo extension to your browser to continue this"), there)
            } else {
                let hint = say!("This app does not say what it is playing, so it cannot be continued elsewhere");
                (hint.clone(), hint)
            };
            self.toast(here);
            self.cross_back("", &peer);
            self.node.send(peer, Msg::Problem { text: there });
            return;
        };
        let plays = player.is_some();
        // It played on while the link was looked up.
        if let Some(now) = player.as_deref().and_then(|id| self.find_player(Some(id))).map(|p| p.now())
            && now.title == item.title
        {
            item.position_ms = now.position_ms;
        }
        self.leaving.insert(item.id.clone(), player);
        if !self.node.send(peer.clone(), Msg::Handoff { item: item.clone() }) {
            self.leaving.remove(&item.id);
            let name = self.name_of(&peer);
            self.toast(say!("{} is not reachable right now", name));
            self.cross_back("", &peer);
        } else if !plays {
            self.cross(What::Page, "", &peer);
        }
    }

    fn receive_handoff(&mut self, peer: String, item: Handoff) {
        if let Some((to, at)) = self.passing.remove(&peer)
            && at.elapsed() < Duration::from_secs(20)
        {
            let from = self.name_of(&peer);
            return self.pass_on(peer, to, Handoff { from, ..item });
        }
        let ok = handoff::is_safe_to_open(&item.url);
        let mut detail = String::new();
        if ok {
            let url = handoff::link_at_position(&item);
            let position = item.position_ms.filter(|p| *p > 0);
            let in_browser = self.to_browser(json!({
                "type": "open",
                "url": url,
                "position": position.map(|p| p as f64 / 1000.0),
                "playing": item.playing,
                "speed": item.speed,
            }));
            if !in_browser {
                if let (Some(position_ms), false) = (position, handoff::link_carries_position(&url)) {
                    self.seek = Some(Seek {
                        title: item.title.clone(),
                        position_ms,
                        until: Instant::now() + Duration::from_secs(45),
                    });
                }
                if let Err(e) = open_link(&url) {
                    detail = say!("{} could not open the link: {}", self.settings.name, e);
                }
            }
            let what = if item.title.is_empty() { url } else { item.title.clone() };
            let name = if item.from.is_empty() { self.name_of(&peer) } else { item.from };
            self.toast(say!("Continuing {} from {}", what, name));
        } else {
            detail = say!("{} refused to open that kind of link", self.settings.name);
        }
        let ok = ok && detail.is_empty();
        if ok {
            let plays = item.playing || item.position_ms.is_some();
            self.cross(if plays { What::Plays } else { What::Page }, &peer, "");
        } else {
            self.cross_back(&peer, "");
        }
        self.node.send(peer, Msg::HandoffResult { id: item.id, ok, detail });
    }

    fn on_browser(&mut self, m: FromBrowser) {
        match m {
            FromBrowser::Players { players } => {
                self.tabs = players.into_iter().map(|p| p.into_local()).collect();
                self.media_changed();
            }
            FromBrowser::SendPage { url, title, to } => {
                if let Err(e) = self.offer(Parcel::Page { url, title }, to) {
                    self.toast(format!("{e:#}"));
                }
            }
            FromBrowser::ContinueTab { id, to } => {
                let player = Some(format!("{ID_PREFIX}{id}"));
                if let Err(e) = self.offer(Parcel::Media { from: None, player }, to) {
                    self.toast(format!("{e:#}"));
                }
            }
            FromBrowser::Active { url, title } => {
                if let Some(peer) = self.page_wanted_by.take() {
                    self.send_link(peer, url, title);
                }
            }
            FromBrowser::Unknown => {}
        }
    }

    fn send_link(&mut self, peer: String, url: String, title: String) {
        if !handoff::is_safe_to_open(&url) {
            self.toast(say!("Only web pages can be sent"));
            return;
        }
        let item = Handoff { id: handoff::new_id(), url: handoff::clean(&url), title, ..Default::default() };
        self.on_handoff_ready(peer, None, Some(item));
    }

    fn tell_browser_devices(&self) {
        let devices: Vec<Value> = self
            .peers
            .iter()
            .filter(|p| p.status != PeerStatus::Nearby)
            .map(|p| json!({ "id": p.id, "name": p.name, "online": p.status == PeerStatus::Connected }))
            .collect();
        self.to_browser(json!({ "type": "devices", "devices": devices }));
    }

    // Notifications, messages, calls

    fn on_notification(&mut self, peer: String, n: Notification) {
        let tag = format!("n:{peer}|{}", n.key);
        let reply = n.actions.iter().find(|a| a.reply).map(|a| a.id.clone());
        let icon = n.icon.clone().map(Arc::new);
        let is_chat = !n.is_call && (reply.is_some() || !n.conversation.is_empty());
        if is_chat {
            let known = if n.chat_id.is_empty() { &n.title } else { &n.chat_id };
            // Two phones may well have the same conversation.
            let id = format!("{}|{}|{known}", peer.get(..8).unwrap_or(&peer), n.app_id);
            let i = match self.chats.iter().position(|c| c.chat.id == id) {
                Some(i) => i,
                None => {
                    self.chats.push(ChatState {
                        chat: Chat { id, app: n.app.clone(), web: chat_on_web(&n.app_id, &n.chat_id), ..Default::default() },
                        peer: peer.clone(),
                        key: String::new(),
                        reply_action: String::new(),
                    });
                    self.chats.len() - 1
                }
            };
            let mut c = self.chats.remove(i);
            c.chat.title = n.title.clone();
            let incoming: Vec<Line> = if n.conversation.is_empty() {
                vec![Line { sender: Some(n.title.clone()), text: n.text.clone(), time_ms: n.time_ms }]
            } else {
                let to_line = |l: &wunoo_core::ChatLine| Line {
                    sender: l.sender.clone(),
                    text: l.text.clone(),
                    time_ms: l.time_ms,
                };
                n.conversation.iter().map(to_line).collect()
            };
            let mut news = false;
            for l in incoming {
                // Apps repeat history with every notification, and echo our replies.
                let seen = c.chat.lines.iter().any(|o| {
                    o.text == l.text
                        && o.sender.is_none() == l.sender.is_none()
                        && (o.time_ms == l.time_ms
                            || (l.sender.is_none() && o.time_ms.abs_diff(l.time_ms) < 120_000))
                });
                if !seen && !l.text.is_empty() {
                    news |= l.sender.is_some();
                    c.chat.lines.push(l);
                }
            }
            c.chat.lines.sort_by_key(|l| l.time_ms);
            let extra = c.chat.lines.len().saturating_sub(MAX_LINES);
            c.chat.lines.drain(..extra);
            // Once answered, on whichever device, it is no longer waiting.
            c.chat.unread = (c.chat.unread || news) && c.chat.lines.last().is_some_and(|l| l.sender.is_some());
            c.key = n.key.clone();
            if let Some(r) = &reply {
                c.reply_action = r.clone();
                c.chat.can_reply = true;
            }
            if icon.is_some() {
                c.chat.icon = icon;
            }
            // Most recent conversation first.
            self.chats.insert(0, c);
            if !news {
                return;
            }
        } else if !n.is_call {
            self.alerts.retain(|(p, o)| !(*p == peer && o.key == n.key));
            self.alerts.insert(0, (peer.clone(), n.clone()));
            self.alerts.truncate(MAX_ALERTS);
        }

        if n.silent || !self.settings.show_notifications {
            return;
        }
        let mut actions = vec![("default".to_string(), say!("Open"))];
        // GNOME shows at most three buttons.
        actions.extend(n.actions.iter().take(3).map(|a| (format!("{}{}", if a.reply { "reply:" } else { "act:" }, a.id), a.title.clone())));
        let title = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
        self.popup(Popup { tag, title, body: n.text, actions, icon: n.icon, urgent: n.is_call });
    }

    async fn on_popup(&mut self, tag: String, action: String) {
        let r = match tag.as_str() {
            "call" => match action.as_str() {
                "answer" => self.act(Action::Answer).await,
                "decline" => self.act(Action::Hangup).await,
                _ => {
                    self.show();
                    Ok(())
                }
            },
            "take" => {
                match action.strip_prefix("take ") {
                    Some(phone) => self.talk_here(phone),
                    None => self.show(),
                }
                Ok(())
            }
            "screen" => match action.split_once(' ') {
                Some(("show", id)) => self.act(Action::AnswerScreen { id: id.into(), yes: true }).await,
                Some(("refuse", id)) => self.act(Action::AnswerScreen { id: id.into(), yes: false }).await,
                _ => {
                    self.show();
                    Ok(())
                }
            },
            "display" => {
                match action.as_str() {
                    "yes" | "no" => self.answer_display(action == "yes"),
                    _ => self.show(),
                }
                Ok(())
            }
            leaves::BACK => match action.split_once(' ') {
                Some(("here", phone)) => self.act(Action::ContinueHere { from: phone.into(), player: None }).await,
                _ => {
                    self.show();
                    Ok(())
                }
            },
            "ring" => {
                self.ringing = false;
                Ok(())
            }
            along::ALONG => {
                match action.as_str() {
                    "stop" => self.no_longer_with(),
                    _ => self.show(),
                }
                Ok(())
            }
            "may" => {
                self.let_go_over();
                Ok(())
            }
            "radio" => {
                if action == "close" {
                    self.close_settings();
                }
                Ok(())
            }
            "sleeps" => {
                self.on_sleeps(&action);
                Ok(())
            }
            _ => {
                let Some((peer, key)) = tag.strip_prefix("n:").and_then(|t| t.split_once('|')) else {
                    if tag.starts_with("t:") && action != "default" {
                        let _ = self.act(Action::OpenTransfer { id: tag[2..].into() }).await;
                    } else {
                        self.show();
                    }
                    return;
                };
                if let Some(a) = action.strip_prefix("act:") {
                    self.node.send(
                        peer.into(),
                        Msg::NotificationAct { key: key.into(), action: a.into(), text: None },
                    );
                } else {
                    // Replying needs a text field, which popups here do not have.
                    let chat = self.chats.iter().find(|c| c.peer == peer && c.key == key).map(|c| c.chat.id.clone());
                    if let Some(ui) = &self.ui {
                        ui.open_chat(chat);
                    }
                    self.show();
                }
                Ok(())
            }
        };
        if let Err(e) = r {
            self.toast(format!("{e:#}"));
        }
    }

    /// A phone that is gone may take a while to be missed. What was sent to it meanwhile is lost.
    fn reply_lost(&mut self, i: usize) {
        if !self.confirms.contains(&self.replies[i].peer) {
            self.replies.remove(i);
            return;
        }
        let name = self.name_of(&self.replies[i].peer);
        self.not_sent(i);
        self.toast(say!("{} did not answer, so the reply may not have been sent", name));
    }

    /// It is not to look as if it had been.
    fn not_sent(&mut self, i: usize) {
        let r = self.replies.remove(i);
        if let Some(c) = self.chats.iter_mut().find(|c| c.chat.id == r.chat) {
            if let Some(l) = c.chat.lines.iter().rposition(|l| l.sender.is_none() && l.text == r.text) {
                c.chat.lines.remove(l);
            }
        }
        self.give_back(r.chat, r.text);
    }

    /// What could not be sent goes back to where it was typed.
    fn give_back(&self, chat: String, text: String) {
        if let Some(ui) = &self.ui {
            ui.give_back(chat, text);
        }
    }

    fn reply(&mut self, chat: &str, text: String) -> Result<()> {
        let text = text.trim().to_string();
        if text.is_empty() {
            bail!(say!("Write something first"));
        }
        let c = self.chats.iter_mut().find(|c| c.chat.id == chat).with_context(|| say!("That conversation is gone"))?;
        if !c.chat.can_reply {
            bail!(say!("{} does not allow replies from here", c.chat.app));
        }
        let msg = Msg::NotificationAct { key: c.key.clone(), action: c.reply_action.clone(), text: Some(text.clone()) };
        if !self.node.send(c.peer.clone(), msg) {
            let peer = c.peer.clone();
            bail!(say!("{} is not reachable, so the reply was not sent", self.name_of(&peer)));
        }
        self.reply_count += 1;
        let n = self.reply_count;
        self.replies.push(SentReply { n, chat: chat.into(), peer: c.peer.clone(), key: c.key.clone(), text: text.clone() });
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(REPLY_TIME).await;
            let _ = tx.send(Input::ReplyDue(n));
        });
        c.chat.lines.push(Line { sender: None, text, time_ms: now_ms() });
        c.chat.unread = false;
        Ok(())
    }

    /// The one to act on: ringing first.
    fn call(&self) -> Option<&(String, Call)> {
        self.calls.iter().find(|c| c.1.ringing).or(self.calls.last())
    }

    fn on_call(&mut self, peer: String, phase: CallPhase, call: Call) {
        self.lost_calls.retain(|p| *p != peer);
        if phase == CallPhase::Idle {
            self.end_call(&peer);
            return;
        }
        if self.calls.is_empty() && self.settings.pause_on_call {
            self.paused_for_call =
                self.players().filter(|p| p.player.playing).map(|p| p.player.id.clone()).collect();
            for p in &self.paused_for_call {
                self.control(p, MediaAction::Pause);
            }
        }
        let before = self.calls.iter().find(|c| c.0 == peer).map(|c| c.1.clone()).unwrap_or_default();
        self.calls.retain(|c| c.0 != peer);
        let mut now =
            Call { here: before.here, at: before.at, held: before.held, moving: before.moving, muted: before.muted, unmute: before.unmute, waits: before.waits, ..call };
        // A phone whose app was started again during the call no longer knows who it is.
        if !now.ringing && now.who == unknown() && !before.who.is_empty() {
            now = Call { who: before.who, number: before.number, photo: before.photo, since: before.since, ..now };
        }
        // A phone that finds this computer by itself connects to it, and would send the sound of
        // every call here. That is for the user to say.
        if !now.comes_here() {
            let name = now.device.clone();
            tokio::spawn(async move { handsfree::leave(&name, false, true).await });
        }
        self.calls.push((peer, now));
        let _ = self.tx.send(Input::Ui(Action::CheckCalls));
        self.show_ringing();
    }

    fn end_call(&mut self, peer: &str) {
        self.lost_calls.retain(|p| p != peer);
        let Some(i) = self.calls.iter().position(|c| c.0 == peer) else { return };
        let (_, call) = self.calls.remove(i);
        self.call_over(peer);
        let taken = self.stop_carrying(peer, "");
        if call.unmute {
            tokio::spawn(volume::mute_microphone(false));
        }
        if call.comes_here() && !taken {
            // Or the next call would ring here without being asked.
            let name = call.device;
            tokio::spawn(async move { handsfree::talk(&name, false).await.ok() });
        }
        self.show_ringing();
        if self.calls.is_empty() {
            for p in std::mem::take(&mut self.paused_for_call) {
                self.control(&p, MediaAction::Play);
            }
        }
    }

    /// Answers it, too, if it still rings.
    fn talk_here(&mut self, peer: &str) {
        // Another device has it through this computer. The sound is as good as here.
        if self.take_back(peer) || self.ask_to_carry(peer) {
            return;
        }
        self.bring_call(peer);
    }

    /// Brings the sound to this computer, whoever is to hear it.
    fn bring_call(&mut self, peer: &str) {
        let rings = self.calls.iter().any(|c| c.0 == peer && c.1.ringing && c.1.app.is_empty());
        // An app sends the sound to where it can when the call begins, so for one the computer
        // has to be there first. It is answered in `Talking`.
        if rings && !self.no_bluetooth.contains(peer) {
            self.node.send(peer.into(), Msg::CallAnswer);
        }
        self.talk(peer, true);
    }

    fn talk(&mut self, peer: &str, here: bool) {
        if !here && self.stop_carrying(peer, "") {
            return self.not_here(peer);
        }
        let Some((_, call)) = self.calls.iter_mut().find(|c| c.0 == peer) else { return };
        if call.moving || (call.here || call.at.is_some()) == here {
            return;
        }
        call.waits = None;
        if here && self.no_bluetooth.contains(peer) {
            call.waits = Some(Instant::now());
            self.node.send(peer.into(), Msg::BluetoothAsk);
            let text = say!("Turn on Bluetooth on {}, and the call comes here by itself", self.name_of(peer));
            return self.toast(text);
        }
        call.moving = true;
        // What is said on the phone is not for this microphone to stop.
        call.muted = false;
        if std::mem::take(&mut call.unmute) {
            tokio::spawn(volume::mute_microphone(false));
        }
        let (tx, peer, name) = (self.tx.clone(), peer.to_string(), call.device.clone());
        tokio::spawn(async move {
            let error = handsfree::talk(&name, here).await.err().map(|e| format!("{e:#}"));
            // They would talk without being heard, and not know why.
            let deaf = if here && error.is_none() { volume::microphone_problem().await } else { None };
            let _ = tx.send(Input::Talking { peer, here, error });
            if let Some(text) = deaf {
                let _ = tx.send(Input::Say(text));
            }
        });
    }

    /// Without it nobody can talk on the phone through this computer, and it says so before
    /// anyone tries. If somebody has tried, the call comes as soon as it is on.
    fn on_bluetooth(&mut self, peer: &str, on: bool) {
        if on {
            self.no_bluetooth.remove(peer);
        } else {
            self.no_bluetooth.insert(peer.into());
        }
        let call = self.calls.iter_mut().find(|c| c.0 == peer);
        if on && call.and_then(|c| c.1.waits.take()).is_some_and(|since| since.elapsed() < PATIENCE_WITH_PHONE) {
            self.talk_here(peer);
        }
        if !on {
            self.sound_gone(peer);
        }
        let _ = self.tx.send(Input::Ui(Action::CheckCalls));
    }

    /// If they talked through this computer, the phone has the call back by now.
    fn sound_gone(&mut self, peer: &str) {
        // It is not even in the network any more: nothing here still knows of that call.
        if self.lost_calls.iter().any(|p| p == peer) {
            return self.end_call(peer);
        }
        // It does not come here by Bluetooth in the first place.
        if self.carries.takes(peer) || !self.calls.iter().any(|c| c.0 == peer && (c.1.here || c.1.at.is_some())) {
            return;
        }
        let name = self.name_of(peer);
        self.stop_carrying(peer, &say!("The call is on {} again", name));
        self.not_here(peer);
        self.node.broadcast(Msg::CallSound { phone: peer.into(), here: false, at: String::new() });
        self.toast(say!("The call is on {} again", name));
    }

    /// Nobody talks in it here any more.
    fn not_here(&mut self, peer: &str) {
        let Some((_, c)) = self.calls.iter_mut().find(|c| c.0 == peer) else { return };
        (c.here, c.at, c.moving, c.muted) = (false, None, false, false);
        if std::mem::take(&mut c.unmute) {
            tokio::spawn(volume::mute_microphone(false));
        }
    }

    /// To a phone, a computer it is paired with is a speaker, and it falls silent itself. The
    /// pairing is there for calls, so that is not what happens unless the user wants it.
    fn keep_sound_on_phones(&self) {
        if self.settings.phone_speaker {
            return;
        }
        for p in phones(&self.peers) {
            let call = self.lost_calls.contains(&p.id) || self.calls.iter().any(|c| c.0 == p.id && c.1.comes_here());
            let name = p.name.clone();
            tokio::spawn(async move { handsfree::leave(&name, true, !call).await });
        }
    }

    fn show_ringing(&self) {
        let Some((_, c)) = self.calls.iter().find(|c| c.1.ringing) else {
            return self.close_popup("call".into());
        };
        self.popup(Popup {
            tag: "call".into(),
            title: say!("{} is calling", c.who),
            body: if c.app.is_empty() { c.device.clone() } else { say!("{}, on {}", c.app, c.device) },
            icon: c.photo.as_ref().map(|p| p.to_vec()),
            actions: vec![
                ("default".into(), say!("Open")),
                ("answer".into(), say!("Answer")),
                ("decline".into(), say!("Decline")),
            ],
            urgent: true,
            ..Default::default()
        });
    }

    fn call_msg(&self, m: Msg) -> Result<()> {
        let (peer, _) = self.call().with_context(|| say!("There is no call"))?;
        self.send(peer, m)
    }

    fn ring_here(&mut self, peer: String, on: bool) {
        self.ringing = on;
        if !on {
            self.close_popup("ring".into());
            return;
        }
        let name = self.name_of(&peer);
        self.popup(Popup {
            tag: "ring".into(),
            title: say!("Here I am"),
            body: say!("{} is looking for this computer", name),
            actions: vec![("default".into(), say!("Stop"))],
            urgent: true,
            ..Default::default()
        });
        tokio::spawn(async {
            for _ in 0..4 {
                let _ = tokio::process::Command::new("canberra-gtk-play")
                    .args(["-i", "phone-incoming-call"])
                    .status()
                    .await;
            }
        });
    }

    // What the other devices can do with this one

    fn offered(&self) -> Vec<Ability> {
        let can = |id: &str, name: &str| Ability { id: id.into(), name: name.into(), sign: id.into(), ..Default::default() };
        let mut all = vec![];
        if let Some(s) = self.session {
            // Offered also if it is not allowed yet: whoever tries it is told where to allow it.
            all.push(if s.locked { Ability { prove: true, ..can("unlock", "Unlock") } } else { can("lock", "Lock") });
            all.extend(s.may_sleep.then(|| Ability { sure: true, ..can("sleep", "Sleep") }));
            all.extend(s.may_end.then(|| Ability { sure: true, ..can("off", "Turn off") }));
        }
        all.extend(self.settings.starts.iter().map(|s| Ability {
            sign: "app".into(),
            picture: self.pictures.get(&s.id).map(|p| p.to_vec()).unwrap_or_default(),
            ..can(&format!("{START}{}", s.id), &s.name)
        }));
        all
    }

    /// Finds how the programs look that others may start.
    fn look_at_programs(&self) {
        let ids: HashSet<String> = self.settings.starts.iter().filter(|s| s.command.is_none()).map(|s| s.id.clone()).collect();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            if let Err(e) = programs::learn_theme().await {
                tracing::debug!("no word on the pictures of programs: {e:#}");
            }
            if ids.is_empty() {
                return;
            }
            let look = move || {
                let of = |p: programs::Program| Some((p.id.clone(), Arc::new(p.picture()?)));
                programs::all().into_iter().filter(|p| ids.contains(&p.id)).filter_map(of).collect()
            };
            if let Ok(all) = tokio::task::spawn_blocking(look).await {
                let _ = tx.send(Input::Pictures(all));
            }
        });
    }

    /// Whenever that may have changed.
    fn tell_offered(&mut self) {
        let list = self.offered();
        if list != self.told {
            self.told = list.clone();
            self.node.broadcast(Msg::Abilities { list });
        }
    }

    fn do_here(&self, peer: String, id: String) {
        let (node, me) = (self.node.clone(), self.settings.name.clone());
        let phone = self.is_phone(&peer);
        if id == "unlock" && !(self.settings.unlock_by_phone && phone) {
            node.send(peer, Msg::Problem { text: say!("Turn on \"Unlock with a phone\" in Wunoo's settings on {} first", me) });
            return;
        }
        // It may have changed since it was offered.
        if !self.offered().iter().any(|a| a.id == id) {
            return;
        }
        let program = id.strip_prefix(START).and_then(|id| self.settings.starts.iter().find(|s| s.id == id)).cloned();
        tokio::spawn(async move {
            if let Some(s) = program {
                let name = s.name.clone();
                let done = tokio::task::spawn_blocking(move || start(&s)).await.unwrap_or_else(|e| Err(e.into()));
                // Whoever asked may not see it.
                let text = done.map_or_else(|e| format!("{me}: {e:#}"), |()| say!("{} starts on {}", name, me));
                node.send(peer, Msg::Problem { text });
                return;
            }
            let done = match id.as_str() {
                "lock" => session::lock(true).await,
                "unlock" => session::lock(false).await,
                "sleep" => session::sleep().await,
                _ => session::end().await,
            };
            let text = match done {
                Ok(()) if id == "off" => say!("{} asks its programs to end and turns off in a minute", me),
                Ok(()) => return,
                Err(e) => format!("{me}: {e:#}"),
            };
            node.send(peer, Msg::Problem { text });
        });
    }

    // Transfers

    fn on_transfer(&mut self, u: TransferUpdate) {
        if u.photos {
            return self.on_new_photos(u);
        }
        let done = u.state == TransferState::Done && u.direction == Direction::Incoming;
        self.fetching.retain(|f| f.2.elapsed() < Duration::from_secs(300));
        if done && let Some(i) = self.fetching.iter().position(|f| f.0 == u.peer && f.1 == u.title) {
            self.fetching.remove(i);
            if let Some(p) = u.saved.first() {
                open_file(p);
            }
        } else if done {
            let name = self.name_of(&u.peer);
            self.popup(Popup {
                tag: format!("t:{}", u.id),
                title: say!("{} arrived", u.title),
                body: say!("From {}", name),
                actions: vec![("default".into(), say!("Show")), ("open".into(), say!("Open"))],
                ..Default::default()
            });
        }
        match self.transfers.iter_mut().find(|(t, _)| t.id == u.id) {
            Some(t) => *t = (u, Instant::now()),
            None => {
                if u.direction == Direction::Incoming && u.state == TransferState::Active {
                    self.cross(What::Files, &u.peer, "");
                }
                self.transfers.insert(0, (u, Instant::now()));
            }
        }
        let finished = |s| matches!(s, TransferState::Done | TransferState::Failed | TransferState::Cancelled);
        let mut kept = 0;
        self.transfers.retain(|(t, _)| {
            kept += 1;
            kept <= MAX_TRANSFERS || !finished(t.state)
        });
    }

    async fn get_photo(&mut self, name: Option<String>) -> Result<()> {
        let all = self.photos.values().flatten().flatten();
        let found = all.filter(|p| name.as_ref().is_none_or(|n| p.name == *n)).max_by_key(|p| p.taken_ms);
        let p = found.with_context(|| say!("There is no such photo, or the phone does not allow it"))?;
        let a = Action::FetchPhoto { on: p.on.clone(), id: p.id.clone() };
        Box::pin(self.act(a)).await
    }

    fn send_paths(&mut self, peer: String, paths: Vec<PathBuf>) -> Result<String> {
        self.send_sources(peer, sources_from_paths(&paths)?)
    }

    fn send_sources(&mut self, peer: String, files: Vec<FileSource>) -> Result<String> {
        let id = self.node.send_files(peer.clone(), files)?;
        // Otherwise they wait here until it can be reached.
        if self.online().any(|p| p.id == peer) {
            self.cross(What::Files, "", &peer);
        }
        Ok(id)
    }

    // Commands

    fn show(&self) {
        if let Some(ui) = &self.ui {
            ui.show();
        }
    }

    async fn act(&mut self, a: Action) -> Result<()> {
        match a {
            Action::Show => self.show(),
            Action::Quit => {}
            Action::UsePhone { id } => self.chosen_phone = Some(id),
            Action::SendPaths { paths, to } => self.offer(Parcel::Files { paths }, to)?,
            Action::Give { to, goods } => match goods {
                Goods::Files(paths) => self.deliver(Parcel::Files { paths }, to)?,
                Goods::Page { url, title } => self.deliver(Parcel::Page { url, title }, to)?,
                Goods::Text(text) => {
                    self.send(&to, Msg::Clipboard { text })?;
                    self.toast(say!("Sent to {}'s clipboard", self.name_of(&to)));
                }
                Goods::Made(m) => {
                    let (size, file) = (m.file.metadata()?.len(), m.file.try_clone()?);
                    #[cfg(unix)]
                    let fd = std::os::fd::IntoRawFd::into_raw_fd(file);
                    #[cfg(windows)]
                    let fd = std::os::windows::io::IntoRawHandle::into_raw_handle(file) as isize as i32;
                    self.send_sources(to, vec![FileSource { name: m.name, size, path: None, fd: Some(fd) }])?;
                }
                Goods::Promise => {}
            },
            Action::PickFiles { ref to } | Action::PickFolder { ref to } => {
                self.paired().next().with_context(|| say!("Pair a device first"))?;
                let (tx, folder, to) = (self.tx.clone(), matches!(a, Action::PickFolder { .. }), to.clone());
                let title = match &to {
                    Some(id) => say!("Send to {}", self.name_of(id)),
                    None => say!("Send with Wunoo"),
                };
                tokio::spawn(async move {
                    let d = rfd::AsyncFileDialog::new().set_title(title);
                    let picked = if folder { d.pick_folders().await } else { d.pick_files().await };
                    if let Some(f) = picked {
                        let paths = f.iter().map(|f| f.path().to_path_buf()).collect();
                        let _ = tx.send(Input::Ui(Action::SendPaths { paths, to }));
                    }
                });
            }
            Action::ContinueThere { player, to } => self.offer(Parcel::Media { from: None, player }, to)?,
            Action::ContinueHere { from, player } => {
                self.passing.remove(&from);
                self.send(&from, Msg::HandoffRequest { player })?;
                self.cross(What::Plays, &from, "");
            }
            Action::Pass { from, player, to } => self.offer(Parcel::Media { from: Some(from), player }, to)?,
            Action::Deliver { to } => {
                let parcel = self.sending.take().with_context(|| say!("There is nothing to send"))?;
                self.deliver(parcel, to)?;
            }
            Action::KeepIt => self.sending = None,
            Action::Media { on: None, player, action } => self.control(&player, action),
            Action::Media { on: Some(id), player, action } => self.send(&id, Msg::MediaCommand { player, action })?,
            Action::Reply { chat, text } => {
                if let Err(e) = self.reply(&chat, text.clone()) {
                    self.give_back(chat, text);
                    return Err(e);
                }
            }
            Action::OpenChatOnWeb { chat } => {
                let url = self.chats.iter().find(|c| c.chat.id == chat).and_then(|c| c.chat.web.clone());
                open_link(&url.with_context(|| say!("That conversation is gone"))?)?;
            }
            Action::ReadChat { chat } => {
                if let Some(c) = self.chats.iter_mut().find(|c| c.chat.id == chat) {
                    c.chat.unread = false;
                    let tag = format!("n:{}|{}", c.peer, c.key);
                    self.close_popup(tag);
                }
            }
            Action::Act { key, action } => {
                let (peer, key) = key.split_once('|').with_context(|| say!("It is gone"))?;
                self.send(peer, Msg::NotificationAct { key: key.into(), action, text: None })?;
            }
            Action::Dismiss { key } => {
                let (peer, key) = key.split_once('|').with_context(|| say!("It is gone"))?;
                self.alerts.retain(|(p, n)| !(p == peer && n.key == key));
                self.close_popup(format!("n:{peer}|{key}"));
                self.node.send(peer.into(), Msg::NotificationDismiss { key: key.into() });
            }
            Action::Answer => self.call_msg(Msg::CallAnswer)?,
            Action::Hangup => self.call_msg(Msg::CallEnd)?,
            Action::Silence => self.call_msg(Msg::CallSilence)?,
            Action::Talk { here } => {
                let (peer, _) = self.call().with_context(|| say!("There is no call"))?.clone();
                if here { self.talk_here(&peer) } else { self.talk(&peer, false) }
            }
            Action::OfferCall { to } => {
                let phone = self.call().with_context(|| say!("There is no call"))?.0.clone();
                self.send(&to, Msg::CallOffer { phone })?;
                self.toast(say!("Waiting for somebody at {}", self.name_of(&to)));
            }
            Action::Mute => {
                let peer = self.call().filter(|c| c.1.here).with_context(|| say!("The call is not on this computer"))?.0.clone();
                let Some((_, c)) = self.calls.iter_mut().find(|c| c.0 == peer) else { return Ok(()) };
                let to = !c.muted;
                let was_on = volume::microphone_on().await;
                if !volume::mute_microphone(to).await {
                    bail!(if to { say!("The microphone of this computer could not be muted") } else { say!("The microphone of this computer could not be unmuted") });
                }
                c.muted = to;
                c.unmute = to && was_on;
            }
            Action::Dial { number } => {
                let number = clean_number(&number)?;
                self.to_phone(Msg::CallDial { number })?;
            }
            Action::FindContacts { query } => {
                self.contact_query += 1;
                let id = self.contact_query;
                self.contacts.clear();
                if !query.trim().is_empty() {
                    self.to_phone(Msg::ContactsQuery { id, query: query.trim().into() })?;
                }
            }
            Action::Sms { number, text } => {
                let number = clean_number(&number)?;
                if text.trim().is_empty() {
                    bail!(say!("Write something first"));
                }
                self.to_phone(Msg::SendSms { number, text })?;
            }
            Action::StartPairing => {
                self.pairing =
                    Pairing { link: Some(self.node.create_pair_link()), ..Default::default() };
            }
            Action::StopPairing => {
                self.node.close_pair_link();
                if let Some(p) = self.code_peer.take() {
                    self.node.pair_confirm(p, false);
                }
                self.pairing = Pairing::default();
            }
            Action::GiveApp => self.give_app()?,
            Action::GiveOther => self.give_another_way(),
            Action::GiveBack => self.show_pair_code(),
            Action::CopyLink => {
                let link = self.pairing.link.clone().with_context(|| say!("There is no link to copy"))?;
                self.clipboard.as_ref().with_context(|| say!("The clipboard is not available"))?.set(link);
                self.toast(say!("Copied. Paste it in Wunoo on the other computer."));
            }
            Action::PairNearby { id } => {
                self.pairing.error = None;
                self.node.pair(id);
            }
            Action::PairText { text } => {
                self.pairing.error = None;
                let r = if text.trim().starts_with("wunoo:") {
                    self.node.pair_with_link(text)
                } else {
                    self.node.pair_address(text)
                };
                if let Err(e) = r {
                    self.pairing.error = Some(e.to_string());
                }
            }
            Action::ConfirmCode { yes } => {
                let p = self.code_peer.clone().with_context(|| say!("There is nothing to confirm"))?;
                self.pairing.waiting = yes;
                if !yes {
                    self.code_peer = None;
                    self.pairing.code = None;
                }
                self.node.pair_confirm(p, yes);
            }
            Action::Unpair { id } => {
                self.node.unpair(id.clone());
                self.put_beside(&id, None);
                self.no_shelf(&id);
                self.chats.retain(|c| c.peer != id);
                self.calls.retain(|c| c.0 != id);
                self.alerts.retain(|(p, _)| *p != id);
            }
            Action::Ring { peer } => {
                let id = peer.map_or_else(|| self.peer_named(None), Ok)?;
                self.send(&id, Msg::Ring { on: true })?;
            }
            Action::Do { on, id } => self.send(&on, Msg::Do { id })?,
            Action::CancelTransfer { id } => self.node.cancel_transfer(id),
            Action::OpenFile { path } => open_file(&path),
            Action::OpenTransfer { id } => {
                let t = self.transfers.iter().find(|(t, _)| t.id == id).with_context(|| say!("It is gone"))?;
                let first = t.0.saved.first().with_context(|| say!("Nothing was saved"))?;
                let p = PathBuf::from(first);
                // One file opens; several show the folder they are in.
                let target = if t.0.saved.len() == 1 { p } else { p.parent().map(Into::into).unwrap_or(p) };
                programs::open(target)?;
            }
            Action::SetVolume { on, percent } => {
                self.volumes.insert(on.clone(), percent);
                self.send(&on, Msg::SetVolume { percent })?;
            }
            Action::LookAtPhotos => {
                self.look_at_photos = true;
                self.node.broadcast(Msg::PhotosAsk);
            }
            Action::GlanceAtPhotos if self.glance_at_photos || !self.settings.photos_first => {}
            Action::GlanceAtPhotos => {
                self.glance_at_photos = true;
                let near: Vec<_> = self.online().filter(|p| !p.outside).map(|p| p.id.clone()).collect();
                for p in near {
                    self.node.send(p, Msg::PhotosAsk);
                }
            }
            Action::KeepPhotos { of, on } => self.keep_photos(of, on),
            Action::ShowKept { of } => self.show_kept_photos(&of),
            Action::Browse { on, .. } if on.is_empty() => {
                self.folder = Some(Folder { entries: Some(vec![]), ..Default::default() });
                self.previews.clear();
            }
            Action::Browse { on, path } => {
                self.send(&on, Msg::FolderAsk { path: path.clone(), find: String::new() })?;
                let device = self.name_of(&on);
                self.folder = Some(Folder { on, device, path, ..Default::default() });
                self.previews.clear();
            }
            Action::BrowseInto { name } => {
                let f = self.folder.as_ref().with_context(|| say!("No folder is open"))?;
                let (on, path, folder) = f.place(&name).with_context(|| say!("It is gone"))?;
                if on == self.node.id() {
                    open_file(&dirs::home_dir().unwrap_or_default().join(path).display().to_string());
                    return Ok(());
                }
                if folder {
                    let found_by = f.on.is_empty().then(|| f.find.clone());
                    Box::pin(self.act(Action::Browse { on, path })).await?;
                    if let Some(f) = &mut self.folder {
                        f.found_by = found_by;
                    }
                    return Ok(());
                }
                if !self.open_there(&on, &path) {
                    let name = self.fetch(&on, path)?;
                    self.fetching.push((on, name, Instant::now()));
                }
            }
            Action::GetCopy { name } => {
                let f = self.folder.as_ref().with_context(|| say!("No folder is open"))?;
                let (on, path, _) = f.place(&name).with_context(|| say!("It is gone"))?;
                if on != self.node.id() {
                    self.fetch(&on, path)?;
                }
            }
            Action::BrowseUp => {
                let f = self.folder.as_ref().with_context(|| say!("No folder is open"))?;
                if f.on.is_empty() {
                    self.folder = None;
                    return Ok(());
                }
                if !f.find.is_empty() {
                    let (on, path) = (f.on.clone(), f.path.clone());
                    return Box::pin(self.act(Action::Browse { on, path })).await;
                }
                // Back to all that was found.
                if let Some(text) = f.found_by.clone() {
                    Box::pin(self.act(Action::Browse { on: String::new(), path: String::new() })).await?;
                    return Box::pin(self.act(Action::FindInFolder { text })).await;
                }
                if f.path.is_empty() {
                    self.folder = None;
                    return Ok(());
                }
                let path = f.path.rsplit_once('/').map(|(up, _)| up.to_string()).unwrap_or_default();
                let on = f.on.clone();
                return Box::pin(self.act(Action::Browse { on, path })).await;
            }
            Action::FindInFolder { text } => {
                let f = self.folder.as_ref().with_context(|| say!("No folder is open"))?;
                let find = text.trim().to_string();
                if find != f.find && f.on.is_empty() {
                    self.find_everywhere(find);
                } else if find != f.find {
                    let (on, path) = (f.on.clone(), f.path.clone());
                    // Asked again when it is back, if it is away now.
                    self.node.send(on.clone(), Msg::FolderAsk { path: path.clone(), find: find.clone() });
                    let device = self.name_of(&on);
                    self.folder = Some(Folder { on, device, path, find, ..Default::default() });
                    self.previews.clear();
                }
            }
            Action::Preview { name } => {
                let Some(f) = &self.folder else { return Ok(()) };
                let new = f.entries.iter().flatten().any(|e| e.key() == name && !e.folder && e.preview.is_none());
                if new
                    && folders::has_preview(&name)
                    && let Some((on, path, _)) = f.place(&name)
                    && self.previews.insert(name)
                {
                    if on != self.node.id() {
                        self.node.send(on, Msg::PreviewAsk { path });
                    } else if let Some(home) = dirs::home_dir() {
                        let tx = self.tx.clone();
                        tokio::spawn(async move {
                            let image = preview_in_turn(home, path.clone()).await;
                            let _ = tx.send(Input::Node(Event::Message { peer: on, msg: Msg::Preview { path, image } }));
                        });
                    }
                }
            }
            Action::FetchFolder => {
                let f = self.folder.as_ref().with_context(|| say!("No folder is open"))?;
                let (on, path) = (f.on.clone(), f.path.clone());
                self.fetch(&on, path)?;
            }
            Action::StopBrowsing => self.folder = None,
            Action::ShowShelf { on: Some(on) } => self.show_shelf(&on, "")?,
            Action::ShowShelf { on: None } => {
                let f = self.folder.clone().with_context(|| say!("No folder is open"))?;
                self.show_shelf(&f.on, &f.path)?;
            }
            Action::NoShelf { on } => {
                let on = on.or_else(|| Some(self.folder.as_ref()?.on.clone())).with_context(|| say!("No folder is open"))?;
                self.no_shelf(&on);
            }
            Action::PickSharedFolder => {
                let tx = self.tx.clone();
                tokio::spawn(async move {
                    let d = rfd::AsyncFileDialog::new().set_title(say!("Let your devices look through"));
                    if let Some(f) = d.pick_folder().await {
                        let _ = tx.send(Input::Ui(Action::ShareFolder { dir: Some(f.path().into()), changes: None }));
                    }
                });
            }
            Action::ShareFolder { dir, changes } => {
                // Whoever may change things in one folder may not do so in another.
                if self.settings.shared_folder != dir || changes.is_some() {
                    self.settings.shared_changes = changes.unwrap_or_default();
                }
                self.settings.shared_folder = dir;
                self.settings.save(&data_dir());
                self.share();
            }
            Action::ToggleSharedChanges => {
                self.toggle(|s| &mut s.shared_changes);
                self.share();
            }
            Action::CheckCalls => {
                self.look_for_ways();
                let Some(p) = self.phone_to_talk() else { return Ok(()) };
                let (tx, name, off) = (self.tx.clone(), p.name.clone(), self.no_bluetooth.contains(&p.id));
                tokio::spawn(async move {
                    let (need, at) = match handsfree::missing(&name).await {
                        Some((need, at)) => (Some(need), at),
                        None if off => (Some(say!("Bluetooth is off on {}", name)), Needs::Phone),
                        None => (volume::microphone_problem().await, Needs::Sound),
                    };
                    let _ = tx.send(Input::CallsNeed { need, at });
                });
            }
            Action::CallSettings if self.calls_need_at == Needs::Phone => {
                let p = self.phone_to_talk().with_context(|| say!("Pair a phone first"))?;
                let (id, text) = (p.id.clone(), say!("Now turn on Bluetooth on {}", p.name));
                self.send(&id, Msg::BluetoothAsk)?;
                self.toast(text);
            }
            Action::CallSettings if self.calls_need_at == Needs::Setup => {
                let tx = self.tx.clone();
                tokio::spawn(async move {
                    let text = match handsfree::set_up().await {
                        Ok(()) => say!("Calls can come to this computer now"),
                        Err(e) => format!("{e:#}"),
                    };
                    let _ = tx.send(Input::Say(text));
                    let _ = tx.send(Input::Ui(Action::CheckCalls));
                });
            }
            Action::CallSettings => handsfree::open_settings(self.calls_need_at == Needs::Sound)?,
            Action::GetPhoto { name } if self.photos.is_empty() => {
                self.phone().filter(|p| is_online(p)).with_context(|| say!("No phone is reachable right now"))?;
                self.photo_wanted = Some(name);
                self.look_at_photos = true;
                self.node.broadcast(Msg::PhotosAsk);
            }
            Action::GetPhoto { name } => self.get_photo(name).await?,
            Action::FetchPhoto { on, id } => {
                let all = self.photos.get(&on).and_then(|p| p.as_ref());
                let name = all.and_then(|v| v.iter().find(|p| p.id == id)).with_context(|| say!("It is gone"))?.name.clone();
                if let Some(here) = self.kept_photo(&on, &name) {
                    open_file(&here.display().to_string());
                    return Ok(());
                }
                self.send(&on, Msg::PhotoWant { id })?;
                self.toast(say!("Getting {} from {}", name, self.name_of(&on)));
                self.fetching.push((on, name, Instant::now()));
            }
            Action::ClearTransfers => self.transfers.retain(|(t, _)| {
                matches!(t.state, TransferState::Active | TransferState::Waiting | TransferState::Paused)
            }),
            Action::SetName { name } => {
                let name = name.trim().to_string();
                if name.is_empty() || name == self.settings.name {
                    return Ok(());
                }
                self.settings.name = name.clone();
                self.settings.save(&data_dir());
                self.node.set_name(name);
            }
            Action::Speak { language } => {
                settings::speak(&language);
                self.settings.language = language;
                self.settings.save(&data_dir());
            }
            Action::PickDownloadDir => {
                let tx = self.tx.clone();
                let start = self.settings.download_dir.clone();
                tokio::spawn(async move {
                    let d = rfd::AsyncFileDialog::new().set_title(say!("Save received files in")).set_directory(start);
                    if let Some(f) = d.pick_folder().await {
                        let _ = tx.send(Input::Ui(Action::SetDownloadDir { dir: f.path().into() }));
                    }
                });
            }
            Action::SetDownloadDir { dir } => {
                self.settings.download_dir = dir.clone();
                self.settings.save(&data_dir());
                self.node.set_download_dir(dir.display().to_string());
            }
            Action::ToggleClipboard => self.toggle(|s| &mut s.sync_clipboard),
            Action::ToggleNotifications => self.toggle(|s| &mut s.show_notifications),
            Action::TogglePauseOnCall => self.toggle(|s| &mut s.pause_on_call),
            Action::ToggleLowBatteries => self.toggle(|s| &mut s.low_batteries),
            Action::ToggleJustType => self.toggle(|s| &mut s.just_type),
            Action::JustType => {
                if let Some(ui) = &self.ui {
                    ui.just_type();
                }
            }
            Action::Tell { text } => self.popup(Popup { tag: "said".into(), title: text, ..Default::default() }),
            Action::ToggleTakeDrags => self.toggle(|s| &mut s.take_drags),
            Action::ToggleWifiAwake => self.keep_awake(self.radio.awake != Some(true)),
            Action::ToggleTellNews => {
                self.toggle(|s| &mut s.tell_news);
                self.listen_for_news();
            }
            Action::ToggleFromAnywhere => {
                self.toggle(|s| &mut s.from_anywhere);
                self.node.set_away(self.settings.from_anywhere);
            }
            Action::ToggleUnlockByPhone => self.toggle(|s| &mut s.unlock_by_phone),
            Action::LockWithout { phone, on } => self.lock_without(phone, on),
            Action::LetStart(s) => {
                self.settings.starts.retain(|o| o.id != s.id);
                self.settings.starts.push(s);
                self.starts_changed();
            }
            Action::NoLongerStart { id } => {
                self.settings.starts.retain(|o| o.id != id);
                self.starts_changed();
            }
            Action::TogglePhoneSpeaker => {
                self.toggle(|s| &mut s.phone_speaker);
                self.keep_sound_on_phones();
            }
            Action::ToggleCoverColors => self.toggle(|s| &mut s.cover_colors),
            Action::TogglePhotosFirst => {
                self.toggle(|s| &mut s.photos_first);
                if self.settings.photos_first {
                    Box::pin(self.act(Action::GlanceAtPhotos)).await?;
                } else {
                    self.toast(say!("In the settings you can show them again."));
                }
            }
            Action::Size(percent) => {
                self.settings.size = percent;
                self.settings.save(&data_dir());
            }
            Action::SeeScreen { on } => self.see_screen(on)?,
            Action::SeeCamera { on } => self.see_camera(on)?,
            Action::PutBeside { id, side } => self.put_beside(&id, side),
            Action::LetGoOver => self.let_go_over(),
            Action::SetUpCamera { off } => self.set_up_camera(off, None),
            Action::CameraOn => self.camera_on(),
            Action::CameraOff => self.camera_off(),
            Action::MicrophoneOn => self.microphone_on(),
            Action::MicrophoneOff => self.microphone_off(),
            Action::UseMicrophone { of, on } => self.use_microphone(of, on)?,
            Action::PlayAlong { on, yes } => self.play_along(on, yes)?,
            Action::NoLongerAlong => self.no_longer_with(),
            Action::ToggleMicrophones => {
                self.toggle(|s| &mut s.microphones);
                self.look_at_microphones();
            }
            Action::ShowScreen { to } => self.offer(Parcel::Screen, to)?,
            Action::AddMonitor { on } => self.add_monitor(on)?,
            Action::ShowInCall => self.show_in_call()?,
            Action::AnswerScreen { id, yes } => self.answer_screen(&id, yes)?,
            Action::StopShowing => self.stop_showing(),
            Action::StopLending => self.stop_lending(),
            Action::LendCamera { id } => self.choose_lens(id.as_deref()),
            Action::CloseScreen { id } => self.close_screen(&id),
            Action::BeDisplay => self.be_display()?,
            Action::AnswerDisplay { yes } => self.answer_display(yes),
            Action::NoDisplay => self.end_display(None),
            Action::DisplaySettings => programs::open("ms-settings:project")?,
            Action::AskHands { id } => self.ask_hands(id)?,
            Action::HearScreen { id, on } if self.hear_display(&id, on) => {}
            Action::HearScreen { id, on } => {
                self.settings.hear_screens = on;
                self.settings.save(&data_dir());
                self.hear_screen(&id, on)?;
            }
            Action::DismissToast => self.toast = None,
        }
        Ok(())
    }

    fn starts_changed(&mut self) {
        self.settings.save(&data_dir());
        self.tell_offered();
        self.look_at_programs();
    }

    fn toggle(&mut self, f: impl Fn(&mut Settings) -> &mut bool) {
        let v = f(&mut self.settings);
        *v = !*v;
        self.settings.save(&data_dir());
    }

    async fn on_request(&mut self, q: Request, reply: Reply) {
        if let Request::Camera { off } = q {
            // Answered once somebody has typed a password, or not.
            return self.set_up_camera(off, Some(reply));
        }
        let r: Result<Value> = async {
            let act = match q {
                Request::Camera { .. } => unreachable!("answered above"),
                Request::Status => return Ok(serde_json::to_value(self.view())?),
                Request::Pair { target: None } => {
                    self.act(Action::StartPairing).await?;
                    return Ok(self.pairing.link.clone().into());
                }
                Request::Pair { target: Some(t) } => {
                    self.act(Action::PairText { text: t }).await?;
                    if let Some(e) = self.pairing.error.take() {
                        bail!(e);
                    }
                    return Ok(Value::Null);
                }
                // Also what file managers run, so it asks like the window does.
                Request::Send { paths, to: None } => Action::SendPaths { paths, to: None },
                Request::Send { paths, to } => {
                    let peer = self.peer_named(to.as_deref())?;
                    return Ok(self.send_paths(peer, paths)?.into());
                }
                Request::Open { url, to } => {
                    if !handoff::is_safe_to_open(&url) {
                        bail!(say!("Only web links can be opened on another device"));
                    }
                    let Some(to) = to else {
                        self.offer(Parcel::Page { url, title: String::new() }, None)?;
                        return Ok(Value::Null);
                    };
                    let peer = self.peer_named(Some(&to))?;
                    if !self.online().any(|p| p.id == peer) {
                        bail!(say!("{} is not reachable right now", self.name_of(&peer)));
                    }
                    self.send_link(peer, url, String::new());
                    return Ok(Value::Null);
                }
                Request::Contacts { query } => {
                    self.act(Action::FindContacts { query }).await?;
                    // Answered when the phone does; see `on_message`.
                    return Err(anyhow!("later"));
                }
                Request::Media { action, on } => {
                    let action = match action.as_str() {
                        "play-pause" => MediaAction::PlayPause,
                        "next" => MediaAction::Next,
                        "previous" => MediaAction::Previous,
                        s => MediaAction::Seek {
                            position_ms: s.parse::<u64>().with_context(|| say!("Use play-pause, next, previous or a number of seconds"))? * 1000,
                        },
                    };
                    let on = on.map(|n| self.peer_named(Some(&n))).transpose()?;
                    let found = match on {
                        Some(id) => self.there.get(&id).and_then(|v| best(v)).map(|p| p.player.id.clone()).map(|p| (Some(id), p)),
                        None => self.meant(),
                    };
                    let (on, player) = found.with_context(|| say!("Nothing is playing"))?;
                    Action::Media { on, player, action }
                }
                Request::Copy { text, to: Some(to) } => {
                    self.send(&self.peer_named(Some(&to))?, Msg::Clipboard { text })?;
                    return Ok(Value::Null);
                }
                Request::Copy { text, to: None } => {
                    self.online().next().with_context(|| say!("No device is reachable right now"))?;
                    self.node.broadcast(Msg::Clipboard { text });
                    return Ok(Value::Null);
                }
                Request::Ring { off: true, device } => {
                    self.send(&self.peer_named(device.as_deref())?, Msg::Ring { on: false })?;
                    return Ok(Value::Null);
                }
                Request::Unpair { device } => Action::Unpair { id: self.peer_named(Some(&device))? },
                Request::Ring { off: false, device } => Action::Ring { peer: Some(self.peer_named(device.as_deref())?) },
                Request::Do { what, on } => {
                    let on = self.peer_named(on.as_deref())?;
                    let can = self.abilities.get(&on).map(Vec::as_slice).unwrap_or_default();
                    let is = |a: &&view::Ability| a.id == what || a.name.eq_ignore_ascii_case(&what);
                    let Some(a) = can.iter().find(is) else {
                        let all: Vec<_> = can.iter().map(|a| a.name.as_str()).collect();
                        bail!(say!("With {} one can do this: {}", self.name_of(&on), if all.is_empty() { "nothing".into() } else { all.join(", ") }));
                    };
                    Action::Do { id: a.id.clone(), on }
                }
                Request::Show => Action::Show,
                Request::Type => Action::JustType,
                Request::Continue { player, to } => {
                    let to = to.map(|t| self.peer_named(Some(&t))).transpose()?;
                    Action::ContinueThere { player, to }
                }
                Request::Take { player, from, to: None } => {
                    Action::ContinueHere { from: self.peer_named(from.as_deref())?, player }
                }
                Request::Take { player, from, to: Some(to) } => Action::Pass {
                    from: self.peer_named(from.as_deref())?,
                    player,
                    to: Some(self.peer_named(Some(&to))?),
                },
                Request::Confirm { yes } => Action::ConfirmCode { yes },
                Request::Reply { chat, text } => Action::Reply { chat, text },
                Request::Sms { number, text } => Action::Sms { number, text },
                Request::Call { number } => Action::Dial { number },
                Request::Answer => Action::Answer,
                Request::Hangup => Action::Hangup,
                Request::Talk { back } => Action::Talk { here: !back },
                Request::Mute => Action::Mute,
                Request::Ls { path, on } => {
                    let on = self.peer_named(on.as_deref())?;
                    Action::Browse { on, path: path.unwrap_or_default() }
                }
                Request::Find { name, path, on } => {
                    // Without a name for it, all of them look.
                    let all = on.is_none() && path.is_none();
                    let on = if all { String::new() } else { self.peer_named(on.as_deref())? };
                    Box::pin(self.act(Action::Browse { on, path: path.unwrap_or_default() })).await?;
                    Action::FindInFolder { text: name }
                }
                Request::Get { path, on } => {
                    let on = self.peer_named(on.as_deref())?;
                    self.send(&on, Msg::FileWant { path })?;
                    return Ok(Value::Null);
                }
                Request::See { device, camera: false } => Action::SeeScreen { on: self.peer_named(device.as_deref())? },
                Request::See { device, camera: true } => Action::SeeCamera { on: self.peer_named(device.as_deref())? },
                Request::Beside { side, device } => Action::PutBeside { id: self.peer_named(device.as_deref())?, side },
                Request::Display { stop: false } => Action::BeDisplay,
                Request::Display { stop: true } => Action::NoDisplay,
                Request::Monitor { device } => Action::AddMonitor { on: self.peer_named(device.as_deref())? },
                Request::Screen { stop: true, .. } => Action::StopShowing,
                Request::Screen { call: true, .. } => Action::ShowInCall,
                Request::Screen { to, .. } => {
                    Action::ShowScreen { to: to.map(|t| self.peer_named(Some(&t))).transpose()? }
                }
                Request::Share { dir, changes } => Action::ShareFolder { dir, changes: Some(changes) },
                Request::Folders { device, off } => {
                    let on = self.peer_named(device.as_deref())?;
                    if off { Action::NoShelf { on: Some(on) } } else { Action::ShowShelf { on: Some(on) } }
                }
                Request::Keep { device, off } => Action::KeepPhotos { of: self.peer_named(device.as_deref())?, on: !off },
                Request::Microphone { device, off } => Action::UseMicrophone { of: self.peer_named(device.as_deref())?, on: !off },
                Request::Allow { name: None, .. } => {
                    let all = self.settings.starts.iter().map(|s| json!({ "name": s.name, "command": s.command }));
                    return Ok(all.collect());
                }
                Request::Allow { name: Some(name), no: true, .. } => {
                    let known = self.settings.starts.iter().find(|s| s.name.eq_ignore_ascii_case(&name));
                    Action::NoLongerStart { id: known.with_context(|| say!("Your devices could not start {} anyway", name))?.id.clone() }
                }
                Request::Allow { name: Some(name), command, .. } => Action::LetStart(match command {
                    Some(c) => Start { id: name.clone(), name, command: Some(c) },
                    None => {
                        let all = programs::all();
                        let p = all.iter().find(|p| p.name.eq_ignore_ascii_case(&name) || p.id == name);
                        let p = p.with_context(|| say!("There is no program called {}. Is it a command? Then add --command", name))?;
                        Start { id: p.id.clone(), name: p.name.clone(), command: None }
                    }
                }),
                Request::Photo { name } => Action::GetPhoto { name },
                Request::Everywhere { on: None, off: true } if !self.along_view().with.is_empty() => Action::NoLongerAlong,
                Request::Everywhere { on, off } => Action::PlayAlong { on: on.map(|o| self.peer_named(Some(&o))).transpose()?, yes: !off },
                Request::Volume { percent, on } => Action::SetVolume { on: self.peer_named(on.as_deref())?, percent },
                Request::Quit => {
                    let _ = self.tx.send(Input::Ui(Action::Quit));
                    return Ok(Value::Null);
                }
            };
            self.act(act).await?;
            Ok(Value::Null)
        }
        .await;
        match r {
            Err(e) if e.to_string() == "later" => self.contact_reply = Some(reply),
            r => {
                let _ = reply.send(r.map_err(|e| format!("{e:#}")));
            }
        }
    }

    // View

    fn view(&self) -> View {
        let media = |p: &LocalPlayer, art: Option<Arc<Vec<u8>>>| {
            let q = p.now();
            Media {
                id: q.id,
                app: q.app,
                title: q.title,
                artist: q.artist,
                playing: q.playing,
                position_ms: q.position_ms,
                duration_ms: q.duration_ms,
                can_seek: q.can_seek,
                can_next: q.can_next,
                can_previous: q.can_previous,
                speed: q.speed,
                art,
            }
        };
        let device = |p: &Peer| Device {
            id: p.id.clone(),
            name: p.name.clone(),
            kind: kind_name(p.kind).into(),
            online: p.status == PeerStatus::Connected,
            battery: p.battery,
            charging: p.charging,
            signal: p.signal.as_ref().map(|s| (s.bars, s.kind.clone())),
            camera: p.camera,
            microphone: self.microphone_of(&p.id).0,
            hears: self.microphone_of(&p.id).1,
            bluetooth: p.bluetooth,
            outside: p.outside,
            volume: self.volumes.get(&p.id).copied(),
            abilities: self.abilities.get(&p.id).cloned().unwrap_or_default(),
            side: self.settings.beside.get(&p.id).copied(),
            monitor: self.is_monitor(&p.id),
            lends: self.lends(&p.id),
            folder: self.settings.shelves.contains(&p.id).then(|| self.shelf(&p.id)).flatten().map(Into::into),
            media: self
                .there
                .get(&p.id)
                .and_then(|v| best(v))
                .map(|m| media(m, m.player.art.clone().map(Arc::new))),
        };
        let mut here: Vec<Media> = self
            .ordered()
            .into_iter()
            .map(|p| media(p, p.art_url.as_ref().and_then(|u| self.art.get(u)).cloned().flatten()))
            .collect();
        here.sort_by_key(|m| !m.playing);
        let mut devices: Vec<Device> = self.paired().map(device).collect();
        devices.sort_by_key(|d| (!d.online, d.name.to_lowercase()));
        let mut photos: Vec<Photo> = self.photos.values().flatten().flatten().cloned().collect();
        photos.sort_by_key(|p| std::cmp::Reverse(p.taken_ms));
        photos.truncate(MAX_PHOTOS);
        // Saying where something comes from is noise while there is only one place.
        let several = phones(&self.peers).count() > 1;
        let source = |peer: &str| if several { self.name_of(peer) } else { String::new() };
        View {
            devices,
            adds: portal::adds(),
            folder: self.folder.clone().filter(|f| f.on.is_empty() || self.paired().any(|p| p.id == f.on)).map(|mut f| {
                if f.on.is_empty() {
                    // Nobody waits for one that has gone.
                    f.waits = self.online().filter(|p| f.waits.contains(&p.id)).map(|p| p.name.clone()).collect();
                    if f.waits.is_empty() && !f.looks_here {
                        f.entries.get_or_insert_default();
                    }
                    return f;
                }
                // No answer will come from a device that is away.
                if f.entries.is_none() && !self.online().any(|p| p.id == f.on) {
                    f.problem = Some(say!("{} is out of reach", f.device));
                }
                f
            }),
            calls_need: self.calls_need.clone().filter(|_| !self.phone_to_talk().is_some_and(|p| self.way_to(&p.id).is_some())),
            calls_need_at: self.calls_need_at,
            photos,
            no_photos: self
                .photos
                .iter()
                .filter(|(_, p)| p.is_none())
                .map(|(id, _)| self.name_of(id))
                .collect(),
            keeps: self.keeps(),
            carried: self.carried(),
            nearby: self.peers.iter().filter(|p| p.status == PeerStatus::Nearby).map(device).collect(),
            phone: self.phone().map(|p| p.id.clone()),
            here,
            sending: self.sending.as_ref().map(|p| Sending {
                title: match p {
                    Parcel::Files { paths } => match paths.as_slice() {
                        [one] => say!("Send {} to", one.file_name().unwrap_or_default().to_string_lossy()),
                        many => say!("Send {} files to", many.len()),
                    },
                    Parcel::Page { title, .. } if !title.is_empty() => say!("Open {} on", title),
                    Parcel::Page { .. } => say!("Open the page on"),
                    Parcel::Screen => say!("Show this screen on"),
                    Parcel::Media { from, player } => match self.plays_on(from.as_deref(), player.as_deref()) {
                        Some(p) if !p.player.title.is_empty() => say!("Continue {} on", p.player.title),
                        _ => say!("Continue on"),
                    },
                },
                to: targets(&self.peers, p).iter().map(|t| t.id.clone()).collect(),
            }),
            chats: {
                // The last one written in, by anyone, comes first.
                let mut v: Vec<_> = self.chats.iter().collect();
                v.sort_by_key(|c| std::cmp::Reverse(c.chat.lines.last().map_or(0, |l| l.time_ms)));
                v.into_iter().map(|c| Chat { device: source(&c.peer), ..c.chat.clone() }).collect()
            },
            alerts: self
                .alerts
                .iter()
                .map(|(peer, n)| Alert {
                    key: format!("{peer}|{}", n.key),
                    device: source(peer),
                    app: n.app.clone(),
                    title: n.title.clone(),
                    text: n.text.clone(),
                    time_ms: n.time_ms,
                    actions: n.actions.iter().filter(|a| !a.reply).map(|a| (a.id.clone(), a.title.clone())).collect(),
                    icon: n.icon.clone().map(Arc::new),
                })
                .collect(),
            transfers: self.transfers.iter().map(|(t, _)| self.transfer_view(t)).collect(),
            call: self.call().map(|(phone, c)| Call { others: self.call_places(phone), ..c.clone() }),
            contacts: self.contacts.clone(),
            pairing: self.pairing_view(),
            toast: self.toast.as_ref().map(|t| t.1.clone()),
            screen_asked: self.screen_asked(),
            asked_for: self.asked_for(),
            asked_id: self.asked_id(),
            screen_shown: self.screen_shown(),
            screen_added: self.only_added(),
            camera_shown: self.camera_shown(),
            camera_heard: self.camera_heard(),
            lenses: self.lenses(),
            screen_away: self.screen_away(),
            screen_heard: self.screen_heard(),
            screen_used: self.screen_used(),
            desktop_asks: self.screens.desktop_asks,
            display: self.display_view(),
            camera: self.camera_use(),
            microphone: self.microphone_use(),
            along: self.along_view(),
            settings: SettingsView {
                language: self.settings.language.clone(),
                spoken: wunoo_core::words::spoken(),
                name: self.settings.name.clone(),
                kind: kind_name(own_kind()).into(),
                download_dir: self.settings.download_dir.display().to_string(),
                sync_clipboard: self.settings.sync_clipboard,
                show_notifications: self.settings.show_notifications,
                tell_news: self.settings.tell_news,
                pause_on_call: self.settings.pause_on_call,
                low_batteries: self.settings.low_batteries,
                microphones: self.settings.microphones,
                take_drags: self.settings.take_drags,
                just_type: self.settings.just_type,
                unlock_by_phone: self.settings.unlock_by_phone,
                phone_speaker: self.settings.phone_speaker,
                cover_colors: self.settings.cover_colors,
                photos_first: self.settings.photos_first,
                size: self.settings.size,
                wifi_awake: self.radio.awake,
                from_anywhere: self.settings.from_anywhere,
                door: self.node.door(),
                shared_folder: self.settings.shared_folder.as_ref().map(|d| d.display().to_string()),
                shared_changes: self.settings.shared_changes,
                may: self.reaching.may,
                starts: self.settings.starts.iter().map(|s| view::Start {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    command: s.command.clone().unwrap_or_default(),
                    picture: self.pictures.get(&s.id).cloned(),
                }).collect(),
                browser_connected: self.browser.is_some(),
                camera_ready: self.camera.set_up().0,
                camera_busy: self.camera.set_up().1,
            },
        }
    }

    fn transfer_view(&self, t: &TransferUpdate) -> Transfer {
        let name = self.name_of(&t.peer);
        let (state, detail) = match t.state {
            TransferState::Waiting => ("waiting", say!("Starts when {} is back", name)),
            TransferState::Paused => ("paused", say!("Paused at {} of {}, resumes by itself", size(t.done_bytes), size(t.total_bytes))),
            TransferState::Active => {
                let left = t.total_bytes.saturating_sub(t.done_bytes);
                let eta = if t.bytes_per_second > 0 { left / t.bytes_per_second } else { 0 };
                let mut d = say!("{} of {}", size(t.done_bytes), size(t.total_bytes));
                if t.bytes_per_second > 0 {
                    d += &format!(", {}/s", size(t.bytes_per_second));
                }
                if eta >= 3 {
                    d += &say!(", {} left", duration(eta));
                }
                ("active", d)
            }
            TransferState::Done => ("done", match t.direction {
                Direction::Outgoing => say!("{} sent to {}", size(t.total_bytes), name),
                Direction::Incoming => say!("{} from {}", size(t.total_bytes), name),
            }),
            TransferState::Failed => ("failed", t.error.clone().unwrap_or(say!("It did not work"))),
            TransferState::Cancelled => ("cancelled", say!("Cancelled")),
        };
        Transfer {
            id: t.id.clone(),
            title: t.title.clone(),
            outgoing: t.direction == Direction::Outgoing,
            state: state.into(),
            progress: if t.state == TransferState::Done { 1.0 }
                else if t.total_bytes == 0 { 0.0 }
                else { t.done_bytes as f32 / t.total_bytes as f32 },
            detail,
            saved: t.saved.clone(),
        }
    }

    fn render(&mut self, force: bool) {
        let Some(ui) = &self.ui else { return };
        let v = self.view();
        if force || v != self.last_view {
            ui.update(v.clone());
            self.last_view = v;
        }
    }
}

fn is_online(p: &Peer) -> bool {
    p.status == PeerStatus::Connected
}

fn paired(peers: &[Peer]) -> impl Iterator<Item = &Peer> {
    peers.iter().filter(|p| p.status != PeerStatus::Nearby)
}

/// Those that can make calls. An unfolded phone calls itself a tablet.
fn phones(peers: &[Peer]) -> impl Iterator<Item = &Peer> {
    let of = move |k| paired(peers).filter(move |p| p.kind == k);
    of(DeviceKind::Phone).chain(of(DeviceKind::Tablet))
}

/// The one chosen for calls, unless it is away and another is not.
fn phone<'a>(peers: &'a [Peer], chosen: Option<&str>) -> Option<&'a Peer> {
    let chosen = phones(peers).find(|p| chosen == Some(p.id.as_str()));
    let here = chosen.filter(|p| is_online(p)).or_else(|| phones(peers).find(|p| is_online(p)));
    here.or(chosen).or_else(|| phones(peers).next())
}

/// For the command line, where nobody can be asked.
fn named(peers: &[Peer], name: Option<&str>) -> Result<String> {
    let Some(n) = name else {
        let all: Vec<_> = paired(peers).collect();
        let online: Vec<_> = all.iter().copied().filter(|p| is_online(p)).collect();
        return match (all.as_slice(), online.as_slice()) {
            ([], _) => bail!(say!("Pair a device first")),
            ([p], _) | (_, [p]) => Ok(p.id.clone()),
            (some, _) => {
                let names: Vec<_> = some.iter().map(|p| p.name.as_str()).collect();
                bail!(say!("Say which device: {}", names.join(", ")))
            }
        };
    };
    // Two of them may have the same name, such as an old phone and the one after it.
    paired(peers)
        .filter(|p| p.name.eq_ignore_ascii_case(n) || p.id == n)
        .max_by_key(|p| is_online(p))
        .map(|p| p.id.clone())
        .with_context(|| say!("No paired device is called {}", n))
}

/// Where a parcel could go, reachable devices first.
fn targets<'a>(peers: &'a [Peer], p: &Parcel) -> Vec<&'a Peer> {
    let from = if let Parcel::Media { from, .. } = p { from.as_deref() } else { None };
    // Files wait for a device that is away; the rest is about now.
    let waits = matches!(p, Parcel::Files { .. });
    let mut v: Vec<_> = paired(peers)
        .filter(|t| Some(t.id.as_str()) != from && (waits || is_online(t)))
        .collect();
    v.sort_by_key(|t| !is_online(t));
    v
}

fn start(s: &Start) -> Result<()> {
    match &s.command {
        Some(line) => programs::command(line).with_context(|| say!("It does not start: {}", s.name)),
        None => programs::find(&s.id).with_context(|| say!("It is not there any more: {}", s.name))?.start(),
    }
}

/// What a device is about: what plays, or else what was there first.
fn best(v: &[LocalPlayer]) -> Option<&LocalPlayer> {
    v.iter().find(|p| p.player.playing).or(v.first())
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn open_file(path: &str) {
    // Tests run without programs to open things with.
    if std::env::var_os("WUNOO_DRY_OPEN").is_some() {
        tracing::info!("would open {path}");
    } else if let Err(e) = programs::open(path) {
        tracing::warn!("cannot open {path}: {e}");
    }
}

/// Covers are shown at a few hundred pixels at most; sending more wastes the link.
fn shrink(bytes: &[u8]) -> Option<Vec<u8>> {
    let small = image::load_from_memory(bytes).ok()?.thumbnail(400, 400).to_rgb8();
    let mut out = std::io::Cursor::new(vec![]);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82).encode_image(&small).ok()?;
    Some(out.into_inner())
}

/// What is in the file, as a small square.
async fn preview_in_turn(root: PathBuf, path: String) -> Vec<u8> {
    // Whoever scrolls through a thousand pictures must not keep this computer busy.
    static FEW: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _turn = FEW.acquire().await;
    let image = tokio::task::spawn_blocking(move || preview(&folders::file(&root, &path).ok()?)).await;
    image.ok().flatten().unwrap_or_default()
}

fn preview(file: &Path) -> Option<Vec<u8>> {
    // Pages begin at the top.
    let page = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    small(file, |all| square(all, page && all.height() > all.width()))
}

/// What is in the file, all of it, and at most `side` wide and high.
fn small_picture(file: &Path, side: u32) -> Option<Vec<u8>> {
    small(file, |all| if all.width().max(all.height()) > side { all.thumbnail(side, side) } else { all.clone() })
}

/// As a JPEG, made smaller with `shrink`.
fn small(file: &Path, shrink: impl Fn(&image::DynamicImage) -> image::DynamicImage) -> Option<Vec<u8>> {
    let made = || Some(shrink(&image::load_from_memory(&thumbs::picture(file)?).ok()?));
    let mut small = picture(file, &shrink).or_else(made)?.to_rgba8();
    // Where one could see through it is white.
    for p in small.pixels_mut() {
        let a = u32::from(p[3]);
        p.0[..3].iter_mut().for_each(|c| *c = ((u32::from(*c) * a + 255 * (255 - a)) / 255) as u8);
    }
    let small = image::DynamicImage::from(small).to_rgb8();
    let mut out = std::io::Cursor::new(vec![]);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80).encode_image(&small).ok()?;
    Some(out.into_inner())
}

/// One of the pictures we read ourselves, the right way up.
fn picture(file: &Path, shrink: impl Fn(&image::DynamicImage) -> image::DynamicImage) -> Option<image::DynamicImage> {
    use image::ImageDecoder;
    let mut d = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let up = d.orientation().ok()?;
    let mut small = shrink(&image::DynamicImage::from_decoder(d).ok()?);
    small.apply_orientation(up);
    Some(small)
}

fn square(all: &image::DynamicImage, top: bool) -> image::DynamicImage {
    let side = all.width().min(all.height());
    let (x, y) = ((all.width() - side) / 2, if top { 0 } else { (all.height() - side) / 2 });
    all.crop_imm(x, y, side, side).thumbnail_exact(144, 144)
}

fn clean_number(s: &str) -> Result<String> {
    let n: String = s.chars().filter(|c| c.is_ascii_digit() || "+*#,;".contains(*c)).collect();
    if n.chars().filter(char::is_ascii_digit).count() < 2 {
        bail!(say!("Enter a phone number"));
    }
    Ok(n)
}

pub fn size(b: u64) -> String {
    let units = ["bytes", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut u = 0;
    while v >= 1000.0 && u < 4 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 || v >= 100.0 { format!("{v:.0} {}", units[u]) } else { format!("{v:.1} {}", units[u]) }
}

fn duration(s: u64) -> String {
    match s {
        0..60 => say!("{} seconds", s),
        60..120 => say!("a minute"),
        120..3600 => say!("{} minutes", s / 60),
        _ => say!("{} h {} min", s / 3600, s / 60 % 60),
    }
}

fn open_link(url: &str) -> std::io::Result<()> {
    if std::env::var_os("WUNOO_DRY_OPEN").is_some() {
        tracing::info!("would open {url}");
        return Ok(());
    }
    programs::open(url)
}

/// Where to read more of a conversation than its notifications carry.
fn chat_on_web(app_id: &str, chat_id: &str) -> Option<String> {
    let url = match app_id {
        "com.whatsapp" | "com.whatsapp.w4b" => {
            // One-to-one chats are identified by the phone number.
            let number = chat_id
                .strip_suffix("@s.whatsapp.net")
                .filter(|n| (7..=15).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()));
            return Some(match number {
                Some(n) => format!("https://web.whatsapp.com/send?phone={n}"),
                None => "https://web.whatsapp.com/".into(),
            });
        }
        "org.telegram.messenger" | "org.telegram.messenger.web" => "https://web.telegram.org/",
        "com.google.android.apps.messaging" => "https://messages.google.com/web/",
        "com.facebook.orca" => "https://www.messenger.com/",
        "com.instagram.android" => "https://www.instagram.com/direct/inbox/",
        "com.discord" => "https://discord.com/channels/@me",
        "com.Slack" => "https://app.slack.com/client",
        _ => return None,
    };
    Some(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(name: &str, kind: DeviceKind, status: PeerStatus) -> Peer {
        Peer { id: format!("id-{name}"), name: name.into(), kind, os: String::new(), status, battery: None, charging: false, signal: None, camera: false, along: false, microphone: false, bluetooth: false, outside: false }
    }

    fn home() -> Vec<Peer> {
        vec![
            peer("Stranger", DeviceKind::Phone, PeerStatus::Nearby),
            peer("Old phone", DeviceKind::Phone, PeerStatus::Offline),
            peer("Phone", DeviceKind::Phone, PeerStatus::Connected),
            peer("Laptop", DeviceKind::Laptop, PeerStatus::Connected),
        ]
    }

    #[test]
    fn only_files_wait_for_a_device_that_is_away() {
        let names = |p: Parcel| targets(&home(), &p).iter().map(|t| t.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(Parcel::Files { paths: vec![] }), ["Phone", "Laptop", "Old phone"]);
        assert_eq!(names(Parcel::Media { from: None, player: None }), ["Phone", "Laptop"]);
        // Nothing goes back to where it already plays, nor to a device that is not paired.
        assert_eq!(names(Parcel::Media { from: Some("id-Phone".into()), player: None }), ["Laptop"]);
    }

    #[test]
    fn a_command_names_its_device_unless_there_is_only_one() {
        let all = home();
        assert_eq!(named(&all, Some("laptop")).unwrap(), "id-Laptop");
        assert!(named(&all, Some("Stranger")).is_err());
        assert_eq!(named(&all, None).unwrap_err().to_string(), "Say which device: Old phone, Phone, Laptop");
        // The only one in reach, or the only one there is, needs no name.
        assert_eq!(named(&all[..3], None).unwrap(), "id-Phone");
        assert_eq!(named(&all[..2], None).unwrap(), "id-Old phone");
        assert!(named(&all[..1], None).is_err());
    }

    #[test]
    fn calls_use_the_chosen_phone_while_it_is_there() {
        let mut all = home();
        let used = |all: &[Peer], c: Option<&str>| phone(all, c).map(|p| p.name.clone());
        assert_eq!(used(&all, Some("id-Old phone")).as_deref(), Some("Phone"));
        assert_eq!(used(&all, Some("id-Laptop")).as_deref(), Some("Phone"));
        all[1].status = PeerStatus::Connected;
        assert_eq!(used(&all, Some("id-Old phone")).as_deref(), Some("Old phone"));
        assert_eq!(used(&all[3..], None), None);
    }

    #[test]
    fn numbers_are_cleaned_before_dialling() {
        assert_eq!(clean_number("+258 84 (123) 45-67").unwrap(), "+258841234567");
        assert!(clean_number("abc").is_err());
    }

    #[test]
    fn sizes_read_naturally() {
        assert_eq!(size(12), "12 bytes");
        assert_eq!(size(1_500_000), "1.5 MB");
        assert_eq!(size(250_000_000), "250 MB");
    }

    #[test]
    fn whatsapp_opens_the_right_chat() {
        let web = |id| super::chat_on_web("com.whatsapp", id).unwrap();
        assert_eq!(web("34600111222@s.whatsapp.net"), "https://web.whatsapp.com/send?phone=34600111222");
        for other in ["120363041234567890@g.us", "x&y@s.whatsapp.net", ""] {
            assert_eq!(web(other), "https://web.whatsapp.com/");
        }
        assert_eq!(super::chat_on_web("org.example.chat", ""), None);
    }
}
