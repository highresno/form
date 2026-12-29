// Evening out, and filling the space around the islands.
struct Step { jump: f32, reach: f32, x: f32, y: f32 }
@group(0) @binding(0) var<uniform> u: Step;
@group(0) @binding(1) var ta: texture_2d<f32>;
@group(0) @binding(2) var tb: texture_2d<f32>;
@group(0) @binding(3) var tc: texture_2d<f32>;
@group(0) @binding(4) var seeds: texture_2d<u32>;

/// ta: light, tb: normal, tc: place.
@fragment fn even(s: Screen) -> @location(0) vec4f {
    let p = vec2i(s.at.xy);
    let size = vec2i(textureDimensions(ta));
    let own = textureLoad(tc, p, 0);
    if (own.w < .5) { return vec4f(0.); }
    let n = textureLoad(tb, p, 0).xyz;
    var sum = textureLoad(ta, p, 0) * 1e-3;
    var all = 1e-3;
    for (var y = -2; y < 2; y++) { for (var x = -2; x < 2; x++) {
        let q = p + vec2i(x, y);
        if (any(q < vec2i(0)) || any(q >= size)) { continue; }
        let there = textureLoad(tc, q, 0);
        let w = step(.5, there.w) * smoothstep(.75, .95, dot(n, textureLoad(tb, q, 0).xyz)) * step(distance(there.xyz, own.xyz), u.reach);
        sum += textureLoad(ta, q, 0) * w;
        all += w;
    } }
    return sum / all;
}

/// Zero: nothing here yet. Else the pixel it comes from, plus one.
@fragment fn seed(s: Screen) -> @location(0) vec2u {
    let p = vec2i(s.at.xy);
    return select(vec2u(0u), vec2u(p) + 1u, textureLoad(tc, p, 0).w > .5);
}
@fragment fn jump(s: Screen) -> @location(0) vec2u {
    let p = vec2i(s.at.xy);
    let size = vec2i(textureDimensions(seeds));
    var best = textureLoad(seeds, p, 0).xy;
    var near = select(1e9, distance(vec2f(best) - 1., vec2f(p)), best.x > 0u);
    for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) {
        let q = p + vec2i(x, y) * i32(u.jump);
        if (any(q < vec2i(0)) || any(q >= size)) { continue; }
        let there = textureLoad(seeds, q, 0).xy;
        let d = distance(vec2f(there) - 1., vec2f(p));
        if (there.x > 0u && d < near) { near = d; best = there; }
    } }
    return select(best, vec2u(0u), near > u.reach);
}
struct Three { @location(0) a: vec4f, @location(1) b: vec4f, @location(2) c: vec4f }
@fragment fn fill(s: Screen) -> Three {
    let from_ = textureLoad(seeds, vec2i(s.at.xy), 0).xy;
    if (from_.x == 0u) { return Three(vec4f(0., 0., 1., 0.), vec4f(1., .5, 1., 0.), vec4f(0.)); }
    let q = vec2i(from_) - 1;
    return Three(textureLoad(ta, q, 0), textureLoad(tb, q, 0), textureLoad(tc, q, 0));
}
@fragment fn fill_one(s: Screen) -> @location(0) vec4f {
    let from_ = textureLoad(seeds, vec2i(s.at.xy), 0).xy;
    if (from_.x == 0u) { return vec4f(.5, .5, 1., 1.); }
    return textureLoad(ta, vec2i(from_) - 1, 0);
}
