//! Seeing the screen of another device, and showing this one. The same with cameras. Whoever is
//! shown has to say yes, and can see all the time that it is so.

use wunoo_core::say;

use super::*;
use crate::{input::{self, Seat}, system::{hurry::Hurry, portal::{self, Allowed}, reach, screen::{Cast, Eyes, Found, Lens, Looks, Next, Showing}, sound}};

/// How long a question waits. Whoever asked waits a little longer.
const PATIENCE: Duration = Duration::from_secs(60);
/// Nobody has read a question sooner than that.
const TO_READ: Duration = Duration::from_millis(400);

struct Asked {
    id: String,
    peer: String,
    sight: Sight,
    /// To be shown in a call there, and for no longer than that.
    call: bool,
    of: Of,
    /// Not the screen that is here, but one more, of that size.
    added: Option<(u32, u32)>,
}

/// What a device asks for.
#[derive(Clone, PartialEq)]
enum Of {
    Screen,
    /// For this program there, or for whoever looks if it has no name.
    Camera(String),
    /// To hear the microphone, too, while it sees through the camera under this id.
    Microphone(String),
}

/// What the other side can do with: HEVC, and the pointer for itself.
pub(super) type Sight = (bool, bool);

/// What the desktop gives away with Wayland once somebody has allowed it, and its pictures.
pub struct Given(Option<Arc<Allowed>>, Cast);

impl Given {
    async fn ask(pointer: bool, added: Option<(u32, u32)>) -> Result<Self> {
        if let Some(size) = added && portal::adds_headless() {
            let cast = tokio::task::spawn_blocking(move || Cast::headless(size)).await??;
            return Ok(Self(None, cast));
        }
        let a = Arc::new(if added.is_some() { portal::added(pointer).await? } else { portal::screen(pointer).await? });
        let cast = match Self::open(&a, added).await {
            Ok(cast) => cast,
            Err(e) => {
                if added.is_some() {
                    portal::forget_added();
                }
                return Err(e);
            }
        };
        if added.is_some() {
            a.remember_added();
            if let Err(e) = a.go_straight().await {
                tracing::warn!("the new monitor can only be seen: {e:#}");
            }
        }
        Ok(Self(Some(a), cast))
    }

    async fn open(a: &Allowed, added: Option<(u32, u32)>) -> Result<Cast> {
        let (pipe, node) = (a.pipe().await?, a.monitor.context("no monitor was chosen")?.node);
        tokio::task::spawn_blocking(move || Cast::new(pipe, node, added)).await?
    }
}

/// What there is to be shown.
enum Shows {
    /// The desktop gives it away with Wayland.
    Screen(Option<Given>),
    Camera(Lens),
}

/// Ends with this.
pub(super) struct Until(pub(super) tokio::task::AbortHandle);

impl Drop for Until {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct Shown {
    id: String,
    peer: String,
    call: bool,
    /// It is a monitor that exists only there.
    added: bool,
    /// It is what the camera sees, and not the screen.
    camera: bool,
    /// Which one.
    lens: Option<String>,
    /// Where another camera can take over.
    next: Option<Next>,
    /// It is about to be turned on.
    turns: Option<Until>,
    /// The link is gone. It goes on when there is another one.
    away: bool,
    /// Whoever sees it can use it, too.
    used: bool,
    /// And wants to hear it.
    heard: bool,
    /// Nobody has to allow that any more. It holds until this ends.
    may_hear: bool,
    /// Dropping these ends it.
    sound: Option<sound::Said>,
    live: Showing,
    _seat: Option<Seat>,
    _first: Hurry,
    _allowed: Option<(Arc<Allowed>, Until)>,
}

struct Seen {
    id: String,
    peer: String,
    /// It is its camera, and not its screen.
    camera: bool,
    /// There was something to see.
    begun: bool,
    /// When the user last asked for it again.
    again: Option<Instant>,
    /// It has said that it can be heard, too.
    hearable: bool,
    /// The user wants to hear it here, also if that has to wait.
    wants: bool,
    /// What it sends is played.
    sound: Option<sound::Going>,
    _first: Hurry,
}

#[derive(Default)]
pub(super) struct Screens {
    asked: Vec<Asked>,
    /// The first of them, and since when it is there to be read.
    asking: Option<(String, Instant)>,
    /// After that, the desktop has a question of its own.
    pub(super) desktop_asks: bool,
    /// The user has said yes, and now the desktop asks as well.
    waits: Vec<(Asked, Until)>,
    shown: Vec<Shown>,
    /// Shown as the user here asked, so there is no need for another yes.
    offered: Vec<Asked>,
    seen: Vec<Seen>,
    /// The cameras of this computer that the others may ask for, best first.
    lenses: Vec<Found>,
}

impl Screens {
    /// The device that sees this screen, or whose screen is seen here.
    pub(super) fn with(&self) -> Option<&str> {
        let seen = self.seen_now().map(|s| s.peer.as_str());
        self.shown.iter().map(|s| s.peer.as_str()).chain(seen).next()
    }

    /// The windows in which there is one of another device to be seen.
    pub(super) fn windows(&self) -> Vec<&str> {
        self.seen_now().map(|s| s.id.as_str()).collect()
    }

    pub(super) fn sees(&self, peer: &str) -> bool {
        self.seen_now().any(|s| s.peer == peer)
    }

    fn seen_now(&self) -> impl Iterator<Item = &Seen> {
        self.seen.iter().filter(|s| s.begun)
    }
}

/// How large a monitor for a screen with so many dots is. What programs draw has to be large enough there
/// to be read, so smaller screens get fewer.
fn for_it((w, h): (u32, u32), kind: DeviceKind) -> (u32, u32) {
    let (w, h) = (w.max(h), w.min(h));
    // It does not say, or that is several monitors beside each other.
    if h < 200 || w * 2 > h * 5 {
        return if kind == DeviceKind::Phone { (1280, 720) } else { (1920, 1080) };
    }
    let most = match kind {
        DeviceKind::Phone => 1440,
        DeviceKind::Tablet => 1600,
        _ => 1920,
    };
    let to = |v: u32| if w > most { v * most / w } else { v };
    (to(w) & !1, to(h) & !1)
}

/// Whoever holds a device is asked to let it be seen here.
fn asking(id: &str, camera: bool) -> Msg {
    let (id, hevc) = (id.to_string(), Eyes::know_hevc());
    if camera {
        Msg::CameraAsk { id, hevc, halves: true, app: String::new() }
    } else {
        let (width, height) = reach::desk().map_or((0, 0), |((_, _, w, h), _)| (w.into(), h.into()));
        Msg::ScreenAsk { id, hevc, pointer: true, halves: true, width, height }
    }
}

impl App {
    /// Which device asks, for the window.
    pub(super) fn screen_asked(&self) -> Option<String> {
        self.screens.asked.first().map(|a| self.name_of(&a.peer))
    }

    /// The question, so that the answer is to this one.
    pub(super) fn asked_id(&self) -> String {
        self.screens.asked.first().map(|a| a.id.clone()).unwrap_or_default()
    }

    /// What it asks for, and the program there that wants it, if any.
    pub(super) fn asked_for(&self) -> (&'static str, String) {
        match self.screens.asked.first().map(|a| &a.of) {
            Some(Of::Camera(app)) => ("camera", app.clone()),
            Some(Of::Microphone(_)) => ("microphone", String::new()),
            _ => ("screen", String::new()),
        }
    }

    pub(super) fn screen_shown(&self) -> Vec<String> {
        self.screens.shown.iter().filter(|s| !s.camera).map(|s| self.name_of(&s.peer)).collect()
    }

    /// Those that see through the camera of this computer.
    pub(super) fn camera_shown(&self) -> Vec<String> {
        self.screens.shown.iter().filter(|s| s.camera).map(|s| self.name_of(&s.peer)).collect()
    }

    /// And one of those hears through the microphone.
    pub(super) fn camera_heard(&self) -> bool {
        self.screens.shown.iter().any(|s| s.camera && s.sound.is_some())
    }

    /// Whether any of this can be seen elsewhere.
    pub(super) fn is_seen(&self) -> bool {
        !self.screens.shown.is_empty()
    }

    /// None of those is within reach now.
    pub(super) fn screen_away(&self) -> bool {
        !self.screens.shown.is_empty() && self.screens.shown.iter().all(|s| s.away)
    }

    pub(super) fn screen_heard(&self) -> bool {
        self.screens.shown.iter().any(|s| !s.camera && s.sound.is_some())
    }

    pub(super) fn screen_used(&self) -> bool {
        self.screens.shown.iter().any(|s| s.used)
    }

    pub(super) fn see_screen(&mut self, peer: String) -> Result<()> {
        if self.is_open(&peer, false) {
            return Ok(());
        }
        self.look(peer, handoff::new_id(), false, false)
    }

    /// Whether it is seen here already. Then its window comes to the front, and nobody is asked again.
    fn is_open(&mut self, peer: &str, camera: bool) -> bool {
        let Some(s) = self.screens.seen.iter_mut().find(|s| s.peer == peer && s.camera == camera) else { return false };
        s.again = Some(Instant::now());
        if let Some(ui) = &self.ui {
            ui.raise_screen(&s.id);
        }
        true
    }

    pub(super) fn see_camera(&mut self, peer: String) -> Result<()> {
        let p = self.peers.iter().find(|p| p.id == peer).with_context(|| say!("That device is not one of yours"))?;
        if is_online(p) && !p.camera {
            bail!(say!("{} has no camera that it could lend, or an older Wunoo", p.name));
        }
        if let Some(app) = self.camera_user(&peer) {
            bail!(say!("{} has it already", app));
        }
        if self.is_open(&peer, true) {
            return Ok(());
        }
        self.look(peer, handoff::new_id(), true, false)
    }

    /// `monitor`: as one more for that device.
    fn look(&mut self, peer: String, id: String, camera: bool, monitor: bool) -> Result<()> {
        let Some(ui) = self.ui.clone() else { bail!(say!("Wunoo runs without a window")) };
        // One window for each screen, and one for each camera.
        if let Some(old) = self.screens.seen.iter().find(|s| s.peer == peer && s.camera == camera).map(|s| s.id.clone()) {
            self.close_screen(&old);
        }
        let kind = self.peers.iter().find(|p| p.id == peer).map_or("desktop", |p| kind_name(p.kind));
        let sight = ui::Sight { id: id.clone(), peer: peer.clone(), device: self.name_of(&peer), kind, camera, monitor, way: None };
        let viewer = ui.open_screen(sight, self.node.use_screen(peer.clone(), id.clone()), self.tx.clone())?;
        self.node.watch_screen(peer.clone(), id.clone(), viewer);
        self.screens.seen.push(Seen { id: id.clone(), peer: peer.clone(), camera, begun: false, again: None, hearable: false, wants: false, sound: None, _first: Hurry::begin() });
        if let Err(e) = self.send(&peer, asking(&id, camera)) {
            self.close_screen(&id);
            return Err(e);
        }
        self.remind(id, PATIENCE + Duration::from_secs(10));
        Ok(())
    }

    /// That device is back. Whatever it was asked and has not answered yet, it has forgotten.
    pub(super) fn ask_again(&self, peer: &str) {
        for s in self.screens.seen.iter().filter(|s| s.peer == peer && !s.begun) {
            self.node.send(peer.into(), asking(&s.id, s.camera));
        }
        self.ask_camera_again(peer);
        self.ask_microphone_again(peer);
    }

    /// Whether what is done in the window is done there.
    pub(super) fn on_screen_hands(&self, peer: &str, id: &str, on: bool) {
        if let Some(ui) = &self.ui && self.screens.seen.iter().any(|s| s.id == id && s.peer == peer && !s.camera) {
            ui.set_usable(id, on);
        }
    }

    /// Whether that device is heard here, or can be.
    pub(super) fn on_screen_sound(&mut self, peer: &str, id: &str, may: bool, on: bool) {
        if self.microphone_heard(peer, id, on) {
            return;
        }
        let Some(s) = self.screens.seen.iter_mut().find(|s| s.id == id && s.peer == peer) else { return };
        let first = !std::mem::replace(&mut s.hearable, true);
        if !on {
            // It was not allowed there, or it stops for a while, as for a call on a computer.
            s.wants &= may;
            s.sound = None;
        } else if s.wants && s.sound.is_none() {
            self.play(id);
        }
        let heard = self.screens.seen.iter().any(|s| s.id == id && s.sound.is_some());
        if let Some(ui) = &self.ui {
            ui.set_sound(id, heard && on);
        }
        // As it was the last time. But nobody is asked for it unless the user wants that now.
        if first && may && self.settings.hear_screens && let Err(e) = self.hear_screen(id, true) {
            self.toast(format!("{e:#}"));
        }
    }

    pub(super) fn hear_screen(&mut self, id: &str, on: bool) -> Result<()> {
        let s = self.screens.seen.iter_mut().find(|s| s.id == id).with_context(|| say!("That screen is not seen any more"))?;
        (s.wants, s.sound) = (on, None);
        let peer = s.peer.clone();
        if on {
            self.play(id);
            // It would hear itself, and that again and again.
            for s in self.screens.shown.iter_mut().filter(|s| s.peer == peer) {
                s.heard = false;
            }
        } else if let Some(ui) = &self.ui {
            ui.set_sound(id, false);
        }
        self.send(&peer, Msg::ScreenSoundAsk { id: id.into(), on })
    }

    /// Plays what comes from the device that is seen there.
    fn play(&mut self, id: &str) {
        let Some(i) = self.screens.seen.iter().position(|s| s.id == id) else { return };
        let peer = self.screens.seen[i].peer.clone();
        let (tx, id) = (self.tx.clone(), id.to_string());
        let sound = sound::hear(self.node.hear(peer.clone()), &self.name_of(&peer), move |why| drop(tx.send(Input::NoSound(id, why))));
        self.screens.seen[i].sound = Some(sound);
    }

    /// Whoever sees this screen wants to hear this computer, or no longer.
    pub(super) fn on_sound_ask(&mut self, peer: &str, id: &str, on: bool) {
        let Some(i) = self.screens.shown.iter().position(|s| s.id == id && s.peer == peer) else { return };
        if on && !self.screens.shown[i].may_hear {
            return self.ask_for_microphone(peer, id);
        }
        self.screens.asked.retain(|a| a.peer != peer || !matches!(&a.of, Of::Microphone(of) if of == id));
        self.hear_from(i, on);
    }

    /// It has seen something so far. That it hears something as well takes another yes.
    fn ask_for_microphone(&mut self, peer: &str, of: &str) {
        let of = Of::Microphone(of.into());
        if self.screens.asked.iter().any(|a| a.of == of && a.peer == peer) {
            return;
        }
        let id = handoff::new_id();
        self.screens.asked.push(Asked { id: id.clone(), peer: peer.into(), sight: (false, false), call: false, of, added: None });
        self.remind(id, PATIENCE);
    }

    /// The one that sees this hears it as well, or no longer.
    fn hear_from(&mut self, i: usize, on: bool) {
        let (id, peer) = (self.screens.shown[i].id.clone(), self.screens.shown[i].peer.clone());
        let (id, peer) = (id.as_str(), peer.as_str());
        // It hears one thing at a time.
        for s in self.screens.shown.iter_mut().filter(|s| s.peer == peer) {
            s.heard = if s.id == id { on } else { s.heard && !on };
        }
        if on && self.calls.iter().any(|c| c.1.here) {
            let text = say!("{} can be heard again when the call on it is over", self.settings.name);
            self.node.send(peer.into(), Msg::Problem { text });
            self.node.send(peer.into(), Msg::ScreenSound { id: id.into(), may: true, on: false });
        }
        let both = self.screens.seen.iter().find(|s| on && s.peer == peer && s.wants).map(|s| s.id.clone());
        if let Some(id) = both {
            let _ = self.hear_screen(&id, false);
        }
    }

    /// Those who want to hear this computer do so, except while somebody calls and is heard here:
    /// they would hear themselves, and the user would not hear them.
    pub(super) fn let_hear(&mut self) {
        let call = self.calls.iter().any(|c| c.1.here);
        for s in &mut self.screens.shown {
            let on = s.heard && !call;
            if on == s.sound.is_some() {
                continue;
            }
            s.sound = on.then(|| {
                let (tx, id) = (self.tx.clone(), s.id.clone());
                let failed = move |why| drop(tx.send(Input::NoSound(id, why)));
                if s.camera { sound::lend(s.live.voice(), failed) } else { sound::say(s.live.voice(), failed) }
            });
            self.node.send(s.peer.clone(), Msg::ScreenSound { id: s.id.clone(), may: s.may_hear, on });
        }
    }

    /// This computer cannot play it, or cannot let others hear what it plays.
    pub(super) fn no_sound(&mut self, id: &str, why: String) {
        if self.hear_display(id, false) {
            self.toast(why);
        } else if self.screens.seen.iter().any(|s| s.id == id) {
            let _ = self.hear_screen(id, false);
            self.toast(why);
        } else if let Some(s) = self.screens.shown.iter_mut().find(|s| s.id == id) {
            s.heard = false;
            let peer = s.peer.clone();
            self.node.send(peer, Msg::Problem { text: say!("{} cannot be heard: {}", self.settings.name, why) });
        }
    }

    pub(super) fn ask_hands(&self, id: String) -> Result<()> {
        let s = self.screens.seen.iter().find(|s| s.id == id).with_context(|| say!("That screen is not seen any more"))?;
        self.send(&s.peer, Msg::ScreenHandsAsk { id })
    }

    pub(super) fn on_hands(&mut self, news: input::News) {
        match news {
            input::News::Usable { peer, id } => {
                self.visit_begins(&peer, &id);
                if self.screens.shown.iter().any(|s| s.id == id) {
                    self.node.send(peer, Msg::ScreenHands { id, on: true });
                }
            }
            input::News::Cannot { peer, why } => {
                if !self.visit_refused(&peer, &why) {
                    self.node.send(peer, Msg::Problem { text: why });
                }
            }
        }
    }

    fn remind(&self, id: String, after: Duration) {
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            let _ = tx.send(Input::ScreenDue(id));
        });
    }

    /// Nobody has answered by now, here or there.
    pub(super) fn screen_due(&mut self, id: &str) {
        if let Some(s) = self.screens.seen.iter().find(|s| s.id == id && !s.begun) {
            let text = say!("{} did not answer", self.name_of(&s.peer));
            self.toast(text);
            self.close_screen(id);
        }
        self.screens.offered.retain(|o| o.id != id);
        if let Some(i) = self.screens.asked.iter().position(|a| a.id == id) {
            let reason = say!("Nobody answered on {}", self.settings.name);
            self.refuse(i, reason);
        }
    }

    pub(super) fn screen_begun(&mut self, id: &str) {
        if let Some(s) = self.screens.seen.iter_mut().find(|s| s.id == id) {
            s.begun = true;
        }
    }

    /// The user has seen enough, or never got to see anything.
    pub(super) fn close_screen(&mut self, id: &str) {
        if self.close_display(id) {
            return;
        }
        let Some(i) = self.screens.seen.iter().position(|s| s.id == id) else { return };
        let s = self.screens.seen.remove(i);
        self.node.stop_watching(s.id.clone());
        self.node.send(s.peer, Msg::ScreenEnd { id: s.id, reason: String::new() });
        if let Some(ui) = &self.ui {
            ui.close_screen(id);
        }
    }

    /// No more pictures come, and it was not us who ended it.
    pub(super) fn screen_gone(&mut self, id: &str) {
        let Some(s) = self.screens.seen.iter().find(|s| s.id == id) else { return };
        if s.camera && self.camera_user(&s.peer).is_some() {
            // A program has them now.
            return self.close_screen(id);
        }
        let name = self.name_of(&s.peer);
        let online = self.online().any(|p| p.id == s.peer);
        if online && s.again.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
            // Its pictures had stopped by then, but nobody knew that they would not go on.
            let (peer, camera) = (s.peer.clone(), s.camera);
            if let Err(e) = self.look(peer, handoff::new_id(), camera, false) {
                self.toast(format!("{e:#}"));
            }
            return;
        }
        self.toast(if online {
            if s.camera { say!("{} no longer lends its camera", name) } else { say!("{} no longer shows its screen", name) }
        } else {
            say!("{} is out of reach", name)
        });
        self.close_screen(id);
    }

    pub(super) fn close_camera_window(&mut self, peer: &str) {
        if let Some(id) = self.screens.seen.iter().find(|s| s.camera && s.peer == peer).map(|s| s.id.clone()) {
            self.close_screen(&id);
        }
    }

    /// Shows it on the phone on which they talk. The app they talk in can share what that shows.
    pub(super) fn show_in_call(&mut self) -> Result<()> {
        let (peer, _) = self.call().filter(|(_, c)| c.in_app()).with_context(|| say!("There is no call that could show it"))?;
        self.show_screen(peer.clone(), true)
    }

    /// It was only there for the call.
    pub(super) fn call_over(&mut self, peer: &str) {
        self.screens.offered.retain(|o| !o.call || o.peer != peer);
        self.screens.waits.retain(|(a, _)| !a.call || a.peer != peer);
        self.screens.shown.retain(|s| !s.call || s.peer != peer);
    }

    /// That device becomes one more monitor of this computer, or is none any more.
    pub(super) fn add_monitor(&mut self, peer: String) -> Result<()> {
        if self.is_monitor(&peer) {
            self.screens.shown.retain(|s| !s.added || s.peer != peer);
            self.nobody_hears();
            return Ok(());
        }
        if !portal::adds() {
            bail!(say!("The desktop of this computer cannot add a monitor"));
        }
        self.show_as(peer, false, Some((0, 0)))
    }

    /// Nobody sees what is here, only what was added.
    pub(super) fn only_added(&self) -> bool {
        let mut all = self.screens.shown.iter().filter(|s| !s.camera).peekable();
        all.peek().is_some() && all.all(|s| s.added)
    }

    pub(super) fn is_monitor(&self, peer: &str) -> bool {
        self.screens.shown.iter().any(|s| s.added && s.peer == peer)
    }

    pub(super) fn show_screen(&mut self, peer: String, call: bool) -> Result<()> {
        self.show_as(peer, call, None)
    }

    fn show_as(&mut self, peer: String, call: bool, added: Option<(u32, u32)>) -> Result<()> {
        let id = handoff::new_id();
        self.send(&peer, Msg::ScreenOffer { id: id.clone(), monitor: added.is_some() })?;
        self.toast(say!("Waiting for {} to open", self.name_of(&peer)));
        self.screens.offered.push(Asked { id: id.clone(), peer, sight: (false, false), call, of: Of::Screen, added });
        // Enough to find the other device and tap on it.
        self.remind(id, PATIENCE);
        Ok(())
    }

    pub(super) fn on_screen_offer(&mut self, peer: String, id: String, monitor: bool) {
        if let Err(e) = self.look(peer.clone(), id.clone(), false, monitor) {
            self.node.send(peer, Msg::ScreenEnd { id, reason: format!("{e:#}") });
        }
    }

    /// A camera was plugged in, or is gone.
    pub(super) fn on_lens(&mut self, found: Vec<Found>) {
        tracing::debug!(?found, "the cameras of this computer");
        self.screens.lenses = found;
        // Somebody has to be able to agree.
        self.node.set_camera(!self.screens.lenses.is_empty() && self.ui.is_some());
    }

    /// The camera that is lent, or would be.
    fn lens(&self) -> Option<&Found> {
        let all = &self.screens.lenses;
        // The one that was chosen may have been away when this began.
        if let Some(s) = self.screens.shown.iter().find(|s| s.camera && s.turns.is_none())
            && let Some(f) = all.iter().find(|f| Some(&f.node) == s.lens.as_ref())
        {
            return Some(f);
        }
        all.iter().find(|f| Some(&f.node) == self.settings.lent_camera.as_ref()).or(all.first())
    }

    /// All that could be, to choose from.
    pub(super) fn lenses(&self) -> Vec<LensView> {
        let all = &self.screens.lenses;
        let used = self.lens().map(|f| f.node.clone());
        let name = |i: usize| {
            // Two of the same kind can only be counted.
            let before = all[..i].iter().filter(|f| f.name == all[i].name).count();
            if before == 0 { all[i].name.clone() } else { format!("{} {}", all[i].name, before + 1) }
        };
        (0..all.len()).map(|i| LensView { id: all[i].node.clone(), name: name(i), used: Some(&all[i].node) == used.as_ref() }).collect()
    }

    /// Lends this camera from now on, or the next one after the one that is lent. Whoever sees
    /// through it goes on to see through this one.
    pub(super) fn choose_lens(&mut self, node: Option<&str>) {
        let all = &self.screens.lenses;
        let before = self.lens().map(|f| f.node.clone());
        let to = match node {
            Some(n) => all.iter().find(|f| f.node == n),
            None => all.iter().position(|f| Some(&f.node) == before.as_ref()).and_then(|i| all.get((i + 1) % all.len())),
        };
        let Some(to) = to.filter(|f| Some(&f.node) != before.as_ref()).cloned() else { return };
        self.settings.lent_camera = Some(to.node.clone());
        self.settings.save(&data_dir());
        for i in 0..self.screens.shown.len() {
            if self.screens.shown[i].camera {
                self.screens.shown[i].turns = Some(self.open_lens(&self.screens.shown[i].id, Some(to.clone())));
            }
        }
        for i in 0..self.screens.waits.len() {
            if self.screens.waits[i].0.of != Of::Screen {
                self.screens.waits[i].1 = self.open_lens(&self.screens.waits[i].0.id, Some(to.clone()));
            }
        }
    }

    /// Turning it on takes a moment.
    fn open_lens(&self, id: &str, of: Option<Found>) -> Until {
        let (tx, id) = (self.tx.clone(), id.to_string());
        let opens = tokio::spawn(async move {
            let lens = tokio::task::spawn_blocking(move || Lens::new(&of.context("the camera is gone")?)).await;
            let _ = tx.send(Input::LensOpen(id, lens.map_err(anyhow::Error::from).flatten()));
        });
        Until(opens.abort_handle())
    }

    pub(super) fn on_camera_ask(&mut self, peer: String, id: String, hevc: bool, app: String) {
        // It comes from there.
        let app = app.chars().filter(|c| !c.is_control()).take(60).collect();
        self.on_ask(peer, id, (hevc, false), Of::Camera(app));
    }

    /// `dots`: how large the screen there is.
    pub(super) fn on_screen_ask(&mut self, peer: String, id: String, sight: Sight, dots: (u32, u32)) {
        if let Some(i) = self.screens.offered.iter().position(|o| o.id == id && o.peer == peer) {
            let o = self.screens.offered.remove(i);
            self.toast = None;
            let added = o.added.map(|_| for_it(dots, self.peers.iter().find(|p| p.id == peer).map_or(DeviceKind::Desktop, |p| p.kind)));
            // GNOME takes down where the pointer is right before each picture, and then finds that it is too early for
            // the picture itself: with the pointer on a monitor that it has made, one sees what was there before.
            // So it comes in the picture.
            let sight = (sight.0, sight.1 && added.is_none());
            self.begin_showing(Asked { sight, added, ..o });
            return;
        }
        self.on_ask(peer, id, sight, Of::Screen);
    }

    fn on_ask(&mut self, peer: String, id: String, sight: Sight, of: Of) {
        // It was out of reach for a moment, and asks again.
        if self.screens.asked.iter().chain(self.screens.waits.iter().map(|(a, _)| a)).any(|a| a.id == id && a.peer == peer) {
            return;
        }
        if self.ui.is_none() {
            let reason = say!("Nobody can agree on {}: Wunoo runs without a window", self.settings.name);
            self.node.send(peer, Msg::ScreenEnd { id, reason });
            return;
        }
        if of != Of::Screen && self.screens.lenses.is_empty() {
            let reason = say!("{} has no camera", self.settings.name);
            self.node.send(peer, Msg::ScreenEnd { id, reason });
            return;
        }
        // It only waits for the last one it asked for.
        self.screens.asked.retain(|a| a.peer != peer || matches!(a.of, Of::Microphone(_)));
        self.screens.asked.push(Asked { id: id.clone(), peer, sight, call: false, of, added: None });
        self.remind(id, PATIENCE);
    }

    /// The first question is there to be read, in the window and as a notification. When it is
    /// answered, or nobody wants an answer any more, the next one comes.
    pub(super) fn ask_next(&mut self) {
        let first = self.screens.asked.first();
        if first.map(|a| &a.id) == self.screens.asking.as_ref().map(|(id, _)| id) {
            return;
        }
        let Some(a) = first else {
            self.screens.asking = None;
            return self.close_popup("screen".into());
        };
        let (id, name) = (a.id.clone(), self.name_of(&a.peer));
        let (title, body, yes) = match &a.of {
            Of::Camera(app) => {
                let who = if app.is_empty() { &name } else { app };
                (say!("Lend this camera to {}?", name), say!("{} can see through it until you stop", who), say!("Lend it"))
            }
            Of::Microphone(_) => {
                (say!("Lend this microphone to {}, too?", name), say!("What it hears can be heard there until you stop"), say!("Lend it"))
            }
            Of::Screen => {
                self.screens.desktop_asks = portal::asks_for_screen();
                let body = if self.screens.desktop_asks {
                    say!("It can be seen there until you stop. Your desktop asks next, also whether it can be used")
                } else {
                    say!("This computer can be seen and used there until you stop")
                };
                (say!("Show this screen on {}?", name), body, say!("Show it"))
            }
        };
        self.popup(Popup {
            tag: "screen".into(),
            title,
            body,
            actions: vec![(format!("show {id}"), yes), (format!("refuse {id}"), say!("Not now"))],
            urgent: true,
            ..Default::default()
        });
        self.screens.asking = Some((id, Instant::now()));
        self.show();
    }

    /// `id`: the question that was there to be read.
    pub(super) fn answer_screen(&mut self, id: &str, yes: bool) -> Result<()> {
        let Some((first, since)) = &self.screens.asking else { return Ok(()) };
        // It is another one by now, or came just when somebody was about to answer the one before.
        if first != id || self.screens.asked.first().is_none_or(|a| a.id != id) || (yes && since.elapsed() < TO_READ) {
            return Ok(());
        }
        if !yes {
            let me = &self.settings.name;
            let reason = if self.screens.asked[0].of == Of::Screen { say!("{} does not show its screen now", me) } else { say!("{} does not lend its camera now", me) };
            self.refuse(0, reason);
            return Ok(());
        }
        let a = self.screens.asked.remove(0);
        match &a.of {
            Of::Microphone(id) => {
                if let Some(i) = self.screens.shown.iter().position(|s| s.id == *id) {
                    self.screens.shown[i].may_hear = true;
                    self.hear_from(i, true);
                }
            }
            _ => self.begin_showing(a),
        }
        Ok(())
    }

    fn refuse(&mut self, i: usize, reason: String) {
        let a = self.screens.asked.remove(i);
        self.node.send(a.peer, match a.of {
            // It goes on seeing.
            Of::Microphone(id) => Msg::ScreenSound { id, may: false, on: false },
            _ => Msg::ScreenEnd { id: a.id, reason },
        });
    }

    fn begin_showing(&mut self, a: Asked) {
        let camera = a.of != Of::Screen;
        self.screens.shown.retain(|s| s.peer != a.peer || s.camera != camera);
        self.screens.waits.retain(|(w, _)| w.peer != a.peer || (w.of != Of::Screen) != camera);
        if camera {
            let opens = self.open_lens(&a.id, self.lens().cloned());
            return self.screens.waits.push((a, opens));
        }
        if !portal::is_needed() {
            return self.show_it(a, Shows::Screen(None));
        }
        let (tx, id, pointer, added) = (self.tx.clone(), a.id.clone(), a.sight.1, a.added);
        let asks = tokio::spawn(async move {
            let given = Given::ask(pointer, added).await;
            let _ = tx.send(Input::ScreenAllowed(id, given));
        });
        self.screens.waits.push((a, Until(asks.abort_handle())));
    }

    pub(super) fn screen_allowed(&mut self, id: &str, given: Result<Given>) {
        // By now nobody may want to see it any more.
        let Some(i) = self.screens.waits.iter().position(|(a, _)| a.id == id) else { return };
        let (a, _) = self.screens.waits.remove(i);
        match given {
            Ok(g) => self.show_it(a, Shows::Screen(Some(g))),
            Err(e) if e.is::<portal::Refused>() => {
                let reason = say!("{} does not show its screen now", self.settings.name);
                self.node.send(a.peer, Msg::ScreenEnd { id: a.id, reason });
            }
            Err(e) => self.cannot_show(a.peer, a.id, &e),
        }
    }

    /// The camera is on, or does not turn on.
    pub(super) fn lens_open(&mut self, id: &str, lens: Result<Lens>) {
        if let Some(s) = self.screens.shown.iter_mut().find(|s| s.id == id) {
            s.turns = None;
            match (lens, &s.next) {
                (Ok(l), Some(next)) => {
                    s.lens = Some(l.node.clone());
                    *next.lock() = Some(Box::new(l));
                }
                (Err(e), _) => {
                    // What was seen so far goes on.
                    tracing::warn!("no other camera: {e:#}");
                    self.toast(say!("That camera does not turn on"));
                }
                _ => {}
            }
            return;
        }
        // It goes off again if nobody wants it by now.
        let Some(i) = self.screens.waits.iter().position(|(a, _)| a.id == id) else { return };
        let (a, _) = self.screens.waits.remove(i);
        match lens {
            Ok(l) => self.show_it(a, Shows::Camera(l)),
            Err(e) => self.cannot_show(a.peer, a.id, &e),
        }
    }

    fn cannot_show(&mut self, peer: String, id: String, e: &anyhow::Error) {
        let text = format!("{e:#}");
        let mut rest = text.chars();
        let text: String = rest.next().into_iter().flat_map(char::to_uppercase).chain(rest).collect();
        tracing::warn!("cannot be shown: {text}");
        self.toast(text.clone());
        self.node.send(peer, Msg::ScreenEnd { id, reason: text });
    }

    fn show_it(&mut self, Asked { id, peer, sight, call, added, .. }: Asked, from: Shows) {
        let added = added.is_some();
        let (tx, over) = (self.tx.clone(), id.clone());
        let tell = move |l| {
            let id = over.clone();
            let _ = tx.send(match l {
                Looks::Away(away) => Input::ScreenAway(id, away),
                Looks::Over => Input::ScreenOver(id),
            });
        };
        let camera = matches!(from, Shows::Camera(_));
        let (lens, next) = if let Shows::Camera(l) = &from { (Some(l.node.clone()), Some(l.next_one())) } else { (None, None) };
        let (allowed, live) = match from {
            Shows::Camera(lens) => (None, Showing::camera(&self.node, &peer, &id, sight.0, lens, tell)),
            Shows::Screen(given) => {
                let (allowed, cast) = given.map(|Given(a, c)| (a, c)).unzip();
                (allowed.flatten(), Showing::start(&self.node, &peer, &id, sight, cast, tell))
            }
        };
        match live {
            // There is nothing to use in it. Somebody has to allow that it is heard.
            Ok(live) if camera => {
                self.node.send(peer.clone(), Msg::ScreenSound { id: id.clone(), may: false, on: false });
                self.screens.shown.push(Shown {
                    id, peer, call, added, camera, lens, next, turns: None, away: false, used: false, heard: false, may_hear: false, sound: None, live, _seat: None,
                    _first: Hurry::begin(), _allowed: None,
                });
            }
            Ok(live) => {
                let seat = Some(self.hands.shown(&peer, &id, live.area(), allowed.clone()));
                self.node.send(peer.clone(), Msg::ScreenSound { id: id.clone(), may: true, on: false });
                let allowed = allowed.map(|a| {
                    // The desktop has a button of its own that ends it.
                    let (tx, id, over) = (self.tx.clone(), id.clone(), a.over());
                    let until = tokio::spawn(async move {
                        if over.await.is_ok() {
                            let _ = tx.send(Input::ScreenOver(id));
                        }
                    });
                    (a, Until(until.abort_handle()))
                });
                let used = allowed.as_ref().is_none_or(|(a, _)| a.hands);
                self.screens.shown.push(Shown { id, peer, call, added, camera, lens, next, turns: None, away: false, used, heard: false, may_hear: true, sound: None, live, _seat: seat, _first: Hurry::begin(), _allowed: allowed });
            }
            Err(e) => self.cannot_show(peer, id, &e),
        }
    }

    pub(super) fn screen_away_now(&mut self, id: &str, away: bool) {
        let Some(s) = self.screens.shown.iter_mut().find(|s| s.id == id) else { return };
        s.away = away;
        if !away {
            // It has not heard of what changed meanwhile.
            self.node.send(s.peer.clone(), Msg::ScreenSound { id: id.into(), may: s.may_hear, on: s.sound.is_some() });
        }
    }

    pub(super) fn screen_over(&mut self, id: &str) {
        self.screens.shown.retain(|s| s.id != id);
        self.nobody_hears();
    }

    /// Nobody wants to hear any more what is not seen any more.
    fn nobody_hears(&mut self) {
        let s = &mut self.screens;
        let shown = &s.shown;
        s.asked.retain(|a| !matches!(&a.of, Of::Microphone(id) if !shown.iter().any(|s| s.id == *id)));
    }

    /// Only the camera. The screen may still be seen.
    pub(super) fn stop_lending(&mut self) {
        self.screens.waits.retain(|(a, _)| a.of == Of::Screen);
        self.screens.shown.retain(|s| !s.camera);
        self.nobody_hears();
    }

    pub(super) fn stop_showing(&mut self) {
        self.screens.offered.clear();
        self.screens.waits.clear();
        self.screens.shown.clear();
        self.nobody_hears();
    }

    /// Refused or ended by the other side, whichever of the two it was.
    pub(super) fn on_screen_end(&mut self, peer: &str, id: &str, reason: String) {
        if self.camera_ended(peer, id, &reason) || self.microphone_ended(peer, id, &reason) || self.along_ended(peer, id, &reason) {
            return;
        }
        let s = &mut self.screens;
        if s.seen.iter().any(|s| s.id == id && s.peer == peer) {
            self.close_screen(id);
            if !reason.is_empty() {
                self.toast(reason);
            }
            return;
        }
        let s = &mut self.screens;
        let offered = s.offered.len();
        s.asked.retain(|a| a.id != id || a.peer != peer);
        s.waits.retain(|(a, _)| a.id != id || a.peer != peer);
        s.offered.retain(|a| a.id != id || a.peer != peer);
        s.shown.retain(|a| a.id != id || a.peer != peer);
        if s.offered.len() < offered {
            let name = self.name_of(peer);
            self.toast(if reason.is_empty() { say!("{} did not want to see this screen", name) } else { reason });
        }
        self.nobody_hears();
    }

    /// Pictures that come or go do so again when it is back, or end by themselves.
    pub(super) fn screens_lost(&mut self, peer: &str) {
        self.screens.asked.retain(|a| a.peer != peer);
        self.screens.waits.retain(|(a, _)| a.peer != peer);
        self.screens.offered.retain(|a| a.peer != peer);
    }
}
