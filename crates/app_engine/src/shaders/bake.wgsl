// Rays from the light mesh to the source, in the flat map of the light mesh.
struct Node { low: vec3f, first: u32, high: vec3f, count: u32 }
struct Tri { a: vec3f, part: u32, b: vec3f, na: u32, c: vec3f, nb: u32, nc: u32, x: u32, y: u32, z: u32 }
struct Settings { cage: f32, by_part: f32, smooth_: f32, rays: f32, shade: f32, edge: f32, x: f32, y: f32 }
@group(0) @binding(0) var<uniform> u: Settings;
@group(0) @binding(1) var<storage, read> nodes: array<Node>;
@group(0) @binding(2) var<storage, read> tris: array<Tri>;

struct V {
    @builtin(position) at: vec4f, @location(0) P: vec3f, @location(1) N: vec3f, @location(2) C: vec3f,
    @location(3) @interpolate(flat) part: u32,
}
@vertex fn unfold(@location(0) P: vec3f, @location(1) N: vec3f, @location(2) C: vec3f, @location(3) uv: vec2f,
    @location(4) T: vec4f, @location(5) part: u32) -> V {
    return V(vec4f(uv.x * 2. - 1., 1. - uv.y * 2., 0., 1.), P, N, C, part & 0xffffu);
}

struct Hit { t: f32, tri: u32, w: vec2f, front: bool }
const NO: u32 = 0xffffffffu;

/// The nearest hit. `part` NO: any part. `front`: only sides that face the ray.
fn trace(o: vec3f, d: vec3f, farthest: f32, part: u32, front: bool) -> Hit {
    var best = Hit(farthest, NO, vec2f(0.), true);
    let inv = 1. / select(d, vec3f(1e-9), abs(d) < vec3f(1e-9));
    var stack: array<u32, 40>;
    var top = 0;
    var at = 0u;
    for (var guard = 0; guard < 4096; guard++) {
        let node = nodes[at];
        let t0 = (node.low - o) * inv;
        let t1 = (node.high - o) * inv;
        let lo = min(t0, t1);
        let hi = max(t0, t1);
        let near = max(max(lo.x, lo.y), max(lo.z, 0.));
        let far = min(min(hi.x, hi.y), min(hi.z, best.t));
        if (near <= far) {
            if (node.count == 0u) {
                // The two below lie at `first` and `first + 1`.
                let a = node.first;
                let ca = dot(nodes[a].low + nodes[a].high, d);
                let cb = dot(nodes[a + 1u].low + nodes[a + 1u].high, d);
                if (top < 40) { stack[top] = select(a, a + 1u, ca < cb); top++; }
                at = select(a + 1u, a, ca < cb);
                continue;
            }
            for (var i = node.first; i < node.first + node.count; i++) {
                let a = tris[i].a;
                let e1 = tris[i].b - a;
                let e2 = tris[i].c - a;
                let p = cross(d, e2);
                let det = dot(e1, p);
                if (abs(det) < 1e-14 || (front && det < 0.) || (part != NO && tris[i].part != part)) { continue; }
                let s = (o - a) / det;
                let v = dot(s, p);
                let q = cross(s, e1);
                let w = dot(d, q);
                let t = dot(e2, q);
                if (v >= -1e-5 && w >= -1e-5 && v + w <= 1.00001 && t > 0. && t < best.t) {
                    best = Hit(t, i, vec2f(v, w), det > 0.);
                }
            }
        }
        if (top == 0) { break; }
        top--;
        at = stack[top];
    }
    return best;
}
fn unpack(n: u32) -> vec3f {
    let e = unpack2x16snorm(n);
    var v = vec3f(e, 1. - abs(e.x) - abs(e.y));
    let t = max(-v.z, 0.);
    v.x += select(t, -t, v.x >= 0.);
    v.y += select(t, -t, v.y >= 0.);
    return normalize(v);
}
fn normal_at(h: Hit) -> vec3f {
    let t = tris[h.tri];
    return normalize(unpack(t.na) * (1. - h.w.x - h.w.y) + unpack(t.nb) * h.w.x + unpack(t.nc) * h.w.y);
}
fn only(part: u32) -> u32 { return select(NO, part, u.by_part > .5); }

struct First { @location(0) normal: vec4f, @location(1) place: vec4f }
@fragment fn shape(v: V) -> First {
    let dx = dpdx(v.P); let dy = dpdy(v.P);
    let nx = dpdx(v.C); let ny = dpdy(v.C);
    let k = i32(u.smooth_);
    var sum = vec3f(0.);
    var high = 0.;
    var hits = 0.;
    for (var i = 0; i < k * k; i++) {
        let s = (vec2f(f32(i % k), f32(i / k)) + .5) / f32(k) - .5;
        let c = normalize(v.C + nx * s.x + ny * s.y);
        let P = v.P + dx * s.x + dy * s.y;
        let h = trace(P + c * u.cage, -c, u.cage * 2., only(v.part), true);
        if (h.tri != NO) { sum += normal_at(h); high += u.cage - h.t; hits += 1.; }
    }
    let n = select(normalize(v.N), normalize(sum), hits > 0. && dot(sum, sum) > 1e-6);
    return First(vec4f(n, select(0., high / max(hits, 1.), hits > 0.)), vec4f(v.P, f32(v.part) + 1.));
}

fn turned(i: f32, n: f32, spin: vec2f) -> vec2f { return fract(vec2f((i + .5) / n, i * .618034) + spin); }

@fragment fn light(v: V) -> @location(0) vec4f {
    let c = normalize(v.C);
    let h = trace(v.P + c * u.cage, -c, u.cage * 2., only(v.part), true);
    var H = v.P;
    var n = normalize(v.N);
    if (h.tri != NO) { H = v.P + c * (u.cage - h.t); n = normal_at(h); }
    let t1 = normalize(cross(n, select(vec3f(1., 0., 0.), vec3f(0., 0., 1.), abs(n.z) < .9)));
    let t2 = cross(n, t1);
    // Sixteen pixels share the rays between them, and are evened out afterwards.
    let px = vec2u(v.at.xy) % 4u;
    let spin = fract(vec2f(.754877, .569840) * f32(px.x + px.y * 4u));
    let rays = i32(u.rays);
    var open = 0.;
    for (var i = 0; i < rays; i++) {
        let r = turned(f32(i), f32(rays), spin);
        let a = r.y * 6.2831853;
        let s = sqrt(r.x);
        let d = t1 * (cos(a) * s) + t2 * (sin(a) * s) + n * sqrt(1. - r.x);
        let far = trace(H + n * 2e-3, d, u.shade, NO, false);
        open += select(pow(far.t / u.shade, 1.5) , 1., far.tri == NO);
    }
    // How the surface falls away or rises around the place.
    var bend = 0.;
    let e = u.edge;
    for (var i = 0; i < 8; i++) {
        let a = (f32(i) + spin.x) * .78539816;
        let r = e * select(.55, 1., i % 2 == 0);
        let d = t1 * cos(a) + t2 * sin(a);
        let to = d * r + n * r * .9;
        let long = length(to);
        let wall = trace(H + n * 1.5e-3, to / long, long, NO, false);
        if (wall.tri != NO) { bend -= 1.; continue; }
        let down = trace(H + to, -n, r * 1.9, NO, false);
        bend += clamp((down.t - r * .9) / r, -1., 1.);
    }
    let cv = clamp(bend / 8. * 2., -1., 1.);
    var thick = 0.;
    for (var i = 0; i < 6; i++) {
        let r = turned(f32(i), 6., spin);
        let a = r.y * 6.2831853;
        let s = sqrt(r.x * .5);
        let d = t1 * (cos(a) * s) + t2 * (sin(a) * s) - n * sqrt(1. - r.x * .5);
        thick += min(trace(H - n * 3e-3, d, .7, NO, false).t / .7, 1.);
    }
    return vec4f(pow(open / f32(rays), 1.1), cv * .5 + .5, thick / 6., 1.);
}
