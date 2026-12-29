struct Brush { radius: f32, hardness: f32, grain: f32, seed: f32, side: vec4f, flip: vec4f, first: f32, count: f32, tip: f32, level: f32 }
struct Put { color: vec3f, flow: f32, erase: f32, fill: f32, y: f32, z: f32 }
@group(0) @binding(0) var<uniform> u: Brush;
@group(0) @binding(1) var<storage, read> points: array<vec4f>;
@group(0) @binding(2) var normals: texture_2d<f32>;
@group(0) @binding(3) var places: texture_2d<f32>;
@group(0) @binding(4) var tip: texture_2d<f32>;
@group(0) @binding(5) var edge: sampler;

/// How much of the stamps lies here. Each is two points: place and size, then what is up in the picture and its turn.
fn stamps(P: vec3f, N: vec3f) -> f32 {
    var a = 0.;
    for (var i = 0u; i + 1u < u32(u.count); i += 2u) {
        let c = points[i];
        let d = (P - c.xyz) / c.w;
        if (dot(d, d) > 2.1 || abs(dot(d, N)) > .4) { continue; }
        var up = points[i + 1u].xyz;
        if (abs(dot(up, N)) > .95) { up = vec3f(0., 1., 0.); }
        up = normalize(up - N * dot(up, N));
        let right = cross(up, N);
        let turn = points[i + 1u].w;
        let y = up * cos(turn) + right * sin(turn);
        let x = right * cos(turn) - up * sin(turn);
        let q = vec2f(dot(d, x), -dot(d, y));
        if (any(abs(q) > vec2f(1.))) { continue; }
        a = max(a, textureSampleLevel(tip, edge, q * .5 + .5, u.level).r);
    }
    return a;
}

fn line(P: vec3f) -> f32 {
    let first = u32(u.first);
    var d = distance(P, points[first].xyz) / max(abs(points[first].w), .02);
    let count = u32(u.count);
    for (var i = first; i + 1u < first + count; i++) {
        let a = points[i];
        // Below zero: the brush was lifted before that point.
        let next = points[i + 1u];
        if (next.w < 0.) { d = min(d, distance(P, next.xyz) / max(-next.w, .02)); continue; }
        let b = vec4f(next.xyz, next.w) - vec4f(a.xyz, abs(a.w));
        let t = clamp(dot(P - a.xyz, b.xyz) / max(dot(b.xyz, b.xyz), 1e-12), 0., 1.);
        let c = vec4f(a.xyz, abs(a.w)) + b * t;
        d = min(d, distance(P, c.xyz) / max(c.w, .02));
    }
    return 1. - smoothstep(u.radius * u.hardness * .98, u.radius, d);
}

/// How much of a stroke lies here. The strongest wins, so a stroke never piles up on itself.
@fragment fn cover(s: Screen) -> @location(0) vec4f {
    let p = vec2i(s.at.xy);
    let place = textureLoad(places, p, 0);
    if (place.w < .5) { discard; }
    let P = place.xyz * u.flip.xyz;
    let N = normalize(textureLoad(normals, p, 0).xyz) * u.flip.xyz;
    var a = 0.;
    if (u.tip > .5) { a = stamps(P, N); } else { a = line(P); }
    if (a <= 0.) { discard; }
    if (any(u.side.xyz != vec3f(0.))) { a *= smoothstep(-.25, .15, dot(N, u.side.xyz)); }
    if (u.grain > 0.) {
        let g = fbm(P * 22. + u.seed);
        a *= mix(1., smoothstep(.62 - a * .35, .72, g + a * .18), u.grain);
    }
    return vec4f(a);
}

@group(0) @binding(0) var<uniform> w: Put;
@group(0) @binding(1) var under: texture_2d<f32>;
@group(0) @binding(2) var stroke: texture_2d<f32>;
@group(0) @binding(3) var within: texture_2d<f32>;
/// Laid on what was painted before. Colours carry their own cover.
@fragment fn put(s: Screen) -> @location(0) vec4f {
    let p = vec2i(s.at.xy);
    let b = textureLoad(under, p, 0);
    let cover = select(textureLoad(stroke, p, 0).r, 1., w.fill > .5);
    let area = textureLoad(within, min(p, vec2i(textureDimensions(within)) - 1), 0).r;
    let a = cover * area * w.flow;
    return select(b * (1. - a) + vec4f(w.color * a, a), b * (1. - a), w.erase > .5);
}
