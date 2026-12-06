//! The local contrast (Texture, Clarity, and Structure) on the GPU:
//! the passes of `greycard_core::develop::local_contrast`, one kernel
//! each, in the reference's order, so that a Detail slider costs about what a
//! sharpen move does and the viewport shows what the export will.
//!
//! The order is the reference's: the log luminance is taken once,
//! from the picture before either band; Texture's guided filter runs
//! on it and its gain is kept in a plane; the log is then low-passed
//! in place for Clarity's band's top, and Clarity's guided filter
//! runs on that, exact at full size under the reference's
//! `COARSE_FROM_RADIUS` and on the reference's grid of blocks from it,
//! with the same block sums, the same count-weighted short blocks,
//! the same grid radius and the same bilinear taps. When Structure is
//! on, Clarity's base is written to a plane of its own, the top of
//! Structure's band, and Structure's guided filter runs on that as
//! the reference's does, exact or on its own grid. One last pass puts
//! the gains on the picture: Texture's first, then Clarity's, then
//! Structure's, each clip fade reading the brightest channel after the
//! gains before it.
//!
//! The box means are separable, a pass along the rows and one down
//! the columns, each reading its window whole from workgroup memory,
//! never a summed-area table. The passes that run are made for their
//! radius, the window's additions written out and pinned in the
//! loop's order ([`box_source`]): a loop in the shader is guarded
//! every time around when it is translated for the device and is not
//! unrolled, and the windows' loops were most of a pass. At Texture's
//! radius, 8 pixels at most, a patch and its reach fit a workgroup's
//! memory, so a mean is one pass with no scratch plane between, and a
//! guided filter's two means and its coefficients are one
//! ([`fused_source`]). The same sums in the same order either way;
//! the kernels that loop stay behind
//! [`Context::use_unoptimized_shader_kernels`]. The result agrees with the reference to
//! rounding and not to the bit: `log2` and `exp2` differ by device,
//! and the reference's running sums drift in f32 where a window read
//! whole does not. The tests hold the pictures to 5e-5 relative of
//! an f64 port of the reference, and to the reference within its own
//! drift.
//!
//! The planes are R32Float textures, only those the run's sliders
//! need: Texture's gain when Texture is on, the full-size slope and
//! intercept when Texture or an exact filter takes them, the grid's
//! when Clarity takes the grid, and Structure's top and grid when it
//! is on. On a discrete GPU they are kept
//! between runs on a picture of one size, as the sharpen keeps its
//! own, and [`Context::release`] lets them go; on an integrated or
//! unified-memory GPU, which shares the machine's memory, they are
//! made for each run and let go after it. The output is an [`Image`]
//! the sharpen reads, made anew each run so that its automatic
//! threshold is found on this picture and not kept from the last; or
//! the viewport's half-float texture when the sharpen is off.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use greycard_core::develop::local_contrast::{
    self as reference, LocalContrastOptions, LocalContrastStats,
};
use greycard_core::image::WorkingImage;

use crate::plumbing::{
    PICTURE, PICTURE_OUT, SAMPLED, Uniforms, groups, layout_at, picture_texture, picture_view,
    pipeline, storage_texture, uniform,
};
use crate::{Context, Error, Image, Result};

/// The shaders' uniform, laid out as WGSL lays it out.
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    size: [u32; 2],
    radius: u32,
    square: u32,
    epsilon: f32,
    k: f32,
    clip_level: f32,
    has_clip: u32,
    grid: [u32; 2],
    step: u32,
    mode: u32,
    luma: [f32; 4],
    fade: [f32; 4],
    floor: f32,
    clip_fade: f32,
    structure_k: f32,
    structure_step: u32,
    knee: f32,
    /// The first row a dispatch works, the shader's `row0`.
    row0: u32,
    _pad: [u32; 2],
}

const _: () = assert!(std::mem::size_of::<Params>() == 112);

/// The apply's modes, as the shader reads them.
const MODE_TEXTURE: u32 = 1;
const MODE_CLARITY: u32 = 2;
const MODE_COARSE: u32 = 4;
const MODE_STRUCTURE: u32 = 8;
const MODE_STRUCTURE_COARSE: u32 = 16;

/// The widest window a box pass reads: the shader's workgroup memory
/// is sized for it. The widest a run asks for is Clarity's grid's
/// radius, 102 on a 16384-pixel frame (Texture's is 8 there,
/// Structure's grid's 85, and the exact filters stop under 64);
/// Clarity's grid's passes 128 from a long edge of about 41,000
/// pixels, past any device's texture limit. So
/// the `Unsupported` it guards cannot be reached on a picture the
/// device takes; it stays as a guard should the radii change.
const MAX_RADIUS: usize = 128;

/// The row pass's run of pixels a workgroup, and the column pass's
/// tile, the shader's.
const ROW_TILE: u32 = 256;
const COL_W: u32 = 8;
const COL_H: u32 = 32;

/// `local_contrast_box.wgsl` made for one radius: a thread's loads and
/// its window's sum written out, each addition pinned. The tiles are
/// `box_rows`' and `box_cols`' own; a tile of two or four pixels a
/// thread was slower at the radii these passes are left with.
fn box_source(radius: u32) -> String {
    use std::fmt::Write;
    let row_reach = ROW_TILE + 2 * radius;
    let col_cells = COL_W * (COL_H + 2 * radius);
    let constants = format!(
        "const RADIUS: i32 = {radius};\n\
         const ROW_TILE: u32 = {ROW_TILE}u;\n\
         const ROW_REACH: u32 = {row_reach}u;\n\
         const COL_W: u32 = {COL_W}u;\n\
         const COL_H: u32 = {COL_H}u;\n\
         const COL_CELLS: u32 = {col_cells}u;"
    );
    // A thread's share of a reach: its own cell, and each 256th from
    // it.
    let loads = |cells: u32, call: &str| {
        let mut out = String::new();
        for from in (0..cells).step_by(256) {
            let call = call.replace("{i}", &format!("t + {from}u"));
            if from + 256 <= cells {
                writeln!(out, "    {call}")
            } else {
                writeln!(
                    out,
                    "    if t < {}u {{\n        {call}\n    }}",
                    cells - from
                )
            }
            .expect("writing to a string");
        }
        out.trim_end().to_string()
    };
    // A window's additions, a statement a sample.
    let window = |cell: &dyn Fn(u32) -> String| {
        (0..=2 * radius)
            .map(|k| format!("    sum = pinned(sum + {});\n", cell(k)))
            .collect::<String>()
            .trim_end()
            .to_string()
    };
    include_str!("local_contrast_box.wgsl")
        .replace("/*@constants@*/", &constants)
        .replace(
            "/*@row loads@*/",
            &loads(row_reach, "load_line({i}, x0, y, w);"),
        )
        .replace("/*@row sum@*/", &window(&|k| format!("line[t + {k}u]")))
        .replace(
            "/*@column loads@*/",
            &loads(col_cells, "load_column({i}, x0, y0, w, h);"),
        )
        .replace(
            "/*@column sum@*/",
            &window(&|k| format!("column[(lid.y + {k}u) * COL_W + lid.x]")),
        )
}

/// The widest window the one-pass box mean and guided-filter line
/// take: Texture's radius on the largest picture a device holds. Past
/// it the reach around a patch outgrows the patch, and the passes stay
/// two, a scratch plane between.
const FUSED_TO_RADIUS: u32 = 8;

/// The floats of workgroup memory a kernel may hold: a device's
/// default limit of 16384 bytes.
const WORKGROUP_FLOATS: u32 = 4096;

/// The patches a workgroup of the one-pass kernels writes at a radius,
/// in pixels across and down: the box mean's, then the guided-filter
/// line's, which holds two arrays of row means and so less of a patch.
/// The largest of the candidates whose arrays fit a workgroup's memory.
fn fused_patches(radius: u32) -> ((u32, u32), (u32, u32)) {
    let fits = |(pw, ph): (u32, u32), row_arrays: u32| {
        (pw + 2 * radius) * (ph + 2 * radius) + row_arrays * pw * (ph + 2 * radius)
            <= WORKGROUP_FLOATS
    };
    let pick = |row_arrays: u32| {
        [(32, 32), (32, 16), (16, 16)]
            .into_iter()
            .find(|&patch| fits(patch, row_arrays))
            .expect("a 16 by 16 patch fits at every radius the one-pass kernels take")
    };
    (pick(1), pick(2))
}

/// `local_contrast_fused.wgsl` made for one radius: each thread's share
/// of every stage and the windows' sums written out.
fn fused_source(radius: u32) -> String {
    use std::fmt::Write;
    let (b, m) = fused_patches(radius);
    let reach = |(pw, ph): (u32, u32)| (pw + 2 * radius, ph + 2 * radius);
    let mut constants = format!("const RADIUS: i32 = {radius};\n");
    for (name, patch) in [("B", b), ("M", m)] {
        let (sw, sh) = reach(patch);
        writeln!(
            constants,
            "const {name}_PW: u32 = {}u;\nconst {name}_PH: u32 = {}u;\n\
             const {name}_SW: u32 = {sw}u;\nconst {name}_SRC: u32 = {}u;\n\
             const {name}_ROWS: u32 = {}u;",
            patch.0,
            patch.1,
            sw * sh,
            patch.0 * sh
        )
        .expect("writing to a string");
    }
    // A thread's share of `cells` of a stage: its own, and each 256th
    // from it.
    let share = |cells: u32, call: &str| {
        let mut out = String::new();
        for from in (0..cells).step_by(256) {
            let call = call.replace("{i}", &format!("t + {from}u"));
            if from + 256 <= cells {
                writeln!(out, "    {call}")
            } else {
                writeln!(
                    out,
                    "    if t < {}u {{\n        {call}\n    }}",
                    cells - from
                )
            }
            .expect("writing to a string");
        }
        out.trim_end().to_string()
    };
    // A window's additions, a statement a sample.
    let window = |line: &dyn Fn(u32) -> String| {
        (0..=2 * radius)
            .map(|k| format!("    {}\n", line(k)))
            .collect::<String>()
            .trim_end()
            .to_string()
    };
    let (b_sw, b_sh) = reach(b);
    let (m_sw, m_sh) = reach(m);
    include_str!("local_contrast_fused.wgsl")
        .replace("/*@constants@*/", constants.trim_end())
        .replace(
            "/*@box row sum@*/",
            &window(&|k| format!("sum = pinned(sum + b_src[at + {k}u]);")),
        )
        .replace(
            "/*@box column sum@*/",
            &window(&|k| format!("sum = pinned(sum + b_rows[o + {}u]);", k * b.0)),
        )
        .replace(
            "/*@box loads@*/",
            &share(b_sw * b_sh, "box_load({i}, x0, y0);"),
        )
        .replace("/*@box rows@*/", &share(b.0 * b_sh, "box_row({i}, x0);"))
        .replace("/*@box outs@*/", &share(b.0 * b.1, "box_out({i}, x0, y0);"))
        .replace(
            "/*@moments row sums@*/",
            &window(&|k| {
                format!(
                    "sum = pinned(sum + m_src[at + {k}u]);\n    \
                     sum_sq = pinned(sum_sq + pinned(m_src[at + {k}u] * m_src[at + {k}u]));"
                )
            }),
        )
        .replace(
            "/*@moments column sums@*/",
            &window(&|k| {
                format!(
                    "sum = pinned(sum + m_rows[o + {0}u]);\n    \
                     sum_sq = pinned(sum_sq + m_rows_sq[o + {0}u]);",
                    k * m.0
                )
            }),
        )
        .replace(
            "/*@moments loads@*/",
            &share(m_sw * m_sh, "moments_load({i}, x0, y0);"),
        )
        .replace(
            "/*@moments rows@*/",
            &share(m.0 * m_sh, "moments_row({i}, x0);"),
        )
        .replace(
            "/*@moments outs@*/",
            &share(m.0 * m.1, "moments_out({i}, x0, y0);"),
        )
}

/// A kernel made for one radius.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Made {
    /// `local_contrast_box.wgsl`'s two passes.
    Rows,
    Cols,
    /// `local_contrast_fused.wgsl`'s one-pass box mean and
    /// guided-filter line.
    BoxMean,
    Moments,
}

/// The op's pipelines, built once per device, and the working planes
/// kept between runs on a picture of the same size when `keep` is
/// set.
pub(crate) struct Pipelines {
    log_layout: wgpu::BindGroupLayout,
    plane_layout: wgpu::BindGroupLayout,
    /// A source and two results: the one-pass guided-filter line's.
    moments_layout: wgpu::BindGroupLayout,
    blocks_layout: wgpu::BindGroupLayout,
    coef_layout: wgpu::BindGroupLayout,
    grid_coef_layout: wgpu::BindGroupLayout,
    gain_layout: wgpu::BindGroupLayout,
    top_layout: wgpu::BindGroupLayout,
    apply_layout: wgpu::BindGroupLayout,
    log_lum: wgpu::ComputePipeline,
    box_rows: wgpu::ComputePipeline,
    box_cols: wgpu::ComputePipeline,
    /// The box kernels with their loops written out, one a kind and a
    /// radius, each made when a run first asks for it: a picture's
    /// size fixes its radii, so a session makes a handful.
    made: Mutex<std::collections::HashMap<(Made, u32), wgpu::ComputePipeline>>,
    coefficients: wgpu::ComputePipeline,
    texture_gain: wgpu::ComputePipeline,
    block_sums: wgpu::ComputePipeline,
    grid_coefficients: wgpu::ComputePipeline,
    grid_divide: wgpu::ComputePipeline,
    structure_top: wgpu::ComputePipeline,
    apply_half: wgpu::ComputePipeline,
    apply_full: wgpu::ComputePipeline,
    /// Stand-ins for bindings a run has no plane for.
    spare_plane: wgpu::Texture,
    spare_half: wgpu::Texture,
    spare_full: wgpu::Texture,
    keep: AtomicBool,
    /// Shared with a [`crate::Releaser`], which may let it go from
    /// another hold of the context.
    work: Arc<Mutex<Option<Work>>>,
}

impl Pipelines {
    pub(crate) fn new(device: &wgpu::Device, keep: bool) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("local contrast"),
            source: wgpu::ShaderSource::Wgsl(with_halves!("local_contrast.wgsl").into()),
        });
        use wgpu::StorageTextureAccess::{ReadWrite, WriteOnly};
        use wgpu::TextureFormat::{R32Float, Rgba16Float};
        // Use `ReadWrite` even for write-only r32float destinations so wgpu's
        // DX12 backend emits a UAV barrier before subsequent `ReadWrite` passes
        // (gfx-rs/wgpu#10632); see `local_contrast.wgsl`.
        let both = || storage_texture(R32Float, ReadWrite);
        // The bindings as the shader numbers them; each layout the
        // subset its kernels use.
        let log_layout = layout_at(
            device,
            "local contrast log",
            &[(0, uniform(true)), (2, both()), (9, PICTURE)],
        );
        let plane_layout = layout_at(
            device,
            "local contrast plane",
            &[(0, uniform(true)), (1, SAMPLED), (2, both())],
        );
        let moments_layout = layout_at(
            device,
            "local contrast moments",
            &[(0, uniform(true)), (1, SAMPLED), (2, both()), (3, both())],
        );
        let blocks_layout = layout_at(
            device,
            "local contrast blocks",
            &[
                (0, uniform(true)),
                (1, SAMPLED),
                (2, both()),
                (3, both()),
                (4, both()),
            ],
        );
        let coef_layout = layout_at(
            device,
            "local contrast coefficients",
            &[(0, uniform(true)), (5, both()), (6, both())],
        );
        let grid_coef_layout = layout_at(
            device,
            "local contrast grid coefficients",
            &[
                (0, uniform(true)),
                (5, both()),
                (6, both()),
                (7, SAMPLED),
                (8, SAMPLED),
            ],
        );
        let gain_layout = layout_at(
            device,
            "local contrast gain",
            &[
                (0, uniform(true)),
                (2, both()),
                (9, PICTURE),
                (10, SAMPLED),
                (11, SAMPLED),
                (12, SAMPLED),
            ],
        );
        let top_layout = layout_at(
            device,
            "local contrast structure top",
            &[
                (0, uniform(true)),
                (2, both()),
                (10, SAMPLED),
                (11, SAMPLED),
                (12, SAMPLED),
                (14, SAMPLED),
                (15, SAMPLED),
            ],
        );
        let apply_layout = layout_at(
            device,
            "local contrast apply",
            &[
                (0, uniform(true)),
                (9, PICTURE),
                (10, SAMPLED),
                (11, SAMPLED),
                (12, SAMPLED),
                (13, SAMPLED),
                (14, SAMPLED),
                (15, SAMPLED),
                (16, storage_texture(Rgba16Float, WriteOnly)),
                (17, PICTURE_OUT),
                (18, SAMPLED),
                (19, SAMPLED),
                (20, SAMPLED),
            ],
        );
        let pipeline_layout = |label: &str, l: &wgpu::BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(l)],
                ..Default::default()
            })
        };
        let log_pl = pipeline_layout("local contrast log", &log_layout);
        let plane_pl = pipeline_layout("local contrast plane", &plane_layout);
        let blocks_pl = pipeline_layout("local contrast blocks", &blocks_layout);
        let coef_pl = pipeline_layout("local contrast coefficients", &coef_layout);
        let grid_coef_pl = pipeline_layout("local contrast grid coefficients", &grid_coef_layout);
        let gain_pl = pipeline_layout("local contrast gain", &gain_layout);
        let top_pl = pipeline_layout("local contrast structure top", &top_layout);
        let apply_pl = pipeline_layout("local contrast apply", &apply_layout);
        let spare = |label: &str, format: wgpu::TextureFormat| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        Self {
            log_lum: pipeline(device, &module, &log_pl, "log_lum"),
            box_rows: pipeline(device, &module, &plane_pl, "box_rows"),
            box_cols: pipeline(device, &module, &plane_pl, "box_cols"),
            made: Mutex::new(std::collections::HashMap::new()),
            coefficients: pipeline(device, &module, &coef_pl, "coefficients"),
            texture_gain: pipeline(device, &module, &gain_pl, "texture_gain"),
            block_sums: pipeline(device, &module, &blocks_pl, "block_sums"),
            grid_coefficients: pipeline(device, &module, &grid_coef_pl, "grid_coefficients"),
            grid_divide: pipeline(device, &module, &grid_coef_pl, "grid_divide"),
            structure_top: pipeline(device, &module, &top_pl, "structure_top"),
            apply_half: pipeline(device, &module, &apply_pl, "apply_half"),
            apply_full: pipeline(device, &module, &apply_pl, "apply_full"),
            spare_plane: spare("local contrast spare plane", R32Float),
            spare_half: spare("local contrast spare half", Rgba16Float),
            spare_full: picture_texture(
                device,
                "local contrast spare full",
                (1, 1),
                wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            ),
            log_layout,
            plane_layout,
            moments_layout,
            blocks_layout,
            coef_layout,
            grid_coef_layout,
            gain_layout,
            top_layout,
            apply_layout,
            keep: AtomicBool::new(keep),
            work: Arc::new(Mutex::new(None)),
        }
    }

    /// The kernel of `kind` made for `radius`, made now if this is the
    /// first run to ask.
    fn made(&self, device: &wgpu::Device, kind: Made, radius: u32) -> wgpu::ComputePipeline {
        let mut made = self.made.lock().unwrap_or_else(|e| e.into_inner());
        made.entry((kind, radius))
            .or_insert_with(|| {
                crate::probe::time("local: a kernel made for a radius", 0, || {
                    let (source, entry, bindings) = match kind {
                        Made::Rows => (box_source(radius), "box_rows", &self.plane_layout),
                        Made::Cols => (box_source(radius), "box_cols", &self.plane_layout),
                        Made::BoxMean => (fused_source(radius), "box_mean", &self.plane_layout),
                        Made::Moments => (fused_source(radius), "moments", &self.moments_layout),
                    };
                    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("local contrast, a radius"),
                        source: wgpu::ShaderSource::Wgsl(source.into()),
                    });
                    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("local contrast, a radius"),
                        bind_group_layouts: &[Some(bindings)],
                        ..Default::default()
                    });
                    pipeline(device, &module, &layout, entry)
                })
            })
            .clone()
    }

    /// Drop the working planes; see [`Context::release`].
    pub(crate) fn release(&self) {
        *self.work.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// A hold of the working planes that lets them go and says their
    /// bytes, for a [`crate::Releaser`].
    pub(crate) fn releaser(&self) -> crate::ReleaseOne {
        let work = self.work.clone();
        Box::new(move || {
            let mut guard = work.lock().unwrap_or_else(|e| e.into_inner());
            let bytes = guard.as_ref().map_or(0, Work::bytes);
            *guard = None;
            bytes
        })
    }

    /// The picture size the kept working set was made for, if one is
    /// kept; see [`Context::kept_sizes`].
    pub(crate) fn kept_size(&self) -> Option<(u32, u32)> {
        let guard = self.work.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().map(|w| (w.width, w.height))
    }

    pub(crate) fn keeps(&self) -> bool {
        self.keep.load(Ordering::Relaxed)
    }

    pub(crate) fn set_keeps(&self, keep: bool) {
        self.keep.store(keep, Ordering::Relaxed);
        if !keep {
            self.release();
        }
    }

    /// The bytes the kept planes take; see [`Context::kept_bytes`].
    pub(crate) fn kept_bytes(&self) -> u64 {
        let guard = self.work.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().map_or(0, Work::bytes)
    }
}

/// The working planes for a picture of one size: the reference's
/// `log` and its scratch, and those the run's sliders need beside
/// them: the slope and intercept (`a`, `b`) for Texture or an exact
/// filter, Texture's gain, the coarse grid's planes when Clarity takes
/// the grid at this size, and Structure's top and its own grid.
struct Work {
    width: u32,
    height: u32,
    log: wgpu::Texture,
    tmp: wgpu::Texture,
    a: Option<wgpu::Texture>,
    b: Option<wgpu::Texture>,
    gain: Option<wgpu::Texture>,
    grid: Option<Grid>,
    top: Option<wgpu::Texture>,
    structure_grid: Option<Grid>,
}

/// The coarse grid's planes: the block sums of the log and its
/// square, each block's share of a full block, a window's share
/// (`held`), and a scratch for the box passes.
struct Grid {
    width: u32,
    height: u32,
    step: u32,
    radius: u32,
    mean: wgpu::Texture,
    sq: wgpu::Texture,
    share: wgpu::Texture,
    held: wgpu::Texture,
    tmp: wgpu::Texture,
}

/// Which of the optional planes a run needs.
#[derive(Clone, Copy)]
struct Needs {
    /// The full-size slope and intercept.
    ab: bool,
    gain: bool,
    grid: bool,
    /// Structure's top, Clarity's base.
    top: bool,
    structure_grid: bool,
}

fn plane(device: &wgpu::Device, label: &str, w: u32, h: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Float,
        // A copy's destination too, for its fill under the pacing
        // (`Context::prime`).
        usage: crate::plumbing::cleared_by_pass(
            wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
        ),
        view_formats: &[],
    })
}

impl Grid {
    /// Clarity's grid at this size, or none for its exact filter.
    fn clarity(device: &wgpu::Device, width: u32, height: u32) -> Option<Self> {
        let (_, radius) = reference::radii(width as usize, height as usize);
        let step = reference::clarity_step(radius);
        Self::new(device, width, height, radius, step, "local contrast grid")
    }

    /// Structure's.
    fn structure(device: &wgpu::Device, width: u32, height: u32) -> Option<Self> {
        let radius = reference::structure_radius(width as usize, height as usize);
        let step = reference::structure_step(radius);
        Self::new(
            device,
            width,
            height,
            radius,
            step,
            "local contrast structure grid",
        )
    }

    fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        radius: usize,
        step: usize,
        name: &str,
    ) -> Option<Self> {
        (step > 1).then(|| {
            let radius = reference::coarse_radius(radius, step) as u32;
            let step = step as u32;
            let (gw, gh) = (width.div_ceil(step), height.div_ceil(step));
            let plane = |what: &str| plane(device, &format!("{name} {what}"), gw, gh);
            Grid {
                width: gw,
                height: gh,
                step,
                radius,
                mean: plane("mean"),
                sq: plane("squares"),
                share: plane("share"),
                held: plane("held"),
                tmp: plane("scratch"),
            }
        })
    }

    fn bytes(&self) -> u64 {
        [&self.mean, &self.sq, &self.share, &self.held, &self.tmp]
            .into_iter()
            .map(crate::plumbing::texture_bytes)
            .sum()
    }
}

impl Grid {
    fn textures(&self) -> [&wgpu::Texture; 5] {
        [&self.mean, &self.sq, &self.share, &self.held, &self.tmp]
    }
}

impl Work {
    /// Every texture of the set.
    fn textures(&self) -> Vec<&wgpu::Texture> {
        let mut all = vec![&self.log, &self.tmp];
        all.extend(
            [&self.a, &self.b, &self.gain, &self.top]
                .into_iter()
                .flatten(),
        );
        for grid in [&self.grid, &self.structure_grid].into_iter().flatten() {
            all.extend(grid.textures());
        }
        all
    }

    fn new(device: &wgpu::Device, width: u32, height: u32, needs: Needs) -> Self {
        let mut work = Self {
            width,
            height,
            log: plane(device, "local contrast log", width, height),
            tmp: plane(device, "local contrast scratch", width, height),
            a: None,
            b: None,
            gain: None,
            grid: None,
            top: None,
            structure_grid: None,
        };
        work.fit(device, needs);
        work
    }

    /// Make the planes `needs` asks for that are missing, and let go
    /// of those it does not.
    fn fit(&mut self, device: &wgpu::Device, needs: Needs) {
        let (w, h) = (self.width, self.height);
        let want = |slot: &mut Option<wgpu::Texture>, on: bool, label: &str| {
            if !on {
                *slot = None;
            } else if slot.is_none() {
                *slot = Some(plane(device, label, w, h));
            }
        };
        want(&mut self.a, needs.ab, "local contrast a");
        want(&mut self.b, needs.ab, "local contrast b");
        want(&mut self.gain, needs.gain, "local contrast texture gain");
        want(&mut self.top, needs.top, "local contrast structure top");
        if !needs.grid {
            self.grid = None;
        } else if self.grid.is_none() {
            self.grid = Grid::clarity(device, w, h);
        }
        if !needs.structure_grid {
            self.structure_grid = None;
        } else if self.structure_grid.is_none() {
            self.structure_grid = Grid::structure(device, w, h);
        }
    }

    fn bytes(&self) -> u64 {
        use crate::plumbing::texture_bytes;
        let grids = [self.grid.as_ref(), self.structure_grid.as_ref()]
            .into_iter()
            .flatten()
            .map(Grid::bytes)
            .sum::<u64>();
        [
            Some(&self.log),
            Some(&self.tmp),
            self.a.as_ref(),
            self.b.as_ref(),
            self.gain.as_ref(),
            self.top.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(texture_bytes)
        .sum::<u64>()
            + grids
    }
}

/// Where the result goes: the viewport's half-float texture, or full
/// floats for the sharpen or a read back.
enum Output<'a> {
    Half(&'a wgpu::Texture),
    Full(&'a wgpu::Texture),
}

/// The box passes a run makes, each a pipeline and a bind group of
/// its source and destination, dispatched on a plane of one size.
struct Passes<'a> {
    ctx: &'a Context,
    uniforms: &'a Uniforms,
    base: Params,
    pacer: &'a crate::pace::Pacer<'a>,
}

/// The uniform slots a run writes, one a dispatch.
const SLOTS: u64 = 64;

impl Passes<'_> {
    /// One kernel's dispatches over its `rows` rows of workgroups, as
    /// [`Context::kernel`] records them; under the pacing
    /// ([`crate::pace`]) in pieces of rows, each a submission waited
    /// for, each with a slot of `params` at its first row. A row of
    /// workgroups is `scale` of the shader's `row0`, sixteen pixel
    /// rows for a kernel a pixel an invocation and one for the box
    /// passes, whose shaders count in workgroups. `record` is given
    /// the pass, the slot, and the piece's rows.
    fn rows(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        name: &'static str,
        params: Params,
        (rows, scale): (u32, u32),
        record: &dyn Fn(&mut wgpu::ComputePass<'_>, u32, u32),
    ) -> Result<()> {
        if crate::probe::on() {
            let slot = self.uniforms.push(&self.ctx.queue, &params);
            return self
                .ctx
                .kernel(encoder, name, |pass| record(pass, slot, rows));
        }
        // What a row is of the kernel's work: the plane's pixels in it.
        let per_row = f64::from(params.size[0]) * f64::from(params.size[1]) / f64::from(rows);
        self.pacer
            .rows(encoder, name, rows, per_row, &|pass, row0, n| {
                let at = Params {
                    row0: row0 * scale,
                    ..params
                };
                record(pass, self.uniforms.push(&self.ctx.queue, &at), n);
            })
    }

    fn group(&self, src: &wgpu::Texture, dst: &wgpu::Texture) -> wgpu::BindGroup {
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        self.ctx
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("local contrast plane"),
                layout: &self.ctx.local_contrast.plane_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms.binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view(src)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&view(dst)),
                    },
                ],
            })
    }

    /// The box mean of `src` into `dst` by way of `tmp`, on a plane
    /// of `size`; `square` sums the squares.
    fn box_mean(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        (src, tmp, dst): (&wgpu::Texture, &wgpu::Texture, &wgpu::Texture),
        size: [u32; 2],
        radius: u32,
        square: bool,
    ) -> Result<()> {
        let p = &self.ctx.local_contrast;
        let rows = Params {
            size,
            radius,
            square: square as u32,
            ..self.base
        };
        let cols = Params {
            size,
            radius,
            square: 0,
            ..self.base
        };
        let (along, down) = (self.group(src, tmp), self.group(tmp, dst));
        // The grids' passes are named apart from the picture's.
        let full = size == self.base.size;
        let (rows_name, cols_name) = if full {
            ("local: box_rows", "local: box_cols")
        } else {
            ("local: box_rows, a grid", "local: box_cols, a grid")
        };
        let made = |kind| p.made(&self.ctx.device, kind, radius);
        let (box_rows, box_cols) = if self.ctx.shaders_unoptimized() {
            (p.box_rows.clone(), p.box_cols.clone())
        } else {
            (made(Made::Rows), made(Made::Cols))
        };
        self.rows(encoder, rows_name, rows, (size[1], 1), &|pass, slot, n| {
            pass.set_pipeline(&box_rows);
            pass.set_bind_group(0, &along, &[slot]);
            pass.dispatch_workgroups(groups(size[0], ROW_TILE), n, 1);
        })?;
        let blocks = (groups(size[1], COL_H), 1);
        self.rows(encoder, cols_name, cols, blocks, &|pass, slot, n| {
            pass.set_pipeline(&box_cols);
            pass.set_bind_group(0, &down, &[slot]);
            pass.dispatch_workgroups(groups(size[0], COL_W), n, 1);
        })
    }

    /// Whether the one-pass kernels take `radius`: it is one they fit
    /// at, and the kernels are not asked for as they were.
    fn fused(&self, radius: u32) -> bool {
        radius <= FUSED_TO_RADIUS && !self.ctx.shaders_unoptimized()
    }

    /// The box mean of `src` into `dst`, another plane, in one pass.
    fn box_mean_fused(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        (src, dst): (&wgpu::Texture, &wgpu::Texture),
        size: [u32; 2],
        radius: u32,
    ) -> Result<()> {
        let params = Params {
            size,
            radius,
            ..self.base
        };
        let ((pw, ph), _) = fused_patches(radius);
        let box_mean = self
            .ctx
            .local_contrast
            .made(&self.ctx.device, Made::BoxMean, radius);
        let group = self.group(src, dst);
        let patches = (groups(size[1], ph), 1);
        let name = "local: box_mean, one pass";
        self.rows(encoder, name, params, patches, &|pass, slot, n| {
            pass.set_pipeline(&box_mean);
            pass.set_bind_group(0, &group, &[slot]);
            pass.dispatch_workgroups(groups(size[0], pw), n, 1);
        })
    }

    /// The reference's `guided_filter` of `input` by itself at full
    /// size: the averaged intercept left in `a` and the averaged slope
    /// in `b`, for the base `a + b * input` to be taken where it is
    /// read.
    fn guided_filter(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        input: &wgpu::Texture,
        work: &Work,
        size: [u32; 2],
        radius: u32,
        epsilon: f32,
    ) -> Result<()> {
        let p = &self.ctx.local_contrast;
        let (a, b) = match (work.a.as_ref(), work.b.as_ref()) {
            (Some(a), Some(b)) => (a, b),
            _ => unreachable!("the run's needs made the slope and intercept"),
        };
        if self.fused(radius) {
            // The line in every window, from the plane in one pass: the
            // intercept into the scratch and the slope into `a`. Then
            // each averaged over the windows, into `b` and into `a`.
            let view = |t: &wgpu::Texture| t.create_view(&Default::default());
            let group = self
                .ctx
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("local contrast moments"),
                    layout: &p.moments_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.uniforms.binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&view(input)),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&view(&work.tmp)),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&view(a)),
                        },
                    ],
                });
            let params = Params {
                size,
                radius,
                epsilon,
                ..self.base
            };
            let (_, (pw, ph)) = fused_patches(radius);
            let moments = p.made(&self.ctx.device, Made::Moments, radius);
            let patches = (groups(size[1], ph), 1);
            let name = "local: moments, one pass";
            self.rows(encoder, name, params, patches, &|pass, slot, n| {
                pass.set_pipeline(&moments);
                pass.set_bind_group(0, &group, &[slot]);
                pass.dispatch_workgroups(groups(size[0], pw), n, 1);
            })?;
            self.box_mean_fused(encoder, (a, b), size, radius)?;
            return self.box_mean_fused(encoder, (&work.tmp, a), size, radius);
        }
        // a: the mean; b: the mean of the squares.
        self.box_mean(encoder, (input, &work.tmp, a), size, radius, false)?;
        self.box_mean(encoder, (input, &work.tmp, b), size, radius, true)?;
        // b: the slope; a: the intercept.
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let coef = self
            .ctx
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("local contrast coefficients"),
                layout: &p.coef_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms.binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(&view(a)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(&view(b)),
                    },
                ],
            });
        let params = Params {
            size,
            epsilon,
            ..self.base
        };
        let sixteens = (groups(size[1], 16), 16);
        let name = "local: coefficients";
        self.rows(encoder, name, params, sixteens, &|pass, slot, n| {
            pass.set_pipeline(&p.coefficients);
            pass.set_bind_group(0, &coef, &[slot]);
            pass.dispatch_workgroups(groups(size[0], 16), n, 1);
        })?;
        // Each averaged over the windows.
        self.box_mean(encoder, (b, &work.tmp, b), size, radius, false)?;
        self.box_mean(encoder, (a, &work.tmp, a), size, radius, false)
    }

    /// The reference's `coarse_guided_filter`'s stages on the grid:
    /// the averaged slope left in `grid.sq` and the averaged intercept
    /// in `grid.mean`, over the pixels their windows hold, for the
    /// apply to take back to full size.
    fn coarse_guided_filter(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        input: &wgpu::Texture,
        grid: &Grid,
        full: [u32; 2],
        epsilon: f32,
    ) -> Result<()> {
        let p = &self.ctx.local_contrast;
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let size = [grid.width, grid.height];
        let blocks = self
            .ctx
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("local contrast blocks"),
                layout: &p.blocks_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms.binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view(input)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&view(&grid.mean)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&view(&grid.sq)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&view(&grid.share)),
                    },
                ],
            });
        let params = Params {
            size: full,
            grid: size,
            step: grid.step,
            ..self.base
        };
        let sixteens = (groups(size[1], 16), 16);
        let name = "local: block_sums";
        self.rows(encoder, name, params, sixteens, &|pass, slot, n| {
            pass.set_pipeline(&p.block_sums);
            pass.set_bind_group(0, &blocks, &[slot]);
            pass.dispatch_workgroups(groups(size[0], 16), n, 1);
        })?;
        // A window's pixels as a share of its blocks, then the
        // filter's first stages on the grid.
        let r = grid.radius;
        self.box_mean(
            encoder,
            (&grid.share, &grid.tmp, &grid.held),
            size,
            r,
            false,
        )?;
        self.box_mean(encoder, (&grid.mean, &grid.tmp, &grid.mean), size, r, false)?;
        self.box_mean(encoder, (&grid.sq, &grid.tmp, &grid.sq), size, r, false)?;
        let coef = self
            .ctx
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("local contrast grid coefficients"),
                layout: &p.grid_coef_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms.binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(&view(&grid.mean)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(&view(&grid.sq)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::TextureView(&view(&grid.held)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: wgpu::BindingResource::TextureView(&view(&grid.share)),
                    },
                ],
            });
        let slot = self.uniforms.push(
            &self.ctx.queue,
            &Params {
                size,
                epsilon,
                ..self.base
            },
        );
        self.ctx
            .kernel(encoder, "local: grid_coefficients", |pass| {
                pass.set_pipeline(&p.grid_coefficients);
                pass.set_bind_group(0, &coef, &[slot]);
                pass.dispatch_workgroups(groups(size[0], 16), groups(size[1], 16), 1);
            })?;
        self.box_mean(encoder, (&grid.sq, &grid.tmp, &grid.sq), size, r, false)?;
        self.box_mean(encoder, (&grid.mean, &grid.tmp, &grid.mean), size, r, false)?;
        self.ctx.kernel(encoder, "local: grid_divide", |pass| {
            pass.set_pipeline(&p.grid_divide);
            pass.set_bind_group(0, &coef, &[slot]);
            pass.dispatch_workgroups(groups(size[0], 16), groups(size[1], 16), 1);
        })
    }
}

impl Context {
    /// [`greycard_core::develop::local_contrast::local_contrast`] on a
    /// picture already on the GPU: the result a new [`Image`] for the
    /// sharpen to read, in full floats, with its own threshold to find.
    /// The stats come back as the reference gives them.
    pub fn local_contrast(
        &self,
        image: &Image,
        options: &LocalContrastOptions,
        clip_level: f32,
    ) -> Result<(Image, LocalContrastStats)> {
        let (w, h) = (image.width, image.height);
        self.scoped("the local contrast", || {
            let texture = picture_texture(
                &self.device,
                "after the local contrast, full floats",
                (w, h),
                wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
            );
            let stats =
                self.local_contrast_into(image, options, clip_level, Output::Full(&texture))?;
            Ok((
                Image {
                    texture,
                    width: w,
                    height: h,
                    threshold: OnceLock::new(),
                },
                stats,
            ))
        })
    }

    /// The same, the result into `out`, a texture from
    /// [`Context::viewport_texture`] of the picture's size, its alpha
    /// zero: for the viewport when the sharpen is off.
    pub fn local_contrast_to_viewport(
        &self,
        image: &Image,
        options: &LocalContrastOptions,
        clip_level: f32,
        out: &wgpu::Texture,
    ) -> Result<LocalContrastStats> {
        if out.width() != image.width || out.height() != image.height {
            return Err(Error::Unsupported(format!(
                "a {}x{} output for a {}x{} picture",
                out.width(),
                out.height(),
                image.width,
                image.height
            )));
        }
        self.scoped("the local contrast", || {
            self.local_contrast_into(image, options, clip_level, Output::Half(out))
        })
    }

    /// The reference's own signature: the local contrast on a working
    /// image in place. Uploads, runs and reads back, so it is for the
    /// CLI and the tests, not a slider.
    pub fn local_contrast_image(
        &self,
        image: &mut WorkingImage,
        options: &LocalContrastOptions,
        clip_level: f32,
    ) -> Result<LocalContrastStats> {
        let uploaded = self.upload(image)?;
        let (out, stats) = self.local_contrast(&uploaded, options, clip_level)?;
        *image = self.download(&out)?;
        Ok(stats)
    }

    fn local_contrast_into(
        &self,
        image: &Image,
        options: &LocalContrastOptions,
        clip_level: f32,
        out: Output<'_>,
    ) -> Result<LocalContrastStats> {
        let p = &self.local_contrast;
        let (w, h) = (image.width, image.height);
        let (texture_radius, clarity_radius) = reference::radii(w as usize, h as usize);
        let structure_radius = reference::structure_radius(w as usize, h as usize);
        let stats = LocalContrastStats {
            texture_radius,
            clarity_radius,
            structure_radius,
        };
        let step = reference::clarity_step(clarity_radius);
        let structure_step = reference::structure_step(structure_radius);
        let reach = |radius: usize, step: usize| {
            if step > 1 {
                reference::coarse_radius(radius, step)
            } else {
                radius
            }
        };
        let widest = texture_radius
            .max(reach(clarity_radius, step))
            .max(reach(structure_radius, structure_step));
        // Not reached on a picture any device takes; see MAX_RADIUS.
        if widest > MAX_RADIUS {
            return Err(Error::Unsupported(format!(
                "a box radius of {widest} pixels; the shader takes up to {MAX_RADIUS}"
            )));
        }
        let texture_on = options.texture != 0.0;
        let clarity_on = options.clarity != 0.0;
        let structure_on = options.structure != 0.0;
        // Structure's top is Clarity's base, so Clarity's filter runs
        // for either.
        let clarity_filter = clarity_on || structure_on;
        let needs = Needs {
            ab: texture_on
                || (clarity_filter && step == 1)
                || (structure_on && structure_step == 1),
            gain: texture_on,
            grid: clarity_filter && step > 1,
            top: structure_on,
            structure_grid: structure_on && structure_step > 1,
        };

        // The planes this run needs: on a discrete GPU those kept from
        // the last run, made up to this run's needs; else made for this
        // run alone, and let go once it is submitted (the device keeps
        // them alive until it has run).
        let mut guard = p.work.lock().unwrap_or_else(|e| e.into_inner());
        let mut own = None;
        let mut made = true;
        let work: &Work = if p.keeps() {
            match guard.as_mut() {
                Some(work) if work.width == w && work.height == h => {
                    work.fit(&self.device, needs);
                    made = false;
                }
                _ => {
                    *guard = None;
                    *guard = Some(Work::new(&self.device, w, h, needs));
                }
            }
            guard.as_ref().expect("made, or kept")
        } else {
            *guard = None;
            own.insert(Work::new(&self.device, w, h, needs))
        };
        // A set just made, and the texture the result goes to, filled
        // one by one under the pacing.
        let pacer = self.pacer();
        if made {
            self.prime(&pacer, &work.textures())?;
        }
        match &out {
            Output::Half(t) | Output::Full(t) => self.prime(&pacer, &[t])?,
        }

        let (shadow, highlight) = (
            reference::CLARITY_SHADOW_FADE,
            reference::CLARITY_HIGHLIGHT_FADE,
        );
        let base = Params {
            size: [w, h],
            clip_level,
            has_clip: clip_level.is_finite() as u32,
            luma: [
                reference::LUMA[0],
                reference::LUMA[1],
                reference::LUMA[2],
                reference::MID_GREY,
            ],
            fade: [shadow.0, shadow.1, highlight.0, highlight.1],
            floor: reference::FLOOR,
            clip_fade: reference::CLIP_FADE,
            knee: reference::STRUCTURE_KNEE,
            ..Default::default()
        };
        let slots = if pacer.armed() {
            SLOTS * u64::from(crate::pace::MOST_PIECES)
        } else {
            SLOTS
        };
        let uniforms = Uniforms::new(&self.device, "local contrast params", slots);
        let passes = Passes {
            ctx: self,
            uniforms: &uniforms,
            base,
            pacer: &pacer,
        };
        let sixteens = (groups(h, 16), 16);
        let size = [w, h];
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let or_spare = |t: Option<&'_ wgpu::Texture>| view(t.unwrap_or(&p.spare_plane));

        let mut encoder = self.encoder("local contrast");
        let mut mode = 0;
        self.probe_settle("local: wait for what came before")?;
        {
            // The log luminance, once, from the picture before either
            // band.
            let log = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("local contrast log"),
                layout: &p.log_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniforms.binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&view(&work.log)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 9,
                        resource: wgpu::BindingResource::TextureView(&picture_view(&image.texture)),
                    },
                ],
            });
            let name = "local: log_lum";
            passes.rows(&mut encoder, name, base, sixteens, &|pass, slot, n| {
                pass.set_pipeline(&p.log_lum);
                pass.set_bind_group(0, &log, &[slot]);
                pass.dispatch_workgroups(groups(w, 16), n, 1);
            })?;
            if texture_on {
                mode |= MODE_TEXTURE;
                let k = options.texture.clamp(-1.0, 1.0) * reference::TEXTURE_GAIN;
                passes.guided_filter(
                    &mut encoder,
                    &work.log,
                    work,
                    size,
                    texture_radius as u32,
                    reference::TEXTURE_EPSILON,
                )?;
                let gain = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("local contrast gain"),
                    layout: &p.gain_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: uniforms.binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&or_spare(
                                work.gain.as_ref(),
                            )),
                        },
                        wgpu::BindGroupEntry {
                            binding: 9,
                            resource: wgpu::BindingResource::TextureView(&picture_view(
                                &image.texture,
                            )),
                        },
                        wgpu::BindGroupEntry {
                            binding: 10,
                            resource: wgpu::BindingResource::TextureView(&view(&work.log)),
                        },
                        wgpu::BindGroupEntry {
                            binding: 11,
                            resource: wgpu::BindingResource::TextureView(&or_spare(
                                work.a.as_ref(),
                            )),
                        },
                        wgpu::BindGroupEntry {
                            binding: 12,
                            resource: wgpu::BindingResource::TextureView(&or_spare(
                                work.b.as_ref(),
                            )),
                        },
                    ],
                });
                let (name, params) = ("local: texture_gain", Params { k, ..base });
                passes.rows(&mut encoder, name, params, sixteens, &|pass, slot, n| {
                    pass.set_pipeline(&p.texture_gain);
                    pass.set_bind_group(0, &gain, &[slot]);
                    pass.dispatch_workgroups(groups(w, 16), n, 1);
                })?;
            }
            if clarity_filter {
                if clarity_on {
                    mode |= MODE_CLARITY;
                }
                // The log is done with: low-passed in place, it is the
                // top of Clarity's band, and the guided filter of it
                // the bottom.
                let radius = texture_radius as u32;
                if passes.fused(radius) {
                    // Each mean in one pass: to the scratch and back.
                    let (log, tmp) = (&work.log, &work.tmp);
                    passes.box_mean_fused(&mut encoder, (log, tmp), size, radius)?;
                    passes.box_mean_fused(&mut encoder, (tmp, log), size, radius)?;
                } else {
                    for _ in 0..2 {
                        passes.box_mean(
                            &mut encoder,
                            (&work.log, &work.tmp, &work.log),
                            size,
                            radius,
                            false,
                        )?;
                    }
                }
                match work.grid.as_ref() {
                    Some(grid) => {
                        mode |= MODE_COARSE;
                        passes.coarse_guided_filter(
                            &mut encoder,
                            &work.log,
                            grid,
                            size,
                            reference::CLARITY_EPSILON,
                        )?;
                    }
                    None => passes.guided_filter(
                        &mut encoder,
                        &work.log,
                        work,
                        size,
                        clarity_radius as u32,
                        reference::CLARITY_EPSILON,
                    )?,
                }
            }
            let top = work.top.as_ref();
            if let Some(top) = top {
                // Clarity's base into a plane of its own, Structure's
                // top, and its guided filter of that: exact into the
                // slope and intercept, whose Clarity coefficients the
                // apply no longer reads, or on Structure's own grid.
                mode |= MODE_STRUCTURE;
                let view = |t: &wgpu::Texture| t.create_view(&Default::default());
                let (grid_intercept, grid_slope, grid_step) = match work.grid.as_ref() {
                    Some(g) => (&g.mean, &g.sq, g.step),
                    None => (&p.spare_plane, &p.spare_plane, 1),
                };
                let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("local contrast structure top"),
                    layout: &p.top_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: uniforms.binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&view(top)),
                        },
                        wgpu::BindGroupEntry {
                            binding: 10,
                            resource: wgpu::BindingResource::TextureView(&view(&work.log)),
                        },
                        wgpu::BindGroupEntry {
                            binding: 11,
                            resource: wgpu::BindingResource::TextureView(&or_spare(
                                work.a.as_ref(),
                            )),
                        },
                        wgpu::BindGroupEntry {
                            binding: 12,
                            resource: wgpu::BindingResource::TextureView(&or_spare(
                                work.b.as_ref(),
                            )),
                        },
                        wgpu::BindGroupEntry {
                            binding: 14,
                            resource: wgpu::BindingResource::TextureView(&view(grid_intercept)),
                        },
                        wgpu::BindGroupEntry {
                            binding: 15,
                            resource: wgpu::BindingResource::TextureView(&view(grid_slope)),
                        },
                    ],
                });
                let params = Params {
                    mode: mode & MODE_COARSE,
                    step: grid_step,
                    ..base
                };
                let name = "local: structure_top";
                passes.rows(&mut encoder, name, params, sixteens, &|pass, slot, n| {
                    pass.set_pipeline(&p.structure_top);
                    pass.set_bind_group(0, &group, &[slot]);
                    pass.dispatch_workgroups(groups(w, 16), n, 1);
                })?;
                match work.structure_grid.as_ref() {
                    Some(grid) => {
                        mode |= MODE_STRUCTURE_COARSE;
                        passes.coarse_guided_filter(
                            &mut encoder,
                            top,
                            grid,
                            size,
                            reference::STRUCTURE_EPSILON,
                        )?;
                    }
                    None => passes.guided_filter(
                        &mut encoder,
                        top,
                        work,
                        size,
                        structure_radius as u32,
                        reference::STRUCTURE_EPSILON,
                    )?,
                }
            }
            // The gains onto the picture.
            let k = options.clarity.clamp(-1.0, 1.0) * reference::CLARITY_GAIN;
            let structure_k = options.structure.clamp(-1.0, 1.0) * reference::STRUCTURE_GAIN;
            let (out_half, out_full) = match out {
                Output::Half(t) => (t, &p.spare_full),
                Output::Full(t) => (&p.spare_half, t),
            };
            let (grid_intercept, grid_slope, step) = match work.grid.as_ref() {
                Some(g) => (&g.mean, &g.sq, g.step),
                None => (&p.spare_plane, &p.spare_plane, 1),
            };
            let (structure_intercept, structure_slope, structure_step) =
                match work.structure_grid.as_ref() {
                    Some(g) => (&g.mean, &g.sq, g.step),
                    None => (&p.spare_plane, &p.spare_plane, 1),
                };
            let apply = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("local contrast apply"),
                layout: &p.apply_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniforms.binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 9,
                        resource: wgpu::BindingResource::TextureView(&picture_view(&image.texture)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 10,
                        resource: wgpu::BindingResource::TextureView(&view(&work.log)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 11,
                        resource: wgpu::BindingResource::TextureView(&or_spare(work.a.as_ref())),
                    },
                    wgpu::BindGroupEntry {
                        binding: 12,
                        resource: wgpu::BindingResource::TextureView(&or_spare(work.b.as_ref())),
                    },
                    wgpu::BindGroupEntry {
                        binding: 13,
                        resource: wgpu::BindingResource::TextureView(&or_spare(work.gain.as_ref())),
                    },
                    wgpu::BindGroupEntry {
                        binding: 14,
                        resource: wgpu::BindingResource::TextureView(&view(grid_intercept)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 15,
                        resource: wgpu::BindingResource::TextureView(&view(grid_slope)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 16,
                        resource: wgpu::BindingResource::TextureView(&view(out_half)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 17,
                        resource: wgpu::BindingResource::TextureView(&picture_view(out_full)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 18,
                        resource: wgpu::BindingResource::TextureView(&or_spare(top)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 19,
                        resource: wgpu::BindingResource::TextureView(&view(structure_intercept)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 20,
                        resource: wgpu::BindingResource::TextureView(&view(structure_slope)),
                    },
                ],
            });
            let params = Params {
                k,
                mode,
                step,
                structure_k,
                structure_step,
                ..base
            };
            let name = "local: apply";
            passes.rows(&mut encoder, name, params, sixteens, &|pass, slot, n| {
                pass.set_pipeline(match out {
                    Output::Half(_) => &p.apply_half,
                    Output::Full(_) => &p.apply_full,
                });
                pass.set_bind_group(0, &apply, &[slot]);
                pass.dispatch_workgroups(groups(w, 16), n, 1);
            })?;
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(stats)
    }
}

#[cfg(test)]
mod tests {
    /// The shader parses and validates without a device, so a typo is
    /// found by the suite and not by a black viewport.
    #[test]
    fn the_shader_parses_and_validates() {
        let source = with_halves!("local_contrast.wgsl");
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("local_contrast.wgsl:\n{}", e.emit_to_string(source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("local_contrast.wgsl: {e:?}"));
    }

    /// The uniform's fields sit where the WGSL `Params` puts them.
    #[test]
    fn the_params_are_laid_out_as_the_shader_reads_them() {
        use super::Params;
        use std::mem::offset_of;
        assert_eq!(offset_of!(Params, size), 0);
        assert_eq!(offset_of!(Params, radius), 8);
        assert_eq!(offset_of!(Params, square), 12);
        assert_eq!(offset_of!(Params, epsilon), 16);
        assert_eq!(offset_of!(Params, k), 20);
        assert_eq!(offset_of!(Params, clip_level), 24);
        assert_eq!(offset_of!(Params, has_clip), 28);
        assert_eq!(offset_of!(Params, grid), 32);
        assert_eq!(offset_of!(Params, step), 40);
        assert_eq!(offset_of!(Params, mode), 44);
        assert_eq!(offset_of!(Params, luma), 48);
        assert_eq!(offset_of!(Params, fade), 64);
        assert_eq!(offset_of!(Params, floor), 80);
        assert_eq!(offset_of!(Params, clip_fade), 84);
        assert_eq!(offset_of!(Params, structure_k), 88);
        assert_eq!(offset_of!(Params, structure_step), 92);
        assert_eq!(offset_of!(Params, knee), 96);
        assert_eq!(std::mem::size_of::<Params>(), 112);
        // And the shader's struct is the same size.
        let source = with_halves!("local_contrast.wgsl");
        let module = naga::front::wgsl::parse_str(source).expect("the shader parses");
        let mut layouter = naga::proc::Layouter::default();
        layouter
            .update(module.to_ctx())
            .expect("the shader lays out");
        let (handle, _) = module
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some("Params"))
            .expect("the shader's Params");
        assert_eq!(
            layouter[handle].size as usize,
            std::mem::size_of::<Params>()
        );
    }

    /// The shader's workgroup memory holds the widest window the host
    /// lets through.
    #[test]
    fn the_tiles_hold_the_widest_window() {
        use super::{COL_H, COL_W, MAX_RADIUS, ROW_TILE};
        let r = MAX_RADIUS as u32;
        assert!(ROW_TILE + 2 * r <= 512);
        assert!(COL_W * (COL_H + 2 * r) <= 2304);
    }

    /// The kernels made for a radius parse and validate at every
    /// radius a run can ask for at the ends and between, and the
    /// one-pass kernels at each of theirs.
    #[test]
    fn the_kernels_made_for_a_radius_parse_and_validate() {
        use super::{FUSED_TO_RADIUS, MAX_RADIUS, box_source, fused_source};
        let check = |what: &str, source: String| {
            let module = naga::front::wgsl::parse_str(&source)
                .unwrap_or_else(|e| panic!("{what}:\n{}", e.emit_to_string(&source)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{what}: {e:?}"));
        };
        for radius in [0, 1, 3, 8, 37, 63, MAX_RADIUS as u32] {
            check(&format!("the box passes at {radius}"), box_source(radius));
        }
        for radius in 0..=FUSED_TO_RADIUS {
            check(
                &format!("the one-pass kernels at {radius}"),
                fused_source(radius),
            );
        }
    }

    /// The one-pass kernels' arrays fit a workgroup's memory at every
    /// radius they take, and a patch is a whole number of threads'
    /// worth of pixels.
    #[test]
    fn the_one_pass_patches_fit_a_workgroups_memory() {
        use super::{FUSED_TO_RADIUS, WORKGROUP_FLOATS, fused_patches};
        for radius in 0..=FUSED_TO_RADIUS {
            let (b, m) = fused_patches(radius);
            for ((pw, ph), row_arrays) in [(b, 1), (m, 2)] {
                let cells =
                    (pw + 2 * radius) * (ph + 2 * radius) + row_arrays * pw * (ph + 2 * radius);
                assert!(cells <= WORKGROUP_FLOATS, "radius {radius}: {cells} floats");
                assert_eq!(pw * ph % 256, 0, "radius {radius}");
            }
        }
    }
}
