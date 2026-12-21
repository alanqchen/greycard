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
//! - [`provider`]: where tiles come from, each view's style, and what
//!   each host's terms allow.
//! - [`Net`]: whether a map may ask the network, and which hosts, with
//!   the user's key on a keyed host's requests, and the tiles it keeps
//!   on disk.
//! - [`Keys`]: the user's own provider keys, in the platform's
//!   credential store; [`check_key`] asks the provider whether it
//!   takes one; [`maptiler_usage`] reads a MapTiler account's requests
//!   this billing period with its service token.
//! - [`Still`]: a map drawn once into a picture on its own device, for
//!   the Metadata panel's small map and for tests.
//! - [`MapView`]: the module's live map, drawing on the window's device
//!   into textures the window shows.

mod cache;
mod check;
mod common;
pub mod geo;
mod keys;
mod net;
pub mod pin;
mod place;
pub mod provider;
mod secret;
mod still;
pub mod style;
mod timing;
mod usage;
mod view;

pub use check::{Checked, Probe, check_key, probe};
pub use common::{Error, Result};
pub use greycard_core::geo::Gps;
pub use keys::{Kept, Keys};
pub use net::{Net, host_of, redact};
pub use pin::{Photo, PinImage};
pub use place::{Lookup, Place, place_at};
pub use provider::{Provider, Theme, View};
pub use secret::Secret;
pub use still::{Picture, Still};
pub use timing::Summary;
pub use usage::{Counted, USAGE_TOKEN, Usage, maptiler_usage};
pub use view::{Gpu, MapView, OnImages, OnTiles, Prepared, Pumped, RING, TileNews, Wake};

/// A frame on the map: the library's id for it, the photo it shows,
/// where it was taken, whether it is chosen, and whether it is drawn
/// faded, there only to show where the others are (§1013).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pin {
    pub id: i64,
    /// The photo its picture is, as [`pin::PinImage`] names it.
    pub key: i64,
    pub at: Gps,
    pub selected: bool,
    /// The active photo: on top of any cluster it is in.
    pub current: bool,
    pub faded: bool,
}

/// What is under a point of the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    Nothing,
    /// A lone frame's pin: its id.
    Pin(i64),
    /// A cluster: every frame in it.
    Cluster(Vec<i64>),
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

    /// The camera that shows every one of `points` in a view of `width`
    /// by `height` logical pixels, `pad` in from each edge, zoomed in no
    /// further than `most` (one point alone is shown at `most`). `None`
    /// for no points.
    pub fn fitting(points: &[Gps], width: f64, height: f64, pad: f64, most: f64) -> Option<Camera> {
        let first = points.first()?;
        let (mut x0, mut y0) = mercator(*first);
        let (mut x1, mut y1) = (x0, y0);
        for &p in &points[1..] {
            let (x, y) = mercator(p);
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
        }
        // MapLibre's zoom 0 is the world 512 pixels across.
        let room_x = (width - 2.0 * pad).max(1.0);
        let room_y = (height - 2.0 * pad).max(1.0);
        let fits = |span: f64, room: f64| {
            if span > 0.0 {
                (room / (span * 512.0)).log2()
            } else {
                most
            }
        };
        let zoom = fits(x1 - x0, room_x)
            .min(fits(y1 - y0, room_y))
            .min(most)
            .max(0.0);
        let (lat, lon) = unmercator((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        Some(Camera { lat, lon, zoom })
    }
}

/// A point's place on the Web Mercator square, 0 to 1 each way, y down.
fn mercator(p: Gps) -> (f64, f64) {
    let lat = p.lat.clamp(-85.051_128, 85.051_128).to_radians();
    let x = (p.lon + 180.0) / 360.0;
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0;
    (x, y)
}

fn unmercator(x: f64, y: f64) -> (f64, f64) {
    let lon = x * 360.0 - 180.0;
    let n = std::f64::consts::PI * (1.0 - 2.0 * y);
    (n.sinh().atan().to_degrees(), lon)
}

/// Whether `point` is inside the closed path `around` (an even-odd
/// test, the last point joined back to the first): a lasso's catch.
pub fn inside(around: &[(f64, f64)], point: (f64, f64)) -> bool {
    let (x, y) = point;
    let mut inside = false;
    let mut j = around.len().wrapping_sub(1);
    for (i, &(xi, yi)) in around.iter().enumerate() {
        let (xj, yj) = around[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_lasso_catches_what_it_goes_round() {
        use super::inside;
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        assert!(inside(&square, (5.0, 5.0)));
        assert!(!inside(&square, (15.0, 5.0)));
        // A U: its notch is outside.
        let u = [
            (0.0, 0.0),
            (3.0, 0.0),
            (3.0, 7.0),
            (7.0, 7.0),
            (7.0, 0.0),
            (10.0, 0.0),
            (10.0, 10.0),
            (0.0, 10.0),
        ];
        assert!(!inside(&u, (5.0, 3.0)));
        assert!(inside(&u, (5.0, 9.0)));
        assert!(!inside(&[], (0.0, 0.0)));
        assert!(!inside(&[(1.0, 1.0)], (1.0, 1.0)));
    }

    use super::*;

    fn at(lat: f64, lon: f64) -> Gps {
        Gps::new(lat, lon, None).unwrap()
    }

    #[test]
    fn a_fit_takes_in_every_point() {
        assert_eq!(Camera::fitting(&[], 800.0, 600.0, 40.0, 15.0), None);
        let one = Camera::fitting(&[at(47.6, -122.3)], 800.0, 600.0, 40.0, 15.0).unwrap();
        assert!((one.lat - 47.6).abs() < 1e-9 && (one.lon + 122.3).abs() < 1e-9);
        assert_eq!(one.zoom, 15.0);
        // Seattle and Portland, about 2.3° of latitude apart: a view
        // 600 px high fits them about zoom 6.
        let two = Camera::fitting(
            &[at(47.6, -122.3), at(45.5, -122.7)],
            800.0,
            600.0,
            40.0,
            15.0,
        )
        .unwrap();
        assert!((two.lon + 122.5).abs() < 1e-9, "{two:?}");
        assert!(two.lat > 45.5 && two.lat < 47.6, "{two:?}");
        assert!(two.zoom > 5.5 && two.zoom < 7.0, "{two:?}");
        // Both ends of the world: the whole of it.
        let wide = Camera::fitting(
            &[at(60.0, -170.0), at(-40.0, 170.0)],
            800.0,
            600.0,
            40.0,
            15.0,
        )
        .unwrap();
        assert!(wide.zoom < 1.0, "{wide:?}");
    }
}
