//! What the still map and the live one share: the error, a camera jump,
//! loading a view's style, and the hit test.

use mln_rs::mln_engine::camera::{AnimationOptions, CameraOptions, CameraUpdate, CameraUpdateMode};
use mln_rs::mln_style::feature::Value;
use mln_rs::mln_style::geo::LatLng;
use mln_rs::mln_style::unitbezier::UnitBezier;
use mln_rs::{Map, RenderSession, RenderedQueryGeometry, RenderedQueryOptions};

use crate::provider::{Style, hybrid, with_ours};
use crate::style::{CLUSTERS, FRAMES, PINS, Palette};
use crate::{Camera, Hit};

/// Why a map could not be made, drawn or asked: mln-rs's error, in
/// words, since its type stays in this crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<mln_rs::Error> for Error {
    fn from(e: mln_rs::Error) -> Self {
        Error(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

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

/// The window's glide curve (`Motion.glide`, Slint's `ease-out-quad`).
const GLIDE: UnitBezier = UnitBezier::new(0.5, 1.0, 0.89, 1.0);

/// Moves `map` to look at `camera`, north up and flat, over `time` on
/// the glide curve: flying where it zooms from `from` (its zoom now),
/// else easing.
pub(crate) fn glide(
    map: &Map,
    camera: Camera,
    time: std::time::Duration,
    from: Option<f64>,
) -> Result<()> {
    let update = CameraUpdate {
        mode: if from.is_some() {
            CameraUpdateMode::Fly
        } else {
            CameraUpdateMode::Ease
        },
        camera: CameraOptions {
            center: Some(LatLng::new(camera.lat, camera.lon)?),
            zoom: Some(camera.zoom),
            bearing: Some(0.0),
            pitch: Some(0.0),
            ..CameraOptions::default()
        },
        animation: AnimationOptions {
            duration: Some(time),
            easing: Some(GLIDE),
            // A flight that never draws back out to see where it goes:
            // its lowest zoom the one it starts at.
            min_zoom: from,
            ..AnimationOptions::default()
        },
        ..CameraUpdate::default()
    };
    map.update_camera(update)?.wait()?;
    Ok(())
}

/// Has `map` draw `style`, with the base under a host's layers where
/// `mix` allows and the frames over them. A host's style document is
/// loaded first, then built on and set as JSON, so it fails as that
/// load does: offline, or with the host not agreed to. `photos` draws
/// the frames' pins as their photos (§849).
pub(crate) fn load(
    map: &Map,
    style: &Style,
    palette: &Palette,
    mix: bool,
    photos: bool,
) -> Result<()> {
    let mut json = match style {
        Style::Json(v) => v.clone(),
        Style::Url(url) => with_ours(&loaded(map, url)?, palette, mix),
        Style::HybridOf { street, imagery } => {
            hybrid(&loaded(map, street)?, imagery.clone(), palette)
        }
    };
    if photos {
        crate::style::with_photo_pins(&mut json, palette);
    }
    map.set_style_json(json.to_string())?.wait()?;
    Ok(())
}

/// The style document at `url`, as `map` loaded it.
fn loaded(map: &Map, url: &str) -> Result<serde_json::Value> {
    map.set_style_url(url)?.wait()?;
    let text = map.loaded_style_json()?.wait()?;
    serde_json::from_str(&text).map_err(|e| Error(format!("the style at {url}: {e}")))
}

/// What `session`'s last frame drew at `x`, `y`: the topmost pin or
/// cluster there.
pub(crate) fn hit(session: &RenderSession, x: f64, y: f64) -> Result<Hit> {
    let point = RenderedQueryGeometry::Point(mln_rs::mln_style::geometry::Point::new(x, y));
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
