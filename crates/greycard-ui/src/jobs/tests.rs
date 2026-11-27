use std::path::PathBuf;
use std::sync::Arc;

use super::*;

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
