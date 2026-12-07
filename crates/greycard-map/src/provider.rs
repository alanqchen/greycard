//! Where a map's tiles come from (§3.11): the providers, each as data
//! (its hosts, the views it draws, how a request is let through, what it
//! must say on the map, what its terms allow), and the style each view
//! of it is.
//!
//! Nothing here asks the network for anything. A style names its hosts'
//! URLs; whether a request to one goes out is [`crate::Net`]'s to say,
//! and it lets through only the hosts the user has agreed to.

use serde_json::{Value, json};

use crate::style::{Palette, base_layers, base_sources};

/// What the map shows under the frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum View {
    Street,
    Satellite,
    /// Satellite under Street's roads, borders and labels.
    Hybrid,
    /// The land's shape: contours and hill shading under the paths,
    /// peaks and huts, as a provider's outdoor map draws it.
    Terrain,
}

impl View {
    pub const ALL: [View; 4] = [View::Street, View::Satellite, View::Hybrid, View::Terrain];
}

/// The window's theme, which picks a street style to match it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Theme {
    Dark,
    Light,
}

impl Theme {
    pub fn palette(self) -> Palette {
        match self {
            Theme::Dark => Palette::DARK,
            Theme::Light => Palette::LIGHT,
        }
    }
}

/// How the host's requests are let through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Auth {
    /// Anyone may ask.
    None,
    /// The user's key, added to each request's query as `param` when it
    /// goes out, never kept in a style or a setting.
    Key { param: &'static str },
    /// The user's key, sent in a header: `name: prefix key`.
    Header {
        name: &'static str,
        prefix: &'static str,
    },
}

/// What a host's terms let the map keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CachePolicy {
    /// Tiles kept as long as the cache has room.
    Ambient,
    /// Kept only as long as the response's caching headers say.
    RespectHeaders,
}

/// A host's terms as read on `checked`, from `terms`: written in code so
/// the cache and a download obey them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub checked: &'static str,
    /// When the terms last changed in a way the user should agree to
    /// again, as of `checked`: moved by hand when a reading finds them
    /// changed, never by a reading that finds them the same.
    pub revised: &'static str,
    pub terms: &'static str,
    pub cache: CachePolicy,
    /// Whether a region may be fetched ahead, to use offline.
    pub offline_download: bool,
    /// Tiles a month, where the host states a limit.
    pub monthly_limit: Option<u64>,
}

/// A host a provider's tiles come from, its terms and the credit it
/// must be given on the map while its tiles are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub host: String,
    pub policy: Policy,
    pub credit: &'static str,
    /// The views whose tiles come from it.
    pub views: &'static [View],
}

/// Where a view's style comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Style {
    /// A MapLibre style document the host serves. The base and the
    /// frames are added once it has loaded.
    Url(String),
    /// A style built here, with the base and frames in it.
    Json(Value),
    /// A host's street style, loaded first, turned into a hybrid over
    /// `imagery` with [`hybrid`] once it has.
    HybridOf { street: String, imagery: Value },
}

/// A tile provider.
#[derive(Debug, Clone, PartialEq)]
pub struct Provider {
    /// Stable, for settings: "free", "custom", "local", and later the
    /// keyed ones' names.
    pub id: &'static str,
    /// As the consent card and Settings say it.
    pub name: String,
    pub hosts: Vec<Host>,
    /// The views it draws, in the order the map's switcher offers them:
    /// the one list a view is added to. Each has a style ([`Self::style`])
    /// and its tiles from one of `hosts` at least.
    pub views: &'static [View],
    pub auth: Auth,
    /// Where the user gets a key, for a provider that takes one.
    pub signup: Option<&'static str>,
    /// Whether another provider's layers (our offline base among them)
    /// may sit with its tiles.
    pub mix: bool,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Free,
    /// MapTiler's own styles, with the user's key.
    MapTiler,
    /// Stadia Maps' Alidade styles, with the user's key.
    Stadia,
    /// An XYZ template of raster tiles, or a style document's URL.
    Custom {
        url: String,
    },
    /// A `.pmtiles` archive of raster tiles on this machine.
    Local {
        path: String,
    },
}

const OPENFREEMAP: &str = "tiles.openfreemap.org";
const MAPTILER: &str = "api.maptiler.com";
const STADIA: &str = "tiles.stadiamaps.com";
const EOX: &str = "tiles.maps.eox.at";

/// EOX's Sentinel-2 cloudless mosaic of 2016: the one year under CC BY
/// 4.0 (the later ones bar commercial use of the public endpoint). About
/// 10 m a pixel, so drawn no deeper than zoom 14 and stretched past it.
const EOX_2016: &str =
    "https://tiles.maps.eox.at/wmts/1.0.0/s2cloudless_3857/default/g/{z}/{y}/{x}.jpg";

impl Provider {
    /// The keyless default: OpenFreeMap's streets and EOX's imagery.
    pub fn free() -> Provider {
        Provider {
            id: "free",
            name: "OpenFreeMap and EOX".into(),
            hosts: vec![
                Host {
                    host: OPENFREEMAP.into(),
                    policy: Policy {
                        checked: "2026-12-02",
                        revised: "2026-12-02",
                        terms: "https://openfreemap.org/tos/",
                        cache: CachePolicy::Ambient,
                        offline_download: true,
                        monthly_limit: None,
                    },
                    credit: "OpenFreeMap © OpenMapTiles Data from OpenStreetMap",
                    views: &[View::Street, View::Hybrid],
                },
                Host {
                    host: EOX.into(),
                    policy: Policy {
                        checked: "2026-12-07",
                        revised: "2026-12-02",
                        terms: "https://cloudless.eox.at/documentation/license",
                        cache: CachePolicy::Ambient,
                        offline_download: false,
                        monthly_limit: None,
                    },
                    credit: "Sentinel-2 cloudless by EOX IT Services GmbH \
                             (Contains modified Copernicus Sentinel data 2016)",
                    views: &[View::Satellite, View::Hybrid],
                },
            ],
            views: &[View::Street, View::Satellite, View::Hybrid],
            auth: Auth::None,
            signup: None,
            mix: true,
            kind: Kind::Free,
        }
    }

    /// MapTiler, with the user's key: streets, satellite and hybrid, its
    /// fonts and sprites from the same host.
    pub fn maptiler() -> Provider {
        Provider {
            id: "maptiler",
            name: "MapTiler".into(),
            hosts: vec![Host {
                host: MAPTILER.into(),
                policy: Policy {
                    checked: "2026-12-03",
                    revised: "2026-12-03",
                    terms: "https://www.maptiler.com/terms/",
                    cache: CachePolicy::RespectHeaders,
                    offline_download: false,
                    monthly_limit: None,
                },
                credit: "© MapTiler © OpenStreetMap contributors",
                views: &[View::Street, View::Satellite, View::Hybrid, View::Terrain],
            }],
            views: &[View::Street, View::Satellite, View::Hybrid, View::Terrain],
            auth: Auth::Key { param: "key" },
            signup: Some("https://cloud.maptiler.com/account/keys/"),
            mix: true,
            kind: Kind::MapTiler,
        }
    }

    /// Stadia Maps, with the user's key: Alidade Smooth for streets,
    /// Alidade Satellite, which has its labels on, as the hybrid, and
    /// Stamen Terrain. It has no imagery without labels.
    pub fn stadia() -> Provider {
        Provider {
            id: "stadia",
            name: "Stadia Maps".into(),
            hosts: vec![Host {
                host: STADIA.into(),
                policy: Policy {
                    checked: "2026-12-03",
                    revised: "2026-12-03",
                    terms: "https://stadiamaps.com/terms-of-service/",
                    cache: CachePolicy::RespectHeaders,
                    offline_download: false,
                    monthly_limit: None,
                },
                credit: "© Stadia Maps © OpenMapTiles © OpenStreetMap contributors",
                views: &[View::Street, View::Hybrid, View::Terrain],
            }],
            views: &[View::Street, View::Hybrid, View::Terrain],
            auth: Auth::Key { param: "api_key" },
            signup: Some("https://client.stadiamaps.com/signup/"),
            mix: true,
            kind: Kind::Stadia,
        }
    }

    /// The providers that take a key of the user's own, as Settings
    /// offers them.
    pub fn keyed() -> Vec<Provider> {
        vec![Provider::maptiler(), Provider::stadia()]
    }

    /// The provider kept in settings by its id; `None` for one this
    /// build doesn't know.
    pub fn by_id(id: &str) -> Option<Provider> {
        match id {
            "free" => Some(Provider::free()),
            "maptiler" => Some(Provider::maptiler()),
            "stadia" => Some(Provider::stadia()),
            _ => None,
        }
    }

    /// When its hosts' terms last changed: what an agreement to the
    /// provider is kept against, so a change asks the user again.
    pub fn terms_revised(&self) -> &'static str {
        self.hosts
            .iter()
            .map(|h| h.policy.revised)
            .max()
            .unwrap_or("")
    }

    /// The providers Settings offers, in its order.
    pub fn listed() -> Vec<Provider> {
        vec![Provider::free(), Provider::maptiler(), Provider::stadia()]
    }

    /// Whether it asks for a key of the user's.
    pub fn needs_key(&self) -> bool {
        !matches!(self.auth, Auth::None)
    }

    /// Whether the provider can name the place at a position (city,
    /// state, country) for a frame's metadata, and keep the answer: a
    /// reverse lookup whose terms let the result be stored (§844).
    pub fn names_places(&self) -> bool {
        self.places_url().is_some()
    }

    /// Where a reverse lookup goes, `{lon},{lat}` still to fill in and
    /// the key not yet on it.
    pub(crate) fn places_url(&self) -> Option<String> {
        match self.kind {
            Kind::MapTiler => Some(format!("https://{MAPTILER}/geocoding/{{lon}},{{lat}}.json")),
            _ => None,
        }
    }

    /// A small document the provider serves only with a good key, its
    /// key not yet on it: what [`crate::check_key`] asks for.
    pub fn check_url(&self) -> Option<String> {
        match self.kind {
            Kind::MapTiler => Some(format!("https://{MAPTILER}/maps/streets-v2/style.json")),
            Kind::Stadia => Some(format!("https://{STADIA}/styles/alidade_smooth.json")),
            _ => None,
        }
    }

    /// A small document the provider serves, with the key on it where it
    /// takes one: what [`crate::probe`] asks for to learn why its tiles
    /// fail. `None` for one with nothing to ask.
    pub fn probe_url(&self) -> Option<String> {
        match self.kind {
            Kind::Free => Some(format!("https://{OPENFREEMAP}/styles/positron")),
            _ => self.check_url(),
        }
    }

    /// Tiles from a URL the user gives: an XYZ template of raster tiles
    /// (`{z}`, `{x}`, `{y}`) or a MapLibre style document. `None` for a
    /// URL that is neither, or not http(s).
    pub fn custom(url: &str) -> Option<Provider> {
        let url = url.trim();
        let host = crate::net::host_of(url)?.to_string();
        Some(Provider {
            id: "custom",
            name: host.clone(),
            hosts: vec![Host {
                host,
                policy: Policy {
                    checked: "",
                    revised: "",
                    terms: "",
                    cache: CachePolicy::RespectHeaders,
                    offline_download: false,
                    monthly_limit: None,
                },
                credit: "",
                views: &[View::Street],
            }],
            // One set of tiles: nothing to choose between.
            views: &[View::Street],
            auth: Auth::None,
            signup: None,
            mix: true,
            kind: Kind::Custom { url: url.into() },
        })
    }

    /// Raster tiles from a `.pmtiles` archive at `path`: offline, and
    /// private, so it needs no consent.
    pub fn local(path: &str) -> Provider {
        Provider {
            id: "local",
            name: std::path::Path::new(path)
                .file_name()
                .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned()),
            hosts: Vec::new(),
            views: &[View::Street],
            auth: Auth::None,
            signup: None,
            mix: true,
            kind: Kind::Local { path: path.into() },
        }
    }

    /// Whether it draws `view`.
    pub fn draws(&self, view: View) -> bool {
        self.views.contains(&view)
    }

    /// The hosts `view` asks: what the user agrees to for it.
    pub fn hosts_for(&self, view: View) -> Vec<&str> {
        self.hosts
            .iter()
            .filter(|h| h.views.contains(&view))
            .map(|h| h.host.as_str())
            .collect()
    }

    /// The credits to show on the map while `view` is shown.
    pub fn credits(&self, view: View) -> Vec<&'static str> {
        self.hosts
            .iter()
            .filter(|h| h.views.contains(&view) && !h.credit.is_empty())
            .map(|h| h.credit)
            .collect()
    }

    /// The style `view` draws in `theme`, or `None` where the provider
    /// has no such view.
    pub fn style(&self, view: View, theme: Theme) -> Option<Style> {
        if !self.draws(view) {
            return None;
        }
        let palette = theme.palette();
        Some(match (&self.kind, view) {
            (Kind::Free, View::Street) => Style::Url(free_street(theme)),
            (Kind::Free, View::Satellite) => Style::Json(raster_style(
                &palette,
                "EOX Sentinel-2 cloudless 2016",
                json!({ "tiles": [EOX_2016], "maxzoom": 14 }),
            )),
            // Not in its views: refused above.
            (Kind::Free, View::Terrain) => return None,
            (Kind::Free, View::Hybrid) => Style::HybridOf {
                street: free_street(theme),
                imagery: json!({
                    "type": "raster",
                    "tiles": [EOX_2016],
                    "tileSize": 256,
                    "maxzoom": 14,
                }),
            },
            (Kind::MapTiler, _) => {
                let name = match (view, theme) {
                    (View::Street, Theme::Dark) => "streets-v2-dark",
                    (View::Street, Theme::Light) => "streets-v2",
                    (View::Satellite, _) => "satellite",
                    (View::Hybrid, _) => "hybrid",
                    (View::Terrain, _) => "outdoor-v4",
                };
                Style::Url(format!("https://{MAPTILER}/maps/{name}/style.json"))
            }
            (Kind::Stadia, _) => {
                let name = match (view, theme) {
                    (View::Street, Theme::Dark) => "alidade_smooth_dark",
                    (View::Street, Theme::Light) => "alidade_smooth",
                    (View::Terrain, _) => "stamen_terrain",
                    (View::Hybrid | View::Satellite, _) => "alidade_satellite",
                };
                Style::Url(format!("https://{STADIA}/styles/{name}.json"))
            }
            (Kind::Custom { url }, _) if is_template(url) => Style::Json(raster_style(
                &palette,
                &self.name,
                json!({ "tiles": [url] }),
            )),
            (Kind::Custom { url }, _) => Style::Url(url.clone()),
            (Kind::Local { path }, _) => Style::Json(raster_style(
                &palette,
                &self.name,
                json!({ "url": format!("pmtiles://file://{path}") }),
            )),
        })
    }
}

/// OpenFreeMap's style matching the window: Dark with the dark theme,
/// Positron with the light.
fn free_street(theme: Theme) -> String {
    let name = match theme {
        Theme::Dark => "dark",
        Theme::Light => "positron",
    };
    format!("https://{OPENFREEMAP}/styles/{name}")
}

fn is_template(url: &str) -> bool {
    url.contains("{z}") && url.contains("{x}") && url.contains("{y}")
}

/// A style of one raster source (`source`'s `tiles` or `url`) over the
/// base, the frames added after.
fn raster_style(palette: &Palette, name: &str, source: Value) -> Value {
    let mut raster = json!({ "type": "raster", "tileSize": 256 });
    if let (Some(r), Some(s)) = (raster.as_object_mut(), source.as_object()) {
        r.extend(s.clone());
    }
    let mut sources = base_sources();
    sources.insert("gc-imagery".into(), raster);
    let mut layers = base_layers(palette);
    layers.push(json!({ "id": "gc-imagery", "type": "raster", "source": "gc-imagery" }));
    let mut style = json!({
        "version": 8,
        "name": name,
        "sources": sources,
        "layers": layers,
    });
    crate::style::with_frames(&mut style, palette, &[]);
    style
}

/// The layers of a street style a hybrid keeps over imagery: roads,
/// railways, borders, water lines and every label. Fills (land use,
/// water, buildings, parks) would hide the imagery, and a road's casing
/// doubles its line; paths and piers are clutter at a photo's scale.
fn kept_in_hybrid(layer: &Value) -> bool {
    let kind = layer.get("type").and_then(Value::as_str).unwrap_or("");
    let id = layer.get("id").and_then(Value::as_str).unwrap_or("");
    let source_layer = layer
        .get("source-layer")
        .and_then(Value::as_str)
        .unwrap_or("");
    match kind {
        "symbol" => true,
        "line" => {
            !matches!(source_layer, "landcover" | "landuse" | "park" | "building")
                && !["building", "casing", "path", "pier", "aeroway"]
                    .iter()
                    .any(|w| id.contains(w))
        }
        _ => false,
    }
}

/// `street` (a loaded street style) turned into a hybrid: `imagery` (a
/// raster source) at the bottom, then the street's lines and labels,
/// restyled to read over imagery, then the frames.
pub fn hybrid(street: &Value, imagery: Value, palette: &Palette) -> Value {
    let mut style = street.clone();
    let mut sources = style
        .get("sources")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    sources.insert("gc-imagery".into(), imagery);
    let mut layers = vec![json!({ "id": "gc-imagery", "type": "raster", "source": "gc-imagery" })];
    for layer in style
        .get("layers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|l| kept_in_hybrid(l))
    {
        layers.push(over_imagery(layer.clone()));
    }
    style["sources"] = Value::Object(sources);
    style["layers"] = Value::Array(layers);
    crate::style::with_frames(&mut style, palette, &[]);
    style
}

/// A street layer made legible over imagery: light lines (minor roads
/// lighter still), labels white with a dark halo.
fn over_imagery(mut layer: Value) -> Value {
    let id = layer
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let kind = layer
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let paint = layer
        .as_object_mut()
        .map(|l| l.entry("paint").or_insert_with(|| json!({})));
    let Some(Value::Object(paint)) = paint else {
        return layer;
    };
    match kind.as_str() {
        "symbol" => {
            paint.insert("text-color".into(), json!("#ffffff"));
            paint.insert("text-halo-color".into(), json!("rgba(0,0,0,0.75)"));
            paint.insert("text-halo-width".into(), json!(1.5));
        }
        "line" => {
            let minor = id.contains("minor") || id.contains("service");
            let color = if minor {
                "rgba(255,255,255,0.2)"
            } else {
                "rgba(255,255,255,0.45)"
            };
            paint.insert("line-color".into(), json!(color));
        }
        _ => {}
    }
    layer
}

/// `style` (a host's, as loaded) with the frames over its layers. The
/// base is not added under it: the host draws its own land, and the
/// base's 1:110m coast would show through theirs where the two differ.
/// `mix` is whether another's layers may sit with the host's at all;
/// the frames are ours and not a map, so they always do.
pub fn with_ours(style: &Value, palette: &Palette, mix: bool) -> Value {
    let _ = mix;
    let mut style = style.clone();
    crate::style::with_frames(&mut style, palette, &[]);
    style
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{CLUSTERS, COUNTS, PINS};

    fn ids(style: &Value) -> Vec<String> {
        style["layers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["id"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn the_free_provider_draws_every_view_from_two_hosts() {
        let free = Provider::free();
        assert!(
            [View::Street, View::Satellite, View::Hybrid]
                .iter()
                .all(|&v| free.draws(v))
        );
        assert!(!free.draws(View::Terrain), "OpenFreeMap has no outdoor map");
        assert_eq!(free.hosts_for(View::Street), [OPENFREEMAP]);
        assert_eq!(free.hosts_for(View::Satellite), [EOX]);
        assert_eq!(free.hosts_for(View::Hybrid), [OPENFREEMAP, EOX]);
        assert_eq!(
            free.style(View::Street, Theme::Dark),
            Some(Style::Url(
                "https://tiles.openfreemap.org/styles/dark".into()
            ))
        );
        assert_eq!(
            free.style(View::Street, Theme::Light),
            Some(Style::Url(
                "https://tiles.openfreemap.org/styles/positron".into()
            ))
        );
        let Some(Style::Json(sat)) = free.style(View::Satellite, Theme::Dark) else {
            panic!("satellite is built here");
        };
        // Only the 2016 mosaic: the later ones are not for commercial use.
        let tiles = sat["sources"]["gc-imagery"]["tiles"][0].as_str().unwrap();
        assert!(tiles.contains("s2cloudless_3857"), "{tiles}");
        assert_eq!(ids(&sat).last().unwrap(), PINS);
        assert!(free.credits(View::Satellite)[0].contains("2016"));
    }

    #[test]
    fn a_custom_url_is_a_template_or_a_style() {
        let xyz = Provider::custom(" https://tile.example.org/{z}/{x}/{y}.png ").unwrap();
        assert_eq!(xyz.hosts_for(View::Street), ["tile.example.org"]);
        assert!(!xyz.draws(View::Hybrid));
        let Some(Style::Json(s)) = xyz.style(View::Street, Theme::Dark) else {
            panic!("a template is built into a style");
        };
        assert_eq!(
            s["sources"]["gc-imagery"]["tiles"][0],
            "https://tile.example.org/{z}/{x}/{y}.png"
        );
        let style = Provider::custom("https://example.org/style.json").unwrap();
        assert_eq!(
            style.style(View::Street, Theme::Dark),
            Some(Style::Url("https://example.org/style.json".into()))
        );
        assert_eq!(Provider::custom("file:///etc/passwd"), None);
        assert_eq!(Provider::custom("tiles"), None);
    }

    #[test]
    fn a_local_file_asks_no_host() {
        let local = Provider::local("/maps/world.pmtiles");
        assert_eq!(local.name, "world.pmtiles");
        assert!(local.hosts_for(View::Street).is_empty());
        assert_eq!(local.views, [View::Street], "one map: nothing to choose");
        let Some(Style::Json(s)) = local.style(View::Street, Theme::Dark) else {
            panic!("a local file is built into a style");
        };
        assert_eq!(
            s["sources"]["gc-imagery"]["url"],
            "pmtiles://file:///maps/world.pmtiles"
        );
    }

    #[test]
    fn a_hybrid_keeps_the_streets_lines_and_labels_over_the_imagery() {
        let street = json!({
            "version": 8,
            "sources": { "openmaptiles": { "type": "vector", "url": "https://x/t.json" } },
            "glyphs": "https://x/{fontstack}/{range}.pbf",
            "layers": [
                { "id": "background", "type": "background" },
                { "id": "water", "type": "fill", "source": "openmaptiles", "source-layer": "water" },
                { "id": "landuse-line", "type": "line", "source": "openmaptiles", "source-layer": "landuse" },
                { "id": "road_casing", "type": "line", "source": "openmaptiles", "source-layer": "transportation" },
                { "id": "road", "type": "line", "source": "openmaptiles", "source-layer": "transportation",
                  "paint": { "line-color": "#333" } },
                { "id": "road_minor", "type": "line", "source": "openmaptiles", "source-layer": "transportation" },
                { "id": "building-3d", "type": "fill-extrusion", "source": "openmaptiles" },
                { "id": "place", "type": "symbol", "source": "openmaptiles", "source-layer": "place" },
            ],
        });
        let h = hybrid(
            &street,
            json!({ "type": "raster", "tiles": [EOX_2016] }),
            &Palette::DARK,
        );
        assert_eq!(
            ids(&h),
            [
                "gc-imagery",
                "road",
                "road_minor",
                "place",
                CLUSTERS,
                COUNTS,
                PINS
            ],
            "fills and casings are gone"
        );
        assert_eq!(
            h["layers"][1]["paint"]["line-color"],
            "rgba(255,255,255,0.45)"
        );
        assert_eq!(
            h["layers"][2]["paint"]["line-color"],
            "rgba(255,255,255,0.2)"
        );
        assert_eq!(h["layers"][3]["paint"]["text-color"], "#ffffff");
        // What the street needs to draw its labels stays.
        assert!(h["glyphs"].is_string());
        assert!(h["sources"]["openmaptiles"].is_object());
    }

    #[test]
    fn only_the_frames_go_over_a_hosts_style() {
        let host = json!({
            "version": 8,
            "sources": {},
            "layers": [
                { "id": "background", "type": "background" },
                { "id": "water", "type": "fill", "source": "x" },
            ],
        });
        let ours = with_ours(&host, &Palette::DARK, true);
        assert_eq!(ids(&ours), ["background", "water", CLUSTERS, COUNTS, PINS]);
        assert!(ours["sources"]["gc-land"].is_null());
    }

    #[test]
    fn terrain_is_maptilers_outdoor_and_stadias_stamen_terrain() {
        let style = |p: Provider| match p.style(View::Terrain, Theme::Dark) {
            Some(Style::Url(u)) => u,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            style(Provider::maptiler()),
            format!("https://{MAPTILER}/maps/outdoor-v4/style.json")
        );
        assert_eq!(
            style(Provider::stadia()),
            format!("https://{STADIA}/styles/stamen_terrain.json")
        );
        assert_eq!(Provider::maptiler().hosts_for(View::Terrain), [MAPTILER]);
        assert_eq!(Provider::stadia().hosts_for(View::Terrain), [STADIA]);
        let xyz = Provider::custom("https://tile.example.org/{z}/{x}/{y}.png").unwrap();
        assert!(!xyz.draws(View::Terrain));
    }

    /// A provider's views are the one list: each has a style in either
    /// theme, its tiles from a host of the provider's, and every host
    /// serves one of them; a view it lists not, it draws not.
    #[test]
    fn every_view_a_provider_lists_has_a_style_and_a_host() {
        let providers = [
            Provider::free(),
            Provider::maptiler(),
            Provider::stadia(),
            Provider::custom("https://tile.example.org/{z}/{x}/{y}.png").unwrap(),
            Provider::custom("https://example.org/style.json").unwrap(),
            Provider::local("/maps/here.pmtiles"),
        ];
        for p in &providers {
            assert!(!p.views.is_empty(), "{}", p.id);
            for &v in View::ALL.iter() {
                let listed = p.views.contains(&v);
                for theme in [Theme::Dark, Theme::Light] {
                    assert_eq!(p.style(v, theme).is_some(), listed, "{} {v:?}", p.id);
                }
                if listed && !p.hosts.is_empty() {
                    assert!(!p.hosts_for(v).is_empty(), "{} {v:?} has no host", p.id);
                }
            }
            for h in &p.hosts {
                assert!(
                    h.views.iter().all(|v| p.views.contains(v)),
                    "{} {}",
                    p.id,
                    h.host
                );
                assert!(!h.views.is_empty(), "{} {}", p.id, h.host);
            }
        }
        let ids = |p: &Provider| p.views.to_vec();
        assert_eq!(
            ids(&Provider::maptiler()),
            [View::Street, View::Satellite, View::Hybrid, View::Terrain]
        );
        assert_eq!(
            ids(&Provider::stadia()),
            [View::Street, View::Hybrid, View::Terrain]
        );
        assert_eq!(
            ids(&Provider::free()),
            [View::Street, View::Satellite, View::Hybrid]
        );
    }
}
