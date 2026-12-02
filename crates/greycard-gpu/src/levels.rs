//! A picture's reduced levels: a chain of textures each half the one
//! above, a texel the mean of its two by two, for a view below 1:1 to
//! read in place of the whole picture. An experiment (the viewport
//! reads them only behind `GREYCARD_VIEW_MIPS`).
//!
//! The levels are a texture of their own, the first half the
//! picture's size with the rest as its mips, so the picture's texture
//! is as every op and the viewport already bind it. Level `l` of a
//! picture (one is the first reduced) is mip `l - 1` here, and its
//! texel `i` holds the picture's pixels `[2^l i, 2^l (i + 1))`: an odd
//! size drops its last column or row at that level, so a position is
//! divided by `2^l` and nothing else.
//!
//! Drawn, not computed: a half-float plane of one channel takes no
//! storage writes in core WebGPU, and both formats are render targets
//! everywhere. Read by load, so nothing depends on a filter.

/// The long side under which no further level is made: a view that
/// far out has few pixels, and the chain's last levels are its
/// cheapest.
pub const FLOOR: u32 = 256;

/// How many reduced levels a `width` by `height` picture has: halved
/// until the long side is at most [`FLOOR`], none for a picture under
/// two pixels a side.
pub fn count(width: u32, height: u32) -> u32 {
    let (mut w, mut h, mut n) = (width, height, 0);
    while w >= 2 && h >= 2 && (n == 0 || w.max(h) > FLOOR) {
        (w, h, n) = (w / 2, h / 2, n + 1);
    }
    n
}

/// The bytes a picture's reduced levels hold on the device, at
/// `texel` bytes a texel.
pub fn bytes(width: u32, height: u32, texel: u64) -> u64 {
    let (mut w, mut h) = (width, height);
    (0..count(width, height))
        .map(|_| {
            (w, h) = (w / 2, h / 2);
            u64::from(w) * u64::from(h) * texel
        })
        .sum()
}

/// The reference: `data`, `width` by `height` of `channels` values a
/// pixel, halved, each pixel the mean of its two by two rounded to the
/// nearest half float, and the size it comes to. An odd side's last
/// column or row is left out.
pub fn halve(
    data: &[f32],
    width: usize,
    height: usize,
    channels: usize,
    round: impl Fn(f32) -> f32,
) -> (Vec<f32>, usize, usize) {
    let (w, h) = (width / 2, height / 2);
    let mut out = vec![0f32; w * h * channels];
    for y in 0..h {
        for x in 0..w {
            for c in 0..channels {
                let at = |dx: usize, dy: usize| {
                    data[((2 * y + dy).min(height - 1) * width + (2 * x + dx).min(width - 1))
                        * channels
                        + c]
                };
                let sum = at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1);
                out[(y * w + x) * channels + c] = round(sum * 0.25);
            }
        }
    }
    (out, w, h)
}

/// The passes that make a picture's reduced levels, for the two
/// formats the viewport holds a picture's layers in.
pub struct Levels {
    layout: wgpu::BindGroupLayout,
    rgba: wgpu::RenderPipeline,
    r: wgpu::RenderPipeline,
}

impl Levels {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("levels"),
            source: wgpu::ShaderSource::Wgsl(with_halves!("levels.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("levels"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: crate::plumbing::SAMPLED,
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("levels"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let pipeline = |format| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("levels"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            rgba: pipeline(wgpu::TextureFormat::Rgba16Float),
            r: pipeline(wgpu::TextureFormat::R16Float),
            layout,
        }
    }

    /// The reduced levels of `of`, an `Rgba16Float` or `R16Float`
    /// texture, made and waiting in the queue's order: a texture of
    /// its format half its size, its mips the rest. None for a picture
    /// with no reduced level, or another format.
    pub fn make(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        of: &wgpu::Texture,
    ) -> Option<wgpu::Texture> {
        let pipeline = match of.format() {
            wgpu::TextureFormat::Rgba16Float => &self.rgba,
            wgpu::TextureFormat::R16Float => &self.r,
            _ => return None,
        };
        let n = count(of.width(), of.height());
        if n == 0 {
            return None;
        }
        let levels = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("reduced levels"),
            size: wgpu::Extent3d {
                width: of.width() / 2,
                height: of.height() / 2,
                depth_or_array_layers: 1,
            },
            mip_level_count: n,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: of.format(),
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let mip = |m: u32| {
            levels.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: m,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("levels"),
        });
        for m in 0..n {
            let above = match m {
                0 => of.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: 0,
                    mip_level_count: Some(1),
                    ..Default::default()
                }),
                m => mip(m - 1),
            };
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("levels"),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&above),
                }],
            });
            let into = mip(m);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("levels"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &into,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit(Some(encoder.finish()));
        Some(levels)
    }
}

/// A mip of a half-float texture read back as floats, its channels
/// in order: the tests' and the harness's look at a level.
pub fn read(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    mip: u32,
) -> Vec<f32> {
    let channels: u32 = match texture.format() {
        wgpu::TextureFormat::Rgba16Float => 4,
        wgpu::TextureFormat::R16Float => 1,
        other => panic!("no half floats in {other:?}"),
    };
    let (w, h) = (
        (texture.width() >> mip).max(1),
        (texture.height() >> mip).max(1),
    );
    let row = (w * channels * 2).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("a level read back"),
        size: u64::from(row) * u64::from(h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("a level read back"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: mip,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("waiting for the level");
    let data = slice.get_mapped_range().expect("the level mapped");
    let mut out = Vec::with_capacity((w * h * channels) as usize);
    for y in 0..h as usize {
        let line = &data[y * row as usize..][..(w * channels * 2) as usize];
        out.extend(line.as_chunks::<2>().0.iter().map(|b| half_to_f32(*b)));
    }
    out
}

/// A half float's bytes as an f32.
fn half_to_f32(bytes: [u8; 2]) -> f32 {
    let bits = u16::from_le_bytes(bytes);
    let sign = if bits & 0x8000 != 0 { -1.0f32 } else { 1.0 };
    let (e, m) = (i32::from((bits >> 10) & 0x1f), f32::from(bits & 0x3ff));
    sign * match e {
        0 => m * 2f32.powi(-24),
        31 if m == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        e => (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_levels_stop_at_the_floor() {
        assert_eq!(count(1, 1), 0);
        assert_eq!(count(3, 1), 0);
        assert_eq!(count(2, 2), 1);
        assert_eq!(count(300, 200), 1);
        assert_eq!(count(1024, 768), 2);
        // 11656 -> 5828, 2914, 1457, 728, 364, 182.
        assert_eq!(count(11656, 8742), 6);
        assert_eq!(bytes(4, 4, 8), 4 * 8);
        assert_eq!(bytes(1024, 768, 2), (512 * 384 + 256 * 192) * 2);
    }

    #[test]
    fn a_halved_picture_is_its_two_by_twos_mean() {
        let data = [1.0, 3.0, 9.0, 5.0, 7.0, 9.0, 2.0, 2.0, 2.0, 0.0, 0.0, 0.0];
        // 3 wide: the third column is left out.
        let (out, w, h) = halve(&data, 3, 4, 1, |v| v);
        assert_eq!((w, h), (1, 2));
        assert_eq!(out, vec![4.0, 1.0]);
    }

    #[test]
    fn the_shader_parses_and_validates() {
        let source = with_halves!("levels.wgsl");
        let module = naga::front::wgsl::parse_str(source).expect("levels.wgsl parses");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("levels.wgsl validates");
    }
}
