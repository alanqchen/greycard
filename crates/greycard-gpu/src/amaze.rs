//! AMaZE on the GPU: `greycard_core::develop::amaze::demosaic_amaze`
//! with the same tiles, the same passes, and the same order of
//! operations, in `amaze.wgsl`. The reference is our port of
//! RawTherapee's `rtengine/amaze_demosaic_RT.cc` (GPL-3.0-or-later,
//! copyright (c) 2008-2010 Emil Martinec, optimized for speed by Ingo
//! Weyrich, incorporating ideas of Luis Sanz Rodríguez and Paul Lee);
//! the algorithm and its constants are theirs.
//!
//! The reference's output depends on its tiles (a pass reads as zero
//! the cells it never wrote near a tile's edge, and the Nyquist box is
//! a tile's own), so we keep them: every plane is a 160x160 block a
//! tile, a row of tiles at a time (more when the picture is narrow),
//! and the batch's interior comes back as a band of whole picture rows.
//! The planes are spread over four storage bindings so none passes the
//! default 128 MB a binding: 2.5 MB a tile in all, 115 MB a row of
//! tiles at 6000 pixels across. The ceiling, the outer ring of three
//! pixels (bilinear, as the reference's), and frames too small for a
//! tile are the reference's own functions on the CPU; the ring goes up
//! packed and a last pass writes it into each band, so the result on
//! the device is whole and the AMaZE dual blends into it there.
//!
//! Every buffer is made for a call and reused across its batches, as
//! the other ops here do: about 400 MB on the device at 45 MP. A
//! device that cannot make them reports it in the error scope, which
//! comes back as [`Error::Gpu`] for the caller to fall back on the CPU.

use greycard_core::develop::amaze::{MARGIN, TS, border_ring, ceiling};
use greycard_core::develop::demosaic_bilinear;
use greycard_core::develop::rcd::is_bayer;
use greycard_core::raw::CfaPattern;

use crate::demosaic::Frame;
use crate::plumbing::{
    SAMPLED, STORAGE_BUFFER, STORAGE_BUFFER_READ, Uniforms, groups, layout, pipeline, uniform,
};
use crate::working::Target;
use crate::{Context, Error, Result};

/// The shader's uniform, laid out as WGSL lays it out.
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    size: [u32; 2],
    tiles_across: u32,
    first_tile: u32,
    count: u32,
    band_y0: u32,
    ceiling: f32,
    /// Not zero: the kernels as they were before they were made faster.
    before: u32,
    colors: [u32; 4],
}

const _: () = assert!(std::mem::size_of::<Params>() == 48);

/// The planes the shader keeps a tile, the most that share a binding,
/// and how many each binding holds.
const PLANES: u64 = 24;
const PER_BINDING: u64 = 7;
const HELD: [u64; 4] = [7, 7, 5, 5];
const _: () = assert!(HELD[0] + HELD[1] + HELD[2] + HELD[3] == PLANES);
/// What each binding held for the kernels of the first pass over their
/// speed, which kept a plane for each value a pass now works for
/// itself.
const HELD_BY_PASS_ONE: [u64; 4] = [7, 7, 7, 6];
/// Floats a tile's plane.
const CELLS: u64 = (TS * TS) as u64;
/// The tile interior's side, the step between tiles.
const STEP: usize = TS - 2 * MARGIN;

/// The kernels in the order they run, and the shape of their dispatch.
const KERNELS: [(&str, Shape); 16] = [
    ("init", Shape::Cells),
    ("gradients", Shape::Cells),
    ("differences", Shape::Cells),
    ("choose", Shape::Walks),
    ("weights", Shape::Cells),
    ("nyquist_majority", Shape::Cells),
    ("nyquist_area", Shape::Cells),
    ("green_at_chroma", Shape::Tiles),
    ("curvature", Shape::Cells),
    ("refine", Shape::Cells),
    ("diagonals", Shape::Cells),
    ("chroma_diagonal", Shape::Cells),
    ("diagonal_weight", Shape::Tiles),
    ("green_again", Shape::Cells),
    ("other_chroma", Shape::Cells),
    ("output", Shape::Cells),
];

/// The threads of a workgroup of `choose` (the shader's `WALKERS`).
const WALKERS: u32 = 16;

/// The same as the first pass over their speed left them.
const KERNELS_OF_PASS_ONE: [(&str, Shape); 19] = [
    ("init", Shape::Cells),
    ("gradients", Shape::Cells),
    ("differences", Shape::Cells),
    ("choose", Shape::Lines),
    ("disagreement", Shape::Cells),
    ("weights", Shape::Cells),
    ("nyquist_test", Shape::Cells),
    ("nyquist_majority", Shape::Cells),
    ("nyquist_area", Shape::Cells),
    ("green_at_chroma", Shape::Tiles),
    ("curvature", Shape::Cells),
    ("refine", Shape::Cells),
    ("diagonals", Shape::Cells),
    ("chroma_diagonal", Shape::Cells),
    ("diagonal_weight", Shape::Tiles),
    ("green_again", Shape::Cells),
    ("other_chroma", Shape::Cells),
    ("output", Shape::Cells),
    ("border", Shape::Band),
];

#[derive(Clone, Copy)]
enum Shape {
    /// A thread a cell, 16x16 groups, z the tile.
    Cells,
    /// A thread a row (group x 0) or a column (group x 1), y the tile.
    Lines,
    /// As `Lines`, [`WALKERS`] threads a group: the group's x is twice
    /// the group along the rows or columns, and one more for columns.
    Walks,
    /// A workgroup a tile.
    Tiles,
    /// A thread a pixel of the batch's band, 16x16 groups.
    Band,
}

/// The op's pipelines, built once per device.
pub(crate) struct Pipelines {
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    kernels: Vec<Kernel>,
    /// The kernels as the first pass over their speed left them
    /// (`pass_one/amaze.wgsl`), built when first asked for.
    pass_one: std::sync::OnceLock<Vec<Kernel>>,
}

/// A kernel: its name, for the probe, its pipeline, and its dispatch.
type Kernel = (&'static str, wgpu::ComputePipeline, Shape);

fn kernels(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    label: &str,
    source: &str,
    names: &[(&'static str, Shape)],
) -> Vec<Kernel> {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    names
        .iter()
        .map(|&(entry, shape)| (entry, pipeline(device, &module, layout, entry), shape))
        .collect()
}

impl Pipelines {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let layout = layout(
            device,
            "amaze",
            &[
                uniform(true),
                SAMPLED,
                STORAGE_BUFFER,
                STORAGE_BUFFER,
                STORAGE_BUFFER,
                STORAGE_BUFFER,
                STORAGE_BUFFER,
                STORAGE_BUFFER,
                STORAGE_BUFFER_READ,
            ],
        );
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("amaze"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        Self {
            kernels: kernels(device, &pl, "amaze", &source(), &KERNELS),
            pass_one: std::sync::OnceLock::new(),
            layout,
            pipeline_layout: pl,
        }
    }

    /// The kernels of a pass over their speed: the first's are these
    /// under `P.before`.
    fn set(&self, device: &wgpu::Device, of: crate::DemosaicKernels) -> &[Kernel] {
        match of {
            crate::DemosaicKernels::Now => &self.kernels,
            _ => self.pass_one.get_or_init(|| {
                kernels(
                    device,
                    &self.pipeline_layout,
                    "amaze, pass one",
                    include_str!("pass_one/amaze.wgsl"),
                    &KERNELS_OF_PASS_ONE,
                )
            }),
        }
    }
}

/// The cells of a walk of `choose` a block: read together, worked in
/// hand, and written together.
const WALK_BLOCK: usize = 8;

/// The shader, with the blocks of `walk` written out.
fn source() -> String {
    include_str!("amaze.wgsl").replace("//#walk_blocks", &walk_blocks(WALK_BLOCK))
}

/// `walk`'s cells `cells` at a time, as WGSL: what the block's cells
/// read ahead of them loaded first, each cell worked from values in
/// hand in the walk's order, and the results stored after. A cell
/// reads only cells no cell of its block has yet rewritten but the one
/// two back, which it has in hand, so the block is the walk a cell at
/// a time. A thread waits on memory once a block in place of once a
/// cell, which is where the walk's time went.
fn walk_blocks(cells: usize) -> String {
    use std::fmt::Write;
    assert!(
        cells >= 2 && cells.is_multiple_of(2),
        "the color alternates"
    );
    let mut out = String::new();
    let mut line = |text: String| writeln!(out, "        {text}").expect("writing to a string");
    // The difference as it was, the alternative, and the cfa, `t`
    // cells on from the block's first; the difference as rewritten.
    let was = |t: usize| match t {
        0 => "d_0".to_string(),
        1 => "d_1".to_string(),
        t => format!("d{t}"),
    };
    let alt = |t: isize| match t {
        -2 => "a_m2".to_string(),
        -1 => "a_m1".to_string(),
        0 => "a_0".to_string(),
        1 => "a_1".to_string(),
        t => format!("a{t}"),
    };
    let cfa = |t: isize| match t {
        -1 => "s_m1".to_string(),
        0 => "s_0".to_string(),
        t => format!("s{t}"),
    };
    let now = |t: isize| match t {
        -2 => "d_m2".to_string(),
        -1 => "d_m1".to_string(),
        t => format!("out{t}"),
    };
    for t in 2..cells + 2 {
        line(format!("let d{t} = s0[cd + o + {t}u * step];"));
        line(format!("let a{t} = s1[alt + o + {t}u * step];"));
    }
    for t in 1..=cells {
        line(format!("let s{t} = s0[cfa + o + {t}u * step];"));
    }
    for k in 0..cells as isize {
        let green = if k % 2 == 0 { "green" } else { "!green" };
        line(format!(
            "let out{k} = chosen({}, {}, {}, {}, {}, {}, {green}, {}, {}, {});",
            now(k - 2),
            was(k as usize),
            was(k as usize + 2),
            alt(k - 2),
            alt(k),
            alt(k + 2),
            cfa(k),
            cfa(k - 1),
            cfa(k + 1),
        ));
    }
    for k in 0..cells {
        line(format!("s0[cd + o + {k}u * step] = out{k};"));
    }
    let n = cells as isize;
    for (name, value) in [
        ("d_m2", now(n - 2)),
        ("d_m1", now(n - 1)),
        ("d_0", was(cells)),
        ("d_1", was(cells + 1)),
        ("a_m2", alt(n - 2)),
        ("a_m1", alt(n - 1)),
        ("a_0", alt(n)),
        ("a_1", alt(n + 1)),
        ("s_m1", cfa(n - 1)),
        ("s_0", cfa(n)),
    ] {
        line(format!("{name} = {value};"));
    }
    line(format!("o += {cells}u * step;"));
    format!("    for (; j + {cells} <= n; j += {cells}) {{\n{out}    }}")
}

/// The bytes of planes a binding may hold in a batch, about: one row
/// of tiles always, more while they fit.
const BATCH_BINDING_BYTES: u64 = 48 << 20;

/// What the pacing learns AMaZE's speed under: seconds a tile, every
/// kernel over it.
const TILE: &str = "amaze: a tile";

impl Context {
    /// [`greycard_core::develop::amaze::demosaic_amaze`] on the GPU:
    /// the same signature and contract, the mosaic uploaded, demosaiced
    /// and read back, RGB interleaved. A pattern that is not 2x2 Bayer
    /// or a picture larger than the device takes is
    /// [`Error::Unsupported`]; a device error is [`Error::Gpu`].
    pub fn demosaic_amaze(
        &self,
        samples: &[f32],
        width: usize,
        height: usize,
        pattern: &CfaPattern,
    ) -> Result<Vec<f32>> {
        self.demosaic_amaze_in_batches(samples, width, height, pattern, None)
    }

    /// [`Context::demosaic_amaze`] a given number of tile rows a batch:
    /// for the tests, which check that the batches meet without a seam.
    #[doc(hidden)]
    pub fn demosaic_amaze_in_batches(
        &self,
        samples: &[f32],
        width: usize,
        height: usize,
        pattern: &CfaPattern,
        tile_rows: Option<usize>,
    ) -> Result<Vec<f32>> {
        let out = self.amaze_to(samples, width, height, pattern, tile_rows, None, None, true)?;
        Ok(out.expect("read back as asked"))
    }

    /// AMaZE's result into `target`'s picture, nothing read back.
    pub(crate) fn amaze_alone_to(
        &self,
        samples: &[f32],
        width: usize,
        height: usize,
        pattern: &CfaPattern,
        target: &Target,
    ) -> Result<()> {
        self.amaze_to(
            samples,
            width,
            height,
            pattern,
            None,
            None,
            Some(target),
            false,
        )
        .map(drop)
    }

    /// AMaZE's batches for the dual at most `rows` rows of tiles (none:
    /// as many as fit), for a test of the copies into the device's
    /// frame from every batch on a small frame.
    #[doc(hidden)]
    pub fn limit_amaze_dual_batches(&self, rows: Option<usize>) {
        self.amaze_dual_tile_rows
            .store(rows.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
    }

    /// AMaZE's result into `frame` on the device, for the dual's blend
    /// to start from without a trip through the host, and read back
    /// as well where `read_back` asks (the automatic threshold's
    /// search reads it there). Run within the caller's error scope,
    /// where `frame` was made, with a scope of its own nested inside
    /// for AMaZE's buffers.
    pub(crate) fn amaze_into_frame(
        &self,
        samples: &[f32],
        width: usize,
        height: usize,
        pattern: &CfaPattern,
        frame: &Frame,
        read_back: bool,
    ) -> Result<Option<Vec<f32>>> {
        let tile_rows = match self
            .amaze_dual_tile_rows
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            0 => None,
            r => Some(r),
        };
        self.amaze_to(
            samples,
            width,
            height,
            pattern,
            tile_rows,
            Some(frame),
            None,
            read_back,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn amaze_to(
        &self,
        samples: &[f32],
        width: usize,
        height: usize,
        pattern: &CfaPattern,
        tile_rows: Option<usize>,
        frame: Option<&Frame>,
        working: Option<&Target>,
        read_back: bool,
    ) -> Result<Option<Vec<f32>>> {
        if !is_bayer(pattern) {
            return Err(Error::Unsupported(format!(
                "AMaZE needs a 2x2 Bayer pattern, got {pattern}"
            )));
        }
        assert_eq!(samples.len(), width * height, "one sample a pixel");
        if width < 2 * MARGIN + 2 || height < 2 * MARGIN + 2 {
            // Too small for a tile: the reference's own bilinear, put
            // on the device as it is where a frame asks for it.
            let out = demosaic_bilinear(samples, width, height, pattern);
            if let Some(frame) = frame {
                frame.upload(&self.queue, &out);
                self.count_demosaic_traffic(false, frame.bytes());
            }
            if let Some(target) = working {
                let frame = self.demosaic_frame(width, height);
                frame.upload(&self.queue, &out);
                self.frame_into_working(&frame, width, height, target);
            }
            return Ok(read_back.then_some(out));
        }
        let (w, h) = self.fits(width, height)?;
        let ceiling = crate::probe::time("host: the ceiling", 0, || ceiling(samples));
        let ring = crate::probe::time("host: the border ring", 0, || {
            border_ring(samples, width, height, pattern)
        });
        let color = |r, c| {
            pattern
                .color_at(r, c)
                .rgb_index()
                .expect("a Bayer pattern is RGB") as u32
        };
        let params = Params {
            size: [w, h],
            tiles_across: width.div_ceil(STEP) as u32,
            ceiling,
            before: u32::from(self.demosaic_unoptimized()),
            colors: [color(0, 0), color(0, 1), color(1, 0), color(1, 1)],
            ..Default::default()
        };
        self.scoped("demosaicing with AMaZE", || {
            self.amaze_unscoped(samples, &ring, params, tile_rows, frame, working, read_back)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn amaze_unscoped(
        &self,
        samples: &[f32],
        ring: &[f32],
        params: Params,
        tile_rows: Option<usize>,
        frame: Option<&Frame>,
        working: Option<&Target>,
        read_back: bool,
    ) -> Result<Option<Vec<f32>>> {
        let pipelines = self.amaze_pipelines()?;
        let level = self.demosaic_kernels();
        let kernels = pipelines.set(&self.device, level);
        let [w, h] = params.size;
        let (width, height) = (w as usize, h as usize);
        let across = params.tiles_across as u64;
        let down = height.div_ceil(STEP);
        let held = match level {
            crate::DemosaicKernels::Now => HELD,
            _ => HELD_BY_PASS_ONE,
        };
        let tile_bytes = PER_BINDING * CELLS * 4;
        let limits = self.device.limits();
        let binding_max = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        if across * tile_bytes > binding_max {
            return Err(Error::Unsupported(format!(
                "a {width}-pixel-wide mosaic; a row of AMaZE tiles takes {} MB a binding and \
                 this device binds up to {} MB",
                (across * tile_bytes) >> 20,
                binding_max >> 20
            )));
        }
        if let Some(rows) = tile_rows
            && rows as u64 * across * tile_bytes > binding_max
        {
            return Err(Error::Unsupported(format!(
                "{rows} rows of AMaZE tiles a batch, past this device's {} MB a binding",
                binding_max >> 20
            )));
        }
        // Under the pacing a batch is the rows of tiles its budget
        // holds at the rate the context last saw, a row before it has
        // seen one; a tile is worked alike in any batch.
        let pacer = self.pacer();
        let paced_from_the_start = pacer.budget().is_some();
        let most = ((BATCH_BINDING_BYTES.min(binding_max) / (across * tile_bytes)) as usize).max(1);
        let fit = match (pacer.budget(), pacer.rate(TILE)) {
            (None, _) => most,
            (Some(_), None) => 1,
            (Some(budget), Some(rate)) => {
                let tiles = budget.as_secs_f64() / rate.max(f64::MIN_POSITIVE);
                let rows = (tiles / across as f64).floor();
                if rows.is_finite() {
                    rows.clamp(1.0, most as f64) as usize
                } else {
                    most
                }
            }
        };
        let per_batch = tile_rows.unwrap_or(fit).clamp(1, down);
        let batches = down.div_ceil(per_batch);
        let max_tiles = across * per_batch as u64;

        let mosaic = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("amaze mosaic"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: crate::plumbing::cleared_by_pass(
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            ),
            view_formats: &[],
        });
        // The mosaic goes up ahead of the batch that first reads each
        // of its rows (`submit`), so the first batch runs while the
        // rest is on its way; all of it here for the kernels as they
        // were.
        self.prime(&pacer, &[&mosaic])?;
        let uploaded = std::cell::Cell::new(0usize);
        if level == crate::DemosaicKernels::First {
            self.upload_mosaic(&mosaic, samples, w, h);
            uploaded.set(height);
        }
        self.count_demosaic_traffic(false, (samples.len() * 4 + ring.len() * 4) as u64);
        let buffer = |label: &str, size: u64, usage: wgpu::BufferUsages| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        // Each binding sized for the planes it holds.
        let planes: Vec<wgpu::Buffer> = held
            .iter()
            .map(|held| {
                buffer(
                    "amaze planes",
                    max_tiles * held * CELLS * 4,
                    wgpu::BufferUsages::STORAGE,
                )
            })
            .collect();
        let boxes = buffer(
            "amaze nyquist boxes",
            max_tiles * 16,
            wgpu::BufferUsages::STORAGE,
        );
        let band_rows = (per_batch * STEP).min(height) as u64;
        let band_bytes = band_rows * u64::from(w) * 12;
        let band = buffer(
            "amaze band",
            band_bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let ring_buf = buffer(
            "amaze border ring",
            (ring.len() * 4) as u64,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        self.queue
            .write_buffer(&ring_buf, 0, bytemuck::cast_slice(ring));
        // Two staging buffers, so a batch runs while the one before it
        // is unpacked; none when nothing comes back.
        let staging: Vec<wgpu::Buffer> = (0..if read_back { 2 } else { 0 })
            .map(|_| {
                buffer(
                    "amaze read back",
                    band_bytes,
                    wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                )
            })
            .collect();
        let uniforms = Uniforms::new(&self.device, "amaze params", batches as u64);
        let view = mosaic.create_view(&Default::default());
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&view),
            },
        ];
        for (k, plane) in planes.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry {
                binding: 2 + k as u32,
                resource: plane.as_entire_binding(),
            });
        }
        entries.push(wgpu::BindGroupEntry {
            binding: 6,
            resource: boxes.as_entire_binding(),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: 7,
            resource: band.as_entire_binding(),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: 8,
            resource: ring_buf.as_entire_binding(),
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("amaze"),
            layout: &pipelines.layout,
            entries: &entries,
        });

        let moved = working.map(|target| target.bind(self, &band, batches));
        // The tiles of a batch sent under the pacing: what the rate is
        // learned from when its last submission is back, by the time
        // since its first was sent.
        let batch_tiles = std::cell::Cell::new(0.0f64);
        let learn = |since: std::time::Instant| {
            let tiles = batch_tiles.replace(0.0);
            if tiles > 0.0 {
                pacer.learn(TILE, since.elapsed(), tiles);
            }
        };
        let rows_of = |b: usize| {
            let y0 = b * per_batch * STEP;
            (y0, (per_batch * STEP).min(height - y0))
        };
        let submit = |b: usize| {
            let tiles = (per_batch.min(down - b * per_batch) as u64 * across) as u32;
            let (y0, rows) = rows_of(b);
            // The batch's tiles read their margin past its rows, and
            // reflect only into rows a batch before has sent.
            let reach = (y0 + rows + MARGIN).min(height);
            if uploaded.get() < reach {
                self.upload_mosaic_rows(&mosaic, samples, w, uploaded.get(), reach);
                uploaded.set(reach);
            }
            let slot = uniforms.push(
                &self.queue,
                &Params {
                    first_tile: (b * per_batch) as u32 * params.tiles_across,
                    count: tiles,
                    band_y0: y0 as u32,
                    ..params
                },
            );
            let mut encoder = self.encoder("amaze");
            let cells = groups(TS as u32, 16);
            let dispatch = |pass: &mut wgpu::ComputePass, shape: Shape| match shape {
                Shape::Cells => pass.dispatch_workgroups(cells, cells, tiles),
                Shape::Lines => pass.dispatch_workgroups(2, tiles, 1),
                Shape::Walks => pass.dispatch_workgroups(2 * groups(TS as u32, WALKERS), tiles, 1),
                Shape::Tiles => pass.dispatch_workgroups(tiles, 1, 1),
                Shape::Band => pass.dispatch_workgroups(groups(w, 16), groups(rows as u32, 16), 1),
            };
            if crate::probe::on() {
                // A kernel a submission, each waited for, so the probe
                // has every kernel's own time.
                let _ = self.wait();
                for (name, kernel, shape) in kernels {
                    let mut one = self.encoder("amaze");
                    {
                        let mut pass = one.begin_compute_pass(&Default::default());
                        pass.set_bind_group(0, &bind, &[slot]);
                        pass.set_pipeline(kernel);
                        dispatch(&mut pass, *shape);
                    }
                    let sent = self.queue.submit(Some(one.finish()));
                    crate::probe::time(name, 0, || {
                        let _ = self.wait_for(sent);
                    });
                }
                // What a kernel's time above holds that is not the
                // kernel's: a submission of one workgroup, waited for.
                if let Some((_, kernel, _)) = kernels.last() {
                    let mut one = self.encoder("amaze");
                    {
                        let mut pass = one.begin_compute_pass(&Default::default());
                        pass.set_bind_group(0, &bind, &[slot]);
                        pass.set_pipeline(kernel);
                        pass.dispatch_workgroups(1, 1, 1);
                    }
                    let sent = self.queue.submit(Some(one.finish()));
                    crate::probe::time("(a submission of one workgroup)", 0, || {
                        let _ = self.wait_for(sent);
                    });
                }
            } else if let Some(budget) = pacer.budget() {
                // The kernels in as many submissions as the budget
                // takes, each but the last waited for here: they run
                // one after another over the same tiles either way.
                let whole = pacer.rate(TILE).map(|r| r * f64::from(tiles));
                let ends = crate::pace::kernel_groups(kernels.len(), whole, budget);
                let mut from = 0;
                for (g, &to) in ends.iter().enumerate() {
                    {
                        let mut pass = encoder.begin_compute_pass(&Default::default());
                        pass.set_bind_group(0, &bind, &[slot]);
                        for (_, kernel, shape) in &kernels[from..to] {
                            pass.set_pipeline(kernel);
                            dispatch(&mut pass, *shape);
                        }
                    }
                    from = to;
                    if g + 1 < ends.len() {
                        let held = std::mem::replace(&mut encoder, self.encoder("amaze"));
                        let sent = self.queue.submit(Some(held.finish()));
                        let _ = self.wait_for(sent);
                    }
                }
                batch_tiles.set(f64::from(tiles));
            } else {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_bind_group(0, &bind, &[slot]);
                for (_, kernel, shape) in kernels {
                    pass.set_pipeline(kernel);
                    dispatch(&mut pass, *shape);
                }
            }
            if let Some(frame) = frame {
                frame.copy_in(&mut encoder, &band, 0, y0, y0 + rows);
            }
            if let Some(moved) = &moved {
                moved.encode(&self.queue, &mut encoder, 0, y0, rows);
            }
            let bytes = rows as u64 * u64::from(w) * 12;
            if !read_back {
                self.queue.submit(Some(encoder.finish()));
                return None;
            }
            encoder.copy_buffer_to_buffer(&band, 0, &staging[b % 2], 0, bytes);
            let submitted = self.queue.submit(Some(encoder.finish()));
            let (tx, rx) = std::sync::mpsc::channel();
            staging[b % 2]
                .slice(..bytes)
                .map_async(wgpu::MapMode::Read, move |r| {
                    let _ = tx.send(r);
                });
            Some((submitted, rx))
        };
        if !read_back {
            // The result stays on the device; what comes after is
            // ordered behind these on the queue.
            for b in 0..batches {
                let started = std::time::Instant::now();
                submit(b);
                // Under the pacing nothing is queued behind a batch.
                if pacer.budget().is_some() {
                    self.wait()?;
                    learn(started);
                }
            }
            // Waited for, so that AMaZE's buffers, dropped on return,
            // are let go before the blend makes its own: else they
            // live on behind the queue and the two sets meet.
            crate::probe::time("wait: compute, nothing read back", 0, || self.wait())?;
            return Ok(None);
        }
        let mut out = crate::probe::time("host: the result's memory", 0, || {
            vec![0f32; width * height * 3]
        });
        // Two batches on the queue, as the bands of `demosaic.rs` have
        // it: the next is submitted before this one is waited for, and
        // the one after as soon as this one's staging buffer is free.
        // One under the probe and for the kernels as they were.
        // And one under the pacing, so that no more than a budget's
        // work is ever ahead of the window's frames.
        let ahead =
            if crate::probe::on() || level == crate::DemosaicKernels::First || paced_from_the_start
            {
                1
            } else {
                2
            };
        let mut pending = std::collections::VecDeque::new();
        let mut sent_at = std::time::Instant::now();
        for b in 0..ahead.min(batches) {
            pending.push_back(submit(b).expect("read back"));
        }
        for b in 0..batches {
            let (submitted, landed) = pending.pop_front().expect("a batch on the queue");
            crate::probe::time("wait: compute and copy to staging", 0, || {
                self.wait_for(submitted)
            })?;
            if ahead == 1 {
                learn(sent_at);
                sent_at = std::time::Instant::now();
            }
            let mapped = loop {
                match landed.try_recv() {
                    Ok(mapped) => break mapped,
                    // The batch is done and its map has yet to be
                    // answered: the next poll does.
                    Err(std::sync::mpsc::TryRecvError::Empty) => self.wait()?,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        return Err(Error::ReadBack("the map callback never came".into()));
                    }
                }
            };
            mapped.map_err(|e| Error::ReadBack(e.to_string()))?;
            if ahead == 1 && b + 1 < batches {
                pending.push_back(submit(b + 1).expect("read back"));
            }
            let (y0, rows) = rows_of(b);
            let bytes = rows as u64 * u64::from(w) * 12;
            let buffer = &staging[b % 2];
            let data = buffer
                .slice(..bytes)
                .get_mapped_range()
                .map_err(|e| Error::ReadBack(e.to_string()))?;
            crate::probe::time("host copy from staging", bytes, || {
                crate::demosaic::copy_back(
                    &mut out[y0 * width * 3..(y0 + rows) * width * 3],
                    bytemuck::cast_slice(&data),
                    level,
                );
            });
            drop(data);
            buffer.unmap();
            if ahead == 2 && b + 2 < batches {
                pending.push_back(submit(b + 2).expect("read back"));
            }
        }
        self.count_demosaic_traffic(true, (out.len() * 4) as u64);
        Ok(Some(out))
    }
}

#[cfg(test)]
mod tests {
    /// The shader parses and validates without a device.
    #[test]
    fn the_shader_parses_and_validates() {
        let source = &super::source();
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("amaze.wgsl:\n{}", e.emit_to_string(source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("amaze.wgsl: {e:?}"));
    }

    /// A named constant of the shader, as const evaluation left it.
    fn constant(module: &naga::Module, name: &str) -> i64 {
        let (_, c) = module
            .constants
            .iter()
            .find(|(_, c)| c.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("amaze.wgsl has no constant {name}"));
        match module.global_expressions[c.init] {
            naga::Expression::Literal(naga::Literal::I32(v)) => i64::from(v),
            naga::Expression::Literal(naga::Literal::U32(v)) => i64::from(v),
            ref e => panic!("amaze.wgsl's {name} is {e:?}, not an integer"),
        }
    }

    /// The shader's geometry and plane layout are the host's: the tile,
    /// its margin and step, the cells a plane, the planes a binding, and
    /// every plane index below the count the buffers are made for (a
    /// plane past it would read the last binding's end, clamped, in
    /// silence).
    #[test]
    fn the_shader_lays_out_the_planes_as_the_host_sizes_them() {
        use super::{CELLS, MARGIN, PER_BINDING, PLANES, STEP, TS};
        let source = &super::source();
        let module = naga::front::wgsl::parse_str(source).expect("amaze.wgsl parses");
        let at = |name| constant(&module, name);
        assert_eq!(at("TS"), TS as i64);
        assert_eq!(at("MARGIN"), MARGIN as i64);
        assert_eq!(at("STEP"), STEP as i64);
        assert_eq!(at("CELLS"), CELLS as i64);
        assert_eq!(at("PLANES"), PLANES as i64);
        assert_eq!(at("PER_BINDING"), PER_BINDING as i64);
        assert_eq!(at("WALKERS"), i64::from(super::WALKERS));
        let names = [
            "CFA",
            "GREEN",
            "DELHVSQSUM",
            "DIRWTS0",
            "DIRWTS1",
            "VCD",
            "HCD",
            "VCDALT",
            "HCDALT",
            "HVWT",
            "DGRB0",
            "DGRB1",
            "DGINTV",
            "DGINTH",
            "DGRB2H",
            "DGRB2V",
            "DGRBSQ1P",
            "DGRBSQ1M",
            "RBM",
            "RBP",
            "PMWT",
            "RBINT",
            "NYQUIST",
            "NYQUIST2",
        ];
        let mut planes: Vec<i64> = names.iter().map(|n| at(n)).collect();
        planes.sort_unstable();
        planes.dedup();
        assert_eq!(planes.len(), names.len(), "two planes share an index");
        assert_eq!(planes.len() as u64, PLANES);
        assert_eq!(super::HELD.iter().sum::<u64>(), PLANES);
        // Every plane within what its binding holds: one past it would
        // read the binding's end, clamped, in silence.
        for &p in &planes {
            let (binding, place) = (p as u64 / PER_BINDING, p as u64 % PER_BINDING);
            assert!(
                binding < 4 && place < super::HELD[binding as usize],
                "plane {p} is past what binding {binding} holds"
            );
        }
        // `choose` reads the first binding for the cfa and the two
        // differences, and the second for their alternatives.
        for name in ["CFA", "VCD", "HCD"] {
            assert_eq!(at(name) / PER_BINDING as i64, 0, "{name}");
        }
        for name in ["VCDALT", "HCDALT"] {
            assert_eq!(at(name) / PER_BINDING as i64, 1, "{name}");
        }
    }

    /// The uniform sits where the WGSL puts it.
    #[test]
    fn the_params_are_laid_out_as_the_shader_reads_them() {
        use super::Params;
        use std::mem::offset_of;
        assert_eq!(offset_of!(Params, size), 0);
        assert_eq!(offset_of!(Params, tiles_across), 8);
        assert_eq!(offset_of!(Params, first_tile), 12);
        assert_eq!(offset_of!(Params, count), 16);
        assert_eq!(offset_of!(Params, band_y0), 20);
        assert_eq!(offset_of!(Params, ceiling), 24);
        assert_eq!(offset_of!(Params, colors), 32);
    }
}
