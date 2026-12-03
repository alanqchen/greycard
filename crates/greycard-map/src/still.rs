//! A map drawn once into a picture: a static mln-rs map with an
//! offscreen session on a device of its own, which renders when asked
//! and waits until everything it shows has loaded. The Metadata panel's
//! small map is one; the tests draw with it.

use std::sync::Arc;

use mln_rs::mln_engine::camera::{CameraOptions, CameraUpdate, CameraUpdateMode};
use mln_rs::mln_engine::map::MapMode;
use mln_rs::mln_engine::storage::network_status::{NetworkStatus, Status};
use mln_rs::mln_style::feature::Value;
use mln_rs::mln_style::geo::LatLng;
use mln_rs::mln_style::size::Size;
use mln_rs::{
    AttachOptions, Map, MapOptions, RenderSession, RenderTarget, RenderedQueryGeometry,
    RenderedQueryOptions, Runtime, RuntimeOptions,
};

use crate::style::{CLUSTERS, FRAMES, PINS, pins_geojson};
use crate::{Camera, Pin};

/// Why a still map could not be made or drawn: mln-rs's error, in
/// words, since its type stays in this crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StillError(pub String);

impl std::fmt::Display for StillError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StillError {}

impl From<mln_rs::Error> for StillError {
    fn from(e: mln_rs::Error) -> Self {
        StillError(e.to_string())
    }
}

pub(crate) type Result<T> = std::result::Result<T, StillError>;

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

/// What is under a point of the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    Nothing,
    /// A lone frame's pin: its id.
    Pin(i64),
    /// A cluster: every frame in it.
    Cluster(Vec<i64>),
}

/// A static map, its runtime and its offscreen session.
pub struct Still {
    // Dropped in this order: the session before the map, the map
    // before the runtime.
    session: RenderSession,
    map: Map,
    _runtime: Runtime,
    network: Arc<NetworkStatus>,
}

impl Still {
    /// A map of `width` by `height` logical pixels at `pixel_ratio`,
    /// drawing `style`. Offline (`online` false) it asks the network for
    /// nothing, whatever the style names.
    pub fn new(
        width: u32,
        height: u32,
        pixel_ratio: f32,
        style: &str,
        online: bool,
    ) -> Result<Still> {
        let network = Arc::new(NetworkStatus::new());
        network.set(if online {
            Status::Online
        } else {
            Status::Offline
        });
        let runtime = Runtime::new(&RuntimeOptions {
            network_status: Some(Arc::clone(&network)),
            ..RuntimeOptions::default()
        })?;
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
            network,
        })
    }

    /// Whether the map may ask the network for tiles.
    pub fn set_online(&self, online: bool) {
        self.network.set(if online {
            Status::Online
        } else {
            Status::Offline
        });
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

/// Moves `map` to look at `camera`, north up and flat, at once.
pub(crate) fn jump(map: &Map, camera: Camera) -> Result<()> {
    let update = CameraUpdate {
        mode: CameraUpdateMode::Jump,
        camera: CameraOptions {
            center: Some(LatLng::new(camera.lat, camera.lon)?),
            zoom: Some(camera.zoom),
            bearing: Some(0.0),
            pitch: Some(0.0),
            ..CameraOptions::default()
        },
        ..CameraUpdate::default()
    };
    map.update_camera(update)?.wait()?;
    Ok(())
}

/// What `session`'s last frame drew at `x`, `y`.
pub(crate) fn hit(session: &RenderSession, x: f64, y: f64) -> Result<Hit> {
    let point = RenderedQueryGeometry::Point(mln_rs::geometry::Point::new(x, y));
    let options =
        RenderedQueryOptions::new(Some(vec![PINS.to_string(), CLUSTERS.to_string()]), None);
    let features = session.query_rendered_features(point, options)?.wait()?;
    let Some(top) = features.first() else {
        return Ok(Hit::Nothing);
    };
    if let Some(cluster) = top.properties.get("cluster_id").and_then(number) {
        let leaves = session
            .cluster_leaves(FRAMES, cluster as u32, u32::MAX, 0)?
            .wait()?;
        let mut ids: Vec<i64> = leaves
            .iter()
            .filter_map(|f| f.properties.get("id").and_then(number))
            .collect();
        ids.sort_unstable();
        return Ok(Hit::Cluster(ids));
    }
    Ok(top
        .properties
        .get("id")
        .and_then(number)
        .map_or(Hit::Nothing, Hit::Pin))
}

fn number(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Uint(u) => i64::try_from(*u).ok(),
        Value::Double(d) if d.fract() == 0.0 => Some(*d as i64),
        _ => None,
    }
}
