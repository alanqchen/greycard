//! The other shaders' kernels as they were and as they are, in turn:
//! the automatic CA correction, the local contrast, the dehaze, and
//! the lens correction, on a frame of this machine's. The CA's and the
//! lens's kernels have one version now (upstream's, PRs 391 and 393),
//! so their two sides run the same kernels.
//!
//! ```text
//! GREYCARD_PROBE=1 cargo run --release -p greycard-gpu --example shader_speed -- \
//!     path/to/frame.3fr ca|local|dehaze|lens|all
//! ```
//!
//! A measurement, not a test: it prints what it timed and asserts
//! nothing. Each case runs `GREYCARD_RUNS` times (5) with the kernels
//! as they were ([`Context::use_unoptimized_shader_kernels`]) and as
//! they are, one after the other in one process, and prints the least
//! and the median of each, their ratio, how far apart the two results
//! are in their bits, whether what each decided is the same, and each
//! one's highest footprint. With the probe on, each one's split by
//! kernel, a mean over the runs. `GREYCARD_CASE` runs only the cases
//! whose names hold it.

use std::path::Path;
use std::time::Instant;

use greycard_core::WorkingImage;
use greycard_core::develop::ca::CaOptions;
use greycard_core::develop::dehaze::DehazeOptions;
use greycard_core::develop::lens::{ChromaticAberration, Distortion, LensCorrection, Vignetting};
use greycard_core::develop::local_contrast::LocalContrastOptions;
use greycard_core::develop::{self as dev, DevelopSettings, Prepared};
use greycard_gpu::{Context, probe};
use rayon::prelude::*;

/// The process's physical footprint in bytes: on Apple silicon the
/// device's allocations are in it. Zero elsewhere.
#[cfg(target_os = "macos")]
fn footprint() -> u64 {
    // rusage_info_v4: a 16-byte uuid, then 64-bit fields, the eighth of
    // which is the physical footprint.
    unsafe extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
        fn getpid() -> i32;
    }
    let mut info = [0u64; 64];
    // SAFETY: the buffer is larger than any rusage_info flavor.
    let ok = unsafe { proc_pid_rusage(getpid(), 4, info.as_mut_ptr()) };
    if ok == 0 { info[9] } else { 0 }
}

#[cfg(not(target_os = "macos"))]
fn footprint() -> u64 {
    0
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / (1u64 << 30) as f64
}

/// The highest footprint seen while `f` ran, sampled every 5 ms.
fn peak_during<T>(f: impl FnOnce() -> T) -> (T, u64) {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    let stop = Arc::new(AtomicBool::new(false));
    let peak = Arc::new(AtomicU64::new(footprint()));
    let sampler = {
        let (stop, peak) = (stop.clone(), peak.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                peak.fetch_max(footprint(), Ordering::Relaxed);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        })
    };
    let out = f();
    stop.store(true, Ordering::Relaxed);
    let _ = sampler.join();
    peak.fetch_max(footprint(), Ordering::Relaxed);
    (out, peak.load(Ordering::Relaxed))
}

/// How many samples of two results differ in their bits, and the most
/// they differ by.
fn bits_apart(a: &[f32], b: &[f32]) -> String {
    let (differing, largest) = a
        .par_iter()
        .zip(b)
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .map(|(a, b)| (1usize, (a - b).abs()))
        .reduce(|| (0, 0.0), |a, b| (a.0 + b.0, a.1.max(b.1)));
    if differing == 0 {
        return "bit-identical".to_string();
    }
    format!(
        "{differing} of {} samples differ, by at most {largest:e}",
        a.len()
    )
}

fn wait(ctx: &Context) {
    let _ = ctx.device().poll(wgpu::PollType::wait_indefinitely());
}

fn runs() -> usize {
    std::env::var("GREYCARD_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5)
}

fn wanted(name: &str) -> bool {
    std::env::var("GREYCARD_CASE")
        .ok()
        .is_none_or(|only| name.contains(only.as_str()))
}

/// The probe's kinds and their seconds, summed over a side's runs.
type Split = Vec<(&'static str, f64)>;

/// One case's two sides: the kernels as they were (0) and as they are
/// (1), each run in turn `runs()` times. `run` does the work once and
/// waits for it; what the last run of each side gave comes back.
fn in_turn<T>(ctx: &Context, name: &str, mut run: impl FnMut() -> T) -> [T; 2] {
    let runs = runs();
    let mut times = [Vec::new(), Vec::new()];
    let mut splits: [Split; 2] = Default::default();
    let mut peaks = [0u64; 2];
    let mut last: [Option<T>; 2] = [None, None];
    for _ in 0..runs {
        for (k, unoptimized) in [true, false].into_iter().enumerate() {
            ctx.use_unoptimized_shader_kernels(unoptimized);
            // The last run's result goes before this one is timed.
            last[k] = None;
            wait(ctx);
            let _ = probe::take();
            let started = Instant::now();
            let (out, peak) = peak_during(&mut run);
            times[k].push(started.elapsed().as_secs_f64());
            peaks[k] = peaks[k].max(peak);
            last[k] = Some(out);
            for (kind, e) in probe::take() {
                match splits[k].iter_mut().find(|(name, _)| *name == kind) {
                    Some((_, sum)) => *sum += e.seconds,
                    None => splits[k].push((kind, e.seconds)),
                }
            }
        }
    }
    ctx.use_unoptimized_shader_kernels(false);
    for t in &mut times {
        t.sort_by(f64::total_cmp);
    }
    println!(
        "{name:<34} before {:6.3} ({:6.3})  after {:6.3} ({:6.3})  x{:5.2}   peak {:.2} GB and {:.2} GB",
        times[0][0],
        times[0][runs / 2],
        times[1][0],
        times[1][runs / 2],
        times[0][0] / times[1][0],
        gb(peaks[0]),
        gb(peaks[1]),
    );
    for (side, split) in ["before", "after"].iter().zip(&splits) {
        for (kind, seconds) in split {
            println!("    {side:<7} {kind:<40} {:7.4} s", seconds / runs as f64);
        }
    }
    last.map(|out| out.expect("at least one run"))
}

/// The frame prepared up to the mosaic the CA reads.
fn prepared(path: &Path, s: &DevelopSettings) -> Prepared {
    let frame = greycard_core::decode::decode_path(path).expect("decoding");
    let prepared = dev::prepare_before_ca(&frame, s, false).expect("preparing");
    println!(
        "{} x {} = {:.1} MP, demosaic {}",
        prepared.width,
        prepared.height,
        (prepared.width * prepared.height) as f64 / 1e6,
        prepared.demosaic.name()
    );
    prepared
}

/// The developed picture the Detail ops read, the automatic CA left
/// out: it does not change what they cost.
fn opened(ctx: &Context, path: &Path) -> (WorkingImage, f32) {
    use greycard_core::DemosaicMethod as M;
    let s = DevelopSettings {
        chromatic_aberration: None,
        ..DevelopSettings::default()
    };
    let prepared = prepared(path, &s);
    let pattern = prepared.pattern.as_ref().expect("a mosaic");
    let (samples, w, h) = (&prepared.samples, prepared.width, prepared.height);
    let contrast = || dev::dual_contrast(&s, prepared.noise.as_ref(), prepared.gains);
    let rgb = match prepared.demosaic {
        M::Rcd => ctx.demosaic_rcd(samples, w, h, pattern),
        M::Vng4 => ctx.demosaic_vng4(samples, w, h, pattern),
        M::Amaze => ctx.demosaic_amaze(samples, w, h, pattern),
        M::RcdVng4 => ctx.demosaic_rcd_dual(samples, w, h, pattern, contrast()),
        M::AmazeVng4 => ctx.demosaic_amaze_dual(samples, w, h, pattern, contrast()),
        m => panic!("{} has no device version", m.name()),
    }
    .expect("the demosaic on the device");
    let developed = dev::finish(prepared, rgb, None, None, &s).expect("finishing");
    (developed.image, developed.clip_level)
}

/// The mean of each `n` by `n` block: a picture as a reduced develop
/// has it.
fn shrink(image: &WorkingImage, n: usize) -> WorkingImage {
    let (w, h) = (image.width / n, image.height / n);
    let mut data = vec![0f32; w * h * 3];
    data.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut sum = [0f32; 3];
            for dy in 0..n {
                let from = ((y * n + dy) * image.width + x * n) * 3;
                for dx in 0..n {
                    for c in 0..3 {
                        sum[c] += image.data[from + dx * 3 + c];
                    }
                }
            }
            for c in 0..3 {
                row[x * 3 + c] = sum[c] / (n * n) as f32;
            }
        }
    });
    WorkingImage {
        width: w,
        height: h,
        data,
    }
}

/// The automatic CA correction: the corrected mosaic and what it
/// measured, and the first pass's sums a tile, which its shifts are
/// decided from.
fn ca(ctx: &Context, path: &Path) {
    let s = DevelopSettings::default();
    let prepared = prepared(path, &s);
    let pattern = prepared.pattern.clone().expect("a mosaic");
    let (w, h) = (prepared.width, prepared.height);
    // The mosaic the fit is measured on, when it is not the one
    // corrected (a frame with headroom).
    let measured = prepared
        .ca_reference
        .as_ref()
        .map(|reference| reference.mosaic(&prepared.samples));
    println!(
        "measured on {}",
        if measured.is_some() {
            "another mosaic, the frame's without its headroom"
        } else {
            "the mosaic it corrects"
        }
    );
    let cases = [
        ("ca: 2 passes, guard (default)", CaOptions::default()),
        (
            "ca: 2 passes, no guard",
            CaOptions {
                avoid_color_shift: false,
                ..CaOptions::default()
            },
        ),
        (
            "ca: 1 pass, guard",
            CaOptions {
                iterations: 1,
                ..CaOptions::default()
            },
        ),
    ];
    for (name, options) in cases {
        if !wanted(name) {
            continue;
        }
        let [before, after] = in_turn(ctx, name, || {
            match measured.as_ref() {
                Some(measured) => ctx.correct_ca_measured_on(
                    &prepared.samples,
                    measured,
                    w,
                    h,
                    &pattern,
                    &options,
                ),
                None => ctx.correct_ca(&prepared.samples, w, h, &pattern, &options),
            }
            .expect("the CA on the device")
        });
        println!(
            "    mosaic: {}; stats {} ({:?})",
            bits_apart(&before.0, &after.0),
            if before.1 == after.1 {
                "equal"
            } else {
                "NOT equal"
            },
            after.1
        );
    }
    if wanted("ca: sums") {
        let source = measured.as_ref().unwrap_or(&prepared.samples);
        let [before, after] = in_turn(ctx, "ca: sums of the first pass", || {
            ctx.ca_coefficients(source, w, h, &pattern)
                .expect("the CA's sums")
        });
        let flat = |c: &[greycard_core::develop::ca::Coefficients]| -> Vec<f32> {
            c.iter().flatten().flatten().flatten().copied().collect()
        };
        println!("    sums: {}", bits_apart(&flat(&before), &flat(&after)));
    }
}

/// The local contrast, at the frame's size (Clarity and Structure on
/// their grids) and on the picture reduced to a long edge under 2540,
/// where Clarity's filter is the exact one at a radius of up to 63.
fn local(ctx: &Context, path: &Path) {
    let (image, clip_level) = opened(ctx, path);
    let n = image.width.max(image.height).div_ceil(2400);
    let small = shrink(&image, n);
    let cases = [
        (
            "texture 0.5",
            LocalContrastOptions {
                texture: 0.5,
                clarity: 0.0,
                structure: 0.0,
                headroom: 0.0,
            },
        ),
        (
            "clarity 0.5",
            LocalContrastOptions {
                texture: 0.0,
                clarity: 0.5,
                structure: 0.0,
                headroom: 0.0,
            },
        ),
        (
            "texture 0.3, clarity 0.3",
            LocalContrastOptions {
                texture: 0.3,
                clarity: 0.3,
                structure: 0.0,
                headroom: 0.0,
            },
        ),
        (
            "all three at 0.3",
            LocalContrastOptions {
                texture: 0.3,
                clarity: 0.3,
                structure: 0.3,
                headroom: 0.0,
            },
        ),
    ];
    for (size, picture) in [("full", &image), ("reduced", &small)] {
        let uploaded = ctx.upload(picture).expect("uploading");
        for (name, options) in cases {
            let name = format!("local {size}: {name}");
            if !wanted(&name) {
                continue;
            }
            let [before, after] = in_turn(ctx, &name, || {
                let out = ctx
                    .local_contrast(&uploaded, &options, clip_level)
                    .expect("the local contrast");
                wait(ctx);
                out
            });
            let pictures = [&before.0, &after.0].map(|i| ctx.download(i).expect("reading back"));
            println!(
                "    {} x {}, radii {:?}: {}",
                picture.width,
                picture.height,
                after.1,
                bits_apart(&pictures[0].data, &pictures[1].data),
            );
        }
    }
}

/// The dehaze's two halves on the device: the block sums the fit's
/// reduced copy is made from, and the apply of the fitted model.
fn dehaze(ctx: &Context, path: &Path) {
    let (image, _) = opened(ctx, path);
    let uploaded = ctx.upload(&image).expect("uploading");
    if wanted("dehaze: block sums") {
        let [before, after] = in_turn(ctx, "dehaze: block sums", || {
            ctx.dehaze_reduced(&uploaded).expect("the block sums")
        });
        println!(
            "    reduced copy: {}; airlight {}",
            bits_apart(before.means(), after.means()),
            if before.airlight() == after.airlight() {
                "equal"
            } else {
                "NOT equal"
            }
        );
    }
    let reduced = ctx.dehaze_reduced(&uploaded).expect("the block sums");
    for amount in [0.5, -0.3] {
        let name = format!("dehaze: apply, amount {amount}");
        if !wanted(&name) {
            continue;
        }
        let model = reduced
            .model(&DehazeOptions {
                amount,
                ..Default::default()
            })
            .expect("a model for a non-zero amount");
        let [before, after] = in_turn(ctx, &name, || {
            ctx.dehaze(&uploaded, &model).expect("the dehaze")
        });
        let pictures = [&before.0, &after.0].map(|i| ctx.download(i).expect("reading back"));
        println!(
            "    picture: {}; stats {} ({:?})",
            bits_apart(&pictures[0].data, &pictures[1].data),
            if before.1 == after.1 {
                "equal"
            } else {
                "NOT equal"
            },
            after.1
        );
    }
}

/// The lens correction: a distortion alone, and with a CA model, where
/// each channel reads at its own place.
fn lens(ctx: &Context, path: &Path) {
    let (image, _) = opened(ctx, path);
    let distortion = Some(Distortion::Ptlens {
        a: 0.012,
        b: -0.031,
        c: 0.004,
    });
    let cases = [
        (
            "lens: distortion, vignetting",
            LensCorrection {
                distortion,
                vignetting: Some(Vignetting {
                    k: [-0.35, 0.1, -0.02],
                }),
                ..LensCorrection::default()
            },
        ),
        (
            "lens: distortion, CA, vignetting",
            LensCorrection {
                distortion,
                chromatic_aberration: Some(ChromaticAberration {
                    red: [1.0003, 0.0, -0.0002],
                    blue: [0.9996, 0.0, 0.0003],
                }),
                vignetting: Some(Vignetting {
                    k: [-0.35, 0.1, -0.02],
                }),
                ..LensCorrection::default()
            },
        ),
    ];
    for (name, correction) in cases {
        if !wanted(name) {
            continue;
        }
        let [before, after] = in_turn(ctx, name, || {
            ctx.correct_lens(&image, &correction)
                .expect("the lens correction")
        });
        println!(
            "    picture: {}; stats {}",
            bits_apart(&before.0.data, &after.0.data),
            if before.1 == after.1 {
                "equal"
            } else {
                "NOT equal"
            }
        );
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(path), Some(which)) = (args.next(), args.next()) else {
        eprintln!("usage: shader_speed <frame> ca|local|dehaze|lens|all");
        std::process::exit(2);
    };
    let path = Path::new(&path);
    let ctx = Context::own().expect("a device");
    println!(
        "{} on {}; probe {}; {} runs of each in turn; seconds, least (median)",
        which,
        ctx.name(),
        if probe::on() { "on" } else { "off" },
        runs()
    );
    match which.as_str() {
        "ca" => ca(&ctx, path),
        "local" => local(&ctx, path),
        "dehaze" => dehaze(&ctx, path),
        "lens" => lens(&ctx, path),
        "all" => {
            ca(&ctx, path);
            local(&ctx, path);
            dehaze(&ctx, path);
            lens(&ctx, path);
        }
        other => {
            eprintln!("no experiment named {other}");
            std::process::exit(2);
        }
    }
}
