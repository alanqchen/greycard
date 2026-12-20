//! What the plain draw costs, the picture under no mask, timed on the
//! device: ignored measurements, and the test that holds the shader as
//! it is to the shader as it was (`plain_was`), within a level's
//! rounding.
//!
//! The measurements draw each frame named in `GREYCARD_PLAIN_FRAMES`
//! (raws, `;` between them; developed on the CPU at the defaults, the
//! halves kept in `GREYCARD_PLAIN_CACHE` when that names a folder) to a
//! 2560x1600 view, fitted and at 1:1. Without frames, a synthetic
//! picture of a 24 MP and a 102 MP frame's sizes.
//!
//! - `the_plain_draw_s_stages_timed`: the shader stopped after each
//!   stage in turn, every stop drawn alternately in one run; a stage's
//!   cost is its stop's time less the one before. Of the shader as it
//!   was (`plain_was`) with `GREYCARD_PLAIN_WAS` set.
//! - `the_plain_draws_timed`: the shader as it is and as it was,
//!   alternated, under each global tool and several together.
//! - `variants_timed`: every `.wgsl` in the folder
//!   `GREYCARD_PLAIN_VARIANTS` names drawn in the shader's place,
//!   alternately with it, and compared with it: for trying a change
//!   before making it. A stop inside a function does not time what
//!   comes before it (the device may work past a branch), so a part's
//!   cost is found by drawing a shader without it.
//!
//! `GREYCARD_PLAIN_CASES` names the edits to draw (`;` between them).
//!
//! Built optimized (`--release`) for the times; each prints the load
//! average beside its numbers.

use super::*;
use greycard_edit::Edit;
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

/// The least, the median and the most of `ms`.
fn spread(ms: &[f64]) -> (f64, f64, f64) {
    let mut v = ms.to_vec();
    v.sort_by(f64::total_cmp);
    (v[0], v[v.len() / 2], v[v.len() - 1])
}

/// A picture to draw: its name, its halves, and its guide plane.
struct Frame {
    name: String,
    halves: Halves,
    guide: Option<greycard_render::finish::Guide>,
}

/// A picture of `w` by `h` with hue across and lightness in steps.
fn synthetic(w: u32, h: u32) -> Halves {
    use rayon::prelude::*;
    let mut pixels = vec![half::f16::ZERO; (w * h * 4) as usize];
    pixels
        .par_chunks_mut((w * 4) as usize)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, o) in row.chunks_mut(4).enumerate() {
                let t = x as f32 / w as f32 * std::f32::consts::TAU * 3.0;
                let v = 0.02 + 0.9 * ((x / 16 + y / 16) % 7) as f32 / 6.0;
                o[0] = half::f16::from_f32(v * (0.6 + 0.4 * t.cos()));
                o[1] = half::f16::from_f32(v * (0.6 + 0.4 * (t + 2.1).cos()));
                o[2] = half::f16::from_f32(v * (0.6 + 0.4 * (t + 4.2).cos()));
            }
        });
    Halves {
        width: w,
        height: h,
        pixels,
    }
}

/// The halves as the picture the guide plane is made of.
fn image_of(halves: &Halves) -> greycard_core::image::WorkingImage {
    greycard_core::image::WorkingImage {
        width: halves.width as usize,
        height: halves.height as usize,
        data: halves
            .pixels
            .chunks(4)
            .flat_map(|p| [p[0].to_f32(), p[1].to_f32(), p[2].to_f32()])
            .collect(),
    }
}

/// A raw developed at the defaults, or its halves as the cache kept
/// them.
fn developed(path: &std::path::Path) -> Halves {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let kept = std::env::var_os("GREYCARD_PLAIN_CACHE")
        .map(|d| std::path::PathBuf::from(d).join(format!("{stem}.halves")));
    if let Some(bytes) = kept.as_ref().and_then(|k| std::fs::read(k).ok()) {
        let size = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four"));
        return Halves {
            width: size(0),
            height: size(4),
            pixels: bytemuck::pod_collect_to_vec(&bytes[8..]),
        };
    }
    let frame = greycard_core::decode::decode_path(path).expect("decoding");
    let image = greycard_core::develop(&frame, &greycard_core::DevelopSettings::default())
        .expect("developing")
        .image;
    let halves = Halves::from_image(&image, None);
    if let Some(k) = kept {
        let mut bytes = Vec::with_capacity(8 + halves.pixels.len() * 2);
        bytes.extend_from_slice(&halves.width.to_le_bytes());
        bytes.extend_from_slice(&halves.height.to_le_bytes());
        bytes.extend_from_slice(bytemuck::cast_slice(&halves.pixels));
        std::fs::write(k, bytes).expect("keeping the halves");
    }
    halves
}

fn frames() -> Vec<Frame> {
    let named = std::env::var("GREYCARD_PLAIN_FRAMES").unwrap_or_default();
    let paths: Vec<&str> = named.split(';').filter(|s| !s.trim().is_empty()).collect();
    if paths.is_empty() {
        return [(6048, 4032), (11656, 8742)]
            .into_iter()
            .map(|(w, h)| Frame {
                name: format!("synthetic {w}x{h}"),
                halves: synthetic(w, h),
                guide: None,
            })
            .collect();
    }
    paths
        .into_iter()
        .map(|p| {
            let halves = developed(std::path::Path::new(p.trim()));
            let guide = greycard_render::finish::guide_plane(&image_of(&halves));
            Frame {
                name: format!("{}x{}", halves.width, halves.height),
                halves,
                guide: Some(guide),
            }
        })
        .collect()
}

/// The halves on the device, in bands.
fn texture_of(device: &gpu::Device, queue: &gpu::Queue, halves: &Halves) -> gpu::Texture {
    let (w, h) = (halves.width, halves.height);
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
            | gpu::TextureUsages::COPY_SRC
            | gpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let rows = 512u32;
    let mut y = 0;
    while y < h {
        let n = rows.min(h - y);
        let from = (y * w * 4) as usize;
        queue.write_texture(
            gpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: gpu::Origin3d { x: 0, y, z: 0 },
                aspect: gpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&halves.pixels[from..from + (w * n * 4) as usize]),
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
        queue.submit([]);
        y += n;
    }
    texture
}

/// An edit and whether it draws through a look table.
#[derive(Clone)]
pub(super) struct Case {
    pub name: &'static str,
    pub edit: Edit,
    pub table: bool,
    /// Turned a little, as a picture leveled is: read between pixels.
    pub leveled: bool,
}

fn case(name: &'static str, with: impl FnOnce(&mut Edit)) -> Case {
    let mut edit = Edit::default();
    // The output sharpen is a case of its own: on by default, it is
    // two more draws.
    edit.output_sharpen.enabled = false;
    with(&mut edit);
    Case {
        name,
        edit,
        table: false,
        leveled: false,
    }
}

fn light(e: &mut Edit) {
    e.light.exposure = 0.35;
    e.light.tone.contrast = 1.15;
    e.light.tone.highlights = -0.8;
    e.light.tone.midtones = 0.2;
    e.light.tone.shadows = 0.6;
    e.light.tone.whites = 0.3;
    e.light.tone.blacks = -0.05;
}

fn mixer(e: &mut Edit) {
    e.mixer.enabled = true;
    e.mixer.hue[1] = 10.0;
    e.mixer.saturation[4] = 0.3;
    e.mixer.luminance[5] = -0.3;
}

fn color(e: &mut Edit) {
    e.color.enabled = true;
    e.color.vibrance = 0.3;
    e.color.saturation = 0.1;
}

fn point_curve(e: &mut Edit) {
    e.curves.enabled = true;
    e.curves.rgb = vec![[0.0, 0.0], [0.25, 0.2], [0.75, 0.8], [1.0, 1.0]];
}

fn grading(e: &mut Edit) {
    e.grading.enabled = true;
    e.grading.shadows.hue = 220.0;
    e.grading.shadows.saturation = 0.2;
    e.grading.highlights.hue = 45.0;
    e.grading.highlights.saturation = 0.15;
}

fn vignette(e: &mut Edit) {
    e.vignette.enabled = true;
    e.vignette.amount = -0.5;
}

/// A typical edited picture: several global tools on.
fn edited(e: &mut Edit) {
    light(e);
    mixer(e);
    color(e);
    point_curve(e);
    grading(e);
    vignette(e);
}

/// The edits the draws are compared and timed under: the defaults,
/// each global tool on, and several together.
pub(super) fn cases() -> Vec<Case> {
    let mut all = vec![
        Case {
            name: "default",
            edit: Edit::default(),
            table: false,
            leveled: false,
        },
        case("no out sharpen", |_| {}),
        case("light", light),
        case("mixer", mixer),
        case("color", color),
        case("black and white", |e| {
            e.bw.enabled = true;
            e.bw.weights[2] = 0.4;
        }),
        case("tint", |e| {
            e.tint.enabled = true;
            e.tint.hue = 40.0;
            e.tint.amount = 0.3;
        }),
        case("point curve", point_curve),
        case("grading", grading),
        case("vignette", vignette),
        case("grain", |e| {
            e.grain.enabled = true;
            e.grain.amount = 0.5;
        }),
        case("agx", |e| {
            e.display_curve = greycard_edit::DisplayCurve::Agx;
        }),
        case("edited", edited),
        case("edited, agx", |e| {
            edited(e);
            e.display_curve = greycard_edit::DisplayCurve::Agx;
        }),
    ];
    all.push(Case {
        table: true,
        ..case("look table", |_| {})
    });
    let sharpen = |e: &mut Edit| {
        e.output_sharpen.enabled = true;
        e.output_sharpen.amount = 0.5;
    };
    all.push(case("out sharpen", sharpen));
    all.push(Case {
        leveled: true,
        ..case("leveled", |_| {})
    });
    all.push(Case {
        leveled: true,
        ..case("edited, leveled", edited)
    });
    let mut sharpened = case("edited, out sharpen", edited);
    sharpen(&mut sharpened.edit);
    all.push(sharpened.clone());
    // Not plain draws: what the changes leave a draw under a mask, the
    // same picture and no slower.
    let masked = |e: &mut Edit| {
        let mut a = greycard_edit::Adjustment::default();
        a.mask.components.push(greycard_edit::mask::Component {
            shape: Shape::Radial {
                center: [0.5, 0.3],
                radius: [0.3, 0.2],
                angle: 20.0,
                feather: 0.5,
            },
            ..Default::default()
        });
        a.look.light.exposure = 0.4;
        a.look.light.tone.contrast = 1.1;
        e.adjustments.push(a);
    };
    all.push(case("a mask", masked));
    let mut both = case("edited, a mask, out sharpen", |e| {
        edited(e);
        masked(e);
    });
    sharpen(&mut both.edit);
    all.push(both);
    all.push(Case {
        name: "edited, all",
        table: true,
        ..sharpened
    });
    all
}

/// The cases `GREYCARD_PLAIN_CASES` names (`;` between them), or all.
fn chosen() -> Vec<Case> {
    let only = std::env::var("GREYCARD_PLAIN_CASES").unwrap_or_default();
    let names: Vec<&str> = only
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    cases()
        .into_iter()
        .filter(|c| names.is_empty() || names.contains(&c.name))
        .collect()
}

/// A table that is not the identity: a little warmer and steeper.
pub(super) fn a_look() -> lut::Look {
    let mut table = lut::Lut3d::identity(33);
    for v in &mut table.data {
        let s = |x: f32| x * x * (3.0 - 2.0 * x);
        *v = [s(v[0]) * 0.98 + 0.02, s(v[1]), s(v[2]) * 0.95];
    }
    lut::Look::new(Arc::new(table), 0.8).expect("a look")
}

/// The view of a `w` by `h` picture under `case`, at `zoom`, a hair
/// along for each `k` so every draw is drawn.
pub(super) fn view_of(case: &Case, (w, h): (u32, u32), zoom: f32, k: usize) -> View {
    let mut view = View::with_look(&case.edit);
    view.zoom = zoom;
    view.center = (w as f32 / 2.0 + 0.01 * k as f32, h as f32 / 2.0);
    view.plane = (w as f32, h as f32);
    view.frame_size = (w as f32, h as f32);
    if case.leveled {
        level(&mut view);
    }
    view.locals = case
        .edit
        .adjustments
        .iter()
        .map(|a| Local::of(a, h as f32 / w as f32, vec![None], None))
        .collect();
    view
}

/// A small turn and a perspective on a view, which then reads its
/// picture between pixels.
fn level(view: &mut View) {
    let (s, c) = 0.03f32.sin_cos();
    view.matrix = [[c, -s], [s, c]];
    view.persp = [2e-5, -1e-5];
    view.cubic = true;
}

/// The zooms a `w` by `h` picture is drawn at: fitted in the view, and
/// 1:1.
fn zooms(w: u32, h: u32) -> [(&'static str, f32); 2] {
    let fit = (VIEW.0 as f32 / w as f32).min(VIEW.1 as f32 / h as f32);
    [("fit", fit), ("1:1", 1.0)]
}

/// `wgsl` stopped before `anchor`, `value` going out in its place.
fn stopped(wgsl: &str, anchor: &str, value: &str) -> String {
    assert_eq!(wgsl.matches(anchor).count(), 1, "the stop at {anchor:?}");
    // Behind a uniform no draw sets, so what follows is still valid
    // and never runs.
    wgsl.replacen(
        anchor,
        &format!("if (p.zoom > -1.0) {{ return vec4<f32>({value}, 1.0); }}\n{anchor}"),
        1,
    )
}

/// The stages' stops, in the shader's order: a stage's name, the line
/// its stop goes before, and what goes out there.
const STOPS: [(&str, &str, &str); 9] = [
    (
        "the draw alone",
        "    var at = source_of(q);\n    // Below 1:1",
        "vec3<f32>(q.x)",
    ),
    (
        "the picture read",
        "    // The look here: the global look",
        "t",
    ),
    (
        "white and exposure",
        "    // The masks' mixers, each band's sliders",
        "c",
    ),
    (
        "mixer and color",
        "    var g = 0.0;\n    let has_guide",
        "c",
    ),
    (
        "guide and shape",
        "    // 1: a picture already rendered for a display",
        "shaped",
    ),
    (
        "display curve",
        "    // The point curves, on the encoded working-space value",
        "c",
    ),
    (
        "curves, shade, look, vignette",
        "    // The output sharpen, here between the look table",
        "c",
    ),
    (
        "output transform",
        "    var e = encode(clamp(s, vec3<f32>(0.0), vec3<f32>(1.0)));",
        "s",
    ),
    ("encode and grain", "    var d = e;", "e"),
];

fn test_device() -> Option<(gpu::Device, gpu::Queue)> {
    let limits = gpu::Limits {
        max_texture_dimension_2d: 16384,
        ..Default::default()
    };
    crate::testing::device_with("the plain draw's measurement", limits)
}

#[test]
#[ignore = "a measurement: needs a GPU that takes the frame's textures"]
fn the_plain_draw_s_stages_timed() {
    let Some((device, queue)) = test_device() else {
        return;
    };
    let wait = || {
        let _ = device.poll(gpu::PollType::wait_indefinitely());
    };
    let look = a_look();
    // The shader as it is, or with `GREYCARD_PLAIN_WAS` as it was.
    let was = std::env::var_os("GREYCARD_PLAIN_WAS").is_some();
    let wgsl = if was {
        super::plain_was::shader()
    } else {
        include_str!("../viewport.wgsl").to_string()
    };
    let mut renderers: Vec<(&str, Renderer)> = STOPS
        .iter()
        .map(|(name, anchor, value)| {
            (
                *name,
                Renderer::with_shader(&device, &queue, &stopped(&wgsl, anchor, value)),
            )
        })
        .collect();
    renderers.push((
        "tables and overlays",
        if was {
            super::plain_was::renderer(&device, &queue)
        } else {
            Renderer::new(&device, &queue)
        },
    ));
    for frame in frames() {
        let (w, h) = (frame.halves.width, frame.halves.height);
        let texture = texture_of(&device, &queue, &frame.halves);
        wait();
        for (_, r) in &mut renderers {
            r.set_source(texture.clone());
            if let Some(g) = &frame.guide {
                r.set_guide(g);
            }
        }
        for case in chosen() {
            for (_, r) in &mut renderers {
                r.set_look(case.table.then_some(&look));
            }
            for (zoom_name, zoom) in zooms(w, h) {
                eprintln!(
                    "PLAINSTAGE {} {zoom_name} [{}] ms a draw up to each stop, least/median/most of {DRAWS}; load {}",
                    frame.name,
                    case.name,
                    load()
                );
                for (_, r) in &mut renderers {
                    for k in 100..102 {
                        let _ = r.render(VIEW.0, VIEW.1, &view_of(&case, (w, h), zoom, k));
                        wait();
                    }
                }
                let mut times = vec![Vec::new(); renderers.len()];
                let mut cpu = Vec::new();
                for k in 0..DRAWS {
                    for (i, (_, r)) in renderers.iter_mut().enumerate() {
                        let view = view_of(&case, (w, h), zoom, k);
                        let started = Instant::now();
                        let _ = r.render(VIEW.0, VIEW.1, &view);
                        let submitted = started.elapsed().as_secs_f64() * 1e3;
                        wait();
                        times[i].push(started.elapsed().as_secs_f64() * 1e3);
                        if i + 1 == STOPS.len() + 1 {
                            cpu.push(submitted);
                        }
                    }
                }
                let mut before = 0.0;
                for ((name, _), ms) in renderers.iter().zip(&times) {
                    let (least, median, most) = spread(ms);
                    eprintln!(
                        "PLAINSTAGE {} {zoom_name} [{}] {name:<30} {least:6.2}/{median:6.2}/{most:6.2}  stage {:6.2}",
                        frame.name,
                        case.name,
                        median - before
                    );
                    before = median;
                }
                let (least, median, most) = spread(&cpu);
                eprintln!(
                    "PLAINSTAGE {} {zoom_name} [{}] of the whole, on the CPU before the wait: {least:.2}/{median:.2}/{most:.2}",
                    frame.name, case.name
                );
            }
        }
        eprintln!("PLAINSTAGE {} done; load {}", frame.name, load());
    }
}

/// How many of two pictures' bytes differ, and the most by.
fn differing(a: &image::RgbaImage, b: &image::RgbaImage) -> (usize, u8) {
    a.as_raw()
        .iter()
        .zip(b.as_raw())
        .fold((0, 0), |(n, most), (x, y)| {
            let d = x.abs_diff(*y);
            (n + usize::from(d > 0), most.max(d))
        })
}

/// The shader as it is, then as it was.
fn now_and_was(device: &gpu::Device, queue: &gpu::Queue) -> [(&'static str, Renderer); 2] {
    [
        ("now", Renderer::new(device, queue)),
        ("was", super::plain_was::renderer(device, queue)),
    ]
}

#[test]
#[ignore = "a measurement: needs a GPU that takes the frame's textures"]
fn the_plain_draws_timed() {
    let Some((device, queue)) = test_device() else {
        return;
    };
    let wait = || {
        let _ = device.poll(gpu::PollType::wait_indefinitely());
    };
    let look = a_look();
    let mut renderers = now_and_was(&device, &queue);
    for frame in frames() {
        let (w, h) = (frame.halves.width, frame.halves.height);
        let texture = texture_of(&device, &queue, &frame.halves);
        wait();
        for (_, r) in &mut renderers {
            r.set_source(texture.clone());
            if let Some(g) = &frame.guide {
                r.set_guide(g);
            }
        }
        eprintln!(
            "PLAINDRAW {} ({:.1} MP), a view of {}x{}; ms a draw, least/median/most of {DRAWS}; load {}",
            frame.name,
            (w as f64 * h as f64) / 1e6,
            VIEW.0,
            VIEW.1,
            load()
        );
        for (zoom_name, zoom) in zooms(w, h) {
            for case in chosen() {
                for (_, r) in &mut renderers {
                    r.set_look(case.table.then_some(&look));
                    for k in 100..102 {
                        let _ = r.render(VIEW.0, VIEW.1, &view_of(&case, (w, h), zoom, k));
                        wait();
                    }
                }
                let mut times = [Vec::new(), Vec::new()];
                let mut pictures = [None, None];
                for k in 0..DRAWS {
                    for (i, (_, r)) in renderers.iter_mut().enumerate() {
                        let view = view_of(&case, (w, h), zoom, k);
                        let started = Instant::now();
                        let (target, _) = r.render(VIEW.0, VIEW.1, &view);
                        wait();
                        times[i].push(started.elapsed().as_secs_f64() * 1e3);
                        if k == DRAWS - 1 {
                            pictures[i] = Some(r.read_back(&target).expect("read back"));
                        }
                    }
                }
                let (now, was) = (spread(&times[0]), spread(&times[1]));
                let (differ, most) = differing(
                    pictures[0].as_ref().expect("drawn"),
                    pictures[1].as_ref().expect("drawn"),
                );
                eprintln!(
                    "PLAINDRAW {} {zoom_name} {:<20} was {:6.2}/{:6.2}/{:6.2}  now {:6.2}/{:6.2}/{:6.2}  \
                     x{:.2}  differ {differ} bytes, most {most}; load {}",
                    frame.name,
                    case.name,
                    was.0,
                    was.1,
                    was.2,
                    now.0,
                    now.1,
                    now.2,
                    was.1 / now.1,
                    load()
                );
            }
        }
    }
}

/// The plain draw as it is gives the bytes of the plain draw as it
/// was, within a level's rounding (`variants::assert_the_same_picture`'s
/// bound: on Metal the output sharpen begun from its first pass's kept
/// color lands a level apart on a few bytes): under the defaults, each global tool, and several together,
/// through a look table and the output sharpen, below 1:1 at each
/// count of taps, at 1:1, magnified, in blocks, resampled, under the
/// warnings and focus peaking, and through a soft proof's table with
/// its gamut marks. The picture has
/// colors out of the output's gamut, light over white and black, so
/// the gamut op's every path is drawn.
#[test]
fn the_plain_draw_is_the_draw_it_was() {
    let Some((device, queue)) = crate::testing::device("the plain draw's parity") else {
        return;
    };
    let (w, h) = (640u32, 400u32);
    let halves = synthetic(w, h);
    let guide = greycard_render::finish::guide_plane(&image_of(&halves));
    let look = a_look();
    let mut renderers = now_and_was(&device, &queue);
    for (_, r) in &mut renderers {
        r.upload(&halves);
        r.set_guide(&guide);
    }
    // A view's name, its zoom, and what else it is drawn with.
    #[derive(Clone, Copy, PartialEq)]
    enum With {
        Nothing,
        /// A small turn and a perspective: read between pixels.
        Turn,
        /// Picture pixels as blocks.
        Blocks,
        /// The clipping warnings.
        Warnings,
        /// Focus peaking, with the warnings over it.
        Peaking,
    }
    let views = [
        ("1:1", 1.0, With::Nothing),
        ("two taps", 0.6, With::Nothing),
        ("three taps", 0.4, With::Nothing),
        ("four taps", 0.27, With::Nothing),
        ("far out", 0.11, With::Nothing),
        ("magnified", 3.0, With::Nothing),
        ("in blocks", 3.0, With::Blocks),
        ("resampled", 0.8, With::Turn),
        ("resampled, three taps", 0.4, With::Turn),
        ("resampled, four taps", 0.27, With::Turn),
        ("with warnings", 0.6, With::Warnings),
        ("with peaking", 1.0, With::Peaking),
    ];
    // Every case through the monitor's own table, then the edited ones
    // again through a soft proof's, which marks what it cannot hold.
    let proof = {
        use crate::display;
        use greycard_render::export::Space;
        display::Lut3d::build(
            Space::Srgb,
            &display::MonitorProfile::AdobeRgb,
            Some(&display::Proof {
                profile: display::ProofProfile::Space(Space::Srgb),
                intent: display::ProofIntent::Relative,
                warn: true,
            }),
        )
        .expect("a proof's table")
    };
    assert!(proof.warn.iter().any(|&m| m), "the proof marks nothing");
    let proofed = cases()
        .into_iter()
        .filter(|c| c.name.starts_with("edited"))
        .map(|c| (c, true));
    let mut drawn = 0;
    let mut apart = Vec::new();
    for (case, marks) in cases().into_iter().map(|c| (c, false)).chain(proofed) {
        for (_, r) in &mut renderers {
            r.set_look(case.table.then_some(&look));
            if marks {
                r.set_display_lut(&proof);
            }
        }
        for (name, zoom, with) in views {
            let mut view = view_of(&case, (w, h), zoom, 3);
            match with {
                With::Nothing => {}
                With::Turn => level(&mut view),
                With::Blocks => view.blocks = true,
                With::Warnings | With::Peaking => {
                    view.warn = Warn {
                        shadows: true,
                        highlights: true,
                    };
                    view.peaking = (with == With::Peaking).then_some([1.0, 0.2, 0.2]);
                }
            }
            let pictures = renderers.each_mut().map(|(_, r)| {
                let (target, _) = r.render(200, 140, &view);
                r.read_back(&target).expect("read back")
            });
            let (differ, most) = differing(&pictures[0], &pictures[1]);
            if most > 1 || differ * 100 > pictures[0].as_raw().len() {
                apart.push(format!(
                    "{}{} at {name}: {differ} bytes differ, the most by {most}",
                    case.name,
                    if marks { ", proofed" } else { "" }
                ));
            }
            // Not a blank target: the picture is on it.
            assert!(
                pictures[0]
                    .pixels()
                    .any(|p| p.0[..3] != pictures[0].get_pixel(0, 0).0[..3]),
                "{} at {name} drew one color",
                case.name
            );
            drawn += 1;
        }
    }
    assert!(drawn > cases().len() * views.len());
    assert!(apart.is_empty(), "{}", apart.join("\n"));
}

#[test]
#[ignore = "a measurement: needs GREYCARD_PLAIN_VARIANTS and a GPU"]
fn variants_timed() {
    let Some((device, queue)) = test_device() else {
        return;
    };
    let wait = || {
        let _ = device.poll(gpu::PollType::wait_indefinitely());
    };
    let dir = std::env::var("GREYCARD_PLAIN_VARIANTS").expect("a folder of variants");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .expect("reading")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "wgsl"))
        .collect();
    files.sort();
    let mut renderers: Vec<(String, Renderer)> =
        vec![("now".into(), Renderer::new(&device, &queue))];
    for f in files {
        let wgsl = std::fs::read_to_string(&f).expect("a variant");
        renderers.push((
            f.file_stem().unwrap().to_string_lossy().into_owned(),
            Renderer::with_shader(&device, &queue, &wgsl),
        ));
    }
    let look = a_look();
    let only_zoom = std::env::var("GREYCARD_PLAIN_ZOOM").ok();
    for frame in frames() {
        let (w, h) = (frame.halves.width, frame.halves.height);
        let texture = texture_of(&device, &queue, &frame.halves);
        wait();
        for (_, r) in &mut renderers {
            r.set_source(texture.clone());
            if let Some(g) = &frame.guide {
                r.set_guide(g);
            }
        }
        for (zoom_name, zoom) in zooms(w, h) {
            if only_zoom.as_ref().is_some_and(|z| z != zoom_name) {
                continue;
            }
            for case in chosen() {
                for (_, r) in &mut renderers {
                    r.set_look(case.table.then_some(&look));
                    for k in 100..102 {
                        let _ = r.render(VIEW.0, VIEW.1, &view_of(&case, (w, h), zoom, k));
                        wait();
                    }
                }
                let mut times = vec![Vec::new(); renderers.len()];
                let mut pictures = Vec::new();
                for k in 0..DRAWS {
                    for (i, (_, r)) in renderers.iter_mut().enumerate() {
                        let view = view_of(&case, (w, h), zoom, k);
                        let started = Instant::now();
                        let (target, _) = r.render(VIEW.0, VIEW.1, &view);
                        wait();
                        times[i].push(started.elapsed().as_secs_f64() * 1e3);
                        if k == DRAWS - 1 {
                            pictures.push(r.read_back(&target).expect("read back"));
                        }
                    }
                }
                for (i, (name, _)) in renderers.iter().enumerate() {
                    let (least, median, most) = spread(&times[i]);
                    let (differ, by) = differing(&pictures[0], &pictures[i]);
                    eprintln!(
                        "PLAINVARIANT {} {zoom_name} [{}] {name:<28} {least:6.2}/{median:6.2}/{most:6.2}  differ {differ}, most {by}",
                        frame.name, case.name
                    );
                }
            }
        }
    }
}
