//! The style a map draws, as MapLibre style JSON.
//!
//! Every view ends with the frames: a clustered GeoJSON source
//! ([`FRAMES`]) and the layers that draw its clusters and pins. Under
//! them is either a provider's basemap or, offline and before the user
//! has agreed to one, [`offline`]'s: a plain ground and a graticule,
//! drawn from nothing but this file, so the map works with no network
//! and makes no request.

use serde_json::{Value, json};

use crate::Pin;

/// The frames' source.
pub const FRAMES: &str = "gc-frames";
/// The layer that draws a cluster's disc, and the one that draws a
/// lone frame's pin: what a click is tested against.
pub const CLUSTERS: &str = "gc-clusters";
pub const PINS: &str = "gc-pins";

/// The colours of the map's own layers.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub ground: &'static str,
    pub graticule: &'static str,
    pub pin: &'static str,
    pub pin_ink: &'static str,
    pub chosen: &'static str,
    pub chosen_ring: &'static str,
}

impl Palette {
    /// The window's dark theme's.
    pub const DARK: Palette = Palette {
        ground: "#16191c",
        graticule: "#2c3238",
        pin: "#ececec",
        pin_ink: "#121212",
        chosen: "#5b8def",
        chosen_ring: "#ffffff",
    };
    /// The light theme's.
    pub const LIGHT: Palette = Palette {
        ground: "#eef0f2",
        graticule: "#d4d8dc",
        pin: "#2a2a2a",
        pin_ink: "#ffffff",
        chosen: "#2f6fe0",
        chosen_ring: "#ffffff",
    };
}

/// The style with no basemap: the ground, a graticule every ten
/// degrees, and the frames.
pub fn offline(palette: &Palette) -> String {
    let mut style = json!({
        "version": 8,
        "name": "greycard offline",
        "sources": {
            "gc-graticule": { "type": "geojson", "data": graticule(10.0) },
        },
        "layers": [
            {
                "id": "gc-ground",
                "type": "background",
                "paint": { "background-color": palette.ground },
            },
            {
                "id": "gc-graticule",
                "type": "line",
                "source": "gc-graticule",
                "paint": { "line-color": palette.graticule, "line-width": 1 },
            },
        ],
    });
    with_frames(&mut style, palette, &[]);
    style.to_string()
}

/// Adds the frames' source, holding `pins`, and its layers on top of
/// `style`'s, replacing any of theirs it already had.
pub fn with_frames(style: &mut Value, palette: &Palette, pins: &[Pin]) {
    if let Some(sources) = style.get_mut("sources").and_then(Value::as_object_mut) {
        sources.insert(
            FRAMES.to_string(),
            json!({
                "type": "geojson",
                "data": pins_geojson(pins),
                "cluster": true,
                "clusterRadius": 48,
                "clusterMaxZoom": 16,
                // How many of a cluster's frames are chosen, to ring it.
                "clusterProperties": { "sel": ["+", ["get", "sel"]] },
            }),
        );
    }
    if let Some(layers) = style.get_mut("layers").and_then(Value::as_array_mut) {
        layers.retain(|l| {
            !l.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| id == CLUSTERS || id == PINS)
        });
        // One value for a cluster or pin with a frame chosen, another
        // for the rest.
        let chosen =
            |yes: Value, no: Value| -> Value { json!(["case", [">", ["get", "sel"], 0], yes, no]) };
        layers.push(json!({
            "id": CLUSTERS,
            "type": "circle",
            "source": FRAMES,
            "filter": ["has", "point_count"],
            "paint": {
                "circle-color": chosen(json!(palette.chosen), json!(palette.pin)),
                "circle-radius": ["step", ["get", "point_count"], 13, 10, 16, 100, 19, 1000, 22],
                "circle-stroke-color": chosen(json!(palette.chosen_ring), json!(palette.pin_ink)),
                "circle-stroke-width": chosen(json!(2), json!(1.5)),
            },
        }));
        layers.push(json!({
            "id": PINS,
            "type": "circle",
            "source": FRAMES,
            "filter": ["!", ["has", "point_count"]],
            "paint": {
                "circle-color": chosen(json!(palette.chosen), json!(palette.pin)),
                "circle-radius": 6,
                "circle-stroke-color": chosen(json!(palette.chosen_ring), json!(palette.pin_ink)),
                "circle-stroke-width": chosen(json!(2), json!(1.5)),
            },
        }));
    }
}

/// The frames as the GeoJSON their source holds: one point a frame,
/// with its library id as the feature's id and in `id`, and `sel` one
/// for a frame chosen.
pub fn pins_geojson(pins: &[Pin]) -> Value {
    let features: Vec<Value> = pins
        .iter()
        .map(|p| {
            json!({
                "type": "Feature",
                "id": p.id,
                "geometry": { "type": "Point", "coordinates": [p.at.lon, p.at.lat] },
                "properties": { "id": p.id, "sel": u8::from(p.selected) },
            })
        })
        .collect();
    json!({ "type": "FeatureCollection", "features": features })
}

/// Lines of latitude and longitude every `step` degrees.
fn graticule(step: f64) -> Value {
    let mut lines = Vec::new();
    let mut lon = -180.0;
    while lon <= 180.0 {
        lines.push(json!([[lon, -85.0], [lon, 85.0]]));
        lon += step;
    }
    let mut lat = -80.0;
    while lat <= 80.0 {
        lines.push(json!([[-180.0, lat], [180.0, lat]]));
        lat += step;
    }
    json!({
        "type": "Feature",
        "properties": {},
        "geometry": { "type": "MultiLineString", "coordinates": lines },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Gps;

    #[test]
    fn pins_carry_their_ids_and_whether_they_are_chosen() {
        let at = Gps::new(47.6553, -122.3035, None).unwrap();
        let g = pins_geojson(&[
            Pin {
                id: 7,
                at,
                selected: true,
            },
            Pin {
                id: 9,
                at,
                selected: false,
            },
        ]);
        let f = &g["features"];
        assert_eq!(f[0]["id"], 7);
        assert_eq!(f[0]["properties"]["sel"], 1);
        assert_eq!(f[1]["properties"]["sel"], 0);
        // GeoJSON is longitude first.
        assert_eq!(f[0]["geometry"]["coordinates"][0], -122.3035);
    }

    #[test]
    fn the_offline_style_makes_no_request() {
        let style: Value = serde_json::from_str(&offline(&Palette::DARK)).unwrap();
        let text = style.to_string();
        assert!(!text.contains("http"), "{text}");
        assert!(style.get("glyphs").is_none() && style.get("sprite").is_none());
        let ids: Vec<&str> = style["layers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["gc-ground", "gc-graticule", CLUSTERS, PINS]);
        assert_eq!(
            style["layers"][3]["paint"]["circle-stroke-width"][3],
            json!(1.5)
        );
    }
}
