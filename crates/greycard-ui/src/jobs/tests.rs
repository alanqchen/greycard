use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use slint::Model as _;

fn frame(name: &str) -> queue::Frame {
    queue::Frame {
        source: PathBuf::from(format!("/in/{name}.CR3")),
        edit: greycard_edit::Edit::default(),
        version: None,
        turn: 0,
        time_shift: 0,
        seed_blend: false,
        out: PathBuf::from(format!("/out/{name}.jpg")),
        moved_from: None,
    }
}

fn export_of(n: usize) -> (Arc<queue::Set>, Of) {
    let set = Arc::new(queue::Set::new(
        n,
        Some(PathBuf::from("/out")),
        crate::export::Settings::default(),
        crate::export::OnExists::Increment,
    ));
    let frames = (0..n).map(|i| frame(&format!("f{i}"))).collect();
    (
        set.clone(),
        Of::Export {
            set,
            frames,
            failed: Vec::new(),
        },
    )
}

/// A job runs, says how far it has got, and ends done; the button's
/// count and ring follow it, and a clear takes it off.
#[test]
fn a_job_runs_and_ends_done() {
    let mut jobs = Jobs::default();
    let (set, of) = export_of(4);
    let id = jobs.start("Export 4 photos".into(), 4, of);
    assert_eq!(jobs.of_set(&set), Some(id));
    assert_eq!(jobs.running(), 1);
    assert_eq!(jobs.share_done(), Some(0.0));
    jobs.progress(id, 1, "1 of 4".into());
    assert_eq!(jobs.share_done(), Some(0.25));
    assert_eq!(jobs.get(id).unwrap().row().progress, 0.25);
    assert!(jobs.get(id).unwrap().row().can_stop);
    jobs.finish(id, false, "4 written".into());
    let job = jobs.get(id).unwrap();
    assert_eq!(job.phase, Phase::Done);
    assert_eq!(job.row().progress, 1.0);
    assert!(!job.row().can_stop && !job.row().can_retry);
    assert_eq!(jobs.running(), 0);
    assert_eq!(jobs.share_done(), None);
    // No more progress once it has ended.
    jobs.progress(id, 2, "late".into());
    assert_eq!(jobs.get(id).unwrap().line, "4 written");
    jobs.clear_finished();
    assert!(jobs.get(id).is_none());
}

/// A frame that did not go makes the job a failure the list shows red,
/// and Retry hands back that frame alone, the job leaving the list.
#[test]
fn a_failed_export_retries_its_failed_frames() {
    let mut jobs = Jobs::default();
    let (set, of) = export_of(3);
    let id = jobs.start("Export".into(), 3, of);
    jobs.frame_failed(id, 1);
    jobs.frame_failed(id, 1);
    jobs.finish(id, false, "2 written, 1 failed".into());
    assert_eq!(jobs.get(id).unwrap().phase, Phase::Failed);
    assert!(jobs.any_failed());
    assert!(jobs.get(id).unwrap().row().can_retry);
    let (again_set, again) = jobs.take_retry(id).expect("a retry");
    assert!(Arc::ptr_eq(&again_set, &set));
    let outs: Vec<PathBuf> = again.iter().map(|f| f.out.clone()).collect();
    assert_eq!(outs, [PathBuf::from("/out/f1.jpg")]);
    assert!(jobs.get(id).is_none());
    assert!(!jobs.any_failed());
}

/// Stopped is its own end, not a failure, and has no retry; a clear
/// leaves a job still running.
#[test]
fn a_stopped_job_is_not_a_failure() {
    let mut jobs = Jobs::default();
    let (_, a) = export_of(2);
    let (_, b) = export_of(2);
    let first = jobs.start("a".into(), 2, a);
    let second = jobs.start("b".into(), 2, b);
    jobs.stopping(first);
    assert_eq!(jobs.get(first).unwrap().phase, Phase::Stopping);
    assert!(!jobs.get(first).unwrap().row().can_stop);
    jobs.finish(first, true, "stopped".into());
    assert_eq!(jobs.get(first).unwrap().phase, Phase::Stopped);
    assert!(jobs.take_retry(first).is_none());
    assert!(!jobs.any_failed());
    jobs.clear_finished();
    assert!(jobs.get(first).is_none());
    assert!(jobs.get(second).is_some());
}

/// A keyed job is one row per key while it runs: the index's passes
/// over two roots are two rows, a second start of either the same row,
/// and a pass whose total grows keeps its share honest.
#[test]
fn keyed_work_is_one_row_a_key() {
    let mut jobs = Jobs::default();
    let a = jobs.start_keyed(Kind::Index, "/a", "Index a".into(), 0);
    let b = jobs.start_keyed(Kind::Index, "/b", "Index b".into(), 0);
    assert_ne!(a, b);
    assert_eq!(jobs.start_keyed(Kind::Index, "/a", "Index a".into(), 0), a);
    assert_eq!(jobs.running_key(Kind::Index, "/b"), Some(b));
    assert_eq!(jobs.running_key(Kind::Denoise, "/b"), None);
    assert!(!jobs.get(a).unwrap().row().can_stop);
    jobs.progress_of(a, 5, 10, "5 of 10".into());
    jobs.progress_of(a, 6, 20, "6 of 20".into());
    assert_eq!(jobs.get(a).unwrap().row().progress, 0.3);
    jobs.finish(a, false, "indexed".into());
    assert_eq!(jobs.running_key(Kind::Index, "/a"), None);
    // A new pass over the same root is a new row.
    assert_ne!(jobs.start_keyed(Kind::Index, "/a", "Index a".into(), 0), a);
}

/// The index's passes are rows on the window's list: a root's from
/// its start to its end, the open folder's from its first progress,
/// moving by files, and ending failed red with its error.
#[test]
fn the_index_passes_are_rows_on_the_list() {
    let app = crate::testing::window(0);
    let (state, _worker) = crate::testing::state_for(&app, Vec::new());
    let mut st = state.borrow_mut();
    let root = PathBuf::from("/photos/2026");
    index_root_begun(&mut st, &app, &root);
    assert_eq!(app.get_jobs().row_count(), 1);
    assert_eq!(app.get_jobs_running(), 1);
    let row = |i: usize| app.get_jobs().row_data(i).expect("a row");
    assert_eq!(row(0).name, "Index 2026");
    index_folder_progress(&mut st, &app, 3, 12);
    index_folder_progress(&mut st, &app, 6, 12);
    assert_eq!(app.get_jobs().row_count(), 2, "one row for the folder");
    let folder = (0..2).find(|&i| row(i).name == "Index the folder").unwrap();
    assert_eq!(row(folder).progress, 0.5);
    index_root_done(&mut st, &app, &root, None);
    index_folder_done(&mut st, &app, Some("disk gone"));
    assert_eq!(app.get_jobs_running(), 0);
    assert!(app.get_jobs_failed());
    assert!(
        row(folder).line.contains("disk gone"),
        "{}",
        row(folder).line
    );
    // An end with nothing running is no row.
    index_folder_done(&mut st, &app, None);
    assert_eq!(app.get_jobs().row_count(), 2);
}

/// A develop with the learned denoiser on is a row while it is out,
/// done once it lands; with the section off it is no row.
#[test]
fn a_learned_denoise_is_a_row_while_it_runs() {
    let app = crate::testing::window(1);
    let (state, _worker) = crate::testing::state_for(&app, crate::testing::folder(1));
    let mut st = state.borrow_mut();
    st.develop.edit.noise.learned = greycard_edit::Learned::Fast;
    st.develop.edit.noise.enabled = false;
    app.set_busy(true);
    denoise_seen(&mut st, &app);
    assert_eq!(st.work.jobs.running_of(Kind::Denoise), None, "section off");
    st.develop.edit.noise.enabled = true;
    denoise_seen(&mut st, &app);
    denoise_seen(&mut st, &app);
    assert_eq!(app.get_jobs_running(), 1);
    let row = || app.get_jobs().row_data(0).expect("a row");
    assert!(row().name.starts_with("Denoise"), "{}", row().name);
    app.set_busy(false);
    denoise_seen(&mut st, &app);
    assert_eq!(app.get_jobs_running(), 0);
    assert_eq!(row().phase, "done");
}

/// A job done or stopped leaves the list by itself once it has been
/// seen ended for [`LINGER`]; a failed one stays for its Retry; a
/// running one is untouched (the feedback of 2026-11-27).
#[test]
fn finished_jobs_clear_themselves() {
    let mut jobs = Jobs::default();
    let done = jobs.start_work("done".into(), 1, Kind::Index, false);
    let failed = jobs.start_work("failed".into(), 1, Kind::Index, false);
    let running = jobs.start_work("running".into(), 1, Kind::Index, false);
    jobs.finish(done, false, "indexed".into());
    jobs.mark_failed(failed);
    jobs.finish(failed, false, "not indexed".into());
    let now = std::time::Instant::now();
    assert!(jobs.let_go(now), "the done one waits a moment");
    assert!(jobs.get(done).is_some());
    assert!(!jobs.let_go(now + LINGER), "nothing done left to go");
    assert!(jobs.get(done).is_none(), "gone");
    assert!(jobs.get(failed).is_some(), "the failure stays");
    assert!(jobs.get(running).is_some());
}
