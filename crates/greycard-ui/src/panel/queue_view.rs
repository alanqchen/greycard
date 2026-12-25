//! The export queue as a view of the grid: every queued frame a tile,
//! under a heading for each destination, the queue button in the top
//! bar its way in.
//!
//! The view lists the queue's frames as files given are listed (each
//! file once, its sidecar read on the pool or standing in from its
//! row), and its cells are the frames, a file queued twice two cells,
//! since each is an export of its own. Entries whose sheet and folder
//! say the same heading are one heading, their frames in the queue's
//! order under it; the destinations in the order each was first queued.
//! A cell follows its queued frame by the frame's id, so the entries
//! around it can change (a set done, frames taken out) and the cell
//! still knows which frame it is.
//!
//! The view is not for editing ([`frozen`]): every write of an edit
//! asks it, the grid's keys and the Loupe's alike. The Loupe from a
//! tile is the frame as it will be exported, developed under the edit
//! it was queued with (`QueuedFrame::edit`, with its turn and seed),
//! not its sidecar's. Delete takes the chosen tiles out of their
//! entries, never their files.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use crate::tr;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::export_queue::{self, Entry, QueuedFrame};
use crate::roots::View;
use crate::versions::Key;
use crate::worker::Worker;
use crate::{App, GridHead, Shared, State};

/// Where a queued frame is now: its entry, its place there, and its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ref {
    pub(crate) entry: usize,
    pub(crate) frame: usize,
    pub(crate) id: u64,
}

/// The queue as a listing saw it: the id of each listed frame, in the
/// listing's order.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Listed {
    pub(crate) ids: Vec<u64>,
}

/// A heading of the grid: its words, how many frames it heads, and the
/// row of the first of them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Head {
    pub(crate) row: usize,
    pub(crate) text: String,
    pub(crate) place: String,
    pub(crate) folder: bool,
    pub(crate) count: usize,
}

/// The queued frame the panel holds, opened from the queue's view: its
/// quarter turns and whether its learned blend is seeded, as queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct QueuedOpen {
    pub(crate) turn: u8,
    pub(crate) seed: bool,
}

/// What was open when the queue's view was entered, for the top's
/// Library and Loupe to go back to: the view, a folder's view's list
/// (its folder, read again, or the files the desktop handed over), and
/// the frame on screen, by its file and its version.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Before {
    pub(crate) view: View,
    pub(crate) listing: Option<crate::roots::Listing>,
    pub(crate) frame: Option<Key>,
}

/// The way out of the Export module, out on its read: the read's
/// generation, the workspace asked, and the frame to come back on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Back {
    pub(crate) generation: u64,
    pub(crate) to: Leave,
    pub(crate) frame: Option<Key>,
}

/// The workspace the Export module is left for, by the name the
/// strip's `workspace-asked` gives it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Leave {
    /// Library's grid, or the Map over it.
    #[default]
    Grid,
    /// The Loupe's Develop.
    Develop,
}

impl Leave {
    pub(crate) fn of(workspace: &str) -> Leave {
        match workspace {
            "develop" => Leave::Develop,
            _ => Leave::Grid,
        }
    }
}

/// Whether the frames listed are the export queue's, which are not to
/// be edited: the one question every write of an edit asks, in the
/// grid and the Loupe alike. Ratings, flags, and labels are the
/// sidecar's, not the edit's, and are not asked.
pub(crate) fn frozen(st: &State) -> bool {
    st.views.view == View::Queue
}

/// [`frozen`], said in the log when it refuses `what`: true when
/// `what` is not to be done.
pub(crate) fn refused(st: &State, what: &str) -> bool {
    if frozen(st) {
        tracing::debug!("{what}: the export queue's frames are as they will export; not edited");
        return true;
    }
    false
}

/// Where a set goes, as its heading in the Export module says it
/// (§1053): the last folder's name, and whether it is a folder's (with
/// none, the files go next to each original).
pub(crate) fn heading_place(entry: &Entry) -> (String, bool) {
    let leaf = |p: &std::path::Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.display().to_string())
    };
    match (&entry.folder, entry.sheet.subfolder().ok().flatten()) {
        (Some(folder), _) => (leaf(folder), true),
        (None, Some(sub)) => (leaf(&sub), true),
        // A set's heading: its files go next to their originals
        (None, None) => (tr!("next to each original"), false),
    }
}

/// The frames the view lists, in its order, and their ids.
pub(crate) fn listing(st: &State) -> (Vec<Key>, Listed) {
    let entries = &st.work.export_queue;
    let mut keys = Vec::new();
    let mut ids = Vec::new();
    for q in entries.iter().flat_map(|e| &e.frames) {
        keys.push(Key::of(
            q.source.clone(),
            q.version.as_ref().map(|v| v.id.as_str()),
        ));
        ids.push(q.id);
    }
    (keys, Listed { ids })
}

/// The cells the queue's listing makes now, each with the old cell it
/// carries from, by the queued frame's id rather than its file and
/// version (two copies of a frame queued twice are one file and
/// version): `versions::relist` in the queue's view. None outside it.
pub(crate) fn by_id(st: &State) -> Option<(Vec<crate::versions::Cell>, Vec<Option<usize>>)> {
    if st.views.view != View::Queue {
        return None;
    }
    let (frames, listed) = (
        st.views.collection_frames.as_ref()?,
        st.views.queue_listed.as_ref()?,
    );
    let old_at: HashMap<u64, usize> = ids_of_cells(st)
        .iter()
        .enumerate()
        .filter_map(|(c, id)| Some(((*id)?, c)))
        .collect();
    let (cells, from) = crate::versions::frames_kept(&st.files, &st.sidecars, frames, false)
        .into_iter()
        .map(|(cell, i)| {
            let id = listed.ids.get(i).copied();
            (cell, id.and_then(|id| old_at.get(&id).copied()))
        })
        .unzip();
    Some((cells, from))
}

/// Where each queued frame is now, by its id.
fn where_is(entries: &[Entry]) -> HashMap<u64, (usize, usize)> {
    entries
        .iter()
        .enumerate()
        .flat_map(|(e, entry)| {
            entry
                .frames
                .iter()
                .enumerate()
                .map(move |(f, q)| (q.id, (e, f)))
        })
        .collect()
}

/// The id of the queued frame each cell is, as kept when the cells were
/// last made; all none outside the queue's view.
pub(crate) fn ids_of_cells(st: &State) -> Vec<Option<u64>> {
    let n = st.cells.len();
    if st.views.view != View::Queue {
        return vec![None; n];
    }
    if st.views.queue_cell_ids.len() == n {
        return st.views.queue_cell_ids.clone();
    }
    cell_ids_made(st)
}

/// The id of the queued frame each cell is, by the listing the cells
/// were made from: run as the cells are made (`versions::list`,
/// `versions::carry`), and kept, since a listing that lands later (a
/// merge read's) is not the one the cells were made from until they
/// are made again.
pub(crate) fn cell_ids_made(st: &State) -> Vec<Option<u64>> {
    let n = st.cells.len();
    let (Some(frames), Some(listed)) = (&st.views.collection_frames, &st.views.queue_listed) else {
        return vec![None; n];
    };
    if st.views.view != View::Queue {
        return vec![None; n];
    }
    let kept = crate::versions::frames_kept(&st.files, &st.sidecars, frames, false);
    if kept.len() != n || kept.iter().zip(&st.cells).any(|((c, _), cell)| c != cell) {
        return vec![None; n];
    }
    kept.iter()
        .map(|(_, i)| listed.ids.get(*i).copied())
        .collect()
}

/// Where each cell's queued frame is in the queue now; none for a cell
/// whose frame has left it since it was listed.
pub(crate) fn refs_of_cells(st: &State) -> Vec<Option<Ref>> {
    let at = where_is(&st.work.export_queue);
    ids_of_cells(st)
        .into_iter()
        .map(|id| {
            let id = id?;
            let &(entry, frame) = at.get(&id)?;
            Some(Ref { entry, frame, id })
        })
        .collect()
}

/// The queued frame cell `c` is, in the queue's view.
pub(crate) fn frame_of(st: &State, c: usize) -> Option<&QueuedFrame> {
    let r = refs_of_cells(st).get(c).copied().flatten()?;
    st.work.export_queue.get(r.entry)?.frames.get(r.frame)
}

/// The edit cell `c` opens under on the panel: its queued edit in the
/// queue's view, with its turn and seed kept for the develop
/// (`State::views.queued_open`); none, and nothing kept, for any other
/// frame, which opens under its sidecar's.
pub(crate) fn open_under(st: &mut State, c: usize) -> Option<greycard_edit::Edit> {
    let q = if frozen(st) {
        frame_of(st, c).cloned()
    } else {
        None
    };
    st.views.queued_open = q.as_ref().map(|q| QueuedOpen {
        turn: q.turn,
        seed: q.seed_blend,
    });
    q.map(|q| q.edit)
}

/// The queue's view asked for: what is open now kept for the way back,
/// unless it is the queue's own (a listing again). A folder's files
/// all in one folder are that folder, read again on the way back so a
/// file gone or come meanwhile (an export beside its original) is seen;
/// files from here and there are the desktop's list, kept as given.
pub(crate) fn entering(st: &mut State) {
    if st.views.view == View::Queue {
        return;
    }
    let listing = match (&st.views.view, st.files.first()) {
        (View::Folder, Some(first)) => {
            let dir = first.parent().filter(|d| !d.as_os_str().is_empty());
            Some(match dir {
                Some(dir) if st.files.iter().all(|f| f.parent() == Some(dir)) => {
                    crate::roots::Listing::Folder(dir.to_path_buf())
                }
                _ => crate::roots::Listing::Files(st.files.clone()),
            })
        }
        _ => None,
    };
    st.views.before_queue = Some(Before {
        view: st.views.view.clone(),
        listing,
        frame: st.current.and_then(|c| st.key_of(c)),
    });
}

/// Another workspace asked for from the Export module (§1053): out of
/// it, to the view and the frame open before it was entered, in the
/// workspace asked (`to`), the panel's tools as they were. A queue
/// entered with nothing open, or a view that cannot be opened again (a
/// collection gone, the index not open yet), leaves to nothing open.
/// Every other way to the Loupe (a tile opened, Return, G) stays in the
/// module, on the queued frame as it will export.
pub(crate) fn leave(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>, to: Leave) {
    let Before {
        view,
        listing,
        frame,
    } = {
        let st = state.borrow();
        if st.views.view != View::Queue {
            return;
        }
        st.views.before_queue.clone().unwrap_or_default()
    };
    if to == Leave::Grid {
        app.set_grid_open(true);
    }
    let path = frame.as_ref().map(|k| k.path.clone());
    let sent = match (view, listing) {
        (View::Folder, Some(listing)) => {
            let select = crate::roots::Select::Last(path);
            crate::roots::open_listing(state, app, worker, listing, select);
            true
        }
        (View::Folder, None) => false,
        (view, _) => {
            crate::roots::open_view_on(state, app, worker, view, crate::roots::On::Frame(path))
        }
    };
    if !sent {
        crate::roots::open_nothing(state, app, worker);
        if to == Leave::Develop {
            app.set_grid_open(false);
        }
        return;
    }
    // The Loupe, and a version on screen before, once the list it goes
    // back to is in.
    let mut st = state.borrow_mut();
    st.views.back_on_land = Some(Back {
        generation: st.views.view_generation,
        to,
        frame,
    });
}

/// A read landed: when it is the way back's, the frame it comes back on
/// (a version as itself, which the read's own pick, by path, takes for
/// its file), then the workspace asked: the Loupe's Develop on that
/// frame, or the grid. Shown with the list, never over the queue's
/// frame while the read is out.
pub(crate) fn landed(state: &Rc<Shared>, app: &App, generation: u64) {
    let (to, row) = {
        let mut st = state.borrow_mut();
        let Some(back) = st
            .views
            .back_on_land
            .take_if(|b| b.generation == generation)
        else {
            return;
        };
        let cell = back.frame.as_ref().and_then(|k| st.find_cell(k));
        let mut row = None;
        if let Some(c) = cell {
            if st.launch.select_at_start.is_some() {
                // Opened by the rendering setup, as the list's pick is.
                st.launch.select_at_start = Some(c);
            } else if st.current != Some(c) {
                row = crate::panel::browser::row_of(&st, c);
            }
        }
        (back.to, row)
    };
    if let Some(row) = row {
        app.invoke_select(row as i32);
    }
    match to {
        Leave::Grid => {}
        Leave::Develop => app.set_grid_open(false),
    }
}

/// The queue's entries or frames changed: the view, when it is the
/// queue's, is listed again in
/// place (by the event loop, after what changed it is done; a test
/// lists it again itself).
pub(crate) fn changed(st: &mut State, app: &App) {
    show_count(st, app);
    if st.views.view != View::Queue || cfg!(test) || st.views.queue_relist_due {
        return;
    }
    st.views.queue_relist_due = true;
    let app_weak = app.as_weak();
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        let (Some(app), Some(state), Some(worker)) = (
            app_weak.upgrade(),
            crate::STATE.with(|s| s.borrow().clone()),
            crate::WORKER.with(|w| w.borrow().clone()),
        ) else {
            return;
        };
        relist(&state, &app, &worker);
    });
}

/// The queue's view listed again from the queue as it is, in place: each
/// cell whose frame is still queued keeps its picture, its place in the
/// selection, and the frame on screen stays on screen, by the frame's
/// id, so a frame queued twice keeps its own copy. Nothing is opened,
/// no picture is forgotten, and the status line is left as it is. A
/// frame on screen that has left the queue gives its place to the
/// nearest one left, which is opened, the status line kept. A queue
/// with a file the list does not have yet (a set added) is opened
/// again as a view is.
pub(crate) fn relist(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>) {
    let reopen = {
        let mut st = state.borrow_mut();
        st.views.queue_relist_due = false;
        if st.views.view != View::Queue {
            return;
        }
        let (keys, listed) = listing(&st);
        let have: std::collections::HashSet<&PathBuf> = st.files.iter().collect();
        if keys.iter().all(|k| have.contains(&k.path)) {
            in_place(&mut st, app, worker, keys, listed);
            false
        } else {
            true
        }
    };
    if reopen {
        crate::roots::open_view(state, app, worker, View::Queue);
    }
}

/// [`relist`] over the files the list has.
fn in_place(st: &mut State, app: &App, worker: &Worker, keys: Vec<Key>, listed: Listed) {
    st.views.collection_frames = Some(keys);
    st.views.queue_listed = Some(listed);
    let had = st.current;
    crate::versions::relist(st, app, worker, &Some);
    let next = crate::panel::browser::rebuild_browser(st, app);
    if had.is_some() && st.current.is_none() {
        let status = app.get_status();
        match next.or((!st.views.shown.is_empty()).then_some(0)) {
            Some(row) => crate::panel::browser::open_row(st, app, worker, row as i32, false),
            None => {
                app.set_selected(-1);
                crate::panel::browser::show_file_name(st, app, None);
            }
        }
        app.set_status(status);
    }
}

/// Whether the queue's view is open, and so its frames not to be
/// edited.
pub(crate) fn show_count(st: &State, app: &App) {
    app.set_queue_view_on(st.views.view == View::Queue);
    app.set_frozen(frozen(st));
}

/// The grid's headings and the tiles' marks, for the rows as the list
/// shows them now: after every rebuild of the rows.
pub(crate) fn show(st: &mut State, app: &App) {
    show_count(st, app);
    read_for_marks(st, app);
    let refs = refs_of_cells(st);
    let mut heads: Vec<Head> = Vec::new();
    if st.views.view == View::Queue {
        let entries = &st.work.export_queue;
        let mut last: Option<usize> = None;
        for (row, &c) in st.views.shown.iter().enumerate() {
            let Some(r) = refs.get(c).copied().flatten() else {
                continue;
            };
            let Some(entry) = entries.get(r.entry) else {
                continue;
            };
            if last != Some(r.entry) {
                let (place, folder) = heading_place(entry);
                heads.push(Head {
                    row,
                    text: export_queue::name(entry),
                    place,
                    folder,
                    count: 0,
                });
                last = Some(r.entry);
            }
            if let Some(h) = heads.last_mut() {
                h.count += 1;
            }
        }
    }
    if heads != st.views.grid_heads {
        let rows: Vec<i32> = heads.iter().map(|h| h.row as i32).collect();
        let shown: Vec<GridHead> = heads
            .iter()
            .map(|h| GridHead {
                text: h.text.as_str().into(),
                place: h.place.as_str().into(),
                folder: h.folder,
                count: h.count as i32,
                // A set's heading in the Export module: its photos
                photos: tr!("{n} photo" | "{n} photos" % h.count).into(),
                row: h.row as i32,
            })
            .collect();
        app.set_grid_head_rows(ModelRc::new(VecModel::from(rows)));
        app.set_grid_heads(ModelRc::new(VecModel::from(shown)));
        st.views.grid_heads = heads;
    }
    marks(st, app);
}

/// The tiles' marks while the queue runs: the frames of the running
/// entry written or skipped so far (the exported mark; a failed one
/// has none), and the one the worker
/// said it began and has not finished (the running bar). The rest, and
/// every tile outside the queue's view, carry none.
pub(crate) fn marks(st: &State, app: &App) {
    let refs = refs_of_cells(st);
    let run = st.work.queue_run.as_ref();
    let busy = run.and(st.work.queue_busy);
    let model = app.get_thumbs();
    for (row, &c) in st.views.shown.iter().enumerate() {
        let r = refs.get(c).copied().flatten();
        let done = r.is_some_and(|r| {
            run.is_some_and(|run| {
                run.entry == r.entry
                    && run.done.get(r.frame).copied().unwrap_or(false)
                    && !run.failed.contains(&r.id)
            })
        });
        let running = r.is_some_and(|r| busy == Some(r.id));
        let stale = r.is_some_and(|r| stale_at(st, c, r));
        let failed: slint::SharedString = r
            .and_then(|r| st.work.queue_failures.get(&r.id))
            .map(|f| f.mark().into())
            .unwrap_or_default();
        let Some(mut t) = model.row_data(row) else {
            continue;
        };
        if t.queue_done != done
            || t.queue_busy != running
            || t.queue_stale != stale
            || t.queue_failed != failed
        {
            t.queue_done = done;
            t.queue_busy = running;
            t.queue_stale = stale;
            t.queue_failed = failed;
            model.set_row_data(row, t);
        }
    }
    app.set_queue_busy(st.views.view == View::Queue && busy.is_some());
    show_current(st, app, &refs);
    show_looks(st, app, &refs);
}

/// The Export module's lightbox with As exported on: each tile's set's
/// border and watermark, by row of the grid. Empty anywhere else, so
/// nothing is read or drawn for it.
fn show_looks(st: &State, app: &App, refs: &[Option<Ref>]) {
    let on = st.views.view == View::Queue && app.get_lightbox() && app.get_export_as_exported();
    if !on {
        if app.get_export_looks().row_count() > 0 {
            app.set_export_looks(ModelRc::default());
        }
        return;
    }
    let mut by_entry: HashMap<usize, crate::ExportLook> = HashMap::new();
    let thumbs = app.get_thumbs();
    let looks: Vec<crate::ExportLook> = st
        .views
        .shown
        .iter()
        .enumerate()
        .map(|(row, &c)| {
            let Some(r) = refs.get(c).copied().flatten() else {
                return crate::ExportLook::default();
            };
            let mut look = by_entry
                .entry(r.entry)
                .or_insert_with(|| {
                    st.work
                        .export_queue
                        .get(r.entry)
                        .map(look_of)
                        .unwrap_or_default()
                })
                .clone();
            // Match: the picture's own mean, from its tile.
            if look.border > 0.0 && look.border_color.alpha() == 0 {
                let mean = thumbs.row_data(row).map(|t| mean_of(&t.big));
                look.border_color = mean.unwrap_or(slint::Color::from_rgb_u8(128, 128, 128));
            }
            look
        })
        .collect();
    app.set_export_looks(ModelRc::new(VecModel::from(looks)));
}

/// The lightbox opened or closed, or As exported switched.
pub(crate) fn looks_changed(st: &State, app: &App) {
    show_looks(st, app, &refs_of_cells(st));
}

/// A set's border and watermark as the lightbox draws them; a border
/// whose color is the picture's mean is left transparent, for the tile
/// to fill.
fn look_of(entry: &Entry) -> crate::ExportLook {
    let settings = entry.sheet.settings();
    let mut look = crate::ExportLook::default();
    if let Some(b) = settings.border {
        look.border = b.width.clamp(
            greycard_render::border::MIN_WIDTH,
            greycard_render::border::MAX_WIDTH,
        );
        look.border_color = match b.color.level() {
            Some(l) => {
                let v = (l * 255.0).round() as u8;
                slint::Color::from_rgb_u8(v, v, v)
            }
            None => slint::Color::from_argb_u8(0, 0, 0, 0),
        };
    }
    if let Some(m) = settings.watermark {
        use greycard_render::watermark::Kind;
        match &m.kind {
            Kind::Text { text, white } => {
                look.mark = text.trim().into();
                look.mark_white = *white;
            }
            Kind::Image { path } => match slint::Image::load_from_path(path) {
                Ok(picture) => look.mark_picture = picture,
                Err(_) => return look,
            },
        }
        let (col, row) = m.position.cell();
        look.mark_col = col.into();
        look.mark_row = row.into();
        look.mark_size = m.size.clamp(0.0, 1.0);
        look.mark_margin = m.margin.clamp(0.0, 0.5);
        look.mark_opacity = m.opacity.clamp(0.0, 1.0);
    }
    look
}

/// A picture's mean color, from a sample of its pixels; mid grey for
/// none.
fn mean_of(picture: &slint::Image) -> slint::Color {
    let Some(pixels) = picture.to_rgba8() else {
        return slint::Color::from_rgb_u8(128, 128, 128);
    };
    let (mut sum, mut n) = ([0u64; 3], 0u64);
    for p in pixels.as_slice().iter().step_by(7) {
        sum[0] += u64::from(p.r);
        sum[1] += u64::from(p.g);
        sum[2] += u64::from(p.b);
        n += 1;
    }
    if n == 0 {
        return slint::Color::from_rgb_u8(128, 128, 128);
    }
    let [r, g, b] = sum.map(|v| (v / n) as u8);
    slint::Color::from_rgb_u8(r, g, b)
}

/// The frame on screen in the queue's view: whether Use current edit
/// has an edit to take, whether its set is the one being written, and
/// which set the module's left panel lights.
fn show_current(st: &State, app: &App, refs: &[Option<Ref>]) {
    let on_screen = st
        .current
        .filter(|_| st.views.view == View::Queue)
        .and_then(|c| Some((c, refs.get(c).copied().flatten()?)));
    app.set_queue_stale_current(on_screen.is_some_and(|(c, r)| stale_at(st, c, r)));
    app.set_queue_current_running(on_screen.is_some_and(|(_, r)| {
        st.work
            .queue_run
            .as_ref()
            .is_some_and(|run| run.entry == r.entry)
    }));
    app.set_queue_current_set(on_screen.map_or(-1, |(_, r)| r.entry as i32));
    // The module's right panel: PHOTO and SET.
    let entry = on_screen.and_then(|(_, r)| st.work.export_queue.get(r.entry));
    let photo = on_screen
        .and_then(|(c, _)| st.path_at(c))
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    app.set_queue_photo(photo.into());
    let failure = on_screen
        .and_then(|(_, r)| st.work.queue_failures.get(&r.id))
        .map(crate::panel::export_queue::Failure::said)
        .unwrap_or_default();
    app.set_queue_photo_failure(failure.into());
    // The file's size, once the frame is open and its queued edit's
    // picture is measured (`viewport::frame_on_show`).
    let (w, h) = (app.get_frame_width(), app.get_frame_height());
    let output = match entry {
        Some(e) if w > 0 && h > 0 && st.views.pick_pending.is_none() => {
            let (w, h) = crate::export::file_size(w as u32, h as u32, &e.sheet.settings());
            // The Export queue module's PHOTO: the file's size in pixels
            tr!("{w} × {h} px", w = w, h = h)
        }
        _ => String::new(),
    };
    app.set_queue_photo_output(output.into());
    let facts: Vec<crate::QueueFact> = entry
        .map(export_queue::facts)
        .unwrap_or_default()
        .into_iter()
        .map(|(label, value)| crate::QueueFact {
            label: label.into(),
            value: value.into(),
        })
        .collect();
    app.set_queue_set_facts(slint::ModelRc::new(slint::VecModel::from(facts)));
}

/// The frame on screen moved: what the queue's view says of it.
/// The tiles' marks are made again with it: opening a frame reads its
/// sidecar, and the tile says what the panel says of it.
pub(crate) fn current_moved(st: &State, app: &App) {
    if st.views.view == View::Queue {
        marks(st, app);
    } else if app.get_queue_current_set() >= 0 {
        show_current(st, app, &refs_of_cells(st));
    }
}

/// The grid's row of set `entry`'s first photo in the queue's view.
pub(crate) fn first_row_of(st: &State, entry: usize) -> Option<usize> {
    let refs = refs_of_cells(st);
    st.views.shown.iter().position(|&c| {
        refs.get(c)
            .copied()
            .flatten()
            .is_some_and(|r| r.entry == entry)
    })
}

/// Cell `c`'s edit on its file now, with its quarter turns and whether
/// its learned blend is seeded: none until its sidecar is read, a row
/// standing in for it holding no edit.
fn current_of(st: &State, c: usize) -> Option<(greycard_edit::Edit, u8, bool)> {
    let file = st.cells.get(c)?.file;
    if !crate::rows::file_is_loaded(st, file) {
        return None;
    }
    let edit = st.line(c)?.ready()?.clone();
    Some((edit, st.sidecars[file].turn, crate::rows::wants_seed(st, c)))
}

/// Whether cell `c`'s queued frame has been edited since it was
/// queued: its file's edit makes another picture than the queued one,
/// or its turn is not the queued one. False while the file's sidecar
/// is not read.
#[cfg(test)]
pub(crate) fn stale(st: &State, c: usize) -> bool {
    refs_of_cells(st)
        .get(c)
        .copied()
        .flatten()
        .is_some_and(|r| stale_at(st, c, r))
}

/// [`stale`], for cell `c` whose queued frame is at `r`.
fn stale_at(st: &State, c: usize, r: Ref) -> bool {
    let q = st
        .work
        .export_queue
        .get(r.entry)
        .and_then(|e| e.frames.get(r.frame));
    let (Some(q), Some((mut edit, turn, seed))) = (q, current_of(st, c)) else {
        return false;
    };
    // The learned blend an untouched raw takes from its ISO is a seed,
    // not an edit: it is laid on the panel as the frame opens, and on
    // the export as it is made, and never written to the sidecar. A
    // frame queued seeded and read back unseeded, or the other way, is
    // the same picture (§1056).
    let mut queued = q.edit.clone();
    if seed {
        edit.noise.learned_strength = queued.noise.learned_strength;
    }
    if q.seed_blend {
        queued.noise.learned_strength = edit.noise.learned_strength;
    }
    q.turn != turn || !same_picture(&queued, &edit)
}

/// Whether two edits make the same picture: equal, or apart only in
/// what reaches no pixel (the schema version and process an edit was
/// read or written at, a wait on the frame's shape, an adjustment's
/// name), as the develop key has it. A file read again from its
/// sidecar is the edit it was queued with, though its bookkeeping may
/// not be.
fn same_picture(a: &greycard_edit::Edit, b: &greycard_edit::Edit) -> bool {
    a == b || a.develop_key_with(&[], None) == b.develop_key_with(&[], None)
}

/// The queue's view listed with frames whose sidecars are not read yet
/// (a library's rows stand in for them): read, off the window's thread,
/// so their marks can tell which were edited since they were queued.
/// Asked once at a time; frames under an offline root are not read.
fn read_for_marks(st: &mut State, app: &App) {
    if st.views.view != View::Queue || cfg!(test) {
        return;
    }
    let keys: Vec<Key> = (0..st.cells.len())
        .filter(|&c| !crate::rows::file_is_loaded(st, st.cells[c].file))
        .filter_map(|c| st.key_of(c))
        .filter(|k| !st.views.queue_read_asked.contains(&k.path))
        .collect();
    if keys.is_empty() {
        return;
    }
    st.views
        .queue_read_asked
        .extend(keys.iter().map(|k| k.path.clone()));
    let app_weak = app.as_weak();
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        let (Some(app), Some(state), Some(worker)) = (
            app_weak.upgrade(),
            crate::STATE.with(|s| s.borrow().clone()),
            crate::WORKER.with(|w| w.borrow().clone()),
        ) else {
            return;
        };
        crate::rows::request(
            &state,
            &app,
            &worker,
            keys,
            crate::rows::Scope::File,
            crate::rows::Request::Requeue,
            Box::new(|state, app, _, _| marks(&state.borrow(), app)),
        );
    });
}

/// Use current edit, in the queue's view: each chosen tile's queued
/// frame takes the edit on its file now (and its turn and seed), so
/// the export is what the file shows. A frame of the set being written
/// is left as it is: the worker has it already. The sidecars are read
/// first where they are not.
pub(crate) fn use_current(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>) {
    let (chosen, keys): (Vec<(u64, usize)>, Vec<Key>) = {
        let st = state.borrow();
        if st.views.view != View::Queue {
            return;
        }
        let ids = ids_of_cells(&st);
        crate::panel::browser::chosen_frames(&st)
            .into_iter()
            .filter_map(|c| Some(((ids.get(c).copied().flatten()?, c), st.key_of(c)?)))
            .unzip()
    };
    if chosen.is_empty() {
        return;
    }
    crate::rows::request(
        state,
        app,
        worker,
        keys,
        crate::rows::Scope::Line,
        crate::rows::Request::Requeue,
        Box::new(move |state, app, worker, _| {
            let (taken, reopen) = {
                let mut st = state.borrow_mut();
                let taken = take_current(&mut st, &chosen);
                crate::panel::export_queue::keep(&st);
                marks(&st, app);
                let on = st.current;
                let reopen = (taken.updated > 0
                    && on.is_some_and(|c| chosen.iter().any(|&(_, k)| k == c)))
                .then_some(())
                .and_then(|_| crate::panel::browser::row_of(&st, on?));
                (taken, reopen)
            };
            // The frame on screen develops under the edit it now has.
            if let Some(row) = reopen {
                let mut st = state.borrow_mut();
                crate::panel::browser::open_row(&mut st, app, worker, row as i32, false);
            }
            say_taken(app, taken);
        }),
    );
}

/// What [`take_current`] did: the frames whose queued edit it set, and
/// those of the set being written it left.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Taken {
    pub(crate) updated: usize,
    pub(crate) running: usize,
}

/// The queued frames `chosen` (by id, with the cell each is) take their
/// files' edits now, where the sidecar is read and the edit differs.
pub(crate) fn take_current(st: &mut State, chosen: &[(u64, usize)]) -> Taken {
    let at = where_is(&st.work.export_queue);
    let running = st.work.queue_run.as_ref().map(|r| r.entry);
    let mut taken = Taken::default();
    for &(id, c) in chosen {
        let Some(&(e, f)) = at.get(&id) else {
            continue;
        };
        let Some((edit, turn, seed)) = current_of(st, c) else {
            continue;
        };
        let q = &mut st.work.export_queue[e].frames[f];
        if q.edit == edit && q.turn == turn {
            continue;
        }
        if Some(e) == running {
            taken.running += 1;
            continue;
        }
        q.edit = edit;
        q.turn = turn;
        q.seed_blend = seed;
        taken.updated += 1;
    }
    taken
}

fn say_taken(app: &App, taken: Taken) {
    let line = match (taken.updated, taken.running) {
        (0, 0) => tr!("The queued edit is already the current one."),
        (0, r) => tr!("Not updated: {n} photo is being exported now"
            | "Not updated: {n} photos are being exported now" % r),
        (n, 0) => {
            tr!("Queued edit updated for {n} photo" | "Queued edits updated for {n} photos" % n)
        }
        (n, r) => tr!(
            "Queued edits updated for {n} photos; {left}",
            n = n,
            left = tr!("{r} being exported now left as queued"
                | "{r} being exported now left as queued" % r)
        ),
    };
    app.set_status(line.into());
}

/// Open in Develop, in the queue's view: out of the view to the frame
/// on screen's folder, the frame open in Develop under its own edit,
/// where it can be changed (and then queued again, or its queued edit
/// set by Use current edit).
pub(crate) fn open_in_develop(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>) {
    {
        let mut st = state.borrow_mut();
        if st.views.view != View::Queue {
            return;
        }
        let Some(q) = st.current.and_then(|c| frame_of(&st, c)) else {
            return;
        };
        let key = Key::of(q.source.clone(), q.version.as_ref().map(|v| v.id.as_str()));
        let Some(dir) = q.source.parent().map(|d| d.to_path_buf()) else {
            return;
        };
        st.views.before_queue = Some(Before {
            view: View::Folder,
            listing: Some(crate::roots::Listing::Folder(dir)),
            frame: Some(key),
        });
    }
    leave(state, app, worker, Leave::Develop);
}

/// Frame `index` of the queue's running `set` was begun by the worker:
/// its tile's running bar, until it is done with.
pub(crate) fn began(st: &mut State, app: &App, set: &Arc<crate::queue::Set>, index: usize) {
    st.work.queue_busy = crate::panel::export_queue::id_in_run(st, set, index);
    marks(st, app);
}

/// Delete, or the frame menu's Remove from queue..., in the queue's
/// view: the chosen tiles' frames to be taken out of the queue, asked
/// first. Their files are not touched.
pub(crate) fn ask_out(st: &mut State, app: &App) {
    let ids = ids_of_cells(st);
    let out: Vec<u64> = crate::panel::browser::chosen_frames(st)
        .into_iter()
        .filter_map(|c| ids.get(c).copied().flatten())
        .collect();
    if out.is_empty() {
        tracing::info!("export queue: nothing chosen to take out");
        return;
    }
    crate::panel::collections::ask_queue_out(st, app, out);
}

/// Take the queued frames `out` (by id) out of their entries, where
/// they are now: one that has left the queue since (its set exported)
/// is passed over, said only in the log; an entry left with none is
/// dropped, the file is written, and the run, when one is going, kept
/// on its own entry. The running entry's frames are not taken out: the
/// run counts them by place.
pub(crate) fn take_out(st: &mut State, app: &App, out: &[u64]) {
    let at = where_is(&st.work.export_queue);
    let running = st.work.queue_run.as_ref().map(|r| r.entry);
    let mut by_entry: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    let (mut kept, mut gone) = (0, 0);
    for id in out {
        match at.get(id) {
            None => gone += 1,
            Some(&(e, _)) if Some(e) == running => kept += 1,
            Some(&(e, f)) => by_entry.entry(e).or_default().push(f),
        }
    }
    if kept > 0 {
        tracing::info!(
            "export queue: {} of the set being exported left in",
            crate::queue::frames(kept)
        );
    }
    if gone > 0 {
        tracing::info!(
            "export queue: {} had left the queue already",
            crate::queue::frames(gone)
        );
    }
    let mut taken = 0;
    // From the last entry back, so the places before stay as they were.
    for (&e, frames) in by_entry.iter_mut().rev() {
        frames.sort_unstable();
        frames.dedup();
        let Some(entry) = st.work.export_queue.get_mut(e) else {
            continue;
        };
        for &f in frames.iter().rev() {
            entry.frames.remove(f);
            taken += 1;
        }
        if entry.frames.is_empty() {
            st.work.export_queue.remove(e);
            if let Some(run) = st.work.queue_run.as_mut()
                && e < run.entry
            {
                run.entry -= 1;
            }
        }
    }
    if taken == 0 {
        return;
    }
    crate::panel::export_queue::keep(st);
    crate::panel::export_queue::show_queue(st, app);
    tracing::info!(
        "export queue: {} taken out; {}",
        crate::queue::frames(taken),
        export_queue::count_line(&st.work.export_queue)
    );
}

pub(crate) fn install(app: &App, state: &Rc<Shared>, worker: &Rc<Worker>) {
    app.set_grid_head_h(crate::grid::HEAD);
    show_count(&state.borrow(), app);
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_queue_view_picked(move || {
            if let Some(app) = app_weak.upgrade() {
                crate::roots::open_view(&state, &app, &worker, View::Queue);
            }
        });
    }
    // A set clicked in the module's left panel: its first photo
    // picked, which brings its section into sight.
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_queue_set_picked(move |entry| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let row = usize::try_from(entry)
                .ok()
                .and_then(|e| first_row_of(&state.borrow(), e));
            if let Some(row) = row {
                app.invoke_select(row as i32);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_export_looks_asked(move || {
            if let Some(app) = app_weak.upgrade() {
                looks_changed(&state.borrow(), &app);
            }
        });
    }
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_queue_leave(move |to| {
            if let Some(app) = app_weak.upgrade() {
                leave(&state, &app, &worker, Leave::of(&to));
            }
        });
    }
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_queue_use_current(move || {
            if let Some(app) = app_weak.upgrade() {
                use_current(&state, &app, &worker);
            }
        });
    }
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_queue_open_develop(move || {
            if let Some(app) = app_weak.upgrade() {
                open_in_develop(&state, &app, &worker);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_queue_menu_remove(move || {
            if let Some(app) = app_weak.upgrade() {
                ask_out(&mut state.borrow_mut(), &app);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::sheet::Sheet;
    use greycard_edit::{Edit, Sidecar};

    struct Setup {
        files: Vec<PathBuf>,
        app: App,
        state: Rc<Shared>,
        worker: Rc<Worker>,
        dir: crate::testing::Scratch,
    }

    /// A folder of `n` frames (empty files: nothing decodes them), each
    /// with a sidecar whose exposure is a tenth of its number, and a
    /// window with the grid up and the queue's file in the folder.
    fn setup(tag: &str, n: usize) -> Setup {
        let dir = crate::testing::scratch_dir(&format!("qv-{tag}"));
        let files: Vec<PathBuf> = (0..n)
            .map(|i| {
                let f = dir.join(format!("IMG_{i:04}.CR3"));
                std::fs::write(&f, b"").unwrap();
                let mut s = Sidecar::default();
                let mut e = Edit::default();
                e.light.exposure = 0.1 * i as f32;
                s.record(e);
                s.save(&f).unwrap();
                f
            })
            .collect();
        let app = crate::testing::window(0);
        app.window()
            .set_size(slint::LogicalSize::new(1400.0, 900.0));
        app.set_grid_open(true);
        let (state, worker) = crate::testing::state_for(&app, Vec::new());
        {
            let mut st = state.borrow_mut();
            st.window.write_sidecars = true;
            st.work.export_queue_file = Some(dir.join("config").join(export_queue::FILE));
        }
        Setup {
            dir,
            files,
            app,
            state,
            worker,
        }
    }

    fn teardown(s: Setup) {
        let Setup {
            dir,
            app,
            state,
            worker,
            ..
        } = s;
        drop(app);
        drop(worker);
        crate::testing::remove_scratch(state, &dir);
    }

    /// An entry of `frames` to `folder` (none for next to each original)
    /// under `format`, each frame's queued exposure one and a tenth of
    /// its number, its turn one more than its number, a third round.
    fn entry(s: &Setup, frames: &[usize], folder: Option<&str>, format: &str) -> Entry {
        Entry {
            queued: 1_790_000_000,
            folder: folder.map(PathBuf::from),
            preset: None,
            sheet: Sheet {
                format: format.into(),
                ..Sheet::default()
            },
            frames: frames
                .iter()
                .map(|&i| {
                    let mut edit = Edit::default();
                    edit.light.exposure = 1.0 + 0.1 * i as f32;
                    QueuedFrame {
                        source: s.files[i].clone(),
                        edit,
                        turn: (i % 3) as u8 + 1,
                        seed_blend: false,
                        version: None,
                        id: export_queue::fresh_id(),
                    }
                })
                .collect(),
        }
    }

    fn queue(s: &Setup, entries: Vec<Entry>) {
        let mut st = s.state.borrow_mut();
        st.work.export_queue = entries;
        crate::panel::export_queue::keep(&st);
        changed(&mut st, &s.app);
    }

    fn open(s: &Setup) {
        crate::roots::open_view(&s.state, &s.app, &s.worker, View::Queue);
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
    }

    /// The frames listed, by their number in the folder, in the grid's
    /// order.
    fn listed(s: &Setup) -> Vec<usize> {
        let st = s.state.borrow();
        st.views
            .shown
            .iter()
            .map(|&c| s.files.iter().position(|f| f == st.path_of(c)).unwrap())
            .collect()
    }

    fn heads(s: &Setup) -> Vec<(String, String, i32, i32)> {
        s.app
            .get_grid_heads()
            .iter()
            .map(|h| (h.text.to_string(), h.place.to_string(), h.count, h.row))
            .collect()
    }

    /// The sidecars on disk, every byte: what the queue's view must
    /// never change.
    fn sidecars_on_disk(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut all = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    if p != dir.join("config") {
                        stack.push(p);
                    }
                } else if p.extension().is_none_or(|x| x != "CR3") {
                    all.push((p.clone(), std::fs::read(&p).unwrap()));
                }
            }
        }
        all.sort();
        all
    }

    /// The id of the queued frame on screen.
    fn current_id(s: &Setup) -> Option<u64> {
        let st = s.state.borrow();
        ids_of_cells(&st).get(st.current?).copied().flatten()
    }

    /// The Export module (§1053): the strip foot's queue icon opens it
    /// from Develop, its badge counting the sets, the icon lit while it
    /// is on screen. Its bar is the queue's, with no way back and no
    /// filter's tabs; the strip's Develop leaves it, to the frame open
    /// before it.
    #[test]
    fn the_top_bar_s_queue_button_opens_the_export_module_and_the_strip_leaves_it() {
        let s = setup("button", 3);
        queue(
            &s,
            vec![
                entry(&s, &[0, 1], Some("/out/web"), "JPEG"),
                entry(&s, &[2], None, "PNG"),
            ],
        );
        crate::panel::export_queue::show_queue(&s.state.borrow(), &s.app);
        assert_eq!(s.app.get_export_queue_sets(), 2);
        s.app.invoke_workspace_asked("develop".into());
        crate::testing::settle(&s.app);
        crate::testing::click_id(&s.app, "TopBar::queue-button");
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        crate::testing::settle(&s.app);
        assert_eq!(s.state.borrow().views.view, View::Queue);
        assert_eq!(s.app.get_workspace(), "export");
        assert!(s.app.get_grid_open());
        let button = &crate::testing::all_by_id(&s.app, "TopBar::queue-button")[0];
        assert_eq!(button.accessible_checked(), Some(true), "lit in the module");
        assert_eq!(crate::testing::count_id(&s.app, "GridSheet::queue-back"), 0);
        assert_eq!(
            crate::testing::count_id(&s.app, "GridSheet::chosen-name"),
            0
        );
        assert_eq!(crate::testing::count_id(&s.app, "GridSheet::count-line"), 0);
        assert_eq!(
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(&s.app, "FilterTab")
                .count(),
            0,
            "no filter tabs over the queue"
        );
        s.app.invoke_workspace_asked("develop".into());
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        crate::testing::settle(&s.app);
        assert_ne!(s.state.borrow().views.view, View::Queue);
        assert!(!s.app.get_queue_view_on());
        assert_eq!(s.app.get_workspace(), "develop");
        let button = &crate::testing::all_by_id(&s.app, "TopBar::queue-button")[0];
        assert_eq!(button.accessible_checked(), Some(false));
        teardown(s);
    }

    /// Ctrl+Shift+X, pressed and let go.
    fn ctrl_shift_x(app: &App) {
        use slint::platform::{Key, WindowEvent};
        for key in [Key::Control, Key::Shift] {
            app.window()
                .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        }
        crate::testing::press(app, "X");
        for key in [Key::Shift, Key::Control] {
            app.window()
                .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
        }
    }

    /// Ctrl+Shift+X opens the Export module; again, or Escape, in it
    /// does nothing; the strip's Library leaves it for the grid.
    #[test]
    fn ctrl_shift_x_opens_the_export_module_and_escape_stays() {
        let s = setup("escape", 2);
        queue(&s, vec![entry(&s, &[0], None, "JPEG")]);
        crate::panel::export_queue::show_queue(&s.state.borrow(), &s.app);
        ctrl_shift_x(&s.app);
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        crate::testing::settle(&s.app);
        assert_eq!(s.app.get_workspace(), "export");
        let generation = s.state.borrow().views.view_generation;
        ctrl_shift_x(&s.app);
        crate::testing::press(&s.app, slint::platform::Key::Escape);
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        crate::testing::settle(&s.app);
        assert_eq!(s.app.get_workspace(), "export");
        assert_eq!(
            s.state.borrow().views.view_generation,
            generation,
            "not listed again"
        );
        s.app.invoke_workspace_asked("library".into());
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        crate::testing::settle(&s.app);
        assert!(!s.app.get_queue_view_on());
        assert_eq!(s.app.get_workspace(), "library");
        assert!(s.app.get_grid_open());
        teardown(s);
    }

    /// Every frame of two entries in the queue's order, under a heading
    /// for each set (§1053): its name (its format, and quality, with no
    /// preset), its last folder, its count. A frame queued twice is two
    /// tiles, and the strip, which reads the same rows, has them flat in
    /// that order. Sets that say the same are still a heading each.
    #[test]
    fn the_queue_view_lists_every_frame_under_its_set() {
        let s = setup("list", 3);
        let (web, beside) = (
            entry(&s, &[0, 1], Some("/out/web"), "JPEG"),
            entry(&s, &[2, 0], None, "PNG"),
        );
        let jpeg = crate::tr!(
            "JPEG quality {quality}",
            quality = web.sheet.settings().quality
        );
        assert_eq!(export_queue::name(&web), jpeg);
        assert_eq!(export_queue::name(&beside), "PNG");
        assert_eq!(heading_place(&web), ("web".to_string(), true));
        assert_eq!(
            heading_place(&beside),
            (crate::tr!("next to each original"), false)
        );
        let web_said = (jpeg.clone(), "web".to_string());
        let beside_said = ("PNG".to_string(), crate::tr!("next to each original"));
        queue(&s, vec![web, beside]);
        assert_eq!(
            export_queue::frame_count(&s.state.borrow().work.export_queue),
            4
        );
        open(&s);
        assert_eq!(s.state.borrow().views.view, View::Queue);
        assert!(s.app.get_queue_view_on());
        assert!(s.app.get_frozen(), "the view is not for editing");
        assert_eq!(listed(&s), [0, 1, 2, 0]);
        assert_eq!(
            heads(&s),
            [
                (web_said.0.clone(), web_said.1.clone(), 2, 0),
                (beside_said.0.clone(), beside_said.1.clone(), 2, 2)
            ]
        );
        let rows: Vec<i32> = s.app.get_grid_head_rows().iter().collect();
        assert_eq!(rows, [0, 2]);
        // The strip's rows: flat, in the queue's order, no heading
        // among them.
        let strip: Vec<String> = s
            .app
            .get_thumbs()
            .iter()
            .map(|t| t.name.to_string())
            .collect();
        assert_eq!(
            strip,
            [
                "IMG_0000.CR3",
                "IMG_0001.CR3",
                "IMG_0002.CR3",
                "IMG_0000.CR3"
            ]
        );
        // Down keeps the column: from the first run's second tile to
        // the second run's second, over the heading.
        s.app.invoke_select(1);
        s.app.invoke_grid_step(0, 1, 8, false);
        assert_eq!(s.app.get_selected(), 3);
        s.app.invoke_grid_step(0, -1, 8, false);
        assert_eq!(s.app.get_selected(), 1);
        // One column across: the last tile above the heading, and down
        // lands on the first below it.
        s.app.invoke_grid_step(0, 1, 1, false);
        assert_eq!(s.app.get_selected(), 2);
        // The Sort menu offers the queue's own order alone.
        assert_eq!(crate::sort::entries(&View::Queue), [None]);

        // The same sheet and folder: still a heading for each set, in
        // the queue's order.
        queue(
            &s,
            vec![
                entry(&s, &[0, 1], Some("/out/web"), "JPEG"),
                entry(&s, &[2], None, "PNG"),
                entry(&s, &[2], Some("/out/web"), "JPEG"),
            ],
        );
        relist(&s.state, &s.app, &s.worker);
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        assert_eq!(listed(&s), [0, 1, 2, 2]);
        assert_eq!(
            heads(&s),
            [
                (web_said.0.clone(), web_said.1.clone(), 2, 0),
                (beside_said.0, beside_said.1, 1, 2),
                (web_said.0, web_said.1, 1, 3)
            ]
        );
        teardown(s);
    }

    /// The Export module drawn to a PNG under
    /// `GREYCARD_WORKSPACE_CAPTURES`, as each workspace is, for a look
    /// at its headings without a screen; nothing without the variable.
    #[test]
    fn the_export_module_captured_when_asked() {
        let Some(dir) = std::env::var_os("GREYCARD_WORKSPACE_CAPTURES") else {
            return;
        };
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::testing::drawing_backend();
        let s = setup("capture", 3);
        let mut web = entry(
            &s,
            &[0, 1, 2, 0, 1],
            Some("/Users/me/Pictures/Exports/web"),
            "JPEG",
        );
        web.preset = Some("Web 2048".into());
        web.sheet.border = true;
        web.sheet.border_width = 3.0;
        web.sheet.border_color = "White".into();
        web.sheet.mark = crate::sheet::MARK_TEXT.into();
        web.sheet.mark_text = "© Greycard".into();
        web.sheet.mark_size = 30.0;
        web.sheet.mark_opacity = 70.0;
        queue(
            &s,
            vec![
                web,
                entry(&s, &[2, 1], None, "TIFF 16-bit"),
                entry(&s, &[0], Some("/Volumes/Card/insta"), "JPEG"),
            ],
        );
        crate::panel::export_queue::show_queue(&s.state.borrow(), &s.app);
        s.app.invoke_workspace_asked("export".into());
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        s.state.borrow_mut().launch.setup_ran = true;
        s.app.invoke_select(1);
        crate::testing::settle(&s.app);
        crate::testing::settle(&s.app);
        let shot = s.app.window().take_snapshot().expect("a drawing backend");
        image::RgbaImage::from_raw(shot.width(), shot.height(), shot.as_bytes().to_vec())
            .unwrap()
            .save(dir.join("export.png"))
            .unwrap();
        // A direct export's failures, past the eight rows that show.
        let failed = s.app.global::<crate::ExportFailedState>();
        let rows: Vec<crate::QueueFact> = (0..12)
            .map(|i| crate::QueueFact {
                label: format!("DSC_04{i:02}.NEF").into(),
                value: if i % 3 == 0 {
                    "File not found"
                } else {
                    "Disk full"
                }
                .into(),
            })
            .collect();
        failed.set_title(crate::panel::deliver::failed_title(12, 120).into());
        failed.set_rows(slint::ModelRc::new(slint::VecModel::from(rows)));
        failed.set_open(true);
        crate::testing::settle(&s.app);
        let shot = s.app.window().take_snapshot().expect("a drawing backend");
        image::RgbaImage::from_raw(shot.width(), shot.height(), shot.as_bytes().to_vec())
            .unwrap()
            .save(dir.join("export-failed.png"))
            .unwrap();
        failed.set_open(false);
        // The lightbox, As exported: the web set's tiles in their white
        // border with the mark, the others as they are.
        s.app.invoke_lightbox_enter();
        crate::testing::settle(&s.app);
        let thumbs = s.app.get_thumbs();
        for row in 0..thumbs.row_count() {
            let mut t = thumbs.row_data(row).unwrap();
            let (w, h) = if row % 2 == 0 { (300, 200) } else { (200, 300) };
            let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
            for (k, p) in buf.make_mut_slice().iter_mut().enumerate() {
                let y = (k as u32 / w * 80 / h) as u8;
                *p = slint::Rgba8Pixel {
                    r: 60 + y,
                    g: 90,
                    b: 120u8.wrapping_add((row as u8 % 5) * 20),
                    a: 255,
                };
            }
            t.big = slint::Image::from_rgba8(buf);
            t.pending = false;
            thumbs.set_row_data(row, t);
        }
        s.app.set_export_as_exported(true);
        s.app.invoke_export_looks_asked();
        s.app.set_lightbox_bar_up(true);
        crate::testing::settle(&s.app);
        crate::testing::settle(&s.app);
        let shot = s.app.window().take_snapshot().expect("a drawing backend");
        image::RgbaImage::from_raw(shot.width(), shot.height(), shot.as_bytes().to_vec())
            .unwrap()
            .save(dir.join("export-lightbox.png"))
            .unwrap();
        teardown(s);
    }

    /// The module's left panel lists the sets in run order with their
    /// counts and places; the set of the photo on screen is lit, a
    /// click on a set picks its first photo, and a set's × takes it off.
    #[test]
    fn the_left_panel_lists_the_sets_and_picks_one() {
        let s = setup("left", 3);
        queue(
            &s,
            vec![
                entry(&s, &[0, 1], Some("/out/web"), "JPEG"),
                entry(&s, &[2], None, "PNG"),
            ],
        );
        crate::panel::export_queue::show_queue(&s.state.borrow(), &s.app);
        open(&s);
        let rows: Vec<(String, String)> = s
            .app
            .get_export_queue_rows()
            .iter()
            .map(|r| (r.frames.to_string(), r.tag.to_string()))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("2 photos".to_string(), String::new()),
                ("1 photo".to_string(), String::new())
            ]
        );
        s.app.invoke_select(0);
        assert_eq!(s.app.get_queue_current_set(), 0);
        // The right panel: the photo, and its set's settings.
        assert_eq!(s.app.get_queue_photo(), "IMG_0000.CR3");
        let facts: Vec<(String, String)> = s
            .app
            .get_queue_set_facts()
            .iter()
            .map(|f| (f.label.to_string(), f.value.to_string()))
            .collect();
        assert_eq!(facts[0], ("Preset".to_string(), "None".to_string()));
        assert_eq!(facts[1].1, "JPEG, quality 92");
        assert!(facts.contains(&("Folder".to_string(), "/out/web".to_string())));
        s.app.invoke_queue_set_picked(1);
        assert_eq!(s.app.get_selected(), 2, "the second set's first photo");
        assert_eq!(s.app.get_queue_current_set(), 1);
        s.app.invoke_export_queue_remove(0);
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        assert_eq!(s.app.get_export_queue_rows().row_count(), 1);
        assert_eq!(s.state.borrow().work.export_queue.len(), 1);
        teardown(s);
    }

    /// As exported, in the module's lightbox: each tile takes its own
    /// set's border and watermark, and nothing is drawn with it off or
    /// out of the lightbox.
    #[test]
    fn as_exported_draws_each_set_s_border_and_mark() {
        let s = setup("as-exported", 3);
        let mut framed = entry(&s, &[0, 1], Some("/out/web"), "JPEG");
        framed.sheet.border = true;
        framed.sheet.border_width = 4.0;
        framed.sheet.border_color = "White".into();
        framed.sheet.mark = crate::sheet::MARK_TEXT.into();
        framed.sheet.mark_text = "© Me".into();
        framed.sheet.mark_position = "Top left".into();
        framed.sheet.mark_opacity = 50.0;
        queue(&s, vec![framed, entry(&s, &[2], None, "PNG")]);
        crate::panel::export_queue::show_queue(&s.state.borrow(), &s.app);
        open(&s);
        s.app.set_export_as_exported(true);
        s.app.invoke_export_looks_asked();
        assert_eq!(
            s.app.get_export_looks().row_count(),
            0,
            "not in the lightbox"
        );
        s.app.set_lightbox(true);
        s.app.invoke_export_looks_asked();
        let looks: Vec<crate::ExportLook> = s.app.get_export_looks().iter().collect();
        assert_eq!(looks.len(), 3);
        assert!((looks[0].border - 0.04).abs() < 1e-6);
        assert_eq!(
            looks[0].border_color,
            slint::Color::from_rgb_u8(255, 255, 255)
        );
        assert_eq!(looks[1].mark, "© Me");
        assert!(looks[1].mark_white);
        assert_eq!((looks[1].mark_col, looks[1].mark_row), (0, 0));
        assert!((looks[1].mark_opacity - 0.5).abs() < 1e-6);
        assert_eq!(looks[2].border, 0.0, "the other set has none");
        assert_eq!(looks[2].mark, "");
        s.app.set_export_as_exported(false);
        s.app.invoke_export_looks_asked();
        assert_eq!(s.app.get_export_looks().row_count(), 0, "switched off");
        teardown(s);
    }

    /// The running set's own Stop, in the module's left panel, lets the
    /// run go on to the next set; with no set being written it does
    /// nothing.
    #[test]
    fn a_set_s_stop_lets_the_run_go_on() {
        let s = setup("stop-set", 2);
        let mut st = s.state.borrow_mut();
        assert!(!crate::panel::export_queue::stop_set(&mut st), "no run");
        drop(st);
        teardown(s);
    }

    /// Delete over the chosen tiles asks, then takes those frames out of
    /// their entries, an emptied entry dropped, and writes the file; the
    /// files themselves are left. The frame menu's Remove from queue...
    /// is the right-clicked tile's when it is not in the selection.
    #[test]
    fn delete_takes_the_chosen_frames_out_of_the_queue() {
        let s = setup("out", 3);
        queue(
            &s,
            vec![
                entry(&s, &[0, 1], Some("/out/web"), "JPEG"),
                entry(&s, &[2], None, "PNG"),
            ],
        );
        open(&s);
        s.app.invoke_select(1);
        s.state.borrow_mut().views.picked = vec![1, 2];
        s.app.invoke_delete_asked("selection".into());
        assert!(s.app.get_collection_sheet_open());
        assert_eq!(
            s.app.get_collection_sheet_title(),
            "Remove 2 frames from the queue?"
        );
        s.app.invoke_collection_sheet_done();
        {
            let st = s.state.borrow();
            assert_eq!(
                st.work.export_queue.len(),
                1,
                "the emptied entry is dropped"
            );
            let left: Vec<&PathBuf> = st.work.export_queue[0]
                .frames
                .iter()
                .map(|f| &f.source)
                .collect();
            assert_eq!(left, [&s.files[0]]);
            let file = st.work.export_queue_file.clone().unwrap();
            assert_eq!(export_queue::load(&file), st.work.export_queue);
        }
        assert!(s.files.iter().all(|f| f.exists()), "no file is touched");
        assert_eq!(listed(&s), [0]);
        assert_eq!(s.app.get_export_queue_line(), "1 batch, 1 photo queued");
        assert_eq!(
            export_queue::frame_count(&s.state.borrow().work.export_queue),
            1
        );

        // The menu over a tile outside the selection: that tile alone.
        queue(
            &s,
            vec![
                entry(&s, &[0, 1], Some("/out/web"), "JPEG"),
                entry(&s, &[2], None, "PNG"),
            ],
        );
        relist(&s.state, &s.app, &s.worker);
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        s.app.invoke_select(0);
        s.app.invoke_frame_menu_asked(2);
        s.app.invoke_queue_menu_remove();
        assert_eq!(
            s.app.get_collection_sheet_title(),
            "Remove 1 frame from the queue?"
        );
        s.app.invoke_collection_sheet_done();
        assert_eq!(listed(&s), [0, 1]);
        assert_eq!(s.state.borrow().work.export_queue.len(), 1);
        teardown(s);
    }

    /// Edit... opens the Export dialog as Edit queued set on the set's
    /// own settings; Update set keeps the dialog's settings in the set
    /// and writes the queue, and the dialog closing puts back what it
    /// held, so its remembered settings never change. The set being
    /// written is locked.
    #[test]
    fn edit_queued_set_updates_the_set_and_leaves_the_dialog_s_own() {
        let s = setup("edit-set", 2);
        let mut web = entry(&s, &[0], Some("/out/web"), "JPEG");
        web.sheet.quality = 92.0;
        queue(&s, vec![web, entry(&s, &[1], None, "PNG")]);
        crate::panel::export_queue::show_queue(&s.state.borrow(), &s.app);
        open(&s);
        s.app.invoke_select(0);
        s.app.set_export_quality(50.0);
        s.app.set_export_format("TIFF 16-bit".into());
        s.app.invoke_export_queue_edit();
        assert!(s.app.get_export_open());
        assert!(s.app.get_export_editing());
        assert_eq!(s.app.get_export_editing_name(), "JPEG quality 92");
        assert_eq!(s.app.get_export_format(), "JPEG");
        assert_eq!(s.app.get_export_quality(), 92.0);
        s.app.set_export_quality(70.0);
        s.app.invoke_export_queue_update();
        s.app.set_export_open(false);
        // The window's `changed export-open`, which the event loop runs.
        s.app.invoke_export_edit_ended();
        {
            let st = s.state.borrow();
            assert_eq!(st.work.export_queue[0].sheet.quality, 70.0);
            assert_eq!(
                st.work.export_queue[0].folder.as_deref(),
                Some(Path::new("/out/web"))
            );
            assert_eq!(
                export_queue::load(&s.dir.join("config").join(export_queue::FILE)),
                st.work.export_queue,
                "written at once"
            );
            assert!(st.work.queue_editing.is_none());
        }
        assert!(!s.app.get_export_editing());
        assert_eq!(s.app.get_export_format(), "TIFF 16-bit", "the dialog's own");
        assert_eq!(s.app.get_export_quality(), 50.0);
        // The set being written: locked.
        s.state.borrow_mut().work.queue_run = Some(crate::panel::export_queue::Run {
            entry: 0,
            go_on: false,
            set: None,
            at: Vec::new(),
            done: vec![false; 1],
            failed: Vec::new(),
            left_behind: 0,
            whole: crate::panel::export_queue::Whole::new(),
            probe: 0,
            sent: Vec::new(),
        });
        s.app.invoke_export_queue_edit();
        assert!(!s.app.get_export_open());
        assert_eq!(
            s.app.get_status(),
            "Settings are locked while this set is exporting."
        );
        s.state.borrow_mut().work.queue_run = None;
        teardown(s);
    }

    /// A set dragged in the module's left panel moves in the queue,
    /// and so in the run, written at once; while the queue runs, the
    /// running set stays put and the sets waiting move among
    /// themselves only.
    #[test]
    fn a_set_dragged_moves_in_the_run() {
        let s = setup("reorder", 3);
        queue(
            &s,
            vec![
                entry(&s, &[0], None, "JPEG"),
                entry(&s, &[1], None, "PNG"),
                entry(&s, &[2], None, "TIFF 8-bit"),
            ],
        );
        let formats = |st: &State| -> Vec<String> {
            st.work
                .export_queue
                .iter()
                .map(|e| e.sheet.format.clone())
                .collect()
        };
        s.app.invoke_export_queue_moved(0, 2);
        {
            let st = s.state.borrow();
            assert_eq!(formats(&st), ["PNG", "TIFF 8-bit", "JPEG"]);
            assert_eq!(
                export_queue::load(&s.dir.join("config").join(export_queue::FILE)),
                st.work.export_queue,
                "written at once"
            );
        }
        assert_eq!(s.app.get_export_queue_first_movable(), 0);
        {
            let mut st = s.state.borrow_mut();
            st.work.queue_run = Some(crate::panel::export_queue::Run {
                entry: 0,
                go_on: false,
                set: None,
                at: Vec::new(),
                done: vec![false; 1],
                failed: Vec::new(),
                left_behind: 0,
                whole: crate::panel::export_queue::Whole::new(),
                probe: 0,
                sent: Vec::new(),
            });
            crate::panel::export_queue::show_queue(&st, &s.app);
        }
        assert_eq!(s.app.get_export_queue_first_movable(), 1);
        let movable: Vec<bool> = s
            .app
            .get_export_queue_rows()
            .iter()
            .map(|r| r.movable)
            .collect();
        assert_eq!(movable, [false, true, true]);
        s.app.invoke_export_queue_moved(0, 2);
        s.app.invoke_export_queue_moved(2, 0);
        assert_eq!(
            formats(&s.state.borrow()),
            ["PNG", "TIFF 8-bit", "JPEG"],
            "the running set stays put"
        );
        s.app.invoke_export_queue_moved(2, 1);
        assert_eq!(formats(&s.state.borrow()), ["PNG", "JPEG", "TIFF 8-bit"]);
        assert_eq!(s.state.borrow().work.queue_run.as_ref().unwrap().entry, 0);
        s.state.borrow_mut().work.queue_run = None;
        teardown(s);
    }

    /// A removal while the queue runs keeps the run on its own entry: an
    /// entry emptied before it moves it up, and its own frames are not
    /// taken out. A frame that left the queue while the confirm was up
    /// is passed over, and the rest still go.
    #[test]
    fn a_running_queue_keeps_its_entry_through_a_removal() {
        let s = setup("run", 3);
        queue(
            &s,
            vec![
                entry(&s, &[0], None, "JPEG"),
                entry(&s, &[1], None, "PNG"),
                entry(&s, &[2, 1], None, "TIFF"),
            ],
        );
        let mut st = s.state.borrow_mut();
        st.work.queue_run = Some(crate::panel::export_queue::Run {
            entry: 2,
            go_on: false,
            set: None,
            at: Vec::new(),
            done: vec![false; 2],
            failed: Vec::new(),
            left_behind: 0,
            whole: crate::panel::export_queue::Whole::new(),
            probe: 0,
            sent: Vec::new(),
        });
        let id = |st: &State, e: usize, f: usize| st.work.export_queue[e].frames[f].id;
        let (first, second, running) = (id(&st, 0, 0), id(&st, 1, 0), id(&st, 2, 0));
        take_out(&mut st, &s.app, &[first, running]);
        assert_eq!(st.work.export_queue.len(), 2);
        assert_eq!(st.work.queue_run.as_ref().unwrap().entry, 1);
        assert_eq!(
            st.work.export_queue[1].frames.len(),
            2,
            "the running entry is whole"
        );
        // One gone already (taken out above), one still there: the one
        // still there goes.
        take_out(&mut st, &s.app, &[first, second]);
        assert_eq!(st.work.export_queue.len(), 1);
        assert_eq!(st.work.queue_run.as_ref().unwrap().entry, 0);
        drop(st);
        teardown(s);
    }

    /// While its set runs, a frame that failed wears no exported mark on
    /// its tile, and one written does; at the set's end the failed frame
    /// has left the queue all the same.
    #[test]
    fn a_failed_frame_is_not_marked_exported_while_its_set_runs() {
        let s = setup("failed-mark", 3);
        queue(
            &s,
            vec![
                entry(&s, &[0, 1], None, "JPEG"),
                entry(&s, &[2], None, "PNG"),
            ],
        );
        open(&s);
        s.app.invoke_export_queue_run();
        let (failed, written) = {
            let st = s.state.borrow();
            let f = &st.work.export_queue[0].frames;
            (f[0].id, f[1].id)
        };
        let done = |index: usize, done: crate::queue::Done| {
            let (set, source, edit) = {
                let st = s.state.borrow();
                let run = st.work.queue_run.as_ref().unwrap();
                let f = &st.work.export_queue[run.entry].frames[run.at[index]];
                (
                    run.set.clone().unwrap(),
                    run.sent[index].clone(),
                    f.edit.clone(),
                )
            };
            crate::panel::deliver::deliver(
                &s.app,
                crate::worker::Outcome::SetFrameDone {
                    set,
                    index,
                    source,
                    edit,
                    version: None,
                    done,
                },
            );
        };
        // The tile's exported mark, found by the queued frame's id.
        let marked = |id: u64| {
            let st = s.state.borrow();
            let ids = ids_of_cells(&st);
            let row = st
                .views
                .shown
                .iter()
                .position(|&c| ids.get(c).copied().flatten() == Some(id))
                .expect("the photo has a tile");
            s.app.get_thumbs().row_data(row).unwrap().queue_done
        };
        done(
            0,
            crate::queue::Done::Failed {
                message: "too large".into(),
            },
        );
        done(
            1,
            crate::queue::Done::Exported {
                path: PathBuf::from("/nowhere/IMG_0001.jpg"),
                seconds: 1.0,
                note: None,
                left_out: Vec::new(),
                proof: Default::default(),
            },
        );
        assert!(!marked(failed), "a failed photo is not marked exported");
        assert!(marked(written), "a written photo is");
        let set = s
            .state
            .borrow()
            .work
            .queue_run
            .as_ref()
            .unwrap()
            .set
            .clone();
        let set = set.unwrap();
        let tally = set.tally();
        crate::panel::deliver::deliver(&s.app, crate::worker::Outcome::SetDone { set, tally });
        let st = s.state.borrow();
        assert!(
            st.work
                .export_queue
                .iter()
                .any(|e| e.frames.iter().any(|f| f.id == failed)),
            "the failed photo stays queued"
        );
        assert!(
            st.work
                .export_queue
                .iter()
                .all(|e| e.frames.iter().all(|f| f.id != written)),
            "the written one leaves"
        );
        assert!(st.work.queue_failures.contains_key(&failed));
        drop(st);
        marks(&s.state.borrow(), &s.app);
        let st = s.state.borrow();
        let ids = ids_of_cells(&st);
        let row = st
            .views
            .shown
            .iter()
            .position(|&c| ids.get(c).copied().flatten() == Some(failed));
        if let Some(row) = row {
            assert_eq!(
                s.app.get_thumbs().row_data(row).unwrap().queue_failed,
                "Failed"
            );
        }
        drop(st);
        teardown(s);
    }

    /// The Loupe on a queued frame develops the edit it was queued with
    /// at its queued turn, not its sidecar's; each edit key there, and
    /// in the grid, changes nothing and writes nothing; leaving the
    /// queue's view brings the sidecar's edit back.
    #[test]
    fn the_queue_loupe_is_the_queued_edit_and_frozen() {
        let s = setup("loupe", 2);
        queue(&s, vec![entry(&s, &[1], None, "JPEG")]);
        let before = sidecars_on_disk(&s.dir);
        open(&s);
        s.app.set_grid_open(false);
        s.app.invoke_select(0);
        {
            let mut st = s.state.borrow_mut();
            assert_eq!(st.current, Some(0));
            assert!(frozen(&st));
            assert!((st.develop.edit.light.exposure - 1.1).abs() < 1e-6);
            let held = st.develop.edit.clone();
            let job = crate::panel::browser::open_job(&mut st, &s.app, 0, held);
            let crate::worker::Job::Open { edit, turn, .. } = job else {
                panic!("an open");
            };
            assert!((edit.light.exposure - 1.1).abs() < 1e-6);
            assert_eq!(turn, 2);
            assert_eq!(crate::panel::edit::current_turn(&st), 2);
        }
        assert!(s.app.get_frozen());
        assert!((s.app.get_exposure() - 1.1).abs() < 1e-6);
        let unmoved = |s: &Setup| {
            let st = s.state.borrow();
            let f = st.file_of(0);
            assert_eq!(st.sidecars[f].turn, 0);
            assert!(st.sidecars[f].versions.is_empty());
            assert_eq!(st.sidecars[f].history.len(), 1);
            assert!((st.sidecars[f].current().light.exposure - 0.1).abs() < 1e-6);
            assert!((st.develop.edit.light.exposure - 1.1).abs() < 1e-6);
        };
        // A turn.
        crate::testing::press(&s.app, "]");
        unmoved(&s);
        // A paste, with settings on the clipboard (a copy reads, and is
        // allowed): no sheet, nothing laid on.
        s.app.invoke_copy_asked();
        assert!(s.state.borrow().sheets.clipboard.is_some());
        s.app.invoke_paste_asked();
        assert!(!s.app.get_sync_open());
        unmoved(&s);
        // An undo with nothing to undo, and a redo.
        s.app.invoke_undo();
        s.app.invoke_redo();
        unmoved(&s);
        // A new version, by its key and by the menu.
        s.app.invoke_version_new_asked(false, false);
        s.app.invoke_version_new_asked(true, true);
        unmoved(&s);
        // The same keys over the grid.
        s.app.set_grid_open(true);
        crate::testing::press(&s.app, "[");
        unmoved(&s);
        s.app.invoke_undo();
        unmoved(&s);
        s.app.set_grid_open(false);
        assert_eq!(sidecars_on_disk(&s.dir), before, "no sidecar written");
        // Leaving the view: the frame under its sidecar's edit again.
        crate::roots::open_listing(
            &s.state,
            &s.app,
            &s.worker,
            crate::roots::Listing::Files(s.files.clone()),
            crate::roots::Select::Row(1),
        );
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        s.app.invoke_select(1);
        {
            let st = s.state.borrow();
            assert!(!frozen(&st));
            assert_eq!(st.views.view, View::Folder);
            assert!((st.develop.edit.light.exposure - 0.1).abs() < 1e-6);
            assert!(st.views.grid_heads.is_empty());
        }
        assert!(!s.app.get_frozen());
        assert_eq!(sidecars_on_disk(&s.dir), before, "leaving wrote nothing");
        // Out of the view the same key turns the frame: what stopped it
        // above was the view, not the key.
        crate::testing::press(&s.app, "]");
        let st = s.state.borrow();
        assert_eq!(st.sidecars[st.file_of(1)].turn, 1);
        drop(st);
        teardown(s);
    }

    /// A slider moved on a folder's frame and the queue's view opened
    /// at once: the change is kept under the folder's view it
    /// was made in, and is there when the frame is opened again.
    #[test]
    fn a_change_made_just_before_the_queue_view_opens_is_kept() {
        let s = setup("leave", 2);
        queue(&s, vec![entry(&s, &[1], None, "JPEG")]);
        crate::roots::open_listing(
            &s.state,
            &s.app,
            &s.worker,
            crate::roots::Listing::Files(s.files.clone()),
            crate::roots::Select::Row(0),
        );
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        s.app.set_grid_open(false);
        s.app.invoke_select(0);
        s.app.set_exposure(0.7);
        s.app.invoke_queue_view_picked();
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        assert_eq!(s.state.borrow().views.view, View::Queue);
        let on_disk = Sidecar::load_as_file(&s.files[0]).unwrap().unwrap();
        assert!((on_disk.current().light.exposure - 0.7).abs() < 1e-6);
        crate::roots::open_listing(
            &s.state,
            &s.app,
            &s.worker,
            crate::roots::Listing::Files(s.files.clone()),
            crate::roots::Select::Row(0),
        );
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        s.app.invoke_select(0);
        assert!((s.state.borrow().develop.edit.light.exposure - 0.7).abs() < 1e-6);
        assert!((s.app.get_exposure() - 0.7).abs() < 1e-6);
        teardown(s);
    }

    /// A merge read of the queue's view (an index pass over its folder)
    /// keeps a frame queued twice on its own copy, as a relist does.
    #[test]
    fn a_merge_read_keeps_a_duplicate_on_its_own_copy() {
        let s = setup("merge", 2);
        queue(
            &s,
            vec![
                entry(&s, &[0, 1], Some("/out/web"), "JPEG"),
                entry(&s, &[0], None, "PNG"),
            ],
        );
        open(&s);
        // The first copy on screen, and both copies chosen.
        s.app.invoke_select(0);
        s.state.borrow_mut().views.picked = vec![0, 2];
        let first = current_id(&s).unwrap();
        let second = ids_of_cells(&s.state.borrow())[2].unwrap();
        // The queue's own entries reordered under it, as a merge read
        // lands on a changed listing: the PNG set first.
        s.state.borrow_mut().work.export_queue.swap(0, 1);
        assert!(crate::roots::refresh_view(&s.state, &s.app, &s.worker));
        assert!(crate::roots::land_sent(&s.state, &s.app, &s.worker) > 0);
        assert_eq!(listed(&s), [0, 0, 1]);
        assert_eq!(
            current_id(&s),
            Some(first),
            "the first copy, not the second"
        );
        assert_eq!(s.app.get_selected(), 1);
        let st = s.state.borrow();
        let ids = ids_of_cells(&st);
        let picked: Vec<Option<u64>> = st.views.picked.iter().map(|&c| ids[c]).collect();
        assert!(picked.contains(&Some(first)) && picked.contains(&Some(second)));
        drop(st);
        teardown(s);
    }

    /// Cull from the queue's Loupe and back onto another frame: that
    /// frame comes out under its queued edit and turn, read-only.
    #[test]
    fn a_cull_round_trip_lands_on_the_queued_edit() {
        let s = setup("cull", 2);
        queue(&s, vec![entry(&s, &[0, 1], None, "JPEG")]);
        let before = sidecars_on_disk(&s.dir);
        open(&s);
        s.app.set_grid_open(false);
        s.app.invoke_select(0);
        s.app.invoke_cull_toggled();
        assert!(s.state.borrow().culling.cull.is_some());
        s.app.invoke_step(1, false);
        s.app.invoke_cull_leave();
        {
            let st = s.state.borrow();
            assert!(st.culling.cull.is_none());
            assert_eq!(st.current, Some(1));
            assert!((st.develop.edit.light.exposure - 1.1).abs() < 1e-6);
            assert_eq!(crate::panel::edit::current_turn(&st), 2);
            assert!(frozen(&st));
        }
        crate::testing::press(&s.app, "]");
        assert_eq!(sidecars_on_disk(&s.dir), before, "no sidecar written");
        teardown(s);
    }

    /// Return in the queue's Loupe on the camera's picture goes to the
    /// queued frame as it will export, and stays in the view.
    #[test]
    fn return_in_the_loupe_stays_in_the_queue() {
        let s = setup("return", 2);
        queue(&s, vec![entry(&s, &[0, 1], None, "JPEG")]);
        open(&s);
        s.app.set_grid_open(false);
        s.app.invoke_select(0);
        crate::testing::cull_toggled(&s.app);
        assert!(s.state.borrow().culling.cull.is_some());
        crate::testing::press(&s.app, slint::platform::Key::Return);
        {
            let st = s.state.borrow();
            assert!(st.culling.cull.is_none());
            assert_eq!(st.views.view, View::Queue);
            assert_eq!(st.current, Some(0));
            assert!(frozen(&st));
        }
        teardown(s);
    }

    /// The Loupe over a queued frame has no tab bar: no develop tabs,
    /// and no Cull tab standing alone where the bar was. Out of the
    /// view the bar is back.
    #[test]
    fn no_tab_bar_over_a_frozen_frame() {
        let s = setup("tabs", 2);
        queue(&s, vec![entry(&s, &[0, 1], None, "JPEG")]);
        open(&s);
        s.app.set_grid_open(false);
        s.app.invoke_select(0);
        assert!(s.app.get_frozen());
        assert_eq!(crate::testing::count_id(&s.app, "App::panel-tabs"), 0);
        // Rating still works from the keys over the frozen frame.
        crate::testing::press(&s.app, "3");
        {
            let st = s.state.borrow();
            assert_eq!(st.sidecars[st.file_of(0)].meta.rating, 3);
        }
        crate::roots::open_listing(
            &s.state,
            &s.app,
            &s.worker,
            crate::roots::Listing::Files(s.files.clone()),
            crate::roots::Select::Row(1),
        );
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        s.app.set_grid_open(false);
        s.app.invoke_select(1);
        assert!(!s.app.get_frozen());
        assert_eq!(crate::testing::count_id(&s.app, WHY), 0);
        teardown(s);
    }

    /// The frame a list just landed opens on: a test's window has no
    /// device, so it is kept for the setup to open (as the launch's is).
    fn starts_on(s: &Setup) -> Option<PathBuf> {
        let st = s.state.borrow();
        st.launch.select_at_start.map(|c| st.path_of(c).clone())
    }

    /// The Export module's PHOTO, drawn over a frozen frame's panel.
    // The note that says why the panel will not edit a queued frame.
    const WHY: &str = "QueuePanel::queued-note";

    /// The Develop tab pressed in the queue's view, over a queued
    /// frame's frozen Loupe: out of the view, back on the folder's
    /// frame open before it, under its sidecar's edit, the tab bar
    /// there. The Loupe from a tile is still the frozen one.
    #[test]
    fn the_loupe_button_leaves_the_queue_for_the_frame_before() {
        let s = setup("back", 3);
        // Tall enough that the Light section's sliders are on screen
        // under the panel's sections above it.
        s.app
            .window()
            .set_size(slint::LogicalSize::new(1400.0, 1400.0));
        queue(&s, vec![entry(&s, &[0, 2], None, "JPEG")]);
        crate::roots::open_listing(
            &s.state,
            &s.app,
            &s.worker,
            crate::roots::Listing::Files(s.files.clone()),
            crate::roots::Select::Row(1),
        );
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        s.app.set_grid_open(false);
        s.app.invoke_select(1);
        assert!(!s.app.get_frozen());
        s.app.set_grid_open(true);
        s.app.invoke_queue_view_picked();
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        assert_eq!(s.state.borrow().views.view, View::Queue);
        s.app.set_grid_open(false);
        s.app.invoke_select(0);
        assert!(s.app.get_frozen());
        assert_eq!(
            crate::testing::count_id(&s.app, "LightSection::exposure"),
            0
        );
        assert_eq!(crate::testing::count_id(&s.app, WHY), 1);
        crate::testing::click_workspace_tab(&s.app, "develop");
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        assert_eq!(starts_on(&s), Some(s.files[1].clone()));
        s.app.invoke_select(1);
        {
            let st = s.state.borrow();
            assert_eq!(st.views.view, View::Folder);
            assert_eq!(st.files, s.files);
            assert_eq!(st.current.map(|c| st.path_of(c)), Some(&s.files[1]));
            assert!(!frozen(&st));
            assert!(st.views.queued_open.is_none());
            assert!((st.develop.edit.light.exposure - 0.1).abs() < 1e-6);
        }
        assert!(!s.app.get_grid_open());
        assert!(!s.app.get_frozen());
        assert!(!s.app.get_queue_view_on());
        assert_eq!(
            crate::testing::count_id(&s.app, "LightSection::exposure"),
            1
        );
        assert_eq!(crate::testing::count_id(&s.app, WHY), 0);
        teardown(s);
    }

    /// The folder held before, its frame chosen, opened in the grid.
    fn folder_on(s: &Setup, row: usize) {
        crate::roots::open_listing(
            &s.state,
            &s.app,
            &s.worker,
            crate::roots::Listing::Files(s.files.clone()),
            crate::roots::Select::Row(row),
        );
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        s.app.set_grid_open(true);
        s.app.invoke_select(row as i32);
    }

    /// With nothing open before the queue's view, either button leaves
    /// it to nothing open, never to a frozen frame; nothing of the
    /// queue's listing is left behind.
    #[test]
    fn nothing_open_before_the_queue_is_nothing_after() {
        let s = setup("none", 2);
        queue(&s, vec![entry(&s, &[0], None, "JPEG")]);
        let gone = |s: &Setup| {
            let st = s.state.borrow();
            assert_eq!(st.views.view, View::Folder);
            assert!(st.files.is_empty());
            assert!(st.current.is_none());
            assert!(st.views.collection_frames.is_none());
            assert!(st.views.queue_listed.is_none());
            drop(st);
            assert!(!s.app.get_frozen());
        };
        for (button, grid) in [("develop", false), ("library", true)] {
            // The queue the first view, or after nothing.
            open(&s);
            s.app.set_grid_open(false);
            s.app.invoke_select(0);
            assert!(s.app.get_frozen());
            crate::testing::click_workspace_tab(&s.app, button);
            crate::roots::land_sent(&s.state, &s.app, &s.worker);
            gone(&s);
            assert_eq!(s.app.get_grid_open(), grid, "{button}");
        }
        teardown(s);
    }

    /// The Library tab pressed in the queue's view leaves it to the
    /// grid of the folder open before, read again: a file written
    /// there meanwhile (an export beside its original) is in it.
    #[test]
    fn the_library_button_leaves_the_queue_for_the_folder_read_again() {
        let s = setup("lib", 2);
        queue(&s, vec![entry(&s, &[0], None, "JPEG")]);
        folder_on(&s, 1);
        open(&s);
        assert_eq!(s.state.borrow().views.view, View::Queue);
        let written = s.dir.join("IMG_0001-edited.jpg");
        std::fs::write(&written, b"").unwrap();
        crate::testing::click_workspace_tab(&s.app, "library");
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        assert_eq!(starts_on(&s), Some(s.files[1].clone()));
        {
            let st = s.state.borrow();
            assert_eq!(st.views.view, View::Folder);
            assert!(st.files.contains(&written), "{:?}", st.files);
            assert!(s.files.iter().all(|f| st.files.contains(f)));
        }
        assert!(s.app.get_grid_open());
        assert!(!s.app.get_frozen());
        teardown(s);
    }

    /// The Loupe pressed from the queue's grid: the grid stays until
    /// the list it goes back to is in, never the queue's frame first;
    /// and a list opened while that read is out takes the press with
    /// the read, so its landing shows no Loupe.
    #[test]
    fn the_way_back_waits_for_its_own_read() {
        let s = setup("wait", 2);
        queue(&s, vec![entry(&s, &[0], None, "JPEG")]);
        folder_on(&s, 1);
        open(&s);
        crate::testing::click_workspace_tab(&s.app, "develop");
        assert!(s.app.get_grid_open(), "no Loupe before the read lands");
        assert_eq!(s.state.borrow().views.view, View::Queue);
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        assert!(!s.app.get_grid_open());
        assert_eq!(s.state.borrow().views.view, View::Folder);
        // Overtaken.
        s.app.set_grid_open(true);
        open(&s);
        crate::testing::click_workspace_tab(&s.app, "develop");
        crate::roots::open_listing(
            &s.state,
            &s.app,
            &s.worker,
            crate::roots::Listing::Files(vec![s.files[0].clone()]),
            crate::roots::Select::Row(0),
        );
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        assert!(
            s.app.get_grid_open(),
            "the other list's landing is not the way back's"
        );
        assert_eq!(s.state.borrow().files, vec![s.files[0].clone()]);
        teardown(s);
    }

    /// A virtual copy on screen before the queue's view comes back as
    /// itself, not as its file's own frame.
    #[test]
    fn a_virtual_copy_comes_back_as_itself() {
        let s = setup("copy", 2);
        queue(&s, vec![entry(&s, &[0], None, "JPEG")]);
        folder_on(&s, 1);
        s.app.invoke_version_new_asked(false, false);
        s.app.invoke_collection_sheet_done();
        let key = {
            let st = s.state.borrow();
            let key = st.key_of(st.current.unwrap()).unwrap();
            assert!(key.version.is_some());
            key
        };
        open(&s);
        crate::testing::click_workspace_tab(&s.app, "library");
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        let st = s.state.borrow();
        assert_eq!(st.views.view, View::Folder);
        assert_eq!(
            st.launch.select_at_start.and_then(|c| st.key_of(c)),
            Some(key)
        );
        drop(st);
        teardown(s);
    }

    /// The queue's bar runs the queue: Export now, then Stop in its
    /// place while the run goes, Clear off; Stop stops the set being
    /// written, the run with it.
    #[test]
    fn the_queue_bar_runs_and_stops_the_queue() {
        let s = setup("bar-stop", 2);
        queue(
            &s,
            vec![entry(&s, &[0], None, "JPEG"), entry(&s, &[1], None, "PNG")],
        );
        crate::panel::export_queue::show_queue(&s.state.borrow(), &s.app);
        open(&s);
        crate::testing::settle(&s.app);
        assert_eq!(
            crate::testing::count_id(&s.app, "LibraryBar::queue-stop"),
            0
        );
        crate::testing::click_id(&s.app, "LibraryBar::queue-run");
        crate::testing::settle(&s.app);
        assert!(s.state.borrow().work.queue_run.is_some(), "the run began");
        assert_eq!(crate::testing::count_id(&s.app, "LibraryBar::queue-run"), 0);
        let clear = &crate::testing::all_by_id(&s.app, "LibraryBar::queue-clear")[0];
        assert_eq!(clear.accessible_enabled(), Some(false), "no Clear mid-run");
        crate::testing::click_id(&s.app, "LibraryBar::queue-stop");
        crate::testing::settle(&s.app);
        let set = s.state.borrow().work.exporting.clone().expect("a set");
        assert!(set.is_canceled());
        assert!(!s.state.borrow().work.queue_run.as_ref().unwrap().go_on);
        assert!(s.app.get_export_stopping());
        teardown(s);
    }

    /// Frames never edited, queued as the export sheet queues them (the
    /// one on screen from the panel), are not marked edited since they
    /// were queued once their files are read.
    #[test]
    fn untouched_frames_queued_are_not_marked_edited() {
        let s = setup("untouched", 3);
        for (p, _) in sidecars_on_disk(&s.dir) {
            std::fs::remove_file(p).unwrap();
        }
        crate::roots::open_listing(
            &s.state,
            &s.app,
            &s.worker,
            crate::roots::Listing::Files(s.files.clone()),
            crate::roots::Select::Row(0),
        );
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        s.app.invoke_select(0);
        let frames = {
            let mut st = s.state.borrow_mut();
            crate::panel::deliver::set_frames_of(&mut st, &s.app, &[0, 1, 2])
        };
        let entry = Entry {
            frames: frames
                .into_iter()
                .map(|(source, edit, turn, seed_blend, version)| QueuedFrame {
                    source,
                    edit,
                    turn,
                    seed_blend,
                    version,
                    id: export_queue::fresh_id(),
                })
                .collect(),
            ..entry(&s, &[], None, "JPEG")
        };
        queue(&s, vec![entry]);
        {
            let mut st = s.state.borrow_mut();
            st.work.export_queue =
                export_queue::load(&s.dir.join("config").join(export_queue::FILE));
        }
        open(&s);
        let mut st = s.state.borrow_mut();
        let cells: Vec<usize> = (0..st.cells.len()).collect();
        crate::rows::load_frames(&mut st, &s.app, &cells);
        for c in cells {
            assert!(current_of(&st, c).is_some(), "read");
            let r = refs_of_cells(&st)[c].unwrap();
            let q = &st.work.export_queue[r.entry].frames[r.frame];
            let (edit, turn, _) = current_of(&st, c).unwrap();
            assert_eq!(q.turn, turn, "turn of {c}");
            assert_eq!(q.edit, edit, "edit of {c}");
        }
        drop(st);
        teardown(s);
    }

    /// An untouched raw opened in Develop takes its ISO's learned blend
    /// as a seed, on the panel and its line, never in its sidecar:
    /// queued so, and read back without it, it is not marked edited.
    #[test]
    fn a_seeded_blend_is_not_an_edit_since_queued() {
        let s = setup("seeded", 2);
        for (p, _) in sidecars_on_disk(&s.dir) {
            std::fs::remove_file(p).unwrap();
        }
        crate::roots::open_listing(
            &s.state,
            &s.app,
            &s.worker,
            crate::roots::Listing::Files(s.files.clone()),
            crate::roots::Select::Row(0),
        );
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        s.app.invoke_select(0);
        let frames = {
            let mut st = s.state.borrow_mut();
            assert!(crate::rows::seed_landed(&mut st, 0, 0.5), "a seed to land");
            st.develop.edit.noise.learned_strength = 0.5;
            s.app.set_denoise_learned_strength(0.5);
            crate::panel::deliver::set_frames_of(&mut st, &s.app, &[0, 1])
        };
        assert_eq!(frames[0].1.noise.learned_strength, 0.5, "queued seeded");
        let entry = Entry {
            frames: frames
                .into_iter()
                .map(|(source, edit, turn, seed_blend, version)| QueuedFrame {
                    source,
                    edit,
                    turn,
                    seed_blend,
                    version,
                    id: export_queue::fresh_id(),
                })
                .collect(),
            ..entry(&s, &[], None, "JPEG")
        };
        queue(&s, vec![entry]);
        open(&s);
        let mut st = s.state.borrow_mut();
        let cells: Vec<usize> = (0..st.cells.len()).collect();
        crate::rows::load_frames(&mut st, &s.app, &cells);
        for c in cells {
            assert!(current_of(&st, c).is_some(), "read");
            assert!(!stale(&st, c), "{c} is not edited since queued");
        }
        drop(st);
        teardown(s);
    }

    /// A queued edit apart from its file's only in what reaches no
    /// pixel (the version it was written at, a wait on the frame's
    /// shape) is not marked edited since it was queued.
    #[test]
    fn bookkeeping_alone_is_not_an_edit_since_queued() {
        let s = setup("bookkeeping", 1);
        let mut edit = Sidecar::load_as_file(&s.files[0])
            .unwrap()
            .unwrap()
            .current()
            .clone();
        edit.version = 1;
        edit.frame_pending = true;
        let mut e = entry(&s, &[0], None, "JPEG");
        e.frames[0].edit = edit;
        e.frames[0].turn = 0;
        queue(&s, vec![e]);
        open(&s);
        let mut st = s.state.borrow_mut();
        crate::rows::load_frames(&mut st, &s.app, &[0]);
        assert!(current_of(&st, 0).is_some(), "read");
        assert!(!stale(&st, 0));
        st.work.export_queue[0].frames[0].edit.light.exposure += 0.5;
        assert!(stale(&st, 0), "a picture apart is");
        drop(st);
        teardown(s);
    }

    /// A queued frame whose file was edited since it was queued is
    /// marked so; Use current edit gives the chosen one its file's edit
    /// and turn, its mark going, the other's staying.
    #[test]
    fn use_current_edit_takes_the_file_s_edit() {
        let s = setup("use-current", 2);
        queue(&s, vec![entry(&s, &[0, 1], None, "JPEG")]);
        open(&s);
        s.app.invoke_select(0);
        {
            let mut st = s.state.borrow_mut();
            st.views.picked = vec![0];
            assert!(stale(&st, 0) && stale(&st, 1), "queued under other edits");
            marks(&st, &s.app);
        }
        assert!(s.app.get_thumbs().row_data(0).unwrap().queue_stale);
        assert!(s.app.get_queue_stale_current());
        s.app.invoke_queue_use_current();
        {
            let st = s.state.borrow();
            let q = &st.work.export_queue[0].frames[0];
            assert!(q.edit.light.exposure.abs() < 1e-6, "the file's edit");
            assert_eq!(q.turn, st.sidecars[st.cells[0].file].turn);
            assert!(!stale(&st, 0));
            assert!(stale(&st, 1), "not chosen, left as queued");
            assert_eq!(
                export_queue::load(&s.dir.join("config").join(export_queue::FILE)),
                st.work.export_queue
            );
        }
        let thumbs = s.app.get_thumbs();
        assert!(!thumbs.row_data(0).unwrap().queue_stale);
        assert!(thumbs.row_data(1).unwrap().queue_stale);
        assert!(!s.app.get_queue_stale_current());
        assert_eq!(s.app.get_status(), "Queued edit updated for 1 photo");
        teardown(s);
    }

    /// The set being written keeps its queued edits: the worker has
    /// them already.
    #[test]
    fn use_current_edit_leaves_the_set_being_written() {
        let s = setup("use-running", 2);
        queue(
            &s,
            vec![entry(&s, &[0], None, "JPEG"), entry(&s, &[1], None, "PNG")],
        );
        open(&s);
        let mut st = s.state.borrow_mut();
        st.work.queue_run = Some(crate::panel::export_queue::Run {
            entry: 0,
            go_on: false,
            set: None,
            at: Vec::new(),
            done: vec![false; 1],
            failed: Vec::new(),
            left_behind: 0,
            whole: crate::panel::export_queue::Whole::new(),
            probe: 0,
            sent: Vec::new(),
        });
        let ids = ids_of_cells(&st);
        let chosen: Vec<(u64, usize)> = (0..2).map(|c| (ids[c].unwrap(), c)).collect();
        let taken = take_current(&mut st, &chosen);
        assert_eq!(
            taken,
            Taken {
                updated: 1,
                running: 1
            }
        );
        let running = &st.work.export_queue[0].frames[0];
        assert!(
            (running.edit.light.exposure - 1.0).abs() < 1e-6,
            "as queued"
        );
        drop(st);
        teardown(s);
    }

    /// Open in Develop leaves the queue's view for the frame's folder,
    /// the frame open under its own edit, not the queued one.
    #[test]
    fn open_in_develop_opens_the_frame_under_its_own_edit() {
        let s = setup("to-develop", 3);
        queue(&s, vec![entry(&s, &[2], None, "JPEG")]);
        open(&s);
        s.app.invoke_select(0);
        assert!(s.app.get_frozen());
        s.app.invoke_queue_open_develop();
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        assert_eq!(starts_on(&s), Some(s.files[2].clone()));
        let st = s.state.borrow();
        assert_eq!(st.views.view, View::Folder);
        assert!(!frozen(&st));
        drop(st);
        assert!(!s.app.get_grid_open());
        assert!(!s.app.get_frozen());
        teardown(s);
    }

    /// The queue changed under a run: the view is listed again in place,
    /// the frame on screen and the set kept by the frame each tile is (a
    /// frame queued twice keeps its own copy), and the status line as it
    /// was; a queue emptied by the run leaves the finished line alone.
    #[test]
    fn a_relist_mid_run_keeps_the_selection_and_the_status() {
        let s = setup("relist", 2);
        queue(
            &s,
            vec![
                entry(&s, &[0, 1], Some("/out/web"), "JPEG"),
                entry(&s, &[0], None, "PNG"),
            ],
        );
        open(&s);
        // The second copy of frame 0, and frame 1, chosen.
        s.app.invoke_select(2);
        s.state.borrow_mut().views.picked = vec![1, 2];
        let dup = current_id(&s).unwrap();
        let other = ids_of_cells(&s.state.borrow())[1].unwrap();
        s.app.set_status("exporting 1 of 3: IMG_0000.jpg".into());
        // The first frame's set written and done with.
        {
            let mut st = s.state.borrow_mut();
            st.work.export_queue[0].frames.remove(0);
            changed(&mut st, &s.app);
        }
        relist(&s.state, &s.app, &s.worker);
        assert_eq!(listed(&s), [1, 0]);
        assert_eq!(current_id(&s), Some(dup), "the second copy, not the first");
        assert_eq!(s.app.get_selected(), 1);
        {
            let st = s.state.borrow();
            let ids = ids_of_cells(&st);
            let picked: Vec<Option<u64>> = st.views.picked.iter().map(|&c| ids[c]).collect();
            assert!(picked.contains(&Some(dup)) && picked.contains(&Some(other)));
        }
        assert_eq!(s.app.get_status(), "exporting 1 of 3: IMG_0000.jpg");
        // The run empties the queue: no "nothing queued" over its line.
        s.app
            .set_status("exported 3 photos in 2.0 s; the queue is done".into());
        {
            let mut st = s.state.borrow_mut();
            st.work.export_queue.clear();
            changed(&mut st, &s.app);
        }
        relist(&s.state, &s.app, &s.worker);
        assert!(listed(&s).is_empty());
        assert_eq!(
            s.app.get_status(),
            "exported 3 photos in 2.0 s; the queue is done"
        );
        teardown(s);
    }

    /// Entering the queue's view and opening a queued frame while crop
    /// mode is on puts crop mode down directly without a re-entrant
    /// borrow panic, resets the crop view and in-flight drag state, and
    /// opens the frozen frame untouched.
    #[test]
    fn opening_a_queued_frame_in_crop_mode_leaves_crop_without_panicking() {
        let s = setup("crop-open", 2);
        queue(&s, vec![entry(&s, &[0], None, "JPEG")]);
        let before = sidecars_on_disk(&s.dir);
        folder_on(&s, 0);
        s.app.set_grid_open(false);
        s.app.invoke_select(0);
        s.app.set_crop_mode(true);
        s.app.invoke_crop_toggled();
        s.app.set_crop_draw_armed(true);
        s.app.set_level_mode(true);
        s.app.set_guide_mode("Vertical".into());
        {
            let mut st = s.state.borrow_mut();
            st.develop.zoom = 2.0;
            st.develop.image_size = (800, 600);
            st.develop.crop_drag = Some(greycard_edit::geometry::Crop {
                x: 0.1,
                y: 0.1,
                w: 0.8,
                h: 0.8,
            });
            st.develop.crop_draw = Some((0.2, 0.2));
            st.develop.crop_start_due = true;
            st.develop.crop_fit_due = Some((s.files[0].clone(), None));
        }
        assert!(s.app.get_crop_mode());
        s.app.set_grid_open(true);
        s.app.invoke_queue_view_picked();
        crate::roots::land_sent(&s.state, &s.app, &s.worker);
        s.app.set_grid_open(false);
        s.app.invoke_select(0);
        assert!(!s.app.get_crop_mode(), "crop mode put down");
        assert!(!s.app.get_crop_draw_armed(), "crop draw disarmed");
        assert!(!s.app.get_level_mode(), "level mode put down");
        assert!(s.app.get_guide_mode().is_empty(), "guide mode put down");
        assert!(s.app.get_frozen());
        {
            let st = s.state.borrow();
            assert_eq!(st.current, Some(0));
            assert_eq!(st.develop.zoom, 0.0);
            assert_eq!(st.develop.image_size, (0, 0));
            assert!(st.develop.crop_drag.is_none());
            assert!(st.develop.crop_draw.is_none());
            assert!(!st.develop.crop_start_due);
            assert!(st.develop.crop_fit_due.is_none());
            assert!((st.develop.edit.light.exposure - 1.0).abs() < 1e-6);
        }
        assert_eq!(sidecars_on_disk(&s.dir), before, "no sidecar written");
        teardown(s);
    }

    /// The export queue's list is neither a place nor a screen of its
    /// own. Opening it from a folder's grid makes no stop, and back
    /// from it leaves it for the previous screen, Develop on the
    /// folder. Forward from there goes to the folder's grid, not the
    /// list.
    #[test]
    fn back_from_the_queue_s_list_leaves_it_for_the_folder() {
        use crate::panel::visited::{Module, Screen, screens};
        let s = setup("visited", 3);
        queue(&s, vec![entry(&s, &[0, 1], None, "JPEG")]);
        let land = |s: &Setup| {
            crate::roots::land_sent(&s.state, &s.app, &s.worker);
            crate::testing::settle(&s.app);
        };
        crate::panel::browser::open_folder(&s.state, &s.app, &s.worker, &s.dir);
        land(&s);
        let grid = Screen::default();
        let develop = Screen {
            module: Module::Develop,
            view: None,
        };
        s.app.invoke_select(1);
        s.app.invoke_workspace_asked("develop".into());
        crate::testing::settle(&s.app);
        s.app.invoke_workspace_asked("library".into());
        crate::testing::settle(&s.app);
        s.app.invoke_queue_view_picked();
        land(&s);
        assert_eq!(s.state.borrow().views.view, View::Queue);
        // This fork's queue is the Export module (§1053), which is
        // no screen of its own.
        assert_eq!(s.app.get_screen(), "export/");
        assert_eq!(
            screens(&s.state.borrow()),
            (vec![grid, develop], vec![], grid)
        );
        s.app.invoke_visit(true);
        land(&s);
        assert_ne!(s.state.borrow().views.view, View::Queue);
        assert_eq!(s.app.get_screen(), "develop/");
        assert_eq!(
            screens(&s.state.borrow()),
            (vec![grid], vec![grid], develop)
        );
        s.app.invoke_visit(false);
        land(&s);
        assert_ne!(s.state.borrow().views.view, View::Queue);
        assert_eq!(s.app.get_screen(), "library/grid");
        assert_eq!(
            screens(&s.state.borrow()),
            (vec![grid, develop], vec![], grid)
        );
        // Back to a Library view leaves the list too: this shows the
        // folder's lightbox, not the list's.
        s.app.invoke_library_view_to("lightbox".into());
        crate::testing::settle(&s.app);
        assert_eq!(s.app.get_screen(), "library/lightbox");
        s.app.invoke_library_view_to("grid".into());
        crate::testing::settle(&s.app);
        s.app.invoke_queue_view_picked();
        land(&s);
        assert_eq!(s.state.borrow().views.view, View::Queue);
        s.app.invoke_visit(true);
        land(&s);
        assert_ne!(s.state.borrow().views.view, View::Queue);
        assert_eq!(s.app.get_screen(), "library/lightbox");
        teardown(s);
    }
}
