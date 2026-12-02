//! The move into the working space on the device, so a demosaic's
//! result need not come back to the host to be turned into the picture
//! the ops read: the matrix of `greycard_core::develop::apply_matrix`
//! and the turn of `greycard_core::develop::orient`, written straight
//! into a picture's three planes ([`crate::Image`]), as
//! [`Context::upload`] of the reference's result would have made them.
//!
//! That is all of `greycard_core::develop::finish` that changes a
//! sample under the default settings. A camera profile's map and its
//! look table, which `finish` runs between the matrix and the turn, are
//! not here: a caller with either takes the host's path.
//!
//! A demosaic hands its result over a band at a time, from the storage
//! buffer the band was computed in ([`Target::bind`]), so nothing of the
//! picture is read back or sent up. [`Context::demosaic_into_working`]
//! is the demosaics' entry; [`Context::into_working`] runs the move
//! alone on camera RGB from the host, for the test against the
//! reference.
//!
//! Where it can differ from the reference: the three products and two
//! sums a channel, which the device may fuse, so an ULP or two of the
//! result. The turn moves whole pixels and is exact.

use greycard_core::develop::dual::DualContrast;
use greycard_core::raw::{CfaPattern, Orientation};

use crate::demosaic::Frame;
use crate::plumbing::{
    PICTURE_OUT, STORAGE_BUFFER_READ, Uniforms, groups, layout, picture_texture, pipeline, uniform,
};
use crate::{Context, Error, Image, Result};

/// The shader's uniform, laid out as WGSL lays it out.
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    red: [f32; 4],
    green: [f32; 4],
    blue: [f32; 4],
    size: [u32; 2],
    first: u32,
    rows: u32,
    skip: u32,
    orientation: u32,
    pad: [u32; 2],
}

const _: () = assert!(std::mem::size_of::<Params>() == 80);

/// The move's pipeline, built once per device.
pub(crate) struct Pipelines {
    layout: wgpu::BindGroupLayout,
    kernel: wgpu::ComputePipeline,
}

impl Pipelines {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("into working"),
            source: wgpu::ShaderSource::Wgsl(include_str!("working.wgsl").into()),
        });
        let layout = layout(
            device,
            "into working",
            &[uniform(true), STORAGE_BUFFER_READ, PICTURE_OUT],
        );
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("into working"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        Self {
            kernel: pipeline(device, &module, &pl, "into_working"),
            layout,
        }
    }
}

/// What the move into the working space does to camera RGB: the matrix
/// and the orientation `greycard_core::develop::finish` reads off a
/// prepared frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntoWorking {
    /// The camera's RGB into the working space, by columns, as
    /// `greycard_core::develop::apply_matrix` takes it.
    pub matrix: [[f32; 3]; 3],
    pub orientation: Orientation,
}

/// A demosaic with a version on the device.
#[derive(Debug, Clone, Copy)]
pub enum DeviceDemosaic {
    Rcd,
    Vng4,
    Amaze,
    /// RCD and VNG4, by the dual's contrast.
    RcdDual(DualContrast),
    /// AMaZE and VNG4, by the dual's contrast.
    AmazeDual(DualContrast),
}

/// The orientation as the shader reads it: the EXIF tag's order.
fn code(orientation: Orientation) -> u32 {
    match orientation {
        Orientation::Normal => 0,
        Orientation::FlipHorizontal => 1,
        Orientation::Rotate180 => 2,
        Orientation::FlipVertical => 3,
        Orientation::Transpose => 4,
        Orientation::Rotate90 => 5,
        Orientation::Transverse => 6,
        Orientation::Rotate270 => 7,
    }
}

/// A picture in the working space being made on the device: where a
/// demosaic's bands go.
pub(crate) struct Target<'a> {
    pipelines: &'a Pipelines,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    params: Params,
    /// The picture's size, turned.
    size: (u32, u32),
}

impl Target<'_> {
    /// The move reading `source`, a buffer of interleaved camera RGB in
    /// rows of the frame's width, for up to `bands` dispatches.
    pub(crate) fn bind(&self, ctx: &Context, source: &wgpu::Buffer, bands: usize) -> Bound<'_> {
        let uniforms = Uniforms::new(&ctx.device, "into working params", bands.max(1) as u64);
        let bind = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("into working"),
            layout: &self.pipelines.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: source.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.view),
                },
            ],
        });
        Bound {
            target: self,
            uniforms,
            bind,
        }
    }

    /// The picture, once everything that writes it is submitted.
    fn into_image(self) -> Image {
        Image {
            texture: self.texture,
            width: self.size.0,
            height: self.size.1,
            threshold: std::sync::OnceLock::new(),
        }
    }
}

/// A [`Target`] bound to the buffer a run's bands are computed in.
pub(crate) struct Bound<'a> {
    target: &'a Target<'a>,
    uniforms: Uniforms,
    bind: wgpu::BindGroup,
}

impl Bound<'_> {
    /// Rows `first..first + rows` of the frame, which start `skip` rows
    /// into the buffer, into the picture: a pass of its own on
    /// `encoder`, after whatever wrote the buffer.
    pub(crate) fn encode(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        skip: usize,
        first: usize,
        rows: usize,
    ) {
        let params = Params {
            first: first as u32,
            rows: rows as u32,
            skip: skip as u32,
            ..self.target.params
        };
        let slot = self.uniforms.push(queue, &params);
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&self.target.pipelines.kernel);
        pass.set_bind_group(0, &self.bind, &[slot]);
        pass.dispatch_workgroups(groups(params.size[0], 16), groups(rows as u32, 16), 1);
    }
}

/// The most a band of a frame kept on the device takes on its way into
/// the picture.
const BAND_BYTES: u64 = 64 << 20;

impl Context {
    /// A picture of a `width` by `height` camera frame, turned as `to`
    /// has it, for a demosaic's bands. Made within the caller's error
    /// scope.
    fn working_target(&self, width: usize, height: usize, to: &IntoWorking) -> Result<Target<'_>> {
        let swaps = matches!(
            to.orientation,
            Orientation::Transpose
                | Orientation::Rotate90
                | Orientation::Transverse
                | Orientation::Rotate270
        );
        let (w, h) = self.fits(width, height)?;
        let size = if swaps { (h, w) } else { (w, h) };
        let pipelines = self.working_pipelines()?;
        // As an upload's, and written by the move.
        let texture = picture_texture(
            &self.device,
            "developed on the device, full floats",
            size,
            wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
        );
        let view = crate::plumbing::picture_view(&texture);
        let column = |c: [f32; 3]| [c[0], c[1], c[2], 0.0];
        Ok(Target {
            pipelines,
            texture,
            view,
            params: Params {
                red: column(to.matrix[0]),
                green: column(to.matrix[1]),
                blue: column(to.matrix[2]),
                size: [w, h],
                orientation: code(to.orientation),
                ..Default::default()
            },
            size,
        })
    }

    /// A frame of camera RGB kept on the device into the picture, a
    /// band of its rows at a time.
    pub(crate) fn frame_into_working(
        &self,
        frame: &Frame,
        width: usize,
        height: usize,
        target: &Target,
    ) {
        let row_bytes = width as u64 * 12;
        let rows = ((BAND_BYTES / row_bytes) as usize).clamp(1, height);
        let band = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("into working band"),
            size: rows as u64 * row_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bound = target.bind(self, &band, height.div_ceil(rows));
        for y0 in (0..height).step_by(rows) {
            let y1 = (y0 + rows).min(height);
            let mut encoder = self.encoder("into working");
            frame.copy_out(&mut encoder, y0, y1, &band, 0);
            bound.encode(&self.queue, &mut encoder, 0, y0, y1 - y0);
            self.queue.submit(Some(encoder.finish()));
        }
    }

    /// The move into the working space alone: interleaved camera RGB
    /// from the host, the matrix and the turn of
    /// `greycard_core::develop::finish` on the device, the picture left
    /// there as [`Context::upload`] of the reference's would be.
    pub fn into_working(
        &self,
        rgb: &[f32],
        width: usize,
        height: usize,
        to: &IntoWorking,
    ) -> Result<Image> {
        if rgb.len() != width * height * 3 {
            return Err(Error::Unsupported(format!(
                "a {width}x{height} picture with {} samples",
                rgb.len()
            )));
        }
        self.scoped("moving into the working space", || {
            let target = self.working_target(width, height, to)?;
            let frame = self.demosaic_frame(width, height);
            frame.upload(&self.queue, rgb);
            self.frame_into_working(&frame, width, height, &target);
            crate::probe::time("wait: compute, nothing read back", 0, || self.wait())?;
            Ok(target.into_image())
        })
    }

    /// A demosaic and the move into the working space with the picture
    /// kept on the device throughout: what the demosaic's own entry,
    /// `greycard_core::develop::finish` and [`Context::upload`] make
    /// between them, with nothing of the picture read back or sent up.
    /// The same frames are [`Error::Unsupported`] as the demosaic's own
    /// entry has them, for the caller to take the host's path.
    ///
    /// Under the dual's automatic threshold the detail result is still
    /// read back once, for the threshold's search on the host.
    pub fn demosaic_into_working(
        &self,
        samples: &[f32],
        width: usize,
        height: usize,
        pattern: &CfaPattern,
        method: DeviceDemosaic,
        to: &IntoWorking,
    ) -> Result<Image> {
        self.scoped("demosaicing into the working space", || {
            let target = self.working_target(width, height, to)?;
            match method {
                DeviceDemosaic::Rcd => self.rcd_to(samples, width, height, pattern, &target)?,
                DeviceDemosaic::Vng4 => self.vng4_to(samples, width, height, pattern, &target)?,
                DeviceDemosaic::Amaze => {
                    self.amaze_alone_to(samples, width, height, pattern, &target)?
                }
                DeviceDemosaic::RcdDual(contrast) => {
                    self.rcd_dual_to(samples, width, height, pattern, contrast, Some(&target))?;
                }
                DeviceDemosaic::AmazeDual(contrast) => {
                    self.amaze_dual_to(samples, width, height, pattern, contrast, Some(&target))?;
                }
            }
            // The run's buffers are let go before whatever comes next
            // makes its own, and its errors are in before the scope
            // closes.
            crate::probe::time("wait: compute, nothing read back", 0, || self.wait())?;
            Ok(target.into_image())
        })
    }
}

#[cfg(test)]
mod tests {
    /// The shader parses and validates without a device.
    #[test]
    fn the_shader_parses_and_validates() {
        let source = include_str!("working.wgsl");
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("working.wgsl:\n{}", e.emit_to_string(source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("working.wgsl: {e:?}"));
    }

    /// The uniform sits where the WGSL puts it.
    #[test]
    fn the_params_are_laid_out_as_the_shader_reads_them() {
        use super::Params;
        use std::mem::offset_of;
        assert_eq!(offset_of!(Params, green), 16);
        assert_eq!(offset_of!(Params, blue), 32);
        assert_eq!(offset_of!(Params, size), 48);
        assert_eq!(offset_of!(Params, first), 56);
        assert_eq!(offset_of!(Params, rows), 60);
        assert_eq!(offset_of!(Params, skip), 64);
        assert_eq!(offset_of!(Params, orientation), 68);
    }

    /// The shader's orientation codes are the EXIF tag's order, as the
    /// enum is declared.
    #[test]
    fn the_orientation_codes_follow_the_tag() {
        use greycard_core::raw::Orientation;
        for tag in 1..=8u16 {
            let o = Orientation::from_exif(tag).expect("a tag of 1 to 8");
            assert_eq!(super::code(o), u32::from(tag) - 1);
        }
    }
}
