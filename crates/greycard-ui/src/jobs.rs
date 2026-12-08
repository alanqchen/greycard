//! The jobs list (§756): the work that runs while the window goes on,
//! one row each, behind the jobs icon at the module strip's foot. Its producers:
//! the export's sets (with Retry for the frames that failed), a card's
//! import, a Lightroom catalog's write, the merges, camera match, the
//! archives' copies and the model downloads. Each keeps its own Stop
//! where it has one; the row's reaches it.
//!
//! The list is the UI thread's. A producer starts a job, says how far
//! it has got, and finishes it; the window is shown the list as rows
//! (`JobRow`) after each change.

use std::sync::Arc;

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{App, JobRow, queue, tr};

/// Where a job stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Running,
    /// Told to stop, finishing what it has in hand.
    Stopping,
    Done,
    /// Finished, with something that did not go.
    Failed,
    /// Stopped before the end.
    Stopped,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Running => "running",
            Phase::Stopping => "stopping",
            Phase::Done => "done",
            Phase::Failed => "failed",
            Phase::Stopped => "stopped",
        }
    }

    fn finished(self) -> bool {
        matches!(self, Phase::Done | Phase::Failed | Phase::Stopped)
    }
}

/// The work a job is, other than an export's set: what its row's Stop
/// reaches, for the kinds that can stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Import,
    /// The library's index: a root's pass, or the open folder's.
    Index,
    /// A develop with the learned denoiser in it.
    Denoise,
    /// Photos' sidecars read in: a folder's, or the library's view.
    Read,
    Lightroom,
    Merge,
    Match,
    Archive,
    Models,
}

/// What a job is of, for what its row can do: an export's set, with
/// its frames and the places of those that failed, to send again; or
/// another kind of work.
pub(crate) enum Of {
    Export {
        set: Arc<queue::Set>,
        frames: Vec<queue::Frame>,
        failed: Vec<usize>,
        /// A set of the export queue's run: its failed photos stay in
        /// the queue (§852), so it has no Retry, and offers the queue.
        queued: bool,
    },
    Work(Kind),
}

pub(crate) struct Job {
    pub(crate) id: i32,
    pub(crate) name: String,
    /// The line under its name: where it has got, or how it ended.
    pub(crate) line: String,
    pub(crate) done: usize,
    pub(crate) total: usize,
    pub(crate) phase: Phase,
    pub(crate) of: Of,
    /// Something of it did not go: it ends failed.
    pub(crate) failed_any: bool,
    /// Its Stop reaches the work: false for work that runs to its end.
    pub(crate) stops: bool,
    /// What the producer finds it again by (a root's path), when a kind
    /// runs more than one at a time.
    pub(crate) key: String,
    /// When it ended: a job done or stopped leaves the list [`LINGER`]
    /// after, by itself.
    pub(crate) ended: Option<std::time::Instant>,
}

impl Job {
    /// Its failed frames' places, when it is an export that has some.
    pub(crate) fn failed(&self) -> &[usize] {
        match &self.of {
            Of::Export { failed, .. } => failed,
            Of::Work(_) => &[],
        }
    }

    /// A set of the export queue's run.
    fn queued(&self) -> bool {
        matches!(self.of, Of::Export { queued: true, .. })
    }

    /// A root's launch pass: the indexer takes these one at a time, in
    /// the order they were queued.
    fn queued_pass(&self) -> bool {
        matches!(self.of, Of::Work(Kind::Index)) && self.key != FOLDER_KEY
    }

    /// What it is doing, in a word or two, for the jobs popover's head:
    /// never its whole name, which the list says.
    fn verb(&self) -> String {
        match self.of {
            // Jobs popover's head: what the job running is doing
            Of::Export { .. } => tr!("Exporting"),
            Of::Work(Kind::Import) => tr!("Importing"),
            Of::Work(Kind::Index) => tr!("Indexing"),
            Of::Work(Kind::Denoise) => tr!("Denoising"),
            Of::Work(Kind::Read) => tr!("Reading photos"),
            Of::Work(Kind::Lightroom) => tr!("Writing catalog"),
            Of::Work(Kind::Merge) => tr!("Merging"),
            Of::Work(Kind::Match) => tr!("Matching camera"),
            Of::Work(Kind::Archive) => tr!("Archiving"),
            Of::Work(Kind::Models) => tr!("Downloading model"),
        }
    }

    fn row(&self, waiting: bool, tag: String) -> JobRow {
        JobRow {
            tag: tag.into(),
            id: self.id,
            name: self.name.clone().into(),
            line: self.line.clone().into(),
            progress: if self.total == 0 {
                -1.0
            } else {
                self.done as f32 / self.total as f32
            },
            phase: self.phase.name().into(),
            can_stop: self.phase == Phase::Running && self.stops,
            can_retry: self.phase == Phase::Failed && !self.failed().is_empty() && !self.queued(),
            waiting,
            can_dismiss: self.phase == Phase::Failed,
            view_queue: self.phase == Phase::Failed && self.queued(),
        }
    }
}

/// The open folder's pass's key, beside the roots' paths.
const FOLDER_KEY: &str = "the folder";

/// How many of the export queue's pending sets have a row each; the
/// rest are one row, "2 more pending exports".
const PENDING_ROWS: usize = 2;

/// The export queue's run as the jobs list shows it, set by
/// `export_queue::show_queue`: each set the run has sent with its
/// place in the run ("Queue 1/2"), and the sets still to come, each
/// its name and place.
#[derive(Default)]
pub(crate) struct QueueShown {
    pub(crate) tagged: Vec<(Arc<queue::Set>, String)>,
    pub(crate) pending: Vec<(String, String)>,
}

#[derive(Default)]
pub(crate) struct Jobs {
    list: Vec<Job>,
    next: i32,
    /// Whether a turn is set to let finished jobs go: one at a time,
    /// however often the list is shown meanwhile.
    letting_go: bool,
    /// The export queue's run, which the queue sets as it shows itself.
    pub(crate) queue: std::cell::RefCell<QueueShown>,
}

impl Jobs {
    /// A job begun, last in the list: its id.
    pub(crate) fn start(&mut self, name: String, total: usize, of: Of) -> i32 {
        self.next += 1;
        self.list.push(Job {
            id: self.next,
            name,
            line: String::new(),
            done: 0,
            total,
            phase: Phase::Running,
            of,
            failed_any: false,
            stops: true,
            ended: None,
            key: String::new(),
        });
        self.next
    }

    /// [`Jobs::start_work`] found again by `key`; one already running
    /// with that key is kept rather than begun again.
    pub(crate) fn start_keyed(&mut self, kind: Kind, key: &str, name: String, total: usize) -> i32 {
        if let Some(id) = self.running_key(kind, key) {
            return id;
        }
        let id = self.start_work(name, total, kind, false);
        if let Some(j) = self.get_mut(id) {
            j.key = key.to_string();
        }
        id
    }

    /// The running job of `kind` started with `key`.
    pub(crate) fn running_key(&self, kind: Kind, key: &str) -> Option<i32> {
        self.list
            .iter()
            .find(|j| {
                !j.phase.finished() && j.key == key && matches!(j.of, Of::Work(k) if k == kind)
            })
            .map(|j| j.id)
    }

    /// How far job `id` has got of a total that may have grown.
    pub(crate) fn progress_of(&mut self, id: i32, done: usize, total: usize, line: String) {
        if let Some(j) = self.get_mut(id).filter(|j| !j.phase.finished()) {
            j.total = total;
            j.done = done.min(total);
            j.line = line;
        }
    }

    /// Work of `kind` begun: its id. `total` 0 for work that cannot say
    /// how far it has got; `stops` false for work that runs to its end.
    pub(crate) fn start_work(
        &mut self,
        name: String,
        total: usize,
        kind: Kind,
        stops: bool,
    ) -> i32 {
        let id = self.start(name, total, Of::Work(kind));
        if let Some(j) = self.get_mut(id) {
            j.stops = stops;
        }
        id
    }

    /// The running job of `kind` begun first: the one in hand, where
    /// work of a kind runs one at a time and in order (the merges).
    pub(crate) fn running_of(&self, kind: Kind) -> Option<i32> {
        self.list
            .iter()
            .find(|j| !j.phase.finished() && matches!(j.of, Of::Work(k) if k == kind))
            .map(|j| j.id)
    }

    /// The kind of work job `id` is, none for an export.
    pub(crate) fn kind(&self, id: i32) -> Option<Kind> {
        match self.get(id)?.of {
            Of::Work(k) => Some(k),
            Of::Export { .. } => None,
        }
    }

    /// Something of job `id` did not go: it ends failed.
    pub(crate) fn mark_failed(&mut self, id: i32) {
        if let Some(j) = self.get_mut(id) {
            j.failed_any = true;
        }
    }

    pub(crate) fn get(&self, id: i32) -> Option<&Job> {
        self.list.iter().find(|j| j.id == id)
    }

    fn get_mut(&mut self, id: i32) -> Option<&mut Job> {
        self.list.iter_mut().find(|j| j.id == id)
    }

    /// The export job of `set`, if one was started for it.
    pub(crate) fn of_set(&self, set: &Arc<queue::Set>) -> Option<i32> {
        self.list
            .iter()
            .find(|j| match &j.of {
                Of::Export { set: s, .. } => Arc::ptr_eq(s, set),
                Of::Work(_) => false,
            })
            .map(|j| j.id)
    }

    /// How far job `id` has got, and the line that says so.
    pub(crate) fn progress(&mut self, id: i32, done: usize, line: String) {
        if let Some(j) = self.get_mut(id).filter(|j| !j.phase.finished()) {
            j.done = done.min(j.total);
            j.line = line;
        }
    }

    /// A frame of export job `id`, at `index` in its set, did not go.
    pub(crate) fn frame_failed(&mut self, id: i32, index: usize) {
        if let Some(j) = self.get_mut(id) {
            j.failed_any = true;
            if let Of::Export { failed, .. } = &mut j.of
                && !failed.contains(&index)
            {
                failed.push(index);
            }
        }
    }

    /// Job `id` told to stop.
    pub(crate) fn stopping(&mut self, id: i32) {
        if let Some(j) = self.get_mut(id).filter(|j| j.phase == Phase::Running) {
            j.phase = Phase::Stopping;
        }
    }

    /// Job `id` at its end, `line` saying how it went: stopped, failed
    /// when anything did not go, done otherwise.
    pub(crate) fn finish(&mut self, id: i32, stopped: bool, line: String) {
        if let Some(j) = self.get_mut(id) {
            let failed = j.failed_any;
            j.phase = if stopped {
                Phase::Stopped
            } else if failed {
                Phase::Failed
            } else {
                Phase::Done
            };
            if !stopped {
                j.done = j.total;
            }
            j.line = line;
            j.ended = Some(std::time::Instant::now());
        }
    }

    /// The jobs done or stopped [`LINGER`] ago or more taken off; a
    /// failed one stays for its Retry. Whether any done or stopped are
    /// left to go later.
    fn let_go(&mut self, now: std::time::Instant) -> bool {
        let goes = |j: &Job| {
            matches!(j.phase, Phase::Done | Phase::Stopped)
                && j.ended
                    .is_some_and(|t| now.saturating_duration_since(t) >= LINGER)
        };
        self.list.retain(|j| !goes(j));
        self.list
            .iter()
            .any(|j| matches!(j.phase, Phase::Done | Phase::Stopped))
    }

    /// Job `id` taken off the list, if it failed: its × (failed jobs
    /// stay until then).
    pub(crate) fn dismiss(&mut self, id: i32) {
        self.list
            .retain(|j| !(j.id == id && j.phase == Phase::Failed));
    }

    /// The root whose launch pass job `id` is, while it has not
    /// finished: what its × asks the indexer to take off the queue.
    pub(crate) fn queued_root(&self, id: i32) -> Option<std::path::PathBuf> {
        self.get(id)
            .filter(|j| j.queued_pass() && !j.phase.finished())
            .map(|j| std::path::PathBuf::from(&j.key))
    }

    /// The finished jobs taken off the list.
    #[cfg(test)]
    pub(crate) fn clear_finished(&mut self) {
        self.list.retain(|j| !j.phase.finished());
    }

    /// The jobs not yet finished.
    pub(crate) fn running(&self) -> usize {
        self.list.iter().filter(|j| !j.phase.finished()).count()
    }

    /// Whether a job on the list failed.
    pub(crate) fn any_failed(&self) -> bool {
        self.list.iter().any(|j| j.phase == Phase::Failed)
    }

    /// The share of the running jobs' work done, by their totals: for
    /// the button's ring; none with nothing running.
    pub(crate) fn share_done(&self) -> Option<f32> {
        let (done, total) = self
            .list
            .iter()
            .filter(|j| !j.phase.finished())
            .fold((0, 0), |(d, t), j| (d + j.done, t + j.total));
        (total > 0).then(|| done as f32 / total as f32)
    }

    /// The export frames of failed job `id` to send again, with the set
    /// they were of, and the job taken off the list: its retry is a job
    /// of its own.
    pub(crate) fn take_retry(&mut self, id: i32) -> Option<(Arc<queue::Set>, Vec<queue::Frame>)> {
        let at = self
            .list
            .iter()
            .position(|j| j.id == id && j.phase == Phase::Failed)?;
        let Of::Export {
            set,
            frames,
            failed,
            ..
        } = &self.list[at].of
        else {
            return None;
        };
        let again: Vec<queue::Frame> = failed
            .iter()
            .filter_map(|&i| frames.get(i).cloned())
            .collect();
        if again.is_empty() {
            return None;
        }
        let set = set.clone();
        self.list.remove(at);
        Some((set, again))
    }

    /// The list shown: its rows, the count running, a failure's red,
    /// and the ring's share.
    pub(crate) fn show(&mut self, app: &App) {
        // Finished jobs linger briefly so completion is visible, then
        // clear automatically.
        if self.let_go(std::time::Instant::now()) && !self.letting_go {
            self.letting_go = true;
            let_go_after(app.as_weak(), LINGER);
        }
        self.show_rows(app);
    }

    /// The rows shown again, the list as it is: what the export queue
    /// calls as its run moves on.
    pub(crate) fn show_rows(&self, app: &App) {
        let shown = self.queue.borrow();
        // A root's pass behind another unfinished one has not begun.
        let mut ahead = false;
        // The jobs popover's head: what the first job begun still
        // running is doing, then how many more run and how many are
        // pending.
        let mut lead: Option<String> = None;
        let (mut running, mut pending, mut failed) = (0usize, 0usize, 0usize);
        let mut rows: Vec<JobRow> = self
            .list
            .iter()
            .map(|j| {
                let queued = j.queued_pass() && !j.phase.finished();
                let tag = match &j.of {
                    Of::Export { set, .. } => shown
                        .tagged
                        .iter()
                        .find(|(s, _)| Arc::ptr_eq(s, set))
                        .map(|(_, t)| t.clone())
                        .unwrap_or_default(),
                    Of::Work(_) => String::new(),
                };
                let waiting = queued && ahead;
                let row = j.row(waiting, tag);
                ahead |= queued;
                match j.phase {
                    Phase::Failed => failed += 1,
                    _ if j.phase.finished() => {}
                    _ if waiting => pending += 1,
                    _ => {
                        running += 1;
                        lead.get_or_insert_with(|| j.verb());
                    }
                }
                row
            })
            .collect();
        // The queue's sets still to come, after the work running: the
        // first few a row each, an × taking one off the queue (its id
        // the set's place after the running one, negative), the rest
        // one row.
        let rest = shown.pending.len().saturating_sub(PENDING_ROWS);
        let each = if rest > 1 {
            PENDING_ROWS
        } else {
            shown.pending.len()
        };
        for (k, (name, tag)) in shown.pending.iter().take(each).enumerate() {
            rows.push(JobRow {
                id: -(k as i32) - 1,
                name: name.as_str().into(),
                // Jobs list: an export queue's set waiting for the ones
                // before it
                line: tr!("pending").into(),
                progress: -1.0,
                phase: "pending".into(),
                can_stop: false,
                can_retry: false,
                waiting: true,
                can_dismiss: false,
                tag: tag.as_str().into(),
                view_queue: false,
            });
        }
        if each < shown.pending.len() {
            let more = shown.pending.len() - each;
            rows.push(JobRow {
                id: 0,
                name: tr!("{n} more pending export" | "{n} more pending exports" % more).into(),
                line: tr!("in the export queue").into(),
                progress: -1.0,
                phase: "pending".into(),
                can_stop: false,
                can_retry: false,
                waiting: false,
                can_dismiss: false,
                tag: Default::default(),
                view_queue: false,
            });
        }
        pending += shown.pending.len();
        let (label, more) = jobs_label(lead, running, pending, failed);
        app.set_jobs_label(label.into());
        app.set_jobs_label_more(more.into());
        app.set_jobs_badge(jobs_badge(running, pending, failed).into());
        app.set_jobs_any(!rows.is_empty());
        app.set_jobs(ModelRc::new(VecModel::from(rows)));
        app.set_jobs_running(self.running() as i32);
        app.set_jobs_failed(self.any_failed());
        app.set_jobs_share(self.share_done().unwrap_or(-1.0));
    }
}

/// The jobs popover's short status in its head, in two parts, the
/// second said quieter: a failure first ("1 failed"); else what the
/// first job running is doing and how many more run and wait
/// ("Exporting", "+1 · 2 pending"); else how many wait ("2 pending").
/// Empty when nothing runs, waits or failed.
fn jobs_label(
    lead: Option<String>,
    running: usize,
    pending: usize,
    failed: usize,
) -> (String, String) {
    if failed > 0 {
        // Jobs popover's head: jobs that ended failed
        return (tr!("{n} failed", n = failed), String::new());
    }
    let pending_words = (pending > 0).then(|| {
        // Jobs popover's head: jobs waiting for others before they begin
        tr!("{n} pending", n = pending)
    });
    match lead {
        Some(verb) => {
            let mut more = Vec::new();
            if running > 1 {
                more.push(format!("+{}", running - 1));
            }
            more.extend(pending_words);
            (verb, more.join(" · "))
        }
        None => (String::new(), pending_words.unwrap_or_default()),
    }
}

/// The count on the jobs icon's badge: how many failed, when any has;
/// else how many run and wait; else none.
fn jobs_badge(running: usize, pending: usize, failed: usize) -> String {
    match (failed, running + pending) {
        (0, 0) => String::new(),
        (0, n) | (n, _) => n.to_string(),
    }
}

/// How long a job done or stopped stays on the list before it goes by
/// itself.
pub(crate) const LINGER: std::time::Duration = std::time::Duration::from_secs(3);

/// The list shown again after `wait`, letting go what has lingered its
/// time. The state borrowed when the turn comes (a handler running), it
/// tries again a moment later rather than leave a finished job up until
/// some other job's word shows the list.
fn let_go_after(weak: slint::Weak<App>, wait: std::time::Duration) {
    slint::Timer::single_shot(wait, move || {
        let (Some(app), Some(state)) = (weak.upgrade(), crate::STATE.with(|s| s.borrow().clone()))
        else {
            return;
        };
        match state.try_borrow_mut() {
            Ok(mut st) => {
                st.work.jobs.letting_go = false;
                st.work.jobs.show(&app);
            }
            Err(_) => let_go_after(weak, std::time::Duration::from_millis(100)),
        }
    });
}

/// A queued set's job name before it is sent, as [`export_name`] will
/// name its set.
pub(crate) fn entry_name(entry: &crate::export_queue::Entry) -> String {
    let sub = entry.sheet.subfolder().ok().flatten();
    export_words(
        entry.frames.len(),
        &queue::place(entry.folder.as_deref(), sub.as_deref()),
    )
}

/// An export set's job name: its frames, and where they go, as the
/// set says it ("to Exports", "beside their files").
pub(crate) fn export_name(set: &queue::Set) -> String {
    export_words(set.total, &set.place())
}

/// The name of an export of `n` photos going to `place`.
fn export_words(n: usize, place: &str) -> String {
    tr!(
        "Export {n} photo {place}" | "Export {n} photos {place}" % n,
        place = place
    )
}

/// A root's pass begun (a root added): its row, shown.
pub(crate) fn index_root_begun(st: &mut crate::State, app: &App, root: &std::path::Path) {
    index_root_queued(st, root);
    st.work.jobs.show(app);
}

/// A root's pass begun, its row shown by the caller's next show (the
/// launch's, which has no window at hand).
pub(crate) fn index_root_queued(st: &mut crate::State, root: &std::path::Path) {
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string());
    st.work.jobs.start_keyed(
        Kind::Index,
        &root.display().to_string(),
        tr!("Index {name}", name = name),
        0,
    );
}

/// A root's launch pass taken off the queue before it began: its row
/// gone.
pub(crate) fn index_root_unqueued(st: &mut crate::State, app: &App, root: &std::path::Path) {
    let key = root.display().to_string();
    st.work
        .jobs
        .list
        .retain(|j| !(j.queued_pass() && j.key == key && !j.phase.finished()));
    st.work.jobs.show(app);
}

/// A root's pass done: its row ended, failed with `error`.
pub(crate) fn index_root_done(
    st: &mut crate::State,
    app: &App,
    root: &std::path::Path,
    error: Option<&str>,
) {
    let Some(id) = st
        .work
        .jobs
        .running_key(Kind::Index, &root.display().to_string())
    else {
        return;
    };
    let line = match error {
        Some(e) => {
            st.work.jobs.mark_failed(id);
            tr!("not indexed: {e}", e = e)
        }
        None => tr!("indexed"),
    };
    st.work.jobs.finish(id, false, line);
    st.work.jobs.show(app);
}

/// The open folder's pass, `done` of `total` files: its row.
pub(crate) fn index_folder_progress(st: &mut crate::State, app: &App, done: usize, total: usize) {
    let id = st
        .work
        .jobs
        .start_keyed(Kind::Index, FOLDER_KEY, tr!("Index the folder"), total);
    st.work.jobs.progress_of(
        id,
        done,
        total,
        tr!("{done} of {total} files", done = done, total = total),
    );
    st.work.jobs.show(app);
}

/// The open folder's pass done: its row ended, failed with `error`.
pub(crate) fn index_folder_done(st: &mut crate::State, app: &App, error: Option<&str>) {
    let Some(id) = st.work.jobs.running_key(Kind::Index, FOLDER_KEY) else {
        return;
    };
    let line = match error {
        Some(e) => {
            st.work.jobs.mark_failed(id);
            tr!("not indexed: {e}", e = e)
        }
        None => tr!("indexed"),
    };
    st.work.jobs.finish(id, false, line);
    st.work.jobs.show(app);
}

/// A read of sidecars out long enough for its bar, `read` of `total`:
/// its row, by `key` ("the folder's sidecars", "the library"), shown
/// from the bar's first showing.
pub(crate) fn reading(st: &mut crate::State, app: &App, key: &str, read: usize, total: usize) {
    let id = st
        .work
        .jobs
        .start_keyed(Kind::Read, key, tr!("Read sidecars"), total);
    st.work.jobs.progress_of(
        id,
        read,
        total,
        tr!("{read} of {total}", read = read, total = total),
    );
    st.work.jobs.show(app);
}

/// The read `key` done, or given up with `error`: its row ended, if
/// the read ran long enough to have one.
pub(crate) fn read_done(st: &mut crate::State, app: &App, key: &str, error: Option<&str>) {
    let Some(id) = st.work.jobs.running_key(Kind::Read, key) else {
        return;
    };
    let line = match error {
        Some(e) => {
            st.work.jobs.mark_failed(id);
            e.to_string()
        }
        None => tr!("read"),
    };
    st.work.jobs.finish(id, false, line);
    st.work.jobs.show(app);
}

/// A develop with the learned denoiser in it, as each frame sees it:
/// its row while the develop is out, and ended once it is not.
pub(crate) fn denoise_seen(st: &mut crate::State, app: &App) {
    let learning = app.get_busy() && st.develop.edit.noise.tier().is_some();
    let running = st.work.jobs.running_of(Kind::Denoise);
    match (learning, running) {
        (true, None) => {
            let name = st
                .current
                .and_then(|c| st.files.get(c))
                .and_then(|f| f.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            st.work
                .jobs
                .start_work(tr!("Denoise {name}", name = name), 0, Kind::Denoise, false);
            st.work.jobs.show(app);
        }
        (false, Some(_)) => denoise_ended(st, app, None),
        _ => {}
    }
}

/// The denoising develop landed: its row ended, failed with `error`.
pub(crate) fn denoise_ended(st: &mut crate::State, app: &App, error: Option<&str>) {
    let Some(id) = st.work.jobs.running_of(Kind::Denoise) else {
        return;
    };
    let line = match error {
        Some(e) => {
            st.work.jobs.mark_failed(id);
            tr!("not denoised: {e}", e = e)
        }
        None => tr!("denoised"),
    };
    st.work.jobs.finish(id, false, line);
    st.work.jobs.show(app);
}

#[cfg(test)]
mod tests;
