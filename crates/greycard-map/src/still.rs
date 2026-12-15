//! A map drawn once into a picture: a static mln-rs map with an
//! offscreen target on a device of its own, which renders when asked
//! and waits until everything it shows has loaded. The Metadata panel's
//! small map is one; the tests draw with it.

use mln_rs::mln_engine::map::MapMode;
use mln_rs::mln_style::size::Size;
use mln_rs::{BuiltinSourcesExt, Context, Map, MapOptions, MapTarget};

use crate::common::{Error, Result, hit, jump, prepare};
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

/// A static map and its context. It waits on its own loads, so it
/// lives off the window's thread.
pub struct Still {
    map: Map,
    context: Context,
}

impl Still {
    /// A map of `width` by `height` logical pixels at `pixel_ratio`,
    /// drawing `style` (JSON), asking the network only as `net` allows.
    pub fn new(width: u32, height: u32, pixel_ratio: f32, style: &str, net: &Net) -> Result<Still> {
        let context = net.context()?;
        let options = MapOptions {
            size: Size::new(width, height),
            pixel_ratio,
            map_mode: MapMode::Static,
            ..MapOptions::default()
        };
        let mut map = context.create_map(options)?;
        map.set_style_json(style)?;
        map.set_target(MapTarget::Offscreen {
            size: Size::new(width, height),
            device: None,
        })?;
        Ok(Still { map, context })
    }

    /// Draws `style` in place of the map's, as [`crate::MapView::set_style`].
    pub fn set_style(&mut self, style: &Style, palette: &Palette, mix: bool) -> Result<()> {
        let json = prepare(&self.context, style, palette, mix, false)?;
        self.map.set_style_json(&json)?;
        Ok(())
    }

    /// The frames the map shows, replacing those it showed.
    pub fn set_pins(&mut self, pins: &[Pin]) -> Result<()> {
        self.map.set_geojson_source_data(FRAMES, geojson(pins)?)?;
        Ok(())
    }

    /// Looks at `camera`, north up and flat.
    pub fn jump(&mut self, camera: Camera) -> Result<()> {
        jump(&mut self.map, camera)
    }

    /// Draws the map once everything it shows has loaded.
    pub fn render(&mut self) -> Result<Picture> {
        let image = self.map.render_still()?;
        Ok(Picture {
            width: image.size.width,
            height: image.size.height,
            rgba: image.data,
        })
    }

    /// What the last picture drew at `x`, `y` (logical pixels from its
    /// top left): the topmost pin or cluster there.
    pub fn hit(&mut self, x: f64, y: f64) -> Result<Hit> {
        hit(&mut self.map, x, y)
    }
}

/// `pins` as the frames' source's data.
pub(crate) fn geojson(pins: &[Pin]) -> Result<mln_rs::geojson::GeoJson> {
    mln_rs::parse_geojson(&pins_geojson(pins).to_string())
        .map_err(|e| Error(format!("the pins: {e}")))
}
