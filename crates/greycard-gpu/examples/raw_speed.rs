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
//! view shows), `reduced` (the Detail ops on a reduced picture),
//! `cache` (a reduced base on disk), `mips` (the view below 1:1
//! drawn from the picture's reduced levels: what they cost to make
//! and to draw, and how near the picture is), `device` (the
//! picture kept on the device from the demosaic to the sharpen), and
//! `sharpens` (the sharpen's iterations as they were and as they are,
//! in turn).

use std::path::Path;
use std::time::Instant;

use greycard_core::WorkingImage;
use greycard_core::develop::ca::CaOptions;
use greycard_core::develop::reduced::bin_mosaic;
use greycard_core::develop::sharpen::{Radius, SharpenOptions, Threshold};
use greycard_core::develop::{self as dev, DevelopSettings, Prepared};
use greycard_gpu::{Context, DeviceDemosaic, IntoWorking, probe};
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
    let out = ctx
        .viewport_texture(image.width(), image.height())
        .expect("a viewport texture");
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
    let out = ctx
        .viewport_texture(image.width(), image.height())
        .expect("a viewport texture");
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
            dual_contrast: self.dual_contrast,
            orientation: self.orientation,
            monochrome: self.monochrome,
            clip_codes: None,
            clipped: self.clipped,
            gain_table: self.gain_table.clone(),
            seconds: Vec::new(),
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
        let out = ctx
            .viewport_texture(image.width(), image.height())
            .expect("a viewport texture");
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
    let out = ctx
        .viewport_texture(image.width(), image.height())
        .expect("a viewport texture");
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
        let out = ctx
            .viewport_texture(image.width(), image.height())
            .expect("a viewport texture");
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
    let out = ctx
        .viewport_texture(image.width(), image.height())
        .expect("a viewport texture");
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

/// A viewport texture read back whole, as the halves it holds.
fn read_viewport(ctx: &Context, texture: &wgpu::Texture) -> WorkingImage {
    let (w, h) = (texture.width() as usize, texture.height() as usize);
    let mut data = vec![0f32; w * h * 3];
    let band = 256usize;
    for y0 in (0..h).step_by(band) {
        let rows = band.min(h - y0);
        let bytes = ctx
            .read_viewport_rows(texture, y0 as u32, rows as u32)
            .expect("reading back");
        data[y0 * w * 3..(y0 + rows) * w * 3]
            .par_chunks_mut(3)
            .zip(bytes.par_chunks(8))
            .for_each(|(o, b)| {
                for c in 0..3 {
                    o[c] = half::f16::from_le_bytes([b[2 * c], b[2 * c + 1]]).to_f32();
                }
            });
    }
    WorkingImage {
        width: w,
        height: h,
        data,
    }
}

/// A picture as a viewport texture, its alpha zero.
fn half_texture(ctx: &Context, image: &WorkingImage) -> wgpu::Texture {
    let (w, h) = (image.width as u32, image.height as u32);
    let texture = ctx.viewport_texture(w, h).expect("a viewport texture");
    let halves: Vec<u16> = image
        .data
        .par_chunks(3)
        .flat_map_iter(|p| {
            [p[0], p[1], p[2], 0.0]
                .into_iter()
                .map(|v| half::f16::from_f32(v).to_bits())
        })
        .collect();
    ctx.queue().write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&halves),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 8),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    texture
}

/// The source pixels a target pixel covers along one side of a view,
/// each with the share of it inside the pixel: `across` target pixels
/// at `zoom` over `side` source pixels, the picture's middle in the
/// view's.
fn covered(across: usize, side: usize, zoom: f32) -> Vec<Vec<(usize, f64)>> {
    (0..across)
        .map(|p| {
            let from = (p as f64 - across as f64 / 2.0) / f64::from(zoom) + side as f64 / 2.0;
            let to = from + 1.0 / f64::from(zoom);
            let (from, to) = (from.max(0.0), to.min(side as f64));
            let mut out = Vec::new();
            let mut i = from.floor() as usize;
            while (i as f64) < to {
                let share = to.min(i as f64 + 1.0) - from.max(i as f64);
                if share > 0.0 {
                    out.push((i, share));
                }
                i += 1;
            }
            out
        })
        .collect()
}

/// The picture as a `tw` by `th` view at `zoom` would show it were
/// each pixel the exact mean of the source it covers: the picture
/// resized by a box, as an export scaled down, laid where the view
/// lays it. Nothing where the view shows the canvas.
fn view_box(image: &WorkingImage, (tw, th): (usize, usize), zoom: f32) -> WorkingImage {
    let cols = covered(tw, image.width, zoom);
    let rows = covered(th, image.height, zoom);
    let mut data = vec![0f32; tw * th * 3];
    data.par_chunks_mut(tw * 3)
        .enumerate()
        .for_each(|(y, out)| {
            for (x, col) in cols.iter().enumerate() {
                let (mut sum, mut weight) = ([0f64; 3], 0f64);
                for &(sy, wy) in &rows[y] {
                    for &(sx, wx) in col {
                        let p = &image.data[(sy * image.width + sx) * 3..][..3];
                        for c in 0..3 {
                            sum[c] += f64::from(p[c]) * wx * wy;
                        }
                        weight += wx * wy;
                    }
                }
                if weight > 0.0 {
                    for c in 0..3 {
                        out[x * 3 + c] = (sum[c] / weight) as f32;
                    }
                }
            }
        });
    WorkingImage {
        width: tw,
        height: th,
        data,
    }
}

/// The view below 1:1 from the picture's reduced levels
/// (`greycard_gpu::levels`, the viewport's `GREYCARD_VIEW_MIPS`): what
/// the levels cost to make and to hold, what a frame at fit costs with
/// and without them, and how far the fit view is from the view as it
/// is and from the picture resized by a box, with the sharpen and
/// without it, and with the sharpen put on from its delta.
///
/// The pictures are the viewport's own draws, read back in its eight
/// bits and counted by [`apart`] in those levels.
fn mips(ctx: &Context, path: &Path) {
    use greycard_gpu::levels::{self, Levels};
    use greycard_viewport::render::{LevelsMode, Renderer, View};
    use std::sync::Arc;

    let wait = || {
        let _ = ctx.device().poll(wgpu::PollType::wait_indefinitely());
    };
    let opened = open(ctx, path, false);
    let (w, h) = (opened.image.width, opened.image.height);
    println!("picture {w} x {h}, {:.1} MP", (w * h) as f64 / 1e6);
    let image = ctx.upload(&opened.image).expect("uploading");
    // The picture as the viewport holds it, sharpened and not, and
    // the sharpen's delta in stops.
    let sharp = ctx
        .viewport_texture(w as u32, h as u32)
        .expect("a viewport texture");
    let base = ctx
        .viewport_texture(w as u32, h as u32)
        .expect("a viewport texture");
    let options = sharpen_options(20);
    let (radius, clip) = (opened.radius, opened.clip_level);
    let (_, delta) = ctx
        .sharpen_with_delta(&image, None, &options, radius, clip, &sharp, true)
        .expect("sharpening");
    ctx.sharpen_with_delta(&image, None, &options, radius, clip, &base, false)
        .expect("the picture as it was");
    drop(image);
    drop(opened);
    ctx.release();
    wait();

    println!("-- the levels: made on the device, a two by two mean a level");
    let passes = Levels::new(ctx.device());
    let n = levels::count(w as u32, h as u32);
    let mut sizes = Vec::new();
    let (mut lw, mut lh) = (w, h);
    for _ in 0..n {
        (lw, lh) = (lw / 2, lh / 2);
        sizes.push(format!("{lw}x{lh}"));
    }
    println!("   {n} levels: {}", sizes.join(", "));
    // Once before the clock, for the pipelines' first use.
    drop(passes.make(ctx.device(), ctx.queue(), &sharp));
    wait();
    let before = footprint();
    let (made, _) = timed("the picture's levels (Rgba16Float)", 3, || {
        let made = passes.make(ctx.device(), ctx.queue(), &sharp);
        wait();
        made
    });
    wait();
    println!(
        "   {:.1} MiB by their sizes, the picture's own texture {:.1} MiB; footprint +{:.1} MiB",
        levels::bytes(w as u32, h as u32, 8) as f64 / (1 << 20) as f64,
        (w * h * 8) as f64 / (1 << 20) as f64,
        footprint().saturating_sub(before) as f64 / (1 << 20) as f64
    );
    drop(made);
    // The delta's plane as the viewport holds it.
    let delta_halves = greycard_render::detail::sharpen_delta(&delta);
    drop(delta);
    let plane = ctx.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("sharpen delta"),
        size: wgpu::Extent3d {
            width: w as u32,
            height: h as u32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    ctx.queue().write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &plane,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&delta_halves),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w as u32 * 2),
            rows_per_image: Some(h as u32),
        },
        wgpu::Extent3d {
            width: w as u32,
            height: h as u32,
            depth_or_array_layers: 1,
        },
    );
    drop(passes.make(ctx.device(), ctx.queue(), &plane));
    wait();
    timed("the delta's levels (R16Float)", 3, || {
        let made = passes.make(ctx.device(), ctx.queue(), &plane);
        wait();
        made
    });
    println!(
        "   {:.1} MiB by their sizes, the delta's own texture {:.1} MiB",
        levels::bytes(w as u32, h as u32, 2) as f64 / (1 << 20) as f64,
        (w * h * 2) as f64 / (1 << 20) as f64
    );
    drop(plane);
    wait();

    // The viewport itself, the editor's default look on it.
    let edit = greycard_edit::Edit::default();
    let look = View::with_look(&edit);
    let mut renderer = Renderer::new(ctx.device(), ctx.queue());
    // The sharpen from its delta: a mask over everything at a Sharpen
    // of one, over the picture never sharpened.
    let mut with_delta = edit.clone();
    with_delta.adjustments.push(greycard_edit::Adjustment {
        mask: greycard_edit::Mask {
            components: vec![greycard_edit::mask::Component {
                shape: greycard_edit::mask::Shape::Luminance {
                    low: 0.0,
                    high: 1.0,
                    low_feather: 0.0,
                    high_feather: 0.0,
                },
                ..Default::default()
            }],
            invert: false,
            ..Default::default()
        },
        look: greycard_edit::Look {
            detail: greycard_edit::Detail {
                sharpen: 1.0,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    });
    let masked = View {
        locals: with_delta
            .adjustments
            .iter()
            .map(|a| greycard_render::finish::Local::of(a, h as f32 / w as f32, vec![None], None))
            .collect(),
        ..View::with_look(&with_delta)
    };
    let mut planes = greycard_render::detail::DetailPlanes::sharpen_only(w, h, clip, delta_halves);
    planes.meta.sharpened = false;
    let planes = Arc::new(planes);

    // A draw read back as a picture `apart` counts in the view's own
    // eight bits: each byte as the linear value `level` takes to it.
    let shown = |renderer: &mut Renderer, (tw, th): (usize, usize), view: &View| {
        let target = renderer.render(tw as u32, th as u32, view).0;
        let read = renderer.read_back(&target).expect("reading the view back");
        let data = read
            .as_raw()
            .chunks(4)
            .flat_map(|p| {
                [p[0], p[1], p[2]].map(|b| {
                    let e = f32::from(b) / 255.0;
                    let v = if e <= 0.040_45 {
                        e / 12.92
                    } else {
                        ((e + 0.055) / 1.055).powf(2.4)
                    };
                    v / 1.741
                })
            })
            .collect();
        WorkingImage {
            width: tw,
            height: th,
            data,
        }
    };
    let modes = [
        (4u32, 0.0f32),
        (3, 0.0),
        (2, 0.0),
        (2, -0.5),
        (1, 0.0),
        (1, -0.5),
    ]
    .map(|(taps, bias)| {
        let name = match (taps, bias) {
            (1, 0.0) => "1 tap".to_string(),
            (n, 0.0) => format!("{n} taps"),
            (1, _) => "1 tap, half a level finer".to_string(),
            (n, _) => format!("{n} taps, half a level finer"),
        };
        (name, LevelsMode { taps, bias })
    });
    let windows = [(1500usize, 950usize), (3456, 2234)];
    // The frames at fit, timed: each a view a hair along from the
    // last, so each is drawn, and waited for.
    const FRAMES: usize = 20;
    let frames = |renderer: &mut Renderer, name: &str, (tw, th): (usize, usize), view: &View| {
        // The levels, if any, are made by the first draw.
        renderer.render(tw as u32, th as u32, view);
        wait();
        let (_, least) = timed(&format!("{name}, {FRAMES} frames"), 3, || {
            for i in 0..FRAMES {
                let v = View {
                    center: (view.center.0 + 0.01 * (i + 1) as f32, view.center.1),
                    ..view.clone()
                };
                renderer.render(tw as u32, th as u32, &v);
                wait();
            }
        });
        println!("   {:.2} ms a frame", least * 1000.0 / FRAMES as f64);
    };

    let mut fits: Vec<Vec<WorkingImage>> = Vec::new();
    for (which, texture) in [("sharpened", &sharp), ("not sharpened", &base)] {
        // The picture resized by a box to each window, from the halves
        // the texture holds.
        let whole = read_viewport(ctx, texture);
        let boxes: Vec<WorkingImage> = windows
            .iter()
            .map(|&(tw, th)| {
                let zoom = (tw as f32 / w as f32).min(th as f32 / h as f32);
                view_box(&whole, (tw, th), zoom)
            })
            .collect();
        drop(whole);
        let mut kept = Vec::new();
        for (&(tw, th), boxed) in windows.iter().zip(&boxes) {
            let zoom = (tw as f32 / w as f32).min(th as f32 / h as f32);
            println!("-- the picture {which}, fit in {tw} x {th}: zoom {zoom:.4}");
            let fit = View {
                zoom,
                center: (w as f32 / 2.0, h as f32 / 2.0),
                plane: (w as f32, h as f32),
                frame_size: (w as f32, h as f32),
                ..look.clone()
            };
            // The picture's pixels well inside the view's picture.
            let (pw, ph) = (w as f32 * zoom, h as f32 * zoom);
            let x0 = ((tw as f32 - pw) / 2.0).ceil() as usize + 2;
            let y0 = ((th as f32 - ph) / 2.0).ceil() as usize + 2;
            let (cw, ch) = (pw.floor() as usize - 4, ph.floor() as usize - 4);
            let inside = |image: &WorkingImage| crop_image(image, x0, y0, cw, ch);
            // The box's picture through the same shader at 1:1.
            renderer.set_levels(None);
            renderer.set_detail(None);
            renderer.set_source(half_texture(ctx, boxed));
            let at_1 = View {
                zoom: 1.0,
                center: (tw as f32 / 2.0, th as f32 / 2.0),
                plane: (tw as f32, th as f32),
                frame_size: (tw as f32, th as f32),
                ..look.clone()
            };
            let boxed = inside(&shown(&mut renderer, (tw, th), &at_1));
            renderer.set_source(texture.clone());
            let today = inside(&shown(&mut renderer, (tw, th), &fit));
            apart("the view as it is, against the box", &today, &boxed);
            frames(&mut renderer, "the view as it is", (tw, th), &fit);
            for (name, mode) in &modes {
                let mode = *mode;
                renderer.set_levels(Some(mode));
                let leveled = inside(&shown(&mut renderer, (tw, th), &fit));
                let (taps, level) = mode.level(zoom, 1, 4);
                println!("   levels, {name}: {taps} a side of level {level:.2}");
                apart(
                    &format!("levels, {name}, against the view as it is"),
                    &leveled,
                    &today,
                );
                apart(
                    &format!("levels, {name}, against the box"),
                    &leveled,
                    &boxed,
                );
                frames(&mut renderer, &format!("levels, {name}"), (tw, th), &fit);
                if mode == LevelsMode::DEFAULT {
                    kept.push(leveled);
                }
            }
            println!(
                "   the viewport's levels hold {:.1} MiB",
                renderer.levels_bytes() as f64 / (1 << 20) as f64
            );
            kept.push(today);
            kept.push(boxed);
            if which == "not sharpened" {
                // The sharpen from its delta over this picture.
                let fit = View {
                    zoom,
                    center: fit.center,
                    plane: fit.plane,
                    frame_size: fit.frame_size,
                    ..masked.clone()
                };
                renderer.set_detail(Some(&planes));
                renderer.set_levels(None);
                kept.push(inside(&shown(&mut renderer, (tw, th), &fit)));
                frames(
                    &mut renderer,
                    "the view as it is, the delta on",
                    (tw, th),
                    &fit,
                );
                renderer.set_levels(Some(LevelsMode::DEFAULT));
                kept.push(inside(&shown(&mut renderer, (tw, th), &fit)));
                frames(
                    &mut renderer,
                    "levels, the delta on from its own",
                    (tw, th),
                    &fit,
                );
                println!(
                    "   the viewport's levels hold {:.1} MiB",
                    renderer.levels_bytes() as f64 / (1 << 20) as f64
                );
                // At 1:1, the middle: that the delta puts the sharpen on.
                let near = View {
                    zoom: 1.0,
                    ..fit.clone()
                };
                let from_delta = shown(&mut renderer, (tw, th), &near);
                renderer.set_detail(None);
                renderer.set_source(sharp.clone());
                let whole_view = View {
                    zoom: 1.0,
                    ..View {
                        center: fit.center,
                        plane: fit.plane,
                        frame_size: fit.frame_size,
                        ..look.clone()
                    }
                };
                let sharpened = shown(&mut renderer, (tw, th), &whole_view);
                renderer.set_source(texture.clone());
                let bare = shown(&mut renderer, (tw, th), &whole_view);
                apart(
                    "at 1:1, the delta on, against the sharpened",
                    &from_delta,
                    &sharpened,
                );
                apart(
                    "(at 1:1, not sharpened, against the sharpened)",
                    &bare,
                    &sharpened,
                );
            }
        }
        fits.push(kept);
    }
    // Each window's pictures: sharpened [levels, as it is, box], not
    // sharpened [levels, as it is, box, delta on as it is, delta on
    // from the levels].
    println!("-- the fit view with the sharpen and without, and the sharpen from its delta");
    for (i, (tw, th)) in windows.iter().enumerate() {
        let (s, b) = (&fits[0][i * 3..i * 3 + 3], &fits[1][i * 5..i * 5 + 5]);
        println!("   in {tw} x {th}");
        apart("not sharpened against sharpened, the box", &b[2], &s[2]);
        apart("not sharpened against sharpened, as it is", &b[1], &s[1]);
        apart("not sharpened against sharpened, levels", &b[0], &s[0]);
        apart(
            "the delta on, as it is, against sharpened as it is",
            &b[3],
            &s[1],
        );
        apart(
            "the delta on, levels, against sharpened levels",
            &b[4],
            &s[0],
        );
        apart(
            "the delta on, levels, against the sharpened box",
            &b[4],
            &s[2],
        );
        apart(
            "the delta on, as it is, against the sharpened box",
            &b[3],
            &s[2],
        );
    }
}

/// The demosaic a prepared frame runs, as the device's entry that
/// leaves its picture there takes it.
fn device_method(prepared: &Prepared, s: &DevelopSettings) -> DeviceDemosaic {
    use greycard_core::DemosaicMethod as M;
    let contrast = || dev::dual_contrast(s, prepared.noise.as_ref(), prepared.gains);
    match prepared.demosaic {
        M::Rcd => DeviceDemosaic::Rcd,
        M::Vng4 => DeviceDemosaic::Vng4,
        M::Amaze => DeviceDemosaic::Amaze,
        M::RcdVng4 => DeviceDemosaic::RcdDual(contrast()),
        M::AmazeVng4 => DeviceDemosaic::AmazeDual(contrast()),
        m => panic!("{} has no device version", m.name()),
    }
}

/// The probe's split of one run of a stage.
type Split = Vec<(&'static str, probe::Entry)>;

/// The least time each named stage took over the runs, in the order
/// first seen, with the probe's split of that run.
#[derive(Default)]
struct Stages(
    Vec<(String, f64, Split)>,
    /// Each stage's peak footprint, where they are asked for.
    Option<Vec<(String, u64)>>,
);

impl Stages {
    /// Stages whose peak footprint is sampled as they run.
    fn with_peaks() -> Self {
        Self(Vec::new(), Some(Vec::new()))
    }

    /// Run a stage, keep its time where it is the least so far.
    fn run<T>(&mut self, name: &str, f: impl FnOnce() -> T) -> T {
        if let Some(peaks) = &mut self.1 {
            let (out, peak) = peak_during(f);
            peaks.push((name.to_string(), peak));
            return out;
        }
        let _ = probe::take();
        let started = Instant::now();
        let out = f();
        let t = started.elapsed().as_secs_f64();
        let split = probe::take();
        match self.0.iter_mut().find(|(n, ..)| n == name) {
            Some(best) if best.1 <= t => {}
            Some(best) => (best.1, best.2) = (t, split),
            None => self.0.push((name.to_string(), t, split)),
        }
        out
    }

    fn of(&self, name: &str) -> f64 {
        self.0
            .iter()
            .find(|(n, ..)| n == name)
            .map_or(0.0, |(_, t, _)| *t)
    }

    fn print_peaks(&self) {
        for (name, peak) in self.1.iter().flatten() {
            println!("  {name:<46} peak {:5.2} GB", gb(*peak));
        }
    }

    fn print(&self) {
        for (name, t, split) in &self.0 {
            println!("  {name:<46} {t:7.3} s");
            for (kind, e) in split {
                println!(
                    "      {kind:<42} {:7.3} s  {:8.1} MiB  x{}",
                    e.seconds,
                    e.bytes as f64 / (1 << 20) as f64,
                    e.count
                );
            }
        }
    }
}

/// Let the device go of what it only waits to free, and the footprint
/// after.
fn settled(ctx: &Context) -> u64 {
    ctx.release();
    for _ in 0..2 {
        let _ = ctx.device().poll(wgpu::PollType::wait_indefinitely());
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    footprint()
}

/// The open with the picture kept on the device from the demosaic to
/// the sharpen, against the open as it is: each stage's least time of
/// three, the two sharpened pictures compared, and the peak footprint
/// of each. The automatic CA is left out of both, since it reads the
/// mosaic back and is the same work either way.
fn device(ctx: &Context, path: &Path) {
    const RUNS: usize = 3;
    let s = DevelopSettings {
        chromatic_aberration: None,
        ..settings()
    };
    assert!(
        s.profile.is_none(),
        "a camera profile's map is the host's: not moved onto the device"
    );
    let frame = greycard_core::decode::decode_path(path).expect("decoding");
    let mut prepared = dev::prepare_before_ca(&frame, &s, false).expect("preparing");
    prepared.ca_reference = None;
    drop(frame);
    let pattern = prepared.pattern.clone().expect("a mosaic");
    let (w, h) = (prepared.width, prepared.height);
    let to = IntoWorking {
        matrix: prepared.white_balance.matrix_f32(),
        orientation: prepared.orientation,
    };
    let method = device_method(&prepared, &s);
    let (radius, clip_level) = (prepared.sharpen_radius, prepared.clip_level());
    let before = footprint();
    println!(
        "{w} x {h} = {:.1} MP, demosaic {}, orientation {:?}, {:.0} MiB a picture; CA off both ways",
        (w * h) as f64 / 1e6,
        prepared.demosaic.name(),
        prepared.orientation,
        (w * h * 12) as f64 / (1 << 20) as f64
    );
    // The pipelines are built, and the first run's cost paid, before
    // anything is timed.
    drop(
        ctx.demosaic_into_working(&prepared.samples, w, h, &pattern, method, &to)
            .expect("the demosaic into the working space"),
    );
    drop(demosaic_on_device(ctx, &prepared, &s));

    // Today's: the demosaic read back, the move on the CPU, the upload.
    let today = |stages: &mut Stages| {
        let rgb = stages.run("demosaic on the device, read back", || {
            demosaic_on_device(ctx, &prepared, &s)
        });
        let light = prepared.clone_light_sized();
        let developed = stages.run("move into the working space, on the CPU", || {
            dev::finish(light, rgb, None, None, &s).expect("finishing")
        });
        let image = stages.run("upload", || {
            ctx.upload(&developed.image).expect("uploading")
        });
        (developed.image, image)
    };
    // On the device: the demosaic's bands straight into the picture.
    let kept = |stages: &mut Stages| {
        stages.run("demosaic into the working space, on the device", || {
            ctx.demosaic_into_working(&prepared.samples, w, h, &pattern, method, &to)
                .expect("the demosaic into the working space")
        })
    };
    let sharpened = |stages: &mut Stages, image: &greycard_gpu::Image| {
        let out = ctx
            .viewport_texture(image.width(), image.height())
            .expect("a viewport texture");
        stages.run("sharpen, 20 iterations", || {
            ctx.sharpen(image, None, &sharpen_options(20), radius, clip_level, &out)
                .expect("sharpening")
        })
    };

    let (mut a, mut b) = (Stages::default(), Stages::default());
    let (mut a_first, mut b_first, mut b_whole) = (f64::MAX, f64::MAX, f64::MAX);
    for _ in 0..RUNS {
        let started = Instant::now();
        let (base, image) = today(&mut a);
        sharpened(&mut a, &image);
        a_first = a_first.min(started.elapsed().as_secs_f64());
        drop((base, image));
        settled(ctx);

        let started = Instant::now();
        let image = kept(&mut b);
        sharpened(&mut b, &image);
        b_first = b_first.min(started.elapsed().as_secs_f64());
        // The host's copy of the base, read back once the first picture
        // is out.
        let base = b.run("read the base back, after the first picture", || {
            ctx.download(&image).expect("reading back")
        });
        b_whole = b_whole.min(started.elapsed().as_secs_f64());
        drop((base, image));
        settled(ctx);
    }
    println!("-- as it is: least of {RUNS} a stage");
    a.print();
    println!("-- kept on the device: least of {RUNS} a stage");
    b.print();
    let back = b.of("read the base back, after the first picture");
    println!("-- from the prepared mosaic, least of {RUNS} whole runs");
    println!("  as it is, to the first picture               {a_first:7.3} s");
    println!(
        "  on the device, to the first picture          {b_first:7.3} s   ({:+.3} s)",
        b_first - a_first
    );
    println!(
        "  on the device, and the base read back        {b_whole:7.3} s   ({:+.3} s; the read back {back:.3} s)",
        b_whole - a_first
    );

    // The peak footprint of each stage, each way from the same resting
    // state.
    let rest = settled(ctx);
    println!(
        "-- footprint: {:.2} GB with the prepared mosaic before the device ran, {:.2} GB at rest after",
        gb(before),
        gb(rest)
    );
    let mut peaks = Stages::with_peaks();
    let (base, image) = today(&mut peaks);
    sharpened(&mut peaks, &image);
    drop((base, image));
    println!("-- as it is");
    peaks.print_peaks();
    settled(ctx);
    let mut peaks = Stages::with_peaks();
    let image = kept(&mut peaks);
    sharpened(&mut peaks, &image);
    let base = peaks.run("read the base back, after the first picture", || {
        ctx.download(&image).expect("reading back")
    });
    drop((base, image));
    println!("-- kept on the device");
    peaks.print_peaks();
    settled(ctx);
    let mut none = Stages::default();

    // The pictures both ways: the base, then the sharpened one in full
    // floats.
    println!("-- the pictures both ways, in 8-bit levels");
    let sharp = |image: &greycard_gpu::Image| {
        let (rgb, stats, _) = ctx
            .sharpen_to_image(
                image,
                None,
                &sharpen_options(20),
                radius,
                clip_level,
                true,
                false,
            )
            .expect("sharpening");
        let picture = ctx.download(&rgb.expect("applied")).expect("reading back");
        (picture, stats)
    };
    let (base_a, image_a) = today(&mut none);
    let (sharp_a, stats_a) = sharp(&image_a);
    drop(image_a);
    settled(ctx);
    let image_b = kept(&mut none);
    let base_b = ctx.download(&image_b).expect("reading back");
    apart("the base, on the device against as it is", &base_b, &base_a);
    let most = |x: &WorkingImage, y: &WorkingImage| {
        x.data
            .par_iter()
            .zip(&y.data)
            .map(|(p, q)| (p - q).abs())
            .reduce(|| 0.0, f32::max)
    };
    let differing = base_a
        .data
        .par_iter()
        .zip(&base_b.data)
        .filter(|(p, q)| p.to_bits() != q.to_bits())
        .count();
    println!(
        "   the base: at most {:e} apart in linear floats; {:.3} % of samples not the same bits",
        most(&base_a, &base_b),
        differing as f64 * 100.0 / base_a.data.len() as f64
    );
    drop((base_a, base_b));
    let (sharp_b, stats_b) = sharp(&image_b);
    apart(
        "sharpened, on the device against as it is",
        &sharp_b,
        &sharp_a,
    );
    println!(
        "   sharpened: at most {:e} apart in linear floats; radius {} and {}, threshold {} and {}",
        most(&sharp_a, &sharp_b),
        stats_a.radius,
        stats_b.radius,
        stats_a.threshold,
        stats_b.threshold
    );
}

/// How many samples of two pictures differ in their bits, and the
/// most they differ by.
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

/// The CPU reference's demosaic of a prepared frame.
fn cpu_demosaic(prepared: &Prepared, s: &DevelopSettings) -> Vec<f32> {
    use greycard_core::DemosaicMethod as M;
    use greycard_core::develop::{amaze, dual, rcd, vng4};
    let pattern = prepared.pattern.as_ref().expect("a mosaic");
    let (samples, w, h) = (&prepared.samples, prepared.width, prepared.height);
    let contrast = dev::dual_contrast(s, prepared.noise.as_ref(), prepared.gains);
    match prepared.demosaic {
        M::Rcd => rcd::demosaic_rcd(samples, w, h, pattern),
        M::Vng4 => vng4::demosaic_vng4(samples, w, h, pattern),
        M::Amaze => amaze::demosaic_amaze(samples, w, h, pattern),
        M::RcdVng4 => {
            dual::demosaic_dual(samples, w, h, pattern, M::Rcd, contrast).map(|(rgb, _)| rgb)
        }
        M::AmazeVng4 => {
            dual::demosaic_dual(samples, w, h, pattern, M::Amaze, contrast).map(|(rgb, _)| rgb)
        }
        m => panic!("{} has no device version", m.name()),
    }
    .expect("the reference's demosaic")
}

/// Each demosaic on the device over the whole mosaic, read back: its
/// time with the kernels as first written (`first`), as the first pass
/// over their speed left them (`one`) and as they are (`now`), a run of
/// each in turn `GREYCARD_RUNS` times over (5), and how far the
/// picture now is from each of the others. With the probe on, the
/// split of each, the least of its runs for each part; with `GREYCARD_ONLY`, the one method
/// of that name; with `GREYCARD_SKIP_FIRST`, the last two alone.
fn demosaics(ctx: &Context, path: &Path) {
    use greycard_core::DemosaicMethod as M;
    use greycard_gpu::DemosaicKernels as K;
    let s = settings();
    let runs: usize = std::env::var("GREYCARD_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5);
    let only = std::env::var("GREYCARD_ONLY").ok();
    let levels: &[(K, &str)] = if std::env::var_os("GREYCARD_SKIP_FIRST").is_some() {
        &[(K::PassOne, "one"), (K::Now, "now")]
    } else {
        &[(K::First, "first"), (K::PassOne, "one"), (K::Now, "now")]
    };
    let frame = greycard_core::decode::decode_path(path).expect("decoding");
    let mut prepared = dev::prepare_before_ca(&frame, &s, false).expect("preparing");
    prepared.ca_reference = None;
    println!(
        "{} x {}, {runs} runs of each in turn; seconds, least (median)",
        prepared.width, prepared.height
    );
    for method in [M::Rcd, M::Vng4, M::Amaze, M::RcdVng4, M::AmazeVng4] {
        if only.as_deref().is_some_and(|o| o != method.name()) {
            continue;
        }
        prepared.demosaic = method;
        let _ = probe::take();
        let mut times = vec![Vec::new(); levels.len()];
        let mut splits: Vec<Split> = vec![Default::default(); levels.len()];
        let mut pictures = vec![Vec::new(); levels.len()];
        let mut peaks = vec![0u64; levels.len()];
        for _ in 0..runs {
            for (k, (level, _)) in levels.iter().enumerate() {
                ctx.use_demosaic_kernels(*level);
                pictures[k] = Vec::new();
                let ((picture, seconds), peak) = peak_during(|| {
                    let started = Instant::now();
                    let picture = demosaic_on_device(ctx, &prepared, &s);
                    (picture, started.elapsed().as_secs_f64())
                });
                times[k].push(seconds);
                pictures[k] = picture;
                peaks[k] = peaks[k].max(peak);
                for (kind, e) in probe::take() {
                    match splits[k].iter_mut().find(|(name, _)| *name == kind) {
                        Some((_, least)) => least.seconds = least.seconds.min(e.seconds),
                        None => splits[k].push((kind, e)),
                    }
                }
            }
        }
        ctx.use_demosaic_kernels(K::Now);
        for t in &mut times {
            t.sort_by(f64::total_cmp);
        }
        let now = levels.len() - 1;
        print!("{:<11}", method.name());
        for (k, (_, name)) in levels.iter().enumerate() {
            print!(" {name} {:6.3} ({:6.3})", times[k][0], times[k][runs / 2]);
        }
        println!("  sum {:016x}", checksum(&pictures[now]));
        for (k, (_, name)) in levels.iter().enumerate().take(now) {
            println!(
                "    against {name:<5} x{:4.2}  {}",
                times[k][0] / times[now][0],
                bits_apart(&pictures[k], &pictures[now])
            );
        }
        print!("    peak footprint, GB:");
        for (k, (_, name)) in levels.iter().enumerate() {
            print!(" {name} {:.2}", gb(peaks[k]));
        }
        println!();
        if std::env::var_os("GREYCARD_CPU").is_some() {
            let cpu = cpu_demosaic(&prepared, &s);
            for ((_, name), picture) in levels.iter().zip(&pictures) {
                println!(
                    "    {name:<7} against the CPU: {}; {}",
                    bits_apart(&cpu, picture),
                    from_reference(&cpu, picture)
                );
            }
        }
        for ((_, name), split) in levels.iter().zip(&splits) {
            for (kind, e) in split {
                println!("    {name:<7} {kind:<36} {:7.3} s", e.seconds);
            }
        }
    }
}

/// Each demosaic into the working space on the device, nothing read
/// back until it is done: its time with the kernels as the first pass
/// over their speed left them (`one`) and as they are (`now`), a run
/// of each in turn `GREYCARD_RUNS` times over (5), and how far apart
/// the two pictures are, read back after the timing.
fn demosaics_kept(ctx: &Context, path: &Path) {
    use greycard_core::DemosaicMethod as M;
    use greycard_gpu::DemosaicKernels as K;
    let s = DevelopSettings {
        chromatic_aberration: None,
        ..settings()
    };
    let runs: usize = std::env::var("GREYCARD_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5);
    let only = std::env::var("GREYCARD_ONLY").ok();
    let frame = greycard_core::decode::decode_path(path).expect("decoding");
    let mut prepared = dev::prepare_before_ca(&frame, &s, false).expect("preparing");
    prepared.ca_reference = None;
    drop(frame);
    let pattern = prepared.pattern.clone().expect("a mosaic");
    let (w, h) = (prepared.width, prepared.height);
    let to = IntoWorking {
        matrix: prepared.white_balance.matrix_f32(),
        orientation: prepared.orientation,
    };
    println!("{w} x {h}, {runs} runs of each in turn; seconds, least (median)");
    let levels = [(K::PassOne, "one"), (K::Now, "now")];
    for method in [M::Rcd, M::Vng4, M::Amaze, M::RcdVng4, M::AmazeVng4] {
        if only.as_deref().is_some_and(|o| o != method.name()) {
            continue;
        }
        prepared.demosaic = method;
        let device = device_method(&prepared, &s);
        let mut times = [Vec::new(), Vec::new()];
        let mut peaks = [0u64; 2];
        let mut pictures = [Vec::new(), Vec::new()];
        for run in 0..=runs {
            for (k, (level, _)) in levels.iter().enumerate() {
                ctx.use_demosaic_kernels(*level);
                let ((image, seconds), peak) = peak_during(|| {
                    let started = Instant::now();
                    let image = ctx
                        .demosaic_into_working(&prepared.samples, w, h, &pattern, device, &to)
                        .expect("the demosaic into the working space");
                    (image, started.elapsed().as_secs_f64())
                });
                // The first run of each builds its pipelines.
                if run > 0 {
                    times[k].push(seconds);
                    peaks[k] = peaks[k].max(peak);
                }
                if run == runs {
                    pictures[k] = ctx.download(&image).expect("reading back").data;
                }
                drop(image);
                settled(ctx);
            }
        }
        ctx.use_demosaic_kernels(K::Now);
        for t in &mut times {
            t.sort_by(f64::total_cmp);
        }
        println!(
            "{:<11} one {:6.3} ({:6.3}) now {:6.3} ({:6.3})  x{:4.2}  {}; peak footprint, GB: one {:.2} now {:.2}",
            method.name(),
            times[0][0],
            times[0][runs / 2],
            times[1][0],
            times[1][runs / 2],
            times[0][0] / times[1][0],
            bits_apart(&pictures[0], &pictures[1]),
            gb(peaks[0]),
            gb(peaks[1]),
        );
    }
}

/// A sum of a picture's bits (FNV-1a), to tell one build's picture
/// from another's.
fn checksum(picture: &[f32]) -> u64 {
    picture.iter().fold(0xcbf2_9ce4_8422_2325, |h, v| {
        (h ^ u64::from(v.to_bits())).wrapping_mul(0x0100_0000_01b3)
    })
}

/// How far a picture is from the reference's: the samples over a
/// ten-thousandth apart (what the tests hold the two to) and the most.
fn from_reference(cpu: &[f32], picture: &[f32]) -> String {
    let (over, largest) = cpu
        .par_iter()
        .zip(picture)
        .map(|(a, b)| (a - b).abs())
        .map(|d| (usize::from(d > 1e-4), d))
        .reduce(|| (0, 0.0), |a, b| (a.0 + b.0, a.1.max(b.1)));
    format!("{over} samples over 1e-4 apart, the most {largest:e}")
}

/// The sharpen on the device with its iterations as they were
/// (`before`) and as they are (`after`), a run of each in turn
/// `GREYCARD_RUNS` times over (5), each on a picture just sent up, as
/// an open's is: over the whole picture at the radius measured and at
/// one for every width of kernel, over the part a 1:1 view shows, and
/// with a threshold nothing passes, which leaves the whole-picture
/// passes alone.
/// Then how far apart the two pictures are in full floats, whether
/// their stats (the threshold among them) are the same, each one's
/// highest footprint, its submissions, and a checksum of its picture
/// to set beside another build's. With the probe on, the split of each over its
/// runs; with `GREYCARD_CPU`, each against the reference; with
/// `GREYCARD_WHOLE`, the iterations unpaced, all in one submission.
fn sharpens(ctx: &Context, path: &Path) {
    use greycard_core::develop::sharpen::{Part, sharpen_with_mask};
    let runs: usize = std::env::var("GREYCARD_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5);
    let only = std::env::var("GREYCARD_CASE").ok();
    // Every iteration in one submission, to see what the pacing costs.
    if std::env::var_os("GREYCARD_WHOLE").is_some() {
        ctx.set_sharpen_batching(greycard_gpu::Batching::Whole);
    }
    let opened = open(ctx, path, false);
    let (w, h) = (opened.image.width, opened.image.height);
    println!(
        "{w} x {h}, radius measured {:?}, {runs} runs of each in turn; seconds, least (median)",
        opened.radius
    );
    let whole = SharpenOptions::default();
    let fixed = |radius| SharpenOptions {
        radius: Radius::Fixed(radius),
        ..whole
    };
    let view = Part {
        x0: w / 2 - 1280.min(w / 2),
        y0: h / 2 - 720.min(h / 2),
        x1: (w / 2 + 1280).min(w),
        y1: (h / 2 + 720).min(h),
    };
    let cases = [
        ("measured", whole),
        ("radius 0.5", fixed(0.5)),
        ("radius 1.0", fixed(1.0)),
        ("radius 1.3", fixed(1.3)),
        ("radius 2.0", fixed(2.0)),
        (
            "a 1:1 view",
            SharpenOptions {
                part: Some(view),
                ..whole
            },
        ),
        (
            "nothing blended",
            SharpenOptions {
                contrast: Threshold::Fixed(1.0e6),
                ..whole
            },
        ),
        (
            "8 iterations",
            SharpenOptions {
                iterations: 8,
                ..whole
            },
        ),
    ];
    for (name, options) in cases {
        if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) {
            continue;
        }
        let _ = probe::take();
        let mut times = [Vec::new(), Vec::new()];
        let mut splits: [Split; 2] = Default::default();
        let mut peaks = [0u64; 2];
        let mut submits = [0u32; 2];
        for _ in 0..runs {
            for (k, unoptimized) in [true, false].into_iter().enumerate() {
                ctx.use_unoptimized_sharpen_kernels(unoptimized);
                let image = ctx.upload(&opened.image).expect("uploading");
                let out = ctx
                    .viewport_texture(image.width(), image.height())
                    .expect("a viewport texture");
                let _ = ctx.device().poll(wgpu::PollType::wait_indefinitely());
                let _ = probe::take();
                let started = Instant::now();
                let (_, peak) = peak_during(|| {
                    ctx.sharpen(
                        &image,
                        None,
                        &options,
                        opened.radius,
                        opened.clip_level,
                        &out,
                    )
                    .expect("sharpening");
                    let _ = ctx.device().poll(wgpu::PollType::wait_indefinitely());
                });
                times[k].push(started.elapsed().as_secs_f64());
                peaks[k] = peaks[k].max(peak);
                submits[k] = ctx.sharpen_submissions();
                for (kind, e) in probe::take() {
                    match splits[k].iter_mut().find(|(name, _)| *name == kind) {
                        Some((_, sum)) => sum.seconds += e.seconds,
                        None => splits[k].push((kind, e)),
                    }
                }
            }
        }
        for t in &mut times {
            t.sort_by(f64::total_cmp);
        }
        // The pictures in full floats, a run of each not timed.
        let image = ctx.upload(&opened.image).expect("uploading");
        let mut pictures = Vec::new();
        for unoptimized in [true, false] {
            ctx.use_unoptimized_sharpen_kernels(unoptimized);
            let (rgb, stats, _) = ctx
                .sharpen_to_image(
                    &image,
                    None,
                    &options,
                    opened.radius,
                    opened.clip_level,
                    true,
                    false,
                )
                .expect("sharpening");
            let picture = ctx.download(&rgb.expect("applied")).expect("reading back");
            pictures.push((picture, stats));
        }
        ctx.use_unoptimized_sharpen_kernels(false);
        drop(image);
        println!(
            "{name:<15} before {:6.3} ({:6.3})  after {:6.3} ({:6.3})  x{:4.2}  {}; stats {}",
            times[0][0],
            times[0][runs / 2],
            times[1][0],
            times[1][runs / 2],
            times[0][0] / times[1][0],
            bits_apart(&pictures[0].0.data, &pictures[1].0.data),
            if pictures[0].1 == pictures[1].1 {
                "equal"
            } else {
                "NOT equal"
            }
        );
        println!(
            "    radius {:.3}, threshold {:.4}, blend mean {:.4}; peak footprint before {:.2} GB, after {:.2} GB; submissions {} and {}; checksums {:016x} and {:016x}",
            pictures[1].1.radius,
            pictures[1].1.threshold,
            pictures[1].1.blend_mean,
            gb(peaks[0]),
            gb(peaks[1]),
            submits[0],
            submits[1],
            checksum(&pictures[0].0.data),
            checksum(&pictures[1].0.data)
        );
        if std::env::var_os("GREYCARD_CPU").is_some() {
            let mut cpu = opened.image.clone();
            let (stats, _) =
                sharpen_with_mask(&mut cpu, None, &options, opened.radius, opened.clip_level);
            for (name, (picture, theirs)) in ["before", "after"].iter().zip(&pictures) {
                println!(
                    "    {name:<7} against the CPU: {}; threshold {}",
                    from_reference(&cpu.data, &picture.data),
                    if stats.threshold == theirs.threshold {
                        "equal"
                    } else {
                        "NOT equal"
                    }
                );
            }
        }
        for (name, split) in ["before", "after"].iter().zip(&splits) {
            for (kind, e) in split {
                println!("    {name:<7} {kind:<36} {:7.3} s", e.seconds);
            }
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(path), Some(which)) = (args.next(), args.next()) else {
        eprintln!(
            "usage: raw_speed <frame> baseline|transfer|placeholder|sharpen|region|reduced|cache|flat|settle|balance|prepare|view|mips|device|demosaics|demosaics-kept|sharpens"
        );
        std::process::exit(2);
    };
    let path = Path::new(&path);
    let ctx = Context::own().expect("a device");
    // The demosaic's kernels as they were before they were made
    // faster, for every experiment but `demosaics`, which runs both.
    // `GREYCARD_KERNELS=one`: as the first pass over their speed left
    // them.
    ctx.use_unoptimized_demosaic_kernels(std::env::var_os("GREYCARD_UNOPTIMIZED").is_some());
    if std::env::var("GREYCARD_KERNELS").as_deref() == Ok("one") {
        ctx.use_demosaic_kernels(greycard_gpu::DemosaicKernels::PassOne);
    }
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
        "demosaics" => demosaics(&ctx, path),
        "demosaics-kept" => demosaics_kept(&ctx, path),
        "sharpens" => sharpens(&ctx, path),
        "balance" => balance(&ctx, path),
        "mips" => mips(&ctx, path),
        "device" => device(&ctx, path),
        other => panic!("no experiment named {other}"),
    }
}
