//! The map module's map: a continuous mln-rs map drawing into textures
//! of the window's own wgpu device, which the window shows as images.
//!
//! The map lives on the window's thread, which drives it (§1008): mln-rs
//! loads and lays out tiles on its own workers, and the window takes in
//! what they finished and draws a frame in [`MapView::pump`]. It draws
//! into a ring of [`RING`] textures this crate makes on the window's
//! device and lends it, so a frame never leaves the GPU. A wake tells
//! the window there is something to pump: the workers finished
//! something, or a call here changed the map. While the map moves on
//! its own (a glide, a fade, labels waiting to be placed), a pump says
//! when the next is due.
//!
//! The window keeps showing a frame's texture until the next one comes,
//! so the frame stays held (no frame draws into its texture) until then,
//! and is given back when the next is taken: by then the window's draws
//! of it are on the queue, which the map's next frame into it waits
//! behind.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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

use crate::common::{Error, Result, glide, hit, jump, prepare};
use crate::pin::{Photo, PinImage, draw};
use crate::provider::Style;
use crate::still::geojson;
use crate::style::{FRAMES, Palette, with_photo_pins};
use crate::{Camera, Gps, Hit, Net, Pin};

/// Textures in the ring: one the window shows, one a frame draws into,
/// and one finished and waiting to be taken.
pub const RING: usize = 3;

/// What the window wakes for: called on any thread, it must only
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

/// What a pump came to: the newest frame, to show in place of the last
/// (`None` where none has finished since), and when to pump again while
/// the map moves on its own (`None` to wait for a wake).
pub struct Pumped {
    pub frame: Option<wgpu::Texture>,
    pub again: Option<Instant>,
}

/// A frame's time apart from the next while the map moves on its own.
const FRAME: Duration = Duration::from_millis(16);

/// The window's wgpu device, which the map draws on.
#[derive(Clone)]
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// A live map on the window's device.
pub struct MapView {
    // Dropped in this order: the frame the window holds, then the map.
    held: Option<AcquiredFrame>,
    map: Map,
    context: Context,
    gpu: Gpu,
    textures: Vec<wgpu::Texture>,
    /// Wakes the window, once until the next pump.
    wake: Waking,
    watch: Option<(OnTiles, OnImages)>,
    /// Tiles were failing at the last news.
    failing: bool,
    width: u32,
    height: u32,
    pixel_ratio: f32,
    timing: crate::timing::Timing,
}

impl MapView {
    /// A map of `width` by `height` logical pixels at `pixel_ratio` on
    /// `gpu`, drawing the base built into the binary in `palette`'s
    /// colours until a style is loaded, asking the network only as `net`
    /// allows. `wake` is called, from any thread, whenever
    /// [`pump`](Self::pump) has something to do.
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
        let options = MapOptions {
            size: Size::new(width, height),
            pixel_ratio,
            map_mode: MapMode::Continuous,
            ..MapOptions::default()
        };
        let mut map = context.create_map(options)?;
        let mut style: serde_json::Value =
            serde_json::from_str(&crate::style::offline(palette)).expect("the base is JSON");
        with_photo_pins(&mut style);
        map.set_style_json(&style.to_string())?;

        let textures = ring(&gpu.device, width, height, pixel_ratio);
        let device = Device::webgpu(
            gpu.instance.clone(),
            gpu.device.clone(),
            gpu.queue.clone(),
            wgpu::TextureFormat::Rgba8Unorm,
        );
        map.set_target(MapTarget::Borrowed {
            size: Size::new(width, height),
            ring: borrowed(&textures),
            device,
            producer_sync_kinds: SyncKinds::of(&[SyncKind::QueueOrder]),
        })?;
        let wake = Waking::new(wake);
        map.set_waker(Some(wake.waker()));
        wake.wake();
        Ok(MapView {
            held: None,
            map,
            context,
            gpu,
            textures,
            wake,
            watch: None,
            failing: false,
            width,
            height,
            pixel_ratio,
            timing: crate::timing::Timing::default(),
        })
    }

    /// `on` told when tiles start failing to load, and when they load
    /// again. mln-rs says that a tile failed but not why: a 401 and a
    /// dropped connection look the same here, so the window asks the
    /// provider itself ([`crate::probe`]) to know which. `images` told
    /// of the pin images the map wants drawn.
    pub fn watch(&mut self, on: OnTiles, images: OnImages) {
        self.watch = Some((on, images));
    }

    /// Takes in what the workers finished, draws a frame if the map has
    /// changed, and takes the newest finished one.
    pub fn pump(&mut self) -> Result<Pumped> {
        self.wake.rearm();
        let start = Instant::now();
        let result = self.map.render(DemandMode::IfChanged)?;
        if result.disposition == FrameDisposition::Rendered {
            self.timing.add(start.elapsed());
        }
        let events = self.map.drain_events();
        self.tell(&events);
        let frame = match self.map.acquire_frame()? {
            Some(frame) => {
                let texture = self.textures[frame.slot()].clone();
                self.give_back();
                self.held = Some(frame);
                Some(texture)
            }
            None => None,
        };
        let again = if result.needs_repaint || self.map.has_pending_update() {
            Some(Instant::now() + FRAME)
        } else {
            self.map.repaint_at()
        };
        Ok(Pumped { frame, again })
    }

    /// The map's events, told the window as it asked in
    /// [`watch`](Self::watch).
    fn tell(&mut self, events: &[MapEvent]) {
        let Some((on, images)) = &self.watch else {
            return;
        };
        let wanted: Vec<PinImage> = events
            .iter()
            .filter_map(|e| match e {
                MapEvent::StyleImageMissing { id } => PinImage::parse(id),
                _ => None,
            })
            .collect();
        if !wanted.is_empty() {
            images(wanted);
        }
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
                on(news);
            }
        }
    }

    /// Gives the frame the window showed back to the map.
    fn give_back(&mut self) {
        if let Some(old) = self.held.take()
            && let Err(e) = self
                .map
                .release_frame(old, ConsumerSync::of(GpuSync::of(SyncKind::QueueOrder)))
        {
            tracing::warn!("map: a frame given back by dropping it: {}", e.error);
            if let Some(frame) = e.frame {
                let _ = self.map.discard_frame(frame);
            }
        }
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
        // A ring is not replaced while the window holds one of its frames.
        self.give_back();
        let textures = ring(&self.gpu.device, width, height, pixel_ratio);
        let extent = LogicalExtent {
            size: Size::new(width, height),
            scale_factor: f64::from(pixel_ratio),
        };
        self.map.set_ring(extent, borrowed(&textures))?;
        self.textures = textures;
        (self.width, self.height, self.pixel_ratio) = (width, height, pixel_ratio);
        self.wake.wake();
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
    /// [`set_pins`](Self::set_pins) them again after.
    pub fn set_style(&mut self, style: &Prepared) -> Result<()> {
        self.map.set_style_json(&style.0)?;
        self.wake.wake();
        Ok(())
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
        let pixels = PremultipliedImage::from_vec(Size::new(drawn.width, drawn.height), drawn.rgba);
        let image = StyleImage::new(
            which.id(),
            pixels,
            self.pixel_ratio.clamp(1.0, 4.0),
            false,
            Vec::new(),
            Vec::new(),
            None,
            None,
            None,
        )
        .map_err(|e| Error(format!("a pin's image: {e}")))?;
        self.map.set_style_image(image)?;
        self.wake.wake();
        Ok(())
    }

    /// The frames the map shows, replacing those it showed.
    pub fn set_pins(&mut self, pins: &[Pin]) -> Result<()> {
        self.map.set_geojson_source_data(FRAMES, geojson(pins)?)?;
        self.wake.wake();
        Ok(())
    }

    /// Looks at `camera`, north up and flat, at once.
    pub fn jump(&mut self, camera: Camera) -> Result<()> {
        jump(&mut self.map, camera)?;
        self.wake.wake();
        Ok(())
    }

    /// Moves to `camera`, north up and flat, over `time` on the
    /// window's glide curve: quick at first and landing softly.
    /// `zooming` flies, the pan and the zoom kept in step so the place
    /// headed for stays steady as it grows, rather than racing across
    /// the screen at the end as a straight ease's would. A drag or a
    /// zoom by hand while it runs stops it there.
    pub fn glide(&mut self, camera: Camera, time: Duration, zooming: bool) -> Result<()> {
        let from = zooming.then(|| self.map.camera().zoom);
        glide(&mut self.map, camera, time, from)?;
        self.wake.wake();
        Ok(())
    }

    /// Where the map looks now.
    pub fn camera(&self) -> Result<Camera> {
        let now = self.map.camera();
        Ok(Camera {
            lat: now.center.latitude(),
            lon: wrapped(now.center.longitude()),
            zoom: now.zoom,
        })
    }

    /// Drags the map's content `dx`, `dy` logical pixels. The map never
    /// turns or tilts, so only a drag and a zoom move it.
    pub fn pan(&mut self, dx: f64, dy: f64) -> Result<()> {
        self.map.apply_camera_delta(&CameraDelta {
            offset: Some(mln_rs::mln_style::geometry::Point::new(dx, dy)),
            ..CameraDelta::default()
        })?;
        self.wake.wake();
        Ok(())
    }

    /// Zooms in `levels` (out where negative) keeping the place under
    /// `x`, `y` where it is: a scroll's or a pinch's zoom.
    pub fn zoom_at(&mut self, x: f64, y: f64, levels: f64) -> Result<()> {
        self.map.apply_camera_delta(&CameraDelta {
            scale: Some(2f64.powf(levels)),
            anchor: Some(mln_rs::mln_style::geometry::Point::new(x, y)),
            ..CameraDelta::default()
        })?;
        self.wake.wake();
        Ok(())
    }

    /// The place under `x`, `y` (logical pixels from the map's top left)
    /// as the map stands now: where a drop puts a photo.
    pub fn position_at(&self, x: f64, y: f64) -> Result<Option<Gps>> {
        let at = self.map.view_converter().lat_lng_for_pixel(
            &mln_rs::mln_style::geometry::Point::new(x, y),
            WrapMode::Wrapped,
        )?;
        Ok(Gps::new(at.latitude(), at.longitude(), None))
    }

    /// Where `at` is drawn, in logical pixels from the map's top left: a
    /// lasso's test of a pin.
    pub fn point_of(&self, at: Gps) -> Result<(f64, f64)> {
        let p = self
            .map
            .view_converter()
            .pixel_for_lat_lng(&LatLng::new(at.lat, at.lon)?);
        Ok((p.x, p.y))
    }

    /// The topmost pin or cluster the last frame drew at `x`, `y`.
    pub fn hit(&mut self, x: f64, y: f64) -> Result<Hit> {
        hit(&mut self.map, x, y)
    }

    /// How long the frames drawn lately took, for a log line.
    pub fn timing(&mut self) -> Option<crate::timing::Summary> {
        self.timing.summary()
    }
}

/// A style document made by [`MapView::prepare_style`], ready to draw.
pub struct Prepared(String);

/// The window's wake, called once until the pump it asks for begins:
/// the map's workers and this crate's own calls between two pumps ask
/// for one, not one each.
#[derive(Clone)]
struct Waking {
    wake: Wake,
    asked: Arc<AtomicBool>,
}

impl Waking {
    fn new(wake: Wake) -> Waking {
        Waking {
            wake,
            asked: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Asks for a pump, unless one is asked already.
    fn wake(&self) {
        if !self.asked.swap(true, Ordering::SeqCst) {
            (self.wake)();
        }
    }

    /// The pump has begun: the next change asks again.
    fn rearm(&self) {
        self.asked.store(false, Ordering::SeqCst);
    }

    /// The same, as the map's waker, called from its workers.
    fn waker(&self) -> Wake {
        let waking = self.clone();
        Arc::new(move || waking.wake())
    }
}

/// A longitude brought back into -180 to 180: the camera keeps the copy
/// of the world a drag took it to.
fn wrapped(lon: f64) -> f64 {
    (lon + 180.0).rem_euclid(360.0) - 180.0
}

/// The ring's textures, in pixels, which the window can show as images.
/// `style` (JSON) with the frames' pins drawn as photos in `palette`'s
/// colours; as it was if it isn't JSON, for mln-rs to say why.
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
