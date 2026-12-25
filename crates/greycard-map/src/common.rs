//! What the still map and the live one share: the error, a camera jump,
//! loading a view's style, and the hit test.

use std::sync::Arc;

use mln_rs::mln_builtins::sources::GeoJSONData;
use mln_rs::mln_builtins::sources::geojson::Page;
use mln_rs::mln_engine::camera::{AnimationOptions, CameraOptions, CameraUpdate, CameraUpdateMode};
use mln_rs::mln_engine::storage::FileSourceExt;
use mln_rs::mln_engine::storage::resource::Resource;
use mln_rs::mln_style::feature::Value;
use mln_rs::mln_style::geo::LatLng;
use mln_rs::mln_style::source::SourceData;
use mln_rs::mln_style::sources::GeoJsonSourceType;
use mln_rs::mln_style::unitbezier::UnitBezier;
use mln_rs::{Context, Map, RenderedQueryGeometry, RenderedQueryOptions};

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

impl From<mln_rs::mln_style::StyleLoadError> for Error {
    fn from(e: mln_rs::mln_style::StyleLoadError) -> Self {
        Error(e.to_string())
    }
}

impl From<mln_rs::mln_engine::camera::CameraError> for Error {
    fn from(e: mln_rs::mln_engine::camera::CameraError) -> Self {
        Error(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Moves `map` to look at `camera`, north up and flat, at once.
pub(crate) fn jump(map: &mut Map, camera: Camera) -> Result<()> {
    look(map, LatLng::new(camera.lat, camera.lon)?, camera.zoom);
    Ok(())
}

/// Moves `map` to look at `center` from `zoom`, north up and flat, at
/// once: `center` as another map's camera has it, in whichever copy of
/// the world that camera is.
pub(crate) fn look(map: &mut Map, center: LatLng, zoom: f64) {
    let update = CameraUpdate {
        mode: CameraUpdateMode::Jump,
        camera: CameraOptions {
            center: Some(center),
            zoom: Some(zoom),
            bearing: Some(0.0),
            pitch: Some(0.0),
            ..CameraOptions::default()
        },
        ..CameraUpdate::default()
    };
    map.update_camera(&update);
}

/// The window's glide curve (`Motion.glide`, Slint's `ease-out-quad`).
const GLIDE: UnitBezier = UnitBezier::new(0.5, 1.0, 0.89, 1.0);

/// Moves `map` to look at `camera`, north up and flat, over `time` on
/// the glide curve: flying where it zooms from `from` (its zoom now),
/// else easing.
pub(crate) fn glide(
    map: &mut Map,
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
    map.update_camera(&update);
    Ok(())
}

/// The style document that draws `style`, with the base under a host's
/// layers where `mix` allows and the frames over them, as JSON. A
/// host's style document is fetched first, through `context`'s guard and
/// cache, so this fails as that fetch does: offline, or with the host not
/// agreed to. It waits for the fetch, so it runs off the window's thread.
/// `photos` draws the frames' pins as their photos (§1050).
pub(crate) fn prepare(
    context: &Context,
    style: &Style,
    palette: &Palette,
    mix: bool,
    photos: bool,
) -> Result<String> {
    let mut json = match style {
        Style::Json(v) => v.clone(),
        Style::Url(url) => with_ours(&fetched(context, url)?, palette, mix),
        Style::HybridOf { street, imagery } => {
            hybrid(&fetched(context, street)?, imagery.clone(), palette)
        }
    };
    if photos {
        crate::style::with_photo_pins(&mut json);
    }
    Ok(json.to_string())
}

/// How long a style document's fetch may take before it counts as failed.
const FETCH: std::time::Duration = std::time::Duration::from_secs(30);

/// The style document at `url`, fetched through `context`.
fn fetched(context: &Context, url: &str) -> Result<serde_json::Value> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let _request = context
        .file_source()
        .request(&Resource::style(url), move |response| {
            let _ = tx.try_send(response);
        });
    let response = rx
        .recv_timeout(FETCH)
        .map_err(|_| Error(format!("the style at {url}: no answer")))?;
    if let Some(e) = response.error {
        return Err(Error(format!("the style at {url}: {e}")));
    }
    let data = response
        .data
        .ok_or_else(|| Error(format!("the style at {url}: empty")))?;
    serde_json::from_slice(&data).map_err(|e| Error(format!("the style at {url}: {e}")))
}

/// What `map`'s last frame drew at `x`, `y`: the topmost pin or
/// cluster there.
pub(crate) fn hit(map: &mut Map, x: f64, y: f64) -> Result<Hit> {
    let point = RenderedQueryGeometry::Point(mln_rs::mln_style::geometry::Point::new(x, y));
    let options =
        RenderedQueryOptions::new(Some(vec![PINS.to_string(), CLUSTERS.to_string()]), None);
    let features = map.query_rendered_features(&point, &options)?;
    let Some(top) = features.first() else {
        return Ok(Hit::Nothing);
    };
    if let Some(cluster) = top.properties.get("cluster_id").and_then(number) {
        let mut ids: Vec<i64> = leaves(map, cluster as u32)?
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

/// Every pin of cluster `cluster` in the frames' source.
fn leaves(map: &Map, cluster: u32) -> Result<Vec<mln_rs::mln_style::feature::Feature<f64>>> {
    let source = map
        .source(FRAMES)
        .ok_or_else(|| Error("the map has no frames".into()))?;
    let data = SourceData::<GeoJsonSourceType>::recover(source)
        .and_then(|s| s.description::<Arc<dyn GeoJSONData>>())
        .ok_or_else(|| Error("the frames aren't loaded".into()))?;
    let clusters = data
        .clusters()
        .ok_or_else(|| Error("the frames don't cluster".into()))?;
    let page = Page {
        limit: u32::MAX,
        offset: 0,
    };
    Ok(clusters.leaves(cluster, page)?)
}

fn number(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Uint(u) => i64::try_from(*u).ok(),
        Value::Double(d) if d.fract() == 0.0 => Some(*d as i64),
        _ => None,
    }
}
