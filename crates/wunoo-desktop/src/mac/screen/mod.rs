//! The screen of this computer for other devices, and the video of their screens. Cameras of a Mac cannot
//! be lent yet.

mod chip;
mod grab;
mod here;
pub mod stream;

use std::sync::Arc;

use anyhow::{Context, Result, bail};
use parking_lot::Mutex;
use wunoo_core::{Node, say};

use grab::{Grabber, Pixels};
pub use grab::Taken;
use here::Here;

use crate::film::{Able, Look, Part, Plain, Planes, fit};
pub use crate::film::{Area, Looks, Showing, eyes::{Eyes, Glass, Shot}};

/// Makes video of pictures.
pub struct Film {
    by: By,
}

enum By {
    /// With the picture that is seen now.
    Chip(chip::Maker, Option<Pixels>),
    Plain(Box<(Planes, Plain)>),
}

impl Film {
    /// Always H.264, which every device can see.
    pub fn open(from: (u32, u32), _hevc: bool, on_chip: bool) -> Result<Self> {
        let to = fit(from);
        let chip = on_chip.then(|| chip::Maker::new(to).inspect_err(|e| tracing::info!("no video from the graphics chip: {e:#}")).ok()).flatten();
        Ok(Self {
            by: match chip {
                Some(m) => By::Chip(m, None),
                None => By::Plain(Box::new((Planes::new(to), Plain::new()?))),
            },
        })
    }

    pub fn is_on_chip(&self) -> bool {
        matches!(self.by, By::Chip(..))
    }

    pub fn is_hevc(&self) -> bool {
        false
    }

    /// Neither can make a picture again, or only a part of it.
    pub fn able(&self, size: (u32, u32)) -> Able {
        Able { tiles: (1, 1), mixes: false, again: false, size }
    }

    pub fn look_at(&mut self, p: Taken) -> Result<()> {
        match &mut self.by {
            By::Chip(_, now) => *now = Some(p.0.clone()),
            By::Plain(b) => p.0.read(|p| apart(p, &mut b.0))??,
        }
        Ok(())
    }

    pub fn look(&mut self) -> Result<Look> {
        Ok(Look { changed: vec![true], detail: vec![] })
    }

    pub fn make(&mut self, key: bool, qp: i32, _: Part) -> Result<Vec<u8>> {
        match &mut self.by {
            By::Chip(m, now) => m.make(now.as_ref().context("there is no picture yet")?, key, qp),
            By::Plain(b) => b.1.make(&b.0, key, qp),
        }
    }

    pub fn keep(&mut self) {}
}

/// The Mac has made it as it has to be, but with both colours in one.
fn apart([(y, y_line), (uv, uv_line)]: [(&[u8], usize); 2], to: &mut Planes) -> Result<()> {
    let (w, h) = to.size;
    if y.len() < y_line * h || uv.len() < uv_line * (h / 2) || y_line < w || uv_line < w {
        bail!("a picture of another size");
    }
    for (to, from) in to.y.chunks_exact_mut(w).zip(y.chunks_exact(y_line)) {
        to.copy_from_slice(&from[..w]);
    }
    let (us, vs) = (to.u.chunks_exact_mut(w / 2), to.v.chunks_exact_mut(w / 2));
    for ((u, v), from) in us.zip(vs).zip(uv.chunks_exact(uv_line)) {
        for ((u, v), two) in u.iter_mut().zip(v).zip(from.chunks_exact(2)) {
            (*u, *v) = (two[0], two[1]);
        }
    }
    Ok(())
}

impl Showing {
    /// `sight`: what the other side can do with, see `Msg::ScreenAsk`.
    pub fn start(node: &Node, peer: &str, id: &str, sight: (bool, bool), _: Option<Cast>, tell: impl Fn(Looks) + Send + Sync + 'static) -> Result<Self> {
        Self::of(node, peer, id, sight, Grabber::new()?, Here::new, tell)
    }

    pub fn camera(_: &Node, _: &str, _: &str, _: bool, _: Lens, _: impl Fn(Looks) + Send + Sync + 'static) -> Result<Self> {
        bail!(say!("The camera of a Mac cannot be lent yet"))
    }
}

/// What Wayland gives away. A Mac has nothing like it.
pub struct Cast;

impl Cast {
    pub fn new(_: (), _: u32, _: Option<(u32, u32)>) -> Result<Self> {
        bail!("there is no such thing on a Mac")
    }

    pub fn headless(_: (u32, u32)) -> Result<Self> {
        bail!("there is no such thing on a Mac")
    }
}

/// A camera of this computer.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// By which it is asked for.
    pub node: String,
    /// For people.
    pub name: String,
}

pub fn has_camera() -> bool {
    false
}

pub fn watch_cameras(_: impl Fn(Vec<Found>) + Send + 'static) {}

pub struct Lens {
    pub node: String,
}

pub type Next = Arc<Mutex<Option<Box<Lens>>>>;

impl Lens {
    pub fn new(_: &Found) -> Result<Self> {
        bail!(say!("The camera of a Mac cannot be lent yet"))
    }

    pub fn next_one(&self) -> Next {
        Next::default()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use openh264::formats::YUVSource;

    use super::*;
    use crate::film::{News, Source};

    /// Whether the machine that this runs on allows it is up to its user.
    #[test]
    fn the_screen_becomes_video() {
        let mut from = match Grabber::new() {
            Ok(g) => g,
            Err(e) => return println!("no pictures of the screen here: {e:#}"),
        };
        println!("the screen: {:?}, dots: {:?}", from.area(), from.dots());
        let mut film = Film::open(from.dots(), false, true).unwrap();
        println!("on the graphics chip: {}", film.is_on_chip());
        let mut eyes = openh264::decoder::Decoder::new().unwrap();
        let (begun, mut new, mut bytes) = (Instant::now(), 0, 0);
        for i in 0..20 {
            new += u32::from(from.changed(Duration::from_millis(40)).unwrap() == News::Drawn);
            let p = from.take().unwrap().expect("a picture");
            film.look_at(p).unwrap();
            let data = film.make(i == 0, 30, Part::All).unwrap();
            bytes += data.len();
            let seen = eyes.decode(&data).unwrap().expect("it is seen at once");
            assert!(seen.y().iter().any(|y| *y != seen.y()[0]), "nothing is to be seen");
        }
        println!("20 pictures in {:?}, new: {new}, bytes: {bytes}", begun.elapsed());
    }
}
