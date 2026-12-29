// Smart filters. They read what is there and give it back changed; nothing is ever thrown away.
struct Filter { values: vec4f, kind: f32, opacity: f32, seed: f32, pass_: f32, low: vec4f, middle: vec4f, high: vec4f, pixel: f32, x: f32, y: f32, z: f32 }
@group(0) @binding(0) var<uniform> u: Filter;
@group(0) @binding(1) var ta: texture_2d<f32>;
@group(0) @binding(2) var tb: texture_2d<f32>;
@group(0) @binding(3) var normals: texture_2d<f32>;
@group(0) @binding(4) var places: texture_2d<f32>;
@group(0) @binding(5) var limit: texture_2d<f32>;

struct Px { a: vec4f, b: vec4f }
fn load(p: vec2i) -> Px {
    let size = vec2i(textureDimensions(ta)) - 1;
    let q = clamp(p, vec2i(0), size);
    let a = textureLoad(ta, q, 0);
    return Px(select(a, vec4f(a.r), u.x > .5), textureLoad(tb, min(q, vec2i(textureDimensions(tb)) - 1), 0));
}
fn mixed(a: Px, b: Px, t: f32) -> Px { return Px(mix(a.a, b.a, t), mix(a.b, b.b, t)); }
fn between(q: vec2f) -> Px {
    let i = floor(q - .5);
    let f = q - .5 - i;
    let p = vec2i(i);
    return mixed(mixed(load(p), load(p + vec2i(1, 0)), f.x), mixed(load(p + vec2i(0, 1)), load(p + vec2i(1, 1)), f.x), f.y);
}
/// Only what lies on the same piece of the surface counts.
fn belongs(q: vec2f, P: vec4f, far: f32) -> f32 {
    let size = vec2i(textureDimensions(places)) - 1;
    let there = textureLoad(places, clamp(vec2i(q), vec2i(0), size), 0);
    return select(0., 1., there.w == P.w && distance(there.xyz, P.xyz) < far);
}
fn plain(c: vec4f) -> vec3f { return c.rgb / max(c.a, .001); }

/// The step in the picture that goes `angle` around from down on the surface, one pixel long.
fn way(p: vec2i, P: vec4f, angle: f32) -> vec2f {
    let size = vec2i(textureDimensions(places)) - 1;
    let N = normalize(textureLoad(normals, p, 0).xyz);
    let r = textureLoad(places, clamp(p + vec2i(2, 0), vec2i(0), size), 0);
    let l = textureLoad(places, clamp(p - vec2i(2, 0), vec2i(0), size), 0);
    let d = textureLoad(places, clamp(p + vec2i(0, 2), vec2i(0), size), 0);
    let t = textureLoad(places, clamp(p - vec2i(0, 2), vec2i(0), size), 0);
    let U = r.xyz - l.xyz;
    let V = d.xyz - t.xyz;
    var down = select(vec3f(0., 0., -1.), vec3f(0., -1., 0.), abs(N.z) > .9);
    down = normalize(down - N * dot(down, N));
    let a = radians(angle);
    let dir = down * cos(a) + cross(N, down) * sin(a);
    let s = vec2f(dot(dir, U) / max(dot(U, U), 1e-12), dot(dir, V) / max(dot(V, V), 1e-12));
    return s / max(length(s), 1e-9);
}
fn hue(c: vec3f, a: f32) -> vec3f {
    let k = vec3f(.57735);
    return c * cos(a) + cross(k, c) * sin(a) + k * dot(k, c) * (1. - cos(a));
}
fn grey(c: vec3f) -> f32 { return dot(c, vec3f(.3, .59, .11)); }

/// `is_mask`: one value in a, spread over all four.
fn change(at: vec2f, is_mask: bool) -> Px {
    let p = vec2i(at);
    let own = load(p);
    let P = textureLoad(places, p, 0);
    if (P.w < .5) { return own; }
    let v = u.values;
    var o = own;
    let kind = u32(u.kind);
    switch (kind) {
        case 0u, 8u: {
            // The largest reach is a tenth of the model.
            let world = v.x * v.x * .2;
            let reach = world / u.pixel;
            var dir = select(vec2f(1., 0.), vec2f(0., 1.), u.pass_ > .5);
            if (kind == 8u) { dir = way(p, P, v.y); }
            var sum = Px(own.a, own.b);
            var all = 1.;
            let n = clamp(i32(ceil(reach)), 1, 20);
            if (reach < .5) { break; }
            for (var i = -n; i <= n; i++) {
                if (i == 0) { continue; }
                let t = f32(i) / f32(n);
                let q = at + dir * t * reach;
                let w = exp(-3. * t * t) * belongs(q, P, world * 1.6 + u.pixel * 4.);
                let x = between(q);
                sum.a += x.a * w;
                sum.b += x.b * w;
                all += w;
            }
            o = Px(sum.a / all, sum.b / all);
        }
        case 1u, 10u: {
            let world = select(v.x * v.x * .12, (.002 + v.y * .02), kind == 1u);
            let reach = max(abs(world) / u.pixel, 1.);
            if (kind == 10u && abs(v.x) < .01) { break; }
            var sum = Px(vec4f(0.), vec4f(0.));
            var all = 0.;
            for (var i = 0; i < 24; i++) {
                let r = sqrt((f32(i) + .5) / 24.) * reach;
                let a = f32(i) * 2.39996;
                let q = at + vec2f(cos(a), sin(a)) * r;
                let w = belongs(q, P, reach * u.pixel * 1.6 + u.pixel * 4.);
                let x = between(q);
                sum.a += x.a * w;
                sum.b += x.b * w;
                all += w;
                if (kind == 10u && w > .5) {
                    let more = select((x.a.a < o.a.a), (x.a.a > o.a.a), v.x > 0.);
                    if (more) { o = x; }
                }
            }
            if (kind == 1u && all > 0.) {
                let k = v.x * 3.;
                o = Px(own.a + (own.a - sum.a / all) * k, own.b + (own.b - sum.b / all) * k);
                o.a = clamp(o.a, vec4f(0.), vec4f(1.));
                if (!is_mask) { o.a = vec4f(clamp(o.a.rgb, vec3f(0.), vec3f(own.a.a)), own.a.a); }
                o.b = vec4f(clamp(o.b.xy, vec2f(0.), vec2f(1.)), o.b.zw);
            }
        }
        case 2u: {
            let lo = min(v.x, v.y - .001);
            let c = select(plain(own.a), own.a.rgb, is_mask);
            let x = pow(clamp((c - lo) / max(v.y - lo, .001), vec3f(0.), vec3f(1.)), vec3f(1. / max(v.z, .05)));
            let r = pow(clamp((own.b.x - lo) / max(v.y - lo, .001), 0., 1.), 1. / max(v.z, .05));
            if (is_mask) { o.a = vec4f(x.x); } else { o.a = vec4f(x * own.a.a, own.a.a); o.b.x = r; }
        }
        case 3u: {
            var c = select(plain(own.a), own.a.rgb, is_mask);
            if (!is_mask) {
                c = hue(c, v.x * 3.14159);
                c = mix(vec3f(grey(c)), c, 1. + v.y);
            }
            c = clamp((c - .5) * (1. + v.w) + .5 + v.z * .5, vec3f(0.), vec3f(1.));
            if (is_mask) { o.a = vec4f(c.x); } else { o.a = vec4f(c * own.a.a, own.a.a); }
        }
        case 4u: {
            if (is_mask) { break; }
            let g = grey(plain(own.a));
            let c = select(mix(u.middle.rgb, u.high.rgb, (g - v.x) / max(1. - v.x, .001)), mix(u.low.rgb, u.middle.rgb, g / max(v.x, .001)), g < v.x);
            o.a = vec4f(clamp(c, vec3f(0.), vec3f(1.)) * own.a.a, own.a.a);
        }
        case 5u: {
            let c = select(plain(own.a), own.a.rgb, is_mask) * (v.x - 1.);
            let s = max(v.y * .5, .02);
            let x = (floor(c) + smoothstep(vec3f(.5 - s), vec3f(.5 + s), fract(c))) / (v.x - 1.);
            if (is_mask) { o.a = vec4f(x.x); } else { o.a = vec4f(x * own.a.a, own.a.a); }
        }
        case 6u: {
            let n = fbm(P.xyz * 26. * v.y + u.seed * 3.3) - .5;
            if (is_mask) { o.a = clamp(own.a + n * v.x * 1.6 * step(.004, own.a.r) , vec4f(0.), vec4f(1.)); break; }
            let c = clamp(plain(own.a) * (1. + n * v.x * 1.8), vec3f(0.), vec3f(1.));
            o.a = vec4f(c * own.a.a, own.a.a);
            o.b.x = clamp(own.b.x + n * v.x, 0., 1.);
            o.b.z = own.b.z + n * v.x * .5;
        }
        case 7u, 9u: {
            let q = P.xyz * 6. * v.y + u.seed * 3.3;
            let k = v.x * v.x * .16 / u.pixel;
            if (kind == 7u) {
                let d = vec2f(fbm(q) - .5, fbm(q + 17.) - .5) * k * 2.;
                let to = at + d;
                if (belongs(to, P, length(d) * u.pixel * 1.6 + u.pixel * 4.) > .5) { o = between(to); }
                break;
            }
            // Pulled out along the slopes of a noise, as if it had run or been rubbed.
            var here = at;
            var sum = own;
            var all = 1.;
            for (var i = 0; i < 14; i++) {
                let there = textureLoad(places, clamp(vec2i(here), vec2i(0), vec2i(textureDimensions(places)) - 1), 0);
                let z = there.xyz * 9. * v.y + u.seed * 3.3;
                let d = vec2f(vn(z + vec3f(.3, 0., 0.)) - vn(z - vec3f(.3, 0., 0.)), vn(z + vec3f(0., .3, .3)) - vn(z - vec3f(0., .3, .3)));
                here += d * k * .5;
                if (belongs(here, P, v.x * .3 + u.pixel * 4.) < .5) { break; }
                let x = between(here);
                sum.a += x.a;
                sum.b += x.b;
                all += 1.;
            }
            o = Px(sum.a / all, sum.b / all);
        }
        case 11u: {
            let d = way(p, P, v.y) * max(.003 / u.pixel, 1.);
            let x = between(at + d);
            let y = between(at - d);
            if (is_mask) { o.a = clamp(own.a + (x.a - y.a) * v.x, vec4f(0.), vec4f(1.)); break; }
            let g = (grey(plain(x.a)) - grey(plain(y.a))) + (x.b.z - y.b.z) + (x.a.a - y.a.a);
            let c = clamp(plain(own.a) + g * v.x * 1.5, vec3f(0.), vec3f(1.));
            o.a = vec4f(c * own.a.a, own.a.a);
            o.b.z = own.b.z + g * v.x;
        }
        case 12u, 13u: {
            let c = select(plain(own.a), own.a.rgb, is_mask);
            var x = c;
            if (kind == 12u) {
                // A window that slides through the greys. In the middle and without contrast nothing changes.
                let half = max(.5 * (1. - v.y), .004);
                let mid = mix(1. + half, -half, v.x);
                x = (c - (mid - half)) / (2. * half);
            } else {
                let k = select(1. + v.x, 1. / (1. - v.x * .95), v.x > 0.);
                x = (c - .5) * k + .5 + v.y;
            }
            x = clamp(x, vec3f(0.), vec3f(1.));
            if (is_mask) { o.a = vec4f(x.x); } else { o.a = vec4f(x * own.a.a, own.a.a); }
        }
        case 14u: {
            // Eight slices around the place. The calmest of them decide, so that edges stay and the rest flows together.
            let world = v.x * v.x * .16;
            let reach = world / u.pixel;
            if (reach < 1.) { break; }
            var sum = Px(vec4f(0.), vec4f(0.));
            var all = 0.;
            for (var k = 0; k < 8; k++) {
                var part = own;
                var n = 1.;
                var g = grey(plain(own.a));
                var g2 = g * g;
                for (var i = 0; i < 5; i++) {
                    let a = (f32(k) + (f32(i % 3) - 1.) * .3) * .785398;
                    let q = at + vec2f(cos(a), sin(a)) * reach * (f32(i) + 1.) * .2;
                    if (belongs(q, P, world * 1.6 + u.pixel * 4.) < .5) { continue; }
                    let x = load(vec2i(q));
                    let l = grey(plain(x.a));
                    part.a += x.a;
                    part.b += x.b;
                    g += l;
                    g2 += l * l;
                    n += 1.;
                }
                let spread = max(g2 / n - g * g / (n * n), 0.);
                let w = 1. / (1e-5 + pow(spread * 60., 1. + v.y * 3.));
                sum.a += part.a / n * w;
                sum.b += part.b / n * w;
                all += w;
            }
            o = Px(sum.a / all, sum.b / all);
        }
        case 30u: {
            // The edge of a mask moved out, or in below zero. Rings around the place, the outer one the densest.
            let world = abs(v.x);
            let reach = world / u.pixel;
            // Where it is painted counts most, then how light it is.
            var best = own;
            var most = own.a.a * 2. + own.a.r;
            let far = world * 1.6 + u.pixel * 4.;
            for (var ring = 1; ring <= 4; ring++) {
                let n = ring * 12;
                for (var i = 0; i < n; i++) {
                    let a = (f32(i) + f32(ring) * .5) / f32(n) * 6.2831853;
                    let q = at + vec2f(cos(a), sin(a)) * reach * f32(ring) * .25;
                    if (belongs(q, P, far) < .5) { continue; }
                    let x = between(q);
                    let k = x.a.a * 2. + x.a.r;
                    if (select((k < most), (k > most), v.x > 0.)) { best = x; most = k; }
                }
            }
            o = best;
        }
        case 31u: {
            if (is_mask) { o.a = mix(vec4f(v.z), select(own.a, 1. - own.a, v.x > .5), v.y); }
            else { o.a = vec4f(select(own.a.rgb, own.a.a - own.a.rgb, v.x > .5), own.a.a) * v.y; }
        }
        default: {}
    }
    let where_ = textureLoad(limit, min(p, vec2i(textureDimensions(limit)) - 1), 0).r;
    return mixed(own, o, u.opacity * where_);
}
struct Two { @location(0) a: vec4f, @location(1) b: vec4f }
@fragment fn on_content(s: Screen) -> Two {
    let o = change(s.at.xy, false);
    return Two(o.a, o.b);
}
@fragment fn on_mask(s: Screen) -> @location(0) vec4f {
    // The mask has one value; in here it is spread over all four.
    return vec4f(change(s.at.xy, true).a.r);
}
