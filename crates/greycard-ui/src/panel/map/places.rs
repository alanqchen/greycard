//! A frame's place names (the place within the city, the city, the
//! state or province, the country) looked up from its position at the
//! provider chosen, where it is one that names places and lets the
//! names be kept ([`Provider::names_places`]) (§924): when a frame is
//! given a position by hand (a drop on the map, a dragged pin, a typed
//! or copied position), and with LOCATION's Fill in from position.
//!
//! Looked-up names are stored apart from the four place fields (§946),
//! in the meta's `place_found`, together with the position they belong
//! to. A field shows its typed text, or the looked-up name when nothing
//! is typed and the photo hasn't moved. So this module never has to tell
//! our names from typed ones, and moving or removing a position drops
//! its names (`Meta::set_position`).
//!
//! Lookups are made once per place. Positions within about ten metres
//! share an answer, cached in a small file in the cache folder with the
//! provider's credit, which its terms require for a store of answers.
//! The names are written once every answer is in, as one undo step. A
//! placement's names join the placement's own step, so one undo takes
//! back both.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;

use greycard_edit::meta::{Change, Found, Position, Text};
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
    /// LOCATION's fill is out.
    static OUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Lookups out, LOCATION's and positions' together.
    static BUSY: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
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

/// A photo to look up: its cell, its coordinates, and the meta's
/// position (the camera's or one set by hand) the names will belong to.
struct Wanted {
    cell: usize,
    at: Gps,
    of: Position,
}

/// The photos among `cells` worth a lookup: they have a position and no
/// names for it yet. A photo whose four fields are all typed or cleared
/// would show none of the answer, so it is skipped to save the user's
/// quota unless the user `asked` for the lookup. Asking stores the
/// names behind the typed text, which makes Reset available.
fn wanted_of(st: &State, cells: &[usize], asked: bool) -> Vec<Wanted> {
    cells
        .iter()
        .filter_map(|&c| {
            let meta = &st.sidecars.get(st.cells.get(c)?.file)?.meta;
            let shows = asked || PLACE.iter().any(|&f| meta.is_automatic(f));
            if meta.found().is_some() || !shows {
                return None;
            }
            Some(Wanted {
                cell: c,
                at: known_position(st, c)?,
                of: meta.position,
            })
        })
        .collect()
}

/// The four place fields, in the order [`Names`] holds them.
const PLACE: [Text; 4] = [Text::Sublocation, Text::City, Text::State, Text::Country];

/// `names` as stored for the position `of`, or none when the provider
/// had no name at all for the place.
fn found(of: Position, names: &Names) -> Option<Found> {
    let any = [
        &names.sublocation,
        &names.city,
        &names.state,
        &names.country,
    ]
    .iter()
    .any(|n| !n.is_empty());
    any.then(|| Found {
        of,
        sublocation: names.sublocation.clone(),
        city: names.city.clone(),
        state: names.state.clone(),
        country: names.country.clone(),
        credit: CREDIT.to_string(),
    })
}

/// LOCATION's Fill in from position: look up the chosen photos that
/// don't have names yet.
pub(super) fn fill(state: &Rc<Shared>, app: &App) {
    if OUT.with(std::cell::Cell::get) {
        return;
    }
    if asker().is_none() {
        return;
    }
    // Load every chosen photo's sidecar, so we read its own fields and
    // not a row's stand-in.
    let cells = {
        let mut st = state.borrow_mut();
        let cells = chosen_frames(&st);
        crate::rows::writable_frames(&mut st, app, &cells);
        cells
    };
    let wanted = wanted_of(&state.borrow(), &cells, true);
    if wanted.is_empty() {
        // LOCATION: Fill in from position found every chosen photo looked up already
        app.set_status(tr!("Place names are already looked up").into());
        return;
    }
    look_up(app, wanted, None);
}

/// Look up place names for `cells` after they were given a position by
/// hand, if the chosen provider names places. The names join the
/// position's undo step (`step`) while it is still the latest.
pub(crate) fn names_follow(st: &State, app: &App, cells: &[usize], step: Option<u64>) {
    if asker().is_none() {
        return;
    }
    let wanted = wanted_of(st, cells, false);
    if wanted.is_empty() {
        return;
    }
    look_up(app, wanted, Some(step));
}

/// How many lookups are out, for LOCATION's busy word.
fn busy(app: &App, by: i32) {
    let n = BUSY.with(|b| {
        let n = (b.get() + by).max(0);
        b.set(n);
        n
    });
    app.set_map_places_busy(n > 0);
}

/// `wanted` looked up off the window's thread, the places not kept
/// already, and written once every answer is in. `joining` is None for
/// LOCATION's button, which says on the status line what came of it;
/// a position's lookup says only what went wrong, and its names join
/// the step it names.
fn look_up(app: &App, wanted: Vec<Wanted>, joining: Option<Option<u64>>) {
    let Some((provider, key)) = asker() else {
        return;
    };
    let language = language();
    let mut ask: Vec<(String, Gps)> = wanted
        .iter()
        .map(|w| (cell(w.at, &language), w.at))
        .filter(|(k, _)| !with_cache(|c| c.places.contains_key(k)))
        .collect();
    ask.sort_by(|a, b| a.0.cmp(&b.0));
    ask.dedup_by(|a, b| a.0 == b.0);
    let loud = joining.is_none();
    if loud {
        OUT.with(|o| o.set(true));
        if !ask.is_empty() {
            app.set_status(
                // LOCATION: the place names being asked of the provider, for {n} places
                tr!("Looking up {n} place..." | "Looking up {n} places..." % ask.len()).into(),
            );
        }
    }
    busy(app, 1);
    let asked_in = language.clone();
    let app_weak = app.as_weak();
    let done = move |found: Vec<(String, Names)>, stopped: Option<Lookup>| {
        let _ = app_weak.upgrade_in_event_loop(move |app| {
            if loud {
                OUT.with(|o| o.set(false));
            }
            busy(&app, -1);
            if !found.is_empty() {
                with_cache(|c| c.places.extend(found));
                save_cache();
            }
            if let Some(state) = LIVE.with(|l| l.borrow().state.upgrade()) {
                apply(&state, &app, &wanted, &language, stopped, joining);
            }
        });
    };
    if ask.is_empty() {
        done(Vec::new(), None);
        return;
    }
    std::thread::spawn(move || {
        let mut found = Vec::new();
        let mut stopped = None;
        for (k, at) in ask {
            match greycard_map::place_at(&provider, &key, at, &asked_in) {
                Lookup::Found(p) => found.push((k, Names::from(p))),
                other => {
                    stopped = Some(other);
                    break;
                }
            }
        }
        done(found, stopped);
    });
}

/// Store the cached answers on `wanted` as one undo step, joined to the
/// placement's step while it is still the latest, and report on the
/// status line. A photo that moved again since the lookup started is
/// skipped. The lookup for its new position will fill it.
fn apply(
    state: &Rc<Shared>,
    app: &App,
    wanted: &[Wanted],
    language: &str,
    stopped: Option<Lookup>,
    joining: Option<Option<u64>>,
) {
    let mut st = state.borrow_mut();
    // Photos with the same answer are written together. The answer is
    // set by the cell, and `of` tells a camera position from a hand-set
    // one at the same point.
    let mut alike: HashMap<(String, String), (Found, Vec<usize>)> = HashMap::new();
    // Photos where a field shows one of the names. On the others every
    // field is typed or cleared, so the names only sit behind them.
    let mut shown = 0;
    for w in wanted {
        let Some(meta) = st
            .cells
            .get(w.cell)
            .and_then(|c| st.sidecars.get(c.file))
            .map(|s| &s.meta)
            .filter(|m| m.position == w.of && m.found().is_none())
        else {
            continue;
        };
        if known_position(&st, w.cell) != Some(w.at) {
            continue;
        }
        let here = cell(w.at, language);
        let names = with_cache(|c| c.places.get(&here).cloned());
        let Some(found) = names.and_then(|n| found(w.of, &n)) else {
            continue;
        };
        if PLACE
            .iter()
            .any(|&f| meta.is_automatic(f) && !found.name(f).is_empty())
        {
            shown += 1;
        }
        let of = serde_json::to_string(&w.of).unwrap_or_default();
        alike
            .entry((here, of))
            .or_insert_with(|| (found, Vec::new()))
            .1
            .push(w.cell);
    }
    let filled: usize = alike.values().map(|(_, cells)| cells.len()).sum();
    if filled > 0 {
        let tags = &st.culling.tags;
        let on_top = matches!(joining, Some(Some(id)) if tags.last_id() == Some(id));
        let mark = tags.undo_len() - usize::from(on_top);
        for (found, cells) in alike.into_values() {
            crate::panel::browser::set_meta(&mut st, app, &cells, Change::Found(Box::new(found)));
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
        // A position's lookup says nothing more when it went well.
        _ if joining.is_some() => return,
        _ if filled == 0 => {
            // LOCATION: the provider has no place names at these positions
            tr!("No place names found for these positions")
        }
        _ if shown > 0 => {
            // LOCATION: place names written into {n} photos' empty fields
            tr!("Filled in the place for {n} photo" | "Filled in the place for {n} photos" % shown)
        }
        _ => {
            // LOCATION: place names found for {n} photos whose place fields are all typed or cleared, so none changed; Reset on a field shows the name found
            tr!(
                "Place names found for {n} photo: use Reset on a field to switch"
                    | "Place names found for {n} photos: use Reset on a field to switch" % filled
            )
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
    use crate::panel::browser::{set_meta, show_set};
    use crate::testing::{folder, state_for, window};

    const HERE: Gps = Gps {
        lat: 48.8584,
        lon: 2.2945,
        alt: None,
    };
    const AWAY: Gps = Gps {
        lat: -33.8568,
        lon: 151.2153,
        alt: None,
    };

    fn paris() -> Names {
        Names {
            sublocation: "Gros-Caillou".into(),
            city: "Paris".into(),
            state: "Île-de-France".into(),
            country: "France".into(),
        }
    }

    fn sydney() -> Names {
        Names {
            sublocation: String::new(),
            city: "Sydney".into(),
            state: "New South Wales".into(),
            country: "Australia".into(),
        }
    }

    /// Three frames placed, two of them somewhere the cache knows and
    /// one where it doesn't. The first has its city typed already. The
    /// names are stored apart from the typed text and shown where
    /// nothing is typed.
    #[test]
    fn a_fill_keeps_the_names_apart_from_what_was_typed_as_one_undo_step() {
        let app = window(3);
        let (state, _worker) = state_for(&app, folder(3));
        app.invoke_select(0);
        let nowhere = Gps::new(10.0, -30.0, None).unwrap();
        {
            let mut st = state.borrow_mut();
            st.sidecars[0].meta.position = Position::Set(HERE);
            st.sidecars[0].meta.city = "Typed".into();
            st.sidecars[1].meta.position = Position::Set(HERE);
            st.sidecars[2].meta.position = Position::Set(nowhere);
            st.views.picked = vec![0, 1, 2];
            show_set(&mut st, &app);
        }
        with_cache(|c| c.places.insert(cell(HERE, "en"), paris()));
        let before = state.borrow().culling.tags.undo_len();
        let wanted = {
            let st = state.borrow();
            wanted_of(&st, &chosen_frames(&st), true)
        };
        assert_eq!(wanted.len(), 3);
        apply(&state, &app, &wanted, "en", None, None);
        let st = state.borrow();
        let m = |i: usize| &st.sidecars[i].meta;
        assert_eq!(m(0).shown(Text::City), "Typed", "typed stays");
        assert_eq!(m(0).shown(Text::Country), "France");
        assert_eq!(m(1).shown(Text::City), "Paris");
        assert_eq!(m(1).shown(Text::Sublocation), "Gros-Caillou");
        assert_eq!(m(1).city, "", "nothing typed into the field");
        assert_eq!(m(1).found().map(|f| f.credit.as_str()), Some(CREDIT));
        assert_eq!(m(2).shown(Text::City), "", "nothing known there");
        assert_eq!(m(2).place_found, None);
        assert_eq!(st.culling.tags.undo_len(), before + 1, "one undo step");
        assert_eq!(app.get_status(), "Filled in the place for 2 photos");
        // Looked up already: nothing left to ask for.
        assert_eq!(wanted_of(&st, &[0, 1], true).len(), 0);
        drop(st);
        // Every field typed or cleared: no lookup, since none would show.
        {
            let mut st = state.borrow_mut();
            let m = &mut st.sidecars[2].meta;
            for f in PLACE {
                m.set_text(f, "Mine");
            }
            assert!(wanted_of(&st, &[2], false).is_empty());
            // Fill in from position still asks, so Reset has a name.
            assert_eq!(wanted_of(&st, &[2], true).len(), 1);
            st.sidecars[2].meta.set_text(Text::City, "");
            assert_eq!(wanted_of(&st, &[2], false).len(), 1, "an empty field again");
            st.sidecars[2].meta.set_text(Text::City, "Mine");
            st.sidecars[2].meta.position = Position::Set(HERE);
        }
        // Found for a photo with every field typed: nothing changes on
        // screen, so the status line points at Reset.
        let wanted = wanted_of(&state.borrow(), &[2], true);
        apply(&state, &app, &wanted, "en", None, None);
        assert_eq!(
            app.get_status(),
            "Place names found for 1 photo: use Reset on a field to switch"
        );
        let st = state.borrow();
        assert_eq!(st.sidecars[2].meta.shown(Text::City), "Mine");
        assert!(st.sidecars[2].meta.can_reset(Text::City));
    }

    /// A pin moved from Paris to Sydney. Paris's names go at once, the
    /// typed field stays, and Sydney's names arrive with the answer. One
    /// undo reverts the move and brings Paris's names back.
    #[test]
    fn a_moved_pins_names_follow_it_and_undo_with_it() {
        let app = window(1);
        let (state, _worker) = state_for(&app, folder(1));
        app.invoke_select(0);
        with_cache(|c| {
            c.places.insert(cell(HERE, "en"), paris());
            c.places.insert(cell(AWAY, "en"), sydney());
        });
        {
            let mut st = state.borrow_mut();
            let m = &mut st.sidecars[0].meta;
            m.position = Position::Set(HERE);
            m.set_found(found(Position::Set(HERE), &paris()).unwrap());
            m.state = "My own words".into();
        }
        let steps = {
            let mut st = state.borrow_mut();
            let steps = st.culling.tags.undo_len();
            set_meta(&mut st, &app, &[0], Change::Position(Position::Set(AWAY)));
            steps
        };
        {
            let st = state.borrow();
            let m = &st.sidecars[0].meta;
            assert_eq!(m.shown(Text::City), "", "Paris's names went with the pin");
            assert_eq!(m.place_found, None);
        }
        let step = state.borrow().culling.tags.last_id();
        let wanted = wanted_of(&state.borrow(), &[0], false);
        apply(&state, &app, &wanted, "en", None, Some(step));
        {
            let st = state.borrow();
            let m = &st.sidecars[0].meta;
            assert_eq!(m.shown(Text::Sublocation), "", "Sydney has none");
            assert_eq!(m.shown(Text::City), "Sydney");
            assert_eq!(m.shown(Text::State), "My own words", "typed stays");
            assert_eq!(m.shown(Text::Country), "Australia");
            assert_eq!(st.culling.tags.undo_len(), steps + 1, "one step");
        }
        let undone = state.borrow_mut().culling.tags.undo().unwrap();
        assert_eq!(undone.len(), 1);
        let back = &undone[0].before;
        assert_eq!(back.position, Position::Set(HERE));
        assert_eq!(back.found.as_ref().map(|f| f.city.as_str()), Some("Paris"));
        assert_eq!(back.texts[2..].to_vec(), ["", "", "My own words", ""]);
    }

    /// Deleting a pin drops its names in the same step and keeps typed
    /// text. Undo brings back the position and the names together.
    #[test]
    fn a_deleted_pins_names_go_with_it_and_come_back_on_undo() {
        let app = window(1);
        let (state, _worker) = state_for(&app, folder(1));
        app.invoke_select(0);
        {
            let mut st = state.borrow_mut();
            let m = &mut st.sidecars[0].meta;
            m.position = Position::Set(HERE);
            m.set_found(found(Position::Set(HERE), &paris()).unwrap());
            m.country = "Mine".into();
        }
        let steps = state.borrow().culling.tags.undo_len();
        set_meta(
            &mut state.borrow_mut(),
            &app,
            &[0],
            Change::Position(Position::Removed),
        );
        {
            let st = state.borrow();
            let m = &st.sidecars[0].meta;
            assert_eq!(m.place_found, None, "nothing of where it was is kept");
            assert_eq!(m.shown(Text::City), "");
            assert_eq!(m.shown(Text::Country), "Mine");
            assert_eq!(st.culling.tags.undo_len(), steps + 1);
            assert!(
                wanted_of(&st, &[0], true).is_empty(),
                "no position to look up"
            );
        }
        let undone = state.borrow_mut().culling.tags.undo().unwrap();
        let mut m = state.borrow().sidecars[0].meta.clone();
        undone[0].before.clone().put(&mut m);
        assert_eq!(m.position, Position::Set(HERE));
        assert_eq!(m.shown(Text::City), "Paris");
        assert_eq!(m.shown(Text::Country), "Mine");
        assert_eq!(m.city, "", "still the lookup's, not typed");
    }

    /// A frame moved again before its answer came is left to the
    /// lookup its new place asked for.
    #[test]
    fn an_answer_for_where_a_frame_no_longer_is_writes_nothing() {
        let app = window(1);
        let (state, _worker) = state_for(&app, folder(1));
        app.invoke_select(0);
        with_cache(|c| c.places.insert(cell(HERE, "en"), paris()));
        state.borrow_mut().sidecars[0].meta.position = Position::Set(HERE);
        let wanted = wanted_of(&state.borrow(), &[0], false);
        state.borrow_mut().sidecars[0].meta.position = Position::Set(AWAY);
        apply(&state, &app, &wanted, "en", None, Some(None));
        let st = state.borrow();
        assert_eq!(st.sidecars[0].meta.shown(Text::City), "");
        assert_eq!(st.sidecars[0].meta.place_found, None);
    }

    /// An answer with no names stores nothing.
    #[test]
    fn an_answer_with_no_name_is_not_kept() {
        assert_eq!(found(Position::Camera, &Names::default()), None);
        let f = found(Position::Camera, &sydney()).unwrap();
        assert_eq!((f.of, f.city.as_str()), (Position::Camera, "Sydney"));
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
