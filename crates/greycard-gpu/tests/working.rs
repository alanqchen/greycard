//! The move into the working space on the device against its CPU
//! reference (the matrix and the turn of
//! `greycard_core::develop::finish`), alone and behind each demosaic
//! that leaves its picture on the device.
//!
//! Without a GPU adapter each test says so and returns; it does not
//! pass in silence. (`cargo test` shows the line with `--nocapture`.)

use greycard_core::WorkingImage;
use greycard_core::develop::dual::DualContrast;
use greycard_core::develop::noise::NoiseModel;
use greycard_core::develop::{apply_matrix, orient};
use greycard_core::raw::{CfaColor, CfaPattern, Orientation};
use greycard_gpu::{Context, DeviceDemosaic, IntoWorking};

fn context() -> Option<Context> {
    match Context::own() {
        Ok(c) => Some(c),
        Err(e) => {
            assert!(
                std::env::var_os("GREYCARD_REQUIRE_GPU").is_none_or(|v| v.is_empty()),
                "the move into the working space has nothing to run on ({e}) and \
                 GREYCARD_REQUIRE_GPU is set"
            );
            eprintln!("SKIPPED: the move into the working space has nothing to run on ({e})");
            println!("SKIPPED: the move into the working space has nothing to run on ({e})");
            None
        }
    }
}

/// A camera matrix of the usual shape: a strong diagonal and negative
/// terms off it, so the sums cancel as a real one's do.
const MATRIX: [[f32; 3]; 3] = [
    [1.62, -0.07, 0.03],
    [-0.48, 1.31, -0.52],
    [-0.11, -0.19, 1.47],
];

/// What the device may differ by: the three products and two sums of a
/// channel, fused or not, are within an ULP or two of the largest term,
/// which is under 4 here (a sample up to 2 by a coefficient under 2).
const TOLERANCE: f32 = 2e-6;

const ORIENTATIONS: [Orientation; 8] = [
    Orientation::Normal,
    Orientation::FlipHorizontal,
    Orientation::Rotate180,
    Orientation::FlipVertical,
    Orientation::Transpose,
    Orientation::Rotate90,
    Orientation::Transverse,
    Orientation::Rotate270,
];

/// The reference: `finish`'s matrix, then its turn.
fn reference(mut rgb: Vec<f32>, w: usize, h: usize, to: &IntoWorking) -> WorkingImage {
    apply_matrix(&mut rgb, to.matrix);
    orient(WorkingImage::from_data(w, h, rgb).unwrap(), to.orientation)
}

/// The most two pictures of one size differ by, and where.
fn holds(cpu: &WorkingImage, gpu: &WorkingImage, what: &str) -> f32 {
    assert_eq!(
        (cpu.width, cpu.height),
        (gpu.width, gpu.height),
        "{what}: the picture's size"
    );
    let (mut worst, mut at) = (0f32, 0usize);
    for (i, (a, b)) in cpu.data.iter().zip(&gpu.data).enumerate() {
        let d = (a - b).abs();
        if d > worst || d.is_nan() {
            (worst, at) = (d, i);
        }
    }
    assert!(
        worst <= TOLERANCE,
        "{what}: {worst:e} apart at ({}, {}) channel {}, past {TOLERANCE:e}: {} and {}",
        at / 3 % cpu.width,
        at / 3 / cpu.width,
        at % 3,
        cpu.data[at],
        gpu.data[at]
    );
    worst
}

/// Camera RGB with every pixel its own, some of it past one and some
/// negative, as a demosaic can leave it.
fn camera(w: usize, h: usize) -> Vec<f32> {
    (0..w * h * 3)
        .map(|i| {
            let (c, x, y) = (i % 3, i / 3 % w, i / 3 / w);
            let v = (x as f32 * 0.37 + y as f32 * 0.91 + c as f32 * 1.7).sin();
            0.6 + v * 0.7 + (x * 3 + y * 7 + c) as f32 * 1e-3
        })
        .collect()
}

fn pattern(name: &str) -> CfaPattern {
    let colors = name
        .chars()
        .map(|c| match c {
            'R' => CfaColor::Red,
            'G' => CfaColor::Green,
            _ => CfaColor::Blue,
        })
        .collect();
    CfaPattern::new(2, 2, colors).unwrap()
}

/// A mosaic with a ramp, an edge, a grating, and a flat noisy third for
/// the automatic threshold to find.
fn mosaic(w: usize, h: usize, pattern: &CfaPattern, seed: u64) -> Vec<f32> {
    let mut state = seed | 1;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f32 / (1u64 << 53) as f32 * 2.0 - 1.0
    };
    (0..w * h)
        .map(|i| {
            let (y, x) = (i / w, i % w);
            let c = pattern.color_at(y, x).rgb_index().unwrap();
            let tint = [0.9, 1.0, 0.75][c];
            let v = if x < w / 2 {
                0.3
            } else {
                let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
                let edge = if x > 3 * w / 4 { 0.3 } else { 0.0 };
                0.1 + 0.3 * u + 0.2 * v + edge + 0.08 * (x as f32 * 0.7 + y as f32 * 0.4).sin()
            };
            (v * tint + 0.01 * next()).max(0.0)
        })
        .collect()
}

/// The move alone is the reference's matrix and turn, under every
/// orientation, on a frame that is not square and with its rows across
/// more than one buffer on the device.
#[test]
fn the_move_matches_the_reference_under_every_orientation() {
    let Some(ctx) = context() else {
        return;
    };
    let (w, h) = (53, 38);
    let rgb = camera(w, h);
    let mut worst = 0f32;
    for rows in [None, Some(7)] {
        ctx.limit_demosaic_frame_buffers(rows);
        for orientation in ORIENTATIONS {
            let to = IntoWorking {
                matrix: MATRIX,
                orientation,
            };
            let cpu = reference(rgb.clone(), w, h, &to);
            let image = ctx.into_working(&rgb, w, h, &to).unwrap();
            let gpu = ctx.download(&image).unwrap();
            worst = worst.max(holds(&cpu, &gpu, &format!("{orientation:?}")));
        }
    }
    ctx.limit_demosaic_frame_buffers(None);
    println!("the move alone: at most {worst:e} apart");
}

/// With the identity for a matrix the move is the turn alone, and that
/// is exact: every pixel is the reference's to the bit.
#[test]
fn the_turn_alone_is_exact() {
    let Some(ctx) = context() else {
        return;
    };
    let (w, h) = (41, 27);
    let rgb = camera(w, h);
    for orientation in ORIENTATIONS {
        let to = IntoWorking {
            matrix: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            orientation,
        };
        let cpu = reference(rgb.clone(), w, h, &to);
        let image = ctx.into_working(&rgb, w, h, &to).unwrap();
        let gpu = ctx.download(&image).unwrap();
        assert_eq!((cpu.width, cpu.height), (gpu.width, gpu.height));
        assert!(
            cpu.data == gpu.data,
            "{orientation:?} moved a pixel's value"
        );
    }
}

/// Each demosaic's picture left on the device is its own read-back
/// result through the reference's matrix and turn: in one band and one
/// batch, and in bands and batches small enough that every one hands
/// its rows over from its own offset, the picture turned so a wrong
/// row would land in a wrong column.
#[test]
fn a_demosaic_on_the_device_matches_its_read_back_through_the_reference() {
    let Some(ctx) = context() else {
        return;
    };
    let model = NoiseModel {
        a: [4e-4, 2e-4, 5e-4],
        b: [2e-6, 1e-6, 3e-6],
    };
    let (w, h) = (202, 331);
    let p = pattern("GRBG");
    let m = mosaic(w, h, &p, 11);
    let host = |method: DeviceDemosaic| match method {
        DeviceDemosaic::Rcd => ctx.demosaic_rcd(&m, w, h, &p),
        DeviceDemosaic::Vng4 => ctx.demosaic_vng4(&m, w, h, &p),
        DeviceDemosaic::Amaze => ctx.demosaic_amaze(&m, w, h, &p),
        DeviceDemosaic::RcdDual(c) => ctx.demosaic_rcd_dual(&m, w, h, &p, c),
        DeviceDemosaic::AmazeDual(c) => ctx.demosaic_amaze_dual(&m, w, h, &p, c),
    };
    let methods = [
        DeviceDemosaic::Rcd,
        DeviceDemosaic::Vng4,
        DeviceDemosaic::Amaze,
        DeviceDemosaic::RcdDual(DualContrast::Fixed(0.2)),
        DeviceDemosaic::RcdDual(DualContrast::Fixed(0.0)),
        DeviceDemosaic::RcdDual(DualContrast::Tiles),
        DeviceDemosaic::AmazeDual(DualContrast::Noise(model)),
        DeviceDemosaic::AmazeDual(DualContrast::Fixed(0.0)),
        DeviceDemosaic::AmazeDual(DualContrast::Tiles),
    ];
    let mut worst = 0f32;
    for (banded, orientation) in [
        (false, Orientation::Normal),
        (true, Orientation::Rotate90),
        (true, Orientation::Transverse),
    ] {
        ctx.limit_demosaic_bands(banded.then_some(100));
        ctx.limit_demosaic_frame_buffers(banded.then_some(37));
        ctx.limit_amaze_dual_batches(banded.then_some(1));
        let to = IntoWorking {
            matrix: MATRIX,
            orientation,
        };
        for method in methods {
            let what = format!("{method:?}, {orientation:?}, banded {banded}");
            let cpu = reference(host(method).unwrap(), w, h, &to);
            let image = ctx
                .demosaic_into_working(&m, w, h, &p, method, &to)
                .unwrap_or_else(|e| panic!("{what}: {e}"));
            let gpu = ctx.download(&image).unwrap();
            worst = worst.max(holds(&cpu, &gpu, &what));
        }
    }
    ctx.limit_demosaic_bands(None);
    ctx.limit_demosaic_frame_buffers(None);
    ctx.limit_amaze_dual_batches(None);
    println!("behind the demosaics: at most {worst:e} apart");
}

/// A frame too small for AMaZE's tiles, where its result is the CPU's
/// bilinear, still ends on the device as the reference's.
#[test]
fn a_frame_too_small_for_a_tile_still_ends_on_the_device() {
    let Some(ctx) = context() else {
        return;
    };
    let (w, h) = (20, 20);
    let p = pattern("RGGB");
    let m = mosaic(w, h, &p, 3);
    let to = IntoWorking {
        matrix: MATRIX,
        orientation: Orientation::Rotate270,
    };
    let cpu = reference(ctx.demosaic_amaze(&m, w, h, &p).unwrap(), w, h, &to);
    let image = ctx
        .demosaic_into_working(&m, w, h, &p, DeviceDemosaic::Amaze, &to)
        .unwrap();
    holds(&cpu, &ctx.download(&image).unwrap(), "AMaZE at 20x20");
}

/// What the demosaic's own entry does not take, this does not either,
/// and says so the same way.
#[test]
fn what_the_demosaic_does_not_take_is_unsupported() {
    let Some(ctx) = context() else {
        return;
    };
    let to = IntoWorking {
        matrix: MATRIX,
        orientation: Orientation::Normal,
    };
    let p = pattern("RGGB");
    let m = vec![0.5f32; 8 * 8];
    let small = ctx.demosaic_into_working(&m, 8, 8, &p, DeviceDemosaic::Rcd, &to);
    assert!(
        matches!(small, Err(greycard_gpu::Error::Unsupported(_))),
        "an 8x8 mosaic is the CPU's"
    );
    let rgb = vec![0.5f32; 10];
    assert!(matches!(
        ctx.into_working(&rgb, 4, 4, &to),
        Err(greycard_gpu::Error::Unsupported(_))
    ));
}
