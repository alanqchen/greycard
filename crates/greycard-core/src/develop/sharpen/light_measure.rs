//! How near a single pass comes to the twenty iterations of the
//! capture sharpen: a measurement, not a test, ignored unless asked for.
//!
//! ```text
//! GREYCARD_RAWS=a.NEF,b.3FR GREYCARD_CROP_MP=4 GREYCARD_OUT=/some/folder \
//!     cargo test --release -p greycard-core --lib -- --ignored --nocapture light_against_twenty
//! ```
//!
//! Frames are loaded and cropped as `speed.rs` does it, and the
//! reference is the same: the default sharpen's luminance, under the
//! crop's own threshold and blend mask. `GREYCARD_CROPS` places the
//! crops, `0.5:0.5/0.2:0.7` for two, each a center as a share of the
//! frame's width and height.
//!
//! Each of `GREYCARD_LIGHT` is a stand-in from `light.rs` with one
//! thing left to fit: `usm` (the amount), `inv-sep7`, `inv-sep9`,
//! `inv7x7`, `inv9x9` (the regularisation), `vc2`, `vc3` (the
//! relaxation), `rl1` to `rl3` (the gain), `lw7x7`, `lw9x9` (Landweber's
//! count), and `fit3x3` to `fit9x9`, a kernel of that size with every
//! tap fitted, which is the most any linear filter that small can do.
//! `log-` or `sqrt-` before a name runs it on the logarithm or the
//! square root; `+rl1` after it refines the estimate by an iteration of
//! Richardson–Lucy, `+keep` holds it over the early stop's floor, and
//! `=1.5` gives the parameter rather than fitting it. A fit is least squares against the reference's luminance,
//! each pixel weighted by the slope of the display curve at it, so that
//! it is levels that are fitted. Every stand-in is fitted to each crop
//! and measured there, and then measured again on every crop at one
//! setting: the median of the crops' fits, or for a fitted kernel the
//! one fit to all the crops together.
//!
//! Differences are in 8-bit sRGB levels as `speed.rs` counts them:
//! mean, 99th and 99.9th percentile, the largest, and the share a level
//! or more apart, over the crop; the 99.9th percentile where the blend
//! is over a half, and at the strong edges with the largest there.
//! Then the halos: luminances under half and over twice their start,
//! and the pixels per thousand whose luminance is two levels or more
//! under, and over, the reference's. `GREYCARD_RUNS` (3; 0 to skip)
//! times each stand-in against the reference with its early stop and
//! without; `GREYCARD_STOP_EARLY=0` takes the early stop out of the
//! reference itself. `GREYCARD_OUT` is a folder for crops at 1:1, four times
//! enlarged, of the stand-ins in `GREYCARD_SHOW`: unsharpened, the
//! reference, the stand-in, and their difference eight times over
//! about a mid grey, at the busiest edges and in the finest texture.

use super::light::{
    Domain, Light, LightOptions, convolve_plane, inverse_kernel, landweber_kernel, lighten,
};
use super::speed::{Apart, Crop, EDGE, HIGH, apart, crop_at, developed, encode, load};
use super::*;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq)]
enum Family {
    Unsharp,
    Inverse { half: usize, separable: bool },
    VanCittert { iterations: usize },
    Lucy { iterations: usize },
    Landweber { half: usize },
    Fitted { half: usize },
}

#[derive(Clone)]
struct Candidate {
    name: String,
    family: Family,
    domain: Domain,
    refine: usize,
    keep_over_half: bool,
    /// The parameter, when the name gives it: nothing is fitted then.
    given: Option<f32>,
}

fn candidate(name: &str) -> Candidate {
    let (rest, given) = match name.split_once('=') {
        Some((rest, value)) => (rest, Some(value.parse().expect("a value"))),
        None => (name, None),
    };
    let (domain, rest) = if let Some(rest) = rest.strip_prefix("log-") {
        (Domain::Log, rest)
    } else if let Some(rest) = rest.strip_prefix("sqrt-") {
        (Domain::Power(0.5), rest)
    } else {
        (Domain::Linear, rest)
    };
    let mut parts = rest.split('+');
    let rest = parts.next().unwrap();
    let (mut refine, mut keep_over_half) = (0, false);
    for part in parts {
        match part.strip_prefix("rl") {
            Some(count) => refine = count.parse().expect("a count"),
            None if part == "keep" => keep_over_half = true,
            None => panic!("no addition {part}"),
        }
    }
    let log = domain != Domain::Linear;
    let side = |s: &str| -> usize {
        let n: usize = s.split('x').next().unwrap().parse().expect("a side");
        assert!(n % 2 == 1, "an odd side");
        n / 2
    };
    let family = if rest == "usm" {
        Family::Unsharp
    } else if let Some(s) = rest.strip_prefix("inv-sep") {
        Family::Inverse {
            half: side(s),
            separable: true,
        }
    } else if let Some(s) = rest.strip_prefix("inv") {
        Family::Inverse {
            half: side(s),
            separable: false,
        }
    } else if let Some(s) = rest.strip_prefix("vc") {
        Family::VanCittert {
            iterations: s.parse().expect("a count"),
        }
    } else if let Some(s) = rest.strip_prefix("rl") {
        assert!(!log, "Richardson–Lucy is in linear light");
        Family::Lucy {
            iterations: s.parse().expect("a count"),
        }
    } else if let Some(s) = rest.strip_prefix("lw") {
        Family::Landweber { half: side(s) }
    } else if let Some(s) = rest.strip_prefix("fit") {
        assert!(
            refine == 0 && !keep_over_half && given.is_none(),
            "a fitted kernel is fitted plain"
        );
        Family::Fitted { half: side(s) }
    } else {
        panic!("no stand-in {name}")
    };
    Candidate {
        name: name.to_owned(),
        family,
        domain,
        refine,
        keep_over_half,
        given,
    }
}

impl Candidate {
    /// The stand-in at a value of its one parameter.
    fn at(&self, value: f32) -> LightOptions {
        let method = match self.family {
            Family::Unsharp => Light::Unsharp { amount: value },
            Family::Inverse { half, separable } => Light::Inverse {
                regularisation: value,
                half,
                separable,
                amount: 1.0,
            },
            Family::VanCittert { iterations } => Light::VanCittert {
                iterations,
                relaxation: value,
            },
            Family::Lucy { iterations } => Light::Lucy {
                iterations,
                gain: value,
            },
            Family::Landweber { half } => Light::Landweber {
                iterations: value,
                half,
            },
            Family::Fitted { .. } => unreachable!("a kernel is not one value"),
        };
        self.with(method)
    }

    fn with(&self, method: Light) -> LightOptions {
        LightOptions {
            method,
            domain: self.domain,
            refine: self.refine,
            keep_over_half: self.keep_over_half,
        }
    }

    /// Is the stand-in's step from the start in proportion to its
    /// parameter, so that the fit is a division?
    fn proportional(&self) -> bool {
        let plain = self.domain == Domain::Linear && self.refine == 0 && !self.keep_over_half;
        match self.family {
            Family::Unsharp => plain,
            Family::Lucy { .. } => !self.keep_over_half,
            _ => false,
        }
    }
}

/// The slope of the display curve at each pixel's luminance, levels a
/// unit of luminance: what a difference there is worth in levels.
fn slopes(crop: &Crop, pedestal: f32) -> Vec<f32> {
    let gain = crop.gain;
    crop.luminance
        .par_iter()
        .map(|&y| {
            let v = (y - pedestal) * gain;
            let slope = if v >= 1.0 {
                0.0
            } else if v <= 0.003_130_8 {
                12.92
            } else {
                1.055 / 2.4 * v.powf(1.0 / 2.4 - 1.0)
            };
            255.0 * slope * gain
        })
        .collect()
}

struct Fitting<'a> {
    crop: &'a Crop,
    options: SharpenOptions,
    slopes: Vec<f32>,
}

impl Fitting<'_> {
    fn run(&self, light: &LightOptions) -> Vec<f32> {
        let c = self.crop;
        let (w, h) = (c.image.width, c.image.height);
        lighten(&c.luminance, &c.blend, w, h, c.sigma, &self.options, light)
    }

    /// The summed square of the levels between a luminance and the
    /// reference's.
    fn loss(&self, out: &[f32]) -> f64 {
        out.par_iter()
            .zip(self.crop.sharpened.par_iter())
            .zip(self.slopes.par_iter())
            .map(|((&o, &s), &m)| f64::from(m * (o - s)).powi(2))
            .sum()
    }

    /// What the step `out` takes from the start is best multiplied by.
    fn stretch(&self, out: &[f32]) -> f32 {
        let c = self.crop;
        let (along, length) = out
            .par_iter()
            .zip(c.sharpened.par_iter())
            .zip(c.luminance.par_iter())
            .zip(self.slopes.par_iter())
            .map(|(((&o, &s), &y), &m)| {
                let (step, want) = (f64::from(m * (o - y)), f64::from(m * (s - y)));
                (step * want, step * step)
            })
            .reduce(|| (0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        (along / length.max(1e-30)) as f32
    }

    fn fit(&self, candidate: &Candidate) -> f32 {
        let search = |lo: f32, hi: f32, map: &dyn Fn(f32) -> f32| {
            map(golden(lo, hi, |x| {
                self.loss(&self.run(&candidate.at(map(x))))
            }))
        };
        if let Some(value) = candidate.given {
            return value;
        }
        if candidate.proportional() {
            return self.stretch(&self.run(&candidate.at(1.0)));
        }
        match candidate.family {
            Family::Unsharp => search(0.0, 8.0, &|x| x),
            Family::Lucy { .. } => search(0.0, 8.0, &|x| x),
            Family::VanCittert { .. } => search(0.05, 4.0, &|x| x),
            Family::Inverse { .. } => search(1e-4f32.ln(), 2f32.ln(), &f32::exp),
            Family::Landweber { .. } => search(0f32, 200f32.ln(), &f32::exp),
            Family::Fitted { .. } => unreachable!(),
        }
    }
}

/// The least of a function with one dip between `lo` and `hi`.
fn golden(mut lo: f32, mut hi: f32, f: impl Fn(f32) -> f64) -> f32 {
    let r = 0.618_034;
    let (mut a, mut b) = (hi - r * (hi - lo), lo + r * (hi - lo));
    let (mut fa, mut fb) = (f(a), f(b));
    for _ in 0..20 {
        if fa < fb {
            hi = b;
            (b, fb) = (a, fa);
            a = hi - r * (hi - lo);
            fa = f(a);
        } else {
            lo = a;
            (a, fa) = (b, fb);
            b = lo + r * (hi - lo);
            fb = f(b);
        }
    }
    0.5 * (lo + hi)
}

/// The taps of a square kernel of `half` a side that are the same tap
/// under the square's symmetries, the center left out: each a list of
/// (dx, dy).
fn orbits(half: usize) -> Vec<Vec<(isize, isize)>> {
    let r = half as isize;
    let mut out = Vec::new();
    for dy in 0..=r {
        for dx in dy..=r {
            if dx == 0 {
                continue;
            }
            let mut taps = Vec::new();
            for (x, y) in [(dx, dy), (dy, dx)] {
                for (sx, sy) in [(1, 1), (1, -1), (-1, 1), (-1, -1)] {
                    let tap = (x * sx, y * sy);
                    if !taps.contains(&tap) {
                        taps.push(tap);
                    }
                }
            }
            out.push(taps);
        }
    }
    out
}

/// Least squares for a kernel's taps: the normal equations, upper
/// triangle and right side, which add across crops.
#[derive(Clone)]
struct Normal {
    n: usize,
    a: Vec<f64>,
    b: Vec<f64>,
}

impl Normal {
    fn new(n: usize) -> Self {
        Self {
            n,
            a: vec![0.0; n * n],
            b: vec![0.0; n],
        }
    }

    fn add(mut self, other: &Self) -> Self {
        self.a.iter_mut().zip(&other.a).for_each(|(a, b)| *a += b);
        self.b.iter_mut().zip(&other.b).for_each(|(a, b)| *a += b);
        self
    }

    /// Of a crop: the kernel `K`, summing to one, for which the blend
    /// of `K * y` into `y` is nearest the reference, in levels; or, in
    /// another domain `f`, of `f^-1(K * f(y))`, to first order.
    fn of(fitting: &Fitting, half: usize, domain: Domain) -> Self {
        let c = fitting.crop;
        let (w, h) = (c.image.width, c.image.height);
        let plane: Vec<f32> = match domain {
            Domain::Linear => c.luminance.clone(),
            Domain::Log => c.luminance.par_iter().map(|&y| y.ln()).collect(),
            Domain::Power(p) => c.luminance.par_iter().map(|&y| y.powf(p)).collect(),
        };
        // A step in the domain as a step of the luminance.
        let step = |y: f32| match domain {
            Domain::Linear => 1.0,
            Domain::Log => y,
            Domain::Power(p) => y.powf(1.0 - p) / p,
        };
        let orbits: Vec<Vec<isize>> = orbits(half)
            .iter()
            .map(|taps| taps.iter().map(|&(dx, dy)| dy * w as isize + dx).collect())
            .collect();
        let n = orbits.len();
        (half..h - half)
            .into_par_iter()
            .fold(
                || Normal::new(n),
                |mut acc, y| {
                    let mut f = vec![0f64; n];
                    for x in half..w - half {
                        let i = y * w + x;
                        let b = c.blend[i];
                        if b < SETTLED_BLEND {
                            continue;
                        }
                        let m = fitting.slopes[i];
                        let scale = f64::from(m * b * step(c.luminance[i]));
                        for (f, taps) in f.iter_mut().zip(&orbits) {
                            let sum: f32 = taps
                                .iter()
                                .map(|&t| plane[(i as isize + t) as usize] - plane[i])
                                .sum();
                            *f = scale * f64::from(sum);
                        }
                        let want = f64::from(m * (c.sharpened[i] - c.luminance[i]));
                        for j in 0..n {
                            acc.b[j] += f[j] * want;
                            for k in j..n {
                                acc.a[j * n + k] += f[j] * f[k];
                            }
                        }
                    }
                    acc
                },
            )
            .reduce(|| Normal::new(n), |a, b| a.add(&b))
    }

    /// The kernel, `2 * half + 1` a side, row by row.
    fn kernel(&self, half: usize) -> Vec<f32> {
        let n = self.n;
        // Fill the lower triangle, a whisper of ridge, and eliminate.
        let mut a = self.a.clone();
        let mut b = self.b.clone();
        let trace: f64 = (0..n).map(|j| a[j * n + j]).sum();
        for j in 0..n {
            a[j * n + j] += 1e-10 * trace / n as f64;
            for k in 0..j {
                a[j * n + k] = a[k * n + j];
            }
        }
        for col in 0..n {
            let pivot = (col..n)
                .max_by(|&p, &q| a[p * n + col].abs().total_cmp(&a[q * n + col].abs()))
                .unwrap();
            for k in 0..n {
                a.swap(col * n + k, pivot * n + k);
            }
            b.swap(col, pivot);
            for row in col + 1..n {
                let f = a[row * n + col] / a[col * n + col];
                for k in col..n {
                    a[row * n + k] -= f * a[col * n + k];
                }
                b[row] -= f * b[col];
            }
        }
        for row in (0..n).rev() {
            for k in row + 1..n {
                b[row] -= a[row * n + k] * b[k];
            }
            b[row] /= a[row * n + row];
        }
        let side = 2 * half + 1;
        let mut taps = vec![0f64; side * side];
        let mut center = 1.0;
        for (theta, orbit) in b.iter().zip(orbits(half)) {
            for (dx, dy) in orbit {
                let at = (dy + half as isize) as usize * side + (dx + half as isize) as usize;
                taps[at] = *theta;
                center -= theta;
            }
        }
        taps[half * side + half] = center;
        taps.into_iter().map(|t| t as f32).collect()
    }
}

/// A kernel's middle row, which with its symmetry says most of it.
fn middle(taps: &[f32]) -> String {
    let side = taps.len().isqrt();
    let row: Vec<String> = taps[side / 2 * side + side / 2..(side / 2 + 1) * side]
        .iter()
        .map(|t| format!("{t:.4}"))
        .collect();
    format!("center and right of it [{}]", row.join(" "))
}

const HEAD: &str = "   mean    p99  p99.9    max  >=1 % | high p99.9 | edge p99.9   max \
                    |    dark  bright | 2 under 2 over, per 1000";

/// A line of the table for a sharpened luminance, and the 99.9th
/// percentile over the crop.
fn row(crop: &Crop, sharpened: &[f32], options: &SharpenOptions) -> (String, f32) {
    let picture = crop.picture(sharpened, options);
    let a = apart(&crop.levels, &picture, crop.gain, &crop.parts);
    let (_, dark, bright, _) = crop.halos(sharpened);
    let p = |a: &Apart, p: f64| if a.n == 0 { 0.0 } else { a.percentile(p) };
    let k = options.pedestal();
    let (under, over) = sharpened
        .par_iter()
        .zip(crop.sharpened.par_iter())
        .map(|(&v, &r)| {
            let d = encode(v - k, crop.gain) - encode(r - k, crop.gain);
            (u64::from(d <= -2.0), u64::from(d >= 2.0))
        })
        .reduce(|| (0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let per_thousand = |n: u64| 1000.0 * n as f64 / sharpened.len() as f64;
    (
        format!(
            "{:7.3} {:6.2} {:6.2} {:6.1} {:6.2} | {:10.2} | {:10.2} {:5.1} | {dark:7} {bright:7} | {:7.2} {:6.2}",
            a[0].mean(),
            p(&a[0], 0.99),
            p(&a[0], 0.999),
            a[0].max,
            100.0 * a[0].share_from(1.0),
            p(&a[2], 0.999),
            p(&a[3], 0.999),
            a[3].max,
            per_thousand(under),
            per_thousand(over),
        ),
        p(&a[0], 0.999),
    )
}

/// The corners of the two squares of `size` to look at: the one with
/// the most strong edges, and the one with the most of the picture
/// well inside the blend and the fewest strong edges.
fn spots(crop: &Crop, size: usize) -> [(usize, usize); 2] {
    let (w, h) = (crop.image.width, crop.image.height);
    let mut edges = ((0, 0), i64::MIN);
    let mut texture = ((0, 0), i64::MIN);
    for y0 in (0..h - size).step_by(size / 2) {
        for x0 in (0..w - size).step_by(size / 2) {
            let (mut edge, mut high) = (0i64, 0i64);
            for y in y0..y0 + size {
                for &p in &crop.parts[y * w + x0..y * w + x0 + size] {
                    edge += i64::from(p & EDGE != 0);
                    high += i64::from(p & HIGH != 0);
                }
            }
            if edge > edges.1 {
                edges = ((x0, y0), edge);
            }
            if high - 50 * edge > texture.1 {
                texture = ((x0, y0), high - 50 * edge);
            }
        }
    }
    [edges.0, texture.0]
}

/// Four squares side by side, enlarged: unsharpened, the reference,
/// the stand-in, and the stand-in less the reference, eight times over,
/// about a mid grey.
fn show(
    path: &std::path::Path,
    crop: &Crop,
    picture: &WorkingImage,
    (x0, y0): (usize, usize),
    size: usize,
) {
    const ZOOM: usize = 4;
    const GAP: usize = 8;
    let w = crop.image.width;
    let side = size * ZOOM;
    let mut out = image::RgbImage::from_pixel(
        (4 * side + 3 * GAP) as u32,
        side as u32,
        image::Rgb([255, 255, 255]),
    );
    for y in 0..side {
        for x in 0..side {
            let i = ((y0 + y / ZOOM) * w + x0 + x / ZOOM) * 3;
            let mut panels = [[0u8; 3]; 4];
            for c in 0..3 {
                let off = encode(crop.image.data[i + c], crop.gain);
                let reference = crop.levels[i + c];
                let stand_in = encode(picture.data[i + c], crop.gain);
                let apart = 128.0 + 8.0 * (stand_in - reference);
                for (panel, v) in panels.iter_mut().zip([off, reference, stand_in, apart]) {
                    panel[c] = v.round().clamp(0.0, 255.0) as u8;
                }
            }
            for (n, panel) in panels.into_iter().enumerate() {
                out.put_pixel((n * (side + GAP) + x) as u32, y as u32, image::Rgb(panel));
            }
        }
    }
    out.save(path).expect("the crop is written");
}

#[test]
#[ignore = "a measurement, not a test"]
fn light_against_twenty() {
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
    let centers: Vec<(f64, f64)> = env("GREYCARD_CROPS")
        .unwrap_or_else(|| "0.5:0.5".into())
        .split('/')
        .map(|c| {
            let (x, y) = c.split_once(':').expect("a center, x:y");
            (x.parse().expect("a share"), y.parse().expect("a share"))
        })
        .collect();
    let candidates: Vec<Candidate> = env("GREYCARD_LIGHT")
        .unwrap_or_else(|| {
            "usm,usm+keep,inv-sep9,inv9x9,vc2,vc3,rl1,rl2,rl3,lw9x9,lw9x9=20,lw9x9+keep,\
             fit3x3,fit5x5,fit7x7,fit9x9,sqrt-usm,sqrt-lw9x9,sqrt-fit9x9,log-usm,log-fit9x9,\
             usm+rl1,sqrt-usm+rl1,lw9x9+rl1,sqrt-lw9x9+rl1,sqrt-lw9x9+rl2"
                .into()
        })
        .split(',')
        .map(candidate)
        .collect();
    let shown: Vec<String> = env("GREYCARD_SHOW")
        .unwrap_or_else(|| "usm+keep,fit9x9,rl3,sqrt-lw9x9+rl1".into())
        .split(',')
        .map(str::to_owned)
        .collect();
    let out_dir = env("GREYCARD_OUT").map(std::path::PathBuf::from);
    if let Some(dir) = &out_dir {
        std::fs::create_dir_all(dir).expect("the folder for the crops");
    }
    let stop_early = env("GREYCARD_STOP_EARLY").is_none_or(|v| v != "0");
    let reference = SharpenOptions {
        stop_early,
        ..Default::default()
    };
    println!(
        "{} threads, reference {} iterations, early stop {stop_early}",
        rayon::current_num_threads(),
        reference.iterations
    );

    let mut crops = Vec::new();
    for path in paths.split(',') {
        let frame = developed(path);
        for &center in &centers {
            crops.push(crop_at(&frame, megapixels, center, &reference));
        }
    }

    const SPOT: usize = 96;
    let write = |crop: &Crop, name: &str, kind: &str, sharpened: &[f32]| {
        let Some(dir) = &out_dir else { return };
        if !shown.iter().any(|s| s == name) {
            return;
        }
        let picture = crop.picture(sharpened, &reference);
        for (spot, what) in spots(crop, SPOT).into_iter().zip(["edges", "texture"]) {
            let file = format!(
                "{}-{what}-{name}-{kind}.png",
                crop.name.replace(['@', ','], "_")
            );
            show(&dir.join(file), crop, &picture, spot, SPOT);
        }
    };

    // Fitted to each crop.
    let mut values: Vec<Vec<f32>> = vec![Vec::new(); candidates.len()];
    let mut normals: Vec<Option<Normal>> = vec![None; candidates.len()];
    let mut headlines: Vec<Vec<String>> = vec![Vec::new(); candidates.len()];
    for crop in &crops {
        let fitting = Fitting {
            crop,
            options: reference,
            slopes: slopes(crop, reference.pedestal()),
        };
        let (_, dark, bright, _) = crop.halos(&crop.sharpened);
        println!(
            "\n## {} fitted to itself; radius {:.3}; the reference: dark {dark}, bright {bright}",
            crop.name, crop.sigma
        );
        println!("{:>14} {HEAD} | fitted", "");
        println!("{:>14} {}", "off", row(crop, &crop.luminance, &reference).0);
        let mut fitted = Vec::new();
        for (n, candidate) in candidates.iter().enumerate() {
            let (light, text) = match candidate.family {
                Family::Fitted { half } => {
                    let normal = Normal::of(&fitting, half, candidate.domain);
                    let taps = normal.kernel(half);
                    let text = middle(&taps);
                    normals[n] = Some(match normals[n].take() {
                        Some(sum) => sum.add(&normal),
                        None => normal,
                    });
                    (candidate.with(Light::Kernel(taps)), text)
                }
                _ => {
                    let value = fitting.fit(candidate);
                    values[n].push(value);
                    (candidate.at(value), format!("{value:.4}"))
                }
            };
            let sharpened = fitting.run(&light);
            let (line, p) = row(crop, &sharpened, &reference);
            println!("{:>14} {line} | {text}", candidate.name);
            headlines[n].push(format!("{p:.2}"));
            write(crop, &candidate.name, "fitted", &sharpened);
            fitted.push(light);
        }

        if runs > 0 {
            let pixels = crop.image.width * crop.image.height;
            let time = |f: &dyn Fn() -> Vec<f32>| {
                let mut least = f64::INFINITY;
                for _ in 0..runs {
                    let t = Instant::now();
                    std::hint::black_box(f());
                    least = least.min(t.elapsed().as_secs_f64());
                }
                least
            };
            let unstopped = SharpenOptions {
                stop_early: false,
                ..reference
            };
            let plain = Acceleration::default();
            let stopped = time(&|| crop.deconvolve(&reference, &plain, TILE));
            let whole = time(&|| crop.deconvolve(&unstopped, &plain, TILE));
            println!(
                "### {} cost, least of {runs}, {pixels} pixels; load {}",
                crop.name,
                load()
            );
            println!(
                "the reference: {stopped:.4} s with the early stop, {whole:.4} s without \
                 ({:.1} ns a pixel); 40 blurs, {} taps a pixel",
                whole * 1e9 / pixels as f64,
                40 * 2 * kernel(crop.sigma).len()
            );
            for (candidate, light) in candidates.iter().zip(&fitted) {
                // A kernel made once is not made again for each picture.
                let made = match light.method {
                    Light::Inverse {
                        regularisation,
                        half,
                        separable: false,
                        ..
                    } => candidate.with(Light::Kernel(inverse_kernel(
                        crop.sigma,
                        regularisation,
                        half,
                        false,
                    ))),
                    Light::Landweber { iterations, half } => candidate.with(Light::Kernel(
                        landweber_kernel(crop.sigma, iterations, half),
                    )),
                    _ => light.clone(),
                };
                let t = time(&|| fitting.run(&made));
                let (blurs, taps) = light.method.work(crop.sigma);
                let (blurs, taps) = (
                    blurs + 2 * light.refine,
                    taps + light.refine * 4 * kernel(crop.sigma).len(),
                );
                println!(
                    "{:>14}: {t:.4} s, {:.3} of the reference stopped, {:.3} of it whole; \
                     {blurs} blurs, {taps} taps a pixel",
                    candidate.name,
                    t / stopped,
                    t / whole
                );
            }
        }
    }

    // One setting for every crop.
    let fixed: Vec<LightOptions> = candidates
        .iter()
        .enumerate()
        .map(|(n, candidate)| match candidate.family {
            Family::Fitted { half } => {
                candidate.with(Light::Kernel(normals[n].as_ref().unwrap().kernel(half)))
            }
            _ => {
                let mut sorted = values[n].clone();
                sorted.sort_by(f32::total_cmp);
                candidate.at(sorted[sorted.len() / 2])
            }
        })
        .collect();
    println!("\n## the one setting each");
    for (candidate, light) in candidates.iter().zip(&fixed) {
        match &light.method {
            Light::Kernel(taps) => println!("{:>14}: {}", candidate.name, middle(taps)),
            method => println!("{:>14}: {method:?}", candidate.name),
        }
    }
    for crop in &crops {
        let fitting = Fitting {
            crop,
            options: reference,
            slopes: Vec::new(),
        };
        println!(
            "\n## {} at the one setting; radius {:.3}",
            crop.name, crop.sigma
        );
        println!("{:>14} {HEAD}", "");
        for (n, (candidate, light)) in candidates.iter().zip(&fixed).enumerate() {
            let sharpened = fitting.run(light);
            let (line, p) = row(crop, &sharpened, &reference);
            println!("{:>14} {line}", candidate.name);
            headlines[n].push(format!("{p:.2}"));
            write(crop, &candidate.name, "fixed", &sharpened);
        }
    }

    println!(
        "\n## p99.9 over each crop, levels: fitted to it, then at the one setting; crops {}",
        crops
            .iter()
            .map(|c| format!("{} ({:.2})", c.name, c.sigma))
            .collect::<Vec<_>>()
            .join(", ")
    );
    for (candidate, line) in candidates.iter().zip(&headlines) {
        let (fitted, fixed) = line.split_at(crops.len());
        println!(
            "{:>14}: {} | {}",
            candidate.name,
            fitted.join(" "),
            fixed.join(" ")
        );
    }
}

#[test]
fn a_fitted_kernel_finds_the_kernel_that_made_the_reference() {
    // A reference made by a known kernel, blended by a mask: the fit
    // gives the kernel back.
    let (w, h) = (96, 80);
    let mut luminance = vec![0f32; w * h];
    let mut seed = 0x9E37_79B9_u32;
    for v in luminance.iter_mut() {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        *v = 0.3 + 0.2 * (seed >> 8) as f32 / (1u32 << 24) as f32;
    }
    let known = inverse_kernel(0.7, 0.05, 2, false);
    let blend: Vec<f32> = (0..w * h)
        .map(|i| if i % w < w / 2 { 1.0 } else { 0.4 })
        .collect();
    let sharpened: Vec<f32> = convolve_plane(&luminance, w, h, &known)
        .iter()
        .zip(&luminance)
        .zip(&blend)
        .map(|((&c, &y), &b)| y + b * (c - y))
        .collect();
    let crop = Crop {
        name: String::new(),
        image: WorkingImage::new(w, h),
        luminance,
        blend,
        sigma: 0.7,
        gain: 1.0,
        parts: vec![0; w * h],
        sharpened,
        levels: Vec::new(),
    };
    let options = SharpenOptions::default();
    let fitting = Fitting {
        crop: &crop,
        options,
        slopes: slopes(&crop, options.pedestal()),
    };
    let taps = Normal::of(&fitting, 2, Domain::Linear).kernel(2);
    for (a, b) in taps.iter().zip(&known) {
        assert!((a - b).abs() < 1e-4, "{a} against {b}");
    }
    // And the one-parameter fits find an amount they were made with.
    let unsharp = candidate("usm");
    let crop = Crop {
        sharpened: fitting.run(&unsharp.at(0.7)),
        ..crop
    };
    let fitting = Fitting {
        crop: &crop,
        options,
        slopes: slopes(&crop, options.pedestal()),
    };
    assert!((fitting.fit(&unsharp) - 0.7).abs() < 1e-3);
    let van_cittert = candidate("vc2");
    let crop = Crop {
        sharpened: fitting.run(&van_cittert.at(0.8)),
        ..crop
    };
    let fitting = Fitting {
        crop: &crop,
        options,
        slopes: slopes(&crop, options.pedestal()),
    };
    assert!((fitting.fit(&van_cittert) - 0.8).abs() < 1e-2);
}
