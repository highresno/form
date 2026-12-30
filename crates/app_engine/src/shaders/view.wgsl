struct View {
    clip: mat4x4f, eye: vec4f,
    // mode, channel, exposure, turn of the light
    show: vec4f,
    // strength of lines over what is behind, window width, height, pixels per point
    window: vec4f,
    // a part that stands out, an island that stands out, tiles of the checker, how far lines are lifted
    chosen: vec4f,
    // where a mask hides: a colour, and how much of it
    hidden: vec4f,
    // where what he drags will lie: 1 everywhere, 2 on what is chosen, 3 on one part, and which
    aim: vec4f,
    // the colours of quads and of triangles, and how much they cover
    quads: vec4f, triangles: vec4f,
    // how far the quads are lifted from the model under them
    lift: vec4f,
}
struct Tri { a: vec3f, part: u32, b: vec3f, na: u32, c: vec3f, nb: u32, nc: u32, x: u32, y: u32, z: u32 }
struct Line { a: vec3f, width: f32, b: vec3f, color: u32 }
@group(0) @binding(0) var<uniform> u: View;
@group(0) @binding(1) var<storage, read> tris: array<Tri>;
@group(0) @binding(2) var<storage, read> lines: array<Line>;
@group(0) @binding(3) var smooth_: sampler;
@group(0) @binding(4) var around: texture_2d<f32>;
@group(0) @binding(5) var soft: texture_2d<f32>;
@group(0) @binding(6) var t0: texture_2d<f32>;
@group(0) @binding(7) var t1: texture_2d<f32>;
@group(0) @binding(8) var t2: texture_2d<f32>;
@group(0) @binding(9) var bn: texture_2d<f32>;
@group(0) @binding(10) var bl: texture_2d<f32>;
@group(0) @binding(11) var bp: texture_2d<f32>;
@group(0) @binding(12) var solo: texture_2d<f32>;
@group(0) @binding(13) var tangent: texture_2d<f32>;
@group(0) @binding(14) var picked: texture_2d<f32>;

struct V {
    @builtin(position) at: vec4f, @location(0) P: vec3f, @location(1) N: vec3f, @location(2) uv: vec2f,
    @location(3) @interpolate(flat) id: u32, @location(4) T: vec4f, @location(5) @interpolate(flat) corners: u32,
}
@vertex fn mesh(@location(0) P: vec3f, @location(1) N: vec3f, @location(2) C: vec3f, @location(3) uv: vec2f,
    @location(4) T: vec4f, @location(5) id: u32, @location(6) corners: u32) -> V {
    let E = u.eye.xyz - P * u.eye.w;
    let e = E / max(length(E), 1e-6);
    // Not what looks away: a thin plate would let its back through.
    let L = P + e * u.lift.x * smoothstep(0., .15, dot(N, e));
    return V(u.clip * vec4f(L, 1.), P, N, uv, id, T, corners);
}
fn unpack(n: u32) -> vec3f {
    let e = unpack2x16snorm(n);
    var v = vec3f(e, 1. - abs(e.x) - abs(e.y));
    let t = max(-v.z, 0.);
    v.x += select(t, -t, v.x >= 0.);
    v.y += select(t, -t, v.y >= 0.);
    return normalize(v);
}
@vertex fn source(@builtin(vertex_index) i: u32) -> V {
    let t = tris[i / 3u];
    var P = t.a;
    var n = t.na;
    if (i % 3u == 1u) { P = t.b; n = t.nb; }
    if (i % 3u == 2u) { P = t.c; n = t.nc; }
    return V(u.clip * vec4f(P, 1.), P, unpack(n), vec2f(0.), t.part, vec4f(1., 0., 0., 1.), 3u);
}

fn place(d: vec3f) -> vec2f { return vec2f(fract(atan2(d.y, d.x) / 6.2831853 + 1. + u.show.w), acos(clamp(d.z, -1., 1.)) / 3.14159265); }
fn paint_of(i: f32) -> vec3f { return .5 + .5 * cos(6.2831853 * (i * .381966 + vec3f(0., .33, .67))); }
fn film(c0: vec3f) -> vec3f {
    let c = c0 * u.show.z;
    let x = clamp((c * (2.51 * c + .03)) / (c * (2.43 * c + .59) + .14), vec3f(0.), vec3f(1.));
    return pow(x, vec3f(1. / 2.2));
}
fn lit(color: vec3f, rough: f32, metal: f32, shade: f32, N: vec3f, P: vec3f) -> vec3f {
    let E = normalize(u.eye.xyz - P * u.eye.w);
    let nv = clamp(dot(N, E), .02, 1.);
    let r = reflect(-E, N);
    let f0 = mix(vec3f(.04), color, metal);
    let c = vec4f(-1., -.0275, -.572, .022) * rough + vec4f(1., .0425, 1.04, -.04);
    let a = min(c.x * c.x, exp2(-9.28 * nv)) * c.x + c.y;
    let ab = vec2f(-1.04, 1.04) * a + c.zw;
    let spec = f0 * ab.x + ab.y;
    let level = rough * 6.;
    let shine = textureSampleLevel(around, smooth_, place(r), level).rgb;
    let glow = textureSampleLevel(soft, smooth_, place(N), 0.).rgb;
    let shine_shade = clamp(pow(nv + shade, exp2(-16. * rough - 1.)) - 1. + shade, 0., 1.);
    return color * (1. - metal) * (1. - ab.x * .04 - ab.y) * glow * shade + shine * spec * shine_shade;
}
/// Clay, lit from over the shoulder: for looking at the shape alone.
fn clay(color: vec3f, N: vec3f, P: vec3f) -> vec3f {
    let E = normalize(u.eye.xyz - P * u.eye.w);
    let up = normalize(vec3f(0., 0., 1.) - E * E.z + vec3f(1e-4, 0., 0.));
    let right = cross(up, E);
    let k = normalize(E * .72 + up * .55 - right * .42);
    let f = normalize(E * .3 - up * .2 + right * .9);
    let d = max(dot(N, k), 0.) * .78 + max(dot(N, f), 0.) * .2 + .16;
    let h = pow(max(dot(N, normalize(k + E)), 0.), 40.) * .16;
    let rim = pow(1. - max(dot(N, E), 0.), 3.) * .1;
    return color * d + h + rim;
}
fn channel(c: u32, uv: vec2f, at: vec2i) -> vec3f {
    switch (c) {
        case 0u: { return textureSample(t0, smooth_, uv).rgb; }
        case 1u: { return vec3f(textureSample(t1, smooth_, uv).r); }
        case 2u: { return vec3f(textureSample(t1, smooth_, uv).g); }
        case 3u: { return vec3f(textureSample(t1, smooth_, uv).a); }
        case 4u: { return textureSample(tangent, smooth_, uv).rgb; }
        case 11u: { return vec3f(textureLoad(bl, at, 0).r); }
        case 12u: { return vec3f(textureLoad(bl, at, 0).g); }
        case 13u: { return vec3f(textureLoad(bl, at, 0).b); }
        case 14u: { return textureLoad(bp, at, 0).xyz * .5 + .5; }
        case 15u: { return paint_of(textureLoad(bp, at, 0).w - 1.); }
        case 16u: { return textureLoad(bn, at, 0).xyz * .5 + .5; }
        case 20u: { return vec3f(textureLoad(solo, at, 0).r); }
        default: { return vec3f(.5); }
    }
}
fn checker(uv: vec2f, tint: vec3f) -> vec3f {
    let q = uv * u.chosen.z;
    let w = fwidth(q) + 1e-4;
    let f = abs(fract(q) - .5) * 2.;
    let c = i32(floor(q.x)) + i32(floor(q.y));
    let v = select(.62, .82, (c & 1) == 0);
    let line = max(smoothstep(1. - 2.5 * max(w.x, .02), 1., f.x), smoothstep(1. - 2.5 * max(w.y, .02), 1., f.y));
    return tint * v * (1. - line * .25);
}
/// Coloured where the mask hides.
fn red(c: vec3f, at: vec2i) -> vec3f {
    if (u.hidden.a <= 0.) { return c; }
    let hides = 1. - clamp(textureLoad(solo, at, 0).r, 0., 1.);
    return mix(c, u.hidden.rgb, hides * u.hidden.a);
}
/// Coloured where what he drags will lie.
fn aimed(c: vec3f, part: f32, uv: vec2f) -> vec3f {
    let picked_there = textureSampleLevel(picked, smooth_, uv, 0.).r;
    var there = 0.;
    switch (u32(u.aim.x)) {
        case 1u: { there = 1.; }
        case 2u: { there = picked_there; }
        case 3u: { there = select(0., 1., part == u.aim.y); }
        default: {}
    }
    let light = dot(c, vec3f(.3, .59, .11));
    return mix(c, vec3f(.62, .45, 1.) * (.45 + .75 * light), there * .72);
}
@fragment fn shade(v: V, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    var N = normalize(v.N);
    N = select(-N, N, front);
    let mode = u32(u.show.x);
    let part = f32(v.id & 0xffffu);
    let island = f32(v.id >> 16u);
    let size = vec2f(textureDimensions(bp));
    let at = vec2i(clamp(v.uv, vec2f(0.), vec2f(1.)) * size);
    let color = textureSample(t0, smooth_, v.uv);
    let matter = textureSample(t1, smooth_, v.uv);
    let normal = textureSample(t2, smooth_, v.uv);
    let map = channel(u32(u.show.y), v.uv, at);
    let check = checker(v.uv, mix(vec3f(1.), paint_of(island + 1.), .55));
    var c: vec3f;
    switch (mode) {
        case 1u: {
            let n = normalize(normal.xyz * 2. - 1.);
            c = film(lit(pow(color.rgb, vec3f(2.2)), max(matter.r, .045), matter.g, matter.b, select(-n, n, front), v.P));
        }
        case 2u: { c = map; }
        case 3u: { c = clay(check, N, v.P); }
        case 4u: { c = clay(mix(vec3f(.6), paint_of(part), .5), N, v.P); }
        case 5u: {
            let own = select(u.quads, u.triangles, v.corners == 3u);
            c = clay(mix(vec3f(.6, .6, .63), own.rgb, own.a), N, v.P);
        }
        default: { c = clay(vec3f(.6, .6, .63), N, v.P); }
    }
    c = red(c, at);
    let is_chosen = part == u.chosen.x || (island == u.chosen.y && mode == 3u);
    c = mix(c, vec3f(.62, .45, 1.), select(0., .16, is_chosen));
    return vec4f(aimed(c, part, v.uv), 1.);
}

fn lifted(d: vec3f) -> vec3f { return d / max(length(d), 1e-6) * u.chosen.w; }
// A line without length is a dot, and then `end` goes across it the other way.
struct L {
    @builtin(position) at: vec4f, @location(0) color: vec4f, @location(1) side: f32, @location(2) half_: f32,
    @location(3) end: f32, @location(4) @interpolate(flat) is_dot: u32,
}
@vertex fn line(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> L {
    let l = lines[i];
    // Towards the eye, so that the model does not cover the lines that lie on it.
    var a = u.clip * vec4f(l.a + lifted(u.eye.xyz - l.a * u.eye.w), 1.);
    var b = u.clip * vec4f(l.b + lifted(u.eye.xyz - l.b * u.eye.w), 1.);
    // Less than no width: not seen through the model.
    if (l.width < 0. && u.window.x < 1.) { return L(vec4f(2., 2., 2., 1.), vec4f(0.), 0., 1., 0., 0u); }
    let near = 1e-3;
    if (a.w < near && b.w < near) { return L(vec4f(2., 2., 2., 1.), vec4f(0.), 0., 1., 0., 0u); }
    if (a.w < near) { a = mix(a, b, (near - a.w) / (b.w - a.w)); }
    if (b.w < near) { b = mix(b, a, (near - b.w) / (a.w - b.w)); }
    let s = u.window.yz * .5;
    let pa = a.xy / a.w * s;
    let pb = b.xy / b.w * s;
    let d = pb - pa;
    let dir = select(vec2f(1., 0.), d / max(length(d), 1e-6), length(d) > 1e-4);
    let half_ = abs(l.width) * u.window.w * .5 + 1.;
    let end = f32(v == 1u || v == 2u || v == 4u);
    let side = select(-1., 1., v == 2u || v == 4u || v == 5u);
    var c = select(a, b, end > .5);
    let is_dot = all(l.a == l.b);
    let across = end * 2. - 1.;
    let off = (vec2f(-dir.y, dir.x) * side + dir * across * select(.35, 1., is_dot)) * half_;
    c = vec4f(c.xy + off / s * c.w, c.z, c.w);
    return L(c, unpack4x8unorm(l.color), side, half_, across, u32(is_dot));
}
@fragment fn stroke(l: L) -> @location(0) vec4f {
    if (l.is_dot == 1u) {
        let far = (1. - length(vec2f(l.side, l.end))) * l.half_;
        let a = clamp(far, 0., 1.) * l.color.a * u.window.x;
        // A dark edge around it, so that it is seen on any colour.
        let inside = clamp(far - min(1.25 * u.window.w, (l.half_ - 1.) * .3), 0., 1.);
        return vec4f(l.color.rgb * inside * a, a);
    }
    let a = clamp((1. - abs(l.side)) * l.half_, 0., 1.) * l.color.a * u.window.x;
    return vec4f(l.color.rgb * a, a);
}

struct Filled { @builtin(position) at: vec4f, @location(0) color: vec4f }
/// Every triangle takes two lines: two corners and the colour in the first, the last corner in the other.
@vertex fn fill(@builtin(vertex_index) i: u32) -> Filled {
    let l = lines[i / 3u * 2u];
    var P = l.a;
    if (i % 3u == 1u) { P = l.b; }
    if (i % 3u == 2u) { P = lines[i / 3u * 2u + 1u].a; }
    // Over the quads, under the lines.
    return Filled(u.clip * vec4f(P + lifted(u.eye.xyz - P * u.eye.w) * .92, 1.), unpack4x8unorm(l.color));
}
@fragment fn filled(f: Filled) -> @location(0) vec4f { return vec4f(f.color.rgb * f.color.a, f.color.a); }

struct F { @builtin(position) at: vec4f, @location(0) uv: vec2f }
@vertex fn sheet(@builtin(vertex_index) i: u32) -> F {
    let p = vec2f(f32(i & 1u), f32((i >> 1u) & 1u));
    return F(u.clip * vec4f(p, 0., 1.), p);
}
@fragment fn paper(f: F) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(bp));
    let at = vec2i(clamp(f.uv * size, vec2f(0.), size - 1.));
    let c = aimed(red(channel(u32(u.show.y), f.uv, at), at), textureLoad(bp, at, 0).w - 1., f.uv);
    let is_there = textureLoad(bp, at, 0).w > .5 && u.show.y >= 0. && u.show.x > .5;
    return vec4f(select(vec3f(.094, .094, .106), c, is_there), 1.);
}

/// Where he has chosen something, for the line around it.
@fragment fn pick(v: V) -> @location(0) vec4f { return vec4f(textureSample(picked, smooth_, v.uv).r); }
@fragment fn pick_flat(f: F) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(bp));
    let is_there = textureLoad(bp, vec2i(clamp(f.uv * size, vec2f(0.), size - 1.)), 0).w > .5;
    return vec4f(select(0., textureSampleLevel(picked, smooth_, f.uv, 0.).r, is_there));
}

/// The normal as other programs want it: against the surface of the light mesh. y up.
struct U { @builtin(position) at: vec4f, @location(0) N: vec3f, @location(1) T: vec4f }
@vertex fn unfold(@location(0) P: vec3f, @location(1) N: vec3f, @location(2) C: vec3f, @location(3) uv: vec2f,
    @location(4) T: vec4f, @location(5) id: u32) -> U {
    return U(vec4f(uv.x * 2. - 1., 1. - uv.y * 2., 0., 1.), N, T);
}
@fragment fn to_tangent(v: U) -> @location(0) vec4f {
    let p = vec2i(v.at.xy);
    let n = normalize(select(textureLoad(bn, p, 0).xyz, textureLoad(t2, p, 0).xyz * 2. - 1., u.show.x > .5));
    let B = v.T.w * cross(v.N, v.T.xyz);
    // Turned back the way the others turn it: not made even first.
    let k = vec3f(dot(cross(B, v.N), n), dot(cross(v.N, v.T.xyz), n), dot(cross(v.T.xyz, B), n));
    let s = sign(dot(cross(v.T.xyz, B), v.N));
    let t = normalize(k * s);
    return vec4f(t * .5 + .5, 1.);
}

@group(0) @binding(4) var picture: texture_2d<f32>;
@fragment fn smaller(s: Screen) -> @location(0) vec4f { return textureSampleLevel(picture, smooth_, s.uv, 0.); }
/// A small picture of a mask.
@fragment fn small(s: Screen) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(picture));
    var sum = 0.;
    for (var i = 0; i < 16; i++) {
        let o = (vec2f(f32(i % 4), f32(i / 4)) + .5) / 4. - .5;
        sum += textureLoad(picture, vec2i(clamp((s.uv + o / 48.) * size, vec2f(0.), size - 1.)), 0).r;
    }
    return vec4f(vec3f(sum / 16.), 1.);
}
