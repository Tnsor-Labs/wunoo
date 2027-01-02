//! Connects the window to the application: views in, actions out.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::Result;
use slint::{
    ComponentHandle, GraphicsAPI, Image, Model, ModelRc, RenderingState, Rgba8Pixel, SharedPixelBuffer, SharedString,
    Timer, TimerMode, VecModel, Weak,
    LogicalSize, winit_030::{
        EventResult, WinitWindowAccessor,
        winit::{self, event::WindowEvent, raw_window_handle::{HasWindowHandle, RawWindowHandle}},
    },
};
use tokio::sync::mpsc::UnboundedSender;
use wunoo_core::{Door, Hand, MediaAction, MouseButton, Shut, Viewer, screen::hand, words, say};

use crate::{
    app::{Action, Input}, kept::Still, popup::Popup, settings::{Settings, Start, data_dir}, side::Side,
    system::{display::Way, pinch, portal, reach::{self, May}, screen::{Eyes, Glass, Shot}},
    view::{self, Needs, View},
};

mod anywhere;
mod flights;
#[cfg(debug_assertions)]
pub mod gallery;
mod keys;
mod programs;
mod size;
mod tray;
mod usb;
mod wishes;

pub use flights::{Crossing, What};

slint::include_modules!();

/// A screen, or a camera, of another device that is to be seen here.
pub struct Sight {
    pub id: String,
    pub peer: String,
    pub device: String,
    pub kind: &'static str,
    pub camera: bool,
    /// This is a monitor more for that device: over all of this screen from the beginning, and with the pointer in
    /// the picture.
    pub monitor: bool,
    /// It is a phone that uses this computer as a wireless display, and hears the mouse and the
    /// keyboard this way.
    pub way: Option<Way>,
}

#[derive(Clone)]
pub struct Handle(Weak<MainWindow>);

pub struct Window {
    win: MainWindow,
    _timer: Timer,
}

#[derive(Default)]
struct Screen {
    tx: Option<UnboundedSender<Input>>,
    view: View,
    at: Option<Instant>,
    /// Where the last skip went. The next one starts there, before the player has answered.
    skipped: Option<(Instant, u64)>,
    images: HashMap<u64, Image>,
    tints: HashMap<u64, Option<u32>>,
    /// What the covers here and elsewhere lend to the app.
    lends: (Option<u32>, Option<u32>),
    open_chat: String,
    /// Kept across updates, so that a ticking clock does not rebuild what is under
    /// the pointer.
    devices: Rc<VecModel<Device>>,
    folder: Rc<VecModel<FolderRow>>,
    /// The last cover on each device, and since when what plays there has none.
    covers: HashMap<String, (std::sync::Arc<Vec<u8>>, Option<Instant>)>,
    lines: Rc<VecModel<Line>>,
    /// Whose lines these are.
    lines_of: String,
    alerts: Rc<VecModel<AlertRow>>,
    transfers: Rc<VecModel<TransferRow>>,
    /// What was on each device last. It is still to be seen while it leaves.
    last: HashMap<String, Media>,
    /// What can be done with each device. One list for as long as it stays the same, or its
    /// card would be taken for a new one.
    abilities: HashMap<String, (Vec<view::Ability>, ModelRc<Ability>)>,
    programs: programs::Programs,
    wishes: wishes::Wishes,
    flights: flights::Flights,
}

const COVER_WAIT: Duration = Duration::from_millis(1200);

thread_local! {
    static SCREEN: RefCell<Screen> = RefCell::default();
    /// Screens of other devices, by their id.
    static OPEN: RefCell<HashMap<String, Open>> = RefCell::default();
    static SHOWN: RefCell<Option<ShownWindow>> = const { RefCell::new(None) };
    /// What was typed and not sent, for each conversation.
    static DRAFTS: RefCell<HashMap<String, SharedString>> = RefCell::default();
}

impl Handle {
    pub fn update(&self, v: View) {
        let _ = self.0.upgrade_in_event_loop(move |w| {
            SCREEN.with_borrow_mut(|s| s.take_in(&w, v));
        });
    }

    /// Shows that something leaves one device for another.
    pub fn cross(&self, c: Crossing) {
        let _ = self.0.upgrade_in_event_loop(move |w| SCREEN.with_borrow_mut(|s| s.cross(&w, c)));
    }

    /// How somebody sees best.
    pub fn set_sees(&self, s: view::Sees) {
        let _ = self.0.upgrade_in_event_loop(move |w| {
            let theme = w.global::<Theme>();
            (theme.set_moves(s.moves), theme.set_strong(s.strong));
            if size::text(s.text) {
                size::settle_main(w.window());
            }
        });
    }

    pub fn show(&self) {
        let _ = self.0.upgrade_in_event_loop(|w| {
            let _ = w.show();
            fit(&w);
            front(w.window());
        });
    }

    /// The field for everything, over whatever is in front.
    pub fn just_type(&self) {
        let _ = self.0.upgrade_in_event_loop(|w| anywhere::open(&w));
    }

    /// Goes to the messages, and to one conversation if given.
    pub fn open_chat(&self, id: Option<String>) {
        let _ = self.0.upgrade_in_event_loop(move |w| {
            let api = w.global::<Api>();
            if let Some(id) = id {
                api.set_page(Page::Messages);
                api.invoke_select_chat(id.into());
            } else {
                api.set_page(Page::Now);
            }
        });
    }

    /// In front of anything typed since.
    pub fn give_back(&self, chat: String, text: String) {
        let _ = self.0.upgrade_in_event_loop(move |w| {
            DRAFTS.with_borrow_mut(|d| {
                let draft = d.entry(chat).or_default();
                *draft = if draft.is_empty() { text.into() } else { format!("{text}\n{draft}").into() };
            });
            let api = w.global::<Api>();
            api.set_given_back(api.get_given_back() + 1);
        });
    }

    /// A window for the screen of another device, or for its camera, and what fills it.
    /// `hand` does there what is done in it.
    pub fn open_screen(&self, s: Sight, hand: std::sync::Arc<Hand>, tx: UnboundedSender<Input>) -> Result<std::sync::Arc<dyn Viewer>> {
        let look = Look {
            id: s.id.clone(),
            eyes: Default::default(),
            latest: Default::default(),
            begun: false.into(),
            shapes: Default::default(),
            pointer: Default::default(),
            pointed: Default::default(),
            tx: tx.clone(),
        };
        let latest = look.latest.clone();
        self.0.upgrade_in_event_loop(move |w| {
            let win = match ScreenWindow::new() {
                Ok(w) => w,
                Err(e) => return tracing::warn!("no window for a screen: {e}"),
            };
            dress(&win.global::<Theme>(), (None, None));
            win.global::<Theme>().set_moves(w.global::<Theme>().get_moves());
            let (whose, keep, answer) = (s.device.clone(), tx.clone(), tx.clone());
            win.set_device(s.device.into());
            win.set_kind(s.kind.into());
            win.set_camera(s.camera);
            win.set_full(s.monitor);
            win.set_drawn(s.monitor);
            win.set_can_offer(!w.global::<Api>().get_camera_ready());
            let weak = win.as_weak();
            let wireless = s.way.is_some();
            match s.way {
                Some(way) => be_display(&win, way),
                None => accept_drops(win.window(), Some(s.peer), tx.clone(), move |on| if let Some(w) = weak.upgrade() { w.set_dragging(on) }, || None, |_| {}),
            }
            let act = move |a: Action| drop(tx.send(Input::Ui(a)));
            let (ask, offer, stop, hear, open) = (act.clone(), act.clone(), act.clone(), act.clone(), act.clone());
            let id = s.id.clone();
            win.on_ask(move || ask(Action::AskHands { id: id.clone() }));
            let id = s.id.clone();
            win.on_hear(move |on| hear(Action::HearScreen { id: id.clone(), on }));
            win.on_offer(move || offer(Action::SetUpCamera { off: false }));
            let id = s.id.clone();
            win.on_stop(move || stop(Action::CloseScreen { id: id.clone() }));
            let id = s.id.clone();
            win.window().on_close_requested(move || {
                act(Action::CloseScreen { id: id.clone() });
                slint::CloseRequestResponse::HideWindow
            });
            use_from(&win, &hand);
            let (glass, held) = (Rc::new(Cell::new(false)), Held::default());
            draw_below(&win, latest, glass.clone(), held.clone());
            let weak = win.as_weak();
            win.on_see_kept(move || if let Some(w) = weak.upgrade() { open(Action::OpenFile { path: w.get_kept_path().into() }) });
            let (id, now) = (s.id.clone(), held.clone());
            win.on_keep(move || {
                if let Some(still) = now.borrow().as_ref().and_then(|p| still(p, &id, &whose, s.camera)) {
                    let _ = keep.send(Input::Keep(still));
                }
            });
            let weak = win.as_weak();
            win.on_chosen(move |action| if let Some(w) = weak.upgrade() {
                let _ = answer.send(Input::PopupAction { tag: w.get_hint_tag().into(), action: action.into() });
            });
            let _ = win.show();
            if !s.camera && !wireless {
                hear_pinches(win.as_weak());
            }
            OPEN.with_borrow_mut(|o| o.insert(s.id, Open { win, glass, held }));
        })?;
        Ok(std::sync::Arc::new(look))
    }

    /// Whether what is done in the window `id` is done on that device.
    pub fn set_usable(&self, id: &str, on: bool) {
        let id = id.to_string();
        let _ = slint::invoke_from_event_loop(move || {
            OPEN.with_borrow(|o| if let Some(Open { win, .. }) = o.get(&id) {
                win.set_may_ask(!on);
                win.set_usable(on);
            })
        });
    }

    /// Whether that device is heard here. It can be, if this is called.
    pub fn set_sound(&self, id: &str, on: bool) {
        let id = id.to_string();
        let _ = slint::invoke_from_event_loop(move || {
            OPEN.with_borrow(|o| if let Some(Open { win, .. }) = o.get(&id) {
                win.set_hearable(true);
                win.set_heard(on);
                win.set_sound_asked(false);
            })
        });
    }

    /// It is there already, maybe behind others.
    pub fn raise_screen(&self, id: &str) {
        let id = id.to_string();
        let _ = slint::invoke_from_event_loop(move || {
            OPEN.with_borrow(|o| if let Some(Open { win, .. }) = o.get(&id) { front(win.window()) })
        });
    }

    /// A picture of what was in that window is in this file now.
    pub fn kept(&self, s: Still, path: String) {
        let small = s.small(KEPT);
        let _ = slint::invoke_from_event_loop(move || {
            OPEN.with_borrow(|o| if let (Some(Open { win, .. }), Some(p)) = (o.get(&s.id), small) {
                win.set_kept(Image::from_rgba8(SharedPixelBuffer::clone_from_slice(p.as_raw(), p.width(), p.height())));
                win.set_kept_path(path.into());
                win.invoke_was_kept();
            })
        });
    }

    /// Says in that window what would be a message of the desktop otherwise.
    pub fn hint(&self, id: &str, p: &Popup) {
        let (id, p) = (id.to_string(), p.clone());
        let _ = slint::invoke_from_event_loop(move || {
            OPEN.with_borrow(|o| if let Some(Open { win, .. }) = o.get(&id) {
                win.set_hint_tag(p.tag.into());
                win.set_hint_title(p.title.into());
                win.set_hint_text(p.body.into());
                let choices = p.actions.into_iter().map(|(id, label)| Choice { id: id.into(), label: label.into() });
                win.set_choices(ModelRc::new(choices.collect::<VecModel<_>>()));
                win.set_hinted(true);
            })
        });
    }

    pub fn no_hint(&self, tag: &str) {
        let tag = tag.to_string();
        let _ = slint::invoke_from_event_loop(move || {
            OPEN.with_borrow(|o| for Open { win, .. } in o.values().filter(|o| o.win.get_hint_tag() == tag.as_str()) {
                win.set_hinted(false);
            })
        });
    }

    pub fn close_screen(&self, id: &str) {
        let id = id.to_string();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(o) = OPEN.with_borrow_mut(|o| o.remove(&id)) {
                let _ = o.win.hide();
            }
        });
    }

    pub fn quit(&self) {
        let _ = slint::invoke_from_event_loop(|| {
            let _ = slint::quit_event_loop();
        });
    }
}

/// The window for the screen of another device.
struct Open {
    win: ScreenWindow,
    /// It can draw them itself.
    glass: Rc<Cell<bool>>,
    held: Held,
}

/// The picture that is to be seen now.
type Held = Rc<RefCell<Option<Shot>>>;

/// How large those are, at most, that show what was kept.
const KEPT: u32 = 280;

fn still(p: &Shot, id: &str, device: &str, camera: bool) -> Option<Still> {
    let size = p.seen();
    let mut dots = vec![0; size.0 as usize * size.1 as usize * 4];
    p.to_rgba(&mut dots).inspect_err(|e| tracing::warn!("cannot keep a picture: {e:#}")).ok()?;
    Some(Still { id: id.into(), device: device.into(), camera, size, dots: std::sync::Arc::new(dots) })
}

/// Does what is done in the window on the device that it shows. It goes straight there, because
/// whoever does it sees each moment that it takes.
fn use_from(win: &ScreenWindow, by: &std::sync::Arc<Hand>) {
    macro_rules! on {
        ($hook:ident, |$h:ident $(, $p:ident)*| $do:expr) => {{
            let $h = by.clone();
            win.$hook(move |$($p),*| $do);
        }};
    }
    on!(on_go, |h, x, y| h.go(x, y));
    on!(on_touch, |h, x, y, button, down| {
        h.touch(x, y, [MouseButton::Left, MouseButton::Right, MouseButton::Middle][button.clamp(0, 2) as usize], down)
    });
    on!(on_turn, |h, x, y, dx, dy| h.turn(x, y, dx, dy));
    on!(on_hold, |h, with| h.hold(keys::held(with as u8)));
    on!(on_let_go, |h| h.let_go());
    on!(on_key, |h, text, with| keys::press(&h, &text, keys::held(with as u8)));
    on!(on_back, |h| h.press(hand::BACK, 0));
    on!(on_home, |h| h.press(hand::HOME, 0));
    on!(on_apps, |h| h.press(hand::APPS, 0));
}

/// The phone sees a keyboard that is plugged in, so it gets the keys themselves and not what they
/// type. It does not show its own pointer, so the one here looks like it.
fn be_display(win: &ScreenWindow, way: Way) {
    win.set_wireless(true);
    win.set_pointer(Image::from_rgba8(arrow()));
    (win.set_hot_x(2.0), win.set_hot_y(2.0));
    win.set_pointer_shape(1);
    win.window().on_winit_window_event(move |_, e| {
        match e {
            WindowEvent::KeyboardInput { event, is_synthetic, .. } if !event.repeat && !(*is_synthetic && event.state.is_pressed()) => {
                // That one is for the window.
                if let Some(k) = usb::number(event.physical_key).filter(|k| *k != usb::F11) {
                    way.key(k, event.state.is_pressed());
                }
            }
            WindowEvent::Focused(false) => way.no_keys(),
            _ => {}
        }
        EventResult::Propagate
    });
}

/// Black with a white edge.
fn arrow() -> SharedPixelBuffer<Rgba8Pixel> {
    const ROWS: [&str; 18] = [
        "#", "##", "###", "####", "#####", "######", "#######", "########", "#########", "##########", "###########", "############", "#######",
        "###.###", "##..###", "#....###", ".....###", "......##",
    ];
    let black = |x: i32, y: i32| usize::try_from(y - 2).ok().and_then(|y| ROWS.get(y)).zip(usize::try_from(x - 2).ok()).is_some_and(|(r, x)| r.as_bytes().get(x) == Some(&b'#'));
    let mut p = SharedPixelBuffer::<Rgba8Pixel>::new(24, 24);
    for (i, c) in p.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i as i32 % 24, i as i32 / 24);
        let near = (-1..=1).any(|a| (-1..=1).any(|b| black(x + a, y + b)));
        *c = match (black(x, y), near) {
            (true, _) => Rgba8Pixel::new(0, 0, 0, 255),
            (false, true) => Rgba8Pixel::new(255, 255, 255, 255),
            _ => Rgba8Pixel::new(0, 0, 0, 0),
        };
    }
    p
}

/// Two fingers on a touchpad bring closer what is on that device, or take it further away.
fn hear_pinches(win: Weak<ScreenWindow>) {
    let _ = slint::spawn_local(async move {
        let Some(w) = win.upgrade() else { return };
        let Some(id) = w.window().winit_window().await.ok().and_then(|w| number(&w)) else { return };
        let r = pinch::watch(id, move |x, y, by| {
            let _ = win.upgrade_in_event_loop(move |w| {
                let one = w.window().scale_factor();
                w.invoke_pinched(x / one, y / one, by);
            });
        });
        if let Err(e) = r {
            tracing::debug!("two fingers on a touchpad do nothing: {e:#}");
        }
    });
}

/// By which X11 knows the window. With Wayland there is none.
fn number(w: &winit::window::Window) -> Option<u32> {
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(h.window as u32),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}

/// The newest picture, until the window gets to it.
type Latest = std::sync::Arc<parking_lot::Mutex<Option<Shot>>>;

/// Lets the window draw the pictures below everything else in it, if it can. `ready` says so.
fn draw_below(win: &ScreenWindow, latest: Latest, ready: Rc<Cell<bool>>, held: Held) {
    let (mut glass, w) = (None, win.as_weak());
    let r = win.window().set_rendering_notifier(move |state, api| match (state, api) {
        (RenderingState::RenderingSetup, GraphicsAPI::NativeOpenGL { get_proc_address }) => {
            glass = Glass::new(get_proc_address).inspect_err(|e| tracing::warn!("pictures take a detour: {e:#}")).ok();
            ready.set(glass.is_some());
        }
        (RenderingState::BeforeRendering, _) => {
            if let (Some(g), Some(w)) = (&mut glass, w.upgrade()) {
                let new = latest.lock().take();
                let size = w.window().size();
                g.draw(new.as_ref(), (size.width, size.height), w.window().is_fullscreen());
                if new.is_some() {
                    held.replace(new);
                }
            }
        }
        (RenderingState::RenderingTeardown, _) => {
            glass = None;
            ready.set(false);
        }
        _ => {}
    });
    if let Err(e) = r {
        tracing::debug!("pictures are part of the window: {e}");
    }
}

/// Turns the video from another device into pictures in its window.
struct Look {
    id: String,
    eyes: parking_lot::Mutex<Eyes>,
    latest: Latest,
    begun: std::sync::atomic::AtomicBool,
    shapes: std::sync::Arc<parking_lot::Mutex<HashMap<u32, Shape>>>,
    /// Where it is, until the window gets to it.
    pointer: std::sync::Arc<parking_lot::Mutex<Option<(f32, f32, u32)>>>,
    /// The last that was heard of it. On a busy link it overtakes its shape.
    pointed: parking_lot::Mutex<(f32, f32, u32)>,
    tx: UnboundedSender<Input>,
}

/// What a pointer looks like, and the point in it that points.
struct Shape {
    image: SharedPixelBuffer<Rgba8Pixel>,
    hot: (f32, f32),
}

impl Viewer for Look {
    fn on_picture(&self, p: wunoo_core::Picture, last: bool) -> bool {
        let Some(seen) = self.eyes.lock().see(&p, last) else { return false };
        let Some(shot) = seen else { return true };
        if !self.begun.swap(true, std::sync::atomic::Ordering::Relaxed) {
            let _ = self.tx.send(Input::ScreenBegun(self.id.clone()));
        }
        // Otherwise the window has not got to the one before.
        if self.latest.lock().replace(shot).is_none() {
            let (latest, id) = (self.latest.clone(), self.id.clone());
            let _ = slint::invoke_from_event_loop(move || {
                OPEN.with_borrow(|o| if let Some(o) = o.get(&id) { look(o, &latest) })
            });
        }
        true
    }

    fn on_shape(&self, s: wunoo_core::PointerShape) {
        let Ok(p) = image::load_from_memory(&s.png) else { return };
        let p = p.to_rgba8();
        let image = SharedPixelBuffer::clone_from_slice(p.as_raw(), p.width(), p.height());
        self.shapes.lock().insert(s.id, Shape { image, hot: (s.hot_x.into(), s.hot_y.into()) });
        let (x, y, shape) = *self.pointed.lock();
        if shape == s.id {
            self.on_pointer(x, y, shape);
        }
    }

    fn on_pointer(&self, x: f32, y: f32, shape: u32) {
        *self.pointed.lock() = (x, y, shape);
        if self.pointer.lock().replace((x, y, shape)).is_some() {
            return;
        }
        let (pointer, shapes, id) = (self.pointer.clone(), self.shapes.clone(), self.id.clone());
        let _ = slint::invoke_from_event_loop(move || {
            let Some((x, y, shape)) = pointer.lock().take() else { return };
            OPEN.with_borrow(|o| {
                let Some(Open { win: w, .. }) = o.get(&id) else { return };
                draw_now(w);
                w.set_pointer_on(shape != 0);
                if shape == 0 {
                    return;
                }
                (w.set_pointer_x(x), w.set_pointer_y(y));
                if w.get_pointer_shape() != shape as i32
                    && let Some(s) = shapes.lock().get(&shape)
                {
                    w.set_pointer_shape(shape as i32);
                    w.set_pointer(Image::from_rgba8(s.image.clone()));
                    (w.set_hot_x(s.hot.0), w.set_hot_y(s.hot.1));
                }
            })
        });
    }

    fn on_quiet(&self, quiet: bool) {
        let id = self.id.clone();
        let _ = slint::invoke_from_event_loop(move || {
            OPEN.with_borrow(|o| if let Some(o) = o.get(&id) { o.win.set_quiet(quiet) })
        });
    }

    fn on_end(&self) {
        let _ = self.tx.send(Input::ScreenGone(self.id.clone()));
    }
}

/// There is a new picture.
fn look(Open { win: w, glass, held }: &Open, latest: &Latest) {
    let Some((wide, high)) = latest.lock().as_ref().map(|s| (s.width as i32, s.height as i32)) else { return };
    size::settle(w.window());
    // The window has the shape of that screen, also when it is turned.
    let turned = (w.get_wide() > w.get_high()) != (wide > high);
    if !w.get_seen() || turned {
        let one = f64::from(w.window().scale_factor());
        let room = w.window().with_winit_window(|w| w.current_monitor().map(|m| m.size().to_logical::<f32>(one)));
        let room = room.flatten().map_or((1280.0, 720.0), |r| (r.width, r.height));
        let (pw, ph) = (wide as f32, high as f32);
        let scale = (room.0 * 0.8 / pw).min(room.1 * 0.84 / ph).min(1.0);
        w.window().set_size(size::dots(pw * scale, ph * scale, one as f32));
    }
    (w.set_wide(wide), w.set_high(high));
    if glass.get() {
        w.set_picture(Image::default());
    } else {
        let shot = latest.lock().take();
        let picture = shot.as_ref().map(|s| {
            let (w, h) = s.seen();
            let mut p = SharedPixelBuffer::new(w, h);
            s.to_rgba(p.make_mut_bytes()).map(|()| Image::from_rgba8(p))
        });
        if shot.is_some() {
            held.replace(shot);
        }
        match picture {
            Some(Ok(p)) => w.set_picture(p),
            Some(Err(e)) => tracing::warn!("cannot convert a picture: {e:#}"),
            None => {}
        }
    }
    w.set_seen(true);
    draw_now(w);
}

/// If the window asked for it itself, it would first wait for the display.
fn draw_now(w: &ScreenWindow) {
    w.window().with_winit_window(|w| w.request_redraw());
}

/// What the sign says while others see this screen, or through the camera.
fn seen_by(v: &View) -> Option<String> {
    let (screen, camera) = (&v.screen_shown, &v.camera_shown);
    let (s, c) = (and(screen), and(camera));
    // What others can do with the screen, and then with the camera.
    let of_screen = || match (v.screen_heard, v.screen_used) {
        _ if v.screen_added => say!("Second monitor on {}", s),
        (false, false) => say!("{} can see this computer", s),
        (true, false) => say!("{} can see and hear this computer", s),
        (false, true) => say!("{} can see and use this computer", s),
        (true, true) => say!("{} can see, hear and use this computer", s),
    };
    let of_camera = || if v.camera_heard { say!("{} can see and hear what goes on here", c) } else { say!("{} can see through this camera", c) };
    Some(match (screen.is_empty(), camera.is_empty()) {
        (true, true) => return None,
        _ if v.screen_away => {
            let mut all = screen.clone();
            all.extend(camera.iter().filter(|n| !screen.contains(n)).cloned());
            say!("Waiting for {} to come back", and(&all))
        }
        (false, true) => of_screen(),
        (true, false) => of_camera(),
        _ => format!("{}. {}", of_screen(), of_camera()),
    })
}

/// "Ana, Ben and Cleo".
fn and(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => say!("{} and {}", most.join(", "), last),
    }
}

/// Says that this screen is seen elsewhere, over everything else.
fn show_shown(who: Option<String>, tx: &UnboundedSender<Input>) {
    SHOWN.with_borrow_mut(|s| {
        let Some(who) = who else {
            if let Some(w) = s.take() {
                let _ = w.hide();
            }
            return;
        };
        if let Some(w) = s {
            w.set_who(who.into());
            return;
        }
        let Ok(w) = ShownWindow::new() else { return };
        dress(&w.global::<Theme>(), (None, None));
        w.set_who(who.into());
        let (tx, weak) = (tx.clone(), w.as_weak());
        w.on_stop(move || drop(tx.send(Input::Ui(Action::StopShowing))));
        w.on_drag(move || {
            if let Some(w) = weak.upgrade() {
                w.window().with_winit_window(|w| w.drag_window());
            }
        });
        let _ = w.show();
        let weak = w.as_weak();
        // Its size is known once it is there.
        Timer::single_shot(Duration::from_millis(60), move || {
            let Some(w) = weak.upgrade() else { return };
            size::settle_small(w.window());
            #[cfg(windows)]
            w.window().with_winit_window(crate::system::frame::round);
            let size = w.window().size();
            let room = w.window().with_winit_window(|w| w.current_monitor().map(|m| (m.position(), m.size())));
            if let Some((at, room)) = room.flatten() {
                let x = at.x + (room.width as i32 - size.width as i32) / 2;
                let y = at.y + room.height as i32 - size.height as i32 - 28;
                w.window().set_position(slint::PhysicalPosition::new(x, y));
            }
        });
        *s = Some(w);
    });
}

/// What stands in the windows themselves. The rest comes in that language already.
fn speak(language: &str) {
    if let Err(e) = slint::select_bundled_translation(language) {
        tracing::warn!("the windows do not speak {language}: {e}");
    }
}

impl Window {
    pub fn new(tx: UnboundedSender<Input>) -> Result<Self> {
        slint::BackendSelector::new().with_winit_window_attributes_hook(tray::attributes).select()?;
        let _ = slint::set_xdg_app_id("wunoo");
        let win = MainWindow::new()?;
        size::own(Settings::load(&data_dir()).size);
        #[cfg(target_os = "macos")]
        fit_before(&win);
        speak(words::spoken());
        dress(&win.global::<Theme>(), (None, None));
        // Only a graphics chip would tell. Without one it is the processor that draws.
        win.global::<Theme>().set_flat(win.window().set_rendering_notifier(|_, _| {}).is_err());
        color_emoji();
        wire(&win, tx.clone());
        SCREEN.with_borrow_mut(|s| {
            s.tx = Some(tx.clone());
            let api = win.global::<Api>();
            let all = words::languages().into_iter().map(|(id, title)| Act { id: id.into(), title: title.into() });
            api.set_languages(slint::ModelRc::new(all.collect::<VecModel<_>>()));
            // Neither works on a Mac yet.
            api.set_is_mac(cfg!(target_os = "macos"));
            api.set_can_take(!portal::is_needed() && !cfg!(target_os = "macos"));
            api.set_can_be_display(!cfg!(target_os = "macos"));
            api.set_is_gnome(portal::is_gnome());
            if let Ok(((_, _, w, h), _)) = reach::desk() {
                api.set_can_reach(true);
                api.set_shape((f32::from(w) / f32::from(h)).clamp(0.5, 3.6));
            }
            api.set_alerts(s.alerts.clone().into());
            api.set_transfers(s.transfers.clone().into());
        });
        let weak = win.as_weak();
        win.global::<Air>().on_landed(move || {
            if let Some(w) = weak.upgrade() {
                SCREEN.with_borrow_mut(|s| s.landed(&w));
            }
        });
        let tx2 = tx.clone();
        win.global::<Air>().on_hand_on(move |from, player, to| {
            let (player, here) = (Some(player.to_string()), |s: &str| s.is_empty());
            let a = match (here(&from), here(&to)) {
                (_, true) => Action::ContinueHere { from: from.into(), player },
                (true, _) => Action::ContinueThere { player, to: Some(to.into()) },
                _ => Action::Pass { from: from.into(), player, to: Some(to.into()) },
            };
            let _ = tx2.send(Input::Ui(a));
        });
        let (weak, focus) = (win.as_weak(), win.as_weak());
        let held = Cell::new(winit::keyboard::ModifiersState::empty());
        let (framed, sized) = (win.as_weak(), tx.clone());
        let (onto, follows) = (win.as_weak(), Timer::default());
        win.on_barred(move || if let Some(w) = framed.upgrade() { frame(&w) });
        accept_drops(
            win.window(), None, tx,
            move |on| if let Some(w) = weak.upgrade() { bring(&w, on, &follows) },
            move || {
                let air = onto.upgrade()?;
                let air = air.global::<Air>();
                (air.get_files() && air.get_over()).then(|| air.get_over_on().into())
            },
            move |e| {
                let Some(w) = focus.upgrade() else { return };
                match e {
                    WindowEvent::Focused(on) => {
                        w.global::<Api>().set_focused(*on);
                        // Each time it is shown it is a new one for the system.
                        frame(&w);
                    }
                    WindowEvent::ModifiersChanged(m) => held.set(m.state()),
                    WindowEvent::KeyboardInput { event, .. } if wishes::is_for_it(event, held.get()) => w.global::<Api>().invoke_wish(SharedString::new()),
                    WindowEvent::KeyboardInput { event, .. } => if let Some(to) = size::wanted(event, held.get()) {
                        let _ = sized.send(Input::Ui(Action::Size(to)));
                    },
                    _ => {}
                }
                size::heard(&focus, e);
            },
        );
        // Closing the window keeps Wunoo connected; the status icon brings it back.
        win.window().on_close_requested(|| slint::CloseRequestResponse::HideWindow);

        let timer = Timer::default();
        let weak = win.as_weak();
        timer.start(TimerMode::Repeated, Duration::from_millis(500), move || {
            let Some(w) = weak.upgrade() else { return };
            if w.window().is_visible() {
                SCREEN.with_borrow_mut(|s| s.tick(&w));
            }
        });
        Ok(Self { win, _timer: timer })
    }

    pub fn handle(&self) -> Handle {
        Handle(self.win.as_weak())
    }

    /// The first page, before the window is there. So it is never seen empty.
    pub fn fill(&self, v: View) {
        SCREEN.with_borrow_mut(|s| s.take_in(&self.win, v));
    }

    pub fn run(&self, hidden: bool) -> Result<()> {
        if !hidden {
            self.win.show()?;
            fit(&self.win);
        }
        if let Some(path) = std::env::var_os("WUNOO_SNAPSHOT") {
            snapshots(&self.win, path.into());
        }
        slint::run_event_loop_until_quit()?;
        // The other windows go now. Later, as the thread ends, what they need may be gone before them.
        anywhere::end();
        tray::end();
        drop((SCREEN.take(), OPEN.take(), SHOWN.take()));
        Ok(())
    }
}

/// The same as [`fit`], where it has to be known before the window is there.
#[cfg(target_os = "macos")]
fn fit_before(win: &MainWindow) {
    // As it is in the window itself.
    const LIKES: (f32, f32) = (1080.0, 740.0);
    let Some(room) = crate::system::frame::room() else { return };
    // To the sides a little of what is behind it can be seen. Above and below there is none to spare.
    let most = (room.0 - FRAME.0, room.1);
    if most.0 < LIKES.0 || most.1 < LIKES.1 {
        win.window().set_size(LogicalSize::new(LIKES.0.min(most.0), LIKES.1.min(most.1)));
    }
}

const FRAME: (f32, f32) = (24.0, 96.0);

thread_local! {
    /// The window has become as large as its text wants it to be.
    static GROWN: Cell<bool> = const { Cell::new(false) };
}

/// A screen may be smaller than what the window would like. Then it takes what there is, with room for
/// the bar of the desktop and for its own frame.
fn fit(win: &MainWindow) {
    let weak = win.as_weak();
    // Where it is and how large is known only once it is there.
    Timer::single_shot(Duration::from_millis(50), move || {
        let Some(w) = weak.upgrade() else { return };
        let by = size::settle(w.window());
        // Once, as it stays as it is from then on.
        if !GROWN.replace(true) && by > 1.0 {
            let s = w.window().size();
            w.window().set_size(slint::PhysicalSize::new((s.width as f32 * by) as u32, (s.height as f32 * by) as u32));
        }
        let room = w.window().with_winit_window(|w| {
            let m = w.current_monitor().filter(|_| !w.is_maximized() && w.fullscreen().is_none())?;
            Some((m.position(), m.size(), m.scale_factor() as f32))
        });
        let Some((at, room, scale)) = room.flatten() else { return };
        let size = w.window().size();
        let most = |room: u32, frame: f32| (room as f32 - frame * scale).max(1.0) as u32;
        let (wide, high) = (most(room.width, FRAME.0), most(room.height, FRAME.1));
        if size.width > wide || size.height > high {
            let size = slint::PhysicalSize::new(size.width.min(wide), size.height.min(high));
            w.window().set_size(size);
            size::settle(w.window());
            // Other desktops see to that themselves.
            if cfg!(windows) {
                let x = at.x + (room.width as i32 - size.width as i32) / 2;
                w.window().set_position(slint::PhysicalPosition::new(x, at.y + (8.0 * scale) as i32));
            }
        }
    });
}

/// Development aid: `kill -USR1` is overkill, so a file named `page` in the given
/// directory selects a page and the window is rendered next to it once a second.
fn snapshots(win: &MainWindow, dir: PathBuf) {
    let weak = win.as_weak();
    let t = Timer::default();
    t.start(TimerMode::Repeated, Duration::from_secs(1), move || {
        let Some(w) = weak.upgrade() else { return };
        let Ok(req) = std::fs::read_to_string(dir.join("page")) else { return };
        let mut words = req.split_whitespace();
        let page = match words.next().unwrap_or_default() {
            "messages" => Page::Messages,
            "calls" => Page::Calls,
            "files" => Page::Files,
            "devices" => Page::Devices,
            "settings" => Page::Settings,
            _ => Page::Now,
        };
        let api = w.global::<Api>();
        if api.get_page() != page {
            api.set_page(page);
            return;
        }
        for w2 in words {
            match w2 {
                "dark" => w.global::<Theme>().set_dark(true),
                "light" => w.global::<Theme>().set_dark(false),
                "big" => api.set_call_big(true),
                "small" => api.set_call_big(false),
                "drag" => api.set_dragging(true),
                "nodrag" => api.set_dragging(false),
                "first-chat" => {
                    let id = SCREEN.with_borrow(|s| s.view.chats.first().map(|c| c.id.clone()));
                    if let Some(id) = id {
                        api.invoke_select_chat(id.into());
                    }
                }
                _ => {}
            }
        }
        if let Ok(b) = w.window().take_snapshot() {
            let _ = image::save_buffer(
                dir.join("window.png"),
                b.as_bytes(),
                b.width(),
                b.height(),
                image::ColorType::Rgba8,
            );
            let _ = std::fs::remove_file(dir.join("page"));
        }
    });
    std::mem::forget(t);
}

fn colour(rgb: u32) -> slint::Color {
    slint::Color::from_argb_encoded(0xff00_0000 | rgb)
}

/// Every window has a theme of its own, and needs this once before it is seen.
fn dress(theme: &Theme, (here, there): (Option<u32>, Option<u32>)) {
    let all = |dark| {
        let c = wunoo_core::colours::all(here, there, dark);
        Colours {
            ground_here: colour(c.ground_here),
            ground_there: colour(c.ground_there),
            surface: colour(c.surface),
            raised: colour(c.raised),
            ink: colour(c.ink),
            muted: colour(c.muted),
            line: colour(c.line),
            edge: colour(c.edge),
            danger: colour(c.danger),
            here: colour(c.here),
            on_here: colour(c.on_here),
            here_low: colour(c.here_low),
            here_words: colour(c.here_words),
            there: colour(c.there),
            on_there: colour(c.on_there),
            there_low: colour(c.there_low),
            there_words: colour(c.there_words),
            mark: colour(c.mark),
            on_mark: colour(c.on_mark),
            idle: colour(c.idle),
            on_idle: colour(c.on_idle),
            to_here: colour(c.to_here),
            on_to_here: colour(c.on_to_here),
            to_there: colour(c.to_there),
            on_to_there: colour(c.on_to_there),
        }
    };
    theme.set_day(all(false));
    theme.set_night(all(true));
    theme.set_tinted(here.or(there).is_some());
}

fn wire(win: &MainWindow, tx: UnboundedSender<Input>) {
    let api = win.global::<Api>();
    let send = Rc::new(move |a: Action| {
        let _ = tx.send(Input::Ui(a));
    });
    macro_rules! on {
        ($hook:ident, || $a:expr) => {{
            let send = send.clone();
            api.$hook(move || send($a));
        }};
        ($hook:ident, |$($p:ident),*| $a:expr) => {{
            let send = send.clone();
            api.$hook(move |$($p),*| send($a));
        }};
    }
    api.on_keep_draft(|chat, text| {
        DRAFTS.with_borrow_mut(|d| d.insert(chat.into(), text));
    });
    api.on_draft(|chat| DRAFTS.with_borrow(|d| d.get(chat.as_str()).cloned().unwrap_or_default()));
    api.on_initial(|s| {
        // A bare phone number has none.
        let letter = s.chars().find(|c| c.is_alphabetic());
        letter.map_or("#".into(), |c| c.to_uppercase().collect::<String>()).into()
    });
    on!(on_continue_there, || Action::ContinueThere {
        player: SCREEN.with_borrow(|s| s.view.here.first().map(|m| m.id.clone())),
        to: None,
    });
    on!(on_continue_here, |from, id| Action::ContinueHere { from: from.into(), player: Some(id.into()) });
    on!(on_pass, |from, id| Action::Pass { from: from.into(), player: Some(id.into()), to: None });
    on!(on_deliver, |to| Action::Deliver { to: to.into() });
    on!(on_keep_it, || Action::KeepIt);
    on!(on_media, |on, id, what| {
        let on = given(on);
        let action = match what.as_str() {
            "next" => MediaAction::Next,
            "previous" => MediaAction::Previous,
            "back" => skip(&on, -10_000),
            "ahead" => skip(&on, 10_000),
            _ => MediaAction::PlayPause,
        };
        Action::Media { on, player: id.into(), action }
    });
    on!(on_seek, |on, id, f| {
        let on = given(on);
        let d = SCREEN.with_borrow(|s| {
            s.playing(&on).and_then(|m| m.duration_ms).unwrap_or(0)
        });
        let position_ms = (d as f32 * f.clamp(0.0, 1.0)) as u64;
        Action::Media { on, player: id.into(), action: MediaAction::Seek { position_ms } }
    });
    on!(on_reply, |id, text| Action::Reply { chat: id.into(), text: text.into() });
    on!(on_open_chat_on_web, |id| Action::OpenChatOnWeb { chat: id.into() });
    on!(on_act, |key, action| Action::Act { key: key.into(), action: action.into() });
    on!(on_dismiss, |key| Action::Dismiss { key: key.into() });
    on!(on_answer, || Action::Answer);
    on!(on_hangup, || Action::Hangup);
    on!(on_set_volume, |on, v| Action::SetVolume { on: on.into(), percent: v.clamp(0, 100) as u8 });
    on!(on_browse, |on| Action::Browse { on: on.into(), path: String::new() });
    on!(on_browse_into, |name| Action::BrowseInto { name: name.into() });
    on!(on_find_in_folder, |text| Action::FindInFolder { text: text.into() });
    on!(on_preview, |name| Action::Preview { name: name.into() });
    on!(on_browse_up, || Action::BrowseUp);
    on!(on_stop_browsing, || Action::StopBrowsing);
    on!(on_get_copy, |name| Action::GetCopy { name: name.into() });
    on!(on_fetch_folder, || Action::FetchFolder);
    on!(on_show_shelf, || Action::ShowShelf { on: None });
    on!(on_no_shelf, || Action::NoShelf { on: None });
    on!(on_pick_shared_folder, || Action::PickSharedFolder);
    on!(on_stop_sharing, || Action::ShareFolder { dir: None, changes: None });
    on!(on_toggle_shared_changes, || Action::ToggleSharedChanges);
    on!(on_check_calls, || Action::CheckCalls);
    on!(on_call_settings, || Action::CallSettings);
    on!(on_look_at_photos, || Action::LookAtPhotos);
    on!(on_keep_photos, |of, on| Action::KeepPhotos { of: of.into(), on });
    on!(on_show_kept, |of| Action::ShowKept { of: of.into() });
    on!(on_fetch_photo, |on, id| Action::FetchPhoto { on: on.into(), id: id.into() });
    on!(on_silence, || Action::Silence);
    on!(on_mute, || Action::Mute);
    on!(on_talk, |here| Action::Talk { here });
    on!(on_offer_call, |to| Action::OfferCall { to: to.into() });
    on!(on_dial, |n| Action::Dial { number: n.into() });
    on!(on_find_contacts, |q| Action::FindContacts { query: q.into() });
    on!(on_sms, |n, t| Action::Sms { number: n.into(), text: t.into() });
    on!(on_pick_files, |to| Action::PickFiles { to: given(to) });
    on!(on_pick_folder, |to| Action::PickFolder { to: given(to) });
    on!(on_cancel_transfer, |id| Action::CancelTransfer { id: id.into() });
    on!(on_open_transfer, |id| Action::OpenTransfer { id: id.into() });
    on!(on_clear_transfers, || Action::ClearTransfers);
    on!(on_start_pairing, || Action::StartPairing);
    on!(on_stop_pairing, || Action::StopPairing);
    on!(on_give_app, || Action::GiveApp);
    on!(on_give_other, || Action::GiveOther);
    on!(on_give_back, || Action::GiveBack);
    on!(on_pair_nearby, |id| Action::PairNearby { id: id.into() });
    on!(on_pair_text, |t| Action::PairText { text: t.into() });
    on!(on_copy_link, || Action::CopyLink);
    on!(on_confirm_code, |yes| Action::ConfirmCode { yes });
    on!(on_use_phone, |id| Action::UsePhone { id: id.into() });
    on!(on_unpair, |id| Action::Unpair { id: id.into() });
    on!(on_put_beside, |id, side| Action::PutBeside { id: id.into(), side: Side::named(&side) });
    on!(on_let_go_over, || Action::LetGoOver);
    on!(on_ring, |id| Action::Ring { peer: Some(id.into()) });
    on!(on_do_there, |on, id| Action::Do { on: on.into(), id: id.into() });
    on!(on_speak, |l| Action::Speak { language: l.into() });
    on!(on_set_name, |n| Action::SetName { name: n.into() });
    on!(on_pick_download_dir, || Action::PickDownloadDir);
    on!(on_toggle_clipboard, || Action::ToggleClipboard);
    on!(on_toggle_notifications, || Action::ToggleNotifications);
    on!(on_toggle_from_anywhere, || Action::ToggleFromAnywhere);
    on!(on_toggle_tell_news, || Action::ToggleTellNews);
    on!(on_toggle_pause_on_call, || Action::TogglePauseOnCall);
    on!(on_toggle_low_batteries, || Action::ToggleLowBatteries);
    on!(on_toggle_microphones, || Action::ToggleMicrophones);
    on!(on_toggle_take_drags, || Action::ToggleTakeDrags);
    on!(on_toggle_wifi_awake, || Action::ToggleWifiAwake);
    on!(on_toggle_unlock_by_phone, || Action::ToggleUnlockByPhone);
    on!(on_lock_without, |phone, on| Action::LockWithout { phone: phone.into(), on });
    on!(on_let_start, |id, name| Action::LetStart(Start { id: id.into(), name: name.into(), command: None }));
    on!(on_let_run, |name, line| Action::LetStart(Start { id: name.clone().into(), name: name.into(), command: Some(line.into()) }));
    on!(on_no_longer_start, |id| Action::NoLongerStart { id: id.into() });
    programs::wire(win);
    wishes::wire(win, send.clone(), |w, page, chat| {
        let api = w.global::<Api>();
        api.invoke_go(page);
        if let Some(c) = chat {
            api.invoke_select_chat(c.into());
        }
    });
    on!(on_toggle_phone_speaker, || Action::TogglePhoneSpeaker);
    on!(on_toggle_cover_colors, || Action::ToggleCoverColors);
    on!(on_toggle_photos_first, || Action::TogglePhotosFirst);
    on!(on_glance_at_photos, || Action::GlanceAtPhotos);
    on!(on_resize, |larger| Action::Size(size::step(size::now(), larger)));
    on!(on_usual_size, || Action::Size(100));
    on!(on_add_monitor, |id| Action::AddMonitor { on: id.into() });
    on!(on_see_screen, |id| Action::SeeScreen { on: id.into() });
    on!(on_be_display, || Action::BeDisplay);
    on!(on_no_display, || Action::NoDisplay);
    on!(on_display_settings, || Action::DisplaySettings);
    on!(on_answer_display, |yes| Action::AnswerDisplay { yes });
    on!(on_see_camera, |id| Action::SeeCamera { on: id.into() });
    on!(on_set_up_camera, |off| Action::SetUpCamera { off });
    on!(on_turn_camera, |on| if on { Action::CameraOn } else { Action::CameraOff });
    on!(on_use_microphone, |of, on| Action::UseMicrophone { of: of.into(), on });
    on!(on_play_along, |on, yes| Action::PlayAlong { on: Some(on.to_string()).filter(|o| !o.is_empty()), yes });
    on!(on_no_longer_along, || Action::NoLongerAlong);
    on!(on_turn_microphone, |on| if on { Action::MicrophoneOn } else { Action::MicrophoneOff });
    on!(on_show_screen, || Action::ShowScreen { to: None });
    on!(on_show_in_call, || Action::ShowInCall);
    on!(on_stop_showing, || Action::StopShowing);
    on!(on_stop_lending, || Action::StopLending);
    on!(on_lend_camera, |id| Action::LendCamera { id: Some(id.into()) });
    on!(on_lend_next, || Action::LendCamera { id: None });
    on!(on_answer_screen, |id, yes| Action::AnswerScreen { id: id.into(), yes });
    on!(on_dismiss_toast, || Action::DismissToast);
    on!(on_toggle_just_type, || Action::ToggleJustType);

    let weak = win.as_weak();
    api.on_select_chat(move |id| {
        let Some(w) = weak.upgrade() else { return };
        SCREEN.with_borrow_mut(|s| {
            s.open_chat = id.to_string();
            s.apply_chat(&w);
        });
        send(Action::ReadChat { chat: id.into() });
    });
}

/// The bar that the system puts above the window, in the colours of the window.
fn frame(w: &MainWindow) {
    #[cfg(any(windows, target_os = "macos"))]
    {
        let of = |c: slint::Color| [c.red(), c.green(), c.blue()];
        let (bar, words) = (of(w.get_bar()), of(w.get_bar_words()));
        w.window().with_winit_window(|w| crate::system::frame::colour(w, bar, words));
    }
    // On Linux the bar belongs to the desktop.
    #[cfg(target_os = "linux")]
    let _ = w;
}

/// Where the mouse is in the window. It can be asked while something is dragged, when the window hears nothing of it.
/// Not under Wayland, where nobody is told.
fn pointer_in(w: &slint::Window) -> Option<(f32, f32)> {
    let (x, y) = w.with_winit_window(|w| {
        #[cfg(target_os = "macos")]
        return crate::system::frame::pointer(w);
        #[cfg(not(target_os = "macos"))]
        {
            let (at, mouse) = (w.inner_position().ok()?, crate::system::shortcut::pointer()?);
            Some(((mouse.0 - at.x) as f32, (mouse.1 - at.y) as f32))
        }
    })??;
    Some((x / w.scale_factor(), y / w.scale_factor()))
}

/// Files are dragged over the window, or not any more. All devices show that they take them, and the one below the
/// pointer gets them.
fn bring(w: &MainWindow, on: bool, follows: &Timer) {
    w.global::<Api>().set_dragging(on);
    if !on {
        follows.stop();
        w.global::<Air>().set_files(false);
        w.global::<Air>().set_over(false);
        return;
    }
    // Each file says it once.
    if follows.running() {
        return;
    }
    let look = |w: &MainWindow| if let Some((x, y)) = pointer_in(w.window()) {
        let air = w.global::<Air>();
        air.set_hand_x(x);
        air.set_hand_y(y);
        // With only one there is nothing to choose.
        air.set_files(w.global::<Api>().get_several());
    };
    look(w);
    let weak = w.as_weak();
    follows.start(TimerMode::Repeated, Duration::from_millis(30), move || if let Some(w) = weak.upgrade() { look(&w) });
}

fn front(w: &slint::Window) {
    w.set_minimized(false);
    w.with_winit_window(|w| w.focus_window());
}

/// The window has no "none", only the empty string.
fn given(s: SharedString) -> Option<String> {
    (!s.is_empty()).then(|| s.into())
}

/// Files dragged from a file manager to this window, for the device `to` or whichever is the
/// one to send to. They come one event each, so they are collected for a moment and sent as one
/// transfer. `over` hears whether they are above the window, `onto` knows the device they are let go on,
/// if there is one, and `event` hears everything else.
fn accept_drops(win: &slint::Window, to: Option<String>, tx: UnboundedSender<Input>, over: impl Fn(bool) + 'static, onto: impl Fn() -> Option<String> + 'static, event: impl Fn(&WindowEvent) + 'static) {
    let dropped: Rc<RefCell<Vec<PathBuf>>> = Rc::default();
    let goes: Rc<RefCell<Option<String>>> = Rc::default();
    let flush = Rc::new(Timer::default());
    win.on_winit_window_event(move |_, e| {
        match e {
            WindowEvent::HoveredFile(_) => over(true),
            WindowEvent::HoveredFileCancelled => over(false),
            WindowEvent::DroppedFile(p) => {
                // With the first one. After that they are not above the window any more.
                if dropped.borrow().is_empty() {
                    *goes.borrow_mut() = to.clone().or_else(&onto);
                }
                over(false);
                dropped.borrow_mut().push(p.clone());
                let (dropped, goes, tx) = (dropped.clone(), goes.clone(), tx.clone());
                flush.start(TimerMode::SingleShot, Duration::from_millis(80), move || {
                    let paths = std::mem::take(&mut *dropped.borrow_mut());
                    let _ = tx.send(Input::Ui(Action::SendPaths { paths, to: goes.take() }));
                });
            }
            e => event(e),
        }
        EventResult::Propagate
    });
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// A row that comes and goes with a movement.
trait Row: Clone + PartialEq + 'static {
    fn name(&self) -> &SharedString;
    /// Whether it is new, and whether it is about to go.
    fn ways(&mut self) -> (&mut bool, &mut bool);
}

macro_rules! row {
    ($row:ident, $name:ident) => {
        impl Row for $row {
            fn name(&self) -> &SharedString {
                &self.$name
            }
            fn ways(&mut self) -> (&mut bool, &mut bool) {
                (&mut self.fresh, &mut self.leaves)
            }
        }
    };
}

row!(AlertRow, key);
row!(TransferRow, id);

/// Makes `now` of the rows that are shown. Those that stay are not built anew, or a click on
/// one could get lost. The others come and go with a movement, and `tidy` ends that.
fn update_rows<T: Row>(shown: &VecModel<T>, now: Vec<T>) {
    let stays = |i: usize| shown.row_data(i).filter(|r| !*r.clone().ways().1);
    let leave = |i: usize| if let Some(mut r) = stays(i) {
        *r.ways().1 = true;
        shown.set_row_data(i, r);
    };
    let mut at = 0;
    for i in 0..now.len() {
        let mut r = now[i].clone();
        let was = (at..shown.row_count()).find(|j| stays(*j).is_some_and(|o| o.name() == r.name()));
        // It was further down, and others that stay were before it.
        let moved = was.is_some_and(|j| (at..j).filter_map(stays).any(|o| now[i..].iter().any(|n| n.name() == o.name())));
        match was {
            Some(j) if !moved => {
                (at..j).for_each(leave);
                let mut old = shown.row_data(j).unwrap();
                *r.ways().0 = *old.ways().0;
                if old != r {
                    shown.set_row_data(j, r);
                }
                at = j + 1;
            }
            _ => {
                was.into_iter().for_each(leave);
                *r.ways().0 = true;
                shown.insert(at, r);
                at += 1;
            }
        }
    }
    (at..shown.row_count()).for_each(leave);
}

fn tidy<T: Row>(shown: &VecModel<T>) {
    for i in (0..shown.row_count()).rev() {
        let mut r = shown.row_data(i).unwrap();
        match r.ways() {
            (_, true) => drop(shown.remove(i)),
            (fresh @ true, _) => {
                *fresh = false;
                shown.set_row_data(i, r);
            }
            _ => {}
        }
    }
}

/// Only what is new in a conversation that was open already comes in with a movement.
fn update_lines(shown: &VecModel<Line>, now: Vec<Line>, same: bool) {
    if !same {
        shown.set_vec(now);
        return;
    }
    while shown.row_count() > now.len() {
        shown.remove(shown.row_count() - 1);
    }
    for (i, mut l) in now.into_iter().enumerate() {
        match shown.row_data(i) {
            Some(old) => {
                l.fresh = old.fresh;
                if old != l {
                    shown.set_row_data(i, l);
                }
            }
            None => shown.push(Line { fresh: true, ..l }),
        }
    }
}

fn clock(ms: u64) -> SharedString {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60).into()
    } else {
        format!("{}:{:02}", s / 60, s % 60).into()
    }
}

/// "14:05" today, "3 Mar" before that.
/// The conversation as it is shown: who goes on, and where time has passed.
fn lines(c: &view::Chat) -> Vec<Line> {
    const PAUSE: u64 = 20 * 60 * 1000;
    // Naming the other person in a two-person chat is noise.
    let group = c.lines.iter().any(|l| l.sender.as_ref().is_some_and(|s| *s != c.title));
    let breaks = |a: &view::Line, b: &view::Line| b.time_ms.saturating_sub(a.time_ms) > PAUSE || day(a.time_ms) != day(b.time_ms);
    let goes_on = |a: Option<&view::Line>, b: Option<&view::Line>| {
        a.zip(b).is_some_and(|(a, b)| a.sender == b.sender && !breaks(a, b))
    };
    let at = |i: usize| c.lines.get(i);
    let tones = tones(c);
    let one = |(i, l): (usize, &view::Line)| {
        let before = i.checked_sub(1).and_then(at);
        Line {
            mine: l.sender.is_none(),
            sender: l.sender.as_deref().filter(|_| group).unwrap_or_default().into(),
            text: (&l.text).into(),
            stamp: if before.is_none_or(|b| breaks(b, l)) { stamp(l.time_ms) } else { "".into() },
            first: !goes_on(before, Some(l)),
            last: !goes_on(Some(l), at(i + 1)),
            group,
            huge: only_emoji(&l.text),
            tone: l.sender.as_deref().and_then(|s| tones.get(s).copied()).unwrap_or_default(),
            fresh: false,
        }
    };
    c.lines.iter().enumerate().map(one).collect()
}

/// Tells the people in a group apart: two have the same only if there are more people than
/// colours. White is readable on all of them.
fn tones(c: &view::Chat) -> HashMap<&str, slint::Color> {
    const TONES: [u32; 6] = [0x4a62c8, 0xa8620c, 0x1f7f72, 0x9a4788, 0xb84d43, 0x5c7530];
    let mut free = TONES.to_vec();
    let mut tones = HashMap::new();
    for name in c.lines.iter().filter_map(|l| l.sender.as_deref()) {
        tones.entry(name).or_insert_with(|| {
            if free.is_empty() {
                free = TONES.to_vec();
            }
            // From the name, so that most keep theirs from one group to another.
            let sum = name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b.into()));
            slint::Color::from_argb_encoded(0xff00_0000 | free.remove(sum as usize % free.len()))
        });
    }
    tones
}

/// Ordinary fonts have some emoji too, in black, and would be asked first.
fn color_emoji() {
    use slint::fontique_011::{fontique::GenericFamily, shared_collection};
    let mut fonts = shared_collection();
    let emoji: Vec<_> = fonts.generic_families(GenericFamily::Emoji).collect();
    let rest: Vec<_> = fonts.generic_families(GenericFamily::SansSerif).filter(|f| !emoji.contains(f)).collect();
    fonts.set_generic_families(GenericFamily::SansSerif, emoji.into_iter().chain(rest));
}

/// Up to three, and nothing else. Some are made of several characters.
fn only_emoji(s: &str) -> bool {
    let (mut count, mut joined) = (0, false);
    for c in s.chars().filter(|c| !c.is_whitespace()) {
        match c as u32 {
            0x200d => joined = true,
            // Skin tones, variants and flags' second halves belong to the one before.
            0x1f3fb..=0x1f3ff | 0xfe0f | 0x20e3 if count > 0 => {}
            0x1f1e6..=0x1f1ff => count += 1,
            0x1f000..=0x1faff | 0x2600..=0x27bf | 0x2b00..=0x2bff | 0x2300..=0x23ff => {
                count += if std::mem::take(&mut joined) { 0 } else { 2 };
            }
            _ => return false,
        }
    }
    (1..=6).contains(&count)
}

/// The day and the time, for between messages.
fn stamp(ms: u64) -> SharedString {
    if ms == 0 {
        return "".into();
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let tm = local(ms);
    let clock = format!("{}:{:02}", tm.tm_hour, tm.tm_min);
    match day(ms) {
        d if d == day(now) => clock.into(),
        d if d == day(now.saturating_sub(86_400_000)) => say!("Yesterday {}", clock).into(),
        _ => format!("{} {clock}", when(ms)).into(),
    }
}

fn day(ms: u64) -> (i32, i32) {
    let tm = local(ms);
    (tm.tm_year, tm.tm_yday)
}

/// This day and time, with these between them and in the time.
pub fn moment(between: &str, within: &str) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let t = local(now);
    let (day, time) = ((t.tm_year + 1900, t.tm_mon + 1, t.tm_mday), (t.tm_hour, t.tm_min, t.tm_sec));
    format!("{}-{:02}-{:02}{between}{:02}{within}{:02}{within}{:02}", day.0, day.1, day.2, time.0, time.1, time.2)
}

fn local(ms: u64) -> libc::tm {
    let mut tm = unsafe { std::mem::zeroed::<libc::tm>() };
    // SAFETY: both pointers are valid for the duration of the call.
    unsafe {
        #[cfg(unix)]
        libc::localtime_r(&((ms / 1000) as libc::time_t), &mut tm);
        #[cfg(windows)]
        libc::localtime_s(&mut tm, &((ms / 1000) as libc::time_t));
    }
    tm
}

fn when(ms: u64) -> SharedString {
    if ms == 0 {
        return "".into();
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let a = local(ms);
    if day(ms) == day(now) {
        return format!("{}:{:02}", a.tm_hour, a.tm_min).into();
    }
    // In one text, as "May" alone could be anything.
    let months = say!("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec");
    format!("{} {}", a.tm_mday, months.split(' ').nth(a.tm_mon.max(0) as usize).unwrap_or_default()).into()
}

/// To another moment of what plays there, or here.
fn skip(on: &Option<String>, by: i64) -> MediaAction {
    SCREEN.with_borrow_mut(|s| {
        let m = s.playing(on).cloned();
        let (playing, end) = m.as_ref().map_or((false, None), |m| (m.playing, m.duration_ms));
        let now = match s.skipped {
            Some((at, to)) if at.elapsed() < Duration::from_millis(1500) => {
                to + if playing { at.elapsed().as_millis() as u64 } else { 0 }
            }
            _ => m.as_ref().and_then(|m| s.position(m)).unwrap_or(0),
        };
        let to = now.saturating_add_signed(by).min(end.unwrap_or(u64::MAX));
        s.skipped = Some((Instant::now(), to));
        MediaAction::Seek { position_ms: to }
    })
}

fn key(bytes: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

impl Screen {
    fn playing(&self, on: &Option<String>) -> Option<&view::Media> {
        match on {
            Some(d) => self.view.devices.iter().find(|x| x.id == *d).and_then(|d| d.media.as_ref()),
            None => self.view.here.first(),
        }
    }

    fn position(&self, m: &view::Media) -> Option<u64> {
        let run = if m.playing { self.at.map_or(0, |a| (a.elapsed().as_secs_f64() * 1000.0 * f64::from(m.speed.unwrap_or(1.0))) as u64) } else { 0 };
        m.position_ms.map(|p| m.duration_ms.map_or(p + run, |d| (p + run).min(d)))
    }

    fn image(&mut self, bytes: Option<&std::sync::Arc<Vec<u8>>>) -> Option<Image> {
        let bytes = bytes?;
        let key = key(bytes);
        if let Some(i) = self.images.get(&key) {
            return Some(i.clone());
        }
        let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
        let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&rgba, rgba.width(), rgba.height());
        let img = Image::from_rgba8(buf);
        if self.images.len() > 200 {
            self.images.clear();
        }
        self.images.insert(key, img.clone());
        Some(img)
    }

    /// The colour of a picture.
    fn tint(&mut self, bytes: Option<&std::sync::Arc<Vec<u8>>>) -> Option<u32> {
        let bytes = bytes?;
        if self.tints.len() > 200 {
            self.tints.clear();
        }
        *self.tints.entry(key(bytes)).or_insert_with(|| {
            let small = image::load_from_memory(bytes).ok()?.thumbnail_exact(32, 32).to_rgb8();
            wunoo_core::tint::of_cover(&small)
        })
    }

    /// What the cover of what plays there lends to the app, if anything.
    fn lent(&mut self, on: &str, m: &view::Media) -> Option<u32> {
        let cover = self.cover(on, m).filter(|_| self.view.settings.cover_colors);
        self.tint(cover.as_ref())
    }

    /// The cover of something new takes a moment. Until then the last one stays, so that they
    /// can follow each other.
    fn cover(&mut self, on: &str, m: &view::Media) -> Option<std::sync::Arc<Vec<u8>>> {
        if let Some(art) = &m.art {
            self.covers.insert(on.into(), (art.clone(), None));
            return Some(art.clone());
        }
        let (last, since) = self.covers.get_mut(on)?;
        (since.get_or_insert_with(Instant::now).elapsed() < COVER_WAIT).then(|| last.clone())
    }

    /// `on` is empty for this computer.
    fn media(&mut self, on: &str, m: &view::Media) -> Media {
        let cover = self.cover(on, m);
        let art = self.image(cover.as_ref());
        // Only if the cards are to take it.
        let tint = self.tint(cover.as_ref().filter(|_| self.view.settings.cover_colors));
        let (card, low) = tint.map(wunoo_core::colours::card).unwrap_or_default();
        Media {
            id: (&m.id).into(),
            app: (&m.app).into(),
            title: (&m.title).into(),
            artist: (&m.artist).into(),
            playing: m.playing,
            total: m.duration_ms.map(clock).unwrap_or_default(),
            can_seek: m.can_seek,
            can_next: m.can_next,
            can_previous: m.can_previous,
            has_art: art.is_some(),
            art: art.unwrap_or_default(),
            has_tint: tint.is_some(),
            tint: colour(card),
            low: colour(low),
        }
    }

    /// Once what comes and goes has done so.
    fn tidy_later(&self, theme: &Theme) {
        if !theme.get_moves() {
            tidy(&self.alerts);
            tidy(&self.transfers);
            return;
        }
        Timer::single_shot(Duration::from_millis(260), || {
            SCREEN.with_borrow(|s| {
                tidy(&s.alerts);
                tidy(&s.transfers);
            })
        });
    }

    fn tick(&mut self, w: &MainWindow) {
        self.look_after_guest(w);
        let api = w.global::<Api>();
        // A cover may have been waited for long enough.
        let waiting = self.covers.values().any(|c| c.1.is_some_and(|t| t.elapsed() < 3 * COVER_WAIT));
        if let Some(m) = self.view.here.first().filter(|m| m.playing || waiting).cloned() {
            self.apply_here(&api, &w.global::<Theme>(), &m);
        }
        if let Some(t) = self.view.call.as_ref().and_then(|c| c.since) {
            api.set_call_time(clock(t.elapsed().as_millis() as u64));
        }
        if self.view.devices.iter().any(|d| d.media.as_ref().is_some_and(|m| m.playing || waiting)) {
            self.apply_devices(&api, &w.global::<Theme>());
        }
    }

    fn clock(&self, m: &view::Media) -> Clock {
        let pos = self.position(m);
        Clock {
            progress: match (pos, m.duration_ms) {
                (Some(p), Some(d)) if d > 0 => p as f32 / d as f32,
                _ => 0.0,
            },
            elapsed: pos.map(clock).unwrap_or_default(),
        }
    }

    /// Gives the app the colours that go with these.
    fn dress(&mut self, theme: &Theme, lends: (Option<u32>, Option<u32>)) {
        if self.lends != lends {
            self.lends = lends;
            dress(theme, lends);
        }
    }

    fn apply_here(&mut self, api: &Api, theme: &Theme, m: &view::Media) {
        api.set_here_clock(self.clock(m));
        let lent = self.lent("", m);
        self.dress(theme, (lent, self.lends.1));
        api.set_here(self.media("", m));
    }

    fn device(&mut self, d: &view::Device) -> Device {
        let media = d.media.as_ref().map(|m| self.media(&d.id, m));
        if let Some(m) = &media {
            self.last.insert(d.id.clone(), m.clone());
        } else {
            self.covers.remove(&d.id);
        }
        let status = match d.battery {
            _ if !d.online => say!("Out of reach"),
            Some(b) if d.charging => say!("{}% charging", b),
            Some(b) => format!("{b}%"),
            None => String::new(),
        };
        Device {
            id: (&d.id).into(),
            name: (&d.name).into(),
            kind: (&d.kind).into(),
            online: d.online,
            status: status.into(),
            bars: d.signal.as_ref().filter(|_| d.online).map_or(-1, |s| s.0.into()),
            network: d.signal.as_ref().map(|s| (&s.1).into()).unwrap_or_default(),
            has_media: d.media.is_some(),
            media: media.or_else(|| self.last.get(&d.id).cloned()).unwrap_or_default(),
            volume: d.volume.map_or(-1, i32::from),
            camera: d.camera,
            microphone: d.microphone,
            hears: d.hears,
            bluetooth: d.bluetooth,
            outside: d.outside,
            abilities: self.abilities(d),
            side: d.side.map_or("", Side::name).into(),
            monitor: d.monitor,
            free: 0,
        }
    }

    fn abilities(&mut self, d: &view::Device) -> ModelRc<Ability> {
        if let Some((_, rows)) = self.abilities.get(&d.id).filter(|a| a.0 == d.abilities) {
            return rows.clone();
        }
        let row = |a: &view::Ability| Ability {
            id: (&a.id).into(),
            title: (&a.name).into(),
            sign: (&a.sign).into(),
            on: a.on,
            sure: a.sure,
            picture: self.image(a.picture.as_ref()).unwrap_or_default(),
        };
        let rows = model(d.abilities.iter().map(row).collect());
        self.abilities.insert(d.id.clone(), (d.abilities.clone(), rows.clone()));
        rows
    }

    fn apply_devices(&mut self, api: &Api, theme: &Theme) {
        let list = self.view.devices.clone();
        let mut rows: Vec<Device> = list.iter().map(|d| self.device(d)).collect();
        // Those that lie at no side of the screen stand in a row.
        for (i, d) in rows.iter_mut().filter(|d| d.side.is_empty()).enumerate() {
            d.free = i as i32;
        }
        api.set_beside(rows.iter().find(|d| !d.side.is_empty()).map(|d| d.name.clone()).unwrap_or_default());
        let taken = ["left", "right", "above", "below"].map(|s| rows.iter().any(|d| d.side == s));
        if !api.get_taken().iter().eq(taken) {
            api.set_taken(ModelRc::new(VecModel::from(taken.to_vec())));
        }
        api.set_free(rows.iter().filter(|d| d.side.is_empty()).count() as i32);
        // It stays as it was while what has ended leaves.
        if let Some(m) = list.first().and_then(|d| d.media.as_ref()) {
            api.set_device_clock(self.clock(m));
        }
        api.set_device(rows.first().cloned().unwrap_or_default());
        // The first that plays, or else is paused, lends its colour to the window.
        let mut there = None;
        for d in list.iter().filter(|d| d.online) {
            let Some(m) = &d.media else { continue };
            let lent = self.lent(&d.id, m);
            if m.playing && lent.is_some() {
                there = lent;
                break;
            }
            there = there.or(lent);
        }
        self.dress(theme, (self.lends.0, there));
        let same = self.devices.row_count() == rows.len()
            && self.devices.iter().zip(&rows).all(|(a, b)| a.id == b.id);
        if !same {
            self.devices.set_vec(rows);
            api.set_devices(self.devices.clone().into());
            return;
        }
        for (i, r) in rows.into_iter().enumerate() {
            if self.devices.row_data(i).as_ref() != Some(&r) {
                self.devices.set_row_data(i, r);
            }
        }
    }

    fn chat_row(&mut self, c: &view::Chat) -> ChatRow {
        let icon = self.image(c.icon.as_ref());
        let last = c.lines.last();
        ChatRow {
            id: (&c.id).into(),
            app: (&c.app).into(),
            device: (&c.device).into(),
            title: (&c.title).into(),
            preview: last
                .map(|l| if l.sender.is_none() { say!("You: {}", l.text) } else { l.text.clone() })
                .unwrap_or_default()
                .replace('\n', " ")
                .into(),
            time: last.map(|l| when(l.time_ms)).unwrap_or_default(),
            unread: c.unread,
            can_reply: c.can_reply,
            on_web: c.web.is_some(),
            has_icon: icon.is_some(),
            icon: icon.unwrap_or_default(),
        }
    }

    fn apply_chat(&mut self, w: &MainWindow) {
        let api = w.global::<Api>();
        api.set_open_chat((&self.open_chat).into());
        let chat = self.view.chats.iter().find(|c| c.id == self.open_chat).cloned();
        api.set_chat_open(chat.is_some());
        let Some(c) = chat else { return };
        api.set_chat(self.chat_row(&c));
        let same = self.lines_of == c.id;
        update_lines(&self.lines, lines(&c), same);
        if !same {
            self.lines_of = c.id.clone();
            api.set_lines(self.lines.clone().into());
        }
    }

    /// Updates what changed. Replacing unchanged lists would reset scrolling.
    fn take_in(&mut self, w: &MainWindow, v: View) {
        let old = std::mem::replace(&mut self.view, v);
        self.at = Some(Instant::now());
        self.apply(w, &old);
    }

    fn apply(&mut self, w: &MainWindow, old: &View) {
        let api = w.global::<Api>();
        let v = self.view.clone();
        let first = !api.get_has_device() && !v.devices.is_empty();

        api.set_has_device(!v.devices.is_empty());
        api.set_several(v.devices.len() > 1);
        api.set_online(v.devices.iter().filter(|d| d.online).count() as i32);
        api.set_adds_monitors(v.adds);
        if v.devices != old.devices {
            self.apply_devices(&api, &w.global::<Theme>());
        }
        if v.nearby != old.nearby {
            let rows = v.nearby.iter().map(|d| self.device(d)).collect();
            api.set_nearby(model(rows));
        }
        if v.devices != old.devices || v.phone != old.phone {
            let mut phones = vec![];
            for d in v.devices.iter().filter(|d| matches!(d.kind.as_str(), "phone" | "tablet")) {
                let row = self.device(d);
                if v.phone.as_ref() == Some(&d.id) {
                    api.set_phone(row.clone());
                }
                phones.push(row);
            }
            api.set_has_phone(v.phone.is_some());
            api.set_phones(model(phones));
        }
        if v.sending != old.sending || (v.sending.is_some() && v.devices != old.devices) {
            if let Some(s) = &v.sending {
                let to = s.to.iter().filter_map(|id| v.devices.iter().find(|d| d.id == *id));
                let rows = to.map(|d| self.device(d)).collect();
                api.set_targets(model(rows));
                api.set_sending_title((&s.title).into());
            }
            api.set_sending(v.sending.is_some());
        }
        if first {
            api.set_page(Page::Now);
        }

        api.set_has_here(!v.here.is_empty());
        let theme = w.global::<Theme>();
        match v.here.first() {
            Some(m) => self.apply_here(&api, &theme, m),
            None => {
                self.covers.remove("");
                self.dress(&theme, (None, self.lends.1));
            }
        }

        if v.chats != old.chats {
            let rows = v.chats.iter().map(|c| self.chat_row(c)).collect();
            api.set_chats(model(rows));
            api.set_unread(v.chats.iter().filter(|c| c.unread).count() as i32);
            self.apply_chat(w);
        }
        if v.alerts != old.alerts {
            let rows = v.alerts.iter().map(|a| {
                let icon = self.image(a.icon.as_ref());
                AlertRow {
                    key: (&a.key).into(),
                    device: (&a.device).into(),
                    app: (&a.app).into(),
                    title: (&a.title).into(),
                    text: a.text.replace('\n', " ").into(),
                    time: when(a.time_ms),
                    actions: model(
                        a.actions.iter().map(|(id, t)| Act { id: id.into(), title: t.into() }).collect(),
                    ),
                    has_icon: icon.is_some(),
                    icon: icon.unwrap_or_default(),
                    ..Default::default()
                }
            });
            let rows = rows.collect();
            update_rows(&self.alerts, rows);
            self.tidy_later(&w.global::<Theme>());
        }
        if v.photos != old.photos {
            let rows = v.photos.iter().map(|p| PhotoRow {
                on: (&p.on).into(),
                device: (&p.device).into(),
                id: (&p.id).into(),
                name: (&p.name).into(),
                thumb: self.image(Some(&p.thumb)).unwrap_or_default(),
            });
            let rows = rows.collect();
            api.set_photos(model(rows));
        }
        if v.folder != old.folder {
            if let Some(f) = &v.folder {
                let images: Vec<_> = f.entries.iter().flatten().map(|e| self.image(e.preview.as_ref())).collect();
                let rows = f.entries.iter().flatten().zip(images).map(|(e, image)| FolderRow {
                    seen: image.is_some(),
                    preview: image.unwrap_or_default(),
                    name: e.key().into(),
                    on: (&e.device).into(),
                    lends: e.lends,
                    here: e.here,
                    title: e.name.rsplit('/').next().unwrap_or_default().into(),
                    within: e.name.rsplit_once('/').map_or("", |(w, _)| w).into(),
                    folder: e.folder,
                    detail: (&e.detail).into(),
                });
                let (rows, shown) = (rows.collect::<Vec<_>>(), &self.folder);
                if shown.row_count() == rows.len() && shown.iter().zip(&rows).all(|(a, b)| a.name == b.name) {
                    // Only what is new, or the list would jump back to its top.
                    for (i, r) in rows.into_iter().enumerate() {
                        if shown.row_data(i).as_ref() != Some(&r) {
                            shown.set_row_data(i, r);
                        }
                    }
                } else {
                    shown.set_vec(rows);
                    api.set_folder(shown.clone().into());
                }
                api.set_folder_on((&f.device).into());
                api.set_folder_name(f.path.rsplit('/').next().unwrap_or_default().into());
                api.set_folder_problem(f.problem.clone().unwrap_or_default().into());
                api.set_folder_loading(f.entries.is_none() && f.problem.is_none());
                api.set_folder_cut(f.cut);
                api.set_folder_find((&f.find).into());
                api.set_folder_everywhere(f.on.is_empty());
                api.set_folder_waits(and(&f.waits).into());
                api.set_folder_looks_here(f.looks_here);
                api.set_folder_closed(and(&f.closed).into());
            }
            api.set_browsing(v.folder.is_some());
        }
        let shelf = v.folder.as_ref().and_then(|f| v.devices.iter().find(|d| d.id == f.on));
        api.set_folder_shelf(shelf.map_or("", |d| if d.folder.is_some() { "on" } else if d.lends.is_some() { "off" } else { "" }).into());
        api.set_folder_changes(shelf.is_some_and(|d| d.lends == Some(true)));
        api.set_calls_need(v.calls_need.clone().unwrap_or_default().into());
        api.set_calls_need_sound(v.calls_need_at == Needs::Sound);
        api.set_calls_need_setup(v.calls_need_at == Needs::Setup);
        api.set_calls_need_phone(v.calls_need_at == Needs::Phone);
        api.set_no_photos(and(&v.no_photos).into());
        if v.carried != old.carried {
            let row = |c: &view::Carried| CarriedRow { id: (&c.id).into(), name: (&c.name).into(), on: c.on };
            api.set_carried(model(v.carried.iter().map(row).collect()));
        }
        if v.keeps != old.keeps {
            let row = |k: &view::Keeps| KeepRow { id: (&k.id).into(), name: (&k.name).into(), on: k.folder.is_some(), coming: k.coming as i32 };
            api.set_keeps(model(v.keeps.iter().map(row).collect()));
        }
        if v.transfers != old.transfers {
            let rows = v.transfers.iter().map(|t| TransferRow {
                id: (&t.id).into(),
                title: (&t.title).into(),
                outgoing: t.outgoing,
                state: (&t.state).into(),
                progress: t.progress,
                detail: (&t.detail).into(),
                ..Default::default()
            });
            update_rows(&self.transfers, rows.collect());
            self.tidy_later(&w.global::<Theme>());
            api.set_active_transfers(v.transfers.iter().filter(|t| t.state == "active").count() as i32);
        }
        if v.contacts != old.contacts {
            let photos: Vec<_> = v.contacts.iter().map(|c| self.image(c.photo.as_ref())).collect();
            let rows = v.contacts.iter().zip(photos).map(|(c, photo)| ContactRow {
                has_photo: photo.is_some(),
                photo: photo.unwrap_or_default(),
                name: (&c.name).into(),
                number: (&c.number).into(),
                label: (&c.label).into(),
            });
            api.set_contacts(model(rows.collect()));
        }
        // A clock that ticks changes nothing here.
        let around = v.contacts != old.contacts || v.devices != old.devices || v.here != old.here || v.chats != old.chats || v.call != old.call;
        if around && api.get_wishing() {
            self.wish(&api);
        }
        anywhere::around(self, around);

        api.set_screen_asked(v.screen_asked.clone().unwrap_or_default().into());
        // The words stay while the question leaves.
        if v.screen_asked.is_some() {
            api.set_asks_id(v.asked_id.as_str().into());
            api.set_asks_what(v.asked_for.0.into());
            api.set_asks_for(v.asked_for.1.as_str().into());
        }
        // Not anew each time, or a click could get lost.
        if v.along.others != old.along.others {
            api.set_along_others(model(v.along.others.iter().map(|(id, name, on)| AlongRow { id: id.into(), name: name.into(), on: *on }).collect()));
        }
        if v.lenses != old.lenses {
            api.set_lenses(model(v.lenses.iter().map(|l| LensRow { id: (&l.id).into(), name: (&l.name).into(), used: l.used }).collect()));
        }
        api.set_lent(!v.camera_shown.is_empty());
        if !v.camera_shown.is_empty() {
            api.set_lent_heard(v.camera_heard);
            let used = v.lenses.iter().find(|l| l.used && v.lenses.len() > 1);
            api.set_lent_which(used.map(|l| l.name.as_str()).unwrap_or_default().into());
            api.set_lent_to(and(&v.camera_shown).into());
        }
        api.set_screen_shown(!v.screen_shown.is_empty());
        if v.display != old.display {
            api.set_display_state(v.display.state.as_str().into());
            // The words stay while the sheet leaves.
            if !v.display.name.is_empty() {
                api.set_display_name(v.display.name.as_str().into());
            }
        }
        // The words stay while their rows leave.
        let camera = v.camera.clone().unwrap_or_default();
        if !camera.state.is_empty() {
            api.set_camera_app(camera.app.into());
            api.set_camera_of(camera.device.into());
        }
        api.set_camera_state(camera.state.into());
        let microphone = v.microphone.clone().unwrap_or_default();
        if !microphone.state.is_empty() {
            api.set_microphone_app(microphone.app.into());
            api.set_microphone_of(microphone.device.into());
        }
        api.set_microphone_state(microphone.state.into());
        api.set_along_with(v.along.with.as_str().into());
        api.set_along_on(v.along.on);
        api.set_along_joins(v.along.joins);
        api.set_desktop_asks(v.desktop_asks);
        let seen = seen_by(&v);
        // Under Wayland the sign goes below any window that is clicked.
        api.set_seen_by(seen.as_deref().filter(|_| portal::is_needed()).unwrap_or_default().into());
        if seen != seen_by(old) && let Some(tx) = &self.tx {
            show_shown(seen, tx);
        }

        api.set_in_call(v.call.is_some());
        if v.call.is_none() {
            api.set_call_big(false);
        }
        if let Some(c) = &v.call {
            api.set_ringing(c.ringing);
            api.set_caller((&c.who).into());
            api.set_caller_device((&c.device).into());
            api.set_call_here(c.here);
            let held = c.held.as_ref().filter(|_| !c.here).map(|h| h.1.clone());
            api.set_call_at(c.at.clone().or(held).unwrap_or_default().into());
            api.set_call_mine(c.at.is_some());
            if old.call.as_ref().is_none_or(|o| o.others != c.others) {
                let row = |o: &view::CallPlace| CallPlace { id: (&o.id).into(), name: (&o.name).into(), kind: (&o.kind).into(), on: o.on };
                api.set_call_others(model(c.others.iter().map(row).collect()));
            }
            api.set_call_moving(c.moving);
            api.set_call_muted(c.muted);
            api.set_caller_number((&c.number).into());
            api.set_call_app((&c.app).into());
            api.set_call_time(c.since.map(|t| clock(t.elapsed().as_millis() as u64)).unwrap_or_default());
            let photo = self.image(c.photo.as_ref());
            api.set_has_caller_photo(photo.is_some());
            api.set_caller_photo(photo.unwrap_or_default());
            let tint = self.tint(c.photo.as_ref());
            api.set_has_caller_tint(tint.is_some());
            api.set_caller_tint(colour(tint.unwrap_or_default()));
        }

        if v.pairing.link != old.pairing.link
            && let Some(l) = &v.pairing.link
        {
            api.set_link(l.into());
        }
        let code = |p: &view::Pairing| p.give.as_ref().map_or_else(|| p.link.clone(), |g| g.link.clone());
        let now = code(&v.pairing);
        if now != code(&old.pairing) {
            api.set_qr(now.as_deref().map(qr).unwrap_or_default());
        }
        let give = v.pairing.give.clone().unwrap_or_default();
        api.set_can_give(v.pairing.can_give);
        api.set_giving(v.pairing.give.is_some());
        api.set_give_link(give.link.as_deref().unwrap_or_default().trim_start_matches("http://").into());
        api.set_give_more(give.more);
        api.set_give_says(give.says.into());
        api.set_give_part(give.part);
        api.set_pairing(v.pairing.link.is_some());
        api.set_code(v.pairing.code.clone().unwrap_or_default().into());
        api.set_code_name((&v.pairing.code_name).into());
        api.set_code_waiting(v.pairing.waiting);
        api.set_pair_error(v.pairing.error.clone().unwrap_or_default().into());
        if v.pairing.code.is_some() && old.pairing.code.is_none() {
            api.set_page(Page::Devices);
        }

        self.look_after_guest(w);
        api.set_toast(v.toast.clone().unwrap_or_default().into());
        if let (Some(text), Some(tx)) = (v.toast.as_ref().filter(|t| old.toast.as_ref() != Some(*t) && !api.get_focused() && anywhere::lately()), &self.tx) {
            let _ = tx.send(Input::Ui(Action::Tell { text: text.clone() }));
        }
        let s = &v.settings;
        if s.spoken != old.settings.spoken && !s.spoken.is_empty() {
            speak(s.spoken);
        }
        api.set_language((&s.language).into());
        api.set_name((&s.name).into());
        api.set_kind((&s.kind).into());
        api.set_download_dir((&s.download_dir).into());
        api.set_sync_clipboard(s.sync_clipboard);
        api.set_show_notifications(s.show_notifications);
        api.set_tell_news(s.tell_news);
        api.set_pause_on_call(s.pause_on_call);
        api.set_low_batteries(s.low_batteries);
        api.set_microphones(s.microphones);
        api.set_take_drags(s.take_drags);
        api.set_from_anywhere(s.from_anywhere);
        api.set_door(match &s.door {
            Door::Off => "",
            Door::Looking => "looking",
            Door::Open { .. } => "open",
            Door::Meets => "meets",
            Door::Shut { why: Shut::NoRouter } => "no-router",
            Door::Shut { why: Shut::Shared } => "shared",
            Door::Shut { why: Shut::Refused } => "refused",
        }.into());
        api.set_has_wifi(s.wifi_awake.is_some());
        api.set_wifi_awake(s.wifi_awake == Some(true));
        if let Some(tx) = self.tx.as_ref().filter(|_| api.get_can_take()) {
            tray::set(s.take_drags, w, tx);
        }
        api.set_just_type(s.just_type);
        if let Some(tx) = &self.tx {
            anywhere::set(s.just_type, w, tx);
        }
        api.set_unlock_by_phone(s.unlock_by_phone);
        api.set_phone_speaker(s.phone_speaker);
        api.set_cover_colors(s.cover_colors);
        api.set_photos_first(s.photos_first);
        api.set_size(i32::from(if s.size == 0 { 100 } else { s.size }));
        if size::own(s.size) {
            size::settle_main(w.window());
        }
        api.set_shared_folder(s.shared_folder.clone().unwrap_or_default().into());
        api.set_shared_changes(s.shared_changes);
        api.set_may(match s.may {
            None | Some(May::Yes) => "",
            Some(May::Asks | May::No) => "no",
            Some(May::Asking) => "asking",
            Some(May::Never) => "never",
        }.into());
        if first || s.starts != old.settings.starts {
            let row = |p: &view::Start| ProgramRow {
                id: (&p.id).into(),
                title: (&p.name).into(),
                detail: (&p.command).into(),
                picture: self.image(p.picture.as_ref()).unwrap_or_default(),
                on: true,
            };
            api.set_starts(model(s.starts.iter().map(row).collect()));
            self.programs.choose(s.starts.iter().map(|p| p.id.clone()));
        }
        api.set_browser_connected(s.browser_connected);
        api.set_camera_busy(s.camera_busy);
        if s.camera_ready != old.settings.camera_ready {
            api.set_camera_ready(s.camera_ready);
            OPEN.with_borrow(|o| o.values().for_each(|o| o.win.set_can_offer(!s.camera_ready)));
        }
    }
}

fn qr(text: &str) -> Image {
    let Ok(code) = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::L) else {
        return Image::default();
    };
    let n = code.width();
    // Whole pixels per module, or scanners struggle.
    let k = (464 / n).max(1);
    let colors = code.to_colors();
    let size = (n * k) as u32;
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(size, size);
    for (i, p) in buf.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i % (n * k) / k, i / (n * k) / k);
        let dark = colors[y * n + x] == qrcode::Color::Dark;
        *p = if dark { Rgba8Pixel::new(0x17, 0x1b, 0x33, 255) } else { Rgba8Pixel::new(255, 255, 255, 255) };
    }
    Image::from_rgba8(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_lines_come_in_with_a_movement() {
        let line = |t: &str| Line { text: t.into(), last: true, ..Default::default() };
        let shown = VecModel::default();
        let fresh = |m: &VecModel<Line>| m.iter().map(|l| (l.text.to_string(), l.fresh)).collect::<Vec<_>>();
        update_lines(&shown, vec![line("a"), line("b")], false);
        assert_eq!(fresh(&shown), [("a".into(), false), ("b".into(), false)]);
        update_lines(&shown, vec![line("a"), Line { last: false, ..line("b") }, line("c")], true);
        assert_eq!(fresh(&shown), [("a".into(), false), ("b".into(), false), ("c".into(), true)]);
        assert!(!shown.row_data(1).unwrap().last);
        // One that could not be sent is taken back.
        update_lines(&shown, vec![line("a"), line("b")], true);
        assert_eq!(shown.row_count(), 2);
        update_lines(&shown, vec![line("x")], false);
        assert_eq!(fresh(&shown), [("x".into(), false)]);
    }

    #[test]
    fn the_sign_names_whoever_sees_what() {
        let v = |screen: &[&str], camera: &[&str]| {
            let all = |n: &[&str]| n.iter().map(|n| n.to_string()).collect();
            View { screen_shown: all(screen), camera_shown: all(camera), screen_used: !screen.is_empty(), ..Default::default() }
        };
        assert_eq!(seen_by(&v(&[], &[])), None);
        assert_eq!(seen_by(&v(&["A"], &[])).unwrap(), "A can see and use this computer");
        assert_eq!(seen_by(&v(&[], &["A", "B"])).unwrap(), "A and B can see through this camera");
        assert_eq!(seen_by(&v(&["A"], &["A"])).unwrap(), "A can see and use this computer. A can see through this camera");
        assert_eq!(seen_by(&v(&["A"], &["B"])).unwrap(), "A can see and use this computer. B can see through this camera");
        let heard = View { camera_heard: true, ..v(&[], &["A"]) };
        assert_eq!(seen_by(&heard).unwrap(), "A can see and hear what goes on here");
        let away = View { screen_away: true, ..v(&["A"], &["A", "B"]) };
        assert_eq!(seen_by(&away).unwrap(), "Waiting for A and B to come back");
    }

    #[test]
    fn rows_come_and_go_with_a_movement() {
        let rows = |s: &str| s.chars().map(|c| AlertRow { key: c.to_string().into(), ..Default::default() }).collect::<Vec<_>>();
        // + is new, - is about to go.
        let look = |m: &VecModel<AlertRow>| {
            m.iter().map(|r| format!("{}{}{}", if r.fresh { "+" } else { "" }, if r.leaves { "-" } else { "" }, r.key)).collect::<String>()
        };
        let shown = VecModel::default();
        for (now, then, after) in [
            ("abc", "+a+b+c", "abc"),
            ("abc", "abc", "abc"),
            ("xabc", "+xabc", "xabc"),
            ("xc", "x-a-bc", "xc"),
            // One that is said again goes to the top.
            ("cx", "+cx-c", "cx"),
            ("", "-c-x", ""),
            ("pq", "+p+q", "pq"),
            ("rs", "+r+s-p-q", "rs"),
        ] {
            update_rows(&shown, rows(now));
            assert_eq!(look(&shown), then, "{now}");
            tidy(&shown);
            assert_eq!(look(&shown), after);
        }
        // It comes back while it leaves.
        update_rows(&shown, rows("s"));
        update_rows(&shown, rows("rs"));
        assert_eq!(look(&shown), "+r-rs");
        tidy(&shown);
        assert_eq!(look(&shown), "rs");
    }

    #[test]
    fn emoji_alone_are_large() {
        for s in ["❤️", "😂😂😂", "👍🏽", "👨‍👩‍👧", "🇧🇷", "🎉 🎂"] {
            assert!(only_emoji(s), "{s}");
        }
        for s in ["", "ok 👍", "😂😂😂😂", "12", "Olá"] {
            assert!(!only_emoji(s), "{s}");
        }
    }

    #[test]
    fn messages_of_one_person_belong_together_until_time_passes() {
        let line = |who: Option<&str>, min: u64| view::Line { sender: who.map(Into::into), text: "x".into(), time_ms: 1_700_000_000_000 + min * 60_000 };
        let c = view::Chat { title: "Ana".into(), lines: vec![line(Some("Ana"), 0), line(Some("Ana"), 1), line(None, 2), line(None, 60)], ..Default::default() };
        let l = lines(&c);
        assert_eq!(l.iter().map(|l| (l.first, l.last)).collect::<Vec<_>>(), [(true, false), (false, true), (true, true), (true, true)]);
        assert_eq!(l.iter().map(|l| !l.stamp.is_empty()).collect::<Vec<_>>(), [true, false, false, true]);
        assert!(!l[0].group && l[0].sender.is_empty());

        let c = view::Chat { title: "Friends".into(), lines: ["Marina", "Rui Tavares", "Ana", "Marina"].map(|w| line(Some(w), 0)).into(), ..Default::default() };
        let l = lines(&c);
        assert!(l[0].tone != l[1].tone && l[1].tone != l[2].tone && l[0].tone != l[2].tone);
        assert_eq!(l[0].tone, l[3].tone);
    }
}
