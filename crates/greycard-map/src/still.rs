//! A map drawn once into a picture: a static mln-rs map with an
//! offscreen session on a device of its own, which renders when asked
//! and waits until everything it shows has loaded. The Metadata panel's
//! small map is one; the tests draw with it.

use mln_rs::mln_engine::map::MapMode;
use mln_rs::mln_style::size::Size;
use mln_rs::{AttachOptions, Map, MapOptions, RenderSession, RenderTarget, Runtime};

use crate::common::{Result, hit, jump, load};
use crate::provider::Style;
use crate::style::{FRAMES, Palette, pins_geojson};
use crate::{Camera, Hit, Net, Pin};

/// A drawn map: `width` by `height` pixels, RGBA, premultiplied by
/// alpha, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    /// The pixel at `x`, `y`.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let at = (y as usize * self.width as usize + x as usize) * 4;
        self.rgba[at..at + 4].try_into().expect("four channels")
    }
}

/// A static map, its runtime and its offscreen session.
pub struct Still {
    // Dropped in this order: the session before the map, the map
    // before the runtime.
    session: RenderSession,
    map: Map,
    _runtime: Runtime,
}

impl Still {
    /// A map of `width` by `height` logical pixels at `pixel_ratio`,
    /// drawing `style` (JSON), asking the network only as `net` allows.
    pub fn new(width: u32, height: u32, pixel_ratio: f32, style: &str, net: &Net) -> Result<Still> {
        let runtime = net.runtime()?;
        let mut options = MapOptions::default();
        options.map.size = Size::new(width, height);
        options.map.pixel_ratio = pixel_ratio;
        options.map.map_mode = MapMode::Static;
        let (map, created) = runtime.create_map(options)?;
        created.wait()?;
        map.set_style_json(style)?.wait()?;
        let target = RenderTarget::Offscreen {
            size: Size::new(width, height),
            device: None,
        };
        let (session, attached) = map.attach(target, AttachOptions::default())?;
        attached.wait()?;
        Ok(Still {
            session,
            map,
            _runtime: runtime,
        })
    }

    /// Draws `style` in place of the map's, as [`crate::MapView::set_style`].
    pub fn set_style(&self, style: &Style, palette: &Palette, mix: bool) -> Result<()> {
        load(&self.map, style, palette, mix, false)
    }

    /// The frames the map shows, replacing those it showed.
    pub fn set_pins(&self, pins: &[Pin]) -> Result<()> {
        self.map
            .set_geojson_source_data(FRAMES, pins_geojson(pins).to_string())?
            .wait()?;
        Ok(())
    }

    /// Looks at `camera`, north up and flat.
    pub fn jump(&self, camera: Camera) -> Result<()> {
        jump(&self.map, camera)
    }

    /// Draws the map once everything it shows has loaded.
    pub fn render(&self) -> Result<Picture> {
        self.map.request_still_image()?.wait()?;
        let image = self.session.read_texture()?.wait()?;
        Ok(Picture {
            width: image.size.width,
            height: image.size.height,
            rgba: image.data,
        })
    }

    /// What the last picture drew at `x`, `y` (logical pixels from its
    /// top left): the topmost pin or cluster there.
    pub fn hit(&self, x: f64, y: f64) -> Result<Hit> {
        hit(&self.session, x, y)
    }
}
