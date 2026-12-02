// VNG4's green as it was first written for the GPU, kept beside the
// kernel that replaced it (`vng_green` in `vng4.wgsl`) so the two can
// be timed and compared in one process: the interpolated greens as a
// pass of their own into `plane_a` and `plane_d`, and the gradients
// summed term by term from the table in `terms`. Run in place of
// `vng_green` under `Context::use_unoptimized_demosaic_kernels`.
// Credits as `vng4.wgsl`.

// Color `c` at a site one in from the edge: the sample where the site
// has it, else the 3x3 mean with cardinal neighbors weighted 2.
fn vng_plane(c: u32, x: i32, y: i32) -> f32 {
    if fc4(x, y) == c {
        return s(x, y);
    }
    var sum = 0.0;
    var weight = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            if (dy == 0 && dx == 0) || fc4(x + dx, y + dy) != c {
                continue;
            }
            let w = f32(1u << (u32(dy == 0) + u32(dx == 0)));
            sum += w * s(x + dx, y + dy);
            weight += w;
        }
    }
    return sum / weight;
}

// The two green planes, where the interior reads them.
@compute @workgroup_size(16, 16)
fn vng_planes_before(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let x = i32(id.x);
    let y = i32(id.y);
    var one = 0.0;
    var three = 0.0;
    if interior(x, y, 1) {
        one = vng_plane(1u, x, y);
        three = vng_plane(3u, x, y);
    }
    plane_a[at(x, y)] = one;
    plane_d[at(x, y)] = three;
}

fn green_plane(c: u32, x: i32, y: i32) -> f32 {
    if c == 1u {
        return plane_a[at(x, y)];
    }
    return plane_d[at(x, y)];
}

const CHOOD = array<vec2<i32>, 8>(
    vec2<i32>(-1, -1),
    vec2<i32>(0, -1),
    vec2<i32>(1, -1),
    vec2<i32>(1, 0),
    vec2<i32>(1, 1),
    vec2<i32>(0, 1),
    vec2<i32>(-1, 1),
    vec2<i32>(-1, 0),
);

// The VNG green at an interior site: the gradients summed term by term
// in the reference's order, the directions under the threshold, and
// the mean color difference over them.
fn vng_green_at_before(x: i32, y: i32) -> f32 {
    var gval = array<f32, 8>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let p = phase(x, y);
    let start = params.term_start[p];
    let count = params.term_count[p];
    for (var k = 0u; k < count; k++) {
        let t = terms[start + k];
        let diff = abs(s(x + t.d1.y, y + t.d1.x) - s(x + t.d2.y, y + t.d2.x)) * t.weight;
        for (var g = 0u; g < 8u; g++) {
            if ((t.grads >> g) & 1u) != 0u {
                gval[g] += diff;
            }
        }
    }
    var lo = gval[0];
    var hi = gval[0];
    for (var g = 1u; g < 8u; g++) {
        lo = min(lo, gval[g]);
        hi = max(hi, gval[g]);
    }
    let thold = lo + hi * 0.5;
    let own = s(x, y);
    let c = fc4(x, y);
    let green = (c & 1u) == 1u;
    var sum0 = 0.0;
    var sum1 = 0.0;
    var num = 0u;
    for (var g = 0u; g < 8u; g++) {
        if gval[g] > thold {
            continue;
        }
        let d = CHOOD[g];
        let nx = x + d.x;
        let ny = y + d.y;
        sum0 += own + s(x + 2 * d.x, y + 2 * d.y);
        if green {
            sum1 += green_plane(c ^ 2u, nx, ny);
        } else {
            sum1 += green_plane(1u, nx, ny) + green_plane(3u, nx, ny);
        }
        num++;
    }
    if green {
        sum0 *= 0.5;
    }
    return max(own + (sum1 - sum0) / f32(2u * num), 0.0);
}

// The green at every site, into `plane_c`: the gradients' where they
// fit, bilinear on the border.
@compute @workgroup_size(16, 16)
fn vng_green_before(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let x = i32(id.x);
    let y = i32(id.y);
    var g: f32;
    if interior(x, y, 2) {
        g = vng_green_at_before(x, y);
    } else {
        g = bilinear(x, y, 1u);
    }
    plane_c[at(x, y)] = g;
}
