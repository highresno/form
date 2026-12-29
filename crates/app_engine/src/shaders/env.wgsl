// The light around the model.
struct Env { kind: f32, rough: f32, x: f32, y: f32 }
@group(0) @binding(0) var<uniform> u: Env;
@group(0) @binding(1) var around: texture_2d<f32>;
@group(0) @binding(2) var smooth_: sampler;

fn direction(uv: vec2f) -> vec3f {
    let a = uv.x * 6.2831853;
    let b = uv.y * 3.14159265;
    return vec3f(cos(a) * sin(b), sin(a) * sin(b), cos(b));
}
fn place(d: vec3f) -> vec2f { return vec2f(fract(atan2(d.y, d.x) / 6.2831853 + 1.), acos(clamp(d.z, -1., 1.)) / 3.14159265); }
/// A lamp: a square of light at `at`, `w` wide and `h` high, facing the model.
fn lamp(d: vec3f, at: vec3f, w: f32, h: f32) -> f32 {
    let f = normalize(at);
    let r = normalize(cross(f, vec3f(0., .001, 1.)));
    let up = cross(r, f);
    let t = length(at) / max(dot(d, f), 1e-4);
    let q = abs(vec2f(dot(d * t, r), dot(d * t, up)));
    let s = vec2f(w, h) * .5;
    let e = .25;
    return select(0., 1., dot(d, f) > 0.) * smoothstep(s.x + e, s.x - e, q.x) * smoothstep(s.y + e, s.y - e, q.y);
}
fn sky(d: vec3f, a: vec3f, b: vec3f, c: vec3f) -> vec3f { return select(mix(b, c, pow(-d.z, .4)), mix(b, a, pow(max(d.z, 0.), .6)), d.z > 0.); }
fn world(d: vec3f) -> vec3f {
    if (u.kind < .5) {
        return sky(d, vec3f(.07, .075, .095), vec3f(.105, .112, .14), vec3f(.024, .024, .028)) + lamp(d, vec3f(-6., -6., 8.), 6., 5.) * 9.
            + lamp(d, vec3f(9., -2., 3.), 2.2, 9.) * vec3f(.81, .77, 1.) * 6. + lamp(d, vec3f(-3., 9., 4.), 8., 3.) * vec3f(.62, .75, 1.) * 3.
            + lamp(d, vec3f(0., -9., 1.), 3., 1.2) * 2.5;
    }
    if (u.kind < 1.5) {
        return sky(d, vec3f(.62, .69, .76), vec3f(.4, .44, .5), vec3f(.068, .063, .054)) * 1.15 + lamp(d, vec3f(0., 0., 14.), 16., 16.) * 1.2;
    }
    if (u.kind < 2.5) {
        return sky(d, vec3f(.053, .08, .21), vec3f(.78, .32, .125), vec3f(.024, .017, .014)) + lamp(d, vec3f(11., -6., 2.4), 4., 3.) * vec3f(1., .43, .13) * 26.
            + lamp(d, vec3f(-9., 5., 6.), 8., 6.) * vec3f(.21, .35, 1.) * 1.6;
    }
    return sky(d, vec3f(.012, .013, .018), vec3f(.02, .02, .028), vec3f(.006)) + lamp(d, vec3f(7., -5., 7.), 3.5, 3.5) * 16.
        + lamp(d, vec3f(-8., 3., 3.), 1.2, 10.) * vec3f(.55, .5, 1.) * 9.;
}
@fragment fn draw(s: Screen) -> @location(0) vec4f { return vec4f(world(direction(s.uv)), 1.); }

/// The same light seen in something rougher.
@fragment fn soften(s: Screen) -> @location(0) vec4f {
    let n = direction(s.uv);
    let t1 = normalize(cross(n, select(vec3f(1., 0., 0.), vec3f(0., 0., 1.), abs(n.z) < .9)));
    let t2 = cross(n, t1);
    let a = u.rough * u.rough;
    var sum = vec3f(0.);
    var all = 0.;
    let count = 256;
    for (var i = 0; i < count; i++) {
        let r = vec2f((f32(i) + .5) / f32(count), fract(f32(i) * .618034));
        let c = sqrt((1. - r.x) / (1. + (a * a - 1.) * r.x));
        let k = sqrt(max(1. - c * c, 0.));
        let h = t1 * (cos(r.y * 6.2831853) * k) + t2 * (sin(r.y * 6.2831853) * k) + n * c;
        let l = 2. * dot(n, h) * h - n;
        let w = select(l.z * 0. + dot(n, l), 1., u.rough > 1.5);
        if (w > 0.) { sum += min(textureSampleLevel(around, smooth_, place(l), 0.).rgb, vec3f(40.)) * w; all += w; }
    }
    return vec4f(sum / max(all, 1e-4), 1.);
}
/// Light from everywhere at once, for what does not shine.
@fragment fn diffuse(s: Screen) -> @location(0) vec4f {
    let n = direction(s.uv);
    var sum = vec3f(0.);
    var all = 0.;
    for (var y = 0; y < 48; y++) { for (var x = 0; x < 96; x++) {
        let uv = (vec2f(f32(x), f32(y)) + .5) / vec2f(96., 48.);
        let d = direction(uv);
        let area = sin(uv.y * 3.14159265);
        let w = max(dot(n, d), 0.) * area;
        sum += min(textureSampleLevel(around, smooth_, uv, 0.).rgb, vec3f(40.)) * w;
        all += w;
    } }
    return vec4f(sum / all, 1.);
}
