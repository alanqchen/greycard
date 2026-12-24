//! The map module's map: a continuous mln-rs map drawing into textures
//! of the window's own wgpu device, which the window shows as images.
//!
//! The map lives on a thread of its own, which drives it (§945): mln-rs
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

use std::cell::Cell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use mln_rs::mln_engine::camera::CameraDelta;
use mln_rs::mln_engine::map::{MapEvent, MapMode};
use mln_rs::mln_engine::tile_store::TileOperation;
use mln_rs::mln_style::bitmap::PremultipliedImage;
use mln_rs::mln_style::geo::{LatLng, WrapMode};
use mln_rs::mln_style::image::StyleImage;
use mln_rs::mln_style::size::Size;
use mln_rs::{
    AcquiredFrame, BorrowedRing, BuiltinSourcesExt, ConsumerSync, Context, DemandMode, Device,
    FrameDisposition, GpuSync, LogicalExtent, Map, MapOptions, MapTarget, SyncKind, SyncKinds,
};

use crate::common::{Error, Result, glide, hit, jump, look, prepare};
use crate::pin::{Photo, PinImage, draw};
use crate::provider::Style;
use crate::still::geojson;
use crate::style::{FRAMES, Palette, with_photo_pins};
use crate::{Camera, Gps, Hit, Net, Pin};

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

/// A frame's time apart from the next while the map moves on its own.
const FRAME: Duration = Duration::from_millis(16);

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

/// What the map's thread is asked to do.
enum Ask {
    /// Its workers finished something.
    Wake,
    Ring {
        ring: u64,
        extent: LogicalExtent,
        textures: Vec<wgpu::Texture>,
    },
    Style(String, SyncSender<Result<()>>),
    Image(PinImage, Drawn),
    Pins(Vec<Pin>),
    Jump(Camera),
    Glide(Camera, Duration, bool),
    Delta(Box<CameraDelta>),
    Hit(f64, f64, SyncSender<Result<Hit>>),
    /// A hit test answered through [`Out::hover`], under its number.
    Hover(u64, f64, f64),
    /// The view dropped: the map goes with it.
    Quit,
}

/// A pin's picture drawn on the window's thread, for the map's.
struct Drawn {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    pixel_ratio: f32,
}

/// What the map's thread leaves the window: the newest finished frame,
/// the one the window shows, and the news since the last pump.
#[derive(Default)]
struct Out {
    ready: Option<Ready>,
    /// The frame the window shows, by its number.
    shown: Option<u64>,
    news: Vec<TileNews>,
    wanted: Vec<PinImage>,
    /// The answer to the last [`Ask::Hover`] taken in, with its number.
    hover: Option<(u64, Hit)>,
    /// The window has been woken and not pumped since.
    woken: bool,
}

/// A finished frame: its number, its texture's ring and place in it,
/// and the camera it was drawn at.
struct Ready {
    id: u64,
    ring: u64,
    slot: usize,
    center: LatLng,
    zoom: f64,
}

fn locked(out: &Mutex<Out>) -> MutexGuard<'_, Out> {
    out.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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

/// What the map's thread starts from.
struct Start {
    context: Context,
    gpu: Gpu,
    textures: Vec<wgpu::Texture>,
    width: u32,
    height: u32,
    pixel_ratio: f32,
    style: String,
}

/// The map's thread: the map made, then each round the asks waiting
/// taken in and a frame drawn if the map changed, until the view goes.
fn run(
    start: Start,
    rx: Receiver<Ask>,
    to_self: Sender<Ask>,
    out: Arc<Mutex<Out>>,
    wake: Wake,
    made: SyncSender<Result<()>>,
) {
    let waking = Arc::new(AtomicBool::new(false));
    let mut drawer = match Drawer::new(start, to_self, &waking, out, wake) {
        Ok(d) => {
            let _ = made.send(Ok(()));
            d
        }
        Err(e) => {
            let _ = made.send(Err(e));
            return;
        }
    };
    let mut due: Option<Instant> = Some(Instant::now());
    loop {
        let first = match due {
            Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(ask) => Some(ask),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(ask) => Some(ask),
                Err(_) => break,
            },
        };
        waking.store(false, Ordering::SeqCst);
        let mut quit = false;
        drawer.round = Round::default();
        for ask in first.into_iter().chain(rx.try_iter()) {
            if matches!(ask, Ask::Quit) {
                quit = true;
                break;
            }
            let (name, start) = (ask.name(), Instant::now());
            drawer.take(ask);
            drawer.round.asked(name, start.elapsed());
        }
        if quit {
            break;
        }
        due = drawer.draw();
    }
}

/// The map and what its thread keeps of it.
struct Drawer {
    // Dropped in this order: the frames held, then the map.
    /// Frames taken from the map and not given back: the one the window
    /// shows, and the newest finished, by number.
    held: Vec<(u64, AcquiredFrame)>,
    map: Map,
    next: u64,
    ring: u64,
    out: Arc<Mutex<Out>>,
    wake: Wake,
    /// Tiles were failing at the last news.
    failing: bool,
    timing: crate::timing::Timing,
    /// The asks taken in since the last frame.
    round: Round,
    /// The slowest frames since the last summary, and what went into
    /// each, for the log.
    slowest: Vec<(Duration, String)>,
}

/// The asks one round took in before its frame: how many, how long they
/// took together, and the one that took longest.
#[derive(Default)]
struct Round {
    asks: u32,
    took: Duration,
    worst: Option<(&'static str, Duration)>,
}

impl Round {
    fn asked(&mut self, name: &'static str, took: Duration) {
        self.asks += 1;
        self.took += took;
        if self.worst.is_none_or(|(_, t)| took > t) {
            self.worst = Some((name, took));
        }
    }
}

impl Ask {
    fn name(&self) -> &'static str {
        match self {
            Ask::Wake => "wake",
            Ask::Ring { .. } => "ring",
            Ask::Style(..) => "style",
            Ask::Image(..) => "image",
            Ask::Pins(_) => "pins",
            Ask::Jump(_) => "jump",
            Ask::Glide(..) => "glide",
            Ask::Delta(_) => "delta",
            Ask::Hit(..) => "hit",
            Ask::Hover(..) => "hover",
            Ask::Quit => "quit",
        }
    }
}

/// Slow frames kept for a summary's lines, at the most.
const SLOWEST: usize = 6;

impl Drawer {
    fn new(
        start: Start,
        to_self: Sender<Ask>,
        waking: &Arc<AtomicBool>,
        out: Arc<Mutex<Out>>,
        wake: Wake,
    ) -> Result<Drawer> {
        let mut map = start.context.create_map(MapOptions {
            size: Size::new(start.width, start.height),
            pixel_ratio: start.pixel_ratio,
            map_mode: MapMode::Continuous,
            ..MapOptions::default()
        })?;
        map.set_style_json(&start.style)?;
        let device = Device::webgpu(
            start.gpu.instance.clone(),
            start.gpu.device.clone(),
            start.gpu.queue.clone(),
            wgpu::TextureFormat::Rgba8Unorm,
        );
        map.set_target(MapTarget::Borrowed {
            size: Size::new(start.width, start.height),
            ring: borrowed(&start.textures),
            device,
            producer_sync_kinds: SyncKinds::of(&[SyncKind::QueueOrder]),
        })?;
        // The workers' wakes, one ask until the next round begins.
        let waking = Arc::clone(waking);
        let to_self = Mutex::new(to_self);
        map.set_waker(Some(Arc::new(move || {
            if !waking.swap(true, Ordering::SeqCst)
                && let Ok(tx) = to_self.lock()
            {
                let _ = tx.send(Ask::Wake);
            }
        })));
        Ok(Drawer {
            held: Vec::new(),
            map,
            next: 0,
            ring: 0,
            out,
            wake,
            failing: false,
            timing: crate::timing::Timing::default(),
            round: Round::default(),
            slowest: Vec::new(),
        })
    }

    /// An ask taken in. What fails is said in the log: the window goes
    /// on, as it did when these were its own calls.
    fn take(&mut self, ask: Ask) {
        let done = match ask {
            Ask::Wake | Ask::Quit => Ok(()),
            Ask::Ring {
                ring,
                extent,
                textures,
            } => {
                // A ring is not replaced while any of its frames is held.
                for (_, frame) in std::mem::take(&mut self.held) {
                    self.give_back(frame);
                }
                {
                    let mut out = locked(&self.out);
                    out.ready = None;
                    out.shown = None;
                }
                // Numbered only once the map draws into it: a frame
                // carrying the new number is shown from the new textures.
                self.map
                    .set_ring(extent, borrowed(&textures))
                    .map(|_| self.ring = ring)
                    .map_err(Error::from)
            }
            Ask::Style(style, reply) => {
                let _ = reply.send(self.map.set_style_json(&style).map_err(Error::from));
                Ok(())
            }
            Ask::Image(which, drawn) => self.image(which, drawn),
            Ask::Pins(pins) => {
                geojson(&pins).and_then(|g| Ok(self.map.set_geojson_source_data(FRAMES, g)?))
            }
            Ask::Jump(camera) => jump(&mut self.map, camera),
            Ask::Glide(camera, time, zooming) => {
                let from = zooming.then(|| self.map.camera().zoom);
                glide(&mut self.map, camera, time, from)
            }
            Ask::Delta(delta) => self
                .map
                .apply_camera_delta(&delta)
                .map(|_| ())
                .map_err(Error::from),
            Ask::Hit(x, y, reply) => {
                let _ = reply.send(hit(&mut self.map, x, y));
                Ok(())
            }
            Ask::Hover(asked, x, y) => {
                // Always answered, so the window's side asks again.
                let (hit, done) = match hit(&mut self.map, x, y) {
                    Ok(hit) => (hit, Ok(())),
                    Err(e) => (Hit::Nothing, Err(e)),
                };
                let call = {
                    let mut out = locked(&self.out);
                    out.hover = Some((asked, hit));
                    !std::mem::replace(&mut out.woken, true)
                };
                if call {
                    (self.wake)();
                }
                done
            }
        };
        if let Err(e) = done {
            tracing::warn!("map: {e}");
        }
    }

    fn image(&mut self, which: PinImage, drawn: Drawn) -> Result<()> {
        let pixels = PremultipliedImage::from_vec(Size::new(drawn.width, drawn.height), drawn.rgba);
        let image = StyleImage::new(
            which.id(),
            pixels,
            drawn.pixel_ratio.clamp(1.0, 4.0),
            false,
            Vec::new(),
            Vec::new(),
            None,
            None,
            None,
        )
        .map_err(|e| Error(format!("a pin's image: {e}")))?;
        self.map.set_style_image(image)?;
        Ok(())
    }

    /// A frame drawn if the map changed, the newest finished left for the
    /// window, and when to draw again while the map moves on its own.
    fn draw(&mut self) -> Option<Instant> {
        // No frame drawn while the last waits for the window: one the
        // window would never show costs the GPU, which the window shares,
        // as much as one it does. The window's pump wakes this thread as
        // it takes the frame, and the asks taken in meanwhile are drawn
        // as one.
        if locked(&self.out).ready.is_some() {
            return None;
        }
        let start = Instant::now();
        self.tidy();
        let tidied = start.elapsed();
        let start = Instant::now();
        let result = match self.map.render(DemandMode::IfChanged) {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!("map: {e}");
                return None;
            }
        };
        let took = start.elapsed();
        let events = self.map.drain_events();
        if result.disposition == FrameDisposition::Rendered {
            self.timing.add(took);
            if took > crate::timing::SLOW {
                let what = self.slow(took, tidied, &events);
                self.slowest.push((took, what));
                self.slowest.sort_by_key(|a| std::cmp::Reverse(a.0));
                self.slowest.truncate(SLOWEST);
            }
            if let Some(summary) = self.timing.summary() {
                tracing::info!("map: frames on the map's thread: {summary}");
                for (_, what) in self.slowest.drain(..) {
                    tracing::info!("map: a slow frame: {what}");
                }
            }
        }
        let (news, wanted) = self.news(&events);
        let ready = match self.map.acquire_frame() {
            Ok(Some(frame)) => {
                self.next += 1;
                let camera = self.map.camera();
                let ready = Ready {
                    id: self.next,
                    ring: self.ring,
                    slot: frame.slot(),
                    center: camera.center,
                    zoom: camera.zoom,
                };
                self.held.push((self.next, frame));
                Some(ready)
            }
            Ok(None) => None,
            Err(e) => {
                tracing::warn!("map: {e}");
                None
            }
        };
        if ready.is_some() || !news.is_empty() || !wanted.is_empty() {
            let call = {
                let mut out = locked(&self.out);
                if ready.is_some() {
                    out.ready = ready;
                }
                out.news.extend(news);
                out.wanted.extend(wanted);
                !std::mem::replace(&mut out.woken, true)
            };
            if call {
                (self.wake)();
            }
        }
        if result.needs_repaint || self.map.has_pending_update() {
            Some(Instant::now() + FRAME)
        } else {
            self.map.repaint_at()
        }
    }

    /// What went into a frame that took `took` to draw, for the log:
    /// mln-rs's own count of its work, the tiles that came, and the asks
    /// taken in before it.
    fn slow(&self, took: Duration, tidied: Duration, events: &[MapEvent]) -> String {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let tiles = events
            .iter()
            .filter(|e| matches!(e, MapEvent::TileAction { .. }))
            .count();
        let glyphs = events
            .iter()
            .filter(|e| matches!(e, MapEvent::GlyphsLoaded { .. }))
            .count();
        let status = events.iter().rev().find_map(|e| match e {
            MapEvent::RenderFrameFinished(status) => Some(status),
            _ => None,
        });
        let drawn = status.map_or_else(String::new, |s| {
            let r = &s.rendering_stats;
            format!(
                ", encoding {:.1} ms, rendering {:.1} ms, {} draws, placement {}, \
                 uploads: vertex {} kB, index {} kB, uniform {} kB, texture {} kB in {}, \
                 {} textures made",
                r.encoding_time * 1000.0,
                r.rendering_time * 1000.0,
                r.num_draw_calls,
                if s.placement_changed {
                    "changed"
                } else {
                    "same"
                },
                r.vertex_update_bytes / 1024,
                r.index_update_bytes / 1024,
                r.uniform_update_bytes / 1024,
                r.texture_update_bytes / 1024,
                r.num_texture_updates,
                r.num_created_textures,
            )
        });
        let asks = self.round.worst.map_or_else(String::new, |(name, t)| {
            format!(
                ", {} asks in {:.1} ms (longest {name}, {:.1} ms)",
                self.round.asks,
                ms(self.round.took),
                ms(t)
            )
        });
        format!(
            "{:.1} ms at zoom {:.1}, {tiles} tile events, {glyphs} glyph ranges, \
             frames given back in {:.1} ms{drawn}{asks}",
            ms(took),
            self.map.camera().zoom,
            ms(tidied),
        )
    }

    /// The frames the window neither shows nor has yet to take, given
    /// back to the map.
    fn tidy(&mut self) {
        let keep: HashSet<u64> = {
            let out = locked(&self.out);
            out.ready.iter().map(|r| r.id).chain(out.shown).collect()
        };
        let (kept, done): (Vec<_>, Vec<_>) = std::mem::take(&mut self.held)
            .into_iter()
            .partition(|(id, _)| keep.contains(id));
        self.held = kept;
        for (_, frame) in done {
            self.give_back(frame);
        }
    }

    /// The map's events, as the window asked for them in
    /// [`MapView::watch`]: the pin images wanted, and the tiles' news.
    fn news(&mut self, events: &[MapEvent]) -> (Vec<TileNews>, Vec<PinImage>) {
        let wanted = events
            .iter()
            .filter_map(|e| match e {
                MapEvent::StyleImageMissing { id } => PinImage::parse(id),
                _ => None,
            })
            .collect();
        let mut told = Vec::new();
        for event in events {
            let news = match event {
                MapEvent::LoadingFailed(_)
                | MapEvent::TileAction {
                    op: TileOperation::Error,
                    ..
                } => TileNews::Failed,
                MapEvent::TileAction {
                    op: TileOperation::LoadFromNetwork,
                    ..
                } => TileNews::Loaded,
                _ => continue,
            };
            let now = news == TileNews::Failed;
            if std::mem::replace(&mut self.failing, now) != now {
                told.push(news);
            }
        }
        (told, wanted)
    }

    /// A frame given back to the map.
    fn give_back(&mut self, frame: AcquiredFrame) {
        if let Err(e) = self
            .map
            .release_frame(frame, ConsumerSync::of(GpuSync::of(SyncKind::QueueOrder)))
        {
            tracing::warn!("map: a frame given back by dropping it: {}", e.error);
            if let Some(frame) = e.frame {
                let _ = self.map.discard_frame(frame);
            }
        }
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

fn borrowed(textures: &[wgpu::Texture]) -> BorrowedRing {
    let size = textures[0].size();
    BorrowedRing::webgpu(mln_rs::mln_webgpu::BorrowedTextures {
        textures: textures.to_vec(),
        size: mln_rs::mln_gfx::Size::new(size.width, size.height),
        depth_textures: Vec::new(),
    })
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
