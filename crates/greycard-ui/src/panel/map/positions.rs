//! Where each photo of the list is: the position put on it by hand,
//! else the camera's, from the index or a read of the file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use greycard_edit::meta::Place;
use greycard_map::Gps;
use slint::{ComponentHandle, Model};

use super::LIVE;
use crate::{App, State};

/// The index's positions for the files of the list, read again: at the
/// list's build, and after a pass of the index's.
pub(crate) fn refresh_positions(st: &State) {
    let mut ids: Vec<i64> = st.views.index_ids.iter().flatten().copied().collect();
    ids.sort_unstable();
    ids.dedup();
    let indexed = match &st.views.index_reader {
        Some(lib) if !ids.is_empty() => lib.gps_of(&ids).unwrap_or_else(|e| {
            tracing::warn!("map: positions: {e}");
            HashMap::new()
        }),
        _ => HashMap::new(),
    };
    LIVE.with(|l| l.borrow_mut().indexed = indexed);
}

/// Whether cell `c`'s frame has a position, as far as is known: put on
/// it by hand, else the camera's from the index or a read of the file.
pub(crate) fn located(st: &State, c: usize) -> bool {
    known_position(st, c).is_some()
}

/// Where cell `c`'s frame was taken, as far as is known without reading
/// a file ([`file_position`] with [`Reach::Known`]).
pub(crate) fn known_position(st: &State, c: usize) -> Option<Gps> {
    file_position(st, st.cells.get(c)?.file, Reach::Known)
}

/// How far [`file_position`] goes for the camera's position.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Reach {
    /// What is in memory: the index's positions as last read
    /// ([`refresh_positions`]) and the files the map has read. For
    /// every pin and row, at each draw.
    Known,
    /// Also the index asked now and then the file itself, when memory
    /// has neither. This reads the disk on the calling thread, so it is
    /// for one file the user asked about.
    Read,
}

/// Where `file` was taken: the position put on it by hand, else the
/// camera's as far as `reach` goes. The one answer to where a frame is,
/// for the pins, the rows' marks, METADATA's GPS row and the LOCATION
/// tool.
pub(crate) fn file_position(st: &State, file: usize, reach: Reach) -> Option<Gps> {
    let camera = || {
        let id = st.views.index_ids.get(file).copied().flatten();
        let known = LIVE.with(|l| {
            let l = l.borrow();
            id.and_then(|id| l.indexed.get(&id).copied())
                .or_else(|| l.read.get(st.files.get(file)?).copied().flatten())
        });
        if known.is_some() || reach == Reach::Known {
            return known;
        }
        st.views
            .index_reader
            .as_ref()
            .zip(id)
            .and_then(|(lib, id)| lib.gps_of(&[id]).ok()?.get(&id).copied())
            .or_else(|| on_disk(st.files.get(file)?))
    };
    match st.sidecars.get(file).and_then(|s| s.meta.position) {
        Some(Place::At(at)) => Some(at.into()),
        Some(Place::Withheld) => None,
        None => camera(),
    }
}

/// Where the files on disk say `path` was taken: another tool's word
/// in the XMP beside it, else the camera's in the file. A read of both,
/// so not on the window's thread for a list of them.
fn on_disk(path: &Path) -> Option<Gps> {
    greycard_edit_io::xmp::gps_beside(path)
        .map(Gps::from)
        .or_else(|| greycard_library::gps_of_path(path))
}

/// Every row's pin mark put out again, where it moved.
pub(crate) fn show_located(st: &State, app: &App) {
    let model = app.get_thumbs();
    for (row, &c) in st.views.shown.iter().enumerate() {
        let want = located(st, c);
        if let Some(mut t) = model.row_data(row)
            && t.located != want
        {
            t.located = want;
            model.set_row_data(row, t);
        }
    }
}

/// Reads `paths`' positions on a thread of its own, then shows the pins
/// again. One read at a time; what a later call finds unread waits for
/// the next.
pub(super) fn read_later(app: &App, mut paths: Vec<PathBuf>) {
    if LIVE.with(|l| std::mem::replace(&mut l.borrow_mut().reading, true)) {
        return;
    }
    paths.sort();
    paths.dedup();
    let app_weak = app.as_weak();
    std::thread::spawn(move || {
        let read: Vec<(PathBuf, Option<Gps>)> = paths
            .into_iter()
            .map(|p| {
                let at = on_disk(&p);
                (p, at)
            })
            .collect();
        let _ = app_weak.upgrade_in_event_loop(move |app| {
            let state = LIVE.with(|l| {
                let mut l = l.borrow_mut();
                l.reading = false;
                l.read.extend(read);
                l.state.upgrade()
            });
            // The rows' GPS too, which read these when the index
            // has not.
            if let Some(state) = state {
                crate::panel::words::show_frame_words(&state.borrow(), &app);
                show_located(&state.borrow(), &app);
            }
        });
    });
}
