struct Layer {
    color: vec4f,      // rgb, kind
    matter: vec4f,     // roughness, metal, height, opacity
    effects: vec4f,    // vary, grain, rim, seed
    channels: vec4f,
    pattern: vec4f,    // kind, tiles, amount, relief
    second: vec4f,     // rgb, seed
    extra: array<vec4f, 3>,   // for roughness, metal, height: kind + seed * 32, tiles, low, high
    picture: vec4f,    // tiles, level, is there, relief
    more: vec4f,       // blend, first, lowest, highest
    flags: vec4f,      // -, world size of a pixel, -, -
    // A decal: where it lies and how deep it goes; to the right and up, with half its sides; how often, and which way it goes on.
    decal: vec4f,
    right: vec4f,
    up: vec4f,
    times: vec4f,
}
struct MaskOne { values: vec4f, kind: f32, seed: f32, mode: f32, invert: f32, part: f32, pattern: f32, level: f32, tiles: f32, z: vec4f,
    // A shape: where it lies and how deep it goes; to the right and up, with half its sides; soft, round, corners, a pixel.
    at: vec4f, right: vec4f, up: vec4f, shape: vec4f }

/// How far outside a shape a place on it is. Less than nothing is inside.
fn outside(kind: u32, q: vec2f, half: vec2f) -> f32 {
    let least = min(half.x, half.y);
    if (kind == 13u) {
        let r = m.shape.y * least;
        let d = abs(q) - half + r;
        return length(max(d, vec2f(0.))) + min(max(d.x, d.y), 0.) - r;
    }
    let one = q / half;
    if (kind == 14u) {
        let far = length(one);
        return far * (far - 1.) / max(length(one / half), 1e-9);
    }
    // One side of the polygon after the other is turned to the same place.
    let turn = 3.14159265 / m.shape.z;
    let a = atan2(one.x, one.y);
    let own = a - (floor(a / (2. * turn)) + .5) * 2. * turn;
    let p = length(one) * vec2f(cos(own), sin(own));
    let r = m.shape.y * cos(turn);
    let d = p.x - cos(turn);
    let side = tan(turn) * (cos(turn) - r);
    let past = max(abs(p.y) - side, 0.);
    return select(d, length(vec2f(max(d + r, 0.), past)) - r, d + r > 0.) * least;
}
fn shape(kind: u32, P: vec3f, N: vec3f) -> f32 {
    let d = P - m.at.xyz;
    let half = max(vec2f(m.right.w, m.up.w), vec2f(1e-6));
    let q = vec2f(dot(d, m.right.xyz), dot(d, m.up.xyz));
    // Gradients go through the whole model.
    if (kind == 16u) { return clamp(q.y / half.y * .5 + .5, 0., 1.); }
    let out = cross(m.right.xyz, m.up.xyz);
    let deep = dot(d, out);
    if (kind == 17u) { return clamp(1. - length(vec3f(q / half, deep / min(half.x, half.y))), 0., 1.); }
    if (abs(deep) > m.at.w) { return 0.; }
    let soft = max(m.shape.x * min(half.x, half.y), m.shape.w * .7);
    return (1. - smoothstep(-soft, soft, outside(kind, q, half))) * smoothstep(.05, .2, dot(N, out));
}

@group(0) @binding(0) var<uniform> u: Layer;
@group(0) @binding(1) var normals: texture_2d<f32>;
@group(0) @binding(2) var light: texture_2d<f32>;
@group(0) @binding(3) var places: texture_2d<f32>;
@group(0) @binding(4) var c0: texture_2d<f32>;
@group(0) @binding(5) var c1: texture_2d<f32>;
@group(0) @binding(6) var c2: texture_2d<f32>;
@group(0) @binding(7) var a0: texture_2d<f32>;
@group(0) @binding(8) var a1: texture_2d<f32>;
@group(0) @binding(9) var a2: texture_2d<f32>;
@group(0) @binding(10) var mask_in: texture_2d<f32>;
@group(0) @binding(11) var p0: texture_2d<f32>;
@group(0) @binding(12) var p1: texture_2d<f32>;
@group(0) @binding(13) var p2: texture_2d<f32>;
@group(0) @binding(14) var tiled: sampler;
@group(0) @binding(15) var<uniform> m: MaskOne;

struct Out { @location(0) a: vec4f, @location(1) b: vec4f, @location(2) c: vec4f }

/// A picture laid on from three sides, and what it does to the normal.
struct Laid { v: vec4f, bend: vec3f }
fn sides(N: vec3f) -> vec3f {
    let w = pow(abs(N), vec3f(8.));
    return w / (w.x + w.y + w.z);
}
fn lay(t: texture_2d<f32>, P: vec3f, N: vec3f, tiles: f32, level: f32, is_normal: bool) -> Laid {
    let w = sides(N);
    let q = P * .5 * tiles;
    let f = sign(N);
    // Down in a picture is down on the model, and nothing is mirrored.
    let x = textureSampleLevel(t, tiled, vec2f(q.y * f.x, -q.z), level);
    let y = textureSampleLevel(t, tiled, vec2f(-q.x * f.y, -q.z), level);
    let z = textureSampleLevel(t, tiled, vec2f(q.x, -q.y * f.z), level);
    if (!is_normal) { return Laid(x * w.x + y * w.y + z * w.z, vec3f(0.)); }
    let a = x.xy * 2. - 1.;
    let b = y.xy * 2. - 1.;
    let c = z.xy * 2. - 1.;
    let bend = vec3f(0., a.x * f.x, a.y) * w.x + vec3f(-b.x * f.y, 0., b.y) * w.y + vec3f(c.x, c.y * f.z, 0.) * w.z;
    return Laid(vec4f(0.), bend);
}

/// A picture that lies on one place.
struct Stuck { c: vec4f, matter: vec4f, bend: vec3f, has_bend: f32 }
fn stick(P: vec3f, N: vec3f) -> Stuck {
    let nothing = Stuck(vec4f(0.), vec4f(0.), vec3f(0.), 0.);
    if (u.picture.z < .5) { return nothing; }
    let d = P - u.decal.xyz;
    let on = vec2f(dot(d, u.right.xyz), dot(d, u.up.xyz));
    let out = cross(u.right.xyz, u.up.xyz);
    let front = dot(N, out);
    let half = vec2f(u.right.w, u.up.w);
    let left = half - abs(on);
    if (min(left.x, left.y) < 0. || abs(dot(d, out)) > u.decal.w || front < .1) { return nothing; }
    var uv = (on / half * vec2f(.5, -.5) + .5) * u.times.xy;
    // Where it does not go on, the other side must not shine through at the edge.
    let edge = exp2(ceil(u.picture.y)) * .5 / vec2f(textureDimensions(p0));
    uv = select(clamp(uv, min(edge, vec2f(.5)), max(1. - edge, vec2f(.5))), uv, u.times.zw > vec2f(.5));
    var c = textureSampleLevel(p0, tiled, uv, u.picture.y);
    c.a *= smoothstep(.1, .35, front) * clamp(min(left.x, left.y) / max(u.flags.y, 1e-6), 0., 1.);
    let b = textureSampleLevel(p1, tiled, uv, u.picture.y);
    let e = b.xy * 2. - 1.;
    return Stuck(c, textureSampleLevel(p2, tiled, uv, u.picture.y), u.right.xyz * e.x + u.up.xyz * e.y, b.a);
}

/// What the layer is made of, before its mask. Colours are multiplied with their cover.
@fragment fn content(s: Screen) -> Out {
    let p = vec2i(s.at.xy);
    let kind = u32(u.color.w);
    if (kind == 2u) {
        return Out(vec4f(textureLoad(c0, p, 0).rgb, 1.), textureLoad(c1, p, 0), vec4f(.5, .5, .5, 0.));
    }
    let place = textureLoad(places, p, 0);
    if (place.w < .5) { return Out(vec4f(0.), vec4f(0.), vec4f(.5, .5, .5, 0.)); }
    let P = place.xyz;
    let N = normalize(textureLoad(normals, p, 0).xyz);
    var c = u.color.rgb;
    var cover = 1.;
    var rough = u.matter.x;
    var metal = u.matter.y;
    var high = u.matter.z;
    // The height of a picture is in its normals already. It is kept beside, so that it does not count twice.
    var known = 0.;
    var bend = vec3f(0.);
    var has_bend = 1.;
    if (kind == 1u) {
        let own = textureLoad(a0, p, 0);
        cover = own.a;
        c = own.rgb / max(own.a, .001);
    }
    if (u.decal.w > 0.) {
        let s = stick(P, N);
        if (s.c.a <= 0.) { return Out(vec4f(0.), vec4f(0.), vec4f(.5, .5, .5, 0.)); }
        c *= s.c.rgb;
        cover = s.c.a;
        rough = clamp(s.matter.x + (rough - .5), 0., 1.);
        metal = max(s.matter.y, metal);
        let raised = (s.matter.z - .5) * u.picture.w;
        high += raised;
        known = raised * s.has_bend;
        bend = s.bend;
        has_bend = s.has_bend;
    } else if (u.picture.z > .5) {
        // Tinted by the colour of the layer: white leaves the picture alone.
        c = lay(p0, P, N, u.picture.x, u.picture.y, false).v.rgb * c;
        let r = lay(p2, P, N, u.picture.x, u.picture.y, false).v;
        rough = clamp(r.x + (rough - .5), 0., 1.);
        metal = max(r.y, metal);
        known = (r.z - .5) * u.picture.w;
        high += known;
        bend = lay(p1, P, N, u.picture.x, u.picture.y, true).bend;
    }
    let pk = u32(u.pattern.x);
    if (pk > 0u) {
        let t = pattern(pk, P, N, u.pattern.y, u.second.w);
        c = mix(c, u.second.rgb, t.x * u.pattern.z);
        high += t.y * u.pattern.w;
    }
    var ways = array<f32, 3>(rough, metal, high);
    for (var i = 0; i < 3; i++) {
        let e = u.extra[i];
        if (e.x < .5) { continue; }
        let t = pattern(u32(e.x) % 32u, P, N, e.y, floor(e.x / 32.));
        ways[i] = mix(e.z, e.w, t.x);
    }
    rough = ways[0]; metal = ways[1]; high = ways[2];
    let seed = u.effects.w;
    let v = fbm(P * 3.1 + seed * 2.3) - .5;
    let v2 = fbm(P * 21. + seed) - .5;
    let vary = u.effects.x;
    let grain = u.effects.y;
    c = clamp(c * (1. + v * vary * 1.6 + v2 * vary * .6) + v * vary * .08, vec3f(0.), vec3f(1.));
    rough = clamp(rough + v2 * grain * 1.2 + v * grain * .6, 0., 1.);
    high += v2 * grain * .35;
    return Out(vec4f(c * cover, cover), vec4f(rough, metal, high, known), vec4f(bend * .5 + .5, has_bend));
}

/// One more thing on the mask: what the maps tell, or a mask that is ready in a0.
@fragment fn mask_one(s: Screen) -> @location(0) vec4f {
    let p = vec2i(s.at.xy);
    let place = textureLoad(places, p, 0);
    if (place.w < .5) { return vec4f(0.); }
    let N = normalize(textureLoad(normals, p, 0).xyz);
    let l = textureLoad(light, p, 0);
    let kind = u32(m.kind);
    var g = 1.;
    if (kind == 100u) {
        g = textureLoad(a0, p, 0).r;
    } else if (kind >= 13u && kind <= 17u) {
        g = shape(kind, place.xyz, N);
    } else if (kind == 9u) {
        g = step(abs(place.w - 1. - m.part), .5);
    } else if (kind == 10u || kind == 11u) {
        if (kind == 10u) { g = pattern(u32(m.pattern), place.xyz, N, m.tiles, m.seed).x; }
        else { g = lay(p0, place.xyz + m.seed * .173, N, m.tiles, m.level, false).v.r; }
        g += (fbm(place.xyz * 9. + m.seed) - .5) * m.values.w * .5;
        let t = 1. - m.values.x;
        let so = mix(.5, .02, m.values.y);
        g = smoothstep(t - so, t + so, g);
    } else {
        g = wear(kind, m.values, m.seed, place.xyz, N, l.r, l.g * 2. - 1., m.z.xy);
    }
    if (m.invert > .5) { g = 1. - g; }
    let old = textureLoad(mask_in, p, 0).r;
    switch (u32(m.mode)) {
        case 1u: { return vec4f(clamp(old + g, 0., 1.)); }
        case 2u: { return vec4f(old * (1. - g)); }
        case 3u: { return vec4f(max(old, g)); }
        // Painted: it carries its own cover.
        case 4u: { return vec4f(old * (1. - textureLoad(a0, p, 0).a) + g); }
        // How much is covered by either of them.
        case 5u: { return vec4f(1. - (1. - old) * (1. - g)); }
        default: { return vec4f(old * g); }
    }
}
/// One mask over another, with the first turned around or not.
@fragment fn mask_paint(s: Screen) -> @location(0) vec4f {
    let p = vec2i(s.at.xy);
    var g = textureLoad(mask_in, p, 0).r;
    if (m.values.x > .5) { g = 1. - g; }
    let over = textureLoad(a0, p, 0);
    // y: how much less all of it is. z: how much a content covers, which is not in its red.
    return vec4f(g * select(over.r, over.a, m.values.z > .5) * (1. - m.values.y));
}

fn blend(k: u32, b: vec3f, s: vec3f) -> vec3f {
    switch (k) {
        case 1u: { return b * s; }
        case 2u: { return 1. - (1. - b) * (1. - s); }
        case 3u: { return mix(2. * b * s, 1. - 2. * (1. - b) * (1. - s), step(vec3f(.5), b)); }
        case 4u: { return min(b + s, vec3f(1.)); }
        case 5u: { return min(b, s); }
        case 6u: { return max(b, s); }
        default: { return s; }
    }
}
@fragment fn put(s: Screen) -> Out {
    let p = vec2i(s.at.xy);
    if (u.more.y > .5) { return Out(vec4f(.62, .62, .64, 1.), vec4f(.55, 0., 0., 0.), vec4f(.5, .5, .5, 1.)); }
    var o = Out(textureLoad(c0, p, 0), textureLoad(c1, p, 0), textureLoad(c2, p, 0));
    let own = textureLoad(a0, p, 0);
    let b = textureLoad(a1, p, 0);
    let n = textureLoad(a2, p, 0);
    let g = textureLoad(mask_in, p, 0).r * own.a;
    let a = g * u.matter.w;
    let c = own.rgb / max(own.a, .001);
    let is_adjust = u.color.w > 1.5;
    if (u.channels.x > .5) { o.a = vec4f(mix(o.a.rgb, blend(u32(u.more.x), o.a.rgb, c), a), 1.); }
    if (u.channels.y > .5) { o.b.x = mix(o.b.x, b.x, a); }
    if (u.channels.z > .5) { o.b.y = mix(o.b.y, b.y, a); }
    if (u.channels.w > .5) {
        if (is_adjust) { o.b.z = mix(o.b.z, b.z, a); o.b.w = mix(o.b.w, b.w, a); } else { o.b.z += b.z * a; o.b.w += b.w * a; }
        o.c = vec4f(mix(o.c.rgb, n.rgb, a * n.a), 1.);
    }
    if (!is_adjust) { o.b.z += u.effects.z * smoothstep(0., .9, g) * u.matter.w; }
    return o;
}

/// A whole group on what was there before it.
@fragment fn together(s: Screen) -> Out {
    let p = vec2i(s.at.xy);
    let a = textureLoad(mask_in, p, 0).r * u.matter.w;
    return Out(
        mix(textureLoad(c0, p, 0), textureLoad(a0, p, 0), a),
        mix(textureLoad(c1, p, 0), textureLoad(a1, p, 0), a),
        mix(textureLoad(c2, p, 0), textureLoad(a2, p, 0), a),
    );
}

/// The height that no normal tells of yet, in the size of the model.
fn own_height(p: vec2i) -> f32 {
    let b = textureLoad(c1, p, 0);
    return (b.z - b.w) * .02;
}
struct Built { @location(0) light: vec4f, @location(1) normal: vec4f }
/// The shade, the edges and the normal of the model, with what the layers below have built up on it.
@fragment fn built(s: Screen) -> Built {
    let p = vec2i(s.at.xy);
    let place = textureLoad(places, p, 0);
    let l = textureLoad(light, p, 0);
    let normal = textureLoad(normals, p, 0);
    if (place.w < .5) { return Built(l, normal); }
    let N = normalize(normal.xyz);
    let size = vec2i(textureDimensions(places)) - 1;
    let h = textureLoad(c1, p, 0).z * .02;
    var edge = 0.;
    var tilt = vec3f(0.);
    // Small things and larger ones: a scratch, a screw, a plate.
    for (var ring = 0; ring < 3; ring++) {
        let far = max(.004 * pow(2.2, f32(ring)), u.flags.y * 1.5);
        var sum = 0.;
        var turn = 0.;
        var slope = vec3f(0.);
        var count = 0.;
        for (var i = 0; i < 8; i++) {
            let a = (f32(i) + .5 * f32(ring)) * .78539816;
            let q = clamp(p + vec2i(round(vec2f(cos(a), sin(a)) * far / u.flags.y)), vec2i(0), size);
            let there = textureLoad(places, q, 0);
            let way = there.xyz - place.xyz;
            let long = length(way);
            // Another island of the map can lie right beside it.
            if (there.w != place.w || long > far * 3. || long < 1e-6) { continue; }
            let b = textureLoad(c1, q, 0);
            let step = b.z * .02 - h;
            sum += step / long;
            slope += way / long * step / long;
            // What only its normal tells of. Where it opens outwards there is an edge.
            let bend = textureLoad(c2, q, 0).rgb * 2. - 1.;
            turn += select(0., dot(bend, way / long), abs(b.w) < 1e-4 && dot(bend, bend) > 4e-3);
            count += 1.;
        }
        if (count < 3.) { continue; }
        let now = (turn * .8 - sum * 2.5) / count;
        if (abs(now) > abs(edge)) { edge = now; }
        if (ring == 0) { tilt = slope * 2. / count; }
    }
    // The grain of a paint is no edge.
    edge = sign(edge) * max(abs(edge) - .06, 0.) * 1.1;
    let own = textureLoad(c2, p, 0).rgb * 2. - 1.;
    let bent = N + (own - N * dot(own, N)) - (tilt - N * dot(tilt, N));
    let curve = clamp(l.g * 2. - 1. + edge, -1., 1.);
    let shade = l.r * (1. - clamp(-edge, 0., .85));
    return Built(vec4f(shade, curve * .5 + .5, l.ba), vec4f(normalize(bent), normal.w));
}

/// The finished maps: colour; roughness, metal, shade, height; the normal in the world of the model.
@fragment fn finish(s: Screen) -> Out {
    let p = vec2i(s.at.xy);
    let c = textureLoad(c0, p, 0);
    let b = textureLoad(c1, p, 0);
    let place = textureLoad(places, p, 0);
    var N = normalize(textureLoad(normals, p, 0).xyz);
    if (place.w > .5) {
        let size = vec2i(textureDimensions(places)) - 1;
        let e = vec2i(1, 0);
        let r = clamp(p + e.xy, vec2i(0), size); let l = clamp(p - e.xy, vec2i(0), size);
        let d = clamp(p + e.yx, vec2i(0), size); let t = clamp(p - e.yx, vec2i(0), size);
        let pr = textureLoad(places, r, 0); let pl = textureLoad(places, l, 0);
        let pd = textureLoad(places, d, 0); let pt = textureLoad(places, t, 0);
        let U = pr.xyz - pl.xyz;
        let V = pd.xyz - pt.xyz;
        let far = u.flags.y * 8.;
        let same = all(vec4f(pr.w, pl.w, pd.w, pt.w) == vec4f(place.w));
        if (same && length(U) < far && length(V) < far) {
            let hu = own_height(r) - own_height(l);
            let hv = own_height(d) - own_height(t);
            let x = cross(V, N);
            let y = cross(N, U);
            let det = dot(U, x);
            if (abs(det) > 1e-14) { N = normalize(abs(det) * N - sign(det) * (hu * x + hv * y)); }
        }
        let bend = textureLoad(c2, p, 0).rgb * 2. - 1.;
        N = normalize(N + (bend - N * dot(bend, N)));
    }
    return Out(vec4f(c.rgb, 1.), vec4f(clamp(b.x, .02, 1.), b.y, textureLoad(light, p, 0).r, clamp(b.z * .5 + .5, 0., 1.)), vec4f(N * .5 + .5, 1.));
}
