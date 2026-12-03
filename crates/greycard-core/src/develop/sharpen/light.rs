//! Light stand-ins for the capture sharpen's deconvolution: one pass,
//! or a few, in place of twenty iterations of Richardson–Lucy. An
//! experiment, off unless asked for by [`sharpen_light`]; [`sharpen`]
//! does not know them, and neither does the GPU sharpen.
//!
//! Only the deconvolution is swapped. The luminance on its pedestal,
//! the threshold, the clip mask and the blend mask are the sharpen's
//! own (`Read::of`), the stand-in's estimate is blended into the old
//! luminance by the same mask, and the channels take the same gain.
//! What a stand-in does not have is the early stop: nothing iterates.
//!
//! Measured against twenty iterations on real frames by
//! `light_measure.rs`.
//!
//! Each works on the whole plane rather than in tiles, since a single
//! pass needs no scratch to keep in cache between iterations; reads
//! are clamped at the picture's edge.

use super::*;

/// What stands in for the deconvolution.
#[derive(Debug, Clone, PartialEq)]
pub enum Light {
    /// An unsharp mask under the point spread itself:
    /// `y + amount * (y - blur(y))`. One blur.
    Unsharp { amount: f32 },
    /// A regularised inverse of the point spread as one kernel of
    /// `half` taps each side: `H / (H^2 + regularisation)` (Wiener's
    /// form), normalized, and `y + amount * (inverse(y) - y)`. Run
    /// along the rows and then the columns when `separable`, each
    /// dimension's inverse regularised on its own; the two-dimensional
    /// kernel whole when not.
    Inverse {
        regularisation: f32,
        half: usize,
        separable: bool,
        amount: f32,
    },
    /// What Richardson–Lucy's iterations come to where the contrast is
    /// small, as one kernel of `half` taps each side: about a level
    /// they are Landweber's, linear, and `iterations` of them from the
    /// picture itself pass a frequency the point spread passes as `H`
    /// at `(1 - (1 - H) (1 - H^2)^iterations) / H`. Nothing to fit but
    /// the count,
    /// which need not be whole; twenty is the sharpen's.
    Landweber { iterations: f32, half: usize },
    /// A kernel given whole, `side * side` taps row by row, `side`
    /// odd: one fitted to a picture, say.
    Kernel(Vec<f32>),
    /// Van Cittert's iteration, `x += relaxation * (y - blur(x))` from
    /// `x = y`: with a relaxation of one, the series for the inverse
    /// cut after `iterations` terms. One blur an iteration; one
    /// iteration is [`Light::Unsharp`] at the relaxation.
    VanCittert { iterations: usize, relaxation: f32 },
    /// Richardson–Lucy itself for a few iterations, in the sharpen's
    /// own tiles, its step from the start stretched by `gain`. Two
    /// blurs an iteration. Always in linear light.
    Lucy { iterations: usize, gain: f32 },
}

impl Light {
    /// How many times the plane is read through a kernel, and how many
    /// taps that is a pixel in all, at this point spread: what the
    /// method costs, beside twenty iterations' forty blurs.
    pub fn work(&self, sigma: f32) -> (usize, usize) {
        let taps = kernel(sigma).len();
        match *self {
            Light::Unsharp { .. } => (1, 2 * taps),
            Light::Inverse {
                half, separable, ..
            } => {
                let side = 2 * half + 1;
                (1, if separable { 2 * side } else { side * side })
            }
            Light::Landweber { half, .. } => (1, (2 * half + 1) * (2 * half + 1)),
            Light::Kernel(ref k) => (1, k.len()),
            Light::VanCittert { iterations, .. } => (iterations, iterations * 2 * taps),
            Light::Lucy { iterations, .. } => (2 * iterations, iterations * 4 * taps),
        }
    }
}

/// What of the luminance the stand-in filters.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Domain {
    /// The luminance itself, linear light.
    #[default]
    Linear,
    /// Its logarithm, the exponent taken of the answer: the kernel then
    /// multiplies ratios, as Richardson–Lucy's steps do, an overshoot
    /// is the same number of stops dark as bright, and nothing can come
    /// out negative.
    Log,
    /// The luminance to this power, between the two: a half is the
    /// square root, in which photon noise is the same size at every
    /// level.
    Power(f32),
}

impl Domain {
    fn to(self, plane: &[f32]) -> Vec<f32> {
        match self {
            Domain::Linear => plane.to_vec(),
            Domain::Log => plane.par_iter().map(|&y| y.ln()).collect(),
            Domain::Power(p) => plane.par_iter().map(|&y| y.powf(p)).collect(),
        }
    }

    fn back(self, plane: &mut [f32]) {
        match self {
            Domain::Linear => {}
            Domain::Log => plane.par_iter_mut().for_each(|v| *v = v.exp()),
            Domain::Power(p) => plane
                .par_iter_mut()
                .for_each(|v| *v = v.max(0.0).powf(1.0 / p)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LightOptions {
    pub method: Light,
    pub domain: Domain,
    /// Iterations of Richardson–Lucy run from the stand-in's estimate
    /// in place of the luminance, over the whole plane, with no early
    /// stop: two blurs each.
    pub refine: usize,
    /// Keep every pixel's estimate at or over the level at which the
    /// deconvolution stops a block ([`stop_floor`] at a full blend):
    /// the early stop's dark halo guard, as a clamp.
    pub keep_over_half: bool,
}

impl LightOptions {
    pub fn of(method: Light) -> Self {
        Self {
            method,
            domain: Domain::Linear,
            refine: 0,
            keep_over_half: false,
        }
    }
}

/// [`sharpen_with_mask`] with the deconvolution stood in for as
/// `light` says. Of `options`, `iterations`, `stop_early` and `part`
/// are not read, but by [`Light::Lucy`] for the early stop.
pub fn sharpen_light(
    image: &mut WorkingImage,
    guide: Option<&WorkingImage>,
    options: &SharpenOptions,
    light: &LightOptions,
    measured: Option<f32>,
    clip_level: f32,
) -> (SharpenStats, Vec<f32>) {
    let (w, h) = (image.width, image.height);
    let read = Read::of(image, guide, options, measured, clip_level);
    let sharpened = lighten(
        &read.luminance,
        &read.blend,
        w,
        h,
        read.stats.radius,
        options,
        light,
    );
    scale(image, &read.luminance, &sharpened, read.pedestal);
    (read.stats, read.blend)
}

/// The luminance with the stand-in's estimate blended in by the mask.
pub(super) fn lighten(
    luminance: &[f32],
    blend: &[f32],
    w: usize,
    h: usize,
    sigma: f32,
    options: &SharpenOptions,
    light: &LightOptions,
) -> Vec<f32> {
    let pedestal = options.pedestal();
    if let Light::Lucy { iterations, gain } = light.method {
        // The tiles blend as they go, and the blend is linear in the
        // estimate, so the stretch can follow it.
        let few = SharpenOptions {
            iterations,
            part: None,
            ..*options
        };
        let plain = Acceleration::default();
        // The kernel a sharpen at `sigma` takes: a merge's fixed
        // radius's too (`SharpenOptions::kernel`).
        let k = options.kernel(Some(sigma));
        let mut out = deconvolve(luminance, blend, w, h, &k, sigma, &few, &plain);
        out.par_iter_mut()
            .zip(luminance.par_iter())
            .zip(blend.par_iter())
            .for_each(|((o, &y), &b)| {
                let mut v = y + gain * (*o - y);
                if light.keep_over_half {
                    v = v.max(y + b * (stop_floor(y, 1.0, pedestal) - y));
                }
                *o = v.max(ESTIMATE_FLOOR);
            });
        return out;
    }
    let mut estimate = if light.domain == Domain::Linear {
        estimate(luminance, w, h, sigma, &light.method)
    } else {
        let mut e = estimate(&light.domain.to(luminance), w, h, sigma, &light.method);
        light.domain.back(&mut e);
        e
    };
    let k = kernel(sigma);
    for _ in 0..light.refine {
        estimate
            .par_iter_mut()
            .for_each(|v| *v = v.max(ESTIMATE_FLOOR));
        let mut ratio = blur_plane(&estimate, w, h, &k);
        ratio
            .par_iter_mut()
            .zip(luminance.par_iter())
            .for_each(|(r, &y)| *r = y / r.max(1e-6));
        let back = blur_plane(&ratio, w, h, &k);
        estimate
            .par_iter_mut()
            .zip(back.par_iter())
            .for_each(|(e, &r)| *e *= r);
    }
    estimate
        .par_iter_mut()
        .zip(luminance.par_iter())
        .zip(blend.par_iter())
        .for_each(|((e, &y), &b)| {
            let mut v = e.max(ESTIMATE_FLOOR);
            if light.keep_over_half {
                v = v.max(stop_floor(y, 1.0, pedestal));
            }
            *e = y + b * (v - y);
        });
    estimate
}

/// The stand-in's estimate of the plane before the blur, unblended.
/// Not for [`Light::Lucy`], which runs in the sharpen's tiles.
pub(super) fn estimate(plane: &[f32], w: usize, h: usize, sigma: f32, method: &Light) -> Vec<f32> {
    let k = kernel(sigma);
    match *method {
        Light::Unsharp { amount } => {
            let mut out = blur_plane(plane, w, h, &k);
            out.par_iter_mut()
                .zip(plane.par_iter())
                .for_each(|(o, &y)| *o = y + amount * (y - *o));
            out
        }
        Light::Inverse {
            regularisation,
            half,
            separable,
            amount,
        } => {
            let inverse = inverse_kernel(sigma, regularisation, half, separable);
            let mut out = if separable {
                blur_plane(plane, w, h, &inverse)
            } else {
                convolve_plane(plane, w, h, &inverse)
            };
            out.par_iter_mut()
                .zip(plane.par_iter())
                .for_each(|(o, &y)| *o = y + amount * (*o - y));
            out
        }
        Light::Landweber { iterations, half } => {
            convolve_plane(plane, w, h, &landweber_kernel(sigma, iterations, half))
        }
        Light::Kernel(ref taps) => convolve_plane(plane, w, h, taps),
        Light::VanCittert {
            iterations,
            relaxation,
        } => {
            let mut x = plane.to_vec();
            for _ in 0..iterations {
                let blurred = blur_plane(&x, w, h, &k);
                x.par_iter_mut()
                    .zip(blurred.par_iter())
                    .zip(plane.par_iter())
                    .for_each(|((x, &b), &y)| *x += relaxation * (y - b));
            }
            x
        }
        Light::Lucy { .. } => unreachable!("Richardson–Lucy runs in the sharpen's tiles"),
    }
}

/// The regularised inverse of `kernel(sigma)`, `H / (H^2 + alpha)`, cut
/// to `half` taps each side and normalized: `2 * half + 1` taps when
/// separable, that many squared, row by row, when not.
pub fn inverse_kernel(sigma: f32, alpha: f32, half: usize, separable: bool) -> Vec<f32> {
    // The Wiener–Butterworth back-projector with its low pass off.
    let wb = WienerButterworth {
        alpha,
        beta: 1.0,
        half,
        separable,
        ..Default::default()
    };
    wiener_butterworth(&kernel(sigma), sigma, &wb)
}

/// [`Light::Landweber`]'s kernel for `kernel(sigma)`: `2 * half + 1`
/// taps a side, row by row, summing to one.
pub fn landweber_kernel(sigma: f32, iterations: f32, half: usize) -> Vec<f32> {
    let h = transfer(&kernel(sigma));
    let n = WB_GRID as i64;
    let count = f64::from(iterations);
    let gains: Vec<f64> = (0..WB_GRID * WB_GRID)
        .map(|i| {
            let at = h[i / WB_GRID] * h[i % WB_GRID];
            // Where the point spread passes nothing the start is what
            // is left; and the taps' rounding can put it a whisper
            // over one.
            if at.abs() < 1e-9 {
                1.0
            } else {
                (1.0 - (1.0 - at) * (1.0 - at * at).max(0.0).powf(count)) / at
            }
        })
        .collect();
    let signed = |f: usize| {
        let f = f as i64;
        (if f > n / 2 { f - n } else { f }) as f64 / n as f64
    };
    let r = half as i64;
    let taps: Vec<(i64, i64)> = (-r..=r)
        .flat_map(|y| (-r..=r).map(move |x| (x, y)))
        .collect();
    let mut out: Vec<f64> = taps
        .par_iter()
        .map(|&(x, y)| {
            let mut acc = 0.0;
            for fy in 0..WB_GRID {
                for fx in 0..WB_GRID {
                    let phase =
                        std::f64::consts::TAU * (signed(fx) * x as f64 + signed(fy) * y as f64);
                    acc += gains[fy * WB_GRID + fx] * phase.cos();
                }
            }
            acc
        })
        .collect();
    let sum: f64 = out.iter().sum();
    out.iter_mut().for_each(|v| *v /= sum);
    out.into_iter().map(|v| v as f32).collect()
}

/// A separable kernel over the whole plane, along the rows and then
/// down the columns, reads clamped at the edge.
pub(super) fn blur_plane(src: &[f32], w: usize, h: usize, k: &[f32]) -> Vec<f32> {
    let half = k.len() / 2;
    let mut rows = vec![0f32; w * h];
    rows.par_chunks_mut(w)
        .zip(src.par_chunks(w))
        .for_each(|(orow, row)| {
            let lo = half.min(w);
            let hi = w.saturating_sub(half).max(lo);
            for (o, win) in orow[lo..hi].iter_mut().zip(row.windows(k.len())) {
                *o = k.iter().zip(win).map(|(a, b)| a * b).sum();
            }
            for x in (0..lo).chain(hi..w) {
                orow[x] = k
                    .iter()
                    .enumerate()
                    .map(|(i, &kv)| kv * row[(x + i).saturating_sub(half).min(w - 1)])
                    .sum();
            }
        });
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, orow)| {
        for (i, &kv) in k.iter().enumerate() {
            let sy = (y + i).saturating_sub(half).min(h - 1);
            for (o, s) in orow.iter_mut().zip(&rows[sy * w..(sy + 1) * w]) {
                *o += kv * s;
            }
        }
    });
    out
}

/// A square kernel, row by row, over the whole plane, reads clamped at
/// the edge.
pub(super) fn convolve_plane(src: &[f32], w: usize, h: usize, k: &[f32]) -> Vec<f32> {
    let side = k.len().isqrt();
    assert!(
        side * side == k.len() && side % 2 == 1,
        "a square kernel of an odd side"
    );
    let half = side / 2;
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, orow)| {
        let lo = half.min(w);
        let hi = w.saturating_sub(half).max(lo);
        for (j, krow) in k.chunks_exact(side).enumerate() {
            let sy = (y + j).saturating_sub(half).min(h - 1);
            let srow = &src[sy * w..(sy + 1) * w];
            for (i, &kv) in krow.iter().enumerate() {
                if lo < hi {
                    for (o, s) in orow[lo..hi].iter_mut().zip(&srow[lo + i - half..]) {
                        *o += kv * s;
                    }
                }
                for x in (0..lo).chain(hi..w) {
                    orow[x] += kv * srow[(x + i).saturating_sub(half).min(w - 1)];
                }
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plane of bars and spots under the truncated point spread
    /// `kernel(sigma)`: the sharp plane, and the blurred one.
    fn blurred(w: usize, h: usize, sigma: f32) -> (Vec<f32>, Vec<f32>) {
        let mut sharp = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let bars = if (x / 7 + y / 5) % 2 == 0 { 0.55 } else { 0.08 };
                let spot = if (x * x + y * y) % 97 < 11 { 0.3 } else { 0.0 };
                sharp[y * w + x] = bars + spot;
            }
        }
        let soft = blur_plane(&sharp, w, h, &kernel(sigma));
        (sharp, soft)
    }

    fn grey(luminance: &[f32], w: usize, h: usize) -> WorkingImage {
        let mut image = WorkingImage::new(w, h);
        for (px, &v) in image.data.chunks_mut(3).zip(luminance) {
            px.fill(v);
        }
        image
    }

    fn rms(a: &[f32], b: &[f32]) -> f64 {
        let sum: f64 = a.iter().zip(b).map(|(a, b)| f64::from(a - b).powi(2)).sum();
        (sum / a.len() as f64).sqrt()
    }

    fn methods() -> Vec<Light> {
        vec![
            Light::Unsharp { amount: 1.5 },
            Light::Inverse {
                regularisation: 0.05,
                half: 3,
                separable: true,
                amount: 1.0,
            },
            Light::Inverse {
                regularisation: 0.05,
                half: 3,
                separable: false,
                amount: 1.0,
            },
            Light::VanCittert {
                iterations: 3,
                relaxation: 1.0,
            },
            Light::Landweber {
                iterations: 20.0,
                half: 4,
            },
            Light::Lucy {
                iterations: 2,
                gain: 2.0,
            },
        ]
    }

    /// Each domain, and a refinement.
    fn settings() -> [(Domain, usize); 4] {
        [
            (Domain::Linear, 0),
            (Domain::Log, 0),
            (Domain::Power(0.5), 0),
            (Domain::Linear, 1),
        ]
    }

    fn options(sigma: f32) -> SharpenOptions {
        SharpenOptions {
            radius: Radius::Fixed(sigma),
            contrast: Threshold::Fixed(0.02),
            ..Default::default()
        }
    }

    #[test]
    fn the_plane_kernels_are_the_tiles_kernels() {
        // The whole-plane blur against the tile's, on a square the
        // tile's passes take whole; and the square kernel against the
        // two passes it is the outer product of.
        let n = 48;
        let (_, plane) = blurred(n, n, 0.7);
        let k = kernel(0.9);
        let mut scratch = vec![0f32; n * n];
        let mut tile = vec![0f32; n * n];
        blur_rows(&plane, &mut scratch, n, &k);
        blur_columns(&scratch, &mut tile, n, &k);
        let whole = blur_plane(&plane, n, n, &k);
        assert!(rms(&whole, &tile) < 1e-7);
        let square: Vec<f32> = k
            .iter()
            .flat_map(|a| k.iter().map(move |b| a * b))
            .collect();
        assert!(rms(&convolve_plane(&plane, n, n, &square), &whole) < 1e-7);
        // A plane narrower than the kernel still reads inside itself.
        let thin = blur_plane(&[1.0, 1.0, 1.0], 1, 3, &kernel(1.4));
        assert!(thin.iter().all(|v| (v - 1.0).abs() < 1e-6));
        let thin = convolve_plane(&[2.0; 6], 3, 2, &[1.0 / 49.0; 49]);
        assert!(thin.iter().all(|v| (v - 2.0).abs() < 1e-5));
    }

    #[test]
    fn every_stand_in_brings_a_blurred_plane_nearer_the_sharp_one() {
        let (w, h) = (96, 80);
        for sigma in [0.5, 0.8] {
            let (sharp, soft) = blurred(w, h, sigma);
            let ones = vec![1f32; w * h];
            let was = rms(&soft, &sharp);
            for method in methods() {
                for (domain, refine) in settings() {
                    let light = LightOptions {
                        method: method.clone(),
                        domain,
                        refine,
                        keep_over_half: false,
                    };
                    let out = lighten(&soft, &ones, w, h, sigma, &options(sigma), &light);
                    assert!(out.iter().all(|v| v.is_finite() && *v > 0.0));
                    let now = rms(&out, &sharp);
                    assert!(
                        now < 0.9 * was,
                        "{method:?} in {domain:?} refined {refine} at {sigma}: {was} -> {now}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_inverse_undoes_the_point_spread() {
        // Hardly regularised and nine taps wide, the inverse of a
        // narrow point spread gives the sharp plane back nearly whole,
        // away from the picture's edge.
        let (w, h) = (96, 80);
        let (sharp, soft) = blurred(w, h, 0.5);
        for separable in [true, false] {
            let method = Light::Inverse {
                regularisation: 1e-4,
                half: 4,
                separable,
                amount: 1.0,
            };
            let out = estimate(&soft, w, h, 0.5, &method);
            let inside = |p: &[f32]| -> Vec<f32> {
                (8..h - 8)
                    .flat_map(|y| p[y * w + 8..y * w + w - 8].to_vec())
                    .collect()
            };
            let (was, now) = (
                rms(&inside(&soft), &inside(&sharp)),
                rms(&inside(&out), &inside(&sharp)),
            );
            assert!(now < 0.05 * was, "separable {separable}: {was} -> {now}");
        }
        // And its taps sum to one, so a flat plane stays where it was.
        for separable in [true, false] {
            let k = inverse_kernel(0.7, 0.05, 3, separable);
            assert_eq!(k.len(), if separable { 7 } else { 49 });
            assert!((k.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn one_iteration_of_van_cittert_is_the_unsharp_mask() {
        let (w, h) = (64, 64);
        let (_, soft) = blurred(w, h, 0.8);
        let a = estimate(&soft, w, h, 0.8, &Light::Unsharp { amount: 1.3 });
        let b = estimate(
            &soft,
            w,
            h,
            0.8,
            &Light::VanCittert {
                iterations: 1,
                relaxation: 1.3,
            },
        );
        assert!(rms(&a, &b) < 1e-7);
        // And a kernel that is one tap is the plane.
        let same = estimate(&soft, w, h, 0.8, &Light::Kernel(vec![1.0]));
        assert_eq!(same, soft);
    }

    #[test]
    fn twenty_iterations_ungained_are_the_sharpen() {
        let (w, h) = (160, 140);
        let (_, soft) = blurred(w, h, 0.8);
        let mut a = grey(&soft, w, h);
        let mut b = a.clone();
        let options = options(0.8);
        let light = LightOptions::of(Light::Lucy {
            iterations: options.iterations,
            gain: 1.0,
        });
        let (stats, mask) = sharpen_with_mask(&mut a, None, &options, None, 10.0);
        let (light_stats, light_mask) = sharpen_light(&mut b, None, &options, &light, None, 10.0);
        assert_eq!(stats, light_stats);
        assert_eq!(mask, light_mask);
        for (a, b) in a.data.iter().zip(&b.data) {
            assert!((a - b).abs() < 1e-6, "{a} against {b}");
        }
    }

    #[test]
    fn the_flat_and_the_clipped_stay_and_colors_keep_their_ratios() {
        // A soft edge between two flats, a clipped patch in one of
        // them, and a tint: every stand-in steepens the edge, leaves
        // the flat far from it and the clipped patch as they were, and
        // moves the channels together.
        let (w, h) = (96, 64);
        let mut scene = WorkingImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let t = ((x as f32 - 47.5) / 1.2).tanh();
                let mut v = 0.1 + 0.2 * (1.0 + t);
                if (60..82).contains(&x) && (14..36).contains(&y) {
                    v = 2.0;
                }
                let i = (y * w + x) * 3;
                scene.data[i] = 1.5 * v;
                scene.data[i + 1] = v;
                scene.data[i + 2] = 0.5 * v;
            }
        }
        let steepest = |image: &WorkingImage| {
            (40..56)
                .map(|x| image.data[(50 * w + x + 1) * 3 + 1] - image.data[(50 * w + x) * 3 + 1])
                .fold(0.0, f32::max)
        };
        let before = steepest(&scene);
        let k = BLACK_PEDESTAL;
        for method in methods() {
            for (domain, refine) in settings() {
                let light = LightOptions {
                    method: method.clone(),
                    domain,
                    refine,
                    keep_over_half: true,
                };
                let mut image = scene.clone();
                let (stats, mask) =
                    sharpen_light(&mut image, None, &options(0.8), &light, None, 1.9);
                assert!(stats.clipped > 0.0);
                assert!(
                    steepest(&image) > 1.1 * before,
                    "{method:?} in {domain:?}: {before} -> {}",
                    steepest(&image)
                );
                for (i, (px, was)) in image.data.chunks(3).zip(scene.data.chunks(3)).enumerate() {
                    let (x, y) = (i % w, i / w);
                    let flat = x < 30 && mask[i] < 1e-4;
                    let clipped = (66..76).contains(&x) && (20..30).contains(&y);
                    if flat || clipped {
                        assert!(
                            (px[1] - was[1]).abs() < 1e-3 * was[1],
                            "{method:?} at {x},{y}: {} from {}",
                            px[1],
                            was[1]
                        );
                    }
                    for c in [0, 2] {
                        let now = (px[c] + k) / (px[1] + k);
                        let then = (was[c] + k) / (was[1] + k);
                        assert!((now - then).abs() < 1e-4, "{now} against {then}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_dark_halo_is_held_at_the_early_stops_floor() {
        // A bright line on black: a strong unsharp mask drives the
        // pixels beside it under zero. In linear light they are held
        // positive, and with the guard at or over the floor; in the
        // logarithm nothing goes under zero to begin with.
        let (w, h) = (64, 48);
        let mut plane = vec![0.004f32; w * h];
        for y in 0..h {
            plane[y * w + 32] = 0.9;
        }
        let plane = blur_plane(&plane, w, h, &kernel(0.8));
        let ones = vec![1f32; w * h];
        let options = options(0.8);
        let method = Light::Unsharp { amount: 4.0 };
        let raw = estimate(&plane, w, h, 0.8, &method);
        assert!(raw.iter().any(|&v| v < 0.0), "the halo goes under zero");
        for (domain, keep_over_half) in [
            (Domain::Linear, false),
            (Domain::Linear, true),
            (Domain::Log, false),
            (Domain::Power(0.5), false),
        ] {
            let light = LightOptions {
                method: method.clone(),
                domain,
                refine: 0,
                keep_over_half,
            };
            let out = lighten(&plane, &ones, w, h, 0.8, &options, &light);
            assert!(out.iter().all(|v| v.is_finite() && *v > 0.0));
            if keep_over_half {
                for (o, &y) in out.iter().zip(&plane) {
                    assert!(*o >= stop_floor(y, 1.0, options.pedestal()));
                    assert!(*o >= 0.5 * y);
                }
            }
        }
    }

    #[test]
    fn the_work_is_counted_in_blurs_and_taps() {
        // A point spread of 0.7 has five taps a side.
        assert_eq!(Light::Unsharp { amount: 1.0 }.work(0.7), (1, 10));
        let inverse = |separable| Light::Inverse {
            regularisation: 0.05,
            half: 4,
            separable,
            amount: 1.0,
        };
        assert_eq!(inverse(true).work(0.7), (1, 18));
        assert_eq!(inverse(false).work(0.7), (1, 81));
        let lucy = Light::Lucy {
            iterations: 20,
            gain: 1.0,
        };
        assert_eq!(lucy.work(0.7), (40, 400));
    }

    #[test]
    fn landwebers_kernel_is_its_iterations() {
        // Twenty of Landweber's iterations, `x += blur(y - blur(x))`
        // from `x = y`, against their kernel: the same plane, but for
        // what the kernel's seventeen taps a side cut off. A count
        // that is not whole is a kernel too.
        let (w, h) = (96, 80);
        for sigma in [0.5, 0.8] {
            let (_, soft) = blurred(w, h, sigma);
            let k = kernel(sigma);
            let mut x = soft.clone();
            for _ in 0..20 {
                let blurred = blur_plane(&x, w, h, &k);
                let residual: Vec<f32> = soft.iter().zip(&blurred).map(|(y, b)| y - b).collect();
                let back = blur_plane(&residual, w, h, &k);
                x.iter_mut().zip(&back).for_each(|(x, b)| *x += b);
            }
            let method = Light::Landweber {
                iterations: 20.0,
                half: 8,
            };
            let once = estimate(&soft, w, h, sigma, &method);
            let inside = |p: &[f32]| -> Vec<f32> {
                (24..h - 24)
                    .flat_map(|y| p[y * w + 24..y * w + w - 24].to_vec())
                    .collect()
            };
            let step = rms(&inside(&x), &inside(&soft));
            let apart = rms(&inside(&once), &inside(&x));
            assert!(apart < 0.03 * step, "at {sigma}: {apart} of {step}");
            let taps = landweber_kernel(sigma, 7.5, 4);
            assert!((taps.iter().sum::<f32>() - 1.0).abs() < 1e-5);
            assert!(taps.iter().all(|t| t.is_finite()) && taps[40] > 1.0);
        }
    }
}
