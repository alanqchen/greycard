//! LOCATION's Fill in from position (§837): the chosen frames' place
//! names (the place within the city, the city, the state or province,
//! the country) looked up from their positions at the provider chosen,
//! where it is one that names places and lets the names be kept
//! ([`Provider::names_places`]).
//!
//! Only the fields a frame has empty are filled: what was typed, or
//! came with the file, stays. A lookup is asked for once a place:
//! positions within about ten metres share an answer, kept in a small
//! file in the cache folder, with the provider's credit in it as its
//! terms ask of a database built from its answers. The frames are
//! written together, as one undo step, once every answer is in.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;

use greycard_edit::meta::{Change, Preset};
use greycard_map::{Gps, Lookup, Place, Provider, Secret};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;

use super::{LIVE, known_position};
use crate::panel::browser::chosen_frames;
use crate::{App, Shared, State, tr};

/// The answers kept, by [`cell`].
#[derive(Default, Serialize, Deserialize)]
struct Kept {
    /// Whose answers these are, as the provider's terms ask.
    attribution: String,
    places: BTreeMap<String, Names>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Names {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    sublocation: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    city: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    state: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    country: String,
}

impl From<Place> for Names {
    fn from(p: Place) -> Self {
        Names {
            sublocation: p.sublocation,
            city: p.city,
            state: p.state,
            country: p.country,
        }
    }
}

/// The credit a store of MapTiler's answers carries.
const CREDIT: &str = "© MapTiler © OpenStreetMap contributors";

thread_local! {
    /// The answers kept, read from the file the first time they are
    /// wanted.
    static CACHE: RefCell<Option<Kept>> = const { RefCell::new(None) };
    /// A fill is out.
    static OUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The file the answers are kept in: the cache folder's `greycard`,
/// beside the map's tiles; none in a test.
fn file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(dirs::cache_dir)
        .map(|c| c.join("greycard").join("map-places.json"))
}

fn with_cache<R>(f: impl FnOnce(&mut Kept) -> R) -> R {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let kept = c.get_or_insert_with(|| {
            file()
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        });
        f(kept)
    })
}

fn save_cache() {
    let Some(path) = file() else {
        return;
    };
    let json = with_cache(|k| {
        k.attribution = CREDIT.to_string();
        serde_json::to_vec_pretty(k)
    });
    let written = json.map_err(|e| e.to_string()).and_then(|j| {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, j).map_err(|e| e.to_string())
    });
    if let Err(e) = written {
        tracing::warn!("map: places kept: {e}");
    }
}

/// The answer a position shares with those about ten metres round it,
/// in `language`.
fn cell(at: Gps, language: &str) -> String {
    format!("{language}|{:.4},{:.4}", at.lat, at.lon)
}

/// The language the names are asked in: the window's, as ISO 639-1.
fn language() -> String {
    let tag = crate::i18n::selected();
    tag.split(['_', '-']).next().unwrap_or("").to_string()
}

/// The provider to ask and the key to ask with, when the maps are
/// online at a provider that names places and its key is kept.
fn asker() -> Option<(Provider, Secret)> {
    LIVE.with(|l| {
        let l = l.borrow();
        if !l.net.online() || !l.provider.names_places() {
            return None;
        }
        let key = l.keys.get_for_check(l.provider.id)?;
        Some((l.provider.clone(), key))
    })
}

/// Whether the provider chosen can fill places in: what LOCATION's
/// button and its words go by.
pub(super) fn show_ready(app: &App) {
    let on = LIVE.with(|l| {
        let l = l.borrow();
        l.net.online() && l.provider.names_places()
    });
    app.set_map_places_on(on);
}

/// A chosen frame to fill: its cell, where it was taken and which of
/// its fields are empty.
struct Wanted {
    cell: usize,
    at: Gps,
    empty: [bool; 4],
}

fn wanted_of(st: &State) -> Vec<Wanted> {
    chosen_frames(st)
        .into_iter()
        .filter_map(|c| {
            let at = known_position(st, c)?;
            let meta = &st.sidecars.get(st.cells.get(c)?.file)?.meta;
            let empty = [
                meta.sublocation.trim().is_empty(),
                meta.city.trim().is_empty(),
                meta.state.trim().is_empty(),
                meta.country.trim().is_empty(),
            ];
            empty
                .iter()
                .any(|&e| e)
                .then_some(Wanted { cell: c, at, empty })
        })
        .collect()
}

/// The fields a frame has empty, filled from `names`; None when that
/// fills nothing.
fn filling(empty: [bool; 4], names: &Names) -> Option<Preset> {
    let pick = |on: bool, v: &str| (on && !v.is_empty()).then(|| v.to_string());
    let p = Preset {
        sublocation: pick(empty[0], &names.sublocation),
        city: pick(empty[1], &names.city),
        state: pick(empty[2], &names.state),
        country: pick(empty[3], &names.country),
        ..Preset::default()
    };
    (p.sublocation.is_some() || p.city.is_some() || p.state.is_some() || p.country.is_some())
        .then_some(p)
}

/// LOCATION's Fill in from position: the chosen frames' empty place
/// fields looked up and filled.
pub(super) fn fill(state: &Rc<Shared>, app: &App) {
    if OUT.with(std::cell::Cell::get) {
        return;
    }
    let Some((provider, key)) = asker() else {
        return;
    };
    // Every chosen frame's sidecar in hand, so its fields are its own
    // and not a row's stand-in.
    {
        let mut st = state.borrow_mut();
        let cells = chosen_frames(&st);
        crate::rows::writable_frames(&mut st, app, &cells);
    }
    let language = language();
    let wanted = wanted_of(&state.borrow());
    if wanted.is_empty() {
        // LOCATION: Fill in from position found every field filled already
        app.set_status(tr!("Every place field is filled in already").into());
        return;
    }
    let mut ask: Vec<(String, Gps)> = wanted
        .iter()
        .map(|w| (cell(w.at, &language), w.at))
        .filter(|(k, _)| !with_cache(|c| c.places.contains_key(k)))
        .collect();
    ask.sort_by(|a, b| a.0.cmp(&b.0));
    ask.dedup_by(|a, b| a.0 == b.0);
    if ask.is_empty() {
        apply(state, app, &wanted, &language, None);
        return;
    }
    OUT.with(|o| o.set(true));
    app.set_map_places_busy(true);
    app.set_status(
        // LOCATION: the place names being asked of the provider, for {n} places
        tr!("Looking up {n} place..." | "Looking up {n} places..." % ask.len()).into(),
    );
    let app_weak = app.as_weak();
    std::thread::spawn(move || {
        let mut found = Vec::new();
        let mut stopped = None;
        for (k, at) in ask {
            match greycard_map::place_at(&provider, &key, at, &language) {
                Lookup::Found(p) => found.push((k, Names::from(p))),
                other => {
                    stopped = Some(other);
                    break;
                }
            }
        }
        let _ = app_weak.upgrade_in_event_loop(move |app| {
            OUT.with(|o| o.set(false));
            app.set_map_places_busy(false);
            if !found.is_empty() {
                with_cache(|c| c.places.extend(found));
                save_cache();
            }
            if let Some(state) = LIVE.with(|l| l.borrow().state.upgrade()) {
                let wanted = wanted_of(&state.borrow());
                apply(&state, &app, &wanted, &language, stopped);
            }
        });
    });
}

/// The answers kept written into `wanted`'s empty fields, as one undo
/// step, and the status line told what came of it.
fn apply(
    state: &Rc<Shared>,
    app: &App,
    wanted: &[Wanted],
    language: &str,
    stopped: Option<Lookup>,
) {
    // Frames that fill alike written together.
    let mut alike: HashMap<[Option<String>; 4], (Preset, Vec<usize>)> = HashMap::new();
    for w in wanted {
        let names = with_cache(|c| c.places.get(&cell(w.at, language)).cloned());
        if let Some(p) = names.and_then(|n| filling(w.empty, &n)) {
            let k = [
                p.sublocation.clone(),
                p.city.clone(),
                p.state.clone(),
                p.country.clone(),
            ];
            alike
                .entry(k)
                .or_insert_with(|| (p, Vec::new()))
                .1
                .push(w.cell);
        }
    }
    let filled: usize = alike.values().map(|(_, cells)| cells.len()).sum();
    if filled > 0 {
        let mut st = state.borrow_mut();
        let mark = st.culling.tags.undo_len();
        for (preset, cells) in alike.into_values() {
            crate::panel::browser::set_meta(&mut st, app, &cells, Change::Preset(Box::new(preset)));
        }
        st.culling.tags.join_since(mark);
        crate::panel::words::show_frame_words(&st, app);
    }
    let said = match stopped {
        // LOCATION: the provider turned the key down for a place lookup
        Some(Lookup::Refused) => tr!("The map provider didn't accept the API key"),
        // LOCATION: the key's monthly allowance is spent, or the provider asks to slow down
        Some(Lookup::Limited) => tr!("The map provider's limit is reached: try again later"),
        // LOCATION: a place lookup got no answer; {why} says why
        Some(Lookup::Failed(why)) => tr!("Place names could not be looked up: {why}", why = why),
        _ if filled == 0 => {
            // LOCATION: the provider has no place names at these positions
            tr!("No place names found for these positions")
        }
        _ => {
            // LOCATION: place names written into {n} photos' empty fields
            tr!("Filled in the place for {n} photo" | "Filled in the place for {n} photos" % filled)
        }
    };
    app.set_status(said.into());
}

pub(super) fn install(app: &App, state: &Rc<Shared>) {
    let (state, app_weak) = (state.clone(), app.as_weak());
    app.on_map_places_asked(move || {
        if let Some(app) = app_weak.upgrade() {
            fill(&state, &app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::browser::show_set;
    use crate::testing::{folder, state_for, window};
    use greycard_edit::meta::Position;

    /// Three frames placed, two of them somewhere the cache knows and
    /// one where it doesn't; the first has its city typed already.
    #[test]
    fn a_fill_writes_only_empty_fields_as_one_undo_step() {
        let app = window(3);
        let (state, _worker) = state_for(&app, folder(3));
        app.invoke_select(0);
        let here = Gps::new(48.8584, 2.2945, None).unwrap();
        let away = Gps::new(-33.8568, 151.2153, None).unwrap();
        {
            let mut st = state.borrow_mut();
            st.sidecars[0].meta.position = Position::Set(here);
            st.sidecars[0].meta.city = "Typed".into();
            st.sidecars[1].meta.position = Position::Set(here);
            st.sidecars[2].meta.position = Position::Set(away);
            st.views.picked = vec![0, 1, 2];
            show_set(&mut st, &app);
        }
        with_cache(|c| {
            c.places.insert(
                cell(here, "en"),
                Names {
                    sublocation: "Gros-Caillou".into(),
                    city: "Paris".into(),
                    state: "Île-de-France".into(),
                    country: "France".into(),
                },
            )
        });
        let before = state.borrow().culling.tags.undo_len();
        let wanted = wanted_of(&state.borrow());
        assert_eq!(wanted.len(), 3);
        apply(&state, &app, &wanted, "en", None);
        let st = state.borrow();
        assert_eq!(st.sidecars[0].meta.city, "Typed", "typed stays");
        assert_eq!(st.sidecars[0].meta.country, "France");
        assert_eq!(st.sidecars[1].meta.city, "Paris");
        assert_eq!(st.sidecars[1].meta.sublocation, "Gros-Caillou");
        assert_eq!(st.sidecars[2].meta.city, "", "nothing known there");
        assert_eq!(st.culling.tags.undo_len(), before + 1, "one undo step");
        assert_eq!(app.get_status(), "Filled in the place for 2 photos");
    }

    #[test]
    fn only_empty_fields_are_filled() {
        let names = Names {
            sublocation: "Gros-Caillou".into(),
            city: "Paris".into(),
            state: "Île-de-France".into(),
            country: String::new(),
        };
        let p = filling([false, true, false, true], &names).unwrap();
        assert_eq!(p.sublocation, None, "typed already");
        assert_eq!(p.city.as_deref(), Some("Paris"));
        assert_eq!(p.state, None);
        assert_eq!(p.country, None, "none found");
        assert!(filling([true, false, false, true], &Names::default()).is_none());
    }

    #[test]
    fn positions_ten_metres_apart_share_an_answer_in_one_language() {
        let at = |lat, lon| Gps {
            lat,
            lon,
            alt: None,
        };
        assert_eq!(
            cell(at(48.85837, 2.29448), "fr"),
            cell(at(48.85841, 2.29451), "fr")
        );
        assert_ne!(
            cell(at(48.8583, 2.2944), "fr"),
            cell(at(48.8593, 2.2944), "fr")
        );
        assert_ne!(
            cell(at(48.8583, 2.2944), "fr"),
            cell(at(48.8583, 2.2944), "en")
        );
    }
}
