//! The map's thread, and what passes between it and the window: the
//! asks the window sends it ([`Ask`]) and what it leaves the window to
//! take in a pump ([`Out`]).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use mln_rs::mln_engine::camera::CameraDelta;
use mln_rs::mln_engine::map::{MapEvent, MapMode};
use mln_rs::mln_engine::tile_store::TileOperation;
use mln_rs::mln_style::bitmap::PremultipliedImage;
use mln_rs::mln_style::geo::LatLng;
use mln_rs::mln_style::image::StyleImage;
use mln_rs::mln_style::size::Size;
use mln_rs::{
    AcquiredFrame, BorrowedRing, BuiltinSourcesExt, ConsumerSync, Context, DemandMode, Device,
    FrameDisposition, GpuSync, LogicalExtent, Map, MapOptions, MapTarget, SyncKind, SyncKinds,
};

use super::{Gpu, TileNews, Wake};
use crate::common::{Error, Result, glide, hit, jump};
use crate::pin::PinImage;
use crate::still::geojson;
use crate::style::FRAMES;
use crate::{Camera, Hit, Pin};

/// A frame's time apart from the next while the map moves on its own.
const FRAME: Duration = Duration::from_millis(16);

/// What the map's thread is asked to do.
pub(super) enum Ask {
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
pub(super) struct Drawn {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) rgba: Vec<u8>,
    pub(super) pixel_ratio: f32,
}

/// What the map's thread leaves the window: the newest finished frame,
/// the one the window shows, and the news since the last pump.
#[derive(Default)]
pub(super) struct Out {
    pub(super) ready: Option<Ready>,
    /// The frame the window shows, by its number.
    pub(super) shown: Option<u64>,
    pub(super) news: Vec<TileNews>,
    pub(super) wanted: Vec<PinImage>,
    /// The answer to the last [`Ask::Hover`] taken in, with its number.
    pub(super) hover: Option<(u64, Hit)>,
    /// The window has been woken and not pumped since.
    pub(super) woken: bool,
}

/// A finished frame: its number, its texture's ring and place in it,
/// and the camera it was drawn at.
pub(super) struct Ready {
    pub(super) id: u64,
    pub(super) ring: u64,
    pub(super) slot: usize,
    pub(super) center: LatLng,
    pub(super) zoom: f64,
}

pub(super) fn locked(out: &Mutex<Out>) -> MutexGuard<'_, Out> {
    out.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What the map's thread starts from.
pub(super) struct Start {
    pub(super) context: Context,
    pub(super) gpu: Gpu,
    pub(super) textures: Vec<wgpu::Texture>,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pixel_ratio: f32,
    pub(super) style: String,
}

/// The map's thread: the map made, then each round the asks waiting
/// taken in and a frame drawn if the map changed, until the view goes.
pub(super) fn run(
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
    /// [`MapView::watch`](super::MapView::watch): the pin images wanted,
    /// and the tiles' news.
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

fn borrowed(textures: &[wgpu::Texture]) -> BorrowedRing {
    let size = textures[0].size();
    BorrowedRing::webgpu(mln_rs::mln_webgpu::BorrowedTextures {
        textures: textures.to_vec(),
        size: mln_rs::mln_gfx::Size::new(size.width, size.height),
        depth_textures: Vec::new(),
    })
}
