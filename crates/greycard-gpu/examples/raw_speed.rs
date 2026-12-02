//! The speed experiments' harness: a frame's open taken apart stage by
//! stage on this machine, and the variants of it under trial.
//!
//! ```text
//! GREYCARD_PROBE=1 cargo run --release -p greycard-gpu --example raw_speed -- \
//!     path/to/frame.3fr baseline
//! ```
//!
//! A measurement, not a test: it prints what it timed and asserts
//! nothing. The experiments are named for the list they came from:
//! `baseline` (the open as it is, with the probe's split of each device
//! stage), `transfer` (an upload and a read back alone), `placeholder`
//! (a binned picture in place of the develop), `sharpen` (the
//! iterations a fit view needs), `region` (the develop of what a 1:1
//! view shows), `reduced` (the Detail ops on a reduced picture), and
//! `cache` (a reduced base on disk).

use std::path::Path;
use std::time::Instant;

use greycard_core::WorkingImage;
use greycard_core::develop::ca::CaOptions;
use greycard_core::develop::reduced::bin_mosaic;
use greycard_core::develop::sharpen::{Radius, SharpenOptions, Threshold};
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

thread_local! {
    /// Waits for the device and answers the footprint after: set by
    /// the baseline.
    static SETTLE: std::cell::RefCell<Option<Box<dyn Fn() -> u64>>> =
        const { std::cell::RefCell::new(None) };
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

/// Time a stage, print it with the footprint after it and its peak,
/// and the probe's split of it when the probe is on.
fn stage<T>(name: &str, f: impl FnOnce() -> T) -> T {
    let _ = probe::take();
    let started = Instant::now();
    let (out, peak) = peak_during(f);
    let t = started.elapsed().as_secs_f64();
    let after = footprint();
    let split = probe::take();
    // What the device lets go once it is polled: what was only waiting
    // to be freed.
    let settled = SETTLE.with(|s| s.borrow().as_ref().map(|settle| settle()));
    let _ = probe::take();
    println!(
        "{name:<34} {t:7.3} s   after {:5.2} GB   peak {:5.2} GB   settled {}",
        gb(after),
        gb(peak),
        settled.map_or("-".into(), |b| format!("{:5.2} GB", gb(b)))
    );
    for (kind, e) in split {
        println!(
            "    {kind:<36} {:7.3} s  {:8.1} MiB  x{}",
            e.seconds,
            e.bytes as f64 / (1 << 20) as f64,
            e.count
        );
    }
    out
}

/// Time `f` `runs` times and print the least and the median.
fn timed<T>(name: &str, runs: usize, mut f: impl FnMut() -> T) -> (T, f64) {
    let mut times = Vec::new();
    let mut out = None;
    for _ in 0..runs {
        let started = Instant::now();
        out = Some(f());
        times.push(started.elapsed().as_secs_f64());
    }
    times.sort_by(f64::total_cmp);
    println!(
        "{name:<44} min {:7.3} s  median {:7.3} s  of {runs}",
        times[0],
        times[runs / 2]
    );
    (out.expect("at least one run"), times[0])
}

/// The settings a frame opens under: the engine's defaults.
fn settings() -> DevelopSettings {
    DevelopSettings::default()
}

/// The device half of the develop after the prepare, as the editor's
/// walk runs it: the CA and the demosaic on the device, the move into
/// the working space on the CPU.
struct Opened {
    image: WorkingImage,
    radius: Option<f32>,
    clip_level: f32,
}

fn ca_on_device(ctx: &Context, prepared: &mut Prepared, options: &CaOptions) {
    let pattern = prepared.pattern.clone().expect("a mosaic");
    let (samples, stats) = match prepared.ca_reference.as_ref() {
        Some(reference) => {
            let measured = reference.mosaic(&prepared.samples);
            ctx.correct_ca_measured_on(
                &prepared.samples,
                &measured,
                prepared.width,
                prepared.height,
                &pattern,
                options,
            )
        }
        None => ctx.correct_ca(
            &prepared.samples,
            prepared.width,
            prepared.height,
            &pattern,
            options,
        ),
    }
    .expect("the CA on the device");
    prepared.samples = samples;
    prepared.ca_reference = None;
    prepared.chromatic_aberration = Some(stats);
}

fn demosaic_on_device(ctx: &Context, prepared: &Prepared, s: &DevelopSettings) -> Vec<f32> {
    use greycard_core::DemosaicMethod as M;
    let pattern = prepared.pattern.as_ref().expect("a mosaic");
    let (samples, w, h) = (&prepared.samples, prepared.width, prepared.height);
    let contrast = || dev::dual_contrast(s, prepared.noise.as_ref(), prepared.gains);
    match prepared.demosaic {
        M::Rcd => ctx.demosaic_rcd(samples, w, h, pattern),
        M::Vng4 => ctx.demosaic_vng4(samples, w, h, pattern),
        M::Amaze => ctx.demosaic_amaze(samples, w, h, pattern),
        M::RcdVng4 => ctx.demosaic_rcd_dual(samples, w, h, pattern, contrast()),
        M::AmazeVng4 => ctx.demosaic_amaze_dual(samples, w, h, pattern, contrast()),
        m => panic!("{} has no device version", m.name()),
    }
    .expect("the demosaic on the device")
}

/// The open up to the picture the sharpen reads, each stage timed.
fn open(ctx: &Context, path: &Path, loud: bool) -> Opened {
    let s = settings();
    let run = |name: &str, f: &mut dyn FnMut()| {
        if loud { stage(name, f) } else { f() }
    };
    let mut frame = None;
    run("read and decode", &mut || {
        frame = Some(greycard_core::decode::decode_path(path).expect("decoding"));
    });
    let frame = frame.expect("decoded");
    let mut prepared = None;
    run("prepare", &mut || {
        prepared = Some(dev::prepare_before_ca(&frame, &s, false).expect("preparing"));
    });
    let mut prepared = prepared.expect("prepared");
    if loud {
        println!(
            "    {} x {} = {:.1} MP, demosaic {}",
            prepared.width,
            prepared.height,
            (prepared.width * prepared.height) as f64 / 1e6,
            prepared.demosaic.name()
        );
    }
    if let Some(options) = &s.chromatic_aberration {
        run("CA on the device", &mut || {
            ca_on_device(ctx, &mut prepared, options)
        });
    }
    let mut rgb = Vec::new();
    run("demosaic on the device", &mut || {
        rgb = demosaic_on_device(ctx, &prepared, &s);
    });
    let mut developed = None;
    let mut prepared = Some(prepared);
    run("move into the working space", &mut || {
        developed = Some(
            dev::finish(
                prepared.take().expect("once"),
                std::mem::take(&mut rgb),
                None,
                None,
                &s,
            )
            .expect("finishing"),
        );
    });
    let developed = developed.expect("finished");
    Opened {
        radius: developed.sharpen_radius,
        clip_level: developed.clip_level,
        image: developed.image,
    }
}

fn sharpen_options(iterations: usize) -> SharpenOptions {
    SharpenOptions {
        iterations,
        ..SharpenOptions::default()
    }
}

/// The open as it is.
fn baseline(ctx: &Context, path: &Path) {
    if std::env::var_os("GREYCARD_SETTLE").is_some() {
        let device = ctx.device().clone();
        SETTLE.with(|s| {
            *s.borrow_mut() = Some(Box::new(move || {
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
                std::thread::sleep(std::time::Duration::from_millis(150));
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
                footprint()
            }));
        });
    }
    let whole = Instant::now();
    let opened = open(ctx, path, true);
    let image = stage("upload", || ctx.upload(&opened.image).expect("uploading"));
    let out = ctx.viewport_texture(image.width(), image.height());
    let stats = stage("sharpen, 20 iterations", || {
        ctx.sharpen(
            &image,
            None,
            &sharpen_options(20),
            opened.radius,
            opened.clip_level,
            &out,
        )
        .expect("sharpening")
    });
    println!(
        "total {:.3} s; sharpen radius {:.3}, threshold {:.4}, blend mean {:.3}",
        whole.elapsed().as_secs_f64(),
        stats.radius,
        stats.threshold,
        stats.blend_mean
    );
    let before = footprint();
    drop(out);
    drop(image);
    ctx.release();
    let _ = ctx.device().poll(wgpu::PollType::wait_indefinitely());
    std::thread::sleep(std::time::Duration::from_millis(300));
    let _ = ctx.device().poll(wgpu::PollType::wait_indefinitely());
    println!(
        "footprint {:.2} GB before the device let go, {:.2} GB after; kept {:?}",
        gb(before),
        gb(footprint()),
        ctx.kept_bytes()
    );
}

/// An upload and a read back with nothing computed between.
fn transfer(ctx: &Context, path: &Path) {
    let opened = open(ctx, path, false);
    let mb = (opened.image.data.len() * 4) as f64 / (1 << 20) as f64;
    println!(
        "picture {} x {}, {mb:.0} MiB of floats",
        opened.image.width, opened.image.height
    );
    let (image, _) = timed("upload the picture", 3, || {
        ctx.upload(&opened.image).expect("uploading")
    });
    timed("read the picture back", 3, || {
        ctx.download(&image).expect("reading back")
    });
}

/// 8-bit sRGB levels of a linear value, the default develop's 0.8 stops
/// on it: what a difference is counted in.
fn level(v: f32) -> f32 {
    let v = (v * 1.741).clamp(0.0, 1.0);
    let e = if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    e * 255.0
}

/// The mean of each `n` by `n` block: a picture as a view `n` times
/// out shows it.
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

/// How far apart two pictures are, in 8-bit levels: the mean, the
/// 99th and 99.9th percentiles, the most, and the share of samples a
/// level or more apart. Over the region common to both.
fn apart(name: &str, a: &WorkingImage, b: &WorkingImage) {
    let (w, h) = (a.width.min(b.width), a.height.min(b.height));
    let mut hist = vec![0u64; 2561];
    let mut sum = 0f64;
    for y in 0..h {
        let (ra, rb) = (&a.data[y * a.width * 3..], &b.data[y * b.width * 3..]);
        for i in 0..w * 3 {
            let d = (level(ra[i]) - level(rb[i])).abs();
            sum += f64::from(d);
            hist[((d * 10.0) as usize).min(2560)] += 1;
        }
    }
    let n = (w * h * 3) as u64;
    let at = |q: f64| {
        let want = (n as f64 * q) as u64;
        let mut seen = 0;
        for (i, c) in hist.iter().enumerate() {
            seen += c;
            if seen >= want {
                return i as f64 / 10.0;
            }
        }
        256.0
    };
    let over: u64 = hist[10..].iter().sum();
    println!(
        "{name:<52} mean {:5.3}  p99 {:5.1}  p99.9 {:5.1}  max {:5.1}  >=1 level {:6.3} %",
        sum / n as f64,
        at(0.99),
        at(0.999),
        at(1.0),
        over as f64 * 100.0 / n as f64
    );
}

/// A binned picture in place of the develop: what each way of making
/// one costs, and how far it is from the develop at a fit view.
fn placeholder(ctx: &Context, path: &Path) {
    let s = settings();
    let frame = greycard_core::decode::decode_path(path).expect("decoding");

    // The prepare taken apart, for what a placeholder may leave out.
    println!("-- the prepare's parts");
    timed("prepare, as the open has it", 3, || {
        dev::prepare_before_ca(&frame, &s, false).expect("preparing")
    });
    let bare = DevelopSettings {
        hot_pixels: None,
        highlights: dev::HighlightMode::Clip,
        chromatic_aberration: None,
        dual_contrast: greycard_core::develop::dual::DualContrast::Fixed(0.0),
        ..s.clone()
    };
    timed("prepare, no hot pixels, noise or highlights", 3, || {
        dev::prepare_before_ca(&frame, &bare, false).expect("preparing")
    });
    timed("levels alone", 3, || dev::normalize_levels(&frame));
    timed("prepare, hot pixels off only", 3, || {
        let s = DevelopSettings {
            hot_pixels: None,
            ..s.clone()
        };
        dev::prepare_before_ca(&frame, &s, false).expect("preparing")
    });
    timed("prepare, highlights clipped only", 3, || {
        let s = DevelopSettings {
            highlights: dev::HighlightMode::Clip,
            ..s.clone()
        };
        dev::prepare_before_ca(&frame, &s, false).expect("preparing")
    });
    timed("prepare, fixed dual threshold only", 3, || {
        let s = DevelopSettings {
            dual_contrast: greycard_core::develop::dual::DualContrast::Fixed(0.0),
            ..s.clone()
        };
        dev::prepare_before_ca(&frame, &s, false).expect("preparing")
    });

    // The placeholders.
    println!("-- the placeholders, from the decoded frame to a picture in the working space");
    let binned = |settings: &DevelopSettings, ca: bool, bin: usize| {
        let mut prepared = dev::prepare_before_ca(&frame, settings, false).expect("preparing");
        if ca && let Some(options) = &s.chromatic_aberration {
            ca_on_device(ctx, &mut prepared, options);
        }
        let pattern = prepared.pattern.clone().expect("a mosaic");
        let (rgb, w, h) = bin_mosaic(
            &prepared.samples,
            prepared.width,
            prepared.height,
            &pattern,
            bin,
        );
        let small = Prepared {
            samples: Vec::new(),
            width: w,
            height: h,
            pattern: None,
            ..prepared
        };
        dev::finish(small, rgb, None, None, settings)
            .expect("finishing")
            .image
    };
    let (reduced_ca, _) = timed(
        "A: full prepare, CA, bin 2 (the reduced develop)",
        3,
        || binned(&s, true, 2),
    );
    let (reduced, _) = timed("B: full prepare, no CA, bin 2", 3, || binned(&s, false, 2));
    let (bare2, _) = timed("C: bare prepare, no CA, bin 2", 3, || {
        binned(&bare, false, 2)
    });
    let (bare4, _) = timed("D: bare prepare, no CA, bin 4", 3, || {
        binned(&bare, false, 4)
    });
    // A quick demosaic of the whole mosaic in place of the bin.
    let quick = |method: greycard_core::DemosaicMethod| {
        let mut prepared = dev::prepare_before_ca(&frame, &bare, false).expect("preparing");
        prepared.demosaic = method;
        let rgb = demosaic_on_device(ctx, &prepared, &bare);
        dev::finish(prepared.clone_light_sized(), rgb, None, None, &bare)
            .expect("finishing")
            .image
    };
    let (rcd, _) = timed("E: bare prepare, no CA, RCD on the device", 3, || {
        quick(greycard_core::DemosaicMethod::Rcd)
    });
    timed("upload of a bin-2 picture", 3, || {
        ctx.upload(&bare2).expect("uploading")
    });
    timed("upload of a bin-4 picture", 3, || {
        ctx.upload(&bare4).expect("uploading")
    });

    // Against the develop, sharpened, as views out from it show it.
    println!("-- against the develop (sharpened), in 8-bit levels");
    let opened = open(ctx, path, false);
    let mut full = opened.image.clone();
    ctx.sharpen_image(
        &mut full,
        &sharpen_options(20),
        opened.radius,
        opened.clip_level,
    )
    .expect("sharpening");
    let full4 = shrink(&full, 4);
    let full8 = shrink(&full, 8);
    println!(
        "   a view 4 out is {} x {}, 8 out is {} x {}",
        full4.width, full4.height, full8.width, full8.height
    );
    for (name, image, n) in [
        ("A: reduced develop with CA", &reduced_ca, 2),
        ("B: full prepare, no CA", &reduced, 2),
        ("C: bare prepare, no CA", &bare2, 2),
    ] {
        apart(&format!("{name}, 4 out"), &shrink(image, 4 / n), &full4);
        apart(&format!("{name}, 8 out"), &shrink(image, 8 / n), &full8);
    }
    apart("E: RCD, no CA, 1 out", &rcd, &full);
    apart("E: RCD, no CA, 4 out", &shrink(&rcd, 4), &full4);
    apart("E: RCD, no CA, 8 out", &shrink(&rcd, 8), &full8);
    apart("D: bare prepare, bin 4, 4 out", &bare4, &full4);
    apart("D: bare prepare, bin 4, 8 out", &shrink(&bare4, 2), &full8);
    // What the sharpen alone is worth at those views, for scale.
    apart(
        "(the develop unsharpened, 4 out)",
        &shrink(&opened.image, 4),
        &full4,
    );
    apart(
        "(the develop unsharpened, 8 out)",
        &shrink(&opened.image, 8),
        &full8,
    );
}

/// The sharpen at fewer iterations: its time over the whole picture,
/// and how far it is from 20 at views out.
fn sharpen(ctx: &Context, path: &Path) {
    let opened = open(ctx, path, false);
    let image = ctx.upload(&opened.image).expect("uploading");
    let out = ctx.viewport_texture(image.width(), image.height());
    println!("-- the viewport's sharpen over the whole picture");
    for iterations in [20usize, 12, 8, 4] {
        timed(&format!("sharpen, {iterations} iterations"), 3, || {
            ctx.sharpen(
                &image,
                None,
                &sharpen_options(iterations),
                opened.radius,
                opened.clip_level,
                &out,
            )
            .expect("sharpening")
        });
    }
    drop(out);
    println!("-- against 20 iterations, in 8-bit levels");
    let run = |iterations: usize| {
        let (rgb, _, _) = ctx
            .sharpen_to_image(
                &image,
                None,
                &sharpen_options(iterations),
                opened.radius,
                opened.clip_level,
                true,
                false,
            )
            .expect("sharpening");
        ctx.download(&rgb.expect("applied")).expect("reading back")
    };
    let full = run(20);
    for iterations in [12usize, 8, 4] {
        let less = run(iterations);
        for n in [1usize, 4, 8] {
            apart(
                &format!("{iterations} iterations, {n} out"),
                &shrink(&less, n),
                &shrink(&full, n),
            );
        }
    }
    for n in [1usize, 4, 8] {
        apart(
            &format!("no sharpen at all, {n} out"),
            &shrink(&opened.image, n),
            &shrink(&full, n),
        );
    }
}

/// A rectangle of a mosaic, its origin on an even photosite so the
/// pattern is the frame's.
fn crop_mosaic(p: &Prepared, x0: usize, y0: usize, w: usize, h: usize) -> Prepared {
    let mut samples = vec![0f32; w * h];
    samples.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let from = (y0 + y) * p.width + x0;
        row.copy_from_slice(&p.samples[from..from + w]);
    });
    Prepared {
        samples,
        width: w,
        height: h,
        ca_reference: None,
        ..p.clone_light()
    }
}

/// A prepared frame's facts without its samples.
trait CloneLight {
    fn clone_light(&self) -> Prepared;
}

impl CloneLight for Prepared {
    fn clone_light(&self) -> Prepared {
        Prepared {
            samples: Vec::new(),
            width: self.width,
            height: self.height,
            pattern: self.pattern.clone(),
            gains: self.gains,
            white_balance: self.white_balance,
            noise: self.noise,
            ceiling: self.ceiling,
            headroom: self.headroom,
            ca_reference: None,
            highlights: self.highlights,
            segments: self.segments,
            chromatic_aberration: self.chromatic_aberration,
            hot_pixels: self.hot_pixels,
            sharpen_radius: self.sharpen_radius,
            demosaic: self.demosaic,
            orientation: self.orientation,
            monochrome: self.monochrome,
            clip_codes: None,
        }
    }
}

/// A rectangle of a picture.
fn crop_image(image: &WorkingImage, x0: usize, y0: usize, w: usize, h: usize) -> WorkingImage {
    let mut data = vec![0f32; w * h * 3];
    data.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        let from = ((y0 + y) * image.width + x0) * 3;
        row.copy_from_slice(&image.data[from..from + w * 3]);
    });
    WorkingImage {
        width: w,
        height: h,
        data,
    }
}

/// The develop of what a 1:1 view shows: the demosaic and the sharpen
/// of a screen's worth of the mosaic, timed, and compared with the
/// same pixels of the whole frame's develop.
fn region(ctx: &Context, path: &Path) {
    let s = settings();
    let frame = greycard_core::decode::decode_path(path).expect("decoding");
    let mut prepared = dev::prepare_before_ca(&frame, &s, false).expect("preparing");
    if let Some(options) = &s.chromatic_aberration {
        ca_on_device(ctx, &mut prepared, options);
    }
    // The whole frame's develop, for the reference.
    let rgb = demosaic_on_device(ctx, &prepared, &s);
    let whole = dev::finish(prepared.clone_light_sized(), rgb, None, None, &s).expect("finishing");
    let (radius, clip_level) = (whole.sharpen_radius, whole.clip_level);
    let mut sharp = whole.image.clone();
    let (stats, _) = ctx
        .sharpen_image(&mut sharp, &sharpen_options(20), radius, clip_level)
        .expect("sharpening");

    // A screen's worth at 1:1, in the middle, with a margin the stages'
    // reach is taken from: on a multiple of the sharpen's tile, which
    // is even, so the mosaic's pattern and the tiles line up.
    const TILE: usize = 128;
    let (view_w, view_h) = (
        3456usize.min(prepared.width / 2),
        2234usize.min(prepared.height / 2),
    );
    let margin = 2 * TILE;
    let x0 = ((prepared.width - view_w) / 2 / TILE) * TILE - margin;
    let y0 = ((prepared.height - view_h) / 2 / TILE) * TILE - margin;
    let w = (view_w.div_ceil(TILE) * TILE) + 2 * margin;
    let h = (view_h.div_ceil(TILE) * TILE) + 2 * margin;
    println!(
        "-- a {view_w} x {view_h} view developed as a {w} x {h} region at ({x0}, {y0}): {:.1} MP of {:.1}",
        (w * h) as f64 / 1e6,
        (prepared.width * prepared.height) as f64 / 1e6
    );
    // The frame's orientation would turn the region's picture; the
    // comparison is made unturned.
    assert!(
        whole.image.width == prepared.width,
        "the harness compares an unturned frame"
    );
    let part = crop_mosaic(&prepared, x0, y0, w, h);
    let fixed = SharpenOptions {
        radius: Radius::Fixed(stats.radius),
        contrast: Threshold::Fixed(stats.threshold),
        ..sharpen_options(20)
    };
    let develop_region = || {
        let rgb = demosaic_on_device(ctx, &part, &s);
        let image = dev::finish(part.clone_light_sized(), rgb, None, None, &s)
            .expect("finishing")
            .image;
        let image = ctx.upload(&image).expect("uploading");
        let out = ctx.viewport_texture(image.width(), image.height());
        ctx.sharpen(&image, None, &fixed, radius, clip_level, &out)
            .expect("sharpening");
        // The frame is shown once its rows are read.
        ctx.read_viewport_rows(&out, 0, 1).expect("reading");
    };
    timed(
        "region: demosaic, working space, upload, sharpen",
        5,
        develop_region,
    );
    timed("region: the CA alone, fitted on the region", 3, || {
        let mut p = crop_mosaic(&prepared, x0, y0, w, h);
        // The prepare's mosaic before the CA is not kept here, so this
        // corrects a corrected one: a timing of the work, not a result.
        ca_on_device(ctx, &mut p, s.chromatic_aberration.as_ref().expect("on"));
    });
    timed("region: the demosaic alone", 5, || {
        demosaic_on_device(ctx, &part, &s)
    });

    // The same pixels both ways, inside the margin.
    let rgb = demosaic_on_device(ctx, &part, &s);
    let unsharp = dev::finish(part.clone_light_sized(), rgb, None, None, &s)
        .expect("finishing")
        .image;
    let mut region_sharp = unsharp.clone();
    ctx.sharpen_image(&mut region_sharp, &fixed, radius, clip_level)
        .expect("sharpening");
    let (iw, ih) = (w - 2 * margin, h - 2 * margin);
    println!("-- the view's pixels from the region against the whole frame's, in 8-bit levels");
    apart(
        "demosaic and working space",
        &crop_image(&unsharp, margin, margin, iw, ih),
        &crop_image(&whole.image, x0 + margin, y0 + margin, iw, ih),
    );
    apart(
        "and the sharpen",
        &crop_image(&region_sharp, margin, margin, iw, ih),
        &crop_image(&sharp, x0 + margin, y0 + margin, iw, ih),
    );
    let same = crop_image(&unsharp, margin, margin, iw, ih).data
        == crop_image(&whole.image, x0 + margin, y0 + margin, iw, ih).data;
    let same_sharp = crop_image(&region_sharp, margin, margin, iw, ih).data
        == crop_image(&sharp, x0 + margin, y0 + margin, iw, ih).data;
    println!("identical to the bit: demosaic {same}, sharpened {same_sharp}");
}

/// A prepared frame's facts at its own size, without samples: what
/// [`dev::finish`] reads.
trait CloneLightSized {
    fn clone_light_sized(&self) -> Prepared;
}

impl CloneLightSized for Prepared {
    fn clone_light_sized(&self) -> Prepared {
        Prepared {
            pattern: None,
            ..self.clone_light()
        }
    }
}

/// The Detail ops on a reduced picture against the same ops on the
/// whole one seen reduced.
fn reduced(ctx: &Context, path: &Path) {
    use greycard_core::develop::local_contrast::LocalContrastOptions;
    let opened = open(ctx, path, false);
    let (radius, clip) = (opened.radius, opened.clip_level);
    let image = ctx.upload(&opened.image).expect("uploading");
    for (name, options) in [
        (
            "Clarity +50",
            LocalContrastOptions {
                clarity: 0.5,
                ..LocalContrastOptions::default()
            },
        ),
        (
            "Texture +50",
            LocalContrastOptions {
                texture: 0.5,
                ..LocalContrastOptions::default()
            },
        ),
    ] {
        println!("-- {name}");
        let (whole, _) = timed("on the whole picture, on the device", 3, || {
            let mut out = opened.image.clone();
            ctx.local_contrast_image(&mut out, &options, clip)
                .expect("local contrast");
            out
        });
        for n in [2usize, 4, 8] {
            let small = shrink(&opened.image, n);
            let (on_small, _) = timed(&format!("on the picture {n} out"), 3, || {
                let mut out = small.clone();
                ctx.local_contrast_image(&mut out, &options, clip)
                    .expect("local contrast");
                out
            });
            apart(
                &format!("{name}: on the picture {n} out, against the whole's {n} out"),
                &on_small,
                &shrink(&whole, n),
            );
            if n < 8 {
                apart(
                    &format!("{name}: on the picture {n} out, seen 8 out"),
                    &shrink(&on_small, 8 / n),
                    &shrink(&whole, 8),
                );
            }
            apart(
                &format!("({name}'s own change at {n} out, for scale)"),
                &small,
                &shrink(&whole, n),
            );
        }
    }
    drop(image);
    let _ = radius;
}

/// A reduced base on disk: what it weighs and how long it takes to
/// write and to read back.
fn cache(ctx: &Context, path: &Path) {
    let _ = ctx;
    let s = settings();
    let frame = greycard_core::decode::decode_path(path).expect("decoding");
    let prepared = dev::prepare_before_ca(&frame, &s, false).expect("preparing");
    let pattern = prepared.pattern.clone().expect("a mosaic");
    let dir = std::env::temp_dir().join(format!("greycard-raw-speed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    for bin in [2usize, 4] {
        let (rgb, w, h) = bin_mosaic(
            &prepared.samples,
            prepared.width,
            prepared.height,
            &pattern,
            bin,
        );
        println!("-- bin {bin}: {w} x {h}, {:.1} MP", (w * h) as f64 / 1e6);
        let file = dir.join(format!("base-{bin}.f16"));
        let (bytes, _) = timed("pack to half floats", 3, || {
            let mut out = vec![0u8; rgb.len() * 2];
            out.par_chunks_mut(2)
                .zip(rgb.par_iter())
                .for_each(|(o, v)| {
                    o.copy_from_slice(&half::f16::from_f32(*v).to_le_bytes());
                });
            out
        });
        timed("write", 1, || {
            std::fs::write(&file, &bytes).expect("writing");
        });
        // Read after the page cache is asked to drop nothing: a warm
        // read, which is what a frame opened minutes ago is.
        let (read, _) = timed("read (warm)", 3, || std::fs::read(&file).expect("reading"));
        timed("unpack to floats", 3, || {
            let mut out = vec![0f32; read.len() / 2];
            out.par_iter_mut()
                .zip(read.par_chunks(2))
                .for_each(|(o, b)| {
                    *o = half::f16::from_le_bytes([b[0], b[1]]).to_f32();
                });
            out
        });
        println!(
            "   {:.1} MiB on disk",
            bytes.len() as f64 / (1 << 20) as f64
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// How much of the sharpen's time goes on what its blend mask leaves
/// alone: its time with the mask measured, with everything blended and
/// with nothing blended, and how many blocks and tiles the mask settles
/// before an iteration runs.
fn flat(ctx: &Context, path: &Path) {
    let opened = open(ctx, path, false);
    let image = ctx.upload(&opened.image).expect("uploading");
    let out = ctx.viewport_texture(image.width(), image.height());
    let mut threshold = 0.0;
    for (name, contrast) in [
        ("the mask measured", Threshold::Auto),
        ("everything blended", Threshold::Fixed(0.0)),
        ("nothing blended", Threshold::Fixed(1.0e6)),
    ] {
        let options = SharpenOptions {
            contrast,
            ..SharpenOptions::default()
        };
        let (stats, _) = timed(&format!("sharpen, {name}"), 3, || {
            ctx.sharpen(
                &image,
                None,
                &options,
                opened.radius,
                opened.clip_level,
                &out,
            )
            .expect("sharpening")
        });
        println!(
            "   threshold {:.4}, blend mean {:.3}, clipped {:.4}",
            stats.threshold, stats.blend_mean, stats.clipped
        );
        if matches!(contrast, Threshold::Auto) {
            threshold = stats.threshold;
        }
    }
    drop(out);
    drop(image);
    let mut copy = opened.image.clone();
    let options = SharpenOptions {
        iterations: 1,
        contrast: Threshold::Fixed(threshold),
        ..SharpenOptions::default()
    };
    let (_, blend) = greycard_core::develop::sharpen::sharpen_with_mask(
        &mut copy,
        None,
        &options,
        opened.radius,
        opened.clip_level,
    );
    let (w, h) = (copy.width, copy.height);
    let settled = |size: usize, limit: f32| {
        let (across, down) = (w.div_ceil(size), h.div_ceil(size));
        let mut n = 0usize;
        for j in 0..down {
            for i in 0..across {
                let mut most = 0f32;
                for y in j * size..((j + 1) * size).min(h) {
                    for &b in &blend[y * w + i * size..y * w + ((i + 1) * size).min(w)] {
                        most = most.max(b);
                    }
                }
                if most < limit {
                    n += 1;
                }
            }
        }
        100.0 * n as f64 / (across * down) as f64
    };
    println!("-- what the mask leaves alone, at the measured threshold");
    for size in [32usize, 128] {
        println!(
            "   {size} px squares under 0.01: {:.1}%; under 0.05: {:.1}%; under 0.25: {:.1}%",
            settled(size, 0.01),
            settled(size, 0.05),
            settled(size, 0.25)
        );
    }
    let under = |limit: f32| {
        100.0 * blend.iter().filter(|&&b| b < limit).count() as f64 / blend.len() as f64
    };
    println!(
        "   pixels under 0.01: {:.1}%; under 0.05: {:.1}%; under 0.25: {:.1}%",
        under(0.01),
        under(0.05),
        under(0.25)
    );
}

/// The sharpen with more of its flat blocks left alone: for each
/// settled blend, its time over the whole picture and how far its
/// picture is from the one the reference's rule makes.
fn settle(ctx: &Context, path: &Path) {
    let opened = open(ctx, path, false);
    let run = |ctx: &Context, name: &str| {
        let image = ctx.upload(&opened.image).expect("uploading");
        let out = ctx.viewport_texture(image.width(), image.height());
        timed(&format!("sharpen, settled blend {name}"), 3, || {
            ctx.sharpen(
                &image,
                None,
                &sharpen_options(20),
                opened.radius,
                opened.clip_level,
                &out,
            )
            .expect("sharpening")
        });
        drop(out);
        let (rgb, _, _) = ctx
            .sharpen_to_image(
                &image,
                None,
                &sharpen_options(20),
                opened.radius,
                opened.clip_level,
                true,
                false,
            )
            .expect("sharpening");
        ctx.download(&rgb.expect("applied")).expect("reading back")
    };
    let full = run(ctx, "0.01, the reference's");
    for limit in ["0.05", "0.1", "0.25", "0.5"] {
        // SAFETY: one thread reads the environment here, this one.
        unsafe { std::env::set_var("GREYCARD_SETTLED_BLEND", limit) };
        let other = Context::own().expect("a device");
        let less = run(&other, limit);
        for n in [1usize, 8] {
            apart(
                &format!("settled blend {limit}, {n} out"),
                &shrink(&less, n),
                &shrink(&full, n),
            );
        }
    }
    apart("no sharpen at all, 1 out", &opened.image, &full);
}

/// Lighter develops against the open's: each one's time from the
/// decoded frame to its sharpened picture on the device, and how far
/// that picture is from the open's own. The sharpen's settled blend is
/// the environment's, for both.
fn balance(ctx: &Context, path: &Path) {
    use greycard_core::DemosaicMethod as M;
    let s = settings();
    let frame = greycard_core::decode::decode_path(path).expect("decoding");
    let develop = |ca: bool, method: Option<M>| {
        let mut prepared = dev::prepare_before_ca(&frame, &s, false).expect("preparing");
        if let (true, Some(options)) = (ca, &s.chromatic_aberration) {
            ca_on_device(ctx, &mut prepared, options);
        }
        prepared.ca_reference = None;
        if let Some(method) = method {
            prepared.demosaic = method;
        }
        let rgb = demosaic_on_device(ctx, &prepared, &s);
        let developed = dev::finish(prepared, rgb, None, None, &s).expect("finishing");
        let image = ctx.upload(&developed.image).expect("uploading");
        let (rgb, _, _) = ctx
            .sharpen_to_image(
                &image,
                None,
                &sharpen_options(20),
                developed.sharpen_radius,
                developed.clip_level,
                true,
                false,
            )
            .expect("sharpening");
        rgb.expect("applied")
    };
    let read = |ca: bool, method: Option<M>| ctx.download(&develop(ca, method)).expect("reading");
    let (_, _) = timed("the open's: CA, AMaZE and VNG4", 3, || develop(true, None));
    let full = read(true, None);
    let full8 = shrink(&full, 8);
    for (name, ca, method) in [
        ("no CA, AMaZE and VNG4", false, None),
        ("CA, AMaZE alone", true, Some(M::Amaze)),
        ("no CA, AMaZE alone", false, Some(M::Amaze)),
        ("CA, RCD alone", true, Some(M::Rcd)),
        ("no CA, RCD alone", false, Some(M::Rcd)),
    ] {
        timed(name, 3, || develop(ca, method));
        let other = read(ca, method);
        apart(&format!("{name}, 1 out"), &other, &full);
        apart(&format!("{name}, 8 out"), &shrink(&other, 8), &full8);
    }
}

/// The prepare's parts on the CPU: its time as the open has it and
/// with each part left out, and how many photosites are clipped.
fn prepare(path: &Path) {
    let s = settings();
    let frame = greycard_core::decode::decode_path(path).expect("decoding");
    let run = |name: &str, s: &DevelopSettings| {
        timed(name, 5, || {
            dev::prepare_before_ca(&frame, s, false).expect("preparing")
        })
        .0
    };
    let whole = run("prepare, as the open has it", &s);
    let photosites = whole.width * whole.height;
    if let Some(h) = &whole.highlights {
        println!(
            "   clipped photosites {} of {photosites} ({:.4}%)",
            h.clipped,
            100.0 * h.clipped as f64 / photosites as f64
        );
    }
    if let Some(h) = &whole.hot_pixels {
        println!("   hot pixels: {h:?}");
    }
    drop(whole);
    run(
        "highlights clipped, not rebuilt",
        &DevelopSettings {
            highlights: dev::HighlightMode::Clip,
            ..s.clone()
        },
    );
    run(
        "no hot pixel pass",
        &DevelopSettings {
            hot_pixels: None,
            ..s.clone()
        },
    );
    run(
        "neither",
        &DevelopSettings {
            hot_pixels: None,
            highlights: dev::HighlightMode::Clip,
            ..s.clone()
        },
    );
    timed("levels alone", 5, || dev::normalize_levels(&frame));
}

/// The sharpen of what a 1:1 view shows, by the reference's own part:
/// its time for a screen at a few places in the picture, with and
/// without a ring of tiles around it, beside the whole picture's.
fn view(ctx: &Context, path: &Path) {
    use greycard_core::develop::sharpen::Part;
    let opened = open(ctx, path, false);
    let image = ctx.upload(&opened.image).expect("uploading");
    let out = ctx.viewport_texture(image.width(), image.height());
    let (w, h) = (image.width() as usize, image.height() as usize);
    let run = |name: &str, part: Option<Part>| {
        let options = SharpenOptions {
            part,
            ..SharpenOptions::default()
        };
        timed(name, 5, || {
            ctx.sharpen(
                &image,
                None,
                &options,
                opened.radius,
                opened.clip_level,
                &out,
            )
            .expect("sharpening")
        });
    };
    run("the whole picture", None);
    for (screen, sw, sh) in [("1500x950", 1500usize, 950usize), ("3456x2234", 3456, 2234)] {
        for (place, cx, cy) in [("middle", w / 2, h / 2), ("corner", sw / 2, sh / 2)] {
            for ring in [0usize, 256] {
                let part = Part {
                    x0: (cx - sw / 2).saturating_sub(ring),
                    y0: (cy - sh / 2).saturating_sub(ring),
                    x1: (cx + sw / 2 + ring).min(w),
                    y1: (cy + sh / 2 + ring).min(h),
                };
                run(&format!("{screen} at the {place}, ring {ring}"), Some(part));
            }
        }
    }
    run(
        "one 128 px tile",
        Some(Part {
            x0: w / 2,
            y0: h / 2,
            x1: w / 2 + 1,
            y1: h / 2 + 1,
        }),
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(path), Some(which)) = (args.next(), args.next()) else {
        eprintln!(
            "usage: raw_speed <frame> baseline|transfer|placeholder|sharpen|region|reduced|cache|flat|settle|balance|prepare|view"
        );
        std::process::exit(2);
    };
    let path = Path::new(&path);
    let ctx = Context::own().expect("a device");
    println!(
        "{} on {}; probe {}; footprint {:.2} GB",
        which,
        ctx.name(),
        if probe::on() { "on" } else { "off" },
        gb(footprint())
    );
    match which.as_str() {
        "baseline" => baseline(&ctx, path),
        "transfer" => transfer(&ctx, path),
        "placeholder" => placeholder(&ctx, path),
        "sharpen" => sharpen(&ctx, path),
        "region" => region(&ctx, path),
        "reduced" => reduced(&ctx, path),
        "cache" => cache(&ctx, path),
        "flat" => flat(&ctx, path),
        "settle" => settle(&ctx, path),
        "prepare" => prepare(path),
        "view" => view(&ctx, path),
        "balance" => balance(&ctx, path),
        other => panic!("no experiment named {other}"),
    }
}
