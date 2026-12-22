//! The list's photos as pins on the map, and the camera fitted to them.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use greycard_edit::meta::Position;
use greycard_map::{Camera, Gps, MapView, Pin};
use slint::Model;

use super::positions::{Reach, file_position, read_later};
use super::{FADED, FIT_MOST, FIT_PAD, LIVE, stack, with_view};
use crate::filter;
use crate::panel::browser::chosen_frames;
use crate::settings::Settings;
use crate::{App, State, tr};

/// The rows' pins: every row of the list whose file has a position, its
/// id the row, chosen as the row is. Files neither in the index nor
/// read yet are sent to be read, and come in a later call.
pub(super) fn pins(st: &State, app: &App) -> Vec<Pin> {
    placed(st, app).0
}

/// [`pins`], and for each row of the list whether it is known to have
/// no position (a file still being read is not).
pub(super) fn placed(st: &State, app: &App) -> (Vec<Pin>, Vec<bool>) {
    let mut unplaced = vec![false; st.views.shown.len()];
    let files: Vec<(usize, usize)> = st
        .views
        .shown
        .iter()
        .enumerate()
        .filter_map(|(row, &c)| Some((row, st.cells.get(c)?.file)))
        .collect();
    let id_of = |file: usize| st.views.index_ids.get(file).copied().flatten();
    let indexed: HashMap<i64, Gps> = match &st.views.index_reader {
        Some(lib) => {
            let mut ids: Vec<i64> = files.iter().filter_map(|&(_, f)| id_of(f)).collect();
            ids.sort_unstable();
            ids.dedup();
            lib.gps_of(&ids).unwrap_or_else(|e| {
                tracing::warn!("map: positions: {e}");
                HashMap::new()
            })
        }
        None => HashMap::new(),
    };
    let chosen = chosen_frames(st);
    let mut unread = Vec::new();
    let pins: Vec<Pin> = LIVE.with(|l| {
        let l = l.borrow();
        files
            .iter()
            .filter_map(|&(row, file)| {
                // The sidecar in hand has the last word: a position set
                // or removed by hand there, before the index has it.
                let hand = st
                    .sidecars
                    .get(file)
                    .map_or(Position::Camera, |s| s.meta.position);
                let at = match (
                    hand,
                    id_of(file).filter(|_| st.views.index_reader.is_some()),
                ) {
                    (Position::Set(at), _) => Some(at),
                    (Position::Removed, _) => None,
                    (Position::Camera, Some(id)) => indexed.get(&id).copied(),
                    (Position::Camera, None) => {
                        let path = st.files.get(file)?;
                        match l.read.get(path) {
                            Some(at) => *at,
                            None => {
                                unread.push(path.clone());
                                return None;
                            }
                        }
                    }
                };
                let Some(at) = at else {
                    unplaced[row] = true;
                    return None;
                };
                Some(Pin {
                    id: row as i64,
                    key: st.views.shown[row] as i64,
                    at,
                    selected: chosen.binary_search(&st.views.shown[row]).is_ok(),
                    current: st.current == Some(st.views.shown[row]),
                    faded: false,
                })
            })
            .collect()
    });
    if !unread.is_empty() {
        read_later(app, unread);
    }
    // While placing, the others the filter would show, faded.
    let faded = LIVE.with(|l| l.borrow().faded.clone());
    let pins = pins.into_iter().chain(faded.into_iter().filter_map(|file| {
        Some(Pin {
            id: FADED + file as i64,
            key: file as i64,
            at: file_position(st, file, Reach::Known)?,
            selected: false,
            current: false,
            faded: true,
        })
    }));
    let lifted = LIVE.with(|l| l.borrow().lifted);
    let pins: Vec<Pin> = pins.filter(|p| Some(p.id) != lifted).collect();
    (pins, unplaced)
}

/// While the filter asks for the frames with no position, the files it
/// would show without that, and doesn't: placed already, drawn faded
/// for where they are (§926). Made with the list, as the index's answer
/// costs a query.
pub(crate) fn refresh_faded(st: &State) {
    let faded = if filter::placing(&st.views.filter.text) {
        let mut others = st.views.filter.clone();
        others.text = filter::without_placing(&others.text);
        let index = crate::library::index_pass_of(st, &others, false);
        let frames: Vec<filter::Frame<'_>> = st
            .files
            .iter()
            .zip(&st.sidecars)
            .enumerate()
            .map(|(i, (path, s))| filter::Frame {
                path,
                meta: &s.meta,
                index: index.get(i).copied().unwrap_or(true),
            })
            .collect();
        let shown: std::collections::HashSet<usize> = st
            .views
            .shown
            .iter()
            .filter_map(|&c| st.cells.get(c).map(|cell| cell.file))
            .collect();
        others
            .apply(&frames)
            .into_iter()
            .filter(|f| !shown.contains(f))
            .collect()
    } else {
        Vec::new()
    };
    LIVE.with(|l| l.borrow_mut().faded = faded);
}

pub(super) fn hash_of(pins: &[Pin]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in pins {
        (
            p.id,
            p.at.lat.to_bits(),
            p.at.lon.to_bits(),
            p.selected,
            p.current,
        )
            .hash(&mut h);
    }
    h.finish()
}

/// The list's pins on the map, while it is shown: after the list or the
/// selection changes. The first time there are pins, the map is fitted
/// to them.
pub(crate) fn show_pins(st: &State, app: &App) {
    let placing = filter::placing(&st.views.filter.text);
    if app.get_map_placing() != placing {
        app.set_map_placing(placing);
    }
    if !app.get_map_open() || LIVE.with(|l| l.borrow().view.is_none()) {
        return;
    }
    let (pins, unplaced) = placed(st, app);
    stack::kept(app, &pins);
    stack::show(st, app);
    let chosen_placed = pins.iter().any(|p| p.selected);
    if app.get_map_chosen_placed() != chosen_placed {
        app.set_map_chosen_placed(chosen_placed);
    }
    let count = unplaced.iter().filter(|&&u| u).count() as i32;
    if app.get_map_unplaced_count() != count {
        app.set_map_unplaced_count(count);
    }
    let now = app.get_map_unplaced();
    if now.row_count() != unplaced.len() || now.iter().zip(&unplaced).any(|(a, &b)| a != b) {
        app.set_map_unplaced(slint::ModelRc::new(slint::VecModel::from(unplaced)));
    }
    let hash = hash_of(&pins);
    let fit_now = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        if l.pins_hash == Some(hash) {
            return false;
        }
        l.pins_hash = Some(hash);
        if let Some(view) = &mut l.view
            && let Err(e) = view.set_pins(&pins)
        {
            tracing::warn!("map: pins: {e}");
        }
        let first = !l.fitted && !pins.is_empty();
        l.fitted |= first;
        // Where the last run left the map, while it shows any of these.
        first
            && !(l.kept.camera.is_some() && l.view.as_ref().is_some_and(|v| any_in_view(v, &pins)))
    });
    let reading = LIVE.with(|l| l.borrow().reading);
    app.set_map_note(
        if pins.is_empty() && !st.views.shown.is_empty() && !reading {
            // Over the map: no photo in the folder or collection has a position
            tr!("None of these photos has a position").into()
        } else {
            "".into()
        },
    );
    // Show on map: the chosen frames' pins in view, in place of the
    // first fit to them all. None of them placed: the map as it was,
    // the frames chosen for a drag from the strip.
    // Positions still being read wait for them.
    if LIVE.with(|l| l.borrow().centre) {
        let chosen: Vec<_> = pins.iter().filter(|p| p.selected).map(|p| p.at).collect();
        if !chosen.is_empty() || !reading {
            LIVE.with(|l| l.borrow_mut().centre = false);
        }
        if !chosen.is_empty() {
            fit_to(&chosen);
            return;
        }
    }
    if fit_now {
        fit(st, app);
    }
}

/// Whether any of `pins` is drawn inside `view`.
pub(super) fn any_in_view(view: &MapView, pins: &[Pin]) -> bool {
    let (w, h) = view.size();
    pins.iter().any(|p| {
        view.point_of(p.at).is_ok_and(|(x, y)| {
            (0.0..f64::from(w)).contains(&x) && (0.0..f64::from(h)).contains(&y)
        })
    })
}

/// Where the map looks now, kept for the next run.
pub(super) fn keep_camera() {
    let camera = LIVE.with(|l| l.borrow().view.as_ref().and_then(|v| v.camera().ok()));
    let Some(c) = camera else {
        return;
    };
    let kept = Some([c.lat, c.lon, c.zoom]);
    LIVE.with(|l| l.borrow_mut().kept.camera = kept);
    Settings::change(|s| s.map.camera = kept);
}

/// Every pin in view.
pub(super) fn fit(st: &State, app: &App) {
    let points: Vec<_> = pins(st, app).iter().map(|p| p.at).collect();
    fit_to(&points);
}

/// `points` in view.
pub(super) fn fit_to(points: &[Gps]) {
    let (w, h) = LIVE.with(|l| l.borrow().view.as_ref().map_or((0, 0), MapView::size));
    if let Some(camera) = Camera::fitting(points, f64::from(w), f64::from(h), FIT_PAD, FIT_MOST) {
        with_view(|v| v.jump(camera));
    }
}
