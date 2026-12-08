//! The style a map draws, as MapLibre style JSON.
//!
//! Every view ends with the frames: a clustered GeoJSON source
//! ([`FRAMES`]) and the layers that draw its clusters and pins. Under
//! them is a provider's basemap, over our base where the provider allows
//! it, or, offline and before the user has agreed to one, the base
//! alone ([`offline`]): the ground, Natural Earth's land (1:110m, public
//! domain) and a graticule, built into the binary, so the map works with
//! no network and makes no request.

use serde_json::{Map, Value, json};

use crate::Pin;

/// The frames' source.
pub const FRAMES: &str = "gc-frames";
/// The layer that draws a cluster's disc, and the one that draws a
/// lone frame's pin: what a click is tested against.
pub const CLUSTERS: &str = "gc-clusters";
pub const PINS: &str = "gc-pins";
/// The layer that writes a cluster's count on its disc.
pub const COUNTS: &str = "gc-counts";

/// The colours of the map's own layers.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub ground: &'static str,
    pub land: &'static str,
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
        land: "#23282d",
        graticule: "#2c3238",
        pin: "#ececec",
        pin_ink: "#121212",
        chosen: "#5b8def",
        chosen_ring: "#ffffff",
    };
    /// The light theme's.
    pub const LIGHT: Palette = Palette {
        ground: "#e3e7ea",
        land: "#f7f8f9",
        graticule: "#d4d8dc",
        pin: "#2a2a2a",
        pin_ink: "#ffffff",
        chosen: "#2f6fe0",
        chosen_ring: "#ffffff",
    };
}

/// Natural Earth's land at 1:110m, coordinates rounded to 0.01°.
const LAND: &str = include_str!("../assets/land-110m.geojson");

/// The base's sources: the land and the graticule.
pub fn base_sources() -> Map<String, Value> {
    let land: Value = serde_json::from_str(LAND).expect("the land is GeoJSON");
    let mut sources = Map::new();
    sources.insert("gc-land".into(), json!({ "type": "geojson", "data": land }));
    sources.insert(
        "gc-graticule".into(),
        json!({ "type": "geojson", "data": graticule(10.0) }),
    );
    sources
}

/// The base's layers, bottom first: the ground, the land, the
/// graticule.
pub fn base_layers(palette: &Palette) -> Vec<Value> {
    vec![
        json!({
            "id": "gc-ground",
            "type": "background",
            "paint": { "background-color": palette.ground },
        }),
        json!({
            "id": "gc-land",
            "type": "fill",
            "source": "gc-land",
            "paint": { "fill-color": palette.land, "fill-antialias": true },
        }),
        json!({
            "id": "gc-graticule",
            "type": "line",
            "source": "gc-graticule",
            "paint": { "line-color": palette.graticule, "line-width": 1 },
        }),
    ]
}

/// The style with no basemap: the base and the frames.
pub fn offline(palette: &Palette) -> String {
    let mut style = json!({
        "version": 8,
        "name": "greycard offline",
        "sources": base_sources(),
        "layers": base_layers(palette),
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
                // How many of a cluster's frames are chosen, to ring it,
                // and how many are drawn in full, to fade one of none.
                "clusterProperties": {
                    "sel": ["+", ["get", "sel"]],
                    "full": ["+", ["-", 1, ["get", "fade"]]],
                },
            }),
        );
    }
    if let Some(layers) = style.get_mut("layers").and_then(Value::as_array_mut) {
        layers.retain(|l| {
            !l.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| id == CLUSTERS || id == PINS || id == COUNTS)
        });
        let font = count_font(layers);
        // One value for a cluster or pin with a frame chosen, another
        // for the rest.
        let chosen =
            |yes: Value, no: Value| -> Value { json!(["case", [">", ["get", "sel"], 0], yes, no]) };
        // A pin drawn faded, or a cluster of nothing but faded pins, is
        // drawn at under half strength.
        const FADED: f64 = 0.4;
        let cluster_opacity = json!(["case", [">", ["get", "full"], 0], 1, FADED]);
        let pin_opacity = json!(["case", ["==", ["get", "fade"], 1], FADED, 1]);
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
                "circle-opacity": cluster_opacity.clone(),
                "circle-stroke-opacity": cluster_opacity.clone(),
            },
        }));
        // The count on the disc: in the font the style's own labels use,
        // which its glyph host has; with none, the system's, which a style
        // with no glyph host is drawn from.
        layers.push(json!({
            "id": COUNTS,
            "type": "symbol",
            "source": FRAMES,
            "filter": ["has", "point_count"],
            "layout": {
                "text-field": ["get", "point_count_abbreviated"],
                "text-font": font,
                "text-size": 11,
                "text-allow-overlap": true,
                "text-ignore-placement": true,
            },
            "paint": {
                "text-color": chosen(json!(palette.chosen_ring), json!(palette.pin_ink)),
                "text-opacity": cluster_opacity,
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
                "circle-opacity": pin_opacity.clone(),
                "circle-stroke-opacity": pin_opacity,
            },
        }));
    }
}

/// The font stack a cluster's count is written in: the first one a layer
/// of the style names as a list, the font its glyph host serves; else a
/// common sans, which the system's fonts stand in for.
fn count_font(layers: &[Value]) -> Value {
    layers
        .iter()
        .filter_map(|l| l.get("layout")?.get("text-font"))
        // A list of names, not an expression (`["get", ..]`, `["step", ..]`).
        .find(|f| {
            const OPERATORS: [&str; 8] = [
                "get",
                "literal",
                "case",
                "match",
                "coalesce",
                "step",
                "interpolate",
                "concat",
            ];
            f.as_array().is_some_and(|a| {
                !a.is_empty()
                    && a.iter().all(Value::is_string)
                    && !a[0].as_str().is_some_and(|w| OPERATORS.contains(&w))
            })
        })
        .cloned()
        .unwrap_or_else(|| json!(["Noto Sans Regular"]))
}

/// The frames as the GeoJSON their source holds: one point a frame,
/// with its library id as the feature's id and in `id`, `sel` one for a
/// frame chosen and `fade` one for a frame drawn faded.
pub fn pins_geojson(pins: &[Pin]) -> Value {
    let features: Vec<Value> = pins
        .iter()
        .map(|p| {
            json!({
                "type": "Feature",
                "id": p.id,
                "geometry": { "type": "Point", "coordinates": [p.at.lon, p.at.lat] },
                "properties": {
                    "id": p.id,
                    "sel": u8::from(p.selected),
                    "fade": u8::from(p.faded),
                },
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
                faded: false,
            },
            Pin {
                id: 9,
                at,
                selected: false,
                faded: true,
            },
        ]);
        let f = &g["features"];
        assert_eq!(f[0]["id"], 7);
        assert_eq!(f[0]["properties"]["sel"], 1);
        assert_eq!(f[1]["properties"]["sel"], 0);
        assert_eq!(f[0]["properties"]["fade"], 0);
        assert_eq!(f[1]["properties"]["fade"], 1);
        // GeoJSON is longitude first.
        assert_eq!(f[0]["geometry"]["coordinates"][0], -122.3035);
    }

    #[test]
    fn a_cluster_wears_its_count_in_the_style_s_own_font() {
        let mut host = json!({
            "version": 8,
            "glyphs": "https://example.org/fonts/{fontstack}/{range}.pbf",
            "sources": {},
            "layers": [
                { "id": "a", "type": "symbol", "layout": { "text-font": ["get", "f"] } },
                { "id": "b", "type": "symbol", "layout": { "text-font": ["Noto Sans Bold"] } },
            ],
        });
        with_frames(&mut host, &Palette::DARK, &[]);
        let counts = host["layers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["id"] == COUNTS)
            .unwrap();
        assert_eq!(counts["layout"]["text-font"], json!(["Noto Sans Bold"]));
        let offline: Value = serde_json::from_str(&offline(&Palette::DARK)).unwrap();
        let ids: Vec<&str> = offline["layers"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|l| l["id"].as_str())
            .collect();
        // Over the disc it counts, under the lone pins.
        let at = |id| ids.iter().position(|&i| i == id).unwrap();
        assert!(
            at(CLUSTERS) < at(COUNTS) && at(COUNTS) < at(PINS),
            "{ids:?}"
        );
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
        assert_eq!(
            ids,
            [
                "gc-ground",
                "gc-land",
                "gc-graticule",
                CLUSTERS,
                COUNTS,
                PINS
            ]
        );
        assert!(style["sources"]["gc-land"]["data"]["features"][0].is_object());
        assert_eq!(
            style["layers"][5]["paint"]["circle-stroke-width"][3],
            json!(1.5)
        );
    }
}
