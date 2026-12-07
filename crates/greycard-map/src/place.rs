//! The place at a position, from the provider chosen: the names a frame's
//! metadata keeps for where it was taken (the place within the city,
//! the city, the state or province, the country), asked of a provider
//! whose terms let the answer be kept ([`Provider::names_places`]).
//!
//! One request a position, over https with the user's own key, straight
//! to the provider as its terms ask; the key is in no message, so a
//! failure can be shown and logged as it is.

use std::time::Duration;

use serde_json::Value;

use crate::Gps;
use crate::net::{encode_query, redact};
use crate::provider::{Auth, Provider};
use crate::secret::Secret;

/// A place's names, each empty where the provider has none there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    /// Within the city: a neighbourhood or a district.
    pub sublocation: String,
    pub city: String,
    /// The state, province or region.
    pub state: String,
    pub country: String,
}

impl Place {
    pub fn is_empty(&self) -> bool {
        self.sublocation.is_empty()
            && self.city.is_empty()
            && self.state.is_empty()
            && self.country.is_empty()
    }
}

/// What a lookup came back with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// The names there; empty in the middle of an ocean.
    Found(Place),
    /// It turned the key down (401 or 403).
    Refused,
    /// The key's allowance is spent, or the host asks to slow down (429).
    Limited,
    /// No answer worth reading: the network, or the provider, in words.
    Failed(String),
}

/// The place at `at`, asked of `provider` with `key`, its names in
/// `language` (ISO 639-1) where the provider has them. Blocks for up to
/// the timeout: call it off the window's thread, and only for a
/// provider the user agreed to.
pub fn place_at(provider: &Provider, key: &Secret, at: Gps, language: &str) -> Lookup {
    let (Some(url), Auth::Key { param }) = (provider.places_url(), provider.auth) else {
        return Lookup::Failed("this provider names no places".into());
    };
    lookup(&url, param, key, at, language)
}

/// [`place_at`] at `url`, the key as `param`. Plain http only to this
/// machine, which is where the tests' stand-in for a provider listens.
pub(crate) fn lookup(url: &str, param: &str, key: &Secret, at: Gps, language: &str) -> Lookup {
    let local = url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:");
    if !url.starts_with("https://") && !local {
        return Lookup::Failed("a key goes only over https".into());
    }
    let url = url
        .replace("{lon}", &format!("{:.6}", at.lon))
        .replace("{lat}", &format!("{:.6}", at.lat));
    let mut full = format!("{url}?{param}={}", encode_query(key.expose()));
    if !language.is_empty() {
        full.push_str("&language=");
        full.push_str(&encode_query(language));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = match agent.get(&full).call() {
        Ok(r) => r,
        // ureq's words can name the URL, and so the key on it.
        Err(e) => return Lookup::Failed(redact(&e.to_string())),
    };
    match response.status().as_u16() {
        200..=299 => {}
        401 | 403 => return Lookup::Refused,
        429 => return Lookup::Limited,
        code => return Lookup::Failed(format!("the provider answered {code}")),
    }
    let text = match response.body_mut().read_to_string() {
        Ok(t) => t,
        Err(e) => return Lookup::Failed(redact(&e.to_string())),
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(json) => Lookup::Found(read_place(&json)),
        Err(e) => Lookup::Failed(e.to_string()),
    }
}

/// Which of the provider's place types fills each field, the first it
/// has winning: a city is a municipality where there is one (Paris,
/// not its arrondissement), else the town or village it names.
const CITY: &[&str] = &["municipality", "locality", "place", "joint_municipality"];
const SUBLOCATION: &[&str] = &[
    "neighbourhood",
    "municipal_district",
    "joint_submunicipality",
];
const STATE: &[&str] = &["region"];
const COUNTRY: &[&str] = &["country"];

/// A reverse lookup's answer (a GeoJSON collection, a feature a place
/// type at the point, each with the larger places around it as its
/// context) as the names a frame keeps.
pub(crate) fn read_place(json: &Value) -> Place {
    // Every place type named, with its name: the features first, then
    // their contexts for the types no feature is.
    let mut named: Vec<(String, String)> = Vec::new();
    let features = json["features"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for f in features {
        let kind = f["place_type"][0].as_str().or_else(|| kind_of(&f["id"]));
        if let (Some(kind), Some(text)) = (kind, f["text"].as_str()) {
            named.push((kind.to_string(), text.trim().to_string()));
        }
    }
    for f in features {
        for c in f["context"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
            if let (Some(kind), Some(text)) = (kind_of(&c["id"]), c["text"].as_str())
                && !named.iter().any(|(k, _)| k == kind)
            {
                named.push((kind.to_string(), text.trim().to_string()));
            }
        }
    }
    let first = |kinds: &[&str]| {
        kinds
            .iter()
            .find_map(|k| named.iter().find(|(n, t)| n == k && !t.is_empty()))
            .map(|(_, t)| t.clone())
            .unwrap_or_default()
    };
    let city = first(CITY);
    let mut sublocation = first(SUBLOCATION);
    // A district named for its city says nothing the city doesn't.
    if sublocation == city {
        sublocation.clear();
    }
    Place {
        sublocation,
        city,
        state: first(STATE),
        country: first(COUNTRY),
    }
}

/// A place's type from its id, `municipality.46425`.
fn kind_of(id: &Value) -> Option<&str> {
    id.as_str()?.split_once('.').map(|(kind, _)| kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn feature(kind: &str, text: &str, context: Value) -> Value {
        json!({
            "type": "Feature",
            "id": format!("{kind}.1"),
            "place_type": [kind],
            "text": text,
            "context": context,
        })
    }

    #[test]
    fn a_point_in_a_city_names_its_district_city_region_and_country() {
        let answer = json!({
            "type": "FeatureCollection",
            "features": [
                feature("neighbourhood", "Gros-Caillou", json!([])),
                feature("municipal_district", "Paris 7e Arrondissement", json!([])),
                feature("municipality", "Paris", json!([])),
                feature("region", "Île-de-France", json!([])),
                feature("country", "France", json!([])),
            ],
        });
        assert_eq!(
            read_place(&answer),
            Place {
                sublocation: "Gros-Caillou".into(),
                city: "Paris".into(),
                state: "Île-de-France".into(),
                country: "France".into(),
            }
        );
    }

    #[test]
    fn what_no_feature_names_comes_from_a_context() {
        let answer = json!({
            "features": [feature("locality", "Hallstatt", json!([
                {"id": "region.7", "text": "Upper Austria"},
                {"id": "country.3", "text": "Austria"},
                {"id": "locality.9", "text": "not this one"},
            ]))],
        });
        assert_eq!(
            read_place(&answer),
            Place {
                sublocation: String::new(),
                city: "Hallstatt".into(),
                state: "Upper Austria".into(),
                country: "Austria".into(),
            }
        );
    }

    #[test]
    fn the_sea_names_nothing_and_a_district_named_for_its_city_is_left_out() {
        let sea = json!({"features": [feature("continental_marine", "North Sea", json!([]))]});
        assert!(read_place(&sea).is_empty());
        let same = json!({"features": [
            feature("municipal_district", "Reykjavík", json!([])),
            feature("municipality", "Reykjavík", json!([])),
        ]});
        assert_eq!(read_place(&same).sublocation, "");
        assert!(read_place(&json!({})).is_empty());
    }

    /// A provider on this machine for one request, answering `status`
    /// with `body`. Returns its URL template and what it was asked.
    fn provider(status: &'static str, body: String) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/geocoding/{{lon}},{{lat}}.json",
            listener.local_addr().unwrap().port()
        );
        let served = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap();
            let line = String::from_utf8_lossy(&buf[..n])
                .lines()
                .next()
                .unwrap_or("")
                .to_string();
            let _ = write!(
                s,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            line
        });
        (url, served)
    }

    fn key() -> Secret {
        Secret::new("k3y").unwrap()
    }

    const AT: Gps = Gps {
        lat: 48.858_37,
        lon: 2.294_481,
        alt: None,
    };

    #[test]
    fn a_lookup_asks_for_the_point_in_the_language_with_the_key() {
        let body = json!({"features": [feature("country", "France", json!([]))]}).to_string();
        let (url, served) = provider("200 OK", body);
        let found = lookup(&url, "key", &key(), AT, "fr");
        assert_eq!(
            found,
            Lookup::Found(Place {
                country: "France".into(),
                ..Place::default()
            })
        );
        let asked = served.join().unwrap();
        assert!(
            asked.starts_with("GET /geocoding/2.294481,48.858370.json?key=k3y&language=fr "),
            "{asked}"
        );
    }

    #[test]
    fn a_refused_key_and_a_spent_allowance_are_told_apart() {
        let (url, _) = provider("403 Forbidden", "{}".into());
        assert_eq!(lookup(&url, "key", &key(), AT, ""), Lookup::Refused);
        let (url, _) = provider("429 Too Many Requests", "{}".into());
        assert_eq!(lookup(&url, "key", &key(), AT, ""), Lookup::Limited);
    }

    #[test]
    fn only_maptiler_names_places() {
        assert!(Provider::maptiler().names_places());
        assert!(!Provider::free().names_places());
        assert!(!Provider::stadia().names_places());
    }

    #[test]
    fn a_key_never_goes_in_clear() {
        let plain = "http://example.com/geocoding/{lon},{lat}.json";
        assert!(matches!(
            lookup(plain, "key", &key(), AT, ""),
            Lookup::Failed(_)
        ));
    }
}
