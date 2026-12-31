//! A preset's preview: developed beside the frame, stopped once it is not
//! wanted, and its slow parts kept.

use super::preview::{Previews, develop_preview};
use super::supersede::Superseded;
use super::tests::aberrated_frame;
use super::*;
use crate::stages::Keep;
use greycard_edit::WhiteBalance;

/// An edit at the white `temperature`, which makes a base of its own.
fn white(temperature: f64) -> Edit {
    Edit {
        white_balance: WhiteBalance::Custom {
            temperature,
            tint: 0.0,
        },
        ..Edit::default()
    }
}

/// `edit` with its sharpen on at `iterations`: the same base.
fn sharpened(edit: &Edit, iterations: u32) -> Edit {
    let mut edit = edit.clone();
    edit.sharpen.enabled = true;
    edit.sharpen.iterations = iterations;
    edit
}

fn preview_of(edit: &Edit, generation: u64) -> Job {
    Job::Preview {
        edit: edit.clone(),
        generation,
        turn: 0,
        of: None,
    }
}

/// The open frame, and what is kept of it and of its previews.
struct Bench {
    input: Input,
    queue: Mutex<Queue>,
    frame: Option<FrameKept>,
    previews: Previews,
}

impl Bench {
    fn new() -> Self {
        let mut bench = Self {
            input: Input::Raw(Arc::new(aberrated_frame(160, 120))),
            queue: Mutex::new(Queue::default()),
            frame: None,
            previews: Previews::default(),
        };
        bench.develop(&Edit::default());
        bench
    }

    /// The frame's own develop of `edit`.
    fn develop(&mut self, edit: &Edit) -> Vec<u16> {
        let made = self
            .previews
            .take_for(self.frame.as_ref(), &self.input, (edit, 0), None, false);
        if made.is_some() {
            self.frame = made;
        }
        let deliver: Deliver = Arc::new(|_| {});
        let (outcome, _) = develop_round(
            &self.input,
            edit,
            0,
            1,
            &mut self.frame,
            &mut Ai::new(),
            (None, None),
            &mut None,
            &deliver,
            &mut Round::first(),
            &crate::walk::NoHold,
        );
        bits(outcome)
    }

    /// The preview of `edit` at `generation`, which the window wants
    /// unless the queue has been told otherwise.
    fn preview(&mut self, edit: &Edit, generation: u64) -> Option<Vec<u16>> {
        {
            let mut q = self.queue.lock().unwrap();
            q.ask_preview(preview_of(edit, generation));
            q.preview = None;
        }
        let deliver: Deliver = Arc::new(|_| {});
        let hold = Superseded::new(&self.queue, None, false, &self.input, None, false)
            .of_preview(generation);
        develop_preview(
            &self.input,
            (edit, 0, generation),
            self.frame.as_ref(),
            &mut self.previews,
            &mut Ai::new(),
            (None, None),
            &mut None,
            &deliver,
            &hold,
        )
        .map(bits)
    }

    /// Have `job` sent as the next walk asks its hold at `stage`.
    fn sent_at(&self, stage: &'static str, job: Job) {
        self.queue.lock().unwrap().newer_at_by_test = Some((stage, job));
    }

    fn gave_way_at(&self) -> Vec<&'static str> {
        std::mem::take(&mut self.queue.lock().unwrap().gave_way_by_test)
    }

    fn base(&self) -> Arc<WorkingImage> {
        let frame = self.frame.as_ref().unwrap();
        frame.kept.picture(Keep::Base).unwrap().clone()
    }
}

fn bits(outcome: Outcome) -> Vec<u16> {
    match outcome {
        Outcome::Developed {
            image: Developed::Halves(h),
            ..
        } => h.pixels.iter().map(|v| v.to_bits()).collect(),
        Outcome::Failed { message, .. } => panic!("the develop failed: {message}"),
        _ => panic!("no develop"),
    }
}

/// A preview is the picture the develop of its edit is, to the bit, from
/// the frame's own base and from a new one, and leaves the frame as it
/// was: its base, its stamp, and the develop it last delivered.
#[test]
fn a_preview_is_the_develop_of_its_edit_and_leaves_the_frame_as_it_was() {
    let mut bench = Bench::new();
    let (base, stamp) = (bench.base(), bench.frame.as_ref().unwrap().stamp);
    for (n, edit) in [sharpened(&Edit::default(), 20), white(4000.0)]
        .iter()
        .enumerate()
    {
        let shown = bench.preview(edit, 10 + n as u64).expect("wanted");
        assert_eq!(shown, Bench::new().develop(edit));
        let frame = bench.frame.as_ref().unwrap();
        assert!(Arc::ptr_eq(&base, &bench.base()));
        assert_eq!(frame.stamp, stamp);
        assert!(
            frame
                .developed_as
                .as_ref()
                .is_some_and(|(e, _)| *e == Edit::default())
        );
    }
}

/// Only a base the frame does not have is kept. Another preview of that
/// base starts from it, and so does the develop of the preset, for which
/// it is a new base.
#[test]
fn a_base_a_preview_made_serves_the_next_one_and_the_click() {
    let mut bench = Bench::new();
    bench.preview(&sharpened(&Edit::default(), 20), 10);
    assert_eq!(bench.previews.len(), 0, "the frame's own base");
    bench.preview(&white(4000.0), 11);
    assert_eq!(bench.previews.len(), 1);
    // A stage of the base asked for would stop the walk, were it run.
    bench.sent_at("demosaic", preview_of(&white(9000.0), 99));
    let next = sharpened(&white(4000.0), 20);
    let shown = bench.preview(&next, 12).expect("nothing of the base run");
    assert_eq!(bench.previews.len(), 1, "one base, however many used it");
    let stamp = bench.frame.as_ref().unwrap().stamp;
    let made = bench
        .previews
        .take_for(bench.frame.as_ref(), &bench.input, (&next, 0), None, false)
        .expect("the preview's base takes the develop further");
    let base = made.kept.picture(Keep::Base).unwrap().clone();
    bench.frame = Some(made);
    assert_eq!(bench.develop(&next), shown);
    assert!(Arc::ptr_eq(&base, &bench.base()), "not made again");
    assert_eq!(bench.frame.as_ref().unwrap().stamp, stamp + 1);
    assert_eq!(bench.previews.len(), 0);
}

/// The frame's own base is gone on from where a preview's takes the
/// develop no further.
#[test]
fn a_develop_the_frame_serves_takes_nothing_of_a_preview() {
    let mut bench = Bench::new();
    bench.preview(&white(4000.0), 10);
    let base = bench.base();
    bench.develop(&sharpened(&Edit::default(), 20));
    assert!(Arc::ptr_eq(&base, &bench.base()));
    assert_eq!(bench.previews.len(), 1);
}

/// A preview the window no longer wants stops at its next stage. One the
/// next preview shares a base with makes that base first and keeps it.
/// One a develop of another base is asked during stops too.
#[test]
fn a_preview_stops_once_it_is_not_wanted() {
    let mut bench = Bench::new();
    bench.sent_at("demosaic", Job::Gpu);
    assert!(bench.preview(&white(4000.0), 10).is_none(), "let go of");
    assert_eq!(bench.gave_way_at(), ["demosaic"]);
    assert_eq!(bench.previews.len(), 0);

    bench.sent_at("demosaic", preview_of(&white(9000.0), 12));
    assert!(bench.preview(&white(4000.0), 11).is_none());
    assert_eq!(bench.gave_way_at(), ["demosaic"]);

    let next = sharpened(&white(4000.0), 30);
    bench.sent_at("demosaic", preview_of(&next, 14));
    let stale = sharpened(&white(4000.0), 20);
    assert!(bench.preview(&stale, 13).is_none());
    let at = bench.gave_way_at();
    assert_eq!(at.len(), 1);
    assert_ne!(at, ["demosaic"], "the next one wants the base");
    assert_eq!(bench.previews.len(), 1, "and it is kept");

    let slider = Job::Develop {
        edit: white(9000.0),
        generation: 2,
        turn: 0,
        of: None,
    };
    bench.previews.clear();
    bench.sent_at("demosaic", slider);
    assert!(bench.preview(&white(4000.0), 15).is_none());
    assert_eq!(bench.gave_way_at(), ["demosaic"]);
}

/// The bases kept are few, and the oldest go first for want of room.
#[test]
fn the_oldest_bases_go_first() {
    let mut bench = Bench::new();
    for (n, temperature) in [3000.0, 4000.0, 5000.0, 9000.0].into_iter().enumerate() {
        bench.preview(&white(temperature), 10 + n as u64);
    }
    assert_eq!(bench.previews.len(), 3);
    let one = bench.previews.bytes() / 3;
    bench.previews.fit(|bytes| bytes <= one);
    assert_eq!(bench.previews.len(), 1);
    bench.sent_at("demosaic", Job::Gpu);
    assert!(
        bench.preview(&white(9000.0), 20).is_some(),
        "the newest stays"
    );
}

/// A hover downloads nothing. The photo's own develop with AI denoise,
/// answered from disk, asks for the model's file for Core ML where it is
/// not there, and the preview of it does not. It is asked for as well
/// where the denoiser has loaded, as it may have for the preview.
#[test]
fn a_preview_fetches_no_file_for_core_ml() {
    thread_local! {
        static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    let model = &greycard_ai::registry::DENOISE_FAST;
    let dir = crate::testing::scratch_dir("preview-core-ml");
    let cache = greycard_ai::DenoiseCache::at(dir.join("denoise"));
    let store = greycard_ai::Store::at(dir.join("models"));
    let providers = vec![greycard_ai::Provider::CoreMl, greycard_ai::Provider::Cpu];
    let frame = aberrated_frame(160, 120);
    let mut edit = Edit::default();
    edit.noise.enabled = true;
    edit.noise.learned = greycard_edit::Learned::Fast;
    let (steps, _) = window_steps(&edit, &crate::stages::Facts::raw(&frame, 0), None, false);
    let mut settings = greycard_core::DevelopSettings::default();
    for stage in steps.ops() {
        match stage {
            crate::stages::Stage::Prepare(p) => settings = p.settings.clone(),
            crate::stages::Stage::Ca(ca) => settings.chromatic_aberration = Some(*ca),
            _ => {}
        }
    }
    let prepared = greycard_core::develop::prepare(&frame, &settings, false).unwrap();
    cache.keep_runs(model, greycard_ai::Provider::Cpu);
    let (tiling, runs) = cache.kept_runs(&store, model, &providers).unwrap();
    let key = greycard_ai::DenoiseCache::key(model, tiling, runs, &prepared);
    let rgb = vec![0.25; prepared.width * prepared.height * 3];
    cache.write(key, &frame, &prepared, &rgb).unwrap();
    let bench = Bench::new();
    let queue = Mutex::new(Queue::default());
    queue.lock().unwrap().ask_preview(preview_of(&edit, 10));
    let hold = Superseded::new(&queue, None, false, &bench.input, None, false).of_preview(10);
    let deliver: Deliver = Arc::new(|_| {});
    let mut ai = Ai::for_test(store, providers);
    ai.denoiser_by_test = Some(Arc::new(|| panic!("answered with nothing loaded")));
    ai.quiet_fetch = Some(|_, _| ASKED.set(ASKED.get() + 1));
    let cached = |outcome: &Outcome| {
        matches!(
            outcome,
            Outcome::Developed {
                learned: LearnedReport::Cached { .. },
                ..
            }
        )
    };
    let shown = develop_preview(
        &bench.input,
        (&edit, 0, 10),
        bench.frame.as_ref(),
        &mut Previews::default(),
        &mut ai,
        (Some(&cache), None),
        &mut None,
        &deliver,
        &hold,
    )
    .expect("wanted");
    assert!(cached(&shown));
    assert_eq!(ASKED.get(), 0, "a hover");
    ai.tiling_by_test = Some(tiling);
    let (own, _) = develop_round(
        &bench.input,
        &edit,
        0,
        2,
        &mut None,
        &mut ai,
        (Some(&cache), None),
        &mut None,
        &deliver,
        &mut Round::first(),
        &crate::walk::NoHold,
    );
    assert!(cached(&own));
    assert_eq!(ASKED.get(), 1, "the photo's own develop");
    crate::testing::remove_dir_retry(&dir);
}

/// The worker answers a preview at its generation. An open lets one
/// waiting go, and so does the window.
#[test]
fn a_waiting_preview_goes_with_an_open_and_with_a_cancel() {
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    let worker = Worker::new(move |o| {
        if let Outcome::Developed { generation, .. } | Outcome::Failed { generation, .. } = o {
            let _ = tx.lock().unwrap().send(generation);
        }
    });
    let dir = crate::testing::scratch_dir("preview-queue");
    let file = dir.join("preview.dng");
    crate::testing::linear_dng(&file, 64, 48, "Test", "Cam");
    let open = |generation| Job::Open {
        path: file.clone(),
        version: None,
        edit: Edit::default(),
        generation,
        seed_blend: false,
        turn: 0,
        stance_known: true,
        learned: Vec::new(),
    };
    let next = || rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
    worker.send(open(1));
    assert_eq!(next(), 1);
    worker.send(preview_of(&white(4000.0), 50));
    assert_eq!(next(), 50);

    // Held in the reading of its file, an open leaves a preview waiting.
    let (held, go) = worker.hold_open_by_test();
    worker.send(open(2));
    held.recv_timeout(std::time::Duration::from_secs(60))
        .unwrap();
    worker.send(preview_of(&white(4000.0), 51));
    worker.cancel_preview();
    worker.send(preview_of(&white(4000.0), 52));
    worker.send(open(3));
    drop(go);
    let mut said = vec![next()];
    if said == [2] {
        said.push(next());
    }
    assert_eq!(said.last(), Some(&3));
    assert_eq!(worker.previewing_by_test(), None);
    worker.stop();
    assert!(rx.try_recv().is_err(), "neither preview was made");
    crate::testing::remove_dir_retry(&dir);
}
