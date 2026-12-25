//! Speed experiments on masks, each an ignored measurement on a frame
//! named by `GREYCARD_MASK_FRAME` (a raw; a copy of it, never the
//! original, since a worker keeps pictures beside what it opens).
//! Built optimized (`--release`) for the times; each prints the load
//! average beside its numbers.
//!
//! - `a_masks_detail_under_a_cover_timed`: a develop with one radial
//!   mask asking for its Detail, the mask small or large
//!   (`GREYCARD_MASK_CASE`: `none`, `small`, `large`), the bands made
//!   over the whole frame or, with `GREYCARD_COVERAGE_CULL=1`, over the
//!   covered tiles alone. One case a process, so that
//!   `/usr/bin/time -l` reads its peak.
//! - `a_cover_leaves_the_picture_as_it_was`: the bands and the finished
//!   picture with the cover against those without.
//! - `a_dab_s_save_timed`: what the worker does for one more dab on a
//!   brush mask once the panel rests (the edit's pictures kept again).

use super::*;
use greycard_edit::mask::{Component, Shape};
use std::time::{Duration, Instant};

fn frame() -> Option<PathBuf> {
    let path = std::env::var_os("GREYCARD_MASK_FRAME").map(PathBuf::from);
    if path.is_none() {
        eprintln!("skipped: GREYCARD_MASK_FRAME is not set");
    }
    path
}

fn load() -> String {
    std::process::Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// The least, the most, and each of `times`, in seconds.
fn spread(times: &[f64]) -> String {
    let min = times.iter().copied().fold(f64::INFINITY, f64::min);
    let max = times.iter().copied().fold(0.0, f64::max);
    let each: Vec<String> = times.iter().map(|t| format!("{t:.3}")).collect();
    format!(
        "min {min:.3} s, max {max:.3} s (n {}: {})",
        times.len(),
        each.join(", ")
    )
}

fn plain() -> Edit {
    let mut edit = Edit::default();
    edit.sharpen.enabled = true;
    edit.noise.enabled = false;
    edit
}

/// What of a mask's Detail the measurement asks for
/// (`GREYCARD_MASK_DETAIL`: `bands`, `sharpen`, `structure`, or both
/// the bands and the sharpen).
fn asked_detail() -> greycard_edit::Detail {
    let which = std::env::var("GREYCARD_MASK_DETAIL").unwrap_or_default();
    let bands = which != "sharpen";
    greycard_edit::Detail {
        texture: if bands { 0.5 } else { 0.0 },
        clarity: if bands { 0.4 } else { 0.0 },
        structure: if which == "structure" { 0.4 } else { 0.0 },
        sharpen: if which == "bands" || which == "structure" {
            0.0
        } else {
            0.5
        },
        ..Default::default()
    }
}

/// An adjustment under an ellipse about the middle of a frame `aspect`
/// tall, the frame's shape, `across` of its width wide: 0.25 covers
/// about 5% of the frame, 1.2 all but its corners.
fn radial(across: f32, aspect: f32, detail: greycard_edit::Detail) -> greycard_edit::Adjustment {
    let mut a = greycard_edit::Adjustment {
        id: 1,
        name: "radial".into(),
        ..Default::default()
    };
    a.mask.components.push(Component {
        shape: Shape::Radial {
            center: [0.5, 0.5 * aspect],
            radius: [across / 2.0, across / 2.0 * aspect],
            angle: 0.0,
            feather: 0.5,
        },
        ..Default::default()
    });
    a.look.detail = detail;
    a.look.light.exposure = 0.3;
    a
}

/// The share of a `w` by `h` frame where `a`'s mask has any weight.
fn covered_share(a: &greycard_edit::Adjustment, w: usize, h: usize) -> f64 {
    use rayon::prelude::*;
    let n: usize = (0..h)
        .into_par_iter()
        .map(|y| {
            (0..w)
                .filter(|&x| {
                    a.mask
                        .at((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / w as f32)
                        > 0.0
                })
                .count()
        })
        .sum();
    n as f64 / (w * h) as f64
}

fn case_edit(aspect: f32) -> (String, Edit) {
    let case = std::env::var("GREYCARD_MASK_CASE").unwrap_or_else(|_| "small".into());
    let mut edit = plain();
    match case.as_str() {
        "none" => {}
        "large" => edit.adjustments.push(radial(1.2, aspect, asked_detail())),
        _ => edit.adjustments.push(radial(0.25, aspect, asked_detail())),
    }
    (case, edit)
}

/// Experiment 14, the times: a develop that makes the patched picture
/// again (a white moved), three times, under one radial mask asking
/// for its Detail; then the bands alone made of the patched picture in
/// hand, whole and under the cover.
#[test]
#[ignore = "needs GREYCARD_MASK_FRAME and a GPU; a measurement"]
fn a_masks_detail_under_a_cover_timed() {
    let Some(path) = frame() else { return };
    let on_cpu = std::env::var_os("GREYCARD_PLANES_CPU").is_some();
    let culled = greycard_render::detail::Cover::asked();
    let (input, _) = timed_open(&path).expect("opened");
    let mut gpu = if on_cpu {
        None
    } else {
        Some(greycard_gpu::Context::own().expect("a GPU"))
    };
    let mut base = None;
    let mut ai = Ai::new();
    let deliver: Deliver = Arc::new(|_| {});
    let mut planes_bytes = (0usize, 0usize);
    let mut run = |edit: &Edit, base: &mut Option<FrameKept>| {
        let started = Instant::now();
        let (outcome, _) = develop_job(
            &input, edit, 0, 1, base, &mut ai, None, None, &mut gpu, &deliver,
        );
        let Outcome::Developed { planes, .. } = outcome else {
            panic!("no develop");
        };
        planes_bytes = planes.as_ref().map_or((0, 0), |p| {
            (
                p.data.len() * 2,
                p.sharpen.as_ref().map_or(0, |s| s.len() * 2),
            )
        });
        started.elapsed().as_secs_f64()
    };
    let white = |edit: &Edit, k: usize| {
        let mut e = edit.clone();
        e.white_balance = greycard_edit::WhiteBalance::Custom {
            temperature: 5000.0 + 100.0 * k as f64,
            tint: 0.0,
        };
        e
    };
    // The first develop pays for the pipelines and the pools.
    let first = run(&white(&plain(), 0), &mut base);
    let (w, h) = base
        .as_ref()
        .map(|b| (b.image.width, b.image.height))
        .expect("a base");
    let aspect = h as f32 / w as f32;
    let (case, edit) = case_edit(aspect);
    let times: Vec<f64> = (1..=3).map(|k| run(&white(&edit, k), &mut base)).collect();
    let share = edit
        .adjustments
        .first()
        .map_or(0.0, |a| covered_share(a, w, h));
    let cover = greycard_render::detail::Cover::of(&edit, w, h);
    eprintln!(
        "MASK14 develop case={case} detail={} cull={culled} {}: {w}x{h} ({:.1} MP), the mask over \
         {:.1}% of the pixels, its cover {:.1}% of the tiles (rect {:?}); first develop {first:.3} \
         s; a white moved {}; planes held {} MB bands + {} MB sharpen delta; load {}",
        std::env::var("GREYCARD_MASK_DETAIL").unwrap_or_else(|_| "both".into()),
        if on_cpu { "CPU" } else { "GPU" },
        (w * h) as f64 / 1e6,
        share * 100.0,
        cover.as_ref().map_or(100.0, |c| c.share() * 100.0),
        cover.as_ref().and_then(|c| c.rect()),
        spread(&times),
        planes_bytes.0 >> 20,
        planes_bytes.1 >> 20,
        load(),
    );
    // The bands alone, of the patched picture in hand: the whole
    // frame's and the covered tiles'.
    if std::env::var_os("GREYCARD_MASK_BANDS_ALONE").is_some() && !edit.adjustments.is_empty() {
        let patched = base.as_ref().expect("a base").patched_picture();
        let wants = edit.detail_wants();
        let never = std::sync::atomic::AtomicBool::new(false);
        let make = |cover: Option<&greycard_render::detail::Cover>| {
            let times: Vec<f64> = (0..3)
                .map(|_| {
                    let started = Instant::now();
                    let p = greycard_render::detail::DetailPlanes::make_covered(
                        &patched, None, 1.0, 1.0, wants, None, &never, cover,
                    );
                    let t = started.elapsed().as_secs_f64();
                    drop(p);
                    t
                })
                .collect();
            spread(&times)
        };
        eprintln!(
            "MASK14 bands alone case={case}: whole {}; covered {}; load {}",
            make(None),
            make(cover.as_ref()),
            load()
        );
    }
}

/// Experiment 14, the picture: the export's develop on the CPU of the
/// small mask's edit, its bands made over the whole frame and over the
/// covered tiles; the bands compared where the cover is, the mask's
/// weight read at every pixel outside it, and the two finished
/// pictures compared, sixteen bits, at the frame's size.
#[test]
#[ignore = "needs GREYCARD_MASK_FRAME; a measurement, and gigabytes"]
fn a_cover_leaves_the_picture_as_it_was() {
    use rayon::prelude::*;
    let Some(path) = frame() else { return };
    let settings = greycard_render::export::Settings {
        format: greycard_render::export::Format::Tiff,
        sharpen: greycard_render::export::Sharpen::Off,
        metadata: greycard_render::export::Metadata::None,
        ..Default::default()
    };
    let sixteen = |r: greycard_render::export::Rendered| match r.pixels {
        greycard_render::export::Pixels::Sixteen(p) => p,
        greycard_render::export::Pixels::Eight(_) => unreachable!(),
    };
    let set = |on: bool| {
        // SAFETY: the test's only threads at this point are its own,
        // none reading the environment.
        unsafe {
            if on {
                std::env::set_var("GREYCARD_COVERAGE_CULL", "1");
            } else {
                std::env::remove_var("GREYCARD_COVERAGE_CULL");
            }
        }
    };
    for which in ["bands", "structure"] {
        // SAFETY: as above.
        unsafe { std::env::set_var("GREYCARD_MASK_DETAIL", which) };
        // The frame's shape, from a first develop of the plain edit.
        set(false);
        let probe = FrameDevelop::develop(&path, &plain(), None).expect("developed");
        let (w, h) = (probe.image.width, probe.image.height);
        drop(probe);
        let mut edit = plain();
        edit.adjustments
            .push(radial(0.25, h as f32 / w as f32, asked_detail()));
        let mut whole = FrameDevelop::develop(&path, &edit, None).expect("developed");
        set(true);
        let mut under = FrameDevelop::develop(&path, &edit, None).expect("developed");
        set(false);
        let cover = greycard_render::detail::Cover::of(&edit, w, h).expect("a cover");
        let (a, b) = (
            whole.input.planes.clone().expect("the bands"),
            under.input.planes.clone().expect("the bands"),
        );
        assert_eq!((a.width, a.height), (b.width, b.height));
        let rect = cover.rect().expect("covered");
        // In the covered rectangle: the bands, lane by lane. Outside it:
        // the mask's weight at every pixel, which must be nothing.
        let (worst, differ, inside, stray) = (0..h)
            .into_par_iter()
            .map(|y| {
                let mut t = (0.0f32, 0usize, 0usize, 0usize);
                for x in 0..w {
                    let i = (y * w + x) * 4;
                    if x >= rect[0] && x < rect[2] && y >= rect[1] && y < rect[3] {
                        t.2 += 1;
                        for k in 0..4 {
                            let d = (a.data[i + k].to_f32() - b.data[i + k].to_f32()).abs();
                            t.0 = t.0.max(d);
                            t.1 += usize::from(a.data[i + k] != b.data[i + k]);
                        }
                    } else {
                        let weight = edit.adjustments[0]
                            .mask
                            .at((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / w as f32);
                        t.3 += usize::from(weight > 0.0);
                    }
                }
                t
            })
            .reduce(
                || (0.0, 0, 0, 0),
                |a, b| (a.0.max(b.0), a.1 + b.1, a.2 + b.2, a.3 + b.3),
            );
        drop((a, b));
        let p = sixteen(whole.finish(&edit, &settings).expect("finished"));
        let q = sixteen(under.finish(&edit, &settings).expect("finished"));
        assert_eq!(p.len(), q.len());
        let (most, pixels) = p
            .par_chunks(3)
            .zip(q.par_chunks(3))
            .map(|(a, b)| {
                let d = (0..3)
                    .map(|k| (i32::from(a[k]) - i32::from(b[k])).unsigned_abs())
                    .max()
                    .unwrap_or(0);
                (d, usize::from(d > 0))
            })
            .reduce(|| (0, 0), |a, b| (a.0.max(b.0), a.1 + b.1));
        eprintln!(
            "MASK14 output detail={which}: {w}x{h}, cover rect {rect:?} ({:.1}% of the tiles); \
             in the rect the bands differ by at most {worst:.3e} stops, {differ} of {} half \
             floats not the same; pixels outside the rect with any weight: {stray}; the finished \
             picture (16 bit) differs by at most {most} of 65535, in {pixels} of {} pixels",
            cover.share() * 100.0,
            inside * 4,
            p.len() / 3,
        );
    }
}

/// A brush mask of `strokes` strokes across the frame and `dabs` dabs
/// after them, its look the light's alone or with its Detail.
fn brushed(strokes: usize, dabs: usize, aspect: f32, detail: bool) -> greycard_edit::Adjustment {
    use greycard_edit::brush::{Op, Stroke};
    let mut all = Vec::new();
    for k in 0..strokes {
        let mut s = Stroke::new(Op::Add, 0.03, 0.5, 1.0);
        let v = (0.1 + 0.8 * k as f32 / strokes.max(1) as f32) * aspect;
        s.points = (0..40)
            .map(|i| {
                let t = i as f32 / 39.0;
                [0.1 + 0.8 * t, v + 0.02 * (t * 20.0).sin()]
            })
            .collect();
        all.push(s);
    }
    for k in 0..dabs {
        let mut s = Stroke::new(Op::Add, 0.03, 0.5, 1.0);
        s.points = vec![[0.15 + 0.07 * k as f32, 0.5 * aspect]];
        all.push(s);
    }
    let mut a = greycard_edit::Adjustment {
        id: 7,
        name: "brush".into(),
        ..Default::default()
    };
    a.mask.components.push(Component {
        shape: Shape::Brush { strokes: all },
        ..Default::default()
    });
    a.look.light.exposure = 0.5;
    if detail {
        a.look.detail = greycard_edit::Detail {
            texture: 0.5,
            clarity: 0.4,
            sharpen: 0.5,
            ..Default::default()
        };
    }
    a
}

/// Experiment 15, the worker's part: the frame open under a brush mask
/// (`GREYCARD_MASK_DETAIL=light` for a look of the light alone, else
/// with the mask's Detail), then a dab more and the save the panel
/// sends once it rests, three times: how long until the edit's
/// pictures are kept again. A dab asks for no develop (the same
/// develop, `stages::same_develop`), which is held here too.
#[test]
#[ignore = "needs GREYCARD_MASK_FRAME and a GPU; a measurement"]
fn a_dab_s_save_timed() {
    let Some(given) = frame() else { return };
    let Ok(ctx) = greycard_gpu::Context::own() else {
        super::tests::skipped("the dab's measurement");
        return;
    };
    let detail = std::env::var("GREYCARD_MASK_DETAIL").is_ok_and(|v| v != "light");
    let dir = crate::testing::scratch_dir("dab");
    let path = dir.join(given.file_name().expect("a file"));
    std::fs::hard_link(&given, &path)
        .or_else(|_| std::fs::copy(&given, &path).map(|_| ()))
        .expect("the frame in the scratch folder");
    #[derive(Debug)]
    enum Said {
        Developed(bool, f64),
        Kept,
        Failed(String),
    }
    let (tx, heard) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    let worker = Worker::new(move |o| {
        let said = match o {
            Outcome::Developed {
                settles, seconds, ..
            } => Said::Developed(settles, seconds),
            Outcome::EditedKept { .. } => Said::Kept,
            Outcome::Failed { message, .. } => Said::Failed(message),
            _ => return,
        };
        let _ = tx.lock().unwrap().send(said);
    });
    worker.set_context(greycard_gpu::Context::from_device(ctx.device(), ctx.queue()).expect("ctx"));
    worker.set_thumb_cache(Some(
        greycard_library::thumbs::Thumbs::at(
            dir.join("thumbs"),
            greycard_library::thumbs::DEFAULT_CAP,
        )
        .with_previews(
            crate::edited_pictures::BIG,
            greycard_library::thumbs::DEFAULT_PREVIEW_CAP,
        ),
    ));
    let long = Duration::from_secs(1200);
    // The frame's shape is not known before it is open: 3:4 is near
    // enough for where the strokes lie.
    let aspect = 0.75;
    let edit_with = |dabs: usize| {
        let mut e = plain();
        e.adjustments.push(brushed(20, dabs, aspect, detail));
        e
    };
    let opened = Instant::now();
    worker.send(Job::Open {
        path: path.clone(),
        version: None,
        edit: edit_with(0),
        generation: 1,
        seed_blend: false,
        turn: 0,
        stance_known: false,
        learned: Vec::new(),
    });
    // The open's develop, and its settle when one follows.
    let mut develops = Vec::new();
    loop {
        match heard.recv_timeout(long).expect("the worker answers") {
            Said::Developed(settles, seconds) => {
                develops.push(seconds);
                if !settles {
                    break;
                }
            }
            Said::Failed(why) => panic!("{why}"),
            Said::Kept => {}
        }
    }
    let open_s = opened.elapsed().as_secs_f64();
    let facts_same = {
        // A dab more is the same develop: nothing before the finish
        // reads a stroke.
        let (a, b) = (edit_with(0), edit_with(1));
        let (input, _) = timed_open(&path).expect("opened");
        let facts = input.walked().facts(0);
        crate::stages::same_develop(&a, &b, &facts, None)
    };
    // The first save keeps the pictures of the edit as opened.
    let save = |dabs: usize| {
        let started = Instant::now();
        worker.send(Job::Keep {
            frame: Frame::file(path.clone()),
            edit: edit_with(dabs),
            turn: 0,
            iso: None,
            start: None,
        });
        loop {
            match heard.recv_timeout(long).expect("the worker answers") {
                Said::Kept => break,
                Said::Developed(..) => {}
                Said::Failed(why) => panic!("{why}"),
            }
        }
        started.elapsed().as_secs_f64()
    };
    let first = save(0);
    let times: Vec<f64> = (1..=3).map(save).collect();
    eprintln!(
        "MASK15 save detail={detail}: open to the settled picture {open_s:.2} s (develops {}); a \
         dab is the same develop: {facts_same}; the first save {first:.3} s; a dab more and its \
         save {}; load {}",
        develops
            .iter()
            .map(|s| format!("{s:.2}"))
            .collect::<Vec<_>>()
            .join(", "),
        spread(&times),
        load(),
    );
    worker.stop_all(Duration::from_secs(60));
    crate::testing::remove_dir_retry(&dir);
}

/// The process's footprint now and its peak, bytes, as macOS's
/// `footprint` says them (on Apple silicon what the device holds is in
/// it); nothing elsewhere.
fn footprint() -> (u64, u64) {
    let out = std::process::Command::new("footprint")
        .args(["-p", &std::process::id().to_string()])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let read = |key: &str| {
        out.lines()
            .find_map(|l| l.trim().strip_prefix(key))
            .and_then(|v| {
                let mut parts = v.split_whitespace();
                let n: f64 = parts.next()?.parse().ok()?;
                let unit = match parts.next()? {
                    "KB" => 1u64 << 10,
                    "MB" => 1 << 20,
                    "GB" => 1 << 30,
                    _ => 1,
                };
                Some((n * unit as f64) as u64)
            })
            .unwrap_or(0)
    };
    (read("phys_footprint:"), read("phys_footprint_peak:"))
}

/// Experiment 13: what a retouch leaves held. The frame developed under
/// the plain edit, then with one small Heal patch (no model: the
/// retouch stage makes its picture as a fill's does), then the patch
/// taken off again; after each, a second develop of the same picture
/// (the sharpen's radius moved) so that what is read is what rests,
/// the process's footprint, and what the frame keeps: whether the
/// patched picture is the base's own allocation and whether an upload
/// is held.
#[test]
#[ignore = "needs GREYCARD_MASK_FRAME and a GPU; a measurement"]
fn a_retouch_s_copies_measured() {
    let Some(path) = frame() else { return };
    let (input, _) = timed_open(&path).expect("opened");
    let mut gpu = Some(greycard_gpu::Context::own().expect("a GPU"));
    let mut base = None;
    let mut ai = Ai::new();
    let deliver: Deliver = Arc::new(|_| {});
    let mut run = |edit: &Edit, base: &mut Option<FrameKept>| {
        let started = Instant::now();
        let (outcome, _) = develop_job(
            &input, edit, 0, 1, base, &mut ai, None, None, &mut gpu, &deliver,
        );
        assert!(matches!(outcome, Outcome::Developed { .. }));
        // The outcome's texture goes with it, as a window's last one
        // does when the next lands.
        drop(outcome);
        started.elapsed().as_secs_f64()
    };
    let mut patched = plain();
    patched.retouch.patches.push(greycard_edit::retouch::Patch {
        id: 1,
        points: vec![[0.5, 0.3]],
        radius: 0.01,
        source: Some([0.56, 0.3]),
        ..Default::default()
    });
    let mut lines = Vec::new();
    let mut note = |what: &str, seconds: f64, base: &Option<FrameKept>| {
        let h = base.as_ref().expect("a base");
        let own = !Arc::ptr_eq(&h.image, &h.patched_picture());
        let bytes = h.image.data.len() as u64 * 4;
        let (now, peak) = footprint();
        lines.push(format!(
            "  {what}: develop {seconds:.2} s; footprint {:.2} GB (peak so far {:.2} GB); base in \
             memory {:.2} GB; the patched picture is {}; an upload is held: {}",
            now as f64 / 1e9,
            peak as f64 / 1e9,
            bytes as f64 / 1e9,
            if own {
                format!("a copy of its own, {:.2} GB more", bytes as f64 / 1e9)
            } else {
                "the base's own allocation".into()
            },
            h.kept.has_upload(),
        ));
    };
    let moved = |edit: &Edit, radius: f32| {
        let mut e = edit.clone();
        e.sharpen.auto_radius = false;
        e.sharpen.radius = radius;
        e
    };
    let t = run(&plain(), &mut base);
    note("plain, first develop", t, &base);
    let t = run(&moved(&plain(), 0.8), &mut base);
    note("plain, the sharpen moved", t, &base);
    let t = run(&patched, &mut base);
    note("one Heal patch added", t, &base);
    let t = run(&moved(&patched, 0.8), &mut base);
    note("patched, the sharpen moved", t, &base);
    let t = run(&moved(&patched, 0.9), &mut base);
    note("patched, the sharpen moved again", t, &base);
    let t = run(&plain(), &mut base);
    note("the patch taken off", t, &base);
    let t = run(&moved(&plain(), 0.8), &mut base);
    note("plain, the sharpen moved", t, &base);
    eprintln!(
        "MASK13 retouch copies:\n{}\n  load {}",
        lines.join("\n"),
        load()
    );
}

/// The kinds of mask the finish is timed under.
const FINISH_KINDS: [&str; 8] = [
    "radial",
    "linear",
    "brush-few",
    "brush-many",
    "learned",
    "luminance",
    "color",
    "joined",
];

/// The `k`th adjustment of `kind` on a frame `aspect` tall, a look of
/// the light alone. A learned shape's raster is the caller's to give.
fn finish_adjustment(kind: &str, k: usize, aspect: f32) -> greycard_edit::Adjustment {
    use greycard_edit::mask::Mode;
    let t = k as f32 / 8.0;
    let radial = Shape::Radial {
        center: [
            0.2 + 0.6 * t,
            (0.3 + 0.4 * ((k * 3) % 8) as f32 / 8.0) * aspect,
        ],
        radius: [0.25, 0.2],
        angle: 20.0 * k as f32,
        feather: 0.5,
    };
    let luminance = Shape::Luminance {
        low: 0.2 + 0.05 * t,
        high: 0.7,
        low_feather: 0.1,
        high_feather: 0.1,
    };
    let one = |shape: Shape| Component {
        shape,
        ..Default::default()
    };
    let brush = |strokes: usize, dabs: usize| {
        let b = brushed(strokes, dabs, aspect, false);
        b.mask.components[0].shape.clone()
    };
    let components = match kind {
        "radial" => vec![one(radial)],
        "linear" => vec![one(Shape::Linear {
            from: [0.1 + 0.5 * t, 0.1 * aspect],
            to: [0.4 + 0.5 * t, 0.9 * aspect],
            curvature: 0.0,
        })],
        "brush-few" => vec![one(brush(0, 10))],
        "brush-many" => vec![one(brush(20, 300))],
        "learned" => vec![one(Shape::Subject {})],
        "luminance" => vec![one(luminance)],
        "color" => vec![one(Shape::color_at(45.0 * k as f32))],
        _ => vec![
            one(Shape::Subject {}),
            Component {
                shape: radial,
                mode: Mode::Subtract,
                ..Default::default()
            },
            one(brush(12, 0)),
            Component {
                shape: luminance,
                mode: Mode::Intersect,
                ..Default::default()
            },
        ],
    };
    let mut a = greycard_edit::Adjustment {
        id: 100 + k as u64,
        name: format!("{kind} {k}"),
        ..Default::default()
    };
    a.mask.components = components;
    a.look.light.exposure = 0.3 + 0.05 * t;
    a.look.light.tone.contrast = 1.1;
    a
}

/// A raster standing in for a model's: blobs across the frame.
fn blobs(aspect: f32) -> Arc<Raster> {
    let w = greycard_edit::brush::RASTER_WIDTH;
    let h = greycard_edit::brush::raster_height(w, aspect);
    let data: Vec<u8> = (0..h)
        .flat_map(|y| {
            (0..w).map(move |x| {
                let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
                (255.0 * (0.5 + 0.5 * ((u * 9.0).sin() * (v * 7.0).cos()))).round() as u8
            })
        })
        .collect();
    Arc::new(Raster::from_data(aspect, w, data))
}

/// What the masks cost an export: the frame developed once on the CPU
/// under the plain edit, then finished (sixteen bits, no resize, no
/// output sharpen) under no mask and under one, four and eight of each
/// kind (`GREYCARD_MASK_KIND` for one kind alone, `GREYCARD_MASK_COUNTS`
/// for other counts). Each finish as it is and, with
/// [`greycard_render::finish::unoptimized_masks`] set, as it was,
/// alternated; the least of each, their ratio, and the two pictures
/// compared.
#[test]
#[ignore = "needs GREYCARD_MASK_FRAME; a measurement, and gigabytes"]
fn the_masks_finish_timed() {
    use rayon::prelude::*;
    let Some(path) = frame() else { return };
    let settings = greycard_render::export::Settings {
        format: greycard_render::export::Format::Tiff,
        sharpen: greycard_render::export::Sharpen::Off,
        metadata: greycard_render::export::Metadata::None,
        ..Default::default()
    };
    let sixteen = |r: greycard_render::export::Rendered| match r.pixels {
        greycard_render::export::Pixels::Sixteen(p) => p,
        greycard_render::export::Pixels::Eight(_) => unreachable!(),
    };
    let started = Instant::now();
    let mut developed = FrameDevelop::develop(&path, &plain(), None).expect("developed");
    let develop_s = started.elapsed().as_secs_f64();
    let (w, h) = (developed.image.width, developed.image.height);
    let aspect = h as f32 / w as f32;
    let only = std::env::var("GREYCARD_MASK_KIND").ok();
    let counts: Vec<usize> = std::env::var("GREYCARD_MASK_COUNTS")
        .ok()
        .map(|s| s.split(',').filter_map(|n| n.parse().ok()).collect())
        .unwrap_or_else(|| vec![1, 4, 8]);
    let runs: usize = std::env::var("GREYCARD_MASK_RUNS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(3);
    eprintln!(
        "MASKFINISH {w}x{h} ({:.1} MP): the develop {develop_s:.2} s; seconds a finish, least of \
         {runs}; load {}",
        (w * h) as f64 / 1e6,
        load()
    );
    let learned = blobs(aspect);
    let mut cases: Vec<(String, Edit)> = vec![("none x0".into(), plain())];
    for kind in FINISH_KINDS {
        if only.as_ref().is_some_and(|o| o != kind) {
            continue;
        }
        for &n in &counts {
            let mut edit = plain();
            edit.adjustments = (0..n).map(|k| finish_adjustment(kind, k, aspect)).collect();
            cases.push((format!("{kind} x{n}"), edit));
        }
    }
    for (name, mut edit) in cases {
        // The picture's own look does what the masks' do.
        edit.light.tone.contrast = 1.1;
        developed.input.rasters.rasters = edit
            .adjustments
            .iter()
            .flat_map(|a| {
                a.mask
                    .components
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.shape.is_learned())
                    .map(|(i, _)| ((a.id, i), learned.clone()))
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut times = [f64::INFINITY; 2];
        let mut pictures: [Option<Vec<u16>>; 2] = [None, None];
        for run in 0..runs {
            for (i, was) in [false, true].into_iter().enumerate() {
                greycard_render::finish::unoptimized_masks(was);
                let started = Instant::now();
                let rendered = developed.finish(&edit, &settings).expect("finished");
                times[i] = times[i].min(started.elapsed().as_secs_f64());
                if run == 0 {
                    pictures[i] = Some(sixteen(rendered));
                }
            }
        }
        greycard_render::finish::unoptimized_masks(false);
        let (now, was) = (pictures[0].take().unwrap(), pictures[1].take().unwrap());
        let (most, differ) = now
            .par_iter()
            .zip(was.par_iter())
            .map(|(a, b)| (a.abs_diff(*b), usize::from(a != b)))
            .reduce(|| (0, 0), |a, b| (a.0.max(b.0), a.1 + b.1));
        eprintln!(
            "MASKFINISH {w}x{h} {name:<14} was {:6.3}  now {:6.3}  x{:.2}  differ {differ} of {} \
             samples, most {most} of 65535",
            times[1],
            times[0],
            times[1] / times[0],
            now.len(),
        );
    }
    eprintln!("MASKFINISH {w}x{h} done; load {}", load());
}

/// The least and the median of `times`, milliseconds.
fn least_median_ms(times: &[f64]) -> String {
    let mut v = times.to_vec();
    v.sort_by(f64::total_cmp);
    format!("{:8.2}/{:8.2}", v[0] * 1e3, v[v.len() / 2] * 1e3)
}

/// A brush's raster painted from nothing, as an open, an export, a
/// save and an undone stroke paint it, and one dab more on it: as it
/// is and as it was ([`greycard_edit::brush::unoptimized`]), alternated,
/// least and median of seven, and the texels that differ. For the
/// rasters of a 24 MP and a 102 MP frame; no frame is read.
#[test]
#[ignore = "a measurement"]
fn a_brush_painted_timed() {
    use greycard_edit::brush::{Op, Stroke, unoptimized};
    let strokes_of = |a: &greycard_edit::Adjustment| match &a.mask.components[0].shape {
        Shape::Brush { strokes } => strokes.clone(),
        _ => unreachable!(),
    };
    for (w, h) in [(6048usize, 4032usize), (11656, 8742)] {
        let aspect = h as f32 / w as f32;
        let mut wide = Stroke::new(Op::Add, 0.15, 0.8, 0.5);
        wide.points = (0..30)
            .map(|i| [0.1 + 0.8 * i as f32 / 29.0, 0.5 * aspect])
            .collect();
        let cases = [
            ("10 dabs", strokes_of(&brushed(0, 10, aspect, false))),
            ("20 strokes", strokes_of(&brushed(20, 0, aspect, false))),
            (
                "20 strokes, 300 dabs",
                strokes_of(&brushed(20, 300, aspect, false)),
            ),
            ("1 wide soft stroke", vec![wide]),
        ];
        eprintln!(
            "MASKPAINT the raster of a {w}x{h} frame; ms, least/median of 7; load {}",
            load()
        );
        for (name, strokes) in cases {
            let mut times = [Vec::new(), Vec::new()];
            let mut dabs = [Vec::new(), Vec::new()];
            let mut painted = [None, None];
            for _ in 0..7 {
                for (i, was) in [false, true].into_iter().enumerate() {
                    unoptimized(was);
                    let started = Instant::now();
                    let mut r = Raster::of(&strokes, aspect);
                    times[i].push(started.elapsed().as_secs_f64());
                    // A dab more, in place.
                    let mut more = strokes.clone();
                    let mut dab = Stroke::new(Op::Add, 0.03, 0.5, 1.0);
                    dab.points = vec![[0.33, 0.4 * aspect]];
                    more.push(dab);
                    let started = Instant::now();
                    r.update(&more);
                    dabs[i].push(started.elapsed().as_secs_f64());
                    painted[i] = Some(r);
                }
            }
            unoptimized(false);
            let (now, was) = (painted[0].take().unwrap(), painted[1].take().unwrap());
            let differ = now
                .data()
                .iter()
                .zip(was.data())
                .filter(|(a, b)| a != b)
                .count()
                + usize::from(now.cut() != was.cut());
            eprintln!(
                "MASKPAINT {w}x{h} {name:<22} from nothing: was {}  now {}  x{:.1};  a dab more:                  was {}  now {}  x{:.1};  differ {differ} texels",
                least_median_ms(&times[1]),
                least_median_ms(&times[0]),
                times[1].iter().copied().fold(f64::INFINITY, f64::min)
                    / times[0].iter().copied().fold(f64::INFINITY, f64::min),
                least_median_ms(&dabs[1]),
                least_median_ms(&dabs[0]),
                dabs[1].iter().copied().fold(f64::INFINITY, f64::min)
                    / dabs[0].iter().copied().fold(f64::INFINITY, f64::min),
            );
        }
    }
}
