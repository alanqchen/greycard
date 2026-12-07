//! The viewport's shader with the masks' sums as they were before they
//! were made faster, for the measurement to draw beside the shader as
//! it is (`mask_speed_tests`): each part of `viewport.wgsl` that
//! changed, and what stood there.

/// Each part as it is and as it was, in the shader's order.
const PARTS: [(&str, &str); 5] = [
    (
        r#"    // The eight bands of each, four a vector as the uniforms hold
    // them (`band_value`), and never an array written by an index: one
    // written in the locals' loop kept the whole look out of registers,
    // and a draw under eight masks took twice as long for it.
    bw_w0: vec4<f32>,
    bw_w1: vec4<f32>,
    hue0: vec4<f32>,
    hue1: vec4<f32>,
    sat0: vec4<f32>,
    sat1: vec4<f32>,
    lum0: vec4<f32>,
    lum1: vec4<f32>,
};

"#,
        r#"    bw_w: array<f32, 8>,
    hue: array<f32, 8>,
    sat: array<f32, 8>,
    lum: array<f32, 8>,
};

"#,
    ),
    (
        r#"    // The strength is one scalar on the summed gain
    // (`BlackWhite::stops`), and nothing but the picture's own
    // section writes these, so it rides on the weights here.
    let none = vec4<f32>(0.0);
    look.bw_w0 = select(none, p.bw_w0 * p.bw.y, look.bw);
    look.bw_w1 = select(none, p.bw_w1 * p.bw.y, look.bw);
    look.hue0 = select(none, p.mix_hue0, look.mixer);
    look.hue1 = select(none, p.mix_hue1, look.mixer);
    look.sat0 = select(none, p.mix_sat0, look.mixer);
    look.sat1 = select(none, p.mix_sat1, look.mixer);
    look.lum0 = select(none, p.mix_lum0, look.mixer);
    look.lum1 = select(none, p.mix_lum1, look.mixer);
"#,
        r#"    for (var b = 0u; b < 8u; b = b + 1u) {
        // The strength is one scalar on the summed gain
        // (`BlackWhite::stops`), and nothing but the picture's own
        // section writes these, so it rides on the weights here.
        look.bw_w[b] = select(0.0, band_value(p.bw_w0, p.bw_w1, b) * p.bw.y, look.bw);
        look.hue[b] = select(0.0, band_value(p.mix_hue0, p.mix_hue1, b), look.mixer);
        look.sat[b] = select(0.0, band_value(p.mix_sat0, p.mix_sat1, b), look.mixer);
        look.lum[b] = select(0.0, band_value(p.mix_lum0, p.mix_lum1, b), look.mixer);
    }
"#,
    ),
    (
        r#"    // The masks' Detail amounts here, summed by their weights, as
    // `detail::amounts` sums them.
    var detail_k = vec4<f32>(0.0);
    var detail_s = 0.0;
    // The output sharpen's amounts here, as `Plan::amounts_at` makes
    // them: the masks' takes scale the picture's, their additions sum
    // on top, each into its term (the local's `tone.w`).
    var osharp_scale = 1.0;
    var osharp_add = array<f32, 4>(0.0, 0.0, 0.0, 0.0);
    // The masks' grain Amounts here, summed by their weights, as
    // `finish::grain_share` sums them.
    var grain_k = 0.0;
    // #if MASKS
    // Each mask's weight first, in a loop of its own, and then a loop
    // for each thing the weights are summed into, beside what reads
    // the sum: every sum carried through the loop that evaluates the
    // masks is a register every pixel holds through it, and with the
    // mixer's bands and the white's rows among them a draw under eight
    // masks took twice as long. The sums are the same sums, a local at
    // a time in the locals' order.
    for (var k = 0u; k < count; k = k + 1u) {
        weights[k] = mask_at(locals[k], uv, sample);
    }
    for (var k = 0u; k < count; k = k + 1u) {
        let l = locals[k];
        let w = weights[k] * f32(l.enabled) * l.tone.y;
        if (w <= 0.0) { continue; }
        if (any(l.detail != vec4<f32>(0.0))) {
            detail_k = detail_k + w * l.detail;
        }
        detail_s = detail_s + w * l.sharpen;
        if (l.tint.z != 0.0) {
            grain_k = grain_k + w * l.tint.z;
        }
        let osharp_share = w * l.tone.z;
        if (osharp_share < 0.0) {
            osharp_scale = osharp_scale * max(1.0 + osharp_share, 0.0);
        } else {
            let term = clamp(i32(l.tone.w + 0.5), 0, 3);
            osharp_add[term] = osharp_add[term] + osharp_share;
        }
        look.exposure = look.exposure + w * l.exposure;
        look.contrast = look.contrast + w * (l.contrast - 1.0);
        look.highlights = look.highlights + w * l.highlights;
        look.midtones = look.midtones + w * l.tone.x;
        look.shadows = look.shadows + w * l.shadows;
        look.whites = look.whites + w * l.whites;
        look.blacks = look.blacks + w * l.blacks;
        if (l.color > 0.5) {
            look.color = true;
            look.saturation = look.saturation + w * l.saturation;
            look.vibrance = look.vibrance + w * l.vibrance;
        }
        look.tint = look.tint + w * l.tint.xy;
        if (l.shaded > 0.5) { look.shaded = true; }
    }
    // #endif
    // The summed contrast held at `MIN_CONTRAST`, as `finish_pixel_with`
    // holds it: two stacked flattenings cannot flatten past it, and
    // `pow` of zero to a power of zero or under is undefined here.
    look.contrast = max(look.contrast, MIN_CONTRAST);
    // The masks' Detail on the developed picture, before any white,
    // as `finish_pixel_with` puts it on, from the planes read where
    // the source was.
    // Through the threshold as `detail::soft`: nothing under
    // `NEGLIGIBLE`, a ramp to twice it, then the amount as it is.
    let ka = abs(detail_k);
    let ramp = sign(detail_k) * 2.0 * (ka - vec4<f32>(DETAIL_NEGLIGIBLE));
    detail_k = select(detail_k, ramp, ka < vec4<f32>(2.0 * DETAIL_NEGLIGIBLE));
    detail_k = select(detail_k, vec4<f32>(0.0), ka < vec4<f32>(DETAIL_NEGLIGIBLE));
    let detailed = any(detail_k != vec4<f32>(0.0));
    let sa = abs(detail_s);
    detail_s = select(detail_s, sign(detail_s) * 2.0 * (sa - DETAIL_NEGLIGIBLE), sa < 2.0 * DETAIL_NEGLIGIBLE);
    detail_s = clamp(select(detail_s, 0.0, sa < DETAIL_NEGLIGIBLE), -1.0, 1.0);
    var td = t;
    // The sharpen's delta first, the develop's last op undone or done
    // again, as `detail::apply` puts it on.
    // #if MASKS
    if (p.detail_clip.w < 0.0) {
        detail_s = max(detail_s, 0.0);
    }
    let pedestal = abs(p.detail_clip.w);
    if (detail_s != 0.0 && pedestal > 0.0 && all(textureDimensions(sharpen_plane) == textureDimensions(src))) {
        var d: f32;
        if (minified && leveled && p.range_sample.y > 0.5) {
            d = levels_mean(sharpen_plane, sharpen_levels, pos.xy).r;
        } else if (minified) {
            d = footprint_mean(sharpen_plane, pos.xy, taps).r;
        } else if (p.cubic.x < 0.5) {
            d = planes_at(sharpen_plane, tex_at).r;
        } else {
            d = sample_cubic(sharpen_plane, tex_at).r;
        }
        if (d != 0.0) {
            td = (td + pedestal) * exp2(detail_s * d) - pedestal;
        }
    }
    if (detailed && p.detail.w > 0.5 && all(textureDimensions(detail_planes) == textureDimensions(src))) {
        var bands: vec4<f32>;
        if (minified) {
            bands = footprint_mean(detail_planes, pos.xy, taps);
        } else if (p.cubic.x < 0.5) {
            bands = planes_at(detail_planes, tex_at);
        } else {
            bands = sample_cubic(detail_planes, tex_at);
        }
        td = detail_at(td, bands, detail_k);
    }
    // #endif
    // The white balance here, rows: the preview's (the develop's own
    // white until a new one lands), and each local's own blended in
    // over it by its weight, as `white_at` in `finish.rs` blends them
    // over the develop's. A local's says what the light is wherever
    // the global's is, so it is blended against the preview's, not
    // against nothing.
    var wm0 = p.w0.xyz;
    var wm1 = p.w1.xyz;
    var wm2 = p.w2.xyz;
    var whited = false;
    // #if MASKS
    if (p.bw.w > 0.5) {
        for (var k = 0u; k < count; k = k + 1u) {
            if (locals[k].white0.w < 0.5) { continue; }
            let w = weights[k] * f32(locals[k].enabled) * locals[k].tone.y;
            if (w <= 0.0) { continue; }
            wm0 = wm0 + w * (locals[k].white0.xyz - p.w0.xyz);
            wm1 = wm1 + w * (locals[k].white1.xyz - p.w1.xyz);
            wm2 = wm2 + w * (locals[k].white2.xyz - p.w2.xyz);
            whited = true;
        }
    }
    // #endif
    var c = vec3<f32>(dot(wm0, td), dot(wm1, td), dot(wm2, td)) * exp2(look.exposure);
    // The masks' mixers, each band's sliders summed by the weights:
    // here, where the pass reads them, and only when a mask has one.
    // #if MASKS
    if (p.bw.z > 0.5) {
        for (var k = 0u; k < count; k = k + 1u) {
            if (locals[k].mixer < 0.5) { continue; }
            let w = weights[k] * f32(locals[k].enabled) * locals[k].tone.y;
            if (w <= 0.0) { continue; }
            look.mixer = true;
            look.hue0 = look.hue0 + w * locals[k].mix_hue0;
            look.hue1 = look.hue1 + w * locals[k].mix_hue1;
            look.sat0 = look.sat0 + w * locals[k].mix_sat0;
            look.sat1 = look.sat1 + w * locals[k].mix_sat1;
            look.lum0 = look.lum0 + w * locals[k].mix_lum0;
            look.lum1 = look.lum1 + w * locals[k].mix_lum1;
        }
    }
    // #endif
    // The pass only where it would change something, as
    // `oklab_pass_acts` in `finish.rs`: not for the switches alone.
    // #if OKLAB
    let shifts = any(look.hue0 != none) || any(look.hue1 != none)
        || any(look.sat0 != none) || any(look.sat1 != none);
    let lum_moved = any(look.lum0 != none) || any(look.lum1 != none);
    let mixer_acts = look.mixer && (shifts || lum_moved);
"#,
        r#"    // The white balance here, rows: the preview's (the develop's own
    // white until a new one lands), and each local's own blended in
    // over it by its weight, as `white_at` in `finish.rs` blends them
    // over the develop's. A local's says what the light is wherever
    // the global's is, so it is blended against the preview's, not
    // against nothing.
    var wm0 = p.w0.xyz;
    var wm1 = p.w1.xyz;
    var wm2 = p.w2.xyz;
    var whited = false;
    // The masks' Detail amounts here, summed by their weights, as
    // `detail::amounts` sums them.
    var detail_k = vec4<f32>(0.0);
    var detail_s = 0.0;
    // The output sharpen's amounts here, as `Plan::amounts_at` makes
    // them: the masks' takes scale the picture's, their additions sum
    // on top, each into its term (the local's `tone.w`).
    var osharp_scale = 1.0;
    var osharp_add = array<f32, 4>(0.0, 0.0, 0.0, 0.0);
    // The masks' grain Amounts here, summed by their weights, as
    // `finish::grain_share` sums them.
    var grain_k = 0.0;
    // #if MASKS
    for (var k = 0u; k < count; k = k + 1u) {
        let l = locals[k];
        let m = mask_at(l, uv, sample);
        weights[k] = m;
        let w = m * f32(l.enabled) * l.tone.y;
        if (w <= 0.0) { continue; }
        if (any(l.detail != vec4<f32>(0.0))) {
            detail_k = detail_k + w * l.detail;
        }
        detail_s = detail_s + w * l.sharpen;
        if (l.tint.z != 0.0) {
            grain_k = grain_k + w * l.tint.z;
        }
        let osharp_share = w * l.tone.z;
        if (osharp_share < 0.0) {
            osharp_scale = osharp_scale * max(1.0 + osharp_share, 0.0);
        } else {
            let term = clamp(i32(l.tone.w + 0.5), 0, 3);
            osharp_add[term] = osharp_add[term] + osharp_share;
        }
        if (l.white0.w > 0.5) {
            wm0 = wm0 + w * (l.white0.xyz - p.w0.xyz);
            wm1 = wm1 + w * (l.white1.xyz - p.w1.xyz);
            wm2 = wm2 + w * (l.white2.xyz - p.w2.xyz);
            whited = true;
        }
        look.exposure = look.exposure + w * l.exposure;
        look.contrast = look.contrast + w * (l.contrast - 1.0);
        look.highlights = look.highlights + w * l.highlights;
        look.midtones = look.midtones + w * l.tone.x;
        look.shadows = look.shadows + w * l.shadows;
        look.whites = look.whites + w * l.whites;
        look.blacks = look.blacks + w * l.blacks;
        if (l.mixer > 0.5) {
            look.mixer = true;
            for (var b = 0u; b < 8u; b = b + 1u) {
                look.hue[b] = look.hue[b] + w * band_value(l.mix_hue0, l.mix_hue1, b);
                look.sat[b] = look.sat[b] + w * band_value(l.mix_sat0, l.mix_sat1, b);
                look.lum[b] = look.lum[b] + w * band_value(l.mix_lum0, l.mix_lum1, b);
            }
        }
        if (l.color > 0.5) {
            look.color = true;
            look.saturation = look.saturation + w * l.saturation;
            look.vibrance = look.vibrance + w * l.vibrance;
        }
        look.tint = look.tint + w * l.tint.xy;
        if (l.shaded > 0.5) { look.shaded = true; }
    }
    // #endif
    // The summed contrast held at `MIN_CONTRAST`, as `finish_pixel_with`
    // holds it: two stacked flattenings cannot flatten past it, and
    // `pow` of zero to a power of zero or under is undefined here.
    look.contrast = max(look.contrast, MIN_CONTRAST);
    // The masks' Detail on the developed picture, before any white,
    // as `finish_pixel_with` puts it on, from the planes read where
    // the source was.
    // Through the threshold as `detail::soft`: nothing under
    // `NEGLIGIBLE`, a ramp to twice it, then the amount as it is.
    let ka = abs(detail_k);
    let ramp = sign(detail_k) * 2.0 * (ka - vec4<f32>(DETAIL_NEGLIGIBLE));
    detail_k = select(detail_k, ramp, ka < vec4<f32>(2.0 * DETAIL_NEGLIGIBLE));
    detail_k = select(detail_k, vec4<f32>(0.0), ka < vec4<f32>(DETAIL_NEGLIGIBLE));
    let detailed = any(detail_k != vec4<f32>(0.0));
    let sa = abs(detail_s);
    detail_s = select(detail_s, sign(detail_s) * 2.0 * (sa - DETAIL_NEGLIGIBLE), sa < 2.0 * DETAIL_NEGLIGIBLE);
    detail_s = clamp(select(detail_s, 0.0, sa < DETAIL_NEGLIGIBLE), -1.0, 1.0);
    var td = t;
    // The sharpen's delta first, the develop's last op undone or done
    // again, as `detail::apply` puts it on.
    // #if MASKS
    if (p.detail_clip.w < 0.0) {
        detail_s = max(detail_s, 0.0);
    }
    let pedestal = abs(p.detail_clip.w);
    if (detail_s != 0.0 && pedestal > 0.0 && all(textureDimensions(sharpen_plane) == textureDimensions(src))) {
        var d: f32;
        if (minified && leveled && p.range_sample.y > 0.5) {
            d = levels_mean(sharpen_plane, sharpen_levels, pos.xy).r;
        } else if (minified) {
            d = footprint_mean(sharpen_plane, pos.xy, taps).r;
        } else if (p.cubic.x < 0.5) {
            d = planes_at(sharpen_plane, tex_at).r;
        } else {
            d = sample_cubic(sharpen_plane, tex_at).r;
        }
        if (d != 0.0) {
            td = (td + pedestal) * exp2(detail_s * d) - pedestal;
        }
    }
    if (detailed && p.detail.w > 0.5 && all(textureDimensions(detail_planes) == textureDimensions(src))) {
        var bands: vec4<f32>;
        if (minified) {
            bands = footprint_mean(detail_planes, pos.xy, taps);
        } else if (p.cubic.x < 0.5) {
            bands = planes_at(detail_planes, tex_at);
        } else {
            bands = sample_cubic(detail_planes, tex_at);
        }
        td = detail_at(td, bands, detail_k);
    }
    // #endif
    var c = vec3<f32>(dot(wm0, td), dot(wm1, td), dot(wm2, td)) * exp2(look.exposure);
    // The pass only where it would change something, as
    // `oklab_pass_acts` in `finish.rs`: not for the switches alone.
    // #if OKLAB
    var lum_moved = false;
    var shifts = false;
    for (var b = 0u; b < 8u; b = b + 1u) {
        if (look.hue[b] != 0.0 || look.sat[b] != 0.0) {
            shifts = true;
        }
        if (look.lum[b] != 0.0) {
            lum_moved = true;
        }
    }
    let mixer_acts = look.mixer && (shifts || lum_moved);
"#,
    ),
    (
        r#"        // Each band's value read from an array, as it was when the look
        // held arrays: two lanes picked out of the vectors came out a
        // rounding apart from that on Metal, a level in a few dozen
        // bytes of a view.
        var hue_by = bands(look.hue0, look.hue1);
        var sat_by = bands(look.sat0, look.sat1);
        var lum_by = bands(look.lum0, look.lum1);
        shift = trust * mix(hue_by[below], hue_by[above], t);
        sat = trust * mix(sat_by[below], sat_by[above], t);
        lum = trust * mix(lum_by[below], lum_by[above], t);
"#,
        r#"        shift = trust * mix(look.hue[below], look.hue[above], t);
        sat = trust * mix(look.sat[below], look.sat[above], t);
        lum = trust * mix(look.lum[below], look.lum[above], t);
"#,
    ),
    (
        r#"    var bw_by = bands(look.bw_w0, look.bw_w1);
    var total = 0.0;
    var part = 0.0;
    for (var k = 0u; k < 8u; k = k + 1u) {
        var next = BAND_CENTERS[0] + 360.0;
        if (k + 1u < 8u) {
            next = BAND_CENTERS[k + 1u];
        }
        let span = next - BAND_CENTERS[k];
        let a = bw_by[k];
        let b = bw_by[(k + 1u) % 8u];
"#,
        r#"    var total = 0.0;
    var part = 0.0;
    for (var k = 0u; k < 8u; k = k + 1u) {
        var next = BAND_CENTERS[0] + 360.0;
        if (k + 1u < 8u) {
            next = BAND_CENTERS[k + 1u];
        }
        let span = next - BAND_CENTERS[k];
        let a = look.bw_w[k];
        let b = look.bw_w[(k + 1u) % 8u];
"#,
    ),
];

/// The shader with every part as it was. A part no longer found in
/// the shader as it is has been edited without this file: a panic,
/// rather than a measurement of the shader against itself.
pub(super) fn shader() -> String {
    let mut wgsl = include_str!("../viewport.wgsl").to_string();
    for (now, was) in PARTS {
        assert_eq!(wgsl.matches(now).count(), 1, "a part moved: {now}");
        wgsl = wgsl.replacen(now, was, 1);
    }
    wgsl
}
