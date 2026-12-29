struct Area {
    clip: mat4x4f,
    eye: vec4f,
    // how it is laid on the others, what kind it is, how many numbers the list has, how far to look
    how: vec4f,
}
@group(0) @binding(0) var<uniform> u: Area;
@group(0) @binding(3) var<storage, read> list: array<u32>;
@group(0) @binding(4) var normals: texture_2d<f32>;
@group(0) @binding(5) var places: texture_2d<f32>;
@group(0) @binding(6) var before: texture_2d<f32>;
@group(0) @binding(7) var given: texture_2d<f32>;

fn point(i: u32) -> vec2f { return vec2f(bitcast<f32>(list[i * 2u]), bitcast<f32>(list[i * 2u + 1u])); }
/// Whether the line goes around it an odd number of times.
fn is_around(p: vec2f) -> bool {
    let n = u32(u.how.z) / 2u;
    var inside = false;
    for (var i = 0u; i < n; i++) {
        let a = point(i);
        let b = point((i + 1u) % n);
        if ((a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x) { inside = !inside; }
    }
    return inside;
}
/// `high`: how far the model is from the quads there.
fn is_in(P: vec3f, N: vec3f, high: f32, part: u32) -> bool {
    let far = abs(high) + u.how.w;
    if (u32(u.how.y) == 1u) {
        let h = trace(P + N * far, -N, far * 2., part, true);
        return h.tri != NO && (list[h.tri >> 5u] >> (h.tri & 31u) & 1u) == 1u;
    }
    if (u32(u.how.y) == 2u) { return trace(P + N * far, -N, far * 2., NO, true).tri != NO; }
    let q = u.clip * vec4f(P, 1.);
    if (q.w <= 0. || !is_around(q.xy / q.w)) { return false; }
    // Only what he saw.
    var E = u.eye.xyz - P * u.eye.w;
    let long = select(8., length(E), u.eye.w > .5);
    E = normalize(E);
    return dot(E, N) > 0. && trace(P + N * far + E * .002, E, long, NO, false).tri == NO;
}
@fragment fn area(s: Screen) -> @location(0) vec4f {
    let p = vec2i(s.at.xy);
    let old = textureLoad(before, p, 0).r;
    let how = u32(u.how.x);
    if (how == 2u) { return vec4f(1. - old); }
    let place = textureLoad(places, p, 0);
    var g = 0.;
    let kind = u32(u.how.y);
    if (kind == 0u) { g = 1.; }
    else if (kind == 4u) { g = textureLoad(given, min(p, vec2i(textureDimensions(given)) - 1), 0).r; }
    else if (place.w > .5) {
        let n = textureLoad(normals, p, 0);
        let N = normalize(n.xyz);
        // Four places in the pixel, so that the edge is even.
        let size = vec2i(textureDimensions(places)) - 1;
        let r = textureLoad(places, min(p + vec2i(1, 0), size), 0);
        let d = textureLoad(places, min(p + vec2i(0, 1), size), 0);
        let near = .05;
        let U = select(vec3f(0.), r.xyz - place.xyz, r.w == place.w && distance(r.xyz, place.xyz) < near);
        let V = select(vec3f(0.), d.xyz - place.xyz, d.w == place.w && distance(d.xyz, place.xyz) < near);
        for (var i = 0; i < 4; i++) {
            let o = vec2f(f32(i & 1), f32(i >> 1)) * .5 - .25;
            if (is_in(place.xyz + U * o.x + V * o.y, N, n.w, u32(place.w) - 1u)) { g += .25; }
        }
    }
    return vec4f(select(max(old, g), old * (1. - g), how == 1u));
}
