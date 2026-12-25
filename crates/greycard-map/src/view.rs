//! The map module's map: a continuous mln-rs map drawing into textures
//! of the window's own wgpu device, which the window shows as images.
//!
//! The map lives on a thread of its own, which drives it (§1066): mln-rs
//! loads and lays out tiles on its workers, and the map's thread takes
//! in what they finished and draws a frame, so a frame slow to draw (a
//! zoom's new tiles) never holds up the window. The window's calls here
//! are asks sent to that thread, which takes in every ask waiting
//! before it draws: a run of scroll notches made during one slow frame
//! is one zoom on the next. It draws a frame only once the window has
//! taken the last, so it draws no faster than the window shows. It
//! draws into a ring of [`RING`] textures made here on the window's
//! device and lent it, so a frame never leaves the GPU, and wakes the
//! window when one is finished.
//!
//! The window takes the newest finished frame in [`MapView::pump`] and
//! keeps showing its texture until the next one comes, so the frame
//! stays held (no frame draws into its texture) until then, and is
//! given back once the next is taken: by then the window's draws of it
//! are on the queue, which the map's next frame into it waits behind.
//!
//! The window asks where places are drawn of a map of its own, with no
//! target and no style, kept at the camera of the frame it shows: what
//! it asks agrees with what is on the screen, and needs no answer from
//! the map's thread. Only a hit test asks that thread, and waits.
//!
//! This file is the window's side. The thread's, and what passes
//! between the two, is in `thread`.

use std::cell::Cell;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mln_rs::mln_engine::camera::CameraDelta;
use mln_rs::mln_engine::map::MapMode;
use mln_rs::mln_style::geo::{LatLng, WrapMode};
use mln_rs::mln_style::size::Size;
use mln_rs::{Context, LogicalExtent, Map, MapOptions};

use crate::common::{Error, Result, look, prepare};
use crate::pin::{Photo, PinImage, draw};
use crate::provider::Style;
use crate::style::{FRAMES, Palette, with_photo_pins};
use crate::{Camera, Gps, Hit, Net, Pin};

mod thread;

use thread::{Ask, Drawn, Out, Start, locked, run};

/// Textures in the ring: one the window shows, one a frame draws into,
/// and one finished and waiting to be taken.
pub const RING: usize = 3;

/// What the window wakes for: called on the map's thread, it must only
/// schedule [`MapView::pump`] on the window's.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// What the map's tiles have come to: some failed to load, or one came
/// from the network again after a failure. Said once each way, not for
/// every tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileNews {
    Failed,
    Loaded,
}

/// Told of [`TileNews`], in a pump.
pub type OnTiles = Box<dyn Fn(TileNews)>;

/// Told of the pin images the map wants and the style lacks, in a pump:
/// the window draws each ([`MapView::set_pin_image`]) once the pump is
/// done.
pub type OnImages = Box<dyn Fn(Vec<PinImage>)>;

/// The window's wgpu device, which the map draws on.
#[derive(Clone)]
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// A live map on the window's device, drawn on a thread of its own.
pub struct MapView {
    asks: Sender<Ask>,
    out: Arc<Mutex<Out>>,
    /// Where places are drawn, at the shown frame's camera.
    mirror: Map,
    /// The mirror is at a frame's camera: one has been shown.
    shown: bool,
    context: Context,
    gpu: Gpu,
    textures: Vec<wgpu::Texture>,
    /// Which ring `textures` is, as the frames name theirs.
    ring: u64,
    watch: Option<(OnTiles, OnImages)>,
    hover: Hover,
    /// Disconnected once the map's thread has ended and let the map go.
    gone: Receiver<()>,
    /// The map's thread was found stopped, and said so.
    stopped: Cell<bool>,
    width: u32,
    height: u32,
    pixel_ratio: f32,
}

/// The pointer's hit tests, which the window does not wait for: one
/// asked at a time, the newest point kept for when its answer comes.
#[derive(Default)]
struct Hover {
    /// The number of the last point asked. An answer under another
    /// number is to a point the pointer has since left the map from.
    asked: u64,
    /// An answer is still to come.
    waiting: bool,
    /// The newest point the pointer reached while one was waiting.
    next: Option<(f64, f64)>,
    /// The answer the last pump took, until the window takes it.
    answer: Option<Hit>,
}

impl MapView {
    /// A map of `width` by `height` logical pixels at `pixel_ratio` on
    /// `gpu`, drawing the base built into the binary in `palette`'s
    /// colours until a style is loaded, asking the network only as `net`
    /// allows. `wake` is called, on the map's thread, whenever
    /// [`pump`](Self::pump) has something to take.
    pub fn new(
        gpu: Gpu,
        width: u32,
        height: u32,
        pixel_ratio: f32,
        palette: &Palette,
        net: &Net,
        wake: Wake,
    ) -> Result<MapView> {
        let (width, height) = (width.max(1), height.max(1));
        let context = net.context()?;
        let mirror = context.create_map(MapOptions {
            size: Size::new(width, height),
            pixel_ratio,
            map_mode: MapMode::Static,
            ..MapOptions::default()
        })?;
        let mut style: serde_json::Value =
            serde_json::from_str(&crate::style::offline(palette)).expect("the base is JSON");
        with_photo_pins(&mut style);
        let textures = ring(&gpu.device, width, height, pixel_ratio);
        let out = Arc::new(Mutex::new(Out::default()));
        let (asks, rx) = mpsc::channel();
        let (made_tx, made) = mpsc::sync_channel(1);
        let start = Start {
            context: context.clone(),
            gpu: gpu.clone(),
            textures: textures.clone(),
            width,
            height,
            pixel_ratio,
            style: style.to_string(),
        };
        let to_self = asks.clone();
        let thread_out = Arc::clone(&out);
        let (going, gone) = mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("map".into())
            .spawn(move || {
                run(start, rx, to_self, thread_out, wake, made_tx);
                // Dropped after the map, on a panic too.
                drop(going);
            })
            .map_err(|e| Error(format!("the map's thread: {e}")))?;
        made.recv()
            .map_err(|_| Error("the map's thread stopped".into()))??;
        Ok(MapView {
            asks,
            out,
            mirror,
            shown: false,
            context,
            gpu,
            textures,
            ring: 0,
            watch: None,
            hover: Hover::default(),
            gone,
            stopped: Cell::new(false),
            width,
            height,
            pixel_ratio,
        })
    }

    /// Sends the map's thread `ask`. A thread that has stopped (it
    /// panicked) is an error the first time only: the map shows its
    /// last frame from then on, and every move of the pointer saying so
    /// again would fill the log.
    fn ask(&self, ask: Ask) -> Result<()> {
        match self.asks.send(ask) {
            Ok(()) => Ok(()),
            Err(_) if self.stopped.replace(true) => Ok(()),
            Err(_) => Err(Error(
                "the map's thread stopped, so the map stays as it is".into(),
            )),
        }
    }

    /// The map let go of, waiting up to `wait` for its thread to have
    /// dropped it: for the window's close, so the thread is not still
    /// drawing on the window's device while the process goes down. A
    /// thread slower than `wait` is left, as a dropped view's is.
    pub fn close(self, wait: Duration) {
        let _ = self.asks.send(Ask::Quit);
        if self.gone.recv_timeout(wait) == Err(RecvTimeoutError::Timeout) {
            tracing::warn!("map: its thread was still drawing after {wait:?}");
        }
    }

    /// `on` told when tiles start failing to load, and when they load
    /// again. mln-rs says that a tile failed but not why: a 401 and a
    /// dropped connection look the same here, so the window asks the
    /// provider itself ([`crate::probe`]) to know which. `images` told
    /// of the pin images the map wants drawn.
    pub fn watch(&mut self, on: OnTiles, images: OnImages) {
        self.watch = Some((on, images));
    }

    /// The newest frame the map's thread finished, to show in place of
    /// the last (`None` where none has since), and its news told.
    pub fn pump(&mut self) -> Option<wgpu::Texture> {
        let (taken, ready, news, wanted, hover) = {
            let mut out = locked(&self.out);
            out.woken = false;
            let hover = out.hover.take();
            let taken = out.ready.take();
            let taken_any = taken.is_some();
            let ready = taken.filter(|r| r.ring == self.ring);
            if let Some(r) = &ready {
                out.shown = Some(r.id);
            }
            (
                taken_any,
                ready,
                std::mem::take(&mut out.news),
                std::mem::take(&mut out.wanted),
                hover,
            )
        };
        if let Some((asked, hit)) = hover {
            self.hover.waiting = false;
            if asked == self.hover.asked {
                self.hover.answer = Some(hit);
            }
            if let Some((x, y)) = self.hover.next.take() {
                self.hover(x, y);
            }
        }
        if let Some((on, images)) = &self.watch {
            if !wanted.is_empty() {
                images(wanted);
            }
            for news in news {
                on(news);
            }
        }
        // The map's thread waits for a frame to be taken before it draws
        // the next: told it was, it draws what changed meanwhile.
        if taken {
            let _ = self.asks.send(Ask::Wake);
        }
        let ready = ready?;
        look(&mut self.mirror, ready.center, ready.zoom);
        self.shown = true;
        Some(self.textures[ready.slot].clone())
    }

    /// The size the map is drawn at, in logical pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Draws the map at a new size: a new ring of textures for it. The
    /// texture the window shows stays whole until the next frame.
    pub fn resize(&mut self, width: u32, height: u32, pixel_ratio: f32) -> Result<()> {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height, pixel_ratio) == (self.width, self.height, self.pixel_ratio) {
            return Ok(());
        }
        let textures = ring(&self.gpu.device, width, height, pixel_ratio);
        let extent = LogicalExtent {
            size: Size::new(width, height),
            scale_factor: f64::from(pixel_ratio),
        };
        self.mirror.set_size(Size::new(width, height))?;
        self.ring += 1;
        self.ask(Ask::Ring {
            ring: self.ring,
            extent,
            textures: textures.clone(),
        })?;
        self.textures = textures;
        (self.width, self.height, self.pixel_ratio) = (width, height, pixel_ratio);
        Ok(())
    }

    /// The style document that draws `style` (a provider's view, from
    /// [`Provider::style`](crate::Provider::style)), made on a thread of
    /// its own since a host's document is fetched first: `done` is called
    /// there with it, for [`set_style`](Self::set_style) on the window's.
    pub fn prepare_style(
        &self,
        style: Style,
        palette: Palette,
        mix: bool,
        done: impl FnOnce(Result<Prepared>) + Send + 'static,
    ) {
        let context = self.context.clone();
        std::thread::spawn(move || {
            done(prepare(&context, &style, &palette, mix, true).map(Prepared));
        });
    }

    /// Draws `style`, made by [`prepare_style`](Self::prepare_style), in
    /// place of the map's, with the base under it where it allowed and
    /// the frames over it. The frames' source is new, so
    /// [`set_pins`](Self::set_pins) them again after. Waits for the
    /// map's thread to take it, to say whether it could.
    pub fn set_style(&mut self, style: &Prepared) -> Result<()> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.ask(Ask::Style(style.0.clone(), tx))?;
        rx.recv()
            .map_err(|_| Error("the map's thread stopped".into()))?
    }

    /// Draws the pin image `which` from `photo` (and a cluster's back
    /// card from `under`), or as an empty frame until there's one, in
    /// `palette`'s colours, and gives it to the style in place of any it
    /// had.
    pub fn set_pin_image(
        &mut self,
        which: PinImage,
        photo: Option<Photo>,
        under: Option<Photo>,
        palette: &Palette,
    ) -> Result<()> {
        let drawn = draw(which, photo, under, palette, self.pixel_ratio);
        self.ask(Ask::Image(
            which,
            Drawn {
                width: drawn.width,
                height: drawn.height,
                rgba: drawn.rgba,
                pixel_ratio: self.pixel_ratio,
            },
        ))
    }

    /// The frames the map shows, replacing those it showed.
    pub fn set_pins(&mut self, pins: &[Pin]) -> Result<()> {
        self.ask(Ask::Pins(pins.to_vec()))
    }

    /// Looks at `camera`, north up and flat, at once.
    pub fn jump(&mut self, camera: Camera) -> Result<()> {
        LatLng::new(camera.lat, camera.lon)?;
        self.ask(Ask::Jump(camera))
    }

    /// Moves to `camera`, north up and flat, over `time` on the
    /// window's glide curve: quick at first and landing softly.
    /// `zooming` flies, the pan and the zoom kept in step so the place
    /// headed for stays steady as it grows, rather than racing across
    /// the screen at the end as a straight ease's would. A drag or a
    /// zoom by hand while it runs stops it there.
    pub fn glide(&mut self, camera: Camera, time: Duration, zooming: bool) -> Result<()> {
        LatLng::new(camera.lat, camera.lon)?;
        self.ask(Ask::Glide(camera, time, zooming))
    }

    /// Where the frame shown looks, or an error before one is.
    pub fn camera(&self) -> Result<Camera> {
        if !self.shown {
            return Err(Error("no frame shown yet".into()));
        }
        let now = self.mirror.camera();
        Ok(Camera {
            lat: now.center.latitude(),
            lon: wrapped(now.center.longitude()),
            zoom: now.zoom,
        })
    }

    /// Drags the map's content `dx`, `dy` logical pixels. The map never
    /// turns or tilts, so only a drag and a zoom move it.
    pub fn pan(&mut self, dx: f64, dy: f64) -> Result<()> {
        self.ask(Ask::Delta(Box::new(CameraDelta {
            offset: Some(mln_rs::mln_style::geometry::Point::new(dx, dy)),
            ..CameraDelta::default()
        })))
    }

    /// Zooms in `levels` (out where negative) keeping the place under
    /// `x`, `y` where it is: a scroll's or a pinch's zoom.
    pub fn zoom_at(&mut self, x: f64, y: f64, levels: f64) -> Result<()> {
        self.ask(Ask::Delta(Box::new(CameraDelta {
            scale: Some(2f64.powf(levels)),
            anchor: Some(mln_rs::mln_style::geometry::Point::new(x, y)),
            ..CameraDelta::default()
        })))
    }

    /// The place under `x`, `y` (logical pixels from the map's top left)
    /// in the frame shown: where a drop puts a photo.
    pub fn position_at(&self, x: f64, y: f64) -> Result<Option<Gps>> {
        if !self.shown {
            return Ok(None);
        }
        let at = self.mirror.view_converter().lat_lng_for_pixel(
            &mln_rs::mln_style::geometry::Point::new(x, y),
            WrapMode::Wrapped,
        )?;
        Ok(Gps::new(at.latitude(), at.longitude(), None))
    }

    /// Where `at` is drawn in the frame shown, in logical pixels from the
    /// map's top left: a lasso's test of a pin.
    pub fn point_of(&self, at: Gps) -> Result<(f64, f64)> {
        if !self.shown {
            return Err(Error("no frame shown yet".into()));
        }
        let p = self
            .mirror
            .view_converter()
            .pixel_for_lat_lng(&LatLng::new(at.lat, at.lon)?);
        Ok((p.x, p.y))
    }

    /// Asks what is under the pointer at `x`, `y` without waiting for
    /// the map's thread: the answer comes with a wake, for
    /// [`hover_answer`](Self::hover_answer) after the pump. The pointer
    /// moves many times in a frame, and [`hit`](Self::hit) on each move
    /// would hold the window for as long as a frame takes to draw. While
    /// an answer is still to come only the newest point is kept, and
    /// asked when it does.
    pub fn hover(&mut self, x: f64, y: f64) {
        if self.hover.waiting {
            self.hover.next = Some((x, y));
            return;
        }
        self.hover.asked += 1;
        self.hover.waiting = self.ask(Ask::Hover(self.hover.asked, x, y)).is_ok();
    }

    /// The pointer left the map: an answer still to come is not for it.
    pub fn hover_end(&mut self) {
        self.hover.asked += 1;
        self.hover.next = None;
        self.hover.answer = None;
    }

    /// What was under the pointer where [`hover`](Self::hover) last
    /// asked, once, when the last pump brought the answer.
    pub fn hover_answer(&mut self) -> Option<Hit> {
        self.hover.answer.take()
    }

    /// The topmost pin or cluster the last frame drew at `x`, `y`. Waits
    /// for the map's thread, which may be drawing a frame, so it is for
    /// a press and not for the pointer's moves.
    pub fn hit(&mut self, x: f64, y: f64) -> Result<Hit> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.ask(Ask::Hit(x, y, tx))?;
        rx.recv()
            .map_err(|_| Error("the map's thread stopped".into()))?
    }
}

impl Drop for MapView {
    /// The map's thread told to let the map go: not waited for, as the
    /// window may be closing.
    fn drop(&mut self) {
        let _ = self.asks.send(Ask::Quit);
    }
}

/// A style document made by [`MapView::prepare_style`], ready to draw.
pub struct Prepared(String);

impl Prepared {
    /// Each layer's type and how many the style has of it, most first:
    /// what a style asks the map to draw, for a log or a measurement.
    pub fn layer_kinds(&self) -> Vec<(String, usize)> {
        let mut kinds: Vec<(String, usize)> = Vec::new();
        for kind in self.layers().iter().filter_map(|l| l["type"].as_str()) {
            match kinds.iter_mut().find(|(k, _)| k == kind) {
                Some((_, n)) => *n += 1,
                None => kinds.push((kind.to_string(), 1)),
            }
        }
        kinds.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        kinds
    }

    /// The style without its layers of the types `kinds` ("symbol",
    /// "fill-extrusion"), apart from the frames' own: to measure what a
    /// kind of layer costs.
    #[must_use]
    pub fn without(&self, kinds: &[&str]) -> Prepared {
        let Ok(mut style) = serde_json::from_str::<serde_json::Value>(&self.0) else {
            return Prepared(self.0.clone());
        };
        if let Some(layers) = style["layers"].as_array_mut() {
            layers.retain(|l| {
                l["source"].as_str() == Some(FRAMES)
                    || !l["type"].as_str().is_some_and(|t| kinds.contains(&t))
            });
        }
        Prepared(style.to_string())
    }

    fn layers(&self) -> Vec<serde_json::Value> {
        serde_json::from_str::<serde_json::Value>(&self.0)
            .ok()
            .and_then(|s| s["layers"].as_array().cloned())
            .unwrap_or_default()
    }
}

/// A longitude brought back into -180 to 180: the camera keeps the copy
/// of the world a drag took it to.
fn wrapped(lon: f64) -> f64 {
    (lon + 180.0).rem_euclid(360.0) - 180.0
}

/// The ring's textures, in pixels, which the window can show as images.
fn ring(device: &wgpu::Device, width: u32, height: u32, pixel_ratio: f32) -> Vec<wgpu::Texture> {
    let size = wgpu::Extent3d {
        width: physical(width, pixel_ratio),
        height: physical(height, pixel_ratio),
        depth_or_array_layers: 1,
    };
    (0..RING)
        .map(|_| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("map frame"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        })
        .collect()
}

fn physical(logical: u32, pixel_ratio: f32) -> u32 {
    ((logical as f32 * pixel_ratio).round() as u32).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_longitude_past_the_antimeridian_comes_back() {
        assert_eq!(wrapped(190.0), -170.0);
        assert_eq!(wrapped(-190.0), 170.0);
        assert_eq!(wrapped(-122.5), -122.5);
        assert_eq!(physical(300, 2.0), 600);
        assert_eq!(physical(0, 2.0), 1);
    }
}
