// The dehaze's block sums made for one reduction factor, the block's
// additions written out: `block_sums` of `dehaze.wgsl`, which loops
// over a block's rows and columns. The translation to a device's
// language guards every turn of a loop, and a guarded loop is not
// unrolled; at a factor of eight the 64 turns were most of the pass.
// Here each pixel of the block is a statement
// (`dehaze::sums_source` writes them at the mark), its addition
// pinned so the sum stays the reference's, along each row of the
// block and the rows in order.
//
// A block cut short by the picture's edge adds zeros for what is
// outside, which changes nothing in a sum that starts from zero and
// so is never a negative zero.

// `dehaze.wgsl`'s uniform.
struct Params {
    size: vec2<u32>,
    grid: vec2<u32>,
    factor: u32,
    strength: f32,
    min_transmission: f32,
    row0: u32,
    airlight: vec4<f32>,
    luma: vec4<f32>,
}

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var pic: texture_2d_array<f32>;
@group(0) @binding(2) var<storage, read_write> sums: array<f32>;

/*@factor@*/

// A value as it is, through a step no compiler can see across: its
// bits and a zero that only the uniform tells (a picture is never
// 2^31 across). A sum written out is free to be reassociated where
// the compiler takes that freedom (Metal's fast math); with this
// after each addition it is added in the order written.
fn pinned(v: vec3<f32>) -> vec3<f32> {
    return bitcast<vec3<f32>>(bitcast<vec3<u32>>(v) ^ vec3<u32>(p.size.x >> 31u));
}

// The picture at a position, zero outside it.
fn taken(x: u32, y: u32) -> vec3<f32> {
    if x >= p.size.x || y >= p.size.y {
        return vec3<f32>(0.0);
    }
    let at = vec2<i32>(i32(x), i32(y));
    return vec3<f32>(
        textureLoad(pic, at, 0, 0).x,
        textureLoad(pic, at, 1, 0).x,
        textureLoad(pic, at, 2, 0).x,
    );
}

@compute @workgroup_size(16, 16, 1)
fn block_sums(@builtin(global_invocation_id) id: vec3<u32>) {
    let gid = vec3<u32>(id.x, id.y + p.row0 * 16u, id.z);
    if gid.x >= p.grid.x || gid.y >= p.grid.y {
        return;
    }
    let x0 = gid.x * FACTOR;
    let y0 = gid.y * FACTOR;
    var s = pinned(vec3<f32>(0.0));
/*@sums@*/
    let i = (gid.y * p.grid.x + gid.x) * 3u;
    sums[i] = s.x;
    sums[i + 1u] = s.y;
    sums[i + 2u] = s.z;
}
