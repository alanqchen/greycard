//! A dab more on a brush mask, timed on the device: an ignored
//! measurement of what the window does between the stroke and the
//! picture. A dab asks for no develop: the mask's raster is brought to
//! its strokes, its layer goes up again, and the view is drawn.
//!
//! `GREYCARD_DAB_SIZE` (`WxH`, default 11656x8742, the developed size
//! of a 102 MP frame), a fit view of 2560x1600. The source is a flat
//! picture, since the draw's cost is the shader's and not the
//! picture's. Built optimized (`--release`) for the times.

use super::*;
use greycard_edit::brush::{Op, Raster, Stroke};
use greycard_edit::mask::{Component, Shape};
use greycard_edit::{Look, Mask};
use greycard_render::detail::{DetailMeta, DetailPlanes};
use greycard_render::finish::Baked;
use std::time::Instant;

const VIEW: (u32, u32) = (2560, 1600);

fn load() -> String {
    std::process::Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn stats(ms: &[f64]) -> String {
    let min = ms.iter().copied().fold(f64::INFINITY, f64::min);
    let max = ms.iter().copied().fold(0.0, f64::max);
    let mut v = ms.to_vec();
    v.sort_by(f64::total_cmp);
    format!(
        "min {min:.2} ms, median {:.2} ms, max {max:.2} ms (n {})",
        v[v.len() / 2],
        v.len()
    )
}

fn strokes(n: usize, aspect: f32) -> Vec<Stroke> {
    (0..n)
        .map(|k| {
            let mut s = Stroke::new(Op::Add, 0.03, 0.5, 1.0);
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

fn dab(k: usize, aspect: f32) -> Stroke {
    let mut s = Stroke::new(Op::Add, 0.03, 0.5, 1.0);
    s.points = vec![[
        0.12 + 0.76 * ((k * 37) % 100) as f32 / 100.0,
        (0.15 + 0.7 * ((k * 53) % 100) as f32 / 100.0) * aspect,
    ]];
    s
}

#[test]
#[ignore = "a measurement: needs a GPU that takes the frame's textures"]
fn a_dab_to_the_picture_timed() {
    let (w, h) = std::env::var("GREYCARD_DAB_SIZE")
        .ok()
        .and_then(|s| {
            let (a, b) = s.split_once('x')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        })
        .unwrap_or((11656u32, 8742u32));
    let limits = gpu::Limits {
        max_texture_dimension_2d: 16384,
        ..Default::default()
    };
    let Some((device, queue)) = crate::testing::device_with("the dab's measurement", limits) else {
        return;
    };
    let wait = || {
        let _ = device.poll(gpu::PollType::wait_indefinitely());
    };
    let aspect = h as f32 / w as f32;
    // The developed picture: mid grey, written in bands of rows.
    let source = device.create_texture(&gpu::TextureDescriptor {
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
    let grey = half::f16::from_f32(0.18);
    let one = half::f16::from_f32(1.0);
    let band: Vec<half::f16> = (0..w * rows)
        .flat_map(|_| [grey, grey, grey, one])
        .collect();
    let mut y = 0;
    while y < h {
        let n = rows.min(h - y);
        queue.write_texture(
            gpu::TexelCopyTextureInfo {
                texture: &source,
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
    wait();
    let mut renderer = Renderer::new(&device, &queue);
    renderer.set_source(source);
    let local = |strokes: &[Stroke], raster: &Arc<Raster>, detail: bool| {
        let mut look = Look::default();
        look.light.exposure = 0.5;
        if detail {
            look.detail.texture = 0.5;
            look.detail.clarity = 0.4;
            look.detail.sharpen = 0.5;
        }
        Local {
            baked: Baked::of(&look),
            mask: Mask {
                components: vec![Component {
                    shape: Shape::Brush {
                        strokes: strokes.to_vec(),
                    },
                    ..Default::default()
                }],
                ..Default::default()
            },
            enabled: true,
            aspect,
            rasters: vec![Some(RasterRef(raster.clone()))],
            refined: None,
            depth: None,
            opacity: 1.0,
        }
    };
    let view_of = |locals: Vec<Local>| {
        let mut view = View::blank();
        view.zoom = VIEW.0 as f32 / w as f32;
        view.center = (w as f32 / 2.0, h as f32 / 2.0);
        view.plane = (w as f32, h as f32);
        view.frame_size = (w as f32, h as f32);
        view.locals = locals;
        view
    };
    for detail in [false, true] {
        // The mask's planes: the bands and the sharpen's delta, at the
        // picture's size, their upload timed.
        let mut upload = None;
        if detail {
            let n = (w * h) as usize;
            let planes = Arc::new(DetailPlanes {
                width: w as usize,
                height: h as usize,
                data: vec![half::f16::from_f32(0.01); n * 4].into(),
                sharpen: Some(vec![half::f16::from_f32(0.01); n].into()),
                sample: None,
                meta: DetailMeta {
                    airlight: [1.0; 3],
                    clip_level: 1.0,
                    sharpened: true,
                    pedestal: 0.0,
                },
                wants: greycard_edit::DetailWants {
                    texture: true,
                    clarity: true,
                    sharpen: true,
                    ..Default::default()
                },
            });
            let started = Instant::now();
            renderer.set_detail(Some(&planes));
            queue.submit([]);
            wait();
            upload = Some(started.elapsed().as_secs_f64() * 1e3);
        }
        let mut all = strokes(20, aspect);
        let mut raster = Arc::new(Raster::of(&all, aspect));
        // The first draws pay for the pipelines.
        for _ in 0..3 {
            let view = view_of(vec![local(&all, &raster, detail)]);
            let _ = renderer.render(VIEW.0, VIEW.1, &view);
            wait();
        }
        // The same view drawn again with nothing of the mask changed
        // (the exposure moved, so it is drawn): the draw alone.
        let mut plain = Vec::new();
        for k in 0..10 {
            let mut view = view_of(vec![local(&all, &raster, detail)]);
            view.light.exposure = 0.01 * (k + 1) as f32;
            let started = Instant::now();
            let _ = renderer.render(VIEW.0, VIEW.1, &view);
            wait();
            plain.push(started.elapsed().as_secs_f64() * 1e3);
        }
        // A dab more: the raster brought to the strokes as the panel
        // brings it (a copy, since the last view drawn holds the old
        // one), its layer up again, the view drawn.
        let (mut stamp, mut total) = (Vec::new(), Vec::new());
        for k in 0..10 {
            all.push(dab(k, aspect));
            let started = Instant::now();
            Arc::make_mut(&mut raster).update(&all);
            stamp.push(started.elapsed().as_secs_f64() * 1e3);
            let view = view_of(vec![local(&all, &raster, detail)]);
            let _ = renderer.render(VIEW.0, VIEW.1, &view);
            wait();
            total.push(started.elapsed().as_secs_f64() * 1e3);
        }
        eprintln!(
            "MASK15 dab detail={detail}: {w}x{h} ({:.1} MP) at a fit view of {}x{}, raster \
             {}x{}{}; a draw with the mask as it was: {}; a dab more, the raster's update: {}; \
             the dab to the drawn picture: {}; load {}",
            (w as f64 * h as f64) / 1e6,
            VIEW.0,
            VIEW.1,
            raster.width,
            raster.height,
            upload.map_or(String::new(), |ms| format!(
                "; the planes' upload ({} MB) {ms:.0} ms",
                (w as u64 * h as u64 * 10) >> 20
            )),
            stats(&plain),
            stats(&stamp),
            stats(&total),
            load(),
        );
    }
    // What a dirty rectangle would leave of the raster's side: the
    // update in place (no copy of the raster), and the layer's upload
    // whole against the dab's own rows and columns.
    let mut all = strokes(20, aspect);
    let mut raster = Raster::of(&all, aspect);
    let mut in_place = Vec::new();
    for k in 0..10 {
        all.push(dab(k, aspect));
        let started = Instant::now();
        raster.update(&all);
        in_place.push(started.elapsed().as_secs_f64() * 1e3);
    }
    let again = {
        let started = Instant::now();
        let _ = Raster::of(&all, aspect);
        started.elapsed().as_secs_f64() * 1e3
    };
    let layer = device.create_texture(&gpu::TextureDescriptor {
        label: Some("a brush layer"),
        size: gpu::Extent3d {
            width: raster.width as u32,
            height: raster.height as u32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format: gpu::TextureFormat::R8Unorm,
        usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let write = |x: u32, y: u32, rw: u32, rh: u32| {
        let data: Vec<u8> = (y..y + rh)
            .flat_map(|row| {
                let at = row as usize * raster.width + x as usize;
                raster.data()[at..at + rw as usize].iter().copied()
            })
            .collect();
        let started = Instant::now();
        queue.write_texture(
            gpu::TexelCopyTextureInfo {
                texture: &layer,
                mip_level: 0,
                origin: gpu::Origin3d { x, y, z: 0 },
                aspect: gpu::TextureAspect::All,
            },
            &data,
            gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(rw),
                rows_per_image: Some(rh),
            },
            gpu::Extent3d {
                width: rw,
                height: rh,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([]);
        wait();
        started.elapsed().as_secs_f64() * 1e3
    };
    let (rw, rh) = (raster.width as u32, raster.height as u32);
    // The dab's disc, a radius of 0.03 of the width each way.
    let side = (0.06 * rw as f32).ceil() as u32 + 2;
    let whole: Vec<f64> = (0..10).map(|_| write(0, 0, rw, rh)).collect();
    let part: Vec<f64> = (0..10).map(|_| write(rw / 3, rh / 3, side, side)).collect();
    eprintln!(
        "MASK15 dirty: the raster's update in place (no copy): {}; the strokes painted from \
         nothing: {again:.2} ms; the layer's upload whole ({rw}x{rh}, {} KB): {}; the dab's \
         rectangle alone ({side}x{side}, {} KB): {}; load {}",
        stats(&in_place),
        (rw * rh) >> 10,
        stats(&whole),
        (side * side) >> 10,
        stats(&part),
        load(),
    );
}
