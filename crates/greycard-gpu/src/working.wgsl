// The move into the working space on the device: the matrix of
// `greycard_core::develop::apply_matrix` on a band of interleaved
// camera RGB, each pixel stored where `greycard_core::develop::orient`
// puts it, into a picture's three planes.

struct Params {
    // The matrix's columns: what a unit of camera red, green, and blue
    // each add to the working space's three.
    red: vec4<f32>,
    green: vec4<f32>,
    blue: vec4<f32>,
    // The camera frame's size, before the orientation.
    size: vec2<u32>,
    // The frame row of the dispatch's first row, and how many rows.
    first: u32,
    rows: u32,
    // Rows of the buffer before the first.
    skip: u32,
    // The orientation, in the order of the EXIF tag: 0 is as it is.
    orientation: u32,
}

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> camera: array<f32>;
@group(0) @binding(2) var working: texture_storage_2d_array<r32float, write>;

// Where the camera frame's pixel `s` sits in the oriented picture: the
// inverse of the reference's map from an output pixel to its source.
fn oriented(s: vec2<u32>) -> vec2<u32> {
    let w = p.size.x;
    let h = p.size.y;
    switch p.orientation {
        case 1u { return vec2(w - 1u - s.x, s.y); }
        case 2u { return vec2(w - 1u - s.x, h - 1u - s.y); }
        case 3u { return vec2(s.x, h - 1u - s.y); }
        case 4u { return vec2(s.y, s.x); }
        case 5u { return vec2(h - 1u - s.y, s.x); }
        case 6u { return vec2(h - 1u - s.y, w - 1u - s.x); }
        case 7u { return vec2(s.y, w - 1u - s.x); }
        default { return s; }
    }
}

@compute @workgroup_size(16, 16)
fn into_working(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.rows {
        return;
    }
    let at = ((p.skip + id.y) * p.size.x + id.x) * 3u;
    let r = camera[at];
    let g = camera[at + 1u];
    let b = camera[at + 2u];
    let v = p.red.xyz * r + p.green.xyz * g + p.blue.xyz * b;
    let to = vec2<i32>(oriented(vec2(id.x, p.first + id.y)));
    textureStore(working, to, 0, vec4(v.x, 0.0, 0.0, 1.0));
    textureStore(working, to, 1, vec4(v.y, 0.0, 0.0, 1.0));
    textureStore(working, to, 2, vec4(v.z, 0.0, 0.0, 1.0));
}
