//! The viewport's shader as it was before the plain draw was made
//! faster, for the measurement to draw beside the shader as it is and
//! the test that holds the two to the same bytes (`plain_speed_tests`):
//! each part of `viewport.wgsl` that changed, and what stood there.

/// Each part as it is and as it was, in the shader's order.
const PARTS: [(&str, &str); 0] = [];

/// `viewport.wgsl` with each part put back as it was.
pub(super) fn shader() -> String {
    let mut wgsl = include_str!("../viewport.wgsl").to_string();
    for (now, was) in PARTS {
        assert_eq!(
            wgsl.matches(now).count(),
            1,
            "a part of the shader as it is"
        );
        wgsl = wgsl.replacen(now, was, 1);
    }
    wgsl
}

/// A renderer that draws as the plain draw was drawn: the shader as it
/// was.
pub(super) fn renderer(device: &super::gpu::Device, queue: &super::gpu::Queue) -> super::Renderer {
    super::Renderer::with_shader(device, queue, &shader())
}
