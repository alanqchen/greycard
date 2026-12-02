//! The view below 1:1 from the picture's reduced levels: an
//! experiment, off unless `GREYCARD_VIEW_MIPS` is set. In place of
//! [`minify`](super::minify)'s taps of the whole picture, the shader
//! reads the same footprint from a chain of halved pictures
//! (`greycard_gpu::levels`), blending the two levels about the one the
//! zoom asks for, so the level changes without a step as the zoom
//! does. The source and the sharpen's delta have levels; the Detail
//! bands and the range masks' picture keep the taps.
//!
//! The levels are made on the first draw below 1:1 of a picture, not
//! when it lands, so a view at 1:1 or closer never makes them.

use greycard_gpu::levels::Levels;
use greycard_gpu::wgpu as gpu;

#[cfg(test)]
use greycard_core::image::WorkingImage;

/// The environment's switch: any value but `0` turns the levels on.
pub const SWITCH: &str = "GREYCARD_VIEW_MIPS";

/// How the levels are read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelsMode {
    /// Taps a side over a target pixel, each of both levels: at most
    /// the taps the view takes without levels.
    pub taps: u32,
    /// Added to the level the zoom asks for: under zero reads a finer
    /// level, sharper and nearer aliasing.
    pub bias: f32,
}

impl LevelsMode {
    /// The view's own four taps a side: down to a quarter the level is
    /// the picture itself and the draw is the one without levels, to
    /// the byte; further out, where those taps leave gaps, they read a
    /// level they cover. Fewer taps draw faster and softer
    /// (`raw_speed mips` measures both).
    pub const DEFAULT: Self = Self { taps: 4, bias: 0.0 };

    /// The mode the environment asks for, none without the switch.
    pub fn from_env() -> Option<Self> {
        let on = std::env::var_os(SWITCH).is_some_and(|v| !v.is_empty() && v != "0");
        on.then_some(Self::DEFAULT)
    }

    /// The taps a side and the level a view at `zoom` reads, of a
    /// texture holding the picture reduced by `k`, where the view
    /// takes `taps` a side without levels: the level at which a tap's
    /// cell is one texel across, so between it and the next a cell is
    /// one to two texels and the bilinear reads all of it.
    pub fn level(&self, zoom: f32, k: u32, taps: u32) -> (u32, f32) {
        let n = self.taps.clamp(1, taps.max(1));
        let cell = 1.0 / (n as f32 * zoom.max(1e-6) * k.max(1) as f32);
        (n, (cell.log2() + self.bias).max(0.0))
    }
}

/// A texture's reduced levels, and the texture they are of, to know
/// it again.
pub(super) type Made = Option<(gpu::Texture, gpu::Texture)>;

/// What the renderer holds for the levels.
pub(super) struct Held {
    pub(super) mode: Option<LevelsMode>,
    /// The passes that make them, made with the first levels.
    passes: Option<Levels>,
    pub(super) source: Made,
    pub(super) sharpen: Made,
    /// A texel of nothing, bound where there are no levels.
    pub(super) none: gpu::Texture,
}

impl Held {
    pub(super) fn new(device: &gpu::Device) -> Self {
        Self {
            mode: LevelsMode::from_env(),
            passes: None,
            source: None,
            sharpen: None,
            none: device.create_texture(&gpu::TextureDescriptor {
                label: Some("no levels"),
                size: gpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: gpu::TextureFormat::R16Float,
                usage: gpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            }),
        }
    }

    /// `made` as the levels of `of`: kept where it already is, made
    /// otherwise, none where `of` has no reduced level.
    fn sync(
        passes: &mut Option<Levels>,
        device: &gpu::Device,
        queue: &gpu::Queue,
        made: &mut Made,
        of: Option<&gpu::Texture>,
    ) {
        let Some(of) = of else {
            *made = None;
            return;
        };
        if made.as_ref().is_some_and(|(held, _)| held == of) {
            return;
        }
        let passes = passes.get_or_insert_with(|| Levels::new(device));
        *made = passes
            .make(device, queue, of)
            .map(|levels| (of.clone(), levels));
    }

    /// The levels of `of` if they are made.
    pub(super) fn of<'a>(made: &'a Made, of: &gpu::Texture) -> Option<&'a gpu::Texture> {
        made.as_ref()
            .filter(|(held, _)| held == of)
            .map(|(_, levels)| levels)
    }
}

impl super::Renderer {
    /// Read the view below 1:1 from the picture's reduced levels, or
    /// with `None` from the picture's own taps, as it is without the
    /// switch.
    pub fn set_levels(&mut self, mode: Option<LevelsMode>) {
        if self.levels.mode != mode {
            self.levels.mode = mode;
            self.redraw = true;
        }
    }

    /// The bytes the levels made so far hold on the device.
    pub fn levels_bytes(&self) -> u64 {
        [&self.levels.source, &self.levels.sharpen]
            .into_iter()
            .flatten()
            .map(|(of, levels)| {
                let texel = if levels.format() == gpu::TextureFormat::R16Float {
                    2
                } else {
                    8
                };
                greycard_gpu::levels::bytes(of.width(), of.height(), texel)
            })
            .sum()
    }

    /// The levels a draw at `zoom` reads, made if they are not: the
    /// developed source's, and the sharpen's delta's where there is
    /// one. Let go with the switch off.
    pub(super) fn sync_levels(&mut self, zoom: f32) {
        if self.levels.mode.is_none() {
            self.levels.source = None;
            self.levels.sharpen = None;
            return;
        }
        if zoom >= 1.0 {
            return;
        }
        let source = self.source.as_ref().filter(|_| !self.encoded);
        let held = &mut self.levels;
        Held::sync(
            &mut held.passes,
            &self.device,
            &self.queue,
            &mut held.source,
            source,
        );
        let delta = (source.is_some() && self.detail_clip[3] != 0.0).then_some(&self.sharpen);
        Held::sync(
            &mut held.passes,
            &self.device,
            &self.queue,
            &mut held.sharpen,
            delta,
        );
    }
}

/// The reference's levels of `image`: itself, then each halved from
/// the one above as the device halves it, to half floats.
#[cfg(test)]
pub fn chain(image: &WorkingImage) -> Vec<WorkingImage> {
    let round = |v: f32| half::f16::from_f32(v).to_f32();
    let mut out = vec![image.clone()];
    for _ in 0..greycard_gpu::levels::count(image.width as u32, image.height as u32) {
        let above = out.last().expect("one");
        let (data, width, height) =
            greycard_gpu::levels::halve(&above.data, above.width, above.height, 3, round);
        out.push(WorkingImage {
            width,
            height,
            data,
        });
    }
    out
}

/// The shader's `levels_mean`: the mean over the target pixel at `at`
/// of `n` by `n` taps, each the blend of the two whole levels about
/// `level`, read by the sampler's bilinear at the tap's source
/// position divided by the level's two to its power.
#[cfg(test)]
pub fn levels_mean(
    chain: &[WorkingImage],
    at: (f32, f32),
    n: u32,
    level: f32,
    to_source: impl Fn((f32, f32)) -> (f32, f32),
) -> [f32; 3] {
    let level = level.clamp(0.0, (chain.len() - 1) as f32);
    let (lower, share) = (level.floor() as usize, level.fract());
    let tap = |l: usize, (x, y): (f32, f32)| {
        let by = (1u32 << l) as f32;
        super::minify::bilinear(&chain[l], (x / by, y / by))
    };
    let mut acc = [0.0f32; 3];
    let mut count = 0.0f32;
    for (dx, dy) in super::minify::offsets(n) {
        let s = to_source((at.0 + dx, at.1 + dy));
        let mut t = tap(lower, s);
        if share > 0.0 {
            let next = tap(lower + 1, s);
            for c in 0..3 {
                t[c] += (next[c] - t[c]) * share;
            }
        }
        for c in 0..3 {
            acc[c] += t[c];
        }
        count += 1.0;
    }
    acc.map(|v| v / count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_level_is_where_a_taps_cell_is_a_texel() {
        let mode = LevelsMode { taps: 2, bias: 0.0 };
        // A pixel four source pixels across, two taps: cells of two,
        // a texel of level one.
        assert_eq!(mode.level(0.25, 1, 4), (2, 1.0));
        assert_eq!(LevelsMode::DEFAULT.level(0.25, 1, 4), (4, 0.0));
        // The same picture up reduced by two: the texture's own texels.
        assert_eq!(mode.level(0.25, 2, 4), (2, 0.0));
        // Never under the picture itself, never more taps than the view's.
        assert_eq!(mode.level(0.75, 1, 2), (2, 0.0));
        assert_eq!(mode.level(0.25, 1, 1), (1, 2.0));
        let one = LevelsMode {
            taps: 1,
            bias: -0.5,
        };
        assert_eq!(one.level(0.125, 1, 4), (1, 2.5));
    }
}
