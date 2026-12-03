//! The viewport's shader as it was before the plain draw was made
//! faster, for the measurement to draw beside the shader as it is and
//! the test that holds the two to the same bytes (`plain_speed_tests`):
//! each part of `viewport.wgsl` that changed, and what stood there.

/// Each part as it is and as it was, in the shader's order.
const PARTS: [(&str, &str); 9] = [
    (
        r#"    // Its y: whether the display table marks any color the soft proof
    // cannot hold, in its alpha.
"#,
        r#""#,
    ),
    (
        r#"// The output sharpen's first pass under no mask, at the target's size
// and a margin past each side: the luminance in red and, in the other
// three, the color it was read from, full floats read by load. Read by
// `fs_kept` alone, which `osharp::with_kept` writes from `fs_main`. A
// texel of nothing otherwise.
@group(0) @binding(20) var osharp_kept: texture_2d<f32>;
"#,
        r#""#,
    ),
    (
        r#"        // Only where a band is moved: the mixer's switch is on by
        // default, and with every band at nothing the bands' shares are
        // nothing at any hue, the mean's or the pixel's own. A color
        // slider or a tint alone then paid for the mean's twenty-five
        // taps and their cube roots, most of its pass, to read a hue
        // that chose between nothing and nothing.
        let by_mean = mixer_acts || look.bw;
"#,
        r#"        let by_mean = look.mixer || look.bw;
"#,
    ),
    (
        r#"    // Under no mask through the picture's own table alone: the masks'
    // weights are an array handed down by value, which a draw with
    // none of them paid for as one with sixteen.
    var curved: vec3<f32>;
    if (count == 0u) {
        curved = curve_alone(curves_in);
    } else {
        curved = curve(curves_in, count, weights);
    }
"#,
        r#"    let curved = curve(curves_in, count, weights);
"#,
    ),
    (
        r#"    }
    var s = vec3<f32>(dot(p.m0.xyz, c), dot(p.m1.xyz, c), dot(p.m2.xyz, c));
"#,
        r#"    }
    // The proof's gamut mark is looked up at the working-space color,
    // before the gamut op brings it into the output: the mark is where
    // the proof's profile cannot hold the color the edit made, which is
    // where the op moves it, so an sRGB output proofed for sRGB still
    // warns.
    let wide = encode(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)));
    var s = vec3<f32>(dot(p.m0.xyz, c), dot(p.m1.xyz, c), dot(p.m2.xyz, c));
"#,
    ),
    (
        r#"        // hold it. The mark is looked up at the color before the gamut
        // op brings it into the output: it is where the proof's profile
        // cannot hold the color the edit made, which is where the op
        // moves it, so an sRGB output proofed for sRGB still warns.
        // Only under a table that marks anything (`clip.y`): no other
        // has an alpha over nothing, and the lookup and its encoding
        // were a part of every draw.
        if (p.clip.y > 0.5) {
            let wide = encode(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)));
            let mark = textureSampleLevel(lut, lut_samp, wide * (n - 1.0) / n + 0.5 / n, 0.0);
            if (mark.a > 0.5 && !bare) {
                d = vec3<f32>(0.5, 0.5, 0.5);
                overlaid = true;
            }
"#,
        r#"        // hold it.
        let mark = textureSampleLevel(lut, lut_samp, wide * (n - 1.0) / n + 0.5 / n, 0.0);
        if (mark.a > 0.5 && !bare) {
            d = vec3<f32>(0.5, 0.5, 0.5);
            overlaid = true;
"#,
    ),
    (
        r#"    if (whites == 0.0) {
        return c;
    }
    let y = dot(LUMA, c);
    let u = log2(max(y, 1e-12) / MID_GREY) - pivot;
    if (u <= 0.0) {
"#,
        r#"    let y = dot(LUMA, c);
    let u = log2(max(y, 1e-12) / MID_GREY) - pivot;
    if (whites == 0.0 || u <= 0.0) {
"#,
    ),
    (
        r#"// `curve` under no local: held to 0 to 1 as `locals_curved` leaves
// it, then through the global table.
fn curve_alone(e: vec3<f32>) -> vec3<f32> {
    let v = clamp(e, vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0;
    let i = min(vec3<u32>(v), vec3<u32>(254u));
    let f = v - vec3<f32>(i);
    let a = vec3<f32>(curves[i.x].x, curves[i.y].y, curves[i.z].z);
    let b = vec3<f32>(curves[i.x + 1u].x, curves[i.y + 1u].y, curves[i.z + 1u].z);
    return a + f * (b - a);
}

"#,
        r#""#,
    ),
    (
        r#"// A channel's least and most over a to b: its ends and where it turns
// between them, in `gamut::depth`'s order. The turns are two at most
// (`gamut_turns`), read one by one and not in a loop.
fn gamut_span(h: vec4<f32>, t: Turns, a: f32, b: f32) -> vec2<f32> {
    let va = cubic_at(h, a);
    let vb = cubic_at(h, b);
    var low = min(va, vb);
    var high = max(va, vb);
    if (t.n > 2) {
        let u = t.cuts[1];
        if (u > a && u < b) {
            let v = cubic_at(h, u);
            low = min(low, v);
            high = max(high, v);
        }
    }
    if (t.n > 3) {
        let u = t.cuts[2];
        if (u > a && u < b) {
            let v = cubic_at(h, u);
            low = min(low, v);
            high = max(high, v);
        }
    }
    return vec2<f32>(low, high);
}
//
// A channel after a channel, written out: a loop here is guarded each
// time around and never unrolled, and the bisection runs this twenty
// times a pixel out of the cube, which on a saturated frame was two
// thirds of a draw. No further than this: with `gamut_turns` made of
// selects too, nothing on the way out of the cube was memory, the
// device worked it for every pixel inside the cube as well, and a
// level moved in a few bytes of a view.
fn gamut_depth(c: Chans, t0: f32, e: f32) -> f32 {
    let a = min(t0, e);
    let b = max(t0, e);
    let past = e >= t0;
    let s0 = gamut_span(c.h[0], c.t[0], a, b);
    let s1 = gamut_span(c.h[1], c.t[1], a, b);
    let s2 = gamut_span(c.h[2], c.t[2], a, b);
    var d = max(-1e30, select(-s0.y, -s0.x, past));
    d = max(d, select(-s1.y, -s1.x, past));
    d = max(d, select(-s2.y, -s2.x, past));
"#,
        r#"fn gamut_depth(c: Chans, t0: f32, e: f32) -> f32 {
    let a = min(t0, e);
    let b = max(t0, e);
    var d = -1e30;
    for (var k = 0; k < 3; k++) {
        let h = c.h[k];
        let t = c.t[k];
        let va = cubic_at(h, a);
        let vb = cubic_at(h, b);
        var low = min(va, vb);
        var high = max(va, vb);
        for (var i = 1; i < t.n - 1; i++) {
            let u = t.cuts[i];
            if (u > a && u < b) {
                let v = cubic_at(h, u);
                low = min(low, v);
                high = max(high, v);
            }
        }
        d = max(d, select(-high, -low, e >= t0));
    }
"#,
    ),
];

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
/// was, and the output sharpen's two passes each drawing the picture.
pub(super) fn renderer(device: &super::gpu::Device, queue: &super::gpu::Queue) -> super::Renderer {
    let mut renderer = super::Renderer::with_shader(device, queue, &shader());
    renderer.keeps_color = false;
    renderer
}
