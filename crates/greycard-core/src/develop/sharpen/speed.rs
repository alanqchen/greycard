//! How few iterations a quickened capture sharpen needs to land on the
//! twenty of Richardson–Lucy as it ships: a measurement, not a test,
//! ignored unless asked for.
//!
//! ```text
//! GREYCARD_RAWS=a.NEF,b.3FR GREYCARD_CROP_MP=4 \
//!     cargo test --release -p greycard-core --lib -- --ignored --nocapture quickened_against_twenty
//! ```
//!
//! Each frame is decoded and taken through `prepare`, the demosaic and
//! the camera matrix, as `timing.rs` takes it: the sharpen's input. A
//! centered crop of `GREYCARD_CROP_MP` megapixels (4; 0 for the whole
//! frame) is sharpened at the default options, which is the reference,
//! and then by each of `GREYCARD_VARIANTS` at each of `GREYCARD_KS`
//! iterations, always in the 128-pixel tile of a whole frame. The
//! luminance, the threshold and the blend mask are computed once and
//! shared, so only the deconvolution differs.
//!
//! Differences are in 8-bit sRGB levels of the three channels, the
//! picture brought to a mid grey at its median luminance as
//! `held_apart` brings it: PSNR, the 99.9th percentile and the largest,
//! over the whole crop and over four parts of it: where the blend is
//! 0.01 to 0.5 (texture near the threshold, where noise is what is
//! sharpened), where it is 0.5 and up, the strong edges among those (a
//! step of 20 levels to a neighbor before the sharpen), and within six
//! pixels of a clipped one. Beside them: luminances that came out not
//! finite or not positive, how many fell under half or rose over twice
//! where they started (halos), and the most a luminance near a clip
//! rose over the reference's.
//!
//! A variant is `plain`, `const:BETA`, `nesterov:CAP`, `biggs`,
//! `listed:B1/B2/...` (a `beta` for each iteration after the first),
//! `wb:ALPHA:BETA:HALF` (`:dense` for the two-dimensional kernel), or
//! two joined by `+`. `GREYCARD_RUNS` (3; 0 to skip) times twenty
//! iterations of each with the early stop off, the least of the runs
//! beside the load. `GREYCARD_TILES=1` also sharpens each variant at
//! its best count in 64-pixel tiles and says how far that lands from
//! the 128-pixel answer. `GREYCARD_STOP_EARLY=0` turns the early stop
//! off in the sweep, the reference's too.

use super::*;
use crate::develop::{CLIP_FRACTION, DevelopSettings, apply_matrix, demosaic_prepared, prepare};
use std::time::Instant;

pub(super) fn load() -> String {
    std::process::Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| "?".into())
}

fn variant(name: &str) -> Acceleration {
    let mut accel = Acceleration::default();
    for part in name.split('+') {
        let fields: Vec<&str> = part.split(':').collect();
        let number = |i: usize| -> f32 { fields[i].parse().expect("a number") };
        match fields[0] {
            "plain" => {}
            "const" => accel.momentum = Momentum::Constant(number(1)),
            "nesterov" => accel.momentum = Momentum::Nesterov { cap: number(1) },
            "biggs" => accel.momentum = Momentum::BiggsAndrews,
            "listed" => {
                let betas: Vec<f32> = fields[1]
                    .split('/')
                    .map(|b| b.parse().expect("a beta"))
                    .collect();
                accel.momentum = Momentum::Listed(betas.leak());
            }
            "wb" => {
                accel.backprojector = Backprojector::WienerButterworth(WienerButterworth {
                    alpha: number(1),
                    beta: number(2),
                    half: fields[3].parse().expect("taps"),
                    separable: fields.get(4) != Some(&"dense"),
                    ..Default::default()
                });
            }
            other => panic!("no variant {other}"),
        }
    }
    accel
}

pub(super) fn encode(v: f32, gain: f32) -> f32 {
    let v = (v * gain).clamp(0.0, 1.0);
    let e = if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    e * 255.0
}

/// Differences in levels, counted in hundredths of one.
#[derive(Clone)]
pub(super) struct Apart {
    bins: Vec<u64>,
    pub(super) n: u64,
    sum: f64,
    squares: f64,
    pub(super) max: f32,
}

impl Apart {
    fn new() -> Self {
        Self {
            bins: vec![0; 25_601],
            n: 0,
            sum: 0.0,
            squares: 0.0,
            max: 0.0,
        }
    }
    fn add(&mut self, d: f32) {
        self.bins[(d * 100.0) as usize] += 1;
        self.n += 1;
        self.sum += f64::from(d);
        self.squares += f64::from(d) * f64::from(d);
        self.max = self.max.max(d);
    }
    fn merge(mut self, other: &Self) -> Self {
        for (a, b) in self.bins.iter_mut().zip(&other.bins) {
            *a += b;
        }
        self.n += other.n;
        self.sum += other.sum;
        self.squares += other.squares;
        self.max = self.max.max(other.max);
        self
    }
    /// The level at or under which `p` of the differences fall, to a
    /// hundredth of a level, rounded up.
    pub(super) fn percentile(&self, p: f64) -> f32 {
        let want = (self.n as f64 * p).ceil() as u64;
        let mut seen = 0;
        for (i, &c) in self.bins.iter().enumerate() {
            seen += c;
            if seen >= want {
                return (i + 1) as f32 / 100.0;
            }
        }
        self.max
    }
    pub(super) fn mean(&self) -> f64 {
        self.sum / self.n.max(1) as f64
    }
    /// The share of the differences that are `level` or more.
    pub(super) fn share_from(&self, level: f32) -> f64 {
        let from = (level * 100.0) as usize;
        self.bins[from..].iter().sum::<u64>() as f64 / self.n.max(1) as f64
    }
    fn psnr(&self) -> f64 {
        let mse = self.squares / self.n.max(1) as f64;
        if mse == 0.0 {
            f64::INFINITY
        } else {
            10.0 * (255.0 * 255.0 / mse).log10()
        }
    }
}

const LOW: u8 = 1;
pub(super) const HIGH: u8 = 2;
pub(super) const EDGE: u8 = 4;
const NEAR_CLIP: u8 = 8;
const PARTS: [u8; 4] = [LOW, HIGH, EDGE, NEAR_CLIP];

/// The whole crop's differences, then each part's.
pub(super) fn apart(
    reference: &[f32],
    image: &WorkingImage,
    gain: f32,
    parts: &[u8],
) -> Vec<Apart> {
    reference
        .par_chunks(3 * 4096)
        .zip(image.data.par_chunks(3 * 4096))
        .zip(parts.par_chunks(4096))
        .fold(
            || vec![Apart::new(); 5],
            |mut acc, ((r, v), part)| {
                for ((r, v), &part) in r.chunks(3).zip(v.chunks(3)).zip(part) {
                    for c in 0..3 {
                        let d = (encode(v[c], gain) - r[c]).abs();
                        let d = if d.is_finite() { d } else { 255.0 };
                        acc[0].add(d);
                        for (i, flag) in PARTS.iter().enumerate() {
                            if part & flag != 0 {
                                acc[i + 1].add(d);
                            }
                        }
                    }
                }
                acc
            },
        )
        .reduce(
            || vec![Apart::new(); 5],
            |a, b| a.into_iter().zip(&b).map(|(a, b)| a.merge(b)).collect(),
        )
}

pub(super) struct Crop {
    pub(super) name: String,
    pub(super) image: WorkingImage,
    pub(super) luminance: Vec<f32>,
    pub(super) blend: Vec<f32>,
    pub(super) sigma: f32,
    pub(super) gain: f32,
    pub(super) parts: Vec<u8>,
    /// The reference: its luminance, and its picture in levels.
    pub(super) sharpened: Vec<f32>,
    pub(super) levels: Vec<f32>,
}

impl Crop {
    pub(super) fn deconvolve(
        &self,
        options: &SharpenOptions,
        accel: &Acceleration,
        tile: usize,
    ) -> Vec<f32> {
        let (w, h) = (self.image.width, self.image.height);
        deconvolve_in_tiles(
            &self.luminance,
            &self.blend,
            w,
            h,
            &options.kernel(Some(self.sigma)),
            self.sigma,
            options,
            tile,
            accel,
        )
    }

    pub(super) fn picture(&self, sharpened: &[f32], options: &SharpenOptions) -> WorkingImage {
        let mut image = self.image.clone();
        scale(&mut image, &self.luminance, sharpened, options.pedestal());
        image
    }

    /// Luminances not finite or not positive; those under half and
    /// over twice their start; and the most one near a clip is over
    /// the reference's, as a ratio.
    pub(super) fn halos(&self, sharpened: &[f32]) -> (usize, usize, usize, f32) {
        let (mut bad, mut dark, mut bright, mut over) = (0, 0, 0, 0f32);
        for (i, &v) in sharpened.iter().enumerate() {
            let was = self.luminance[i];
            bad += usize::from(!(v.is_finite() && v > 0.0));
            dark += usize::from(v < 0.5 * was);
            bright += usize::from(v > 2.0 * was);
            if self.parts[i] & NEAR_CLIP != 0 {
                over = over.max(v / self.sharpened[i]);
            }
        }
        (bad, dark, bright, over)
    }
}

/// A frame as the sharpen gets it.
pub(super) struct Developed {
    name: String,
    whole: WorkingImage,
    clip: f32,
    radius: Option<f32>,
}

pub(super) fn developed(path: &str) -> Developed {
    let frame = crate::decode::decode_path(path).expect("the frame decodes");
    let settings = DevelopSettings::default();
    let prepared = prepare(&frame, &settings, true).expect("the frame prepares");
    let (fw, fh) = (prepared.width, prepared.height);
    let (camera, _, _) = demosaic_prepared(&prepared, &settings).expect("it demosaics");
    let mut whole = WorkingImage::from_data(fw, fh, camera).unwrap();
    apply_matrix(&mut whole.data, prepared.white_balance.matrix_f32());
    let name = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Developed {
        name,
        whole,
        clip: prepared.ceiling * CLIP_FRACTION,
        radius: prepared.sharpen_radius,
    }
}

fn crop_of(path: &str, megapixels: f64, options: &SharpenOptions) -> Crop {
    crop_at(&developed(path), megapixels, (0.5, 0.5), options)
}

/// A crop of `megapixels` of the frame (none of it for the whole
/// frame), its center at `center` of the frame's width and height as
/// near as the frame lets it be, with its reference.
pub(super) fn crop_at(
    developed: &Developed,
    megapixels: f64,
    center: (f64, f64),
    options: &SharpenOptions,
) -> Crop {
    let whole = &developed.whole;
    let (fw, fh) = (whole.width, whole.height);
    let clip = developed.clip;

    // A crop of whole tiles, the frame's shape.
    let share = if megapixels > 0.0 {
        (megapixels * 1e6 / (fw * fh) as f64).sqrt().min(1.0)
    } else {
        1.0
    };
    let (w, h) = if share < 1.0 {
        let fit = |n: usize| (((n as f64 * share) as usize) / TILE * TILE).max(TILE);
        (fit(fw), fit(fh))
    } else {
        (fw, fh)
    };
    let place =
        |n: usize, m: usize, c: f64| ((n as f64 * c) as usize).saturating_sub(m / 2).min(n - m);
    let (x0, y0) = (place(fw, w, center.0), place(fh, h, center.1));
    let mut image = WorkingImage::new(w, h);
    for y in 0..h {
        let from = ((y0 + y) * fw + x0) * 3;
        image.data[y * w * 3..(y + 1) * w * 3].copy_from_slice(&whole.data[from..from + w * 3]);
    }

    let plain = Acceleration::default();
    let d = deconvolved(&image, None, options, &plain, developed.radius, clip);
    let sigma = d.stats.radius;
    let name = if center == (0.5, 0.5) {
        developed.name.clone()
    } else {
        format!("{}@{:.2},{:.2}", developed.name, center.0, center.1)
    };
    let mut sorted: Vec<f32> = d.luminance.iter().step_by(97).copied().collect();
    sorted.sort_by(f32::total_cmp);
    let gain = 0.18 / sorted[sorted.len() / 2].max(1e-4);

    // The parts: by the blend, the strong edges, and near a clip.
    let level: Vec<f32> = d.luminance.par_iter().map(|&v| encode(v, gain)).collect();
    let clipped: Vec<bool> = image
        .data
        .par_chunks(3)
        .map(|p| p.iter().any(|&c| c >= clip))
        .collect();
    let reach = 6usize;
    let across: Vec<bool> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            (x.saturating_sub(reach)..(x + reach + 1).min(w)).any(|sx| clipped[y * w + sx])
        })
        .collect();
    let parts: Vec<u8> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let b = d.blend[i];
            let mut part = 0;
            if (SETTLED_BLEND..0.5).contains(&b) {
                part |= LOW;
            }
            if b >= 0.5 {
                part |= HIGH;
                let step = [
                    (x.saturating_sub(1), y),
                    ((x + 1).min(w - 1), y),
                    (x, y.saturating_sub(1)),
                    (x, (y + 1).min(h - 1)),
                ]
                .iter()
                .map(|&(sx, sy)| (level[sy * w + sx] - level[i]).abs())
                .fold(0.0, f32::max);
                if step >= 20.0 {
                    part |= EDGE;
                }
            }
            if b > 0.0
                && (y.saturating_sub(reach)..(y + reach + 1).min(h)).any(|sy| across[sy * w + x])
            {
                part |= NEAR_CLIP;
            }
            part
        })
        .collect();

    let mut crop = Crop {
        name,
        image,
        luminance: d.luminance,
        blend: d.blend,
        sigma,
        gain,
        parts,
        sharpened: Vec::new(),
        levels: Vec::new(),
    };
    crop.sharpened = crop.deconvolve(options, &plain, TILE);
    let reference = crop.picture(&crop.sharpened, options);
    crop.levels = reference
        .data
        .par_iter()
        .map(|&v| encode(v, gain))
        .collect();
    let share = |flag: u8| {
        100.0 * crop.parts.iter().filter(|&&p| p & flag != 0).count() as f64 / (w * h) as f64
    };
    println!(
        "\n## {} {fw}x{fh}, crop {w}x{h} at {x0},{y0}; radius {sigma:.3} ({} taps a side), \
         threshold {:.3}, blend mean {:.3}, clipped {:.4} %, gain {gain:.2}",
        crop.name,
        kernel(sigma).len() / 2,
        d.stats.threshold,
        d.stats.blend_mean,
        d.stats.clipped * 100.0,
    );
    println!(
        "parts, % of pixels: low blend {:.1}, high blend {:.1}, strong edges {:.2}, near a clip {:.3}",
        share(LOW),
        share(HIGH),
        share(EDGE),
        share(NEAR_CLIP),
    );
    crop
}

const HEAD: &str = "  k   psnr  p99.9    max | low p99.9   max | high p99.9   max | edge p99.9   max \
                    | clip p99.9   max  over | bad    dark  bright";

fn row(crop: &Crop, sharpened: &[f32], options: &SharpenOptions) -> (String, f32) {
    let picture = crop.picture(sharpened, options);
    let a = apart(&crop.levels, &picture, crop.gain, &crop.parts);
    let (bad, dark, bright, over) = crop.halos(sharpened);
    let p = |a: &Apart| {
        if a.n == 0 { 0.0 } else { a.percentile(0.999) }
    };
    (
        format!(
            "{:6.2} {:6.2} {:6.1} | {:9.2} {:5.1} | {:10.2} {:5.1} | {:10.2} {:5.1} | {:10.2} {:5.1} {:5.3} \
             | {bad:3} {dark:7} {bright:7}",
            a[0].psnr(),
            p(&a[0]),
            a[0].max,
            p(&a[1]),
            a[1].max,
            p(&a[2]),
            a[2].max,
            p(&a[3]),
            a[3].max,
            p(&a[4]),
            a[4].max,
            over,
        ),
        p(&a[0]),
    )
}

#[test]
#[ignore = "a measurement, not a test"]
fn quickened_against_twenty() {
    let Ok(paths) = std::env::var("GREYCARD_RAWS") else {
        panic!("GREYCARD_RAWS names the frames to measure on");
    };
    let env = |name: &str| std::env::var(name).ok();
    let megapixels: f64 = env("GREYCARD_CROP_MP")
        .and_then(|v| v.parse().ok())
        .unwrap_or(4.0);
    let runs: usize = env("GREYCARD_RUNS")
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    let ks: Vec<usize> = env("GREYCARD_KS")
        .unwrap_or_else(|| "1,2,3,4,5,6,7,8,10,12,14,16,20".into())
        .split(',')
        .map(|k| k.parse().expect("a count"))
        .collect();
    let names: Vec<String> = env("GREYCARD_VARIANTS")
        .unwrap_or_else(|| {
            "plain,const:0.3,const:0.5,const:0.7,nesterov:1,nesterov:0.6,biggs,\
             wb:0.05:0.001:8,wb:0.05:1:8"
                .into()
        })
        .split(',')
        .map(str::to_owned)
        .collect();
    let tiles = env("GREYCARD_TILES").is_some_and(|v| v == "1");
    let stop_early = env("GREYCARD_STOP_EARLY").is_none_or(|v| v != "0");
    let reference = SharpenOptions {
        stop_early,
        ..Default::default()
    };
    println!(
        "{} threads, early stop {stop_early}, reference {} iterations of plain",
        rayon::current_num_threads(),
        reference.iterations
    );

    for path in paths.split(',') {
        let crop = crop_of(path, megapixels, &reference);
        let pixels = crop.image.width * crop.image.height;
        let (bad, dark, bright, _) = crop.halos(&crop.sharpened);
        println!("the reference: bad {bad}, dark {dark}, bright {bright}");
        println!("{HEAD}");
        println!("off {}", row(&crop, &crop.luminance, &reference).0);
        let mut headlines = Vec::new();
        for name in &names {
            let accel = variant(name);
            println!("### {} / {name}", crop.name);
            println!("{HEAD}");
            let (mut under_one, mut under_half) = (None, None);
            let mut best = (0, f32::INFINITY);
            for &k in &ks {
                let options = SharpenOptions {
                    iterations: k,
                    ..reference
                };
                let sharpened = crop.deconvolve(&options, &accel, TILE);
                let (text, p) = row(&crop, &sharpened, &options);
                println!("{k:3} {text}");
                if p < 1.0 && under_one.is_none() {
                    under_one = Some(k);
                }
                if p < 0.5 && under_half.is_none() {
                    under_half = Some(k);
                }
                if p < best.1 {
                    best = (k, p);
                }
            }
            let mut line = format!(
                "{name:>24}: under 1.0 at k {under_one:?}, under 0.5 at k {under_half:?}, \
                 nearest at k {} (p99.9 {:.2})",
                best.0, best.1
            );
            if tiles {
                let options = SharpenOptions {
                    iterations: best.0,
                    ..reference
                };
                let wide = crop.picture(&crop.deconvolve(&options, &accel, TILE), &options);
                let narrow = crop.picture(&crop.deconvolve(&options, &accel, TILE / 2), &options);
                let levels: Vec<f32> = wide
                    .data
                    .par_iter()
                    .map(|&v| encode(v, crop.gain))
                    .collect();
                let a = &apart(&levels, &narrow, crop.gain, &crop.parts)[0];
                line += &format!(
                    "; tiles of 64 against 128 there: p99.9 {:.2}, max {:.1}",
                    a.percentile(0.999),
                    a.max
                );
            }
            headlines.push(line);
        }
        println!(
            "### {} headline, p99.9 of the whole crop against the reference",
            crop.name
        );
        for line in &headlines {
            println!("{line}");
        }

        if runs > 0 {
            println!(
                "### {} cost of 20 iterations, early stop off, {pixels} pixels",
                crop.name
            );
            let options = SharpenOptions {
                stop_early: false,
                ..reference
            };
            let mut plain = f64::NAN;
            for name in &names {
                let accel = variant(name);
                let mut least = f64::INFINITY;
                let mut loads = Vec::new();
                for _ in 0..runs {
                    loads.push(load());
                    let t = Instant::now();
                    let out = crop.deconvolve(&options, &accel, TILE);
                    least = least.min(t.elapsed().as_secs_f64());
                    std::hint::black_box(out);
                }
                if name == "plain" {
                    plain = least;
                }
                println!(
                    "{name:>24}: min {least:.4} s of {runs}, {:.2} of plain, \
                     {:.1} ns a pixel an iteration; loads {}",
                    least / plain,
                    least * 1e9 / (pixels * 20) as f64,
                    loads.join(" ")
                );
            }
        }
    }
}
