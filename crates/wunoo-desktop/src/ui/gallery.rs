//! Pictures of every page with made-up devices, people and pieces, in windows of many sizes. To look at
//! after a change, also on systems that are only at hand as a machine at GitHub.

use std::{path::Path, sync::Arc};

use anyhow::{Context, bail};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::*;
use crate::view::*;

type Fill = fn(&mut View);

/// Name, page, whether a call fills the window, and what is there.
const SCENES: &[(&str, Page, bool, Fill)] = &[
    ("first", Page::Now, false, |v| {
        *v = View::default();
        v.settings.name = "Desk".into();
        v.pairing.link = Some("wunoo://pair/made-up-for-a-picture".into());
        v.nearby = vec![device("n", "Kitchen tablet", "tablet")];
        v.pairing.can_give = true;
    }),
    // One more, for somebody who has some already.
    ("another", Page::Devices, false, |v| {
        v.pairing.link = Some("wunoo://pair/made-up-for-a-picture".into());
        v.nearby = vec![device("n", "Kitchen tablet", "tablet")];
        v.pairing.can_give = true;
    }),
    // "Another computer" was pressed.
    ("typed", Page::Devices, false, |v| {
        v.pairing.link = Some("wunoo://pair/made-up-for-a-picture".into());
        v.nearby = vec![device("n", "Kitchen tablet", "tablet")];
        v.pairing.can_give = true;
    }),
    ("give", Page::Now, false, |v| {
        *v = View::default();
        v.settings.name = "Desk".into();
        v.pairing.link = Some("wunoo://pair/made-up-for-a-picture".into());
        let link = Some("http://192.168.1.20:47474/k3v9xq2m".into());
        v.pairing.give = Some(Give { link, more: true, says: say!("{}% is there", 42), part: 0.42 });
    }),
    ("now", Page::Now, false, |v| v.devices.truncate(1)),
    ("quiet", Page::Now, false, |v| {
        v.devices.truncate(1);
        v.devices[0].media = None;
        (v.here, v.alerts, v.transfers) = (vec![], vec![], vec![]);
    }),
    ("several", Page::Now, false, |_| ()),
    // The cover of this computer is taken to another device.
    ("carried", Page::Now, false, |_| ()),
    // One sound on all of them, and this computer among them. Or it plays what another one does.
    ("along", Page::Now, false, |v| {
        v.transfers.clear();
        let others = v.devices.iter().filter(|d| d.online).enumerate().map(|(i, d)| (d.id.clone(), d.name.clone(), i == 0)).collect();
        v.along = Along { on: true, joins: true, others, ..Default::default() };
    }),
    ("along-with", Page::Now, false, |v| {
        v.transfers.clear();
        v.along = Along { with: v.devices[0].name.clone(), ..Default::default() };
    }),
    ("rings", Page::Now, false, |v| v.call = Some(Call { ringing: true, ..call() })),
    ("call", Page::Now, true, |v| v.call = Some(Call { here: true, ..call() })),
    ("call-there", Page::Now, true, |v| v.call = Some(call())),
    ("messages", Page::Messages, false, |_| ()),
    ("seen", Page::Messages, false, |_| ()),
    ("seen-call", Page::Now, false, |v| v.call = Some(Call { here: true, ..call() })),
    ("calls", Page::Calls, false, |_| ()),
    // Somebody is chosen. In a small window that is not to be seen.
    ("person", Page::Calls, false, |_| ()),
    ("files", Page::Files, false, |_| ()),
    ("find", Page::Files, false, |v| {
        let one = |on: &str, name: &str, folder, detail: &str| FolderEntry {
            on: on.into(), device: v.devices.iter().find(|d| d.id == on).map(|d| d.name.clone()).unwrap_or_default(),
            lends: true, name: name.into(), folder, detail: detail.into(), ..Default::default()
        };
        v.folder = Some(Folder {
            find: "lisbon".into(),
            entries: Some(vec![
                one("p", "DCIM/Lisbon 2026", true, ""),
                one("t", "Documents/Lisbon tickets.pdf", false, "212 kB"),
                one("p", "Download/lisbon map.png", false, "3.4 MB"),
                one("t", "Films/A week in Lisbon.mp4", false, "1.1 GB"),
                FolderEntry { here: true, device: "This computer".into(), lends: false, ..one("me", "Documents/Notes from Lisbon.odt", false, "38 kB") },
            ]),
            waits: vec!["Studio computer".into()],
            ..Default::default()
        });
    }),
    ("devices", Page::Devices, false, |_| ()),
    // Files from elsewhere are over the card of the tablet.
    ("brought", Page::Now, false, |_| ()),
    ("brought-files", Page::Files, false, |_| ()),
    ("desk", Page::Devices, false, |v| {
        v.devices[0].side = Some(Side::Left);
        v.devices[2].side = Some(Side::Above);
    }),
    // Somebody is about to part with the laptop.
    ("parted", Page::Devices, false, |_| ()),
    // Somebody takes the tablet from there to the right of the screen.
    ("placed", Page::Devices, false, |v| v.devices[2].side = Some(Side::Left)),
    ("settings", Page::Settings, false, |_| ()),
    // Somebody has gone out with the phone. And at home the provider lets nobody in, which is no end yet, or is one.
    ("away", Page::Now, false, |v| v.devices[0].outside = true),
    ("away-list", Page::Devices, false, |v| v.devices[0].outside = true),
    ("meets", Page::Settings, false, |v| {
        v.settings.from_anywhere = true;
        v.settings.door = wunoo_core::Door::Meets;
    }),
    ("shut", Page::Settings, false, |v| {
        v.settings.from_anywhere = true;
        v.settings.door = wunoo_core::Door::Shut { why: wunoo_core::Shut::Shared };
    }),
    // The bar beside it was pressed below its rod, and the rod then pulled up a little.
    ("pulled", Page::Settings, false, |_| ()),
    ("wish", Page::Now, false, |_| ()),
    ("wishes", Page::Now, false, |_| ()),
    ("asks", Page::Now, false, |v| {
        v.screen_asked = Some("Ana's phone".into());
        v.asked_for = ("screen", String::new());
    }),
    // Whoever only has keys has to get to the end of what scrolls, and see where they are, see [`keys`].
    ("keys-chats", Page::Messages, false, |v| {
        v.chats = (0..30).map(|i| Chat { id: format!("c{i}"), title: format!("Someone {i}"), ..v.chats[1].clone() }).collect();
    }),
    ("keys-devices", Page::Devices, false, |v| {
        v.devices = (0..12).map(|i| device(&format!("d{i}"), &format!("Tablet {i}"), "tablet")).collect();
    }),
    ("keys-call", Page::Now, true, |v| {
        let one = |i| view::CallPlace { id: format!("d{i}"), name: format!("Tablet {i}"), kind: "tablet".into(), on: false };
        v.call = Some(Call { others: (0..30).map(one).collect(), ..call() });
    }),
    ("keys-photos", Page::Files, false, |_| ()),
    ("keys-folder", Page::Files, false, |v| {
        let one = |i| FolderEntry { name: format!("Letter {i}.txt"), detail: "2 kB".into(), ..Default::default() };
        v.folder = Some(Folder { on: "p".into(), entries: Some((0..40).map(one).collect()), ..Default::default() });
    }),
    ("send", Page::Now, false, |v| {
        v.sending = Some(Sending { title: "Send holiday.jpg to".into(), to: v.devices.iter().map(|d| d.id.clone()).collect() });
    }),
];

/// The smallest there is, which is what twice as large letters leave on a small laptop, half a small
/// screen, a tablet, what it opens with, and a large screen.
const SIZES: &[(f32, f32)] = &[(360., 480.), (400., 720.), (720., 640.), (800., 480.), (1080., 740.), (1920., 1080.)];

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A cover, from one colour to another.
fn cover(w: u32, h: u32, from: [u8; 3], to: [u8; 3]) -> Option<Arc<Vec<u8>>> {
    let picture = image::RgbImage::from_fn(w, h, |x, y| {
        let t = (x * h + y * w) as f32 / (2 * w * h) as f32;
        let ring = ((x as f32 - w as f32 * 0.7).hypot(y as f32 - h as f32 * 0.4) / 14.) as u32 % 2 * 14;
        image::Rgb(std::array::from_fn(|i| (f32::from(from[i]) * (1. - t) + f32::from(to[i]) * t) as u8 + ring as u8))
    });
    let mut out = std::io::Cursor::new(vec![]);
    picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(Arc::new(out.into_inner()))
}

fn device(id: &str, name: &str, kind: &str) -> view::Device {
    view::Device { id: id.into(), name: name.into(), kind: kind.into(), online: true, ..Default::default() }
}

fn media(id: &str, app: &str, title: &str, artist: &str, art: Option<Arc<Vec<u8>>>) -> view::Media {
    view::Media {
        id: id.into(), app: app.into(), title: title.into(), artist: artist.into(), playing: true,
        position_ms: Some(83_000), duration_ms: Some(254_000), can_seek: true, can_next: true, can_previous: true, speed: None, art,
    }
}

fn call() -> Call {
    let place = |id: &str, name: &str, kind: &str| view::CallPlace { id: id.into(), name: name.into(), kind: kind.into(), on: false };
    Call {
        who: "Ana Matos".into(), device: "Ana's phone".into(), number: "+351 555 0100".into(),
        others: vec![place("t", "Living room tablet", "tablet"), place("w", "Work laptop", "laptop")],
        since: Some(Instant::now()), ..Default::default()
    }
}

/// Where the cover of this computer is in a window of that size, and the card of the tablet. GitHub's Mac has a low
/// screen, so there everything is a little higher.
fn carried((w, _): (f32, f32)) -> ((f32, f32), (f32, f32)) {
    let left = if w < 680. { 12. } else if w < 960. { 110. } else { 232. };
    let to = if w < 680. { (w * 0.6, 470.) } else if w < 960. { (w * 0.8, 320.) } else if w < 1440. { (w * 0.8, 350.) } else { (w * 0.6, 200.) };
    ((left + 60., 190.), to)
}

/// A place on the tablet, in a window of that size. In the widest one it is the phone.
fn brought(scene: &str, size: (f32, f32)) -> (f32, f32) {
    match size.0 as u32 {
        _ if scene == "brought" && size.0 >= 680. => carried(size).1,
        // Further down than one sees.
        _ if scene == "brought" => (size.0 * 0.6, size.1 - 100.),
        ..680 => (size.0 * 0.6, 200.),
        _ => (size.0 * 0.5, 145.),
    }
}

/// Presses "Call" beside the one who was chosen, and it has to be that one who is called.
fn call_them(w: &MainWindow, rx: &mut UnboundedReceiver<Input>) -> Result<()> {
    while rx.try_recv().is_ok() {}
    let size = w.window().size().to_logical(w.window().scale_factor());
    let left = 232. + if size.width >= 1440. { 420. } else { 320. } + 18.;
    // As high as it is, and no more is pressed than once.
    for y in (200..size.height as i32 - 90).step_by(20) {
        press(w, ((left + size.width - 20.) / 2., y as f32));
        if let Some(number) = std::iter::from_fn(|| rx.try_recv().ok()).find_map(|i| match i {
            Input::Ui(Action::Dial { number }) => Some(number),
            _ => None,
        }) {
            return if number == "+351 555 0101" { Ok(()) } else { Err(anyhow::anyhow!("{number} is called")) };
        }
    }
    bail!("nobody is called")
}

/// Where "Another computer" is, in a window in which all of that page fits. The page is in the middle of it, and a
/// Mac has one button less.
fn typed(w: &MainWindow) -> Option<(f32, f32)> {
    let size = w.window().size().to_logical(w.window().scale_factor());
    let less = if w.global::<Api>().get_can_be_display() { 0. } else { 26. };
    ((1080. ..1440.).contains(&size.width) && size.height >= 600.).then_some((680., 452. - (740. - size.height) / 2. + less))
}

/// What "Another computer" has brought has to be there, and its last button gives the link.
fn copy_link(w: &MainWindow, (x, y): (f32, f32), rx: &mut UnboundedReceiver<Input>) -> Result<()> {
    while rx.try_recv().is_ok() {}
    for lower in (20..190).step_by(20) {
        press(w, (x - 30., y + lower as f32));
        if std::iter::from_fn(|| rx.try_recv().ok()).any(|i| matches!(i, Input::Ui(Action::CopyLink))) {
            return Ok(());
        }
    }
    bail!("there is no link to copy")
}

/// Lets go of files there, and they have to go to that device.
fn let_fall(w: &MainWindow, who: Option<&str>) -> Result<()> {
    let (air, api) = (w.global::<Air>(), w.global::<Api>());
    let to = air.get_over().then(|| air.get_over_on().to_string());
    api.set_dragging(false);
    air.set_files(false);
    air.set_over(false);
    if who.is_some() && to.as_deref() != who {
        bail!("files over {who:?} go to {to:?}");
    }
    Ok(())
}

/// Lets go of the cover there. Whoever is under it has to get what plays here, and nobody if there is no one.
fn let_go(w: &MainWindow, at: (f32, f32), rx: &mut UnboundedReceiver<Input>) -> Result<()> {
    use slint::platform::{PointerEventButton::Left, WindowEvent::PointerReleased};
    let air = w.global::<Air>();
    if !air.get_held() {
        bail!("the cover was not taken");
    }
    let over = air.get_over().then(|| air.get_over_on().to_string());
    while rx.try_recv().is_ok() {}
    w.window().dispatch_event(PointerReleased { position: slint::LogicalPosition::new(at.0, at.1), button: Left });
    let told = std::iter::from_fn(|| rx.try_recv().ok()).find_map(|i| match i {
        Input::Ui(Action::ContinueThere { to, .. }) => to,
        _ => None,
    });
    // Nobody takes it in a picture.
    air.set_given(false);
    if over != told || (over.is_none() && at.0 > 800.) {
        bail!("let go over {over:?}, and it goes to {told:?}");
    }
    Ok(())
}

/// Where the tablet stands beside the desk in a window of that size, and the place at the right of the screen.
/// In a narrow one the desk is further down.
fn placed((w, _): (f32, f32)) -> Option<((f32, f32), (f32, f32))> {
    Some(match w as u32 {
        ..680 => return None,
        680..800 => ((292., 372.), (528., 162.)),
        800..960 => ((704., 156.), (449., 162.)),
        _ => ((826., 122.), (571., 162.)),
    })
}

/// Lets go of the tablet there, and the app has to be told that it lies at the right.
fn put_down(w: &MainWindow, at: (f32, f32), rx: &mut UnboundedReceiver<Input>) -> Result<()> {
    use slint::platform::{PointerEventButton::Left, WindowEvent::PointerReleased};
    while rx.try_recv().is_ok() {}
    w.window().dispatch_event(PointerReleased { position: slint::LogicalPosition::new(at.0, at.1), button: Left });
    let told = std::iter::from_fn(|| rx.try_recv().ok()).find_map(|i| match i {
        Input::Ui(Action::PutBeside { id, side }) => Some((id, side)),
        _ => None,
    });
    if told != Some(("t".into(), Some(Side::Right))) {
        bail!("the tablet was put at the right, and the app was told {told:?}");
    }
    Ok(())
}

/// The dots of the laptop in the list of all devices, and the last row of what they open. Only where all of it is in
/// sight.
fn parted(w: &MainWindow) -> Option<((f32, f32), (f32, f32))> {
    let size = w.window().size().to_logical(w.window().scale_factor());
    let right = (size.width - 20.).min(232. + 880.);
    (size.width >= 1080. && size.height >= 740.).then_some(((right - 36., 524.), (right - 110., 666.)))
}

/// Presses there and lets go.
fn press(w: &MainWindow, at: (f32, f32)) {
    use slint::platform::{PointerEventButton::Left, WindowEvent::*};
    let position = slint::LogicalPosition::new(at.0, at.1);
    w.window().dispatch_event(PointerMoved { position });
    w.window().dispatch_event(PointerPressed { position, button: Left });
    w.window().dispatch_event(PointerReleased { position, button: Left });
}

/// The first press has only asked. The second one parts with that device, and with no other.
fn part(w: &MainWindow, at: (f32, f32), rx: &mut UnboundedReceiver<Input>) -> Result<()> {
    let mut told = || std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|i| match i {
        Input::Ui(Action::Unpair { id }) => Some(id),
        _ => None,
    }).collect::<Vec<_>>();
    let early = told();
    press(w, at);
    let late = told();
    if !early.is_empty() || late != ["w"] {
        bail!("after one press it parted with {early:?}, after the second with {late:?}");
    }
    Ok(())
}

/// How often Tab is pressed in a scene before its picture is taken.
fn keys(scene: &str) -> u32 {
    if scene.starts_with("keys-") { 24 } else { 0 }
}

/// How many steps later than others.
fn later(scene: &str) -> u32 {
    if matches!(scene, "carried" | "placed" | "parted") { 16 } else { keys(scene) }
}

/// A day with three devices.
fn day() -> View {
    let mut phone = device("p", "Ana's phone", "phone");
    phone.battery = Some(82);
    phone.signal = Some((3, "5G".into()));
    phone.camera = true;
    phone.volume = Some(60);
    phone.media = Some(media("v", "YouTube", "How a lighthouse lens is made", "Workshop films", cover(320, 180, [24, 90, 110], [230, 190, 120])));
    let mut tablet = device("t", "Living room tablet", "tablet");
    tablet.battery = Some(35);
    tablet.charging = true;
    let mut laptop = device("w", "Work laptop", "laptop");
    laptop.online = false;
    let line = |sender: Option<&str>, text: &str, ago: u64| view::Line { sender: sender.map(Into::into), text: text.into(), time_ms: now() - ago * 60_000 };
    let chat = |id: &str, app: &str, title: &str, unread, lines| view::Chat {
        id: id.into(), app: app.into(), title: title.into(), unread, can_reply: true, lines, ..Default::default()
    };
    let alert = |key: &str, app: &str, title: &str, text: &str| Alert {
        key: key.into(), app: app.into(), title: title.into(), text: text.into(), time_ms: now() - 240_000,
        actions: vec![("a".into(), "Mark as read".into())], ..Default::default()
    };
    let contact = |name: &str, number: &str| view::ContactRow { name: name.into(), number: number.into(), label: "Mobile".into(), photo: None };
    View {
        devices: vec![phone, tablet, laptop],
        here: vec![media("s", "Spotify", "Slow tide", "Marta and the Harbour", cover(200, 200, [96, 24, 70], [220, 120, 60]))],
        phone: Some("p".into()),
        chats: vec![
            chat("c1", "WhatsApp", "Rui", true, vec![
                line(Some("Rui"), "Are you still coming on Saturday?", 95),
                line(None, "Yes, I take the train at nine", 90),
                line(Some("Rui"), "Good. Bring the blue tent, the other one has a hole and it is going to rain in the evening.", 3),
                line(Some("Rui"), "👍", 2),
            ]),
            chat("c2", "Signal", "Climbing group", false, vec![line(Some("Inês"), "The hall opens at ten", 400)]),
        ],
        alerts: vec![
            alert("1", "Calendar", "Dentist", "Tomorrow at 10:30, Rua das Flores 12"),
            alert("2", "Mail", "Your parcel is on its way", "It arrives between two and four in the afternoon"),
        ],
        transfers: vec![
            Transfer { id: "x".into(), title: "holiday.mp4".into(), outgoing: true, state: "active".into(), progress: 0.42, detail: "to Ana's phone, 18 MB/s".into(), saved: vec![] },
            Transfer { id: "y".into(), title: "Report.pdf".into(), state: "done".into(), progress: 1., detail: "from Work laptop".into(), ..Default::default() },
        ],
        photos: (0..9u8).filter_map(|i| Some(Photo {
            on: "p".into(), device: "Ana's phone".into(), id: i.to_string(), name: format!("{i}.jpg"), taken_ms: now(),
            thumb: cover(160, 160, [i * 25, 90, 160], [240, 200 - i * 15, 80])?,
        })).collect(),
        contacts: vec![contact("Ana Matos", "+351 555 0100"), contact("Bruno Costa", "+351 555 0101"), contact("Inês Lopes", "+351 555 0102")],
        settings: SettingsView {
            name: "Desk".into(), kind: "laptop".into(), download_dir: "Downloads".into(), sync_clipboard: true,
            show_notifications: true, pause_on_call: true, cover_colors: true, photos_first: true, ..Default::default()
        },
        ..Default::default()
    }
}

/// Takes them all into `dir`, and ends. `only`: those whose names contain it.
pub fn take(dir: &Path, only: &str) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let (tx, mut rx) = unbounded_channel();
    let w = Window::new(tx)?;
    w.win.global::<Theme>().set_moves(false);
    w.win.global::<Theme>().set_strong(std::env::var_os("WUNOO_STRONG").is_some());
    w.win.show()?;
    let mut all = vec![];
    // Another one instead, such as WUNOO_SIZE=1440x900, where the third column begins.
    let other = std::env::var("WUNOO_SIZE").ok().and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some([(w.parse().ok()?, h.parse().ok()?)])
    });
    for &size in other.as_ref().map_or(SIZES, |o| o.as_slice()) {
        for dark in [false, true] {
            for scene in SCENES {
                let name = format!("{}-{}-{}", scene.0, size.0, if dark { "dark" } else { "light" });
                if name.contains(only) {
                    all.push((name, size, dark, scene));
                }
            }
        }
    }
    if all.is_empty() {
        bail!("nothing here is called {only:?}");
    }
    let (many, wrong) = (all.len(), Rc::new(RefCell::new(None)));
    let (weak, dir, failed) = (w.win.as_weak(), dir.to_owned(), wrong.clone());
    let (mut left, mut step) = (all.into_iter().peekable(), 0);
    let stays = std::env::var_os("WUNOO_STAYS").is_some();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_millis(40), move || {
        let (Some(w), Some((name, size, dark, scene))) = (weak.upgrade(), left.peek()) else {
            let _ = slint::quit_event_loop();
            return;
        };
        step += 1;
        match step {
            1 => {
                w.window().set_size(LogicalSize::new(size.0, size.1));
                w.global::<Theme>().set_dark(*dark);
                let mut v = day();
                scene.3(&mut v);
                SCREEN.with_borrow_mut(|s| {
                    let old = std::mem::replace(&mut s.view, v);
                    s.at = Some(Instant::now());
                    s.apply(&w, &old);
                });
                let api = w.global::<Api>();
                api.set_page(scene.1);
                api.set_wishing(false);
                match scene.0 {
                    "wish" => api.invoke_wish("".into()),
                    // As under Wayland.
                    "seen" | "seen-call" => api.set_seen_by(wunoo_core::say!("{} can see and use this computer", "Living room tablet").into()),
                    "wishes" => api.invoke_wish("ana".into()),
                    _ => {}
                }
                api.set_call_big(scene.2);
                if scene.1 == Page::Messages {
                    api.invoke_select_chat("c1".into());
                }
            }
            5..=8 if scene.0 == "pulled" => {
                use slint::platform::{PointerEventButton::Left, WindowEvent::*};
                let edge = if size.0 < 680. { 12. } else { 20. };
                let at = |part: f32| slint::LogicalPosition::new(size.0 - edge - 5., size.1 * part);
                w.window().dispatch_event(match step {
                    5 => PointerMoved { position: at(0.7) },
                    6 => PointerPressed { position: at(0.7), button: Left },
                    7 => PointerMoved { position: at(0.5) },
                    _ => PointerReleased { position: at(0.5), button: Left },
                });
            }
            5 if scene.0.starts_with("brought") => {
                w.global::<Api>().set_dragging(true);
                let (air, (x, y)) = (w.global::<Air>(), brought(scene.0, *size));
                air.set_hand_x(x);
                air.set_hand_y(y);
                air.set_files(true);
            }
            5 | 6 | 7 | 8 if scene.0 == "carried" => {
                use slint::platform::{PointerEventButton::Left, WindowEvent::*};
                let at = |x: f32, y: f32| slint::LogicalPosition::new(x, y);
                // The cover of this computer, and the card of the tablet. One pulls at once.
                let (from, to) = carried(*size);
                w.window().dispatch_event(match step {
                    5 => PointerMoved { position: at(from.0, from.1) },
                    6 => PointerPressed { position: at(from.0, from.1), button: Left },
                    7 => PointerMoved { position: at(from.0 + 12., from.1) },
                    _ => PointerMoved { position: at(to.0, to.1) },
                });
            }
            5 if scene.0 == "typed" => {
                if let Some(at) = typed(&w) {
                    press(&w, at);
                }
            }
            5 if scene.0 == "person" && size.0 >= 960. => press(&w, (400., 236.)),
            5 | 12 if scene.0 == "parted" => {
                if let Some((dots, last)) = parted(&w) {
                    press(&w, if step == 5 { dots } else { last });
                }
            }
            5 | 6 | 7 | 8 if scene.0 == "placed" => {
                use slint::platform::{PointerEventButton::Left, WindowEvent::*};
                if let Some((from, to)) = placed(*size) {
                    let at = |(x, y): (f32, f32)| slint::LogicalPosition::new(x, y);
                    w.window().dispatch_event(match step {
                        5 => PointerMoved { position: at(from) },
                        6 => PointerPressed { position: at(from), button: Left },
                        7 => PointerMoved { position: at((from.0 - 9., from.1 + 9.)) },
                        _ => PointerMoved { position: at(to) },
                    });
                }
            }
            // One at a time, as a list only has what is in sight.
            _ if step > 8 && step <= 8 + keys(scene.0) => {
                let text = slint::SharedString::from(slint::platform::Key::Tab);
                w.window().dispatch_event(slint::platform::WindowEvent::WindowActiveChanged(true));
                w.window().dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
                w.window().dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
            }
            // It stays like that, and tells which device files are dropped on. See scripts/windows-drop-try.ps1.
            _ if stays && step == 10 + later(scene.0) => {
                while let Ok(i) = rx.try_recv() {
                    if let Input::Ui(Action::SendPaths { paths, to }) = i {
                        println!("{} files for {}", paths.len(), to.as_deref().unwrap_or("nobody yet"));
                    }
                }
                step -= 1;
            }
            // Until then it has laid itself out for the size.
            _ if step == 10 + later(scene.0) => {
                let taken = w.window().take_snapshot().context("no picture").and_then(|b| {
                    Ok(image::save_buffer(dir.join(format!("{name}.png")), b.as_bytes(), b.width(), b.height(), image::ColorType::Rgba8)?)
                });
                if let Err(e) = taken {
                    *failed.borrow_mut() = Some(e.context(name.clone()));
                    let _ = slint::quit_event_loop();
                }
                let done = match (scene.0, placed(*size)) {
                    ("carried", _) => let_go(&w, carried(*size).1, &mut rx),
                    ("placed", Some((_, to))) => put_down(&w, to, &mut rx),
                    ("brought", _) => let_fall(&w, match size.0 as u32 { ..680 => None, 680..1440 => Some("t"), _ => Some("p") }),
                    ("brought-files", _) => let_fall(&w, Some("t")),
                    ("person", _) if size.0 >= 960. => call_them(&w, &mut rx),
                    ("typed", _) => typed(&w).map_or(Ok(()), |at| copy_link(&w, at, &mut rx)),
                    ("parted", _) => parted(&w).map_or(Ok(()), |(_, last)| part(&w, last, &mut rx)),
                    _ => Ok(()),
                };
                if let Err(e) = done {
                    *failed.borrow_mut() = Some(e.context(name.clone()));
                    let _ = slint::quit_event_loop();
                }
                (_, step) = (left.next(), 0);
            }
            _ => {}
        }
    });
    slint::run_event_loop_until_quit()?;
    match wrong.take() {
        Some(e) => Err(e),
        None => {
            println!("{many} pictures");
            Ok(())
        }
    }
}
