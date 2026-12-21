//! The export queue in the window: Add to queue on the export sheet,
//! the sets listed and the count at the sheet's foot, a set's removal,
//! Export the queue and Clear.
//!
//! An entry is what Export would have sent at the moment it was queued
//! (the frames, each frame's edit, the sheet, the preset in use and the
//! folder), and running one is a set's export: `start_set_after` and the
//! worker's frames, with the status plate's Stop as its cancel. The
//! entries run in order, one set after the other; each frame done with
//! leaves its entry, and an entry with no frames left leaves the queue.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use crate::tr;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::export_queue::{self, Entry, QueuedFrame};
use crate::panel::browser::chosen_frames;
use crate::panel::deliver::{SetFrames, preset_in_use, pressed_frames, read_sheet};
use crate::worker::Worker;
use crate::{App, QueueRow, STATE, Shared, State, queue};

/// An entry of the queue on its way through the worker, while the
/// queue runs.
pub(crate) struct Run {
    /// The entry, by its place in the queue.
    pub(crate) entry: usize,
    /// The running set was stopped from its own job's row: the run goes
    /// on to the next entry, where any other stop ends it.
    pub(crate) go_on: bool,
    /// The set its frames were sent as; none while its files are still
    /// being looked for.
    pub(crate) set: Option<Arc<queue::Set>>,
    /// For each frame of the set, by its place in the set, its place in
    /// the entry (a frame whose file was not there was not sent).
    pub(crate) at: Vec<usize>,
    /// The entry's frames done with, by their place in it: written,
    /// skipped or failed. The rest stay queued.
    pub(crate) done: Vec<bool>,
    /// The ids of the entry's frames done with because they failed:
    /// their tiles are not marked exported while the set runs.
    pub(crate) failed: Vec<u64>,
    /// The frames of this run's earlier entries, and of this one, that
    /// were not there to send and were left queued.
    pub(crate) left_behind: usize,
    /// The run so far, across its entries: what the status line counts
    /// in, since a queue built a frame at a time is a set of one an
    /// entry.
    pub(crate) whole: Whole,
    /// Which look for the files this is, so a late answer to one the
    /// queue has since let go of is not taken for the current one.
    pub(crate) probe: u64,
    /// The names the set's frames were sent under, for a test to hand
    /// back as the worker would.
    #[cfg(test)]
    pub(crate) sent: Vec<PathBuf>,
}

/// A run of the queue across its entries: the frames sent in the sets
/// before this one, what they came to, when it began, and where they
/// went.
#[derive(Clone)]
pub(crate) struct Whole {
    pub(crate) before: usize,
    /// The sets done with before this one, for each set's place in the
    /// run ("Queue 2/3").
    pub(crate) sets: usize,
    pub(crate) tally: queue::Tally,
    pub(crate) started: std::time::Instant,
    pub(crate) places: Vec<String>,
}

impl Whole {
    pub(crate) fn new() -> Self {
        Self {
            before: 0,
            sets: 0,
            tally: queue::Tally::default(),
            started: std::time::Instant::now(),
            places: Vec::new(),
        }
    }

    /// `set`'s tally added in, the set done with.
    fn add(&mut self, set: &queue::Set, tally: &queue::Tally) {
        self.before += set.total;
        self.sets += 1;
        self.tally.exported += tally.exported;
        self.tally.skipped += tally.skipped;
        self.tally.canceled += tally.canceled;
        self.tally.failed.extend(tally.failed.iter().cloned());
        self.tally.parts.0 += tally.parts.0;
        self.tally.parts.1 += tally.parts.1;
        let place = set.place();
        if !self.places.contains(&place) {
            self.places.push(place);
        }
    }
}

/// The frames the queue's run is to send in all, while `set` is its
/// running set: those sent before it, its own, and every frame of the
/// entries after it. A frame later found not there, or taken out of the
/// queue, leaves the count as it is found.
fn run_total(st: &State, run: &Run, set: &queue::Set) -> usize {
    let after: usize = st
        .work
        .export_queue
        .iter()
        .skip(run.entry + 1)
        .map(|e| e.frames.len())
        .sum();
    run.whole.before + set.total + after
}

/// The id of frame `index` of `set`, when the set is the queue run's.
pub(crate) fn id_in_run(st: &State, set: &Arc<queue::Set>, index: usize) -> Option<u64> {
    let run = st.work.queue_run.as_ref().filter(|r| r.is(set))?;
    let at = *run.at.get(index)?;
    Some(st.work.export_queue.get(run.entry)?.frames.get(at)?.id)
}

/// The line while frame `index` of `set` is written: counted in the
/// set, as its job's name and bar are; the queue's popover counts the
/// run across its sets.
pub(crate) fn progress_line(set: &Arc<queue::Set>, index: usize, name: &str) -> String {
    queue::progress_line(index, set.total, name)
}

/// Where frame `index` of `set` stands, counted from 0, and of how
/// many: across the whole run when the set is the queue's, for the
/// export card's bar.
pub(crate) fn position(st: &State, set: &Arc<queue::Set>, index: usize) -> (usize, usize) {
    match st.work.queue_run.as_ref().filter(|r| r.is(set)) {
        Some(run) => (run.whole.before + index, run_total(st, run, set)),
        None => (index, set.total),
    }
}

impl Run {
    /// Whether `set` is this run's.
    fn is(&self, set: &Arc<queue::Set>) -> bool {
        self.set.as_ref().is_some_and(|s| Arc::ptr_eq(s, set))
    }
}

/// What the look for an entry's files found, off the window's thread:
/// a stale network mount can hang a stat for as long as it likes.
pub(crate) struct Found {
    /// Each frame, by its place in the entry: there to export, or not,
    /// and why.
    present: Vec<Presence>,
    /// The folder the entry goes to is there (or it goes beside each
    /// file).
    folder: bool,
    /// The watermark's PNG is there (or the mark is not an image).
    mark: bool,
}

/// What the look found of one queued frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Presence {
    /// The file is not there: left queued for a run when it is back.
    Absent,
    /// The file, and the version when the frame is one, are there.
    There,
    /// The file is there and its sidecar reads, and the version the
    /// frame is of is not in it: deleted since the frame was queued,
    /// with no line to export or to record on.
    Deleted,
    /// The file is there but whether the version is cannot be told (a
    /// sidecar that will not read, or none where the version was):
    /// left queued, as a file not there is, never taken for deleted.
    Unsure,
}

/// One queued frame as the look checks it: its file, the version it is
/// of, and the window's own answer on the version when it holds the
/// file read (the copy in memory is the truth then, and the disk is not
/// asked).
pub(crate) struct Check {
    source: PathBuf,
    version: Option<String>,
    held: Option<bool>,
}

/// Look for the frames `checks`, `folder` and the mark's `png`: off the
/// window's thread, since a stale mount can hang a stat, or a sidecar's
/// read, for as long as it likes.
fn look(checks: &[Check], folder: Option<&Path>, png: Option<&Path>) -> Found {
    Found {
        present: checks
            .iter()
            .map(|c| {
                if !c.source.is_file() {
                    return Presence::Absent;
                }
                match (&c.version, c.held) {
                    (None, _) => Presence::There,
                    (Some(_), Some(true)) => Presence::There,
                    (Some(_), Some(false)) => Presence::Deleted,
                    (Some(id), None) => version_presence(&c.source, id),
                }
            })
            .collect(),
        folder: folder.is_none_or(Path::is_dir),
        mark: png.is_none_or(Path::is_file),
    }
}

/// Whether version `id` is in the sidecar on disk beside `source`: only
/// a sidecar that reads and lacks the id says deleted; one that will not
/// read, or none at all, cannot tell. A read of the disk, so off the
/// window's thread.
pub(crate) fn version_presence(source: &Path, id: &str) -> Presence {
    match greycard_edit::Sidecar::load_as_file(source) {
        Ok(Some(s)) if s.version(id).is_some() => Presence::There,
        Ok(Some(_)) => Presence::Deleted,
        Ok(None) | Err(_) => Presence::Unsure,
    }
}

/// The watermark's PNG an entry needs, if its mark is an image.
fn mark_png(entry: &Entry) -> Option<PathBuf> {
    match entry.sheet.settings().watermark.map(|m| m.kind) {
        Some(crate::watermark::Kind::Image { path }) => Some(path),
        _ => None,
    }
}

/// The sets listed and the count at the sheet's foot: the set the
/// queue is on marked, its bin off.
pub(crate) fn show_queue(st: &State, app: &App) {
    app.set_export_queue_sets(st.work.export_queue.len() as i32);
    app.set_export_queue_running(st.work.queue_run.as_ref().is_some_and(|r| r.set.is_some()));
    app.set_export_queue_busy(st.work.queue_run.is_some());
    let run = st.work.queue_run.as_ref();
    let on = run.map(|r| r.entry);
    // Entry `i`'s place in the run, while one runs and the entry is the
    // running one or after it: the sets done with, then these.
    let tag = |i: usize| -> String {
        let Some(r) = run.filter(|r| i >= r.entry) else {
            return String::new();
        };
        let n = r.whole.sets + i - r.entry + 1;
        let of = r.whole.sets + st.work.export_queue.len() - r.entry;
        // An export queue's set's place in the queue's run
        tr!("Queue {n}/{of}", n = n, of = of)
    };
    // The running set's frames done with, of its own: written,
    // skipped, or failed.
    let done_here = run.map_or(0, |r| {
        r.done.iter().filter(|d| **d).count() + r.failed.len()
    });
    let rows: Vec<QueueRow> = st
        .work
        .export_queue
        .iter()
        .enumerate()
        .map(|(i, e)| QueueRow {
            name: export_queue::name(e).into(),
            frames: if on == Some(i) {
                tr!("{done} of {n}", done = done_here, n = e.frames.len())
            } else {
                let photos = tr!("{n} photo" | "{n} photos" % e.frames.len());
                match failed_in(st, e) {
                    0 => photos,
                    // A queued set kept for its photos that failed:
                    // "1 photo · 1 failed"
                    n => tr!("{photos} · {n} failed", photos = photos, n = n),
                }
            }
            .into(),
            failed: on != Some(i) && failed_in(st, e) > 0,
            folder: export_queue::place_shown(e).into(),
            running: on == Some(i),
            pending: on.is_some_and(|r| i > r),
            tag: tag(i).into(),
            movable: on.is_none_or(|r| i > r),
            progress: if on == Some(i) && !e.frames.is_empty() {
                done_here as f32 / e.frames.len() as f32
            } else {
                0.0
            },
        })
        .collect();
    app.set_export_queue_rows(ModelRc::new(VecModel::from(rows)));
    app.set_export_queue_first_movable(on.map_or(0, |r| r as i32 + 1));
    // What is queued; and while the queue runs, the popover's line of
    // how far the run has got across its sets, its bar under it.
    app.set_export_queue_line(export_queue::count_line(&st.work.export_queue).into());
    match run {
        Some(r) => {
            let left: usize = st
                .work
                .export_queue
                .iter()
                .skip(r.entry)
                .map(|e| e.frames.len())
                .sum();
            let (done, total) = (r.whole.before + done_here, r.whole.before + left);
            app.set_export_queue_run_line(
                tr!(
                    "{done} of {n} photo" | "{done} of {n} photos" % total,
                    done = done
                )
                .into(),
            );
            app.set_export_queue_progress(if total == 0 {
                -1.0
            } else {
                done as f32 / total as f32
            });
        }
        None => {
            app.set_export_queue_run_line("".into());
            app.set_export_queue_progress(-1.0);
        }
    }
    // The jobs list: the running set's place, and the sets to come.
    {
        let mut shown = st.work.jobs.queue.borrow_mut();
        shown.pending = run.map_or_else(Vec::new, |r| {
            st.work
                .export_queue
                .iter()
                .enumerate()
                .skip(r.entry + 1)
                .map(|(i, e)| (crate::jobs::entry_name(e), tag(i)))
                .collect()
        });
        if let Some(r) = run
            && let Some(set) = &r.set
            && !shown.tagged.iter().any(|(s, _)| Arc::ptr_eq(s, set))
        {
            shown.tagged.push((set.clone(), tag(r.entry)));
        }
    }
    st.work.jobs.show_rows(app);
    // The queue's view: its count, and its tiles' marks as the run goes.
    crate::panel::queue_view::show_count(st, app);
    crate::panel::queue_view::marks(st, app);
}

/// Write the queue now, as it is: every change is kept at once. While
/// an entry runs, the frames of it already done with are left out of
/// the file (not out of the entry, which the run still counts by
/// place), so a window closed or a crash mid-entry does not send them
/// again at the next run.
pub(crate) fn keep(st: &State) {
    let Some(path) = &st.work.export_queue_file else {
        return;
    };
    match &st.work.queue_run {
        Some(run) if run.done.iter().any(|d| *d) => {
            let mut queue = st.work.export_queue.clone();
            if let Some(entry) = queue.get_mut(run.entry) {
                let mut done = run.done.iter();
                entry
                    .frames
                    .retain(|_| !done.next().copied().unwrap_or(false));
                if entry.frames.is_empty() {
                    queue.remove(run.entry);
                }
            }
            export_queue::save(path, &queue);
        }
        _ => export_queue::save(path, &st.work.export_queue),
    }
}

/// The words for frames left queued because their files were not
/// there: "; 2 frames not there, left queued", or nothing.
fn left_behind(n: usize) -> String {
    match n {
        0 => String::new(),
        n => tr!("; {n} photo not there, left queued" | "; {n} photos not there, left queued" % n),
    }
}

/// The queue the last session left, read and shown at launch, never
/// run: `settings` is the settings file the queue sits beside, and
/// `write` whether this run may change it (not a snapshot or a batch
/// run).
pub(crate) fn open_at_launch(st: &mut State, app: &App, settings: Option<&Path>, write: bool) {
    let path = settings.map(export_queue::path_beside);
    st.work.export_queue = path.as_deref().map(export_queue::load).unwrap_or_default();
    st.work.export_queue_file = path.filter(|_| write);
    if !st.work.export_queue.is_empty() {
        tracing::info!(
            "export queue: {}, waiting",
            export_queue::count_line(&st.work.export_queue)
        );
    }
    show_queue(st, app);
}

/// Add to queue, the set's sidecars in hand: what Export would take
/// from `pressed` and `frames` now, into the folder the sheet's Folder
/// row shows or, with a subfolder on the sheet, into that beside each
/// frame, appended to the queue. Nothing is exported.
fn queue_pressed(state: &Rc<Shared>, app: &App, pressed: &crate::versions::Key, frames: &[usize]) {
    if state.borrow().work.export_choosing {
        return;
    }
    let Some((raw, _, frames, _)) = pressed_frames(state, app, pressed, frames) else {
        return;
    };
    let sheet = read_sheet(app);
    // A mark asked for with nothing to draw would fail every frame
    // when the queue runs: say so now and keep the sheet up.
    let settings = sheet.settings();
    if let Some(Err(e)) = settings.watermark.as_ref().map(|m| m.check()) {
        app.set_status(tr!("not queued: {why}", why = format!("{e:#}")).into());
        app.set_export_open(true);
        return;
    }
    // A profile file that does not serve would fail every frame too.
    if let Err(e) = settings.space.check() {
        tracing::warn!("{e:#}");
        app.set_status(tr!("not queued: {why}", why = format!("{e:#}")).into());
        app.set_export_open(true);
        return;
    }
    // A subfolder that is not one would stop the run; one that is
    // goes beside each frame, and none goes into the folder the
    // sheet's Folder row shows, as Export would.
    let sub = match sheet.subfolder() {
        Ok(sub) => sub,
        Err(e) => {
            app.set_status(tr!("not queued: {why}", why = e).into());
            app.set_export_open(true);
            return;
        }
    };
    let entry = entry_of(frames, sheet, preset_in_use(app));
    if entry.frames.is_empty() {
        app.set_status(tr!("nothing to queue").into());
        return;
    }
    let mut st = state.borrow_mut();
    // Whether the folder is still there is looked at when the queue
    // runs, which stops on one that is not.
    let folder = sub
        .is_none()
        .then(|| crate::panel::deliver::sheet_folder(&st, &raw));
    add(&mut st, app, Entry { folder, ..entry });
}

/// An entry of `frames` under `sheet`, its folder still to be named.
fn entry_of(frames: SetFrames, sheet: crate::sheet::Sheet, preset: Option<String>) -> Entry {
    Entry {
        queued: crate::panel::history::now(),
        folder: None,
        preset,
        sheet,
        frames: frames
            .into_iter()
            .map(|(source, edit, turn, seed_blend, version)| QueuedFrame {
                // Whole, since the queue outlives this run's working
                // directory: a folder opened by a relative path would
                // name nothing from the next launch's.
                source: std::path::absolute(&source).unwrap_or(source),
                edit,
                turn,
                seed_blend,
                version,
                id: export_queue::fresh_id(),
            })
            .collect(),
    }
}

/// Append `entry`, keep the file, and say where the queue stands.
pub(crate) fn add(st: &mut State, app: &App, entry: Entry) {
    st.work.export_choosing = false;
    let n = entry.frames.len();
    tracing::info!(
        "queued {} {}: {}",
        queue::frames(n),
        queue::place(
            entry.folder.as_deref(),
            entry.sheet.subfolder().ok().flatten().as_deref()
        ),
        entry.sheet.settings().describe()
    );
    st.work.export_queue.push(entry);
    crate::panel::queue_view::changed(st, app);
    keep(st);
    show_queue(st, app);
    app.set_status(
        tr!(
            "{n} photo queued; {sets} in the queue" | "{n} photos queued; {sets} in the queue" % n,
            sets = export_queue::sets(st.work.export_queue.len())
        )
        .into(),
    );
}

/// Export the queue: its entries in order, from the first.
pub(crate) fn run(st: &mut State, app: &App) {
    if st.work.exporting.is_some() || st.work.export_choosing || st.work.queue_run.is_some() {
        app.set_status(tr!("An export is already running; wait for it to finish.").into());
        return;
    }
    if st.work.export_queue.is_empty() {
        app.set_status(tr!("nothing queued").into());
        return;
    }
    // A run's own places in the queue, the last run's let go.
    st.work.jobs.queue.borrow_mut().tagged.clear();
    begin_at(st, app, 0, 0, Whole::new());
}

/// Look for the files of entry `index` (off the window's thread) and,
/// once they are found, send it as a set; past the last entry, the
/// run is over. `left_behind` counts the frames earlier entries left
/// queued for not being there.
fn begin_at(st: &mut State, app: &App, index: usize, left_behind: usize, whole: Whole) {
    let Some(entry) = st.work.export_queue.get(index) else {
        // Past the last entry with nothing sent since the last set: the
        // run's whole said, as a set's end says it, its frames not there
        // with it; with nothing sent at all, the status line's why.
        if let Some(run) = st.work.queue_run.take() {
            show_queue(st, app);
            let said = if run.whole.before > 0 {
                let place = match run.whole.places.as_slice() {
                    [one] => one.clone(),
                    _ => String::new(),
                };
                let line = queue::finished_line(
                    &run.whole.tally,
                    run.whole.before,
                    &place,
                    run.whole.started.elapsed().as_secs_f64(),
                );
                let left = if st.work.export_queue.is_empty() {
                    tr!("the queue is done")
                } else {
                    tr!(
                        "{left} left in the queue",
                        left = export_queue::count_line(&st.work.export_queue)
                    )
                };
                let said = tr!(
                    "{line}{behind}; {left}",
                    line = line,
                    behind = self::left_behind(left_behind),
                    left = left
                );
                tracing::info!("export queue done: {said}");
                said
            } else {
                app.get_status().to_string()
            };
            // Nothing sent is no plain success: its tally exported none.
            let held = !crate::panel::deliver::plain(&run.whole.tally) || left_behind > 0;
            crate::panel::deliver::ended(st, app, &said, held);
        }
        show_queue(st, app);
        return;
    };
    let checks: Vec<Check> = entry
        .frames
        .iter()
        .map(|f| Check {
            source: f.source.clone(),
            version: f.version.as_ref().map(|v| v.id.clone()),
            // The window's copy of the sidecar, where it holds the file
            // read, says whether the version is there; the thread reads
            // the disk for the rest.
            held: f.version.as_ref().and_then(|v| {
                let file = st.file_by_path(&f.source)?;
                crate::rows::file_is_loaded(st, file)
                    .then(|| st.sidecars[file].version(&v.id).is_some())
            }),
        })
        .collect();
    let folder = entry.folder.clone();
    let png = mark_png(entry);
    st.work.queue_probes += 1;
    let probe = st.work.queue_probes;
    st.work.queue_run = Some(Run {
        entry: index,
        go_on: false,
        set: None,
        at: Vec::new(),
        done: vec![false; checks.len()],
        failed: Vec::new(),
        left_behind,
        whole,
        probe,
        #[cfg(test)]
        sent: Vec::new(),
    });
    show_queue(st, app);
    crate::panel::deliver::say_on_the_way(st, app, tr!("looking for the queued files..."));
    // A test answers at once; the window asks a thread, whose answer
    // comes back through the event loop.
    if cfg!(test) {
        #[cfg(test)]
        if tests::HOLD_LOOK.get() {
            return;
        }
        let found = look(&checks, folder.as_deref(), png.as_deref());
        found_files(st, app, probe, found);
        return;
    }
    let weak = app.as_weak();
    std::thread::spawn(move || {
        let found = look(&checks, folder.as_deref(), png.as_deref());
        let _ = weak.upgrade_in_event_loop(move |app| {
            if let Some(state) = STATE.with(|s| s.borrow().clone()) {
                found_files(&mut state.borrow_mut(), &app, probe, found);
            }
        });
    });
}

/// What the look for the running entry's files found: the entry sent
/// as a set of the frames that are there, the rest left queued; or the
/// run stopped, the entry whole, when its folder or its watermark's PNG
/// is not there.
fn found_files(st: &mut State, app: &App, probe: u64, found: Found) {
    let Some(run) = st
        .work
        .queue_run
        .as_ref()
        .filter(|r| r.probe == probe && r.set.is_none())
    else {
        return;
    };
    let (index, mut left) = (run.entry, run.left_behind);
    let Some(entry) = st.work.export_queue.get(index) else {
        st.work.queue_run = None;
        show_queue(st, app);
        return;
    };
    let stop = |st: &mut State, why: String| {
        st.work.queue_run = None;
        show_queue(st, app);
        tracing::warn!("export queue stopped: {why}");
        let line = tr!(
            "the queue stopped: {why}; {left} left in the queue",
            why = why,
            left = export_queue::count_line(&st.work.export_queue)
        );
        crate::panel::deliver::ended(st, app, &line, true);
    };
    // An export begun while the files were looked for has the worker.
    if st.work.exporting.is_some() {
        stop(st, tr!("another export began"));
        return;
    }
    if !found.folder {
        let folder = entry.folder.clone().unwrap_or_default();
        stop(st, tr!("{folder} is not there", folder = folder.display()));
        return;
    }
    if !found.mark {
        let png = mark_png(entry).unwrap_or_default();
        stop(
            st,
            tr!("Watermark image not found: {file}", file = png.display()),
        );
        return;
    }
    // Sent under the window's own name for a frame in the list (the
    // list may hold it by a relative path), so the worker knows its
    // open file and the history its row.
    let listed: std::collections::HashMap<PathBuf, &PathBuf> = st
        .files
        .iter()
        .filter_map(|p| std::path::absolute(p).ok().map(|a| (a, p)))
        .collect();
    let (mut frames, mut at, mut missing) = (Vec::new(), Vec::new(), Vec::new());
    let mut failures: Vec<u64> = Vec::new();
    let mut deleted: Vec<usize> = Vec::new();
    let mut deleted_names: Vec<String> = Vec::new();
    for (i, (f, presence)) in entry.frames.iter().zip(&found.present).enumerate() {
        match presence {
            Presence::There => {
                let source = listed
                    .get(&f.source)
                    .map(|p| (*p).clone())
                    .unwrap_or_else(|| f.source.clone());
                frames.push((
                    source,
                    f.edit.clone(),
                    f.turn,
                    f.seed_blend,
                    f.version.clone(),
                ));
                at.push(i);
            }
            // A version deleted since the entry was queued has no line to
            // export or to record on: left out, and said, rather than
            // written from the edit the entry stored.
            Presence::Deleted => {
                let name = queue::label_of(&f.source, f.version.as_ref());
                tracing::warn!("export queue: {name} was deleted; not exported");
                deleted.push(i);
                deleted_names.push(name);
            }
            // Offline or gone, or a version whose sidecar cannot say:
            // kept, for a run when it is back.
            Presence::Absent | Presence::Unsure => {
                tracing::warn!(
                    "export queue: {} is not there; left queued",
                    queue::label_of(&f.source, f.version.as_ref())
                );
                missing.push(queue::label_of(&f.source, f.version.as_ref()));
                failures.push(f.id);
            }
        }
    }
    left += missing.len();
    // A file not there fails as any frame can: marked, and kept.
    for id in failures {
        st.work.queue_failures.insert(
            id,
            Failure {
                missing: true,
                reason: String::new(),
            },
        );
    }
    // A subfolder the sheet was queued with that no longer reads as
    // one (a file edited by hand) goes beside each file, as an entry
    // with no folder always has.
    let (folder, sub, settings, on_exists, preset, name) = (
        entry.folder.clone(),
        entry.sheet.subfolder().ok().flatten(),
        entry.sheet.settings(),
        entry.sheet.on_exists(),
        entry.preset.clone(),
        entry.sheet.name.clone(),
    );
    // The deleted versions out of the entry, and the places of the rest
    // moved up with them; the entry's own fields were read above. An
    // entry with nothing left in it goes with them, so it does not
    // stand in the queue with no frame to run.
    let mut emptied = false;
    if !deleted.is_empty() {
        if let Some(entry) = st.work.export_queue.get_mut(index) {
            for &i in deleted.iter().rev() {
                entry.frames.remove(i);
            }
            emptied = entry.frames.is_empty();
        }
        if emptied {
            st.work.export_queue.remove(index);
        }
        for a in &mut at {
            *a -= deleted.iter().filter(|&&d| d < *a).count();
        }
        if let Some(run) = st.work.queue_run.as_mut() {
            run.done = vec![false; run.done.len() - deleted.len()];
        }
        crate::panel::queue_view::changed(st, app);
        keep(st);
    }
    let deleted = match deleted_names.as_slice() {
        [] => None,
        names => Some(tr!(
            "{names} was deleted; not exported"
                | "{names} were deleted; not exported" % names.len(),
            names = crate::panel::deliver::listed(names)
        )),
    };
    // Joined onto a line that says more, after its own words.
    let deleted_said = deleted
        .as_ref()
        .map(|d| format!("; {d}"))
        .unwrap_or_default();
    if frames.is_empty() {
        let said = if missing.is_empty() {
            deleted.unwrap_or_default()
        } else {
            tr!(
                "{names} not there; left queued{deleted}",
                names = crate::panel::deliver::listed(&missing),
                deleted = deleted_said
            )
        };
        app.set_status(said.into());
        // The next entry: at this place when this one went with its
        // deleted versions, after it otherwise.
        let whole = st
            .work
            .queue_run
            .as_ref()
            .map_or_else(Whole::new, |r| r.whole.clone());
        begin_at(
            st,
            app,
            if emptied { index } else { index + 1 },
            left,
            whole,
        );
        return;
    }
    let count = frames.len();
    let after = st.work.export_queue.len() - index - 1;
    #[cfg(test)]
    let sent: Vec<PathBuf> = frames.iter().map(|f| f.0.clone()).collect();
    let stems = crate::panel::deliver::set_stems(st, &frames, &name);
    let set = crate::panel::deliver::Pending {
        frames,
        folder,
        sub,
        settings,
        preset,
        stems,
    };
    if let Some(run) = st.work.queue_run.as_mut() {
        run.at = at;
        run.left_behind = left;
        #[cfg(test)]
        {
            run.sent = sent;
        }
    }
    let set = crate::panel::deliver::start_or_ask(st, app, set, on_exists);
    // Files of its names are there: the sheet asks, and its answer
    // brings the set or ends the run (`asked`).
    if set.is_none() && st.work.export_pending.is_some() {
        show_queue(st, app);
        return;
    }
    let Some(set) = set else {
        st.work.queue_run = None;
        show_queue(st, app);
        return;
    };
    if let Some(run) = st.work.queue_run.as_mut() {
        run.set = Some(set);
    }
    show_queue(st, app);
    // The card counts; what was left out is the status line's, where
    // it stays to be read.
    app.set_export_line(
        tr!(
            "exporting {n} photo from the queue, {sets} after it...{deleted}"
                | "exporting {n} photos from the queue, {sets} after it...{deleted}" % count,
            sets = export_queue::sets(after),
            deleted = ""
        )
        .into(),
    );
    if let Some(deleted) = deleted {
        app.set_status(deleted.into());
    }
}

/// The sheet asking about files already there has its answer, for a
/// set that was the run's: the set as sent, or none for Cancel (or a
/// set that could not start), which ends the run with everything left
/// queued. Nothing for a set that was not the queue's.
pub(crate) fn asked(st: &mut State, app: &App, set: Option<Arc<queue::Set>>) {
    let Some(run) = st.work.queue_run.as_mut().filter(|r| r.set.is_none()) else {
        return;
    };
    match set {
        Some(set) => run.set = Some(set),
        None => st.work.queue_run = None,
    }
    show_queue(st, app);
}

/// Frame `index` of `set` came back; `ran` when it was begun, not
/// passed over by a cancel, and `failed` with why when it failed. A
/// frame written or skipped is done with, and the file says so at
/// once; one that failed stays queued, marked with why until it goes
/// out or the window closes (§1019).
pub(crate) fn frame_done(
    st: &mut State,
    set: &Arc<queue::Set>,
    index: usize,
    ran: bool,
    failed: Option<&str>,
) {
    let id = id_in_run(st, set, index);
    if let Some(run) = st.work.queue_run.as_mut()
        && run.is(set)
        && ran
        && let Some(&i) = run.at.get(index)
        && let Some(d) = run.done.get_mut(i)
    {
        match (failed, id) {
            (Some(reason), Some(id)) => {
                run.failed.push(id);
                st.work.queue_failures.insert(
                    id,
                    Failure {
                        missing: false,
                        reason: reason.to_string(),
                    },
                );
            }
            _ => {
                *d = true;
                if let Some(id) = id {
                    st.work.queue_failures.remove(&id);
                }
                keep(st);
            }
        }
    }
    if st.work.queue_busy.is_some() && st.work.queue_busy == id {
        st.work.queue_busy = None;
    }
}

/// `set` is finished, its finished line `line`: when it was the
/// queue's, what is left of its entry stays queued, and the next entry
/// goes unless the set was stopped.
pub(crate) fn set_done(
    st: &mut State,
    app: &App,
    set: &Arc<queue::Set>,
    tally: &queue::Tally,
    line: &str,
) {
    let Some(run) = st.work.queue_run.as_ref().filter(|r| r.is(set)) else {
        return;
    };
    // The finished line counts the whole run, as its progress did.
    let total = run_total(st, run, set);
    let Some(mut run) = st.work.queue_run.take() else {
        return;
    };
    tracing::debug!("export queue: set of entry {} done: {line}", run.entry);
    run.whole.add(set, tally);
    let place = match run.whole.places.as_slice() {
        [one] => one.clone(),
        _ => String::new(),
    };
    let line = &queue::finished_line(
        &run.whole.tally,
        total,
        &place,
        run.whole.started.elapsed().as_secs_f64(),
    );
    let mut next = run.entry + 1;
    if let Some(entry) = st.work.export_queue.get_mut(run.entry) {
        let mut done = run.done.iter();
        entry
            .frames
            .retain(|_| !done.next().copied().unwrap_or(false));
        if entry.frames.is_empty() {
            st.work.export_queue.remove(run.entry);
            next = run.entry;
        }
    }
    crate::panel::queue_view::changed(st, app);
    keep(st);
    show_queue(st, app);
    let behind = left_behind(run.left_behind);
    let held =
        !crate::panel::deliver::plain(&run.whole.tally) || run.left_behind > 0 || set.is_canceled();
    // Stopped: the run ends, the rest left queued; unless the stop was
    // the set's own job's, which ends that set alone.
    if set.is_canceled() && !run.go_on {
        let left = match st.work.export_queue.len() {
            0 => tr!("nothing left in the queue"),
            _ => tr!(
                "{left} left in the queue",
                left = export_queue::count_line(&st.work.export_queue)
            ),
        };
        let said = tr!(
            "{line}{behind}; {left}",
            line = line,
            behind = behind,
            left = left
        );
        crate::panel::deliver::ended(st, app, &said, held);
        return;
    }
    if next >= st.work.export_queue.len() {
        let end = if st.work.export_queue.is_empty() {
            tr!("Export queue complete.")
        } else {
            tr!(
                "{left} left in the queue",
                left = export_queue::count_line(&st.work.export_queue)
            )
        };
        let said = tr!(
            "{line}{behind}; {left}",
            line = line,
            behind = behind,
            left = end
        );
        crate::panel::deliver::ended(st, app, &said, held);
        return;
    }
    begin_at(st, app, next, run.left_behind, run.whole);
}

/// Stop, while a queue's run is between its sets looking for the next
/// one's files: the look let go of, and the run over there, every
/// entry left as it is, said as a stopped set is.
pub(crate) fn stop_look(st: &mut State, app: &App) {
    if !st.work.queue_run.as_ref().is_some_and(|r| r.set.is_none()) {
        return;
    }
    let Some(run) = st.work.queue_run.take() else {
        return;
    };
    show_queue(st, app);
    let left: usize = st
        .work
        .export_queue
        .iter()
        .skip(run.entry)
        .map(|e| e.frames.len())
        .sum();
    let mut tally = run.whole.tally.clone();
    tally.canceled += left;
    let place = match run.whole.places.as_slice() {
        [one] => one.clone(),
        _ => String::new(),
    };
    let line = queue::finished_line(
        &tally,
        run.whole.before + left,
        &place,
        run.whole.started.elapsed().as_secs_f64(),
    );
    tracing::info!("export queue stopped while looking for files: {line}");
    let said = tr!(
        "{line}{behind}; {left}",
        line = line,
        behind = left_behind(run.left_behind),
        left = tr!(
            "{left} left in the queue",
            left = export_queue::count_line(&st.work.export_queue)
        )
    );
    crate::panel::deliver::ended(st, app, &said, true);
}

/// Stop the queue's run, all of it, from its own Stop (the queue's bar
/// and its list): the caller then stops as Export's own Stop does, the
/// set being written after the frame in hand, or a run looking for an
/// entry's files let go of ([`stop_look`]), and no entry after it
/// begins. Nothing is taken out of the queue. A set already stopped
/// from its own job's row, which would let the run go on, ends it now.
pub(crate) fn stop(st: &mut State) {
    if let Some(run) = st.work.queue_run.as_mut() {
        run.go_on = false;
    }
}

/// Why a queued frame did not go out in a run: its file was not there,
/// or the export failed with `reason`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Failure {
    pub(crate) missing: bool,
    pub(crate) reason: String,
}

impl Failure {
    /// Its tile's mark: a word or two.
    pub(crate) fn mark(&self) -> String {
        if self.missing {
            // A queued tile's mark: its file was not there to export
            tr!("Not found")
        } else {
            // A queued tile's mark: its export failed
            tr!("Failed")
        }
    }

    /// What the module's PHOTO says of it.
    pub(crate) fn said(&self) -> String {
        if self.missing {
            tr!("File not found")
        } else {
            crate::panel::deliver::failure_said(&self.reason)
        }
    }
}

/// How many of `entry`'s frames failed in a run and are still marked.
pub(crate) fn failed_in(st: &State, entry: &Entry) -> usize {
    entry
        .frames
        .iter()
        .filter(|f| st.work.queue_failures.contains_key(&f.id))
        .count()
}

/// A queued set open in the Export dialog (§1019): which, by one of its
/// frames' ids, and what the dialog held before, put back when it
/// closes so the dialog's remembered settings never change.
pub(crate) struct Editing {
    pub(crate) id: u64,
    pub(crate) saved: crate::sheet::Sheet,
    pub(crate) saved_preset: Option<String>,
    pub(crate) saved_folder: Option<PathBuf>,
}

/// The place in the queue of the set `editing` is of.
fn edited_entry(st: &State, editing: &Editing) -> Option<usize> {
    st.work
        .export_queue
        .iter()
        .position(|e| e.frames.iter().any(|f| f.id == editing.id))
}

/// Whether set `index` is the one the queue's run is writing.
fn is_running(st: &State, index: usize) -> bool {
    st.work.queue_run.as_ref().is_some_and(|r| r.entry == index)
}

/// Edit... in the module's SET: the Export dialog opens as Edit queued
/// set, on set `index`'s own settings and folder. Not the set being
/// written, whose settings are locked.
pub(crate) fn edit(st: &mut State, app: &App, index: usize) {
    let Some(entry) = st.work.export_queue.get(index) else {
        return;
    };
    let Some(id) = entry.frames.first().map(|f| f.id) else {
        return;
    };
    if is_running(st, index) {
        app.set_status(tr!("Settings are locked while this set is exporting.").into());
        return;
    }
    let (sheet, preset, folder, name) = (
        entry.sheet.clone(),
        entry.preset.clone(),
        entry.folder.clone(),
        export_queue::name(entry),
    );
    if st.work.queue_editing.is_none() {
        st.work.queue_editing = Some(Editing {
            id,
            saved: read_sheet(app),
            saved_preset: crate::panel::deliver::chosen_preset(app),
            saved_folder: st.work.export_last_folder.clone(),
        });
    }
    crate::panel::deliver::show_sheet(app, &sheet);
    crate::panel::deliver::show_presets_picker(app, &st.work.export_presets, preset.as_deref());
    crate::panel::export_profiles::show(st, app);
    if folder.is_some() {
        st.work.export_last_folder = folder;
    }
    app.set_export_folder_turn(app.get_export_folder_turn().wrapping_add(1));
    app.set_export_editing(true);
    app.set_export_editing_name(name.into());
    app.set_export_open(true);
}

/// Update set: the set being edited takes the dialog's settings, its
/// preset when the dialog is still that preset, and the folder the
/// dialog's Folder row shows (none with a subfolder, as Add to queue
/// has it). Written at once. Refused once the set has begun exporting.
pub(crate) fn update(st: &mut State, app: &App) {
    let Some(index) = st
        .work
        .queue_editing
        .as_ref()
        .and_then(|e| edited_entry(st, e))
    else {
        return;
    };
    if is_running(st, index) {
        app.set_status(tr!("Settings are locked while this set is exporting.").into());
        return;
    }
    let sheet = read_sheet(app);
    let sub = match sheet.subfolder() {
        Ok(sub) => sub,
        Err(e) => {
            app.set_status(tr!("not queued: {why}", why = e).into());
            return;
        }
    };
    let raw = st.work.export_queue[index].frames[0].source.clone();
    let folder = sub
        .is_none()
        .then(|| crate::panel::deliver::sheet_folder(st, &raw));
    let preset = preset_in_use(app);
    let entry = &mut st.work.export_queue[index];
    entry.sheet = sheet;
    entry.preset = preset;
    entry.folder = folder;
    let name = export_queue::name(entry);
    crate::panel::queue_view::changed(st, app);
    keep(st);
    show_queue(st, app);
    crate::panel::queue_view::current_moved(st, app);
    // The Export dialog's Update set, done
    app.set_status(tr!("{name} updated", name = name).into());
}

/// The dialog closed, by Update set or not: what it held before is put
/// back.
pub(crate) fn edit_ended(st: &mut State, app: &App) {
    let Some(editing) = st.work.queue_editing.take() else {
        return;
    };
    crate::panel::deliver::show_sheet(app, &editing.saved);
    crate::panel::deliver::show_presets_picker(
        app,
        &st.work.export_presets,
        editing.saved_preset.as_deref(),
    );
    crate::panel::export_profiles::show(st, app);
    st.work.export_last_folder = editing.saved_folder;
    app.set_export_folder_turn(app.get_export_folder_turn().wrapping_add(1));
    app.set_export_editing(false);
    app.set_export_editing_name("".into());
}

/// The dialog's choices to remember: while a queued set is being
/// edited, those it held before, not the set's.
pub(crate) fn remembered(st: &State, app: &App) -> (crate::sheet::Sheet, Option<String>) {
    match &st.work.queue_editing {
        Some(e) => (e.saved.clone(), e.saved_preset.clone()),
        None => (read_sheet(app), crate::panel::deliver::chosen_preset(app)),
    }
}

/// Move set `from` to place `to` in the queue, and so in the run: any
/// set while the queue is still; while it runs, only a set waiting, to
/// a place after the running one. Written at once.
pub(crate) fn reorder(st: &mut State, app: &App, from: usize, to: usize) {
    let n = st.work.export_queue.len();
    if from >= n || to >= n || from == to {
        return;
    }
    if let Some(run) = &st.work.queue_run
        && (from <= run.entry || to <= run.entry)
    {
        tracing::info!("export queue: set {from} cannot move to {to} during the run");
        return;
    }
    let entry = st.work.export_queue.remove(from);
    st.work.export_queue.insert(to, entry);
    crate::panel::queue_view::changed(st, app);
    keep(st);
    show_queue(st, app);
}

/// Stop the running set alone, from its own square in the Export queue
/// module's left panel, as from its job's row: the run goes on to the
/// next set.
pub(crate) fn stop_set(st: &mut State) -> bool {
    match st.work.queue_run.as_mut() {
        Some(run) if run.set.is_some() => {
            run.go_on = true;
            true
        }
        _ => false,
    }
}

/// Clear: every entry and the file. Not while an entry is being
/// exported; while its files are still being looked for, the look is
/// let go of.
pub(crate) fn clear(st: &mut State, app: &App) {
    if st.work.queue_run.as_ref().is_some_and(|r| r.set.is_some()) {
        app.set_status(tr!("Stop the running export queue first.").into());
        return;
    }
    let n = st.work.export_queue.len();
    st.work.queue_run = None;
    st.work.export_queue.clear();
    crate::panel::queue_view::changed(st, app);
    keep(st);
    show_queue(st, app);
    app.set_status(
        tr!(
            "export queue cleared ({sets})",
            sets = export_queue::sets(n)
        )
        .into(),
    );
}

/// Take set `index` out of the queue and the file at once. Not the set
/// the queue is on, whose bin is off: a run reaches its next set by
/// place, so one removed before the run's own moves the run up with
/// it, and one after it is simply not there to begin.
pub(crate) fn remove(st: &mut State, app: &App, index: usize) {
    if index >= st.work.export_queue.len() {
        return;
    }
    if st.work.queue_run.as_ref().is_some_and(|r| r.entry == index) {
        tracing::info!("export queue: set {index} is running; not removed");
        return;
    }
    let gone = st.work.export_queue.remove(index);
    if let Some(run) = st.work.queue_run.as_mut()
        && index < run.entry
    {
        run.entry -= 1;
    }
    crate::panel::queue_view::changed(st, app);
    keep(st);
    show_queue(st, app);
    tracing::info!(
        "export queue: removed {} ({}); {}",
        export_queue::name(&gone),
        queue::frames(gone.frames.len()),
        export_queue::count_line(&st.work.export_queue)
    );
}

pub(crate) fn install(app: &App, state: &Rc<Shared>, worker: &Rc<Worker>) {
    // Add to queue: the selection or the frame, as Export takes it.
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_export_queue_add(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let (pressed, paths) = {
                let st = state.borrow();
                let Some(c) = st.current else {
                    return;
                };
                let paths: Vec<crate::versions::Key> = chosen_frames(&st)
                    .into_iter()
                    .filter_map(|c| st.key_of(c))
                    .collect();
                let Some(pressed) = st.key_of(c) else {
                    return;
                };
                (pressed, paths)
            };
            crate::rows::request(
                &state,
                &app,
                &worker,
                paths,
                crate::rows::Scope::Line,
                crate::rows::Request::Queue,
                Box::new(move |state, app, _, at| {
                    let frames: Vec<usize> = at.into_iter().flatten().collect();
                    queue_pressed(state, app, &pressed, &frames);
                }),
            );
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_export_queue_run(move || {
            if let Some(app) = app_weak.upgrade() {
                run(&mut state.borrow_mut(), &app);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_export_queue_stop(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            stop(&mut state.borrow_mut());
            app.invoke_export_stop();
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_export_queue_stop_set(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            if stop_set(&mut state.borrow_mut()) {
                app.invoke_export_stop();
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_export_queue_edit(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            if let Ok(index) = usize::try_from(app.get_queue_current_set()) {
                edit(&mut state.borrow_mut(), &app, index);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_export_queue_update(move || {
            if let Some(app) = app_weak.upgrade() {
                update(&mut state.borrow_mut(), &app);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_export_edit_ended(move || {
            if let Some(app) = app_weak.upgrade() {
                edit_ended(&mut state.borrow_mut(), &app);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_export_queue_moved(move |from, to| {
            if let Some(app) = app_weak.upgrade()
                && let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(to))
            {
                reorder(&mut state.borrow_mut(), &app, from, to);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_export_queue_clear(move || {
            if let Some(app) = app_weak.upgrade() {
                clear(&mut state.borrow_mut(), &app);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_export_queue_remove(move |index| {
            if let Some(app) = app_weak.upgrade()
                && let Ok(index) = usize::try_from(index)
            {
                remove(&mut state.borrow_mut(), &app, index);
            }
        });
    }
}

#[cfg(test)]
mod tests;
