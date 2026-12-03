// The local contrast's small box means in one pass each, made for one
// radius: what `box_rows` then `box_cols` of `local_contrast.wgsl` do
// by way of a scratch plane, and what two such means and
// `coefficients` do for a guided filter's line, here done in a
// workgroup's memory. Texture's radius is at most 8 pixels, and at
// such a radius a patch of the plane with its window's reach around
// it fits there: a workgroup reads it once, sums the rows of the
// patch's columns into a second array, and sums those down the
// columns. No scratch plane is written and read back between the
// two, and no pass is dispatched for it.
//
// The sums are `local_contrast_box.wgsl`'s: a window whole, zeros
// outside the picture, each addition written out and pinned, so each
// is the loop's sum in the loop's order; a row's mean is rounded to a
// float in the workgroup's memory as the scratch plane rounded it.
// `local_contrast::fused_source` writes the statements at the marks: a
// thread's share of each stage, and the windows' sums.

// `local_contrast.wgsl`'s uniform, of which these passes read the
// first four and the last.
struct Params {
    size: vec2<u32>,
    radius: u32,
    square: u32,
    epsilon: f32,
    // What lies between, unread here, and last the dispatch's first
    // row of workgroups.
    k: f32,
    clip_level: f32,
    has_clip: u32,
    grid: vec2<u32>,
    step: u32,
    mode: u32,
    luma: vec4<f32>,
    fade: vec4<f32>,
    floor: f32,
    clip_fade: f32,
    structure_k: f32,
    structure_step: u32,
    knee: f32,
    row0: u32,
}

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var dst2: texture_storage_2d<r32float, write>;

// The radius; each pass's patch (`_PW` by `_PH`), the patch with its
// reach (`_SW` across, `_SRC` cells) and its columns' rows (`_ROWS`
// cells).
/*@constants@*/

var<workgroup> b_src: array<f32, B_SRC>;
var<workgroup> b_rows: array<f32, B_ROWS>;
var<workgroup> m_src: array<f32, M_SRC>;
var<workgroup> m_rows: array<f32, M_ROWS>;
var<workgroup> m_rows_sq: array<f32, M_ROWS>;

// A value as it is, through a step no compiler can see across: its
// bits and a zero that only the uniform tells (a plane is never 2^31
// across). A sum written out is free to be reassociated where the
// compiler takes that freedom (Metal's fast math), and a product
// free to be fused into the addition after it; with this after each
// the sum is the loop's and the product the one a plane held.
fn pinned(v: f32) -> f32 {
    return bitcast<f32>(bitcast<u32>(v) ^ (p.size.x >> 31u));
}

// The plane at a position, zero outside it.
fn taken(x: i32, y: i32) -> f32 {
    if x < 0 || y < 0 || x >= i32(p.size.x) || y >= i32(p.size.y) {
        return 0.0;
    }
    return textureLoad(src, vec2<i32>(x, y), 0).r;
}

// The samples of a window about `c` that are inside a line of `n`;
// one where there are none, a column past the picture's edge that
// nothing reads.
fn inside(c: i32, n: i32) -> f32 {
    return f32(max(min(c + RADIUS, n - 1) - max(c - RADIUS, 0) + 1, 1));
}

// ---- A box mean: `src` to `dst`.

fn box_load(c: u32, x0: i32, y0: i32) {
    b_src[c] = taken(x0 - RADIUS + i32(c % B_SW), y0 - RADIUS + i32(c / B_SW));
}

// The mean along the row at one cell of the patch's columns.
fn box_row(q: u32, x0: i32) {
    let x = q % B_PW;
    let at = (q / B_PW) * B_SW + x;
    var sum = pinned(0.0);
/*@box row sum@*/
    b_rows[q] = sum / inside(x0 + i32(x), i32(p.size.x));
}

// The mean down the column at one pixel of the patch, scaled by the
// reciprocal as the reference scales its columns.
fn box_out(o: u32, x0: i32, y0: i32) {
    let x = x0 + i32(o % B_PW);
    let y = y0 + i32(o / B_PW);
    if x >= i32(p.size.x) || y >= i32(p.size.y) {
        return;
    }
    var sum = pinned(0.0);
/*@box column sum@*/
    let scale = 1.0 / inside(y, i32(p.size.y));
    textureStore(dst, vec2<i32>(x, y), vec4<f32>(sum * scale, 0.0, 0.0, 0.0));
}

@compute @workgroup_size(256, 1, 1)
fn box_mean(@builtin(workgroup_id) id: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>) {
    let wid = vec3<u32>(id.x, id.y + p.row0, id.z);
    let x0 = i32(wid.x * B_PW);
    let y0 = i32(wid.y * B_PH);
    let t = lid.x;
/*@box loads@*/
    workgroupBarrier();
/*@box rows@*/
    workgroupBarrier();
/*@box outs@*/
}

// ---- A guided filter's line in every window: `src` to the intercept
// (`dst`) and the slope (`dst2`), as `coefficients` makes them from
// the box means of the plane and of its square.

fn moments_load(c: u32, x0: i32, y0: i32) {
    m_src[c] = taken(x0 - RADIUS + i32(c % M_SW), y0 - RADIUS + i32(c / M_SW));
}

fn moments_row(q: u32, x0: i32) {
    let x = q % M_PW;
    let at = (q / M_PW) * M_SW + x;
    var sum = pinned(0.0);
    var sum_sq = pinned(0.0);
/*@moments row sums@*/
    let n = inside(x0 + i32(x), i32(p.size.x));
    m_rows[q] = sum / n;
    m_rows_sq[q] = sum_sq / n;
}

fn moments_out(o: u32, x0: i32, y0: i32) {
    let x = x0 + i32(o % M_PW);
    let y = y0 + i32(o / M_PW);
    if x >= i32(p.size.x) || y >= i32(p.size.y) {
        return;
    }
    var sum = pinned(0.0);
    var sum_sq = pinned(0.0);
/*@moments column sums@*/
    let scale = 1.0 / inside(y, i32(p.size.y));
    // The means as the planes held them, then `coefficients`.
    let m = pinned(sum * scale);
    let q = pinned(sum_sq * scale);
    let variance = max(q - m * m, 0.0);
    let slope = variance / (variance + p.epsilon);
    let at = vec2<i32>(x, y);
    textureStore(dst2, at, vec4<f32>(slope, 0.0, 0.0, 0.0));
    textureStore(dst, at, vec4<f32>(m - slope * m, 0.0, 0.0, 0.0));
}

@compute @workgroup_size(256, 1, 1)
fn moments(@builtin(workgroup_id) id: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>) {
    let wid = vec3<u32>(id.x, id.y + p.row0, id.z);
    let x0 = i32(wid.x * M_PW);
    let y0 = i32(wid.y * M_PH);
    let t = lid.x;
/*@moments loads@*/
    workgroupBarrier();
/*@moments rows@*/
    workgroupBarrier();
/*@moments outs@*/
}
