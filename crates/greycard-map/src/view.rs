//! The map module's map: a continuous mln-rs map drawing into textures
//! of the window's own wgpu device, which the window shows as images.
//!
//! The session renders on a thread of its own. It draws into a ring of
//! [`RING`] textures this crate makes on the window's device and hands
//! to it, so a frame never leaves the GPU. Two wakes tell the window
//! there is something to do, from that thread: the map has changed and
//! wants a frame, or a frame has finished. Either way the window calls
//! [`MapView::pump`] on its own thread, which asks for the frame and
//! takes the newest finished one, as a texture to show.
//!
//! The window keeps showing a frame's texture until the next one comes,
//! so the frame stays held (no frame draws into its texture) until then,
//! and is given back when the next is taken: by then the window's draws
//! of it are on the queue, which the session's next frame into it waits
//! behind.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mln_rs::mln_engine::camera::CameraDelta;
use mln_rs::mln_engine::map::MapMode;
use mln_rs::mln_style::geo::{LatLng, WrapMode};
use mln_rs::mln_style::size::Size;
use mln_rs::{
    AcquiredFrame, AttachOptions, BorrowedRing, ConsumerSync, DemandMode, Device, FrameDemand,
    GpuSync, Map, MapOptions, RenderSession, RenderTarget, Runtime, SyncKind, SyncKinds,
};

use mln_rs::mln_engine::map::MapEvent;
use mln_rs::mln_engine::tile_store::TileOperation;
use mln_rs::{EventMask, EventType, RuntimeEventKind};

use mln_rs::mln_style::bitmap::PremultipliedImage;
use mln_rs::mln_style::image::StyleImage;

use crate::common::{Error, Result, glide, hit, jump, load};
use crate::pin::{Photo, PinImage, draw};
use crate::provider::Style;
use crate::style::{FRAMES, Palette, pins_geojson, with_photo_pins};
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

/// Told of [`TileNews`], on the map's thread: it must only schedule work
/// on the window's.
pub type OnTiles = Arc<dyn Fn(TileNews) + Send + Sync>;

/// Told of the pin images the map wants and the style lacks, on the
/// map's thread: the window draws each ([`MapView::set_pin_image`]).
pub type OnImages = Arc<dyn Fn(Vec<PinImage>) + Send + Sync>;

/// The window's wgpu device, which the map draws on.
#[derive(Clone)]
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// A live map on the window's device.
pub struct MapView {
    // Dropped in this order: the frame the window holds, the session,
    // the map, the runtime.
    held: Option<AcquiredFrame>,
    session: RenderSession,
    map: Map,
    runtime: Runtime,
    gpu: Gpu,
    textures: Vec<wgpu::Texture>,
    /// The map has changed since the last frame asked for.
    wanted: Arc<AtomicBool>,
    width: u32,
    height: u32,
    pixel_ratio: f32,
}

impl MapView {
    /// A map of `width` by `height` logical pixels at `pixel_ratio` on
    /// `gpu`, drawing the base built into the binary in `palette`'s
    /// colours until a style is loaded, asking the network only as `net`
    /// allows. `wake` is called, on the map's thread, whenever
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
        let runtime = net.runtime()?;
        let mut options = MapOptions::default();
        options.map.size = Size::new(width, height);
        options.map.pixel_ratio = pixel_ratio;
        options.map.map_mode = MapMode::Continuous;
        let (map, created) = runtime.create_map(options)?;
        created.wait()?;
        let mut style: serde_json::Value =
            serde_json::from_str(&crate::style::offline(palette)).expect("the base is JSON");
        with_photo_pins(&mut style, palette);
        map.set_style_json(style.to_string())?.wait()?;

        let textures = ring(&gpu.device, width, height, pixel_ratio);
        let device = Device::webgpu(
            gpu.instance.clone(),
            gpu.device.clone(),
            gpu.queue.clone(),
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let target = RenderTarget::Borrowed {
            size: Size::new(width, height),
            ring: borrowed(&textures),
            device,
        };
        let wanted = Arc::new(AtomicBool::new(true));
        let redraw = {
            let wanted = Arc::clone(&wanted);
            let wake = Arc::clone(&wake);
            Arc::new(move || {
                wanted.store(true, Ordering::SeqCst);
                wake();
            }) as Wake
        };
        let attach = AttachOptions {
            frame_wake: Some(wake),
            redraw_wake: Some(redraw),
            producer_sync_kinds: SyncKinds::of(&[SyncKind::QueueOrder]),
            ..AttachOptions::default()
        };
        let (session, attached) = map.attach(target, attach)?;
        attached.wait()?;
        Ok(MapView {
            held: None,
            session,
            map,
            runtime,
            gpu,
            textures,
            wanted,
            width,
            height,
            pixel_ratio,
        })
    }

    /// `on` told when tiles start failing to load, and when they load
    /// again. mln-rs says that a tile failed but not why: a 401 and a
    /// dropped connection look the same here, so the window asks the
    /// provider itself ([`crate::probe`]) to know which. `images` told
    /// of the pin images the map wants drawn.
    pub fn watch(&self, on: OnTiles, images: OnImages) -> Result<()> {
        self.map
            .set_event_mask(
                EventMask::NONE
                    .with(EventType::MapTileAction)
                    .with(EventType::MapLoadingFailed)
                    .with(EventType::MapStyleImageMissing),
            )?
            .wait()?;
        let failing = AtomicBool::new(false);
        self.runtime
            .set_event_handler(move |events| {
                let wanted: Vec<PinImage> = events
                    .iter()
                    .filter_map(|e| match &e.kind {
                        RuntimeEventKind::Map(MapEvent::StyleImageMissing { id }) => {
                            PinImage::parse(id)
                        }
                        _ => None,
                    })
                    .collect();
                if !wanted.is_empty() {
                    images(wanted);
                }
                for e in events {
                    let RuntimeEventKind::Map(event) = &e.kind else {
                        continue;
                    };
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
                    if failing.swap(now, Ordering::SeqCst) != now {
                        on(news);
                    }
                }
            })?
            .wait()?;
        Ok(())
    }

    /// Asks for a frame if the map has changed, and takes the newest
    /// finished one: its texture, to show in place of the last, or
    /// `None` where none has finished since.
    pub fn pump(&mut self) -> Result<Option<wgpu::Texture>> {
        if self.wanted.swap(false, Ordering::SeqCst) {
            self.session
                .demand_frame(FrameDemand::new(DemandMode::IfChanged, 0))?;
        }
        // Their outcomes say nothing the frame itself does not; taking
        // them lets the next wake come.
        self.session.drain_frame_results()?;
        let Some(frame) = self.session.acquire_frame()? else {
            return Ok(None);
        };
        let texture = self.textures[frame.slot()].clone();
        self.give_back();
        self.held = Some(frame);
        Ok(Some(texture))
    }

    /// Gives the frame the window showed back to the session.
    fn give_back(&mut self) {
        if let Some(old) = self.held.take()
            && let Err((old, _, e)) =
                old.release(ConsumerSync::of(GpuSync::of(SyncKind::QueueOrder)))
        {
            tracing::warn!("map: a frame given back by waiting for it: {e}");
            drop(old);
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
        self.session
            .set_ring(Size::new(width, height), borrowed(&textures))?
            .wait()?;
        self.textures = textures;
        (self.width, self.height, self.pixel_ratio) = (width, height, pixel_ratio);
        self.wanted.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Draws `style` (a provider's view, from
    /// [`Provider::style`](crate::Provider::style)) in place of the
    /// map's, with the base under it where `mix` allows and the frames
    /// over it. The frames' source is new, so
    /// [`set_pins`](Self::set_pins) them again after. On a failure (the
    /// style's host unreachable or not agreed to) the map keeps what it
    /// drew.
    pub fn set_style(&self, style: &Style, palette: &Palette, mix: bool) -> Result<()> {
        load(&self.map, style, palette, mix, true)
    }

    /// [`set_style`](Self::set_style) on a thread of its own, since a
    /// host's style document is fetched first: `done` is called there
    /// with how it went.
    pub fn load_style(
        &self,
        style: Style,
        palette: Palette,
        mix: bool,
        done: impl FnOnce(Result<()>) + Send + 'static,
    ) {
        let map = self.map.clone();
        std::thread::spawn(move || done(load(&map, &style, &palette, mix, true)));
    }

    /// Draws the pin image `which` from `photo` (and a cluster's back
    /// card from `under`), or as an empty frame until there's one, in `palette`'s colours, and gives it to the
    /// style in place of any it had.
    pub fn set_pin_image(
        &self,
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
        self.map.set_style_image(image)?.wait()?;
        Ok(())
    }

    /// The frames the map shows, replacing those it showed.
    pub fn set_pins(&self, pins: &[Pin]) -> Result<()> {
        self.map
            .set_geojson_source_data(FRAMES, pins_geojson(pins).to_string())?
            .wait()?;
        Ok(())
    }

    /// Looks at `camera`, north up and flat, at once.
    pub fn jump(&self, camera: Camera) -> Result<()> {
        jump(&self.map, camera)
    }

    /// Moves to `camera`, north up and flat, over `time` on the
    /// window's glide curve: quick at first and landing softly.
    /// `zooming` flies, the pan and the zoom kept in step so the place
    /// headed for stays steady as it grows, rather than racing across
    /// the screen at the end as a straight ease's would. A drag or a
    /// zoom by hand while it runs stops it there.
    pub fn glide(&self, camera: Camera, time: std::time::Duration, zooming: bool) -> Result<()> {
        let from = if zooming {
            Some(self.camera()?.zoom)
        } else {
            None
        };
        glide(&self.map, camera, time, from)
    }

    /// Where the map looks now.
    pub fn camera(&self) -> Result<Camera> {
        let now = self.map.camera()?.wait()?.camera;
        Ok(Camera {
            lat: now.center.latitude(),
            lon: wrapped(now.center.longitude()),
            zoom: now.zoom,
        })
    }

    /// Drags the map's content `dx`, `dy` logical pixels. The map never
    /// turns or tilts, so only a drag and a zoom move it.
    pub fn pan(&self, dx: f64, dy: f64) -> Result<()> {
        self.map
            .apply_camera_delta(CameraDelta {
                offset: Some(mln_rs::mln_style::geometry::Point::new(dx, dy)),
                ..CameraDelta::default()
            })?
            .wait()?;
        Ok(())
    }

    /// Zooms in `levels` (out where negative) keeping the place under
    /// `x`, `y` where it is: a scroll's or a pinch's zoom.
    pub fn zoom_at(&self, x: f64, y: f64, levels: f64) -> Result<()> {
        self.map
            .apply_camera_delta(CameraDelta {
                scale: Some(2f64.powf(levels)),
                anchor: Some(mln_rs::mln_style::geometry::Point::new(x, y)),
                ..CameraDelta::default()
            })?
            .wait()?;
        Ok(())
    }

    /// The place under `x`, `y` (logical pixels from the map's top left)
    /// as the last frame drew it: where a drop puts a photo.
    pub fn position_at(&self, x: f64, y: f64) -> Result<Option<Gps>> {
        let projection = self.map.projection(None)?;
        let at = projection.lat_lng_for_pixel(
            &mln_rs::mln_style::geometry::Point::new(x, y),
            WrapMode::Wrapped,
        )?;
        Ok(Gps::new(at.latitude(), at.longitude(), None))
    }

    /// Where `at` is drawn, in logical pixels from the map's top left: a
    /// lasso's test of a pin.
    pub fn point_of(&self, at: Gps) -> Result<(f64, f64)> {
        let projection = self.map.projection(None)?;
        let p = projection.pixel_for_lat_lng(&LatLng::new(at.lat, at.lon)?);
        Ok((p.x, p.y))
    }

    /// The topmost pin or cluster the last frame drew at `x`, `y`.
    pub fn hit(&self, x: f64, y: f64) -> Result<Hit> {
        hit(&self.session, x, y)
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
