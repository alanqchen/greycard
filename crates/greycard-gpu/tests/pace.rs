//! The stages under the pacing against the same stages unpaced: cut
//! into as many submissions as the pacing can make of them, each stage
//! gives the planes it gives whole, to the bit.
//!
//! Without a GPU adapter each test says so and returns; it does not
//! pass in silence. (`cargo test` shows the line with `--nocapture`.)

use std::time::Duration;

use greycard_core::develop::ca::CaOptions;
use greycard_core::develop::dehaze::DehazeOptions;
use greycard_core::develop::dual::DualContrast;
use greycard_core::develop::lens::{Distortion, LensCorrection};
use greycard_core::develop::local_contrast::LocalContrastOptions;
use greycard_core::develop::sharpen::SharpenOptions;
use greycard_core::image::WorkingImage;
use greycard_core::raw::{CfaColor, CfaPattern};
use greycard_gpu::{Context, Pacing};

fn context() -> Option<Context> {
    match Context::own() {
        Ok(c) => Some(c),
        Err(e) => {
            assert!(
                std::env::var_os("GREYCARD_REQUIRE_GPU").is_none_or(|v| v.is_empty()),
                "the pacing has nothing to run on ({e}) and GREYCARD_REQUIRE_GPU is set"
            );
            eprintln!("SKIPPED: the pacing has nothing to run on ({e})");
            println!("SKIPPED: the pacing has nothing to run on ({e})");
            None
        }
    }
}

fn bayer(name: &str) -> CfaPattern {
    let colors = name
        .chars()
        .map(|c| match c {
            'R' => CfaColor::Red,
            'G' => CfaColor::Green,
            _ => CfaColor::Blue,
        })
        .collect();
    CfaPattern::new(2, 2, colors).unwrap()
}

/// A busy scene in linear light at a pixel: waves at several angles, a
/// hard edge, and a square near the clip.
fn rgb_at(x: f32, y: f32) -> [f32; 3] {
    let v = (x * 0.11).sin() * (y * 0.07).cos()
        + (x * 0.031 + y * 0.052).sin()
        + ((x * 0.9 + y * 0.37) * 0.23).sin() * 0.5
        + ((x - y) * 0.017).cos() * 0.7;
    let base = 0.45 + 0.3 * v / 3.2;
    let edge = if x > 1.3 * y { 0.12 } else { 0.0 };
    let bright = if (x as usize / 90) % 4 == 1 && (y as usize / 70) % 3 == 1 {
        0.4
    } else {
        0.0
    };
    [
        base + edge + bright,
        base * 0.9 + bright + 0.02 * (x * 0.4).sin(),
        base * 0.7 + 0.5 * edge + bright,
    ]
}

fn mosaic(w: usize, h: usize, pattern: &CfaPattern) -> Vec<f32> {
    (0..w * h)
        .map(|i| {
            let (y, x) = (i / w, i % w);
            rgb_at(x as f32, y as f32)[pattern.color_at(y, x).rgb_index().unwrap()]
        })
        .collect()
}

fn picture(w: usize, h: usize) -> WorkingImage {
    let mut image = WorkingImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let k = (y * w + x) * 3;
            image.data[k..k + 3].copy_from_slice(&rgb_at(x as f32, y as f32));
        }
    }
    image
}

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

/// The shortest budget there is: every stage cut as far as it goes.
const SHORTEST: Pacing = Pacing::Always(Duration::from_nanos(1));

/// `run` unpaced, then under the shortest budget twice (the second
/// with the rates the first learned), and under one a stage's pieces
/// grow under: each its result, and that the paced runs waited more
/// often than the unpaced one, so the test is of the pacing.
fn paced_and_not<T>(ctx: &Context, what: &str, run: impl Fn() -> T) -> Vec<T> {
    under_each_pacing(ctx, what, true, run)
}

/// As [`paced_and_not`], for a stage the stage pacing does not cut:
/// the local contrast and the dehaze, held to the watchdog's budget by
/// `pace::Paced` whatever the stage pacing (§922). Their results must
/// still not change with it, but their waits do not follow it.
fn the_same_under_each_pacing<T>(ctx: &Context, what: &str, run: impl Fn() -> T) -> Vec<T> {
    under_each_pacing(ctx, what, false, run)
}

fn under_each_pacing<T>(ctx: &Context, what: &str, cut: bool, run: impl Fn() -> T) -> Vec<T> {
    let pace = ctx.stage_pace();
    let mut out = Vec::new();
    pace.set(Pacing::Off);
    let before = ctx.waits();
    out.push(run());
    let unpaced = ctx.waits() - before;
    for pacing in [
        SHORTEST,
        SHORTEST,
        Pacing::Always(Duration::from_micros(300)),
        Pacing::Always(Duration::from_millis(3)),
    ] {
        pace.set(pacing);
        let before = ctx.waits();
        out.push(run());
        let waits = ctx.waits() - before;
        if cut && pacing == SHORTEST {
            assert!(
                waits > unpaced,
                "{what}: {waits} waits under the shortest budget, {unpaced} unpaced"
            );
        }
    }
    pace.set(Pacing::Off);
    out
}

#[test]
fn the_ca_paced_is_the_ca() {
    let Some(ctx) = context() else { return };
    let (w, h) = (332, 418);
    for name in ["RGGB", "GBRG"] {
        let pattern = bayer(name);
        let samples = mosaic(w, h, &pattern);
        let other: Vec<f32> = samples.iter().map(|v| v * 0.8).collect();
        for avoid_color_shift in [true, false] {
            let options = CaOptions {
                avoid_color_shift,
                ..CaOptions::default()
            };
            let what = format!("{name}, avoid_color_shift {avoid_color_shift}");
            let runs = paced_and_not(&ctx, &what, || {
                let (out, stats) = ctx
                    .correct_ca(&samples, w, h, &pattern, &options)
                    .expect("corrects");
                let (followed, _) = ctx
                    .correct_ca_measured_on(&other, &samples, w, h, &pattern, &options)
                    .expect("corrects");
                let sums = ctx
                    .ca_coefficients(&samples, w, h, &pattern)
                    .expect("measures");
                (bits(&out), bits(&followed), format!("{stats:?} {sums:?}"))
            });
            for run in &runs[1..] {
                assert!(run.0 == runs[0].0, "{what}: the corrected mosaic");
                assert!(run.1 == runs[0].1, "{what}: the mosaic that follows");
                assert!(run.2 == runs[0].2, "{what}: the stats and the sums");
            }
        }
    }
}

#[test]
fn the_demosaics_paced_are_the_demosaics() {
    let Some(ctx) = context() else { return };
    // Taller than three of the bands the pacing makes, and wider than
    // a tile of AMaZE's.
    let (w, h) = (212, 700);
    let pattern = bayer("RGGB");
    let samples = mosaic(w, h, &pattern);
    type Run<'a> = (&'a str, Box<dyn Fn() -> Vec<f32> + 'a>);
    let runs: Vec<Run> = vec![
        (
            "AMaZE",
            Box::new(|| ctx.demosaic_amaze(&samples, w, h, &pattern).expect("runs")),
        ),
        (
            "RCD",
            Box::new(|| ctx.demosaic_rcd(&samples, w, h, &pattern).expect("runs")),
        ),
        (
            "VNG4",
            Box::new(|| ctx.demosaic_vng4(&samples, w, h, &pattern).expect("runs")),
        ),
        (
            "the RCD dual, a fixed threshold",
            Box::new(|| {
                ctx.demosaic_rcd_dual(&samples, w, h, &pattern, DualContrast::Fixed(0.05))
                    .expect("runs")
            }),
        ),
        (
            "the AMaZE dual, a fixed threshold",
            Box::new(|| {
                ctx.demosaic_amaze_dual(&samples, w, h, &pattern, DualContrast::Fixed(0.05))
                    .expect("runs")
            }),
        ),
        (
            "the AMaZE dual, the threshold searched for",
            Box::new(|| {
                ctx.demosaic_amaze_dual(&samples, w, h, &pattern, DualContrast::Tiles)
                    .expect("runs")
            }),
        ),
    ];
    for (what, run) in &runs {
        let out = paced_and_not(&ctx, what, || bits(&run()));
        for paced in &out[1..] {
            assert!(*paced == out[0], "{what}");
        }
    }
}

#[test]
fn the_upload_and_the_lens_paced_are_themselves() {
    let Some(ctx) = context() else { return };
    let image = picture(301, 403);
    let out = paced_and_not(&ctx, "the upload", || {
        let up = ctx.upload(&image).expect("uploads");
        bits(&ctx.download(&up).expect("reads back").data)
    });
    for paced in &out {
        assert!(*paced == bits(&image.data), "the upload");
    }
    let correction = LensCorrection {
        distortion: Some(Distortion::Poly3 { k1: -0.06 }),
        ..Default::default()
    };
    let out = paced_and_not(&ctx, "the lens", || {
        bits(
            &ctx.correct_lens(&image, &correction)
                .expect("corrects")
                .0
                .data,
        )
    });
    for paced in &out[1..] {
        assert!(*paced == out[0], "the lens");
    }
}

#[test]
fn the_detail_section_paced_is_itself() {
    let Some(ctx) = context() else { return };
    let image = picture(301, 403);
    let options = LocalContrastOptions {
        texture: 0.4,
        clarity: 0.5,
        structure: 0.3,
        headroom: 0.0,
    };
    // The second wide enough for Clarity's and Structure's grids.
    for wide in [&image, &picture(3101, 517)] {
        let what = format!("the local contrast at {}x{}", wide.width, wide.height);
        let out = the_same_under_each_pacing(&ctx, &what, || {
            let mut out = wide.clone();
            let stats = ctx
                .local_contrast_image(&mut out, &options, 2.0)
                .expect("runs");
            (bits(&out.data), format!("{stats:?}"))
        });
        for paced in &out[1..] {
            assert!(*paced == out[0], "{what}");
        }
    }
    let out = the_same_under_each_pacing(&ctx, "the dehaze", || {
        let mut out = image.clone();
        let stats = ctx
            .dehaze_image(
                &mut out,
                &DehazeOptions {
                    amount: 0.6,
                    ..Default::default()
                },
            )
            .expect("runs");
        (bits(&out.data), format!("{stats:?}"))
    });
    for paced in &out[1..] {
        assert!(*paced == out[0], "the dehaze");
    }
}

#[test]
fn the_sharpen_under_the_stages_budget_is_the_sharpen() {
    let Some(ctx) = context() else { return };
    let image = picture(320, 240);
    // A band of tiles a batch, so the iterations have batches to pace.
    ctx.set_sharpen_atlas_budget(4);
    let options = SharpenOptions {
        iterations: 12,
        ..Default::default()
    };
    let out = paced_and_not(&ctx, "the sharpen", || {
        let mut out = image.clone();
        let (stats, mask) = ctx
            .sharpen_image(&mut out, &options, Some(1.0), 2.0)
            .expect("sharpens");
        (bits(&out.data), bits(&mask), format!("{stats:?}"))
    });
    for paced in &out[1..] {
        assert!(*paced == out[0], "the sharpen");
    }
}
