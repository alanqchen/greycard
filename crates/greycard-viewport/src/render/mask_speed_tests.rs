//! What a mask costs the viewport's draw, timed on the device: an
//! ignored measurement. A frame of each size in `GREYCARD_MASK_SIZES`
//! (`WxH,WxH`; default a 24 MP and a 102 MP frame's developed sizes)
//! drawn to a 2560x1600 view, fitted and at 1:1, under no mask and
//! under one, four and eight of each kind: a radial, a linear, a brush
//! (a raster layer), a brush that has cut (two layers), a learned
//! mask's wide raster, a luminance window and a color window.
//!
//! Each draw is the shader as it is and the shader with the masks'
//! sums as they were (`masks_was`), alternated in one process;
//! least and median of the draws, their ratio, and the two pictures
//! compared byte for byte. Built optimized (`--release`) for the times.

use super::*;
use greycard_edit::brush::{Op, Raster, Stroke};
use greycard_edit::mask::{Component, Mode, Shape};
use greycard_edit::{Look, Mask};
use greycard_render::finish::Baked;
use std::time::Instant;

const VIEW: (u32, u32) = (2560, 1600);
const DRAWS: usize = 12;

fn load() -> String {
    std::process::Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// The least and the median of `ms`.
fn least_median(ms: &[f64]) -> (f64, f64) {
    let mut v = ms.to_vec();
    v.sort_by(f64::total_cmp);
    (v[0], v[v.len() / 2])
}

fn sizes() -> Vec<(u32, u32)> {
    let given = std::env::var("GREYCARD_MASK_SIZES").unwrap_or_default();
    let read: Vec<(u32, u32)> = given
        .split(',')
        .filter_map(|s| {
            let (a, b) = s.trim().split_once('x')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        })
        .collect();
    if read.is_empty() {
        vec![(6048, 4032), (11656, 8742)]
    } else {
        read
    }
}

/// A developed picture of `w` by `h`: hue across and lightness in
/// steps, so the range masks have something to read; written in bands.
fn source(device: &gpu::Device, queue: &gpu::Queue, w: u32, h: u32) -> gpu::Texture {
    let texture = device.create_texture(&gpu::TextureDescriptor {
        label: Some("developed"),
        size: gpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format: gpu::TextureFormat::Rgba16Float,
        usage: gpu::TextureUsages::TEXTURE_BINDING
            | gpu::TextureUsages::STORAGE_BINDING
            | gpu::TextureUsages::COPY_SRC
            | gpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let rows = 64u32;
    let one = half::f16::from_f32(1.0);
    let band: Vec<half::f16> = (0..rows)
        .flat_map(|y| {
            (0..w).flat_map(move |x| {
                let t = x as f32 / w as f32 * std::f32::consts::TAU * 3.0;
                let v = 0.02 + 0.6 * ((x / 16 + y / 16) % 7) as f32 / 6.0;
                [
                    half::f16::from_f32(v * (0.6 + 0.4 * t.cos())),
                    half::f16::from_f32(v * (0.6 + 0.4 * (t + 2.1).cos())),
                    half::f16::from_f32(v * (0.6 + 0.4 * (t + 4.2).cos())),
                    one,
                ]
            })
        })
        .collect();
    let mut y = 0;
    while y < h {
        let n = rows.min(h - y);
        queue.write_texture(
            gpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: gpu::Origin3d { x: 0, y, z: 0 },
                aspect: gpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&band[..(w * n * 4) as usize]),
            gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 8),
                rows_per_image: Some(n),
            },
            gpu::Extent3d {
                width: w,
                height: n,
                depth_or_array_layers: 1,
            },
        );
        y += n;
    }
    queue.submit([]);
    texture
}

fn strokes(n: usize, aspect: f32, op: Op) -> Vec<Stroke> {
    (0..n)
        .map(|k| {
            let mut s = Stroke::new(op, 0.03, 0.5, 1.0);
            let v = (0.1 + 0.8 * k as f32 / n.max(1) as f32) * aspect;
            s.points = (0..40)
                .map(|i| {
                    let t = i as f32 / 39.0;
                    [0.1 + 0.8 * t, v + 0.02 * (t * 20.0).sin()]
                })
                .collect();
            s
        })
        .collect()
}

/// The kinds of mask the measurement draws.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Radial,
    Linear,
    Brush,
    BrushCut,
    Wide,
    Luminance,
    Color,
    /// A mask of four shapes: a learned raster, less a radial, with a
    /// brush on it, inside a luminance window.
    Joined,
    /// A linear with every part of a look on it: a mixer, a white
    /// balance, a color, a tint.
    Looks,
}

const KINDS: [Kind; 9] = [
    Kind::Radial,
    Kind::Linear,
    Kind::Brush,
    Kind::BrushCut,
    Kind::Wide,
    Kind::Luminance,
    Kind::Color,
    Kind::Joined,
    Kind::Looks,
];

/// The rasters the kinds read, made once a frame.
struct Rasters {
    brush: Arc<Raster>,
    cut: Arc<Raster>,
    wide: Arc<Raster>,
}

impl Rasters {
    fn of(aspect: f32) -> Self {
        let mut cut = strokes(12, aspect, Op::Add);
        cut.extend(strokes(5, aspect, Op::Subtract));
        let ww = greycard_edit::brush::WIDE_RASTER_WIDTH;
        let wh = greycard_edit::brush::raster_height(ww, aspect);
        let blob: Vec<u8> = (0..wh)
            .flat_map(|y| {
                (0..ww).map(move |x| {
                    let (u, v) = (x as f32 / ww as f32, y as f32 / wh as f32);
                    (255.0 * (0.5 + 0.5 * ((u * 9.0).sin() * (v * 7.0).cos()))).round() as u8
                })
            })
            .collect();
        Self {
            brush: Arc::new(Raster::of(&strokes(20, aspect, Op::Add), aspect)),
            cut: Arc::new(Raster::of(&cut, aspect)),
            wide: Arc::new(Raster::from_data(aspect, ww, blob)),
        }
    }
}

/// The `k`th local of `kind` on a frame `aspect` tall.
fn local(kind: Kind, k: usize, aspect: f32, rasters: &Rasters) -> Local {
    let t = k as f32 / 8.0;
    let radial = Shape::Radial {
        center: [
            0.2 + 0.6 * t,
            (0.3 + 0.4 * ((k * 3) % 8) as f32 / 8.0) * aspect,
        ],
        radius: [0.25, 0.2],
        angle: 20.0 * k as f32,
        feather: 0.5,
    };
    let luminance = Shape::Luminance {
        low: 0.2 + 0.05 * t,
        high: 0.7,
        low_feather: 0.1,
        high_feather: 0.1,
    };
    let one = |shape: Shape| Component {
        shape,
        ..Default::default()
    };
    let brush = || Shape::Brush {
        strokes: Vec::new(),
    };
    let (components, held): (Vec<Component>, Vec<Option<RasterRef>>) = match kind {
        Kind::Radial => (vec![one(radial)], vec![None]),
        Kind::Linear | Kind::Looks => (
            vec![one(Shape::Linear {
                from: [0.1 + 0.5 * t, 0.1 * aspect],
                to: [0.4 + 0.5 * t, 0.9 * aspect],
                curvature: 0.0,
            })],
            vec![None],
        ),
        Kind::Brush => (
            vec![one(brush())],
            vec![Some(RasterRef(Arc::new((*rasters.brush).clone())))],
        ),
        Kind::BrushCut => (
            vec![one(radial), one(brush())],
            vec![None, Some(RasterRef(Arc::new((*rasters.cut).clone())))],
        ),
        Kind::Wide => (
            vec![one(Shape::Sky { picks: Vec::new() })],
            vec![Some(RasterRef(Arc::new((*rasters.wide).clone())))],
        ),
        Kind::Luminance => (vec![one(luminance)], vec![None]),
        Kind::Color => (vec![one(Shape::color_at(45.0 * k as f32))], vec![None]),
        Kind::Joined => (
            vec![
                one(Shape::Subject {}),
                Component {
                    shape: radial,
                    mode: Mode::Subtract,
                    ..Default::default()
                },
                one(brush()),
                Component {
                    shape: luminance,
                    mode: Mode::Intersect,
                    ..Default::default()
                },
            ],
            vec![
                Some(RasterRef(Arc::new((*rasters.brush).clone()))),
                None,
                Some(RasterRef(Arc::new((*rasters.cut).clone()))),
                None,
            ],
        ),
    };
    let mut look = Look::default();
    look.light.exposure = 0.3 + 0.05 * t;
    look.light.tone.contrast = 1.1;
    if kind == Kind::Looks {
        look.mixer.enabled = true;
        look.mixer.hue[k % 8] = 20.0;
        look.mixer.saturation[(k + 3) % 8] = 0.4;
        look.mixer.luminance[(k + 5) % 8] = -0.5;
        look.color.enabled = true;
        look.color.saturation = 0.2;
        look.color.vibrance = 0.3;
    }
    let mut baked = Baked::of(&look);
    if kind == Kind::Looks {
        baked.white = Some([
            [1.05 + 0.01 * t, 0.01, 0.0],
            [0.0, 1.0, 0.02],
            [0.01, 0.0, 0.9 - 0.01 * t],
        ]);
    }
    Local {
        baked,
        mask: Mask {
            components,
            ..Default::default()
        },
        enabled: true,
        aspect,
        rasters: held,
        refined: None,
        depth: None,
        opacity: 1.0,
    }
}

/// How many of a `w` by `h` picture's bytes differ, and the most by.
fn differing(a: &image::RgbaImage, b: &image::RgbaImage) -> (usize, u8) {
    a.as_raw()
        .iter()
        .zip(b.as_raw())
        .fold((0, 0), |(n, most), (x, y)| {
            let d = x.abs_diff(*y);
            (n + usize::from(d > 0), most.max(d))
        })
}

#[test]
#[ignore = "a measurement: needs a GPU that takes the frame's textures"]
fn the_masks_draws_timed() {
    let limits = gpu::Limits {
        max_texture_dimension_2d: 16384,
        ..Default::default()
    };
    let Some((device, queue)) = crate::testing::device_with("the masks' measurement", limits)
    else {
        return;
    };
    let wait = || {
        let _ = device.poll(gpu::PollType::wait_indefinitely());
    };
    let only = std::env::var("GREYCARD_MASK_KIND").ok();
    for (w, h) in sizes() {
        let aspect = h as f32 / w as f32;
        let texture = source(&device, &queue, w, h);
        wait();
        // The shader as it is, then as it was.
        let mut renderers = [
            ("now", Renderer::new(&device, &queue)),
            (
                "was",
                Renderer::with_shader(&device, &queue, &super::masks_was::shader()),
            ),
        ];
        for (_, r) in &mut renderers {
            r.set_source(texture.clone());
        }
        let rasters = Rasters::of(aspect);
        let views = [("fit", VIEW.0 as f32 / w as f32), ("1:1", 1.0)];
        eprintln!(
            "MASKDRAW {w}x{h} ({:.1} MP), a view of {}x{}; ms a draw, least/median of {DRAWS}; load {}",
            (w as f64 * h as f64) / 1e6,
            VIEW.0,
            VIEW.1,
            load()
        );
        for (zoom_name, zoom) in views {
            if std::env::var("GREYCARD_MASK_ZOOM").is_ok_and(|z| z != zoom_name) {
                continue;
            }
            let view_of = |locals: Vec<Local>, k: usize| {
                let mut view = View::blank();
                view.zoom = zoom;
                view.center = (w as f32 / 2.0, h as f32 / 2.0);
                view.plane = (w as f32, h as f32);
                view.frame_size = (w as f32, h as f32);
                view.light.exposure = 0.01 * k as f32;
                // The picture's own look does what the masks' do, so a
                // mask's cost is its own and not the tone's it wakes.
                view.light.tone.contrast = 1.1;
                view.locals = locals;
                view
            };
            let mut cases: Vec<(String, Vec<Local>)> = vec![("none x0".into(), Vec::new())];
            for kind in KINDS {
                if only
                    .as_ref()
                    .is_some_and(|o| !format!("{kind:?}").eq_ignore_ascii_case(o))
                {
                    continue;
                }
                let counts: Vec<usize> = std::env::var("GREYCARD_MASK_COUNTS")
                    .ok()
                    .map(|s| s.split(',').filter_map(|n| n.parse().ok()).collect())
                    .unwrap_or_else(|| vec![1, 4, 8]);
                for n in counts {
                    cases.push((
                        format!("{kind:?} x{n}"),
                        (0..n).map(|k| local(kind, k, aspect, &rasters)).collect(),
                    ));
                }
            }
            for (name, locals) in cases {
                // The first draws pay for the rasters' upload.
                for (_, r) in &mut renderers {
                    let _ = r.render(VIEW.0, VIEW.1, &view_of(locals.clone(), 100));
                    wait();
                    let _ = r.render(VIEW.0, VIEW.1, &view_of(locals.clone(), 101));
                    wait();
                }
                let mut times = [Vec::new(), Vec::new()];
                let mut pictures = [None, None];
                for k in 0..DRAWS {
                    for (i, (_, r)) in renderers.iter_mut().enumerate() {
                        let view = view_of(locals.clone(), k);
                        let started = Instant::now();
                        let (target, _) = r.render(VIEW.0, VIEW.1, &view);
                        wait();
                        times[i].push(started.elapsed().as_secs_f64() * 1e3);
                        if k == DRAWS - 1 {
                            pictures[i] = Some(r.read_back(&target).expect("read back"));
                        }
                    }
                }
                let (now, was) = (least_median(&times[0]), least_median(&times[1]));
                let (differ, most) = differing(
                    pictures[0].as_ref().expect("drawn"),
                    pictures[1].as_ref().expect("drawn"),
                );
                eprintln!(
                    "MASKDRAW {w}x{h} {zoom_name} {name:<14} was {:6.2}/{:6.2}  now {:6.2}/{:6.2}  \
                     x{:.2}  differ {differ} bytes, most {most}",
                    was.0,
                    was.1,
                    now.0,
                    now.1,
                    was.0 / now.0,
                );
            }
        }
        eprintln!("MASKDRAW {w}x{h} done; load {}", load());
    }
}
