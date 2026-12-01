@group(0) @binding(0) var page: texture_2d<f32>;
@group(0) @binding(1) var overlays: texture_2d<f32>;
@group(0) @binding(2) var<uniform> offset: vec4<i32>;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(2.0*x-1.0, 2.0*y-1.0, 0.0, 1.0);
}

@fragment fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(pos.xy);
    let front = textureLoad(overlays, pixel, 0);
    return front + (1.0-front.a)*textureLoad(page, pixel + offset.xy, 0);
}
