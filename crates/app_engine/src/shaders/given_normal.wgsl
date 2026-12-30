// A normal map from a file, turned into the world of the model.
struct Given { flip: f32, level: f32, x: f32, y: f32 }
@group(0) @binding(0) var<uniform> u: Given;
@group(0) @binding(1) var baked: texture_2d<f32>;
@group(0) @binding(2) var picture: texture_2d<f32>;
@group(0) @binding(3) var smooth_: sampler;

struct U { @builtin(position) at: vec4f, @location(0) N: vec3f, @location(1) T: vec4f }
@vertex fn unfold(@location(0) P: vec3f, @location(1) N: vec3f, @location(2) C: vec3f, @location(3) uv: vec2f,
    @location(4) T: vec4f, @location(5) id: u32) -> U {
    return U(vec4f(uv.x * 2. - 1., 1. - uv.y * 2., 0., 1.), N, T);
}
@fragment fn given_normal(v: U) -> @location(0) vec4f {
    let old = textureLoad(baked, vec2i(v.at.xy), 0);
    let uv = v.at.xy / vec2f(textureDimensions(baked));
    var t = textureSampleLevel(picture, smooth_, uv, u.level).xyz * 2. - 1.;
    if (u.flip > .5) { t.y = -t.y; }
    // Some maps leave out how far it points out.
    if (dot(t.xy, t.xy) < 1. && t.z < -.5) { t.z = sqrt(1. - dot(t.xy, t.xy)); }
    // As `to_tangent` in view.wgsl takes it apart: not made even first.
    let B = v.T.w * cross(v.N, v.T.xyz);
    let n = v.T.xyz * t.x + B * t.y + v.N * t.z;
    return vec4f(select(old.xyz, normalize(n), dot(n, n) > 1e-8), old.w);
}
