// Shade, edges and thickness from files, in place of what was baked.
struct Given { shade: f32, edges: f32, thick: f32, x: f32 }
@group(0) @binding(0) var<uniform> u: Given;
@group(0) @binding(1) var baked: texture_2d<f32>;
@group(0) @binding(2) var shade: texture_2d<f32>;
@group(0) @binding(3) var edges: texture_2d<f32>;
@group(0) @binding(4) var thick: texture_2d<f32>;
@group(0) @binding(5) var smooth_: sampler;

/// Each number of `u` is the level of the picture to read. Below zero: there is none.
@fragment fn given_light(s: Screen) -> @location(0) vec4f {
    let old = textureLoad(baked, vec2i(s.at.xy), 0);
    return vec4f(
        select(old.r, textureSampleLevel(shade, smooth_, s.uv, max(u.shade, 0.)).r, u.shade >= 0.),
        select(old.g, textureSampleLevel(edges, smooth_, s.uv, max(u.edges, 0.)).r, u.edges >= 0.),
        select(old.b, textureSampleLevel(thick, smooth_, s.uv, max(u.thick, 0.)).r, u.thick >= 0.),
        old.a,
    );
}
