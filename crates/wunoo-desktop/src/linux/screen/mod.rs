//! The screen of this computer for other devices, and the video of their screens.

#[cfg(test)]
pub(in crate::linux) mod bench;
mod cast;
mod eyes;
mod glass;
mod grab;
mod headless;
mod here;
mod lens;
mod va;

use std::sync::Arc;
#[cfg(test)]
use std::{thread, time::{Duration, Instant}};

use anyhow::Result;
use wunoo_core::Node;
#[cfg(test)]
use wunoo_core::{Picture, Room};

pub use eyes::{Eyes, Planes as Seen, Shot, Tones};
pub use glass::Glass;
pub use grab::Taken;
pub use headless::{Headless, can_add as can_add_headless};
pub use lens::{Found, Lens, Next, perhaps as has_camera, watch as watch_cameras};
pub use crate::film::{Area, Looks, Showing};
use crate::film::{self, Able, Look, Part, Plain, fit};
#[cfg(test)]
use crate::film::{Grain, News, Source};
use grab::Grabber;
use here::Here;
use va::{Chip, Kind, Maker, Surface};

/// Makes video of pictures.
pub enum Film {
    /// `canvas` is for pictures that have to be brought to the chip.
    Chip { maker: Box<Maker>, canvas: Option<Surface>, from: (u32, u32) },
    Plain { plain: Box<Plain>, now: film::Planes, from: (u32, u32) },
}

impl Film {
    pub fn open(from: (u32, u32), hevc: bool, on_chip: bool) -> Result<Self> {
        Self::new(from, if hevc { &[Kind::Hevc, Kind::H264] } else { &[Kind::H264] }, on_chip)
    }

    /// `kinds` are the ones that can be seen on the other side, the best one first.
    fn new(from: (u32, u32), kinds: &[Kind], on_chip: bool) -> Result<Self> {
        let to = fit(from);
        if on_chip {
            match Maker::new(to, kinds) {
                Ok(m) => return Ok(Self::Chip { maker: Box::new(m), canvas: None, from }),
                Err(e) => tracing::info!("no video from the graphics chip: {e:#}"),
            }
        }
        Self::plain(from, to)
    }

    fn plain(from: (u32, u32), to: (u32, u32)) -> Result<Self> {
        Ok(Self::Plain { plain: Box::new(Plain::new()?), now: film::Planes::new(to), from })
    }

    fn chip(&self) -> Option<&Arc<Chip>> {
        match self {
            Self::Chip { maker, .. } => Some(maker.chip()),
            Self::Plain { .. } => None,
        }
    }

    pub fn is_on_chip(&self) -> bool {
        self.chip().is_some()
    }

    pub fn is_hevc(&self) -> bool {
        matches!(self, Self::Chip { maker, .. } if maker.kind == Kind::Hevc)
    }

    pub fn able(&self, size: (u32, u32)) -> Able {
        match self {
            Self::Chip { maker, .. } => Able { tiles: maker.tiles(), mixes: maker.mixes(), again: true, size },
            Self::Plain { .. } => Able { tiles: (1, 1), mixes: false, again: false, size },
        }
    }

    pub fn look_at(&mut self, p: Taken) -> Result<()> {
        match (self, p) {
            (Self::Chip { maker, .. }, Taken::Card(s)) => maker.look_at(s),
            (Self::Chip { maker, canvas, from }, Taken::Memory(px)) => {
                if canvas.is_none() {
                    *canvas = Some(maker.chip().canvas(*from)?);
                }
                let c = canvas.as_ref().unwrap();
                c.fill(px)?;
                maker.look_at(c)
            }
            (Self::Plain { now, from, .. }, Taken::Memory(px)) => now.show(px, *from),
            (Self::Plain { .. }, Taken::Card(_)) => unreachable!("only a chip can use it"),
        }
    }

    /// What there is to see on it, and what of that is new.
    pub fn look(&mut self) -> Result<Look> {
        match self {
            Self::Chip { maker, .. } => Ok(Look { changed: maker.changed()?, detail: maker.detail() }),
            Self::Plain { .. } => Ok(Look { changed: vec![true], detail: vec![] }),
        }
    }

    pub fn make(&mut self, key: bool, qp: i32, part: Part) -> Result<Vec<u8>> {
        match self {
            Self::Chip { maker, .. } => maker.make(key, qp, part),
            Self::Plain { plain, now, .. } => plain.make(now, key, qp),
        }
    }

    pub fn keep(&mut self) {
        if let Self::Chip { maker, .. } = self {
            maker.keep();
        }
    }
}

/// What the desktop gives away under Wayland, or a headless virtual monitor.
pub enum Cast {
    Portal(cast::Cast),
    Headless(Headless),
}

impl Cast {
    pub fn new(fd: std::os::fd::OwnedFd, node: u32, wants: Option<(u32, u32)>) -> Result<Self> {
        Ok(Self::Portal(cast::Cast::new(fd, node, wants)?))
    }

    pub fn headless(size: (u32, u32)) -> Result<Self> {
        Ok(Self::Headless(Headless::new(size)?))
    }
}

impl Showing {
    /// `hevc`, `pointer`: what the other side can do with, see `Msg::ScreenAsk`. `cast` is what
    /// the desktop gave away. Without it, the pictures come from X11.
    pub fn start(
        node: &Node,
        peer: &str,
        id: &str,
        sight: (bool, bool),
        cast: Option<Cast>,
        tell: impl Fn(Looks) + Send + Sync + 'static,
    ) -> Result<Self> {
        match cast {
            Some(Cast::Portal(c)) => {
                let mouse = c.mouse();
                Self::of(node, peer, id, sight, c, |_| Ok(mouse), tell)
            }
            Some(Cast::Headless(h)) => Self::of(node, peer, id, sight, h, Here::new, tell),
            None => Self::of(node, peer, id, sight, Grabber::new()?, Here::new, tell),
        }
    }

    /// The same with what a camera of this computer sees.
    pub fn camera(
        node: &Node,
        peer: &str,
        id: &str,
        hevc: bool,
        lens: Lens,
        tell: impl Fn(Looks) + Send + Sync + 'static,
    ) -> Result<Self> {
        // There is no pointer in it.
        Self::of(node, peer, id, (hevc, false), lens, Here::new, tell)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::film::tests::image;

    const COLOURS: [[u8; 3]; 6] = [[255, 255, 255], [0, 0, 0], [43, 71, 217], [255, 181, 36], [184, 36, 63], [30, 160, 90]];

    /// Next to each other.
    fn colours((w, h): (usize, usize)) -> Vec<u8> {
        image(w, h, |x, _| COLOURS[x * 6 / w])
    }

    fn are_seen(eyes: &mut Eyes, (w, h): (usize, usize), hevc: bool, data: Vec<u8>) {
        let p = Picture { width: w as u16, height: h as u16, key: true, hevc, half: false, data };
        let shot = eyes.see(&p, true).unwrap().expect("not at once");
        assert_eq!((shot.width as usize, shot.height as usize), (w, h));
        let mut seen = vec![0; w * h * 4];
        shot.to_rgba(&mut seen).unwrap();
        for (i, c) in COLOURS.iter().enumerate() {
            let at = (h / 2 * w + i * w / 6 + w / 12) * 4;
            for j in 0..3 {
                assert!(seen[at + j].abs_diff(c[j]) <= 6, "{c:?} became {:?}", &seen[at..at + 3]);
            }
        }
    }

    /// Made into video and seen again.
    fn colours_come_through(mut film: Film, hevc: bool, size: (usize, usize)) {
        film.look_at(Taken::Memory(&colours(size))).unwrap();
        let data = film.make(true, 20, Part::All).unwrap();
        let p = Picture { width: size.0 as u16, height: size.1 as u16, key: false, hevc, half: false, data: data.clone() };
        assert!(Eyes::default().see(&p, true).is_none(), "nothing to go on from yet");
        are_seen(&mut Eyes::default(), size, hevc, data.clone());
        if !hevc {
            are_seen(&mut Eyes::plain(), size, false, data);
        }
    }

    // A size that no power of two divides, as screens have them.
    const ODD: (usize, usize) = (1366, 60);

    #[test]
    fn colours_arrive_as_they_were() {
        let size = (ODD.0 as u32, ODD.1 as u32);
        colours_come_through(Film::plain(size, size).unwrap(), false, ODD);
    }

    #[test]
    #[ignore = "needs a graphics chip that makes video"]
    fn colours_arrive_as_they_were_from_the_chip() {
        let size = (1366, 768);
        for kind in [Kind::H264, Kind::Hevc] {
            let film = Film::new(size, &[kind], true).unwrap();
            assert!(film.chip().is_some());
            colours_come_through(film, kind == Kind::Hevc, (1366, 768));
        }
    }

    /// Phones do not all do as they are asked, but say what they did.
    #[test]
    #[ignore = "needs ffmpeg"]
    fn colours_are_what_the_video_says() {
        use std::{io::Write, process::{Command, Stdio}};
        let size = (640, 64);
        for hevc in [false, true] {
            for (space, name, range, all) in [("bt709", "bt709", "tv", false), ("bt601", "smpte170m", "tv", false), ("bt601", "smpte170m", "pc", true)] {
                let (library, form) = if hevc { ("libx265", "hevc") } else { ("libx264", "h264") };
                let turn = format!("scale=out_color_matrix={space}:out_range={range},format={}", if all { "yuvj420p" } else { "yuv420p" });
                let mut c = Command::new("ffmpeg")
                    .args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", "640x64", "-i", "-", "-vf", &turn])
                    .args(["-colorspace", name, "-color_range", range, "-c:v", library, "-tune", "zerolatency", "-qp", "12", "-f", form, "-"])
                    .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
                c.stdin.take().unwrap().write_all(&colours(size)).unwrap();
                let data = c.wait_with_output().unwrap().stdout;
                assert!(!data.is_empty(), "{form} {space} {range}");
                are_seen(&mut Eyes::default(), size, hevc, data);
            }
        }
    }

    /// `cargo test --release -- --ignored --nocapture how_fast` with a display.
    #[test]
    #[ignore]
    fn how_fast() {
        for (chip, kind) in [(true, Kind::Hevc), (true, Kind::H264), (false, Kind::H264)] {
            let mut g = Grabber::new().unwrap();
            let size = (g.area().2.into(), g.area().3.into());
            let mut film = Film::new(size, &[kind], chip).unwrap();
            g.work_for(&film, size).unwrap();
            let (mut t, mut worst) = ([Duration::ZERO; 3], Duration::ZERO);
            const N: u32 = 100;
            for n in 0..N {
                let a = Instant::now();
                let p = g.take().unwrap().unwrap();
                let b = Instant::now();
                film.look_at(p).unwrap();
                let c = Instant::now();
                film.make(n == 0, 28, Part::All).unwrap();
                film.keep();
                for (t, v) in t.iter_mut().zip([b - a, c - b, c.elapsed()]) {
                    *t += v;
                }
                worst = worst.max(a.elapsed());
                thread::sleep(Duration::from_millis(5));
            }
            let ms = t.map(|t| (t.as_secs_f64() * 1e4 / N as f64).round() / 10.0);
            println!("chip {} {kind:?}: ms to take {}, convert {}, make {}; the slowest {worst:?}", film.chip().is_some(), ms[0], ms[1], ms[2]);
        }
    }
}
