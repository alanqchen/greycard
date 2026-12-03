// The local contrast's box mean made for one radius, its loops
// written out: `box_rows` and `box_cols` of `local_contrast.wgsl`,
// which take the radius from the uniform and loop over the window.
// The translation to a device's language guards every turn of a loop,
// since it cannot know one ends, and a guarded loop is not unrolled;
// the window's sum was most of a box pass's time. Here a thread's
// loads and its window's additions are a statement each
// (`local_contrast::box_source` writes them at the marks), each
// addition pinned so the sum stays in the loop's order.
//
// The window is summed whole, past the picture's edge too: what is
// outside is a zero in the workgroup's memory, and a zero added
// changes nothing in a sum that starts from zero and so is never a
// negative zero. The divisor is still what is inside.

// `local_contrast.wgsl`'s uniform, of which a box pass reads the first
// three and the last.
struct Params {
    size: vec2<u32>,
    radius: u32,
    square: u32,
    // What lies between, unread here, and last the dispatch's first
    // row of workgroups.
    epsilon: f32,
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

/*@constants@*/

var<workgroup> line: array<f32, ROW_REACH>;
var<workgroup> column: array<f32, COL_CELLS>;

// A value as it is, through a step no compiler can see across: its
// bits and a zero that only the uniform tells (a plane is never 2^31
// across). A sum written out is free to be reassociated where the
// compiler takes that freedom (Metal's fast math); with this after
// each addition it is added in the order written.
fn pinned(v: f32) -> f32 {
    return bitcast<f32>(bitcast<u32>(v) ^ (p.size.x >> 31u));
}

fn source(x: i32, y: i32) -> f32 {
    var v = textureLoad(src, vec2<i32>(x, y), 0).r;
    if p.square != 0u {
        v = v * v;
    }
    return v;
}

// The `i`th sample of a row tile's reach into the workgroup's memory.
fn load_line(i: u32, x0: i32, y: i32, w: i32) {
    let x = x0 - RADIUS + i32(i);
    var v = 0.0;
    if x >= 0 && x < w {
        v = source(x, y);
    }
    line[i] = v;
}

@compute @workgroup_size(256, 1, 1)
fn box_rows(@builtin(workgroup_id) id: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>) {
    let wid = vec3<u32>(id.x, id.y + p.row0, id.z);
    let w = i32(p.size.x);
    let y = i32(wid.y);
    let x0 = i32(wid.x * ROW_TILE);
    let t = lid.x;
/*@row loads@*/
    workgroupBarrier();
    let x = x0 + i32(t);
    if x >= w {
        return;
    }
    var sum = pinned(0.0);
/*@row sum@*/
    let count = min(x + RADIUS, w - 1) - max(x - RADIUS, 0) + 1;
    textureStore(dst, vec2<i32>(x, y), vec4<f32>(sum / f32(count), 0.0, 0.0, 0.0));
}

// The `i`th cell of a column tile's reach into the workgroup's memory.
fn load_column(i: u32, x0: i32, y0: i32, w: i32, h: i32) {
    let x = x0 + i32(i % COL_W);
    let y = y0 - RADIUS + i32(i / COL_W);
    var v = 0.0;
    if x < w && y >= 0 && y < h {
        v = source(x, y);
    }
    column[i] = v;
}

@compute @workgroup_size(COL_W, COL_H, 1)
fn box_cols(@builtin(workgroup_id) id: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>) {
    let wid = vec3<u32>(id.x, id.y + p.row0, id.z);
    let w = i32(p.size.x);
    let h = i32(p.size.y);
    let x0 = i32(wid.x * COL_W);
    let y0 = i32(wid.y * COL_H);
    let t = lid.y * COL_W + lid.x;
/*@column loads@*/
    workgroupBarrier();
    let x = x0 + i32(lid.x);
    let y = y0 + i32(lid.y);
    if x >= w || y >= h {
        return;
    }
    var sum = pinned(0.0);
/*@column sum@*/
    // As the reference scales its columns: by the reciprocal.
    let count = min(y + RADIUS, h - 1) - max(y - RADIUS, 0) + 1;
    let scale = 1.0 / f32(count);
    textureStore(dst, vec2<i32>(x, y), vec4<f32>(sum * scale, 0.0, 0.0, 0.0));
}
