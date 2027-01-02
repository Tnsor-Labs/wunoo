//! The app for HarmonyOS on one side, as far as it can be had without HarmonyOS, and any other device.

use std::{
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tempfile::TempDir;
use wunoo_harmony::{Core, media};

struct Device {
    node: Core,
    hears: Receiver<Value>,
    home: TempDir,
}

impl Device {
    fn new(name: &str) -> Self {
        let home = tempfile::tempdir().unwrap();
        let (tx, hears) = channel();
        let at = |f: &str| home.path().join(f).to_str().unwrap().to_owned();
        let config = json!({ "data_dir": at("data"), "download_dir": at("gets"), "name": name, "kind": "phone", "os": "HarmonyOS" });
        let node = wunoo_harmony::start(&config.to_string(), move |s| drop(tx.send(serde_json::from_str(&s).unwrap()))).unwrap();
        Self { node, hears, home }
    }

    fn ask(&self, what: Value) -> Value {
        serde_json::from_str(&wunoo_harmony::ask(&self.node, &what.to_string()).unwrap()).unwrap()
    }

    fn hear(&self, what: &str, is: impl Fn(&Value) -> bool) -> Value {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let v = self.hears.recv_timeout(left).unwrap_or_else(|_| panic!("never heard: {what}"));
            if is(&v) {
                return v;
            }
        }
    }
}

#[test]
fn it_pairs_talks_and_sends() {
    let (a, b) = (Device::new("Huawei"), Device::new("Laptop"));
    // The app shows its first page for as long as none of them is paired.
    let paired = |d: &Device| d.ask(json!({ "do": "peers" })).as_array().unwrap().iter().filter(|p| p["status"] != "nearby").count();
    assert_eq!((paired(&a), paired(&b)), (0, 0));
    let link = b.ask(json!({ "do": "link" }));
    a.ask(json!({ "do": "pair_with", "text": link }));
    let (at, bt) = (a.ask(json!({ "do": "id" })), b.ask(json!({ "do": "id" })));
    a.hear("b is there", |v| v["e"] == "connected" && v["peer"] == bt);
    b.hear("a is there", |v| v["e"] == "connected" && v["peer"] == at);
    let peers = a.hear("who is there", |v| v["e"] == "peers" && v["peers"][0]["status"] == "connected");
    assert_eq!((&peers["peers"][0]["name"], &peers["peers"][0]["kind"]), (&json!("Laptop"), &json!("phone")));
    assert_eq!((paired(&a), a.ask(json!({ "do": "peers" }))[0]["name"].clone()), (1, json!("Laptop")));
    // A phone only goes to where others have a way in, and has none itself.
    assert_eq!((a.ask(json!({ "do": "away", "on": true })), a.node.door()), (json!(null), wunoo_core::Door::Off));

    // A picture is one text, and what the app says comes back the same.
    let news = wunoo_core::Msg::NotificationPosted {
        n: wunoo_core::Notification { key: "k".into(), title: "Rui".into(), icon: Some(vec![1, 2, 255]), ..Default::default() },
    };
    assert!(b.node.send(at.as_str().unwrap().to_owned(), news));
    let got = a.hear("the message", |v| v["e"] == "message" && v["msg"]["t"] == "notification_posted");
    assert_eq!((&got["msg"]["n"]["title"], &got["msg"]["n"]["icon"]), (&json!("Rui"), &json!("AQL/")));
    assert_eq!(a.ask(json!({ "do": "send", "peer": bt, "msg": { "t": "ring", "on": true } })), json!(true));
    b.hear("that it is to ring", |v| v["msg"]["t"] == "ring" && v["msg"]["on"] == true);

    // What plays is given on as it came, and only says where it is from.
    let item = wunoo_core::Handoff {
        id: "1".into(), url: "https://a.b/c".into(), position_ms: Some(87_000), duration_ms: Some(254_000), playing: true, speed: Some(1.5), ..Default::default()
    };
    assert!(b.node.send(at.as_str().unwrap().to_owned(), wunoo_core::Msg::Handoff { item: item.clone() }));
    let mut came = a.hear("what plays", |v| v["msg"]["t"] == "handoff")["msg"]["item"].clone();
    came["from"] = json!("Laptop");
    assert_eq!(a.ask(json!({ "do": "send", "peer": bt, "msg": { "t": "handoff", "item": came } })), json!(true));
    let back = b.hear("it again", |v| v["msg"]["t"] == "handoff")["msg"]["item"].clone();
    assert_eq!(back, serde_json::to_value(wunoo_core::Handoff { from: "Laptop".into(), ..item }).unwrap());

    let file = a.home.path().join("letter.txt");
    std::fs::write(&file, "dear all").unwrap();
    a.ask(json!({ "do": "send_files", "peer": bt, "files": [{ "name": "letter.txt", "size": 8, "path": file }] }));
    let done = b.hear("the file", |v| v["e"] == "transfer" && v["state"] == "done");
    assert_eq!(std::fs::read_to_string(done["saved"][0].as_str().unwrap()).unwrap(), "dear all");
}

#[test]
fn what_makes_no_sense_is_an_error_and_nothing_else() {
    let a = Device::new("Huawei");
    for bad in ["", "{}", r#"{"do":"fly"}"#, r#"{"do":"send","peer":"x"}"#] {
        assert!(wunoo_harmony::ask(&a.node, bad).is_err(), "{bad:?}");
    }
    assert_eq!(a.ask(json!({ "do": "send", "peer": "nobody", "msg": { "t": "ring", "on": true } })), json!(false));
}

/// The app writes them by hand, and nobody there would notice a wrong name.
#[test]
fn all_that_the_app_says_is_understood() {
    let samples = [
        json!({ "t": "battery", "percent": 80, "charging": true }),
        json!({ "t": "media", "players": [] }),
        json!({ "t": "media_command", "player": "p", "action": "play_pause" }),
        json!({ "t": "media_command", "player": "p", "action": "next" }),
        json!({ "t": "media_command", "player": "p", "action": "previous" }),
        json!({ "t": "handoff_request", "player": "p" }),
        json!({ "t": "handoff", "item": { "id": "1", "url": "https://a.b", "title": "a", "from": "b" } }),
        json!({ "t": "handoff_result", "id": "1", "ok": false, "detail": "" }),
        json!({ "t": "ring", "on": true }),
        json!({ "t": "clipboard", "text": "a" }),
        json!({ "t": "problem", "text": "a" }),
        json!({ "t": "screen_end", "id": "1", "reason": "a" }),
        json!({ "t": "news_ask", "on": true }),
        json!({ "t": "notification_act", "key": "k", "action": "1", "text": "a" }),
        json!({ "t": "notification_dismiss", "key": "k" }),
        json!({ "t": "call_answer" }),
        json!({ "t": "call_end" }),
        json!({ "t": "call_silence" }),
        json!({ "t": "folder_ask", "path": "a/b", "find": "" }),
        json!({ "t": "folder", "path": "", "find": "", "allowed": false }),
        json!({ "t": "file_want", "path": "a/b.txt" }),
        json!({ "t": "preview_ask", "path": "a/b.jpg" }),
        json!({ "t": "photos", "allowed": false }),
        json!({ "t": "screen_hands_ask", "id": "1" }),
        json!({ "t": "screen_sound_ask", "id": "1", "on": true }),
    ];
    for s in &samples {
        // What it does not know becomes something that says nothing.
        let known: wunoo_core::Msg = serde_json::from_value(s.clone()).unwrap_or_else(|e| panic!("{s}: {e}"));
        assert_eq!(serde_json::to_value(&known).unwrap()["t"], s["t"], "{s}");
    }
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/harmony/entry/src/main/ets");
    let mut said = 0;
    for f in ["parts/Wunoo.ets", "parts/News.ets", "parts/Sight.ets", "parts/Glass.ets", "parts/SightView.ets", "pages/Index.ets"] {
        let text = std::fs::read_to_string(folder.join(f)).unwrap();
        for m in text.split("{ t: '").skip(1).chain(text.split("\n      t: '").skip(1)) {
            let name = m.split('\'').next().unwrap();
            assert!(samples.iter().any(|s| s["t"] == name), "{f} says {name:?}, which is not tried here");
            said += 1;
        }
    }
    assert!(said > 12, "{said}");
}

/// All but the decoder, which only HarmonyOS has.
#[test]
fn it_sees_the_screen_of_another_device() {
    use std::sync::{Arc, atomic::{AtomicU32, Ordering::Relaxed}};
    use wunoo_core::{Picture, PointerShape, Watched};

    #[derive(Default)]
    struct Shown(AtomicU32);
    impl Watched for Shown {
        fn on_key_wanted(&self) {
            self.0.fetch_add(1, Relaxed);
        }
        fn on_away(&self, _: bool) {}
        fn on_end(&self) {}
    }

    let (a, b) = (Device::new("Huawei"), Device::new("Laptop"));
    a.ask(json!({ "do": "pair_with", "text": b.ask(json!({ "do": "link" })) }));
    let (at, bt) = (a.ask(json!({ "do": "id" })), b.ask(json!({ "do": "id" })));
    a.hear("b is there", |v| v["e"] == "connected");
    b.hear("a is there", |v| v["e"] == "connected");
    let id = "abc";
    assert_eq!(a.ask(json!({ "do": "look", "peer": bt, "id": id, "camera": false, "width": 1200, "height": 2600 })), json!(true));
    let asked = b.hear("the question", |v| v["msg"]["t"] == "screen_ask");
    assert_eq!((&asked["msg"]["width"], &asked["msg"]["height"], &asked["msg"]["pointer"]), (&json!(2600), &json!(1200), &json!(true)));

    a.ask(json!({ "do": "surface", "id": id, "surface": "7" }));
    let shown = Arc::new(Shown::default());
    let show = b.node.show_screen(at.as_str().unwrap().into(), id.into(), false, shown.clone()).unwrap();
    let sight = |what: &str, key: &str| a.hear(what, |v| v["e"] == "sight" && v["id"] == id && !v[key].is_null());
    let until = |what: &str, is: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(10);
        while !is() {
            assert!(Instant::now() < end, "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let picture = |data: &[u8], width| Picture { width, height: 600, key: true, data: data.to_vec(), ..Default::default() };
    until("the first picture is taken", &|| show.send(picture(b"good", 800)));
    let size = sight("how large it is", "width");
    assert_eq!((&size["width"], &size["height"]), (&json!(800), &json!(600)));
    until("it is drawn", &|| media::OPEN.load(Relaxed) == 1);

    show.shape(PointerShape { id: 3, hot_x: 1, hot_y: 2, png: [[1; 16].as_slice(), &[0, 0, 0, 24, 0, 0, 1, 2]].concat() });
    let shape = sight("what the pointer looks like", "png");
    assert_eq!((&shape["shape"], &shape["hot"], &shape["size"]), (&json!(3), &json!([1, 2]), &json!([24, 258])));
    assert_eq!(shape["png"], "AQEBAQEBAQEBAQEBAQEBAQAAABgAAAEC");
    show.point(0.5, 0.25, 3);
    let to = a.hear("where the pointer is", |v| v["e"] == "sight" && v["pointer"][0] == 0.5);
    assert_eq!((&to["pointer"][1], &to["shape"]), (&json!(0.25), &json!(3)));

    // One that cannot be decoded: it wants a new beginning.
    let before = shown.0.load(Relaxed);
    until("the bad one is taken", &|| show.send(picture(b"bad", 800)));
    until("a new beginning is wanted", &|| shown.0.load(Relaxed) > before);
    assert_eq!(media::OPEN.load(Relaxed), 0);

    // It is used from there, and what is done arrives in order.
    let act = |act: Value| a.ask(json!({ "do": "act", "id": id, "act": act }));
    act(json!({ "a": "press", "key": 1, "with": 0 }));
    a.ask(json!({ "do": "hands", "id": id, "on": true }));
    act(json!({ "a": "touch", "x": 0.5, "y": 0.5, "button": "left", "down": true }));
    act(json!({ "a": "touch", "x": 0.5, "y": 0.5, "button": "left", "down": false }));
    act(json!({ "a": "write", "text": "é" }));
    act(json!({ "a": "press", "key": 65307, "with": 2 }));
    let touch = b.hear("the touch", |v| v["e"] == "message" && v["msg"]["t"].as_str().unwrap().starts_with("screen_"));
    assert_eq!((&touch["msg"]["t"], &touch["msg"]["down"]), (&json!("screen_touch"), &json!(true)), "nothing before it was allowed");
    b.hear("the letter", |v| v["msg"]["t"] == "screen_type" && v["msg"]["text"] == "é");
    b.hear("the key", |v| v["msg"]["t"] == "screen_key" && v["msg"]["key"] == 65307 && v["msg"]["with"] == 2);
    a.ask(json!({ "do": "hear", "id": id, "on": true }));

    a.ask(json!({ "do": "close", "id": id }));
    b.hear("that nobody looks any more", |v| v["msg"]["t"] == "screen_end" && v["msg"]["id"] == id);
    // Nobody there is asked, and nothing stays open for it.
    let gone = json!({ "do": "look", "peer": "nobody", "id": "x", "camera": true, "width": 1, "height": 1 });
    assert_eq!(a.ask(gone), json!(false));
}

#[test]
fn it_plays_along() {
    let (a, b) = (Device::new("Huawei"), Device::new("Laptop"));
    a.ask(json!({ "do": "pair_with", "text": b.ask(json!({ "do": "link" })) }));
    let bt = b.ask(json!({ "do": "id" }));
    a.hear("b is there", |v| v["e"] == "connected");
    b.hear("a is there", |v| v["e"] == "connected");
    assert_eq!(a.ask(json!({ "do": "along", "peer": bt, "id": "abc" })), json!(true));
    b.hear("that it is ready", |v| v["msg"]["t"] == "plays_along" && v["msg"]["id"] == "abc");
    a.ask(json!({ "do": "close", "id": "abc" }));
    b.hear("that it is over", |v| v["msg"]["t"] == "screen_end" && v["msg"]["id"] == "abc");
    assert_eq!(a.ask(json!({ "do": "along", "peer": "nobody", "id": "x" })), json!(false));
}

/// The same for what is done on a screen, and for all questions.
#[test]
fn all_that_the_app_asks_is_understood() {
    let a = Device::new("Huawei");
    let acts = [
        json!({ "a": "go", "x": 0.5, "y": 1 }),
        json!({ "a": "touch", "x": 0, "y": 0, "button": "left", "down": true }),
        json!({ "a": "touch", "x": 0, "y": 0, "button": "middle", "down": true }),
        json!({ "a": "touch", "x": 0, "y": 0, "button": "right", "down": false }),
        json!({ "a": "fling", "x": 0, "y": 0, "vx": -1.5, "vy": 0 }),
        json!({ "a": "both", "x": 0, "y": 0, "x2": 1, "y2": 1 }),
        json!({ "a": "both_up" }),
        json!({ "a": "pull", "x": 0, "y": 0, "dx": 0.1, "dy": -0.1 }),
        json!({ "a": "write", "text": "a" }),
        json!({ "a": "press", "key": 0x1008_ff26, "with": 0 }),
    ];
    for act in &acts {
        a.ask(json!({ "do": "act", "id": "x", "act": act }));
    }
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/harmony/entry/src/main/ets/parts");
    let read = |f: &str| std::fs::read_to_string(folder.join(f)).unwrap();
    let names = |text: &str, mark: &str| text.split(mark).skip(1).map(|m| m.split('\'').next().unwrap().to_owned()).collect::<Vec<_>>();
    let all = [read("Glass.ets"), read("SightView.ets")].concat();
    let done = names(&all, "{ a: '");
    assert!(done.len() >= 8, "{done:?}");
    for n in done {
        assert!(acts.iter().any(|a| a["a"] == *n), "{n:?} is not tried here");
    }
    // Whatever is missing in them, it knows what they are about.
    let asked = names(&[read("Wunoo.ets"), read("Sight.ets")].concat(), "{ do: '");
    assert!(asked.len() >= 15, "{asked:?}");
    for n in asked {
        if let Err(e) = wunoo_harmony::ask(&a.node, &json!({ "do": n }).to_string()) {
            assert!(!format!("{e:#}").contains("unknown variant"), "{n:?}: {e:#}");
        }
    }
}

#[test]
fn a_cover_lends_its_colour_to_a_card() {
    use image::{ImageFormat, Rgb, RgbImage};
    let d = Device::new("Phone");
    let card = |c: [u8; 3], how| {
        let mut b = std::io::Cursor::new(vec![]);
        RgbImage::from_pixel(300, 200, Rgb(c)).write_to(&mut b, how).unwrap();
        d.ask(json!({ "do": "card", "art": data_encoding::BASE64.encode(b.get_ref()) }))
    };
    for how in [ImageFormat::Png, ImageFormat::Jpeg] {
        let all = card([20, 90, 200], how);
        let all: Vec<_> = all.as_str().unwrap().split(' ').map(|c| u32::from_str_radix(c.strip_prefix('#').unwrap(), 16).unwrap()).collect();
        assert_eq!(all.len(), 2);
        // Blue, and darker below.
        assert!(all.iter().all(|c| c & 0xff > c >> 16) && all[1] & 0xff < all[0] & 0xff, "{all:x?}");
    }
    assert_eq!(d.ask(json!({ "do": "card", "art": "bm8gcGljdHVyZQ==" })), Value::Null);
}
