//! A picture's reduced levels on the device against their reference,
//! `levels::halve`: each level the two by two mean of the one above,
//! rounded to the nearest half float, to the bit.
//!
//! Without a GPU adapter the test says so and returns; it does not
//! pass in silence.

use greycard_gpu::levels::{self, Levels};
use greycard_gpu::{Context, wgpu};
use half::f16;

fn context() -> Option<Context> {
    match Context::own() {
        Ok(c) => Some(c),
        Err(e) => {
            assert!(
                std::env::var_os("GREYCARD_REQUIRE_GPU").is_none_or(|v| v.is_empty()),
                "the levels' test has nothing to run on ({e}) and GREYCARD_REQUIRE_GPU is set"
            );
            println!("SKIPPED: the levels' test has nothing to run on ({e})");
            None
        }
    }
}

/// Values with no pattern a two by two mean would keep, some negative.
fn noise(n: usize) -> Vec<f32> {
    let mut s = 0x9e37_79b9u32;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 8) as f32 / (1 << 24) as f32 * 4.0 - 0.5
        })
        .collect()
}

fn texture(
    ctx: &Context,
    format: wgpu::TextureFormat,
    w: u32,
    h: u32,
    data: &[f32],
) -> wgpu::Texture {
    let channels = data.len() as u32 / (w * h);
    let texture = ctx.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("a picture"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let halves: Vec<u16> = data.iter().map(|v| f16::from_f32(*v).to_bits()).collect();
    ctx.queue().write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&halves),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * channels * 2),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    texture
}

/// A picture of four channels and a plane of one, odd sizes on the
/// way down: every level is the reference's to the bit.
#[test]
fn every_level_is_the_reference() {
    let Some(ctx) = context() else {
        return;
    };
    let passes = Levels::new(ctx.device());
    let round = |v: f32| f16::from_f32(v).to_f32();
    for (format, channels) in [
        (wgpu::TextureFormat::Rgba16Float, 4usize),
        (wgpu::TextureFormat::R16Float, 1),
    ] {
        let (w, h) = (1301usize, 1037usize);
        let data: Vec<f32> = noise(w * h * channels).into_iter().map(round).collect();
        let picture = texture(&ctx, format, w as u32, h as u32, &data);
        let made = passes
            .make(ctx.device(), ctx.queue(), &picture)
            .expect("levels");
        let n = levels::count(w as u32, h as u32);
        assert_eq!(n, 3, "1301 -> 650, 325, 162");
        assert_eq!(made.mip_level_count(), n);
        let (mut above, mut aw, mut ah) = (data, w, h);
        for mip in 0..n {
            let (want, lw, lh) = levels::halve(&above, aw, ah, channels, round);
            let got = levels::read(ctx.device(), ctx.queue(), &made, mip);
            assert_eq!(got.len(), want.len(), "{format:?} level {}", mip + 1);
            let off = got
                .iter()
                .zip(&want)
                .filter(|(a, b)| a.to_bits() != b.to_bits())
                .count();
            assert_eq!(off, 0, "{format:?} level {}: {off} values off", mip + 1);
            (above, aw, ah) = (want, lw, lh);
        }
    }
}
