//! The map module's map (§759): the frames' positions as pins and
//! clusters on a MapLibre style, drawn by mln-rs.
//!
//! This crate is the only one that names mln-rs's types, so a change in
//! that 0.0.x crate stops here. What the window sees is plain data:
//! [`Pin`]s in, pictures and [`Hit`]s out.
//!
//! - [`geo`]: positions as text, both ways, and the lasso's test.
//! - [`style`]: the style a map draws: the base under everything that
//!   needs no network, and the frames' source and layers over it.
//! - [`Still`]: a map drawn once into a picture on its own device, for
//!   the Metadata panel's small map and for tests.
//! - [`MapView`]: the module's live map, drawing on the window's device
//!   into textures the window shows.

pub mod geo;
mod still;
pub mod style;
mod view;

pub use greycard_core::geo::Gps;
pub use still::{Hit, Picture, Still, StillError};
pub use view::{Gpu, MapView, RING, Wake};

/// A frame on the map: the library's id for it, where it was taken, and
/// whether it is chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pin {
    pub id: i64,
    pub at: Gps,
    pub selected: bool,
}

/// What the map looks at: its centre and zoom (0 the whole world,
/// about 16 a street). North is always up and the map is never tilted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
}

impl Camera {
    /// The whole world.
    pub const WORLD: Camera = Camera {
        lat: 20.0,
        lon: 0.0,
        zoom: 1.0,
    };
}
