//! The viewport's shader as it was before the plain draw was made
//! faster, for the measurement to draw beside the shader as it is and
//! the test that holds the two to the same bytes (`plain_speed_tests`):
//! each part of `viewport.wgsl` that changed, and what stood there.

/// Each part as it is and as it was, in the shader's order.
const PARTS: [(&str, &str); 17] = [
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
    // #endif
    var s = vec3<f32>(dot(p.m0.xyz, c), dot(p.m1.xyz, c), dot(p.m2.xyz, c));
"#,
        r#"    }
    // #endif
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
        r#"    // The scopes' weight, a mask's where they weigh by one: asked
    // for only then, since asking hands the masks' weights down by
    // value, sixteen floats that every other draw paid for too.
    var scope = 1.0;
    if (p.range.w > 0.5) {
        scope = scope_weight(count, weights);
    }
    return vec4<f32>(d, scope);
"#,
        r#"    return vec4<f32>(d, scope_weight(count, weights));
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
        r#"//
// A row's taps are written out for the counts a view takes
// (`minify::MOST_TAPS`): a loop is guarded each time around and never
// unrolled, and at four a side the taps were two fifths of a fitted
// 100 MP frame's draw. Each addition is pinned so the sum stays in the
// loop's order, and a tap's place across is found as a scalar beside
// the row's place down: found as a vector with the row's, three taps a
// side came out of the device's compiler a rounding apart.
fn footprint_mean(tex: texture_2d<f32>, pt: vec2<f32>, n: u32) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(tex));
    let cell = 1.0 / f32(n);
    var acc = vec4<f32>(0.0);
    for (var j = 0u; j < n; j = j + 1u) {
        let y = (f32(j) + 0.5) * cell - 0.5;
        if (n == 4u) {
            acc = pinned4(acc + footprint_tap(tex, pt, size, vec2<f32>((0.0 + 0.5) * cell - 0.5, y)));
            acc = pinned4(acc + footprint_tap(tex, pt, size, vec2<f32>((1.0 + 0.5) * cell - 0.5, y)));
            acc = pinned4(acc + footprint_tap(tex, pt, size, vec2<f32>((2.0 + 0.5) * cell - 0.5, y)));
            acc = pinned4(acc + footprint_tap(tex, pt, size, vec2<f32>((3.0 + 0.5) * cell - 0.5, y)));
        } else if (n == 3u) {
            acc = pinned4(acc + footprint_tap(tex, pt, size, vec2<f32>((0.0 + 0.5) * cell - 0.5, y)));
            acc = pinned4(acc + footprint_tap(tex, pt, size, vec2<f32>((1.0 + 0.5) * cell - 0.5, y)));
            acc = pinned4(acc + footprint_tap(tex, pt, size, vec2<f32>((2.0 + 0.5) * cell - 0.5, y)));
        } else if (n == 2u) {
            acc = pinned4(acc + footprint_tap(tex, pt, size, vec2<f32>((0.0 + 0.5) * cell - 0.5, y)));
            acc = pinned4(acc + footprint_tap(tex, pt, size, vec2<f32>((1.0 + 0.5) * cell - 0.5, y)));
        } else {
            for (var i = 0u; i < n; i = i + 1u) {
                let off = (vec2<f32>(f32(i), f32(j)) + 0.5) * cell - 0.5;
                let s = texel_at(source_of(frame_at(pt + off)));
                acc = acc + textureSampleLevel(tex, samp, to_texture(s) / size, 0.0);
            }
        }
    }
    return acc / f32(n * n);
}

// One tap of `footprint_mean`: `tex` where the target position `off`
// from `pt` lands in the source.
fn footprint_tap(tex: texture_2d<f32>, pt: vec2<f32>, size: vec2<f32>, off: vec2<f32>) -> vec4<f32> {
    let s = texel_at(source_of(frame_at(pt + off)));
    return textureSampleLevel(tex, samp, to_texture(s) / size, 0.0);
}

// A sum as it stands, to the bit: the exclusive-or with a zero the
// compiler cannot know is one keeps it from adding a row's taps in
// another order, which Metal's fast math otherwise may.
fn pinned4(v: vec4<f32>) -> vec4<f32> {
    return bitcast<vec4<f32>>(bitcast<vec4<u32>>(v) ^ vec4<u32>(bitcast<u32>(p.view.x) >> 31u));
"#,
        r#"fn footprint_mean(tex: texture_2d<f32>, pt: vec2<f32>, n: u32) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(tex));
    let cell = 1.0 / f32(n);
    var acc = vec4<f32>(0.0);
    for (var j = 0u; j < n; j = j + 1u) {
        for (var i = 0u; i < n; i = i + 1u) {
            let off = (vec2<f32>(f32(i), f32(j)) + 0.5) * cell - 0.5;
            let s = texel_at(source_of(frame_at(pt + off)));
            acc = acc + textureSampleLevel(tex, samp, to_texture(s) / size, 0.0);
        }
    }
    return acc / f32(n * n);
"#,
    ),
    (
        r#"// `local_ab_of` about the texel `center`, its taps held to `lo` and
// `hi`. A row's five taps are written out (`MEAN_RADIUS` each way),
// each addition pinned in the loop's order: a loop is guarded each
// time around and never unrolled, and the taps are most of the
// mixer's pass.
"#,
        r#"// `local_ab_of` about the texel `center`, its taps held to `lo` and
// `hi`.
"#,
    ),
    (
        r#"        acc = pinned2(acc + ab_tap(tex, clamp(center.x - 2, lo.x, hi.x), sy));
        acc = pinned2(acc + ab_tap(tex, clamp(center.x - 1, lo.x, hi.x), sy));
        acc = pinned2(acc + ab_tap(tex, clamp(center.x, lo.x, hi.x), sy));
        acc = pinned2(acc + ab_tap(tex, clamp(center.x + 1, lo.x, hi.x), sy));
        acc = pinned2(acc + ab_tap(tex, clamp(center.x + 2, lo.x, hi.x), sy));
    }
    let n = f32(2 * MEAN_RADIUS + 1);
    return acc / (n * n);
}

// One tap of `local_ab_of`: a texel through the white balance, its
// Oklab a and b.
fn ab_tap(tex: texture_2d<f32>, sx: i32, sy: i32) -> vec2<f32> {
    let t = textureLoad(tex, vec2<i32>(sx, sy), 0).rgb;
    let c = vec3<f32>(dot(p.w0.xyz, t), dot(p.w1.xyz, t), dot(p.w2.xyz, t));
    let lms = signed_cbrt(vec3<f32>(dot(p.ok_in0.xyz, c), dot(p.ok_in1.xyz, c), dot(p.ok_in2.xyz, c)));
    return (LMS_TO_LAB * lms).yz;
}

// `pinned4` of two lanes.
fn pinned2(v: vec2<f32>) -> vec2<f32> {
    return bitcast<vec2<f32>>(bitcast<vec2<u32>>(v) ^ vec2<u32>(bitcast<u32>(p.view.x) >> 31u));
"#,
        r#"        for (var i = -MEAN_RADIUS; i <= MEAN_RADIUS; i = i + 1) {
            let sx = clamp(center.x + i, lo.x, hi.x);
            let t = textureLoad(tex, vec2<i32>(sx, sy), 0).rgb;
            let c = vec3<f32>(dot(p.w0.xyz, t), dot(p.w1.xyz, t), dot(p.w2.xyz, t));
            let lms = signed_cbrt(vec3<f32>(dot(p.ok_in0.xyz, c), dot(p.ok_in1.xyz, c), dot(p.ok_in2.xyz, c)));
            acc = acc + (LMS_TO_LAB * lms).yz;
        }
    }
    let n = f32(2 * MEAN_RADIUS + 1);
    return acc / (n * n);
"#,
    ),
    (
        r#"// A texture at a position, pixel centers at halves, edges clamped. A
// row's four taps are written out, each addition pinned in the loop's
// order with its multiply inside, the compiler's to fuse as it does in
// a loop: a loop is guarded each time around and never unrolled, and
// the sixteen taps were a fifth of a leveled picture's draw at 1:1.
"#,
        r#"// A texture at a position, pixel centers at halves, edges clamped.
"#,
    ),
    (
        r#"        out = pinned4(out + wx[0] * wy[j] * textureLoad(tex, vec2<i32>(clamp(i32(f.x) - 1, 0, limit.x), sy), 0));
        out = pinned4(out + wx[1] * wy[j] * textureLoad(tex, vec2<i32>(clamp(i32(f.x), 0, limit.x), sy), 0));
        out = pinned4(out + wx[2] * wy[j] * textureLoad(tex, vec2<i32>(clamp(i32(f.x) + 1, 0, limit.x), sy), 0));
        out = pinned4(out + wx[3] * wy[j] * textureLoad(tex, vec2<i32>(clamp(i32(f.x) + 2, 0, limit.x), sy), 0));
"#,
        r#"        for (var i = 0; i < 4; i = i + 1) {
            let sx = clamp(i32(f.x) + i - 1, 0, limit.x);
            out = out + wx[i] * wy[j] * textureLoad(tex, vec2<i32>(sx, sy), 0);
        }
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
        r#"    // The cell's black and white corners, and the two nodes between
    // them on the way the order of f's lanes takes: four reads, chosen
    // first and read once, where a branch an order read its own and
    // some of them twice. The edges are the same differences.
    let c000 = look_node(i.x, i.y, i.z);
    let c111 = look_node(i.x + 1, i.y + 1, i.z + 1);
    var first = vec3<i32>(0, 1, 0);
    var second = vec3<i32>(1, 1, 0);
    var order = 5;
    if (f.x > f.y) {
        if (f.y > f.z) {
            first = vec3<i32>(1, 0, 0);
            second = vec3<i32>(1, 1, 0);
            order = 0;
        } else if (f.x > f.z) {
            first = vec3<i32>(1, 0, 0);
            second = vec3<i32>(1, 0, 1);
            order = 1;
        } else {
            first = vec3<i32>(0, 0, 1);
            second = vec3<i32>(1, 0, 1);
            order = 2;
        }
    } else if (f.z > f.y) {
        first = vec3<i32>(0, 0, 1);
        second = vec3<i32>(0, 1, 1);
        order = 3;
    } else if (f.z > f.x) {
        first = vec3<i32>(0, 1, 0);
        second = vec3<i32>(0, 1, 1);
        order = 4;
    }
    let a = textureLoad(look_lut, i + first, 0).rgb;
    let b = textureLoad(look_lut, i + second, 0).rgb;
    var er: vec3<f32>;
    var eg: vec3<f32>;
    var eb: vec3<f32>;
    switch (order) {
        case 0: {
            er = a - c000;
            eg = b - a;
            eb = c111 - b;
        }
        case 1: {
            er = a - c000;
            eg = c111 - b;
            eb = b - a;
        }
        case 2: {
            er = b - a;
            eg = c111 - b;
            eb = a - c000;
        }
        case 3: {
            er = c111 - b;
            eg = b - a;
            eb = a - c000;
        }
        case 4: {
            er = c111 - b;
            eg = a - c000;
            eb = b - a;
        }
        default: {
            er = b - a;
            eg = a - c000;
            eb = c111 - b;
        }
"#,
        r#"    let c000 = look_node(i.x, i.y, i.z);
    var er: vec3<f32>;
    var eg: vec3<f32>;
    var eb: vec3<f32>;
    if (f.x > f.y) {
        if (f.y > f.z) {
            er = look_node(i.x + 1, i.y, i.z) - c000;
            eg = look_node(i.x + 1, i.y + 1, i.z) - look_node(i.x + 1, i.y, i.z);
            eb = look_node(i.x + 1, i.y + 1, i.z + 1) - look_node(i.x + 1, i.y + 1, i.z);
        } else if (f.x > f.z) {
            er = look_node(i.x + 1, i.y, i.z) - c000;
            eg = look_node(i.x + 1, i.y + 1, i.z + 1) - look_node(i.x + 1, i.y, i.z + 1);
            eb = look_node(i.x + 1, i.y, i.z + 1) - look_node(i.x + 1, i.y, i.z);
        } else {
            er = look_node(i.x + 1, i.y, i.z + 1) - look_node(i.x, i.y, i.z + 1);
            eg = look_node(i.x + 1, i.y + 1, i.z + 1) - look_node(i.x + 1, i.y, i.z + 1);
            eb = look_node(i.x, i.y, i.z + 1) - c000;
        }
    } else if (f.z > f.y) {
        er = look_node(i.x + 1, i.y + 1, i.z + 1) - look_node(i.x, i.y + 1, i.z + 1);
        eg = look_node(i.x, i.y + 1, i.z + 1) - look_node(i.x, i.y, i.z + 1);
        eb = look_node(i.x, i.y, i.z + 1) - c000;
    } else if (f.z > f.x) {
        er = look_node(i.x + 1, i.y + 1, i.z + 1) - look_node(i.x, i.y + 1, i.z + 1);
        eg = look_node(i.x, i.y + 1, i.z) - c000;
        eb = look_node(i.x, i.y + 1, i.z + 1) - look_node(i.x, i.y + 1, i.z);
    } else {
        er = look_node(i.x + 1, i.y + 1, i.z) - look_node(i.x, i.y + 1, i.z);
        eg = look_node(i.x, i.y + 1, i.z) - c000;
        eb = look_node(i.x + 1, i.y + 1, i.z + 1) - look_node(i.x + 1, i.y + 1, i.z);
"#,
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
    (
        r#"    // No channel over the knee, which is most of any picture: nothing
    // moves, found before the loop that would move it and not by
    // going round it.
    let knee = g.rail.y;
    if (!((r.x - y) / head > knee || (r.y - y) / head > knee || (r.z - y) / head > knee)) {
        return vec4<f32>(c, 0.0);
    }
"#,
        r#""#,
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
