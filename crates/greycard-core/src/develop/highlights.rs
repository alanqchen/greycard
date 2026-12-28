//! Highlight reconstruction before the demosaic: "inpaint opposed".
//!
//! Ported from darktable's `src/iop/hlreconstruct/opposed.c` and the
//! shared `_calc_refavg` in `segbased.c` (darktable 4.0 onwards),
//! GPL-3.0-or-later, copyright the darktable developers. The algorithm
//! was developed by Hanno Schwalm with garagecoder and Iain of the G'MIC
//! team. The method and its constants are theirs; the buffers and the
//! threading are ours.
//!
//! The observation behind it: for a clipped photosite, the mean of the
//! two other colors in its 3x3 neighborhood (taken in cube-root space,
//! the "opposed" average) is a good estimate in most images, for small
//! speculars and large areas alike. A per-channel chrominance offset,
//! measured on unclipped photosites right next to the clipped ones, then
//! removes the color cast that plain averaging would leave.
//!
//! Runs on the white-balanced mosaic, where channel `c` saturates at its
//! gain times the frame's headroom over its white (one for most
//! cameras; see `crate::raw::Levels::headroom`). Nothing here decides
//! what to do with values above that afterwards; that is
//! [`super::develop`]'s ceiling.
//!
//! One departure: where every photosite in the 3x3 neighborhood is
//! clipped there is nothing to reconstruct from, and the opposed average
//! would leave a cast toward the highest-gain channel. The reference
//! leaves that to the tone mapper; this engine has none, so such
//! photosites go to neutral at the brightest channel's clip level.

use std::borrow::Cow;

use rayon::prelude::*;

use crate::error::{Error, Result};
use crate::raw::CfaPattern;

/// The reference treats a photosite this close to its clip level as
/// clipped, to catch sensors that soften just below saturation.
pub const CLIP_MAGIC: f32 = 0.987;
/// Photosites darker than this fraction of the clip level do not vote on
/// the chrominance offset.
const LOW_CLIP: f32 = 0.2;
/// Fewer votes than this and the offset is left at zero.
const MIN_VOTES: usize = 100;

/// What reconstruction found and did.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HighlightStats {
    /// Photosites at or above their channel's clip level.
    pub clipped: usize,
    /// The chrominance offset added to the opposed average, per channel.
    pub chrominance: [f32; 3],
    /// How many unclipped photosites near clipped ones voted, per channel.
    pub votes: [usize; 3],
}

/// Reconstruct clipped photosites. `samples` are one per pixel, levels
/// normalized and white balance applied; `clips` is the level at which
/// each channel is treated as saturated, normally the gains times
/// [`CLIP_MAGIC`]. Returns the new mosaic, or `samples` borrowed where
/// nothing is clipped, and what was measured.
pub fn inpaint_opposed<'a>(
    samples: &'a [f32],
    width: usize,
    height: usize,
    pattern: &CfaPattern,
    clips: [f32; 3],
) -> Result<(Cow<'a, [f32]>, HighlightStats)> {
    let mosaic = Mosaic::<false>::new(samples, width, height, pattern, clips, [f32::INFINITY; 3])?;
    let Some(Measured {
        stats,
        white,
        clipped,
    }) = mosaic.measure()
    else {
        return Ok((Cow::Borrowed(samples), mosaic.stats_unclipped()));
    };
    // A photosite under its clip is filled as it reads, so only the
    // blocks with a clipped one in them are visited.
    let mut out = samples.to_vec();
    out.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
        for &bx in &clipped[y / 3] {
            let x0 = 3 * bx as usize;
            for (x, o) in row.iter_mut().enumerate().skip(x0).take(3) {
                *o = mosaic.filled(x, y, &stats, white);
            }
        }
    });
    Ok((Cow::Owned(out), stats))
}

/// [`inpaint_opposed`] of the mosaic each of whose photosites is cut
/// at `cut` for its color, given only where it rebuilds: each
/// photosite at or over its clip and the value it takes, in index
/// order. Every other photosite of that mosaic is the cut sample.
/// What the develop with headroom reads the reconstruction without it
/// by, with no second mosaic made: to the bit what
/// [`inpaint_opposed`] makes of the cut mosaic there.
pub fn opposed_sites(
    samples: &[f32],
    width: usize,
    height: usize,
    pattern: &CfaPattern,
    clips: [f32; 3],
    cut: [f32; 3],
) -> Result<(Vec<(u32, f32)>, HighlightStats)> {
    let mosaic = Mosaic::<true>::new(samples, width, height, pattern, clips, cut)?;
    let Some(Measured {
        stats,
        white,
        clipped,
    }) = mosaic.measure()
    else {
        return Ok((Vec::new(), mosaic.stats_unclipped()));
    };
    let rows: Vec<Vec<(u32, f32)>> = (0..height)
        .into_par_iter()
        .map(|y| {
            clipped[y / 3]
                .iter()
                .flat_map(|&bx| 3 * bx as usize..(3 * bx as usize + 3).min(width))
                .filter(|&x| {
                    let c = mosaic.color(x, y);
                    mosaic.read(y * width + x, c) >= clips[c]
                })
                .map(|x| ((y * width + x) as u32, mosaic.filled(x, y, &stats, white)))
                .collect()
        })
        .collect();
    Ok((rows.concat(), stats))
}

/// The reference's dilation footprint: the full 3x3, then a ring out to
/// three blocks with the corners cut.
const DILATION: [(isize, isize); 45] = [
    (0, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
    (-2, -3),
    (-1, -3),
    (0, -3),
    (1, -3),
    (2, -3),
    (-3, -2),
    (-2, -2),
    (-1, -2),
    (0, -2),
    (1, -2),
    (2, -2),
    (3, -2),
    (-3, -1),
    (-2, -1),
    (2, -1),
    (3, -1),
    (-3, 0),
    (-2, 0),
    (2, 0),
    (3, 0),
    (-3, 1),
    (-2, 1),
    (2, 1),
    (3, 1),
    (-3, 2),
    (-2, 2),
    (-1, 2),
    (0, 2),
    (1, 2),
    (2, 2),
    (3, 2),
    (-2, 3),
    (-1, 3),
    (0, 3),
    (1, 3),
    (2, 3),
];

/// The opposed average at photosite `(x, y)` of color `c` in cube-root
/// space: per-channel means of the 3x3 neighborhood, cube-rooted, the
/// mean of the two other channels. Shared with [`super::segments`].
pub(crate) fn opposed_root(
    samples: &[f32],
    width: usize,
    height: usize,
    pattern: &CfaPattern,
    x: usize,
    y: usize,
    c: usize,
) -> f32 {
    let mut sum = [0.0f32; 3];
    let mut cnt = [0u32; 3];
    for ny in y.saturating_sub(1)..(y + 2).min(height) {
        for nx in x.saturating_sub(1)..(x + 2).min(width) {
            let k = pattern
                .color_at(ny, nx)
                .rgb_index()
                .expect("RGB pattern checked by the caller");
            sum[k] += samples[ny * width + nx].max(0.0);
            cnt[k] += 1;
        }
    }
    let mean = |k: usize| {
        if cnt[k] > 0 {
            (sum[k] / cnt[k] as f32).cbrt()
        } else {
            0.0
        }
    };
    0.5 * (mean((c + 1) % 3) + mean((c + 2) % 3))
}

/// Under one block in this many set, the dilation spreads each set
/// block rather than gathering for every block.
const SPARSE: usize = 8;

/// What [`Mosaic::measure`] finds on a mosaic with something clipped.
struct Measured {
    stats: HighlightStats,
    /// The level an all-clipped neighborhood takes.
    white: f32,
    /// Each row of 3x3 blocks' blocks with a clipped photosite in
    /// them, left to right.
    clipped: Vec<Vec<u32>>,
}

/// The mosaic with what the reconstruction needs to know about it.
/// `CUT` false reads the samples as they are, and the reads cost what
/// they did before there was a cut.
struct Mosaic<'a, const CUT: bool> {
    samples: &'a [f32],
    width: usize,
    height: usize,
    pattern: &'a CfaPattern,
    clips: [f32; 3],
    /// Each color's sample is read cut here: infinite for the mosaic
    /// as it is.
    cut: [f32; 3],
}

impl<'a, const CUT: bool> Mosaic<'a, CUT> {
    fn new(
        samples: &'a [f32],
        width: usize,
        height: usize,
        pattern: &'a CfaPattern,
        clips: [f32; 3],
        cut: [f32; 3],
    ) -> Result<Self> {
        if !pattern.is_rgb() {
            return Err(Error::Unsupported(format!(
                "highlight reconstruction needs an RGB pattern, got {pattern:?}"
            )));
        }
        if samples.len() != width * height {
            return Err(Error::Unsupported(format!(
                "{width}x{height} mosaic with {} samples",
                samples.len()
            )));
        }
        Ok(Self {
            samples,
            width,
            height,
            pattern,
            clips,
            cut,
        })
    }

    #[inline]
    fn color(&self, x: usize, y: usize) -> usize {
        self.pattern
            .color_at(y, x)
            .rgb_index()
            .expect("RGB pattern checked by the caller")
    }

    /// The sample at `i`, of color `c`, cut. A NaN passes as it is.
    #[inline]
    fn read(&self, i: usize, c: usize) -> f32 {
        let v = self.samples[i];
        if CUT && v > self.cut[c] {
            self.cut[c]
        } else {
            v
        }
    }

    /// What nothing clipped measures: no votes, no offset.
    fn stats_unclipped(&self) -> HighlightStats {
        HighlightStats::default()
    }

    /// The clipped count, the votes, and the chrominance offset, and
    /// the level an all-clipped neighborhood takes; `None` when nothing
    /// is clipped.
    fn measure(&self) -> Option<Measured> {
        let (width, height, clips) = (self.width, self.height, self.clips);
        let color = |x: usize, y: usize| self.color(x, y);

        // Clipped mask per channel on a grid of 3x3 blocks.
        let mw = width.div_ceil(3);
        let mh = height.div_ceil(3);
        let block = |x: usize, y: usize| (y / 3) * mw + x / 3;
        // A row of blocks at a time, in parallel; the count is a sum
        // of whole numbers, the same however the rows are shared.
        let mut mask = vec![[false; 3]; mw * mh];
        let clipped: usize = mask
            .par_chunks_mut(mw)
            .enumerate()
            .map(|(by, row)| {
                let mut n = 0;
                for y in 3 * by..(3 * by + 3).min(height) {
                    // The pattern's colors along this row, once.
                    let colors: Vec<usize> = (0..self.pattern.width.min(width))
                        .map(|x| color(x, y))
                        .collect();
                    let line = &self.samples[y * width..(y + 1) * width];
                    for (x, _) in line.iter().enumerate() {
                        let c = colors[x % colors.len()];
                        if self.read(y * width + x, c) >= clips[c] {
                            row[x / 3][c] = true;
                            n += 1;
                        }
                    }
                }
                n
            })
            .sum();
        if clipped == 0 {
            return None;
        }
        let mut stats = HighlightStats {
            clipped,
            ..Default::default()
        };

        // The blocks with a clipped photosite of any color, a row of
        // blocks at a time, left to right: what the passes below and
        // the fill visit, in the order a whole scan would.
        let any = |b: &[bool; 3]| b[0] || b[1] || b[2];
        let listed = |blocks: &[[bool; 3]]| -> Vec<Vec<u32>> {
            blocks
                .par_chunks(mw)
                .map(|row| {
                    (0..mw as u32)
                        .filter(|&bx| any(&row[bx as usize]))
                        .collect()
                })
                .collect()
        };
        let clipped_blocks = listed(&mask);
        let set: usize = clipped_blocks.iter().map(Vec::len).sum();

        // Dilate each channel's mask by about three blocks so the
        // photosites just outside the clipped area are found. A block
        // within three of the mosaic's edge keeps its own mask.
        let safe = |bx: usize, by: usize| bx >= 3 && by >= 3 && bx < mw - 3 && by < mh - 3;
        let dilated: Vec<[bool; 3]> = if set * SPARSE < mw * mh {
            // Few blocks set: each spreads itself over the footprint,
            // which reads the same from either end.
            let mut out = vec![[false; 3]; mw * mh];
            for (by, row) in clipped_blocks.iter().enumerate() {
                for &bx in row {
                    let bx = bx as usize;
                    let from = mask[by * mw + bx];
                    if !safe(bx, by) {
                        let o = &mut out[by * mw + bx];
                        for c in 0..3 {
                            o[c] |= from[c];
                        }
                    }
                    for &(dx, dy) in &DILATION {
                        let (tx, ty) = (bx as isize + dx, by as isize + dy);
                        if tx < 0 || ty < 0 || tx >= mw as isize || ty >= mh as isize {
                            continue;
                        }
                        let (tx, ty) = (tx as usize, ty as usize);
                        if safe(tx, ty) {
                            let o = &mut out[ty * mw + tx];
                            for c in 0..3 {
                                o[c] |= from[c];
                            }
                        }
                    }
                }
            }
            out
        } else {
            (0..mw * mh)
                .into_par_iter()
                .map(|i| {
                    let (bx, by) = (i % mw, i / mw);
                    if !safe(bx, by) {
                        return mask[i];
                    }
                    let mut out = [false; 3];
                    for (c, o) in out.iter_mut().enumerate() {
                        *o = DILATION.iter().any(|&(dx, dy)| {
                            mask[(by as isize + dy) as usize * mw + (bx as isize + dx) as usize][c]
                        });
                    }
                    out
                })
                .collect()
        };
        let near = listed(&dilated);

        // Chrominance offset: unclipped photosites near clipped ones,
        // the difference between what they read and what the opposed
        // average would have guessed. Each row sums its own in parallel
        // and the rows are added in order, so the offset is the same to
        // the bit however the threads shared them.
        let lo = clips.map(|c| LOW_CLIP * c);
        let rows = (0..height).into_par_iter().map(|y| {
            let mut sums = [0.0f64; 3];
            let mut votes = [0usize; 3];
            for &bx in &near[y / 3] {
                let x0 = 3 * bx as usize;
                for x in x0..(x0 + 3).min(width) {
                    let c = color(x, y);
                    let v = self.read(y * width + x, c);
                    if v > lo[c] && v < clips[c] && dilated[block(x, y)][c] {
                        let (ref_avg, _) = self.refavg(x, y, c);
                        sums[c] += f64::from(v - ref_avg);
                        votes[c] += 1;
                    }
                }
            }
            (sums, votes)
        });
        let (sums, votes) = super::sum::in_order(
            rows,
            ([0.0f64; 3], [0usize; 3]),
            |(mut s, mut v), (row_sums, row_votes)| {
                for c in 0..3 {
                    s[c] += row_sums[c];
                    v[c] += row_votes[c];
                }
                (s, v)
            },
        );
        for c in 0..3 {
            stats.votes[c] = votes[c];
            stats.chrominance[c] = if votes[c] > MIN_VOTES {
                (sums[c] / votes[c] as f64) as f32
            } else {
                0.0
            };
        }
        let white = clips.iter().copied().fold(0.0f32, f32::max) / CLIP_MAGIC;
        Some(Measured {
            stats,
            white,
            clipped: clipped_blocks,
        })
    }

    /// The photosite at `(x, y)` filled: never below what it reads, a
    /// neighborhood with nothing unclipped in it at neutral `white`;
    /// one under its clip as it reads.
    #[inline]
    fn filled(&self, x: usize, y: usize, stats: &HighlightStats, white: f32) -> f32 {
        let c = self.color(x, y);
        let v = self.read(y * self.width + x, c);
        if v >= self.clips[c] {
            let (ref_avg, all_clipped) = self.refavg(x, y, c);
            if all_clipped {
                white
            } else {
                v.max(ref_avg + stats.chrominance[c])
            }
        } else {
            v
        }
    }

    /// The opposed average at a photosite of color `c`: per-channel
    /// means of the 3x3 neighborhood in cube-root space, the mean of
    /// the two other channels, cubed back. Also reports whether every
    /// photosite in the neighborhood was clipped.
    #[inline]
    fn refavg(&self, x: usize, y: usize, c: usize) -> (f32, bool) {
        let mut sum = [0.0f32; 3];
        let mut cnt = [0u32; 3];
        let mut all_clipped = true;
        for ny in y.saturating_sub(1)..(y + 2).min(self.height) {
            for nx in x.saturating_sub(1)..(x + 2).min(self.width) {
                let k = self.color(nx, ny);
                let v = self.read(ny * self.width + nx, k);
                all_clipped &= v >= self.clips[k];
                sum[k] += v.max(0.0);
                cnt[k] += 1;
            }
        }
        let mean = |k: usize| {
            if cnt[k] > 0 {
                (sum[k] / cnt[k] as f32).cbrt()
            } else {
                0.0
            }
        };
        let root = match c {
            0 => 0.5 * (mean(1) + mean(2)),
            1 => 0.5 * (mean(0) + mean(2)),
            _ => 0.5 * (mean(0) + mean(1)),
        };
        (root * root * root, all_clipped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw::CfaColor;

    fn mosaic(width: usize, height: usize, f: impl Fn(usize, usize, usize) -> f32) -> Vec<f32> {
        let p = CfaPattern::rggb();
        (0..width * height)
            .map(|i| {
                let (x, y) = (i % width, i / width);
                f(x, y, p.color_at(y, x).rgb_index().unwrap())
            })
            .collect()
    }

    /// The rebuild with every pass over every photosite and block, as
    /// it was written first: what the passes that visit only the
    /// clipped neighborhoods are held to.
    fn whole_scan(
        samples: &[f32],
        width: usize,
        height: usize,
        clips: [f32; 3],
    ) -> (Vec<f32>, HighlightStats) {
        let p = CfaPattern::rggb();
        let m =
            Mosaic::<false>::new(samples, width, height, &p, clips, [f32::INFINITY; 3]).unwrap();
        let (mw, mh) = (width.div_ceil(3), height.div_ceil(3));
        let mut mask = vec![[false; 3]; mw * mh];
        let mut clipped = 0;
        for y in 0..height {
            for x in 0..width {
                let c = m.color(x, y);
                if samples[y * width + x] >= clips[c] {
                    mask[(y / 3) * mw + x / 3][c] = true;
                    clipped += 1;
                }
            }
        }
        if clipped == 0 {
            return (samples.to_vec(), HighlightStats::default());
        }
        let mut stats = HighlightStats {
            clipped,
            ..Default::default()
        };
        let dilated: Vec<[bool; 3]> = (0..mw * mh)
            .map(|i| {
                let (bx, by) = (i % mw, i / mw);
                if !(bx >= 3 && by >= 3 && bx < mw - 3 && by < mh - 3) {
                    return mask[i];
                }
                let mut out = [false; 3];
                for (c, o) in out.iter_mut().enumerate() {
                    *o = DILATION.iter().any(|&(dx, dy)| {
                        mask[(by as isize + dy) as usize * mw + (bx as isize + dx) as usize][c]
                    });
                }
                out
            })
            .collect();
        let lo = clips.map(|c| LOW_CLIP * c);
        let mut sums = [0.0f64; 3];
        let mut votes = [0usize; 3];
        for y in 0..height {
            let mut row = [0.0f64; 3];
            for x in 0..width {
                let c = m.color(x, y);
                let v = samples[y * width + x];
                if v > lo[c] && v < clips[c] && dilated[(y / 3) * mw + x / 3][c] {
                    row[c] += f64::from(v - m.refavg(x, y, c).0);
                    votes[c] += 1;
                }
            }
            for c in 0..3 {
                sums[c] += row[c];
            }
        }
        for c in 0..3 {
            stats.votes[c] = votes[c];
            if votes[c] > MIN_VOTES {
                stats.chrominance[c] = (sums[c] / votes[c] as f64) as f32;
            }
        }
        let white = clips.iter().copied().fold(0.0f32, f32::max) / CLIP_MAGIC;
        let out = (0..width * height)
            .map(|i| m.filled(i % width, i / width, &stats, white))
            .collect();
        (out, stats)
    }

    /// Visiting only the clipped neighborhoods rebuilds, to the bit,
    /// what a scan of every photosite does: with a speck clipped and
    /// with half the mosaic, at the edges, and on a mosaic whose sides
    /// are no multiple of a block.
    #[test]
    fn the_clipped_neighborhoods_alone_rebuild_what_a_whole_scan_does() {
        let clips = [0.9f32; 3];
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 40) as f32 / (1u64 << 24) as f32
        };
        for (w, h, share) in [
            (64, 47, 0.02f32),
            (131, 100, 0.005),
            (200, 151, 0.02),
            (97, 98, 0.3),
            (90, 120, 0.7),
            (8, 7, 0.2),
        ] {
            let noise: Vec<f32> = (0..w * h).map(|_| next()).collect();
            let picks: Vec<f32> = (0..w * h).map(|_| next()).collect();
            // Clipped in clumps, so some neighborhoods are clipped
            // whole, and at the corners, where a block keeps its own
            // mask.
            let samples: Vec<f32> = (0..w * h)
                .map(|i| {
                    let (x, y) = (i % w, i / w);
                    let clump = picks[(y / 4) * w + x / 4] < share;
                    let corner = (x < 5 || x + 5 >= w) && (y < 5 || y + 5 >= h);
                    if clump || (corner && share > 0.01) {
                        1.0
                    } else {
                        0.1 + 0.75 * noise[i]
                    }
                })
                .collect();
            let (want, want_stats) = whole_scan(&samples, w, h, clips);
            let (got, got_stats) =
                inpaint_opposed(&samples, w, h, &CfaPattern::rggb(), clips).unwrap();
            assert!(
                want_stats.clipped > 0,
                "{w}x{h} at {share}: nothing clipped"
            );
            assert_eq!(got_stats, want_stats, "{w}x{h} at {share}");
            assert!(
                got.iter()
                    .zip(&want)
                    .all(|(a, b)| a.to_bits() == b.to_bits()),
                "{w}x{h} at {share}"
            );
        }
    }

    /// The sites read through a cut are, to the bit, what the opposed
    /// rebuild makes of the mosaic cut there, and every other photosite
    /// of it is the cut sample: no second mosaic needed.
    #[test]
    fn the_sites_through_a_cut_are_the_cut_mosaics_rebuild() {
        let (w, h) = (90, 72);
        let cfa = mosaic(w, h, |x, y, c| {
            let ramp = 0.3 + 1.6 * x as f32 / w as f32 + 0.03 * ((x * 7 + y * 5) % 9) as f32;
            ramp * [1.9, 1.0, 2.6][c] * [0.6, 1.0, 0.4][c]
        });
        let gains = [1.9f32, 1.0, 2.6];
        let clips = gains.map(|g| g * CLIP_MAGIC);
        let p = CfaPattern::rggb();
        let cut: Vec<f32> = (0..w * h)
            .map(|i| {
                let c = p.color_at(i / w, i % w).rgb_index().unwrap();
                cfa[i].min(gains[c])
            })
            .collect();
        assert!(cfa.iter().zip(&cut).any(|(a, b)| a != b));
        let (want, want_stats) = inpaint_opposed(&cut, w, h, &p, clips).unwrap();
        let (sites, stats) = opposed_sites(&cfa, w, h, &p, clips, gains).unwrap();
        assert_eq!(stats, want_stats);
        assert!(sites.len() > 100, "{} sites", sites.len());
        assert!(stats.chrominance.iter().any(|&c| c != 0.0), "{stats:?}");
        let mut made = cut.clone();
        for &(i, v) in &sites {
            made[i as usize] = v;
        }
        assert!(
            made.iter()
                .zip(want.iter())
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        assert!(sites.windows(2).all(|s| s[0].0 < s[1].0));
        // Nothing at the clip, no sites.
        let dim: Vec<f32> = cfa.iter().map(|v| v * 0.1).collect();
        assert!(
            opposed_sites(&dim, w, h, &p, clips, gains)
                .unwrap()
                .0
                .is_empty()
        );
    }

    #[test]
    fn dilation_footprint_matches_the_reference_shape() {
        assert_eq!(DILATION.len(), 45);
        let mut seen = std::collections::HashSet::new();
        for d in DILATION {
            assert!(seen.insert(d), "{d:?} twice");
            assert!(d.0.abs() <= 3 && d.1.abs() <= 3);
            assert!(d.0.abs() + d.1.abs() < 6, "corner {d:?} should be cut");
        }
    }

    #[test]
    fn unclipped_images_pass_through() {
        let cfa = mosaic(30, 30, |x, _, c| {
            [0.6, 0.9, 0.4][c] * (0.5 + x as f32 / 60.0)
        });
        let (out, stats) =
            inpaint_opposed(&cfa, 30, 30, &CfaPattern::rggb(), [2.0, 1.0, 2.0]).unwrap();
        assert!(matches!(out, Cow::Borrowed(_)), "a copy of the frame");
        assert_eq!(out, cfa);
        assert_eq!(stats.clipped, 0);
    }

    #[test]
    fn clipped_green_takes_the_opposed_average() {
        // Gains (2, 1, 2): red and blue at 1.2 are unclipped, green sits at
        // its clip of 1.0. No unclipped green anywhere, so no offset.
        let cfa = mosaic(30, 30, |_, _, c| [1.2, 1.0, 1.2][c]);
        let (out, stats) =
            inpaint_opposed(&cfa, 30, 30, &CfaPattern::rggb(), [2.0, 1.0, 2.0]).unwrap();
        assert_eq!(stats.clipped, 450);
        assert_eq!(stats.chrominance, [0.0; 3]);
        for (i, v) in out.iter().enumerate() {
            assert!((v - 1.2).abs() < 1e-4, "{i}: {v}");
        }
    }

    #[test]
    fn fully_clipped_neighborhoods_go_to_neutral_at_the_ceiling() {
        let gains = [2.0f32, 1.0, 4.0];
        let clips = gains.map(|g| g * CLIP_MAGIC);
        let cfa = mosaic(30, 30, |_, _, c| gains[c]);
        let (out, _) = inpaint_opposed(&cfa, 30, 30, &CfaPattern::rggb(), clips).unwrap();
        assert!(
            out.iter().all(|v| (v - 4.0).abs() < 1e-5),
            "{:?}",
            &out[..8]
        );
        let cfa = mosaic(4, 4, |_, _, c| gains[c]);
        let (out, _) = inpaint_opposed(&cfa, 4, 4, &CfaPattern::rggb(), clips).unwrap();
        assert!(out.iter().all(|v| (v - 4.0).abs() < 1e-5), "{out:?}");
    }

    #[test]
    fn chrominance_offset_is_measured_next_to_the_clipped_area() {
        // A ramp in red and blue; green is always red minus 0.1 but clips
        // at 1.0 on the right. The offset should come out near -0.1 and the
        // reconstructed green should follow the ramp.
        let (w, h) = (120, 60);
        let ramp = |x: usize| 0.6 + 0.8 * x as f32 / (w - 1) as f32;
        let cfa = mosaic(w, h, |x, _, c| match c {
            1 => (ramp(x) - 0.1).min(1.0),
            _ => ramp(x),
        });
        let (out, stats) =
            inpaint_opposed(&cfa, w, h, &CfaPattern::rggb(), [2.0, 1.0, 2.0]).unwrap();
        assert!(stats.votes[1] > MIN_VOTES, "{:?}", stats.votes);
        assert!(
            (stats.chrominance[1] + 0.1).abs() < 0.02,
            "{:?}",
            stats.chrominance
        );
        let p = CfaPattern::rggb();
        for y in 10..h - 10 {
            for x in w - 20..w - 5 {
                if p.color_at(y, x) != CfaColor::Green {
                    continue;
                }
                let want = ramp(x) - 0.1;
                let got = out[y * w + x];
                assert!((got - want).abs() < 0.03, "({x},{y}) got {got} want {want}");
            }
        }
    }
}
