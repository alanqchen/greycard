// VNG4 on the GPU: `greycard_core::develop::vng4`, RawTherapee's VNG4
// (Ingo Weyrich, after dcraw's VNG by Dave Coffin and Chang, Cheung
// and Pau; GPL-3.0-or-later). The gradient terms of each phase come
// from the reference's own table, in its order; see `demosaic.rs` for
// where the two can differ.
//
// Planes: `plane_c` the VNG green; `rgb` the result, or the detail
// result it is blended into.

const VNG_BORDER: i32 = 3;

fn fc4(x: i32, y: i32) -> u32 {
    return params.fc4[phase(x, y)];
}

// A value as it is, through a step no compiler can see across: its
// bits and a zero that only the uniform tells (a band is never 2^31
// across). A sum of several terms written out in one expression is
// free to be reassociated where the compiler takes that freedom
// (Metal's fast math), and a gradient a bit apart chooses another
// direction where two tie; with this after each addition the sum is
// the reference's, term by term.
fn pinned(v: f32) -> f32 {
    return bitcast<f32>(bitcast<u32>(v) ^ (params.size.x >> 31u));
}

fn vng_pair(a: f32, b: f32) -> f32 {
    return pinned(pinned(2.0 * a + 2.0 * b) / 4.0);
}

fn vng_quad(a: f32, b: f32, c: f32, d: f32) -> f32 {
    return pinned(pinned(pinned(pinned(a + b) + c) + d) / 4.0);
}

// The VNG green at an interior site, from the 25 samples around it
// alone.
//
// The gradients: the reference's terms are the same at every phase of
// a Bayer mosaic (a term is kept where its two samples are one color,
// which is where they are an even step apart), so they are written out
// here by `demosaic.rs` from the reference's own table, each
// direction's sum in the reference's order, in place of a loop over
// the table.
//
// The color differences: the reference reads two planes of
// interpolated green at the eight neighbors (`Mosaic::plane`: the
// sample where the neighbor is that green, else the mean of that green
// around it, cardinal neighbors weighted 2). Which samples those are
// depends only on whether the site is green, so they are taken here
// from the same 25, with the reference's sums in its order.
fn vng_green_at(x: i32, y: i32) -> f32 {
    // `s{i}{j}`: the sample `i - 2` across and `j - 2` down.
    let s00 = s(x - 2, y - 2);
    let s10 = s(x - 1, y - 2);
    let s20 = s(x, y - 2);
    let s30 = s(x + 1, y - 2);
    let s40 = s(x + 2, y - 2);
    let s01 = s(x - 2, y - 1);
    let s11 = s(x - 1, y - 1);
    let s21 = s(x, y - 1);
    let s31 = s(x + 1, y - 1);
    let s41 = s(x + 2, y - 1);
    let s02 = s(x - 2, y);
    let s12 = s(x - 1, y);
    let s22 = s(x, y);
    let s32 = s(x + 1, y);
    let s42 = s(x + 2, y);
    let s03 = s(x - 2, y + 1);
    let s13 = s(x - 1, y + 1);
    let s23 = s(x, y + 1);
    let s33 = s(x + 1, y + 1);
    let s43 = s(x + 2, y + 1);
    let s04 = s(x - 2, y + 2);
    let s14 = s(x - 1, y + 2);
    let s24 = s(x, y + 2);
    let s34 = s(x + 1, y + 2);
    let s44 = s(x + 2, y + 2);
//#vng_gradients
    // The least and the greatest, a direction at a time: a loop over
    // the eight is one the device's compiler will not write out.
    let lo = min(min(min(g0, g1), min(g2, g3)), min(min(g4, g5), min(g6, g7)));
    let hi = max(max(max(g0, g1), max(g2, g3)), max(max(g4, g5), max(g6, g7)));
    let thold = lo + hi * 0.5;
    let own = s22;
    let green = (fc4(x, y) & 1u) == 1u;
    // What each direction adds where its gradient is under the
    // threshold, in `CHOOD`'s order: the site's own color two steps on
    // and the green the reference reads at the neighbor, which at a
    // green site is the other green and at a red or blue one the sum
    // of the two.
    var acc = vec3<f32>(0.0);
    if green {
        acc = vng_add(acc, g0 <= thold, own, s00, s11);
        acc = vng_add(acc, g1 <= thold, own, s20, vng_pair(s11, s31));
        acc = vng_add(acc, g2 <= thold, own, s40, s31);
        acc = vng_add(acc, g3 <= thold, own, s42, vng_pair(s31, s33));
        acc = vng_add(acc, g4 <= thold, own, s44, s33);
        acc = vng_add(acc, g5 <= thold, own, s24, vng_pair(s13, s33));
        acc = vng_add(acc, g6 <= thold, own, s04, s13);
        acc = vng_add(acc, g7 <= thold, own, s02, vng_pair(s11, s13));
        acc.x *= 0.5;
    } else {
        acc = vng_add(acc, g0 <= thold, own, s00, pinned(vng_pair(s10, s12) + vng_pair(s01, s21)));
        acc = vng_add(acc, g1 <= thold, own, s20, pinned(s21 + vng_quad(s10, s30, s12, s32)));
        acc = vng_add(acc, g2 <= thold, own, s40, pinned(vng_pair(s30, s32) + vng_pair(s21, s41)));
        acc = vng_add(acc, g3 <= thold, own, s42, pinned(s32 + vng_quad(s21, s41, s23, s43)));
        acc = vng_add(acc, g4 <= thold, own, s44, pinned(vng_pair(s32, s34) + vng_pair(s23, s43)));
        acc = vng_add(acc, g5 <= thold, own, s24, pinned(s23 + vng_quad(s12, s32, s14, s34)));
        acc = vng_add(acc, g6 <= thold, own, s04, pinned(vng_pair(s12, s14) + vng_pair(s03, s23)));
        acc = vng_add(acc, g7 <= thold, own, s02, pinned(s12 + vng_quad(s01, s21, s03, s23)));
    }
    return max(own + (acc.y - acc.x) / (2.0 * acc.z), 0.0);
}

// A direction's share of the sums where it is kept: the site's color
// (`own` and the sample two steps on) into x, the green at the neighbor
// into y, and one more direction into z.
fn vng_add(acc: vec3<f32>, keep: bool, own: f32, two: f32, near: f32) -> vec3<f32> {
    if !keep {
        return acc;
    }
    return vec3<f32>(pinned(acc.x + pinned(own + two)), pinned(acc.y + near), acc.z + 1.0);
}

// The green at every site, into `plane_c`: the gradients' where they
// fit, bilinear on the border.
@compute @workgroup_size(16, 16)
fn vng_green(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let x = i32(id.x);
    let y = i32(id.y);
    var g: f32;
    if interior(x, y, 2) {
        g = vng_green_at(x, y);
    } else {
        g = bilinear(x, y, 1u);
    }
    plane_c[at(x, y)] = g;
}

fn vng_raw_less_green(x: i32, y: i32) -> f32 {
    return s(x, y) - plane_c[at(x, y)];
}

// The VNG4 result at a site: color differences against the VNG green,
// bilinear on the border.
fn vng_rgb_at(x: i32, y: i32) -> vec3<f32> {
    if !interior(x, y, VNG_BORDER) {
        return bilinear_rgb(x, y);
    }
    var row_color = 0u;
    if fc4(0, y) == 2u || fc4(1, y) == 2u {
        row_color = 2u;
    }
    let other_color = 2u - row_color;
    let g = plane_c[at(x, y)];
    var own: f32;
    var other: f32;
    if (fc4(x, y) & 1u) == 0u {
        var rb = 0.0;
        rb += vng_raw_less_green(x - 1, y - 1);
        rb += vng_raw_less_green(x + 1, y - 1);
        rb += vng_raw_less_green(x - 1, y + 1);
        rb += vng_raw_less_green(x + 1, y + 1);
        own = s(x, y);
        other = max(g + rb * 0.25, 0.0);
    } else {
        let h = g
            + (s(x - 1, y) - plane_c[at(x - 1, y)] + s(x + 1, y) - plane_c[at(x + 1, y)])
            * 0.5;
        let v = g
            + (s(x, y - 1) - plane_c[at(x, y - 1)] + s(x, y + 1) - plane_c[at(x, y + 1)])
            * 0.5;
        own = max(h, 0.0);
        other = max(v, 0.0);
    }
    var px = vec3<f32>(0.0);
    px[row_color] = min(own, params.ceiling);
    px[1] = min(g, params.ceiling);
    px[other_color] = min(other, params.ceiling);
    return px;
}

// The VNG4 result into `rgb`, or, for the dual, blended into the
// detail result there by the mask in `plane_b`: `b * (detail - vng)
// + vng`, the reference's `intp`.
@compute @workgroup_size(16, 16)
fn vng_rgb(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let x = i32(id.x);
    let y = i32(id.y);
    let i = at(x, y);
    let vng = vng_rgb_at(x, y);
    if params.mode == 2u {
        let b = plane_b[i];
        put_rgb(i, b * (get_rgb(i) - vng) + vng);
    } else {
        put_rgb(i, vng);
    }
}
