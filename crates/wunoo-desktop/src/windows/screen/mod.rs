//! The screen of this computer for other devices, and the video of their screens. Cameras of a
//! computer with Windows cannot be lent yet.

mod chip;
mod grab;
mod here;
mod turn;

use std::sync::Arc;

use anyhow::{Result, bail};
use parking_lot::Mutex;
use wunoo_core::{Node, say};

pub use crate::film::{Area, Looks, Showing};
pub use crate::film::eyes::{Eyes, Glass, Planes as Seen, Shot};
pub use grab::Taken;
use crate::film::{Able, Look, Part, Plain, Planes, fit};
use grab::Grabber;
use here::Here;
use turn::Turn;

/// Makes video of pictures.
pub struct Film {
    now: Planes,
    from: (u32, u32),
    turn: Option<Turn>,
    by: By,
}

enum By {
    Chip(Box<chip::Maker>),
    Plain(Box<Plain>),
}

impl Film {
    /// Always H.264, which every device can see.
    pub fn open(from: (u32, u32), _hevc: bool, on_chip: bool) -> Result<Self> {
        let to = fit(from);
        let chip = on_chip.then(|| chip::Maker::new(to).inspect_err(|e| tracing::info!("no video from the graphics chip: {e:#}")).ok());
        let by = match chip.flatten() {
            Some(m) => By::Chip(Box::new(m)),
            None => By::Plain(Box::new(Plain::new()?)),
        };
        Ok(Self { now: Planes::new(to), from, turn: None, by })
    }

    pub fn is_on_chip(&self) -> bool {
        matches!(self.by, By::Chip(_))
    }

    pub fn is_hevc(&self) -> bool {
        false
    }

    /// Neither can make a picture again, or only a part of it.
    pub fn able(&self, size: (u32, u32)) -> Able {
        Able { tiles: (1, 1), mixes: false, again: false, size }
    }

    pub fn look_at(&mut self, p: Taken) -> Result<()> {
        match p {
            Taken::Card(gpu, picture, turned) => {
                if self.turn.is_none() {
                    self.turn = Some(Turn::new(gpu, (self.now.size.0 as u32, self.now.size.1 as u32), turned)?);
                }
                self.turn.as_ref().unwrap().make(picture, &mut self.now)
            }
            Taken::Memory(px) => self.now.show(px, self.from),
        }
    }

    pub fn look(&mut self) -> Result<Look> {
        Ok(Look { changed: vec![true], detail: vec![] })
    }

    pub fn make(&mut self, key: bool, qp: i32, _: Part) -> Result<Vec<u8>> {
        match &mut self.by {
            By::Chip(m) => m.make(&self.now, key, qp),
            By::Plain(p) => p.make(&self.now, key, qp),
        }
    }

    pub fn keep(&mut self) {}
}

impl Showing {
    /// `sight`: what the other side can do with, see `Msg::ScreenAsk`.
    pub fn start(node: &Node, peer: &str, id: &str, sight: (bool, bool), _: Option<Cast>, tell: impl Fn(Looks) + Send + Sync + 'static) -> Result<Self> {
        Self::of(node, peer, id, sight, Grabber::new()?, Here::new, tell)
    }

    pub fn camera(_: &Node, _: &str, _: &str, _: bool, _: Lens, _: impl Fn(Looks) + Send + Sync + 'static) -> Result<Self> {
        bail!(say!("Cameras of a computer with Windows cannot be lent yet"))
    }
}

/// What Wayland gives away. Windows has nothing like it.
pub struct Cast;

impl Cast {
    pub fn new(_: (), _: u32, _: Option<(u32, u32)>) -> Result<Self> {
        bail!("there is no such thing on Windows")
    }

    pub fn headless(_: (u32, u32)) -> Result<Self> {
        bail!("there is no such thing on Windows")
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
        bail!(say!("Cameras of a computer with Windows cannot be lent yet"))
    }

    pub fn next_one(&self) -> Next {
        Next::default()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use windows::Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_WARP,
            Direct3D11::{
                D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
                D3D11CreateDevice, ID3D11Texture2D,
            },
            Dxgi::Common::{
                DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_ROTATE90, DXGI_MODE_ROTATION_ROTATE180,
                DXGI_MODE_ROTATION_ROTATE270, DXGI_SAMPLE_DESC,
            },
        },
    };

    use super::{grab::Gpu, *};
    use crate::film::{News, Source, tests::image};

    fn off(a: &[u8], b: &[u8]) -> f64 {
        a.iter().zip(b).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / a.len() as f64
    }

    /// The one that Windows has without any chip.
    fn gpu() -> Gpu {
        let (mut device, mut context) = (None, None);
        // SAFETY: as Direct3D wants it.
        unsafe {
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context)).unwrap();
        }
        Gpu { device: device.unwrap(), context: context.unwrap() }
    }

    fn texture(gpu: &Gpu, (w, h): (usize, usize), px: &[u8]) -> ID3D11Texture2D {
        let d = D3D11_TEXTURE2D_DESC {
            Width: w as u32, Height: h as u32, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let mut t = None;
        // SAFETY: as much as it takes.
        unsafe { gpu.device.CreateTexture2D(&d, Some(&D3D11_SUBRESOURCE_DATA { pSysMem: px.as_ptr().cast(), SysMemPitch: w as u32 * 4, SysMemSlicePitch: 0 }), Some(&mut t)).unwrap() };
        t.unwrap()
    }

    /// Whatever stands on its side is upright, and all has the colours that the processor makes.
    #[test]
    fn the_chip_makes_the_same_of_a_picture() {
        let gpu = gpu();
        let (w, h) = (640, 360);
        let of = |x: usize, y: usize| [(x * 255 / w) as u8, (y * 255 / h) as u8, if x < w / 4 && y < h / 4 { 255 } else { 40 }];
        let mut right = Planes::new((w as u32, h as u32));
        right.show(&image(w, h, of), (w as u32, h as u32)).unwrap();
        // How the monitor has it: what is at that place of the picture is there.
        type Way = fn(usize, usize, usize, usize) -> (usize, usize);
        let ways: [(DXGI_MODE_ROTATION, (usize, usize), Way); 4] = [
            (DXGI_MODE_ROTATION_IDENTITY, (w, h), |x, y, _, _| (x, y)),
            (DXGI_MODE_ROTATION_ROTATE90, (h, w), |x, y, w, _| (w - 1 - y, x)),
            (DXGI_MODE_ROTATION_ROTATE180, (w, h), |x, y, w, h| (w - 1 - x, h - 1 - y)),
            (DXGI_MODE_ROTATION_ROTATE270, (h, w), |x, y, _, h| (y, h - 1 - x)),
        ];
        for (turned, size, at) in ways {
            let px = image(size.0, size.1, |x, y| { let (x, y) = at(x, y, w, h); of(x, y) });
            let mut made = Planes::new((w as u32, h as u32));
            Turn::new(&gpu, (w as u32, h as u32), turned).unwrap().make(&texture(&gpu, size, &px), &mut made).unwrap();
            let d = [off(&made.y, &right.y), off(&made.u, &right.u), off(&made.v, &right.v)];
            assert!(d.iter().all(|d| *d < 1.5), "{turned:?}: {d:?}");
        }
        // Twice as large.
        let large = image(w * 2, h * 2, |x, y| of(x / 2, y / 2));
        let mut made = Planes::new((w as u32, h as u32));
        Turn::new(&gpu, (w as u32, h as u32), DXGI_MODE_ROTATION_IDENTITY).unwrap().make(&texture(&gpu, (w * 2, h * 2), &large), &mut made).unwrap();
        assert!(off(&made.y, &right.y) < 1.5 && off(&made.v, &right.v) < 1.5);
    }

    /// On a machine with a monitor, whichever way the pictures come.
    #[test]
    fn the_screen_becomes_video() {
        crate::system::driver::keep_pictures_whole();
        let mut from = Grabber::new().unwrap();
        let size = (from.area().2.into(), from.area().3.into());
        println!("the screen: {:?}, the long way: {}", from.area(), from.is_long_way());
        let mut film = Film::open(size, false, true).unwrap();
        let mut eyes = Eyes::default();
        let (mut drawn, began) = (0, Instant::now());
        for n in 0..20 {
            drawn += u32::from(from.changed(Duration::from_millis(20)).unwrap() == News::Drawn);
            film.look_at(from.take().unwrap().expect("another size")).unwrap();
            let data = film.make(n == 0, 28, Part::All).unwrap();
            let p = wunoo_core::Picture { width: fit(size).0 as u16, height: fit(size).1 as u16, key: n == 0, hevc: false, half: false, data };
            let shot = eyes.see(&p, true).expect("it makes no sense").expect("not at once");
            assert_eq!((shot.width, shot.height), fit(size));
        }
        println!("20 pictures in {:?}, new: {drawn}, by the chip: {}", began.elapsed(), film.is_on_chip());
        assert!(film.now.y.iter().any(|d| *d > 40), "all of it is black");
    }
}
