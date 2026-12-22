//! A frame's place names (the place within the city, the city, the
//! state or province, the country) looked up from its position at the
//! provider chosen, where it is one that names places and lets the
//! names be kept ([`Provider::names_places`]) (§1021): when a frame is
//! given a position by hand (a drop on the map, a dragged pin, a typed
//! or copied position), and with LOCATION's Fill in from position.
//!
//! Only the fields a frame has empty are filled, and on a move the
//! names looked up for where it was: what was typed, or came with the
//! file, stays. A lookup is asked for once a place: positions within
//! about ten metres share an answer, kept in a small file in the cache
//! folder, with the provider's credit in it as its terms ask of a
//! database built from its answers. The frames are written together,
//! as one undo step, once every answer is in; a position's names join
//! the position's own step, so one undo takes back both.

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

/// A frame to fill: its cell, where it is to be looked up, and for each
/// field (the place within the city, the city, the state, the country)
/// what it must still read for the name found to be written in: empty,
/// or the name looked up for where the frame was before; None keeps it.
struct Wanted {
    cell: usize,
    at: Gps,
    expect: [Option<String>; 4],
}

/// A frame's place fields, in [`Wanted::expect`]'s order.
fn fields(meta: &greycard_edit::meta::Meta) -> [&str; 4] {
    [
        meta.sublocation.trim(),
        meta.city.trim(),
        meta.state.trim(),
        meta.country.trim(),
    ]
}

fn fields_of(st: &State, c: usize) -> Option<[String; 4]> {
    let meta = &st.sidecars.get(st.cells.get(c)?.file)?.meta;
    Some(fields(meta).map(str::to_string))
}

/// The chosen frames with a position and an empty place field, for
/// LOCATION's button.
fn wanted_of(st: &State) -> Vec<Wanted> {
    chosen_frames(st)
        .into_iter()
        .filter_map(|c| {
            let at = known_position(st, c)?;
            let now = fields_of(st, c)?;
            let expect = now.map(|v| v.is_empty().then(String::new));
            expect.iter().any(Option::is_some).then_some(Wanted {
                cell: c,
                at,
                expect,
            })
        })
        .collect()
}

/// What `w` writes from `names` into a frame whose fields read `now`:
/// each field that still reads what was expected, where the name
/// found differs. None when that writes nothing.
fn filling(w: &Wanted, now: &[String; 4], names: &Names) -> Option<Preset> {
    let found = [
        &names.sublocation,
        &names.city,
        &names.state,
        &names.country,
    ];
    let pick = |i: usize| {
        let expect = w.expect[i].as_deref()?;
        (now[i] == expect && *found[i] != now[i]).then(|| found[i].clone())
    };
    let p = Preset {
        sublocation: pick(0),
        city: pick(1),
        state: pick(2),
        country: pick(3),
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
    if asker().is_none() {
        return;
    }
    // Every chosen frame's sidecar in hand, so its fields are its own
    // and not a row's stand-in.
    {
        let mut st = state.borrow_mut();
        let cells = chosen_frames(&st);
        crate::rows::writable_frames(&mut st, app, &cells);
    }
    let wanted = wanted_of(&state.borrow());
    if wanted.is_empty() {
        // LOCATION: Fill in from position found every field filled already
        app.set_status(tr!("Every place field is filled in already").into());
        return;
    }
    look_up(app, wanted, None);
}

/// Frames just given a position by hand (`was` holding each one's
/// position before), their place names looked up for where they are
/// now, when the provider chosen names places. A field is written where
/// it is empty, or still reads the name looked up for where the frame
/// was: what was typed, or came with the file, stays. The names join
/// the position's undo step (`step`) while it is the last one.
pub(crate) fn names_follow(st: &State, app: &App, was: &[(usize, Option<Gps>)], step: Option<u64>) {
    if asker().is_none() {
        return;
    }
    let wanted = following(st, was, &language());
    if wanted.is_empty() {
        return;
    }
    look_up(app, wanted, Some(step));
}

/// [`names_follow`]'s frames, the names asked in `language`.
fn following(st: &State, was: &[(usize, Option<Gps>)], language: &str) -> Vec<Wanted> {
    was.iter()
        .filter_map(|&(c, before)| {
            let at = known_position(st, c)?;
            let now = fields_of(st, c)?;
            let old = before
                .filter(|&b| cell(b, language) != cell(at, language))
                .and_then(|b| with_cache(|k| k.places.get(&cell(b, language)).cloned()));
            let looked = old.map(|n| [n.sublocation, n.city, n.state, n.country]);
            let expect: [Option<String>; 4] = std::array::from_fn(|i| {
                let ours = looked
                    .as_ref()
                    .is_some_and(|o| !o[i].is_empty() && o[i] == now[i]);
                (now[i].is_empty() || ours).then(|| now[i].clone())
            });
            expect.iter().any(Option::is_some).then_some(Wanted {
                cell: c,
                at,
                expect,
            })
        })
        .collect()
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

/// The answers kept written into `wanted`, as one undo step (joined to
/// the position's, for a position's lookup, while it is the last), and
/// the status line told what came of it. A frame moved again since it
/// was asked about is left to the lookup that move asked for.
fn apply(
    state: &Rc<Shared>,
    app: &App,
    wanted: &[Wanted],
    language: &str,
    stopped: Option<Lookup>,
    joining: Option<Option<u64>>,
) {
    let mut st = state.borrow_mut();
    // Frames that fill alike written together.
    let mut alike: HashMap<[Option<String>; 4], (Preset, Vec<usize>)> = HashMap::new();
    for w in wanted {
        let here = cell(w.at, language);
        if known_position(&st, w.cell).map(|at| cell(at, language)) != Some(here.clone()) {
            continue;
        }
        let Some(now) = fields_of(&st, w.cell) else {
            continue;
        };
        let names = with_cache(|c| c.places.get(&here).cloned());
        if let Some(p) = names.and_then(|n| filling(w, &now, &n)) {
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
        let tags = &st.culling.tags;
        let on_top = matches!(joining, Some(Some(id)) if tags.last_id() == Some(id));
        let mark = tags.undo_len() - usize::from(on_top);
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
        // A position's lookup says nothing more when it went well.
        _ if joining.is_some() => return,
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
    use crate::panel::browser::{set_meta, show_set};
    use crate::testing::{folder, state_for, window};
    use greycard_edit::meta::Place;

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

    fn placed(at: Gps) -> Option<Place> {
        Some(Place::At(at.into()))
    }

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
    /// one where it doesn't; the first has its city typed already.
    #[test]
    fn a_fill_writes_only_empty_fields_as_one_undo_step() {
        let app = window(3);
        let (state, _worker) = state_for(&app, folder(3));
        app.invoke_select(0);
        let nowhere = Gps::new(10.0, -30.0, None).unwrap();
        {
            let mut st = state.borrow_mut();
            st.sidecars[0].meta.position = placed(HERE);
            st.sidecars[0].meta.city = "Typed".into();
            st.sidecars[1].meta.position = placed(HERE);
            st.sidecars[2].meta.position = placed(nowhere);
            st.views.picked = vec![0, 1, 2];
            show_set(&mut st, &app);
        }
        with_cache(|c| c.places.insert(cell(HERE, "en"), paris()));
        let before = state.borrow().culling.tags.undo_len();
        let wanted = wanted_of(&state.borrow());
        assert_eq!(wanted.len(), 3);
        apply(&state, &app, &wanted, "en", None, None);
        let st = state.borrow();
        assert_eq!(st.sidecars[0].meta.city, "Typed", "typed stays");
        assert_eq!(st.sidecars[0].meta.country, "France");
        assert_eq!(st.sidecars[1].meta.city, "Paris");
        assert_eq!(st.sidecars[1].meta.sublocation, "Gros-Caillou");
        assert_eq!(st.sidecars[2].meta.city, "", "nothing known there");
        assert_eq!(st.culling.tags.undo_len(), before + 1, "one undo step");
        assert_eq!(app.get_status(), "Filled in the place for 2 photos");
    }

    /// A pin moved from Paris to Sydney: the names looked up for Paris
    /// follow it, the one typed stays, and one undo takes back the move
    /// and the names together.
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
            m.position = placed(HERE);
            m.sublocation = "Gros-Caillou".into();
            m.city = "Paris".into();
            m.state = "My own words".into();
        }
        let (before, steps) = {
            let mut st = state.borrow_mut();
            let was = vec![(0, known_position(&st, 0))];
            let steps = st.culling.tags.undo_len();
            set_meta(&mut st, &app, &[0], Change::Position(Some(AWAY.into())));
            (was, steps)
        };
        let step = state.borrow().culling.tags.last_id();
        let wanted = following(&state.borrow(), &before, "en");
        apply(&state, &app, &wanted, "en", None, Some(step));
        {
            let st = state.borrow();
            let m = &st.sidecars[0].meta;
            assert_eq!(m.sublocation, "", "Paris's district is not Sydney's");
            assert_eq!(m.city, "Sydney");
            assert_eq!(m.state, "My own words", "typed stays");
            assert_eq!(m.country, "Australia", "an empty field is filled");
            assert_eq!(st.culling.tags.undo_len(), steps + 1, "one step");
        }
        let undone = state.borrow_mut().culling.tags.undo().unwrap();
        assert_eq!(undone.len(), 1);
        let back = &undone[0].before;
        assert_eq!(back.position, placed(HERE));
        assert_eq!(
            back.texts[2..].to_vec(),
            ["Gros-Caillou", "Paris", "My own words", ""]
        );
    }

    /// A frame moved again before its answer came is left to the
    /// lookup its new place asked for.
    #[test]
    fn an_answer_for_where_a_frame_no_longer_is_writes_nothing() {
        let app = window(1);
        let (state, _worker) = state_for(&app, folder(1));
        app.invoke_select(0);
        with_cache(|c| c.places.insert(cell(HERE, "en"), paris()));
        state.borrow_mut().sidecars[0].meta.position = placed(HERE);
        let wanted = following(&state.borrow(), &[(0, None)], "en");
        state.borrow_mut().sidecars[0].meta.position = placed(AWAY);
        apply(&state, &app, &wanted, "en", None, Some(None));
        assert_eq!(state.borrow().sidecars[0].meta.city, "");
    }

    #[test]
    fn only_fields_still_as_expected_are_written() {
        let w = Wanted {
            cell: 0,
            at: HERE,
            expect: [
                None,
                Some(String::new()),
                Some("Lyon".into()),
                Some(String::new()),
            ],
        };
        let now = [
            "Mine".to_string(),
            String::new(),
            "Lyon".into(),
            "Typed since".into(),
        ];
        let p = filling(&w, &now, &paris()).unwrap();
        assert_eq!(p.sublocation, None, "kept");
        assert_eq!(p.city.as_deref(), Some("Paris"), "was empty");
        assert_eq!(p.state.as_deref(), Some("Île-de-France"), "was ours");
        assert_eq!(p.country, None, "changed since");
        let empty = [String::new(), String::new(), String::new(), String::new()];
        let all = Wanted {
            expect: std::array::from_fn(|_| Some(String::new())),
            ..w
        };
        assert!(filling(&all, &empty, &Names::default()).is_none());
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
