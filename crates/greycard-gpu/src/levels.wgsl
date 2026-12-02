// A level of a picture's reduced levels: each texel the mean of the
// two by two of the level above it, rounded to the half float the
// target holds (`half.wgsl`). `levels::halve` is its reference.

@group(0) @binding(0) var above: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let last = vec2<i32>(textureDimensions(above)) - 1;
    let a = vec2<i32>(pos.xy) * 2;
    let b = min(a + 1, last);
    let sum = textureLoad(above, a, 0)
        + textureLoad(above, vec2<i32>(b.x, a.y), 0)
        + textureLoad(above, vec2<i32>(a.x, b.y), 0)
        + textureLoad(above, b, 0);
    return halves_nearest(sum * 0.25);
}
