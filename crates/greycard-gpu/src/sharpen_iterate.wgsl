// One Richardson–Lucy iteration of the capture sharpening in one pass,
// made for one width of kernel. Not a shader as it stands:
// `sharpen.rs` puts `HALF` (the kernel's taps each side) and `PATCH`
// (the side of the square of a padded tile a workgroup works) before
// this text, writes out its `@each` and `@taps` lines, and puts the
// kernel's two sums, written out tap by tap, after it
// (`iterate_source`).
//
// A workgroup reads the estimate `2 * HALF` around its patch and makes
// the ratio `HALF` around it in its own memory, where
// `sharpen_tiles.wgsl` had a pass and a plane for the ratio; the next
// estimate goes to a second plane, and the two change places each
// iteration. The picture is that file's: the sums are its `blurred`'s
// in its order, and a read past the padded tile's edge is the edge's,
// of the estimate and of the ratio alike.

struct Params {
    size: vec2<u32>,
    tile: u32,
    border: u32,
    full: u32,
    cols: u32,
    rows: u32,
    c0: u32,
    b0: u32,
    iterations: u32,
    stop_early: u32,
    half: u32,
    taps: u32,
    threshold: f32,
    clip_level: f32,
    pedestal: f32,
    origin: vec2<u32>,
    skip: u32,
    tsize: u32,
    count: vec2<u32>,
    offset: u32,
    floor_pedestal: f32,
    level_scale: f32,
    kernel: array<vec4<f32>, 7>,
}

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var lum: texture_2d<f32>;
// The estimate, and where the next is written: the two are bound the
// other way round for the iteration after.
@group(0) @binding(2) var estimate: texture_2d<f32>;
@group(0) @binding(3) var next: texture_storage_2d<r32float, write>;
// Per block of the atlas, whether its iterations are over, which this
// pass leaves alone; then, per block again, a mark on those the
// iteration before may have taken under their floor (see
// `make_ratio`).
@group(0) @binding(4) var<storage, read_write> blocks: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> left: array<atomic<u32>>;

// The estimate's square around a patch, the ratio's, and where each
// stage sits in a workgroup's memory: the estimate, then its rows
// blurred (and later the ratio's), then the ratio.
const TAPS: u32 = 2u * HALF + 1u;
const SA: u32 = PATCH + 4u * HALF;
const SB: u32 = PATCH + 2u * HALF;
const ROWS_AT: u32 = SA * SA;
const RATIO_AT: u32 = ROWS_AT + SA * SB;

var<workgroup> mem: array<f32, 4000>;
// Whether the tile has blocks still going.
var<workgroup> wg_flag: u32;
// Whether any estimate of the patch may be under its floor.
var<workgroup> wg_under: atomic<u32>;

// How far over the most its floor can be an estimate has to be for its
// block to go unlooked at: the floor's own rounding is a few parts in
// ten million, and a blend's over one no more.
const FLOOR_ROOM: f32 = 1.001;

// A value as it is, through a step no compiler can see across (see
// `vng4.wgsl`): after each addition of a sum written out, so that the
// sum is taken term by term in the order written.
fn pinned(v: f32, zero: u32) -> f32 {
    return bitcast<f32>(bitcast<u32>(v) ^ zero);
}

// What a workgroup's threads share of where they are: the tile's
// origin on the picture less its border, its origin in the atlas, and
// the patch's origin on the padded tile.
struct Place {
    tile: u32,
    source: vec2<i32>,
    atlas: vec2<i32>,
    corner: vec2<i32>,
    // What the stages read of the uniform, read once.
    full: i32,
    most: vec2<i32>,
    border: u32,
    side: u32,
    pedestal: f32,
    floor_pedestal: f32,
    zero: u32,
    k: array<f32, TAPS>,
}

fn on_tile(at: vec2<i32>, w: Place) -> vec2<i32> {
    return clamp(at, vec2<i32>(0), vec2<i32>(w.full - 1));
}

// The estimate around the patch.
fn load_estimate(i: u32, w: Place) {
    let at = on_tile(w.corner - i32(2u * HALF) + vec2<i32>(i32(i % SA), i32(i / SA)), w);
    mem[i] = textureLoad(estimate, w.atlas + at, 0).r;
}

// The estimate blurred along its rows.
fn blur_estimate(i: u32, w: Place) {
    mem[ROWS_AT + i] = taps_along((i / SB) * SA + i % SB, w);
}

// The ratio; past the tile's edge, the edge's, made the same way.
fn make_ratio(i: u32, w: Place) -> u32 {
    let at = on_tile(w.corner - i32(HALF) + vec2<i32>(i32(i % SB), i32(i / SB)), w);
    let rc = vec2<u32>(at - (w.corner - i32(HALF)));
    // Read ahead of the rest and tested without a branch: either
    // costs a third of the pass again on Metal.
    let e = mem[(rc.y + HALF) * SA + rc.x + HALF];
    let bl = taps_down(ROWS_AT + rc.y * SB + rc.x, SB, w);
    let original = textureLoad(lum, clamp(w.source + at, vec2<i32>(0), w.most), 0).r;
    mem[RATIO_AT + i] = original / max(bl, 1.0e-6);
    // The early stop, for the iteration before this one: its floor is
    // half the luminance and most of the pedestal, times a blend of
    // one at most. An estimate over that with room to spare is over
    // its floor whatever its blend, so only a block with one under it
    // is marked for `check_marked` to look at, which decides as
    // `check` does. The estimate it reads is the one read here, which
    // this pass leaves as it is.
    let inner = vec2<u32>(at) - w.border;
    let over = e >= ((original - w.pedestal) * 0.5 + w.floor_pedestal) * FLOOR_ROOM;
    return u32(inner.x < w.side) & u32(inner.y < w.side) & u32(!over);
}

// One of the blocks this patch lies on marked: the block under its
// first pixel inside the tile's border, or under its last, each way as
// `corner` says. A patch is no wider than a block, so it lies on two
// each way at most, and four threads mark them all.
fn mark_block(corner: vec2<u32>, w: Place) {
    let lo = vec2<u32>(max(w.corner, vec2<i32>(i32(w.border)))) - w.border;
    let hi = vec2<u32>(min(w.corner + i32(PATCH), vec2<i32>(i32(w.border + w.side)))) - w.border - 1u;
    let at = select(lo, hi, corner == vec2<u32>(1u)) / 32u;
    let side = w.side / 32u;
    atomicStore(&blocks[arrayLength(&blocks) / 2u + w.tile * side * side + at.y * side + at.x], 1u);
}

// The ratio blurred along its rows, over the estimate's.
fn blur_ratio(i: u32, w: Place) {
    mem[ROWS_AT + i] = taps_along(RATIO_AT + (i / PATCH) * SB + i % PATCH, w);
}

// The next estimate.
fn multiply(i: u32, w: Place) {
    let rc = vec2<u32>(i % PATCH, i / PATCH);
    let at = w.corner + vec2<i32>(rc);
    if at.x < w.full && at.y < w.full {
        let bl = taps_down(ROWS_AT + i, PATCH, w);
        let e = mem[(rc.y + 2u * HALF) * SA + rc.x + 2u * HALF] * bl;
        textureStore(next, w.atlas + at, vec4<f32>(e, 0.0, 0.0, 0.0));
    }
}

// A thread takes every 256th of each stage's values from its own
// index, each `@each` line below written out by `iterate_source` once
// for every round that takes: a loop there costs its guard too.
@compute @workgroup_size(16, 16, 1)
fn iterate(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) li: u32) {
    let t = wid.z;
    if li == 0u {
        wg_flag = atomicLoad(&left[t]);
        atomicStore(&wg_under, 0u);
    }
    if workgroupUniformLoad(&wg_flag) == 0u {
        return;
    }
    let tc = t % p.cols;
    let tr = t / p.cols;
    var w: Place;
    w.tile = t;
    w.source = vec2<i32>(i32((p.c0 + tc) * p.tile), i32((p.b0 + tr) * p.tile)) - vec2<i32>(i32(p.border));
    w.atlas = vec2<i32>(i32(tc * p.full), i32(tr * p.full));
    w.corner = vec2<i32>(wid.xy * PATCH);
    w.full = i32(p.full);
    w.most = vec2<i32>(p.size) - 1;
    w.border = p.border;
    w.side = p.tile;
    w.pedestal = p.pedestal;
    w.floor_pedestal = p.floor_pedestal;
    w.zero = p.size.x >> 31u;
    @taps
    @each(SA * SA) load_estimate(i, w);
    workgroupBarrier();
    @each(SA * SB) blur_estimate(i, w);
    workgroupBarrier();
    var under = 0u;
    @each(SB * SB) under |= make_ratio(i, w);
    if under != 0u {
        atomicStore(&wg_under, 1u);
    }
    workgroupBarrier();
    // A patch wholly in the border lies on no block.
    let inside = all(w.corner < vec2<i32>(i32(w.border + w.side))) && all(w.corner + i32(PATCH) > vec2<i32>(i32(w.border)));
    if li < 4u && inside && atomicLoad(&wg_under) != 0u {
        mark_block(vec2<u32>(li % 2u, li / 2u), w);
    }
    @each(SB * PATCH) blur_ratio(i, w);
    workgroupBarrier();
    @each(PATCH * PATCH) multiply(i, w);
}
