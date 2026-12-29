// Noise, wear and patterns. Everything works on the surface itself: P is the place, with the model two units large.
fn h1(p0: vec3f) -> f32 {
    var p = fract(p0 * .3183099 + vec3f(.1, .17, .13));
    p *= 17.;
    return fract(p.x * p.y * p.z * (p.x + p.y + p.z));
}
fn h2(p: vec2f) -> f32 {
    var q = fract(p.xyx * .1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}
fn h22(p: vec2f) -> vec2f { return vec2f(h2(p), h2(p + 71.7)); }
fn h33(p: vec3f) -> vec3f {
    var q = fract(p * vec3f(.1031, .1030, .0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yxx) * q.zyx);
}
fn vn(x: vec3f) -> f32 {
    let i = floor(x);
    var f = x - i;
    f = f * f * (3. - 2. * f);
    let e = vec2f(0., 1.);
    return mix(
        mix(mix(h1(i), h1(i + e.yxx), f.x), mix(h1(i + e.xyx), h1(i + e.yyx), f.x), f.y),
        mix(mix(h1(i + e.xxy), h1(i + e.yxy), f.x), mix(h1(i + e.xyy), h1(i + e.yyy), f.x), f.y), f.z);
}
fn fbm(p0: vec3f) -> f32 {
    var p = p0;
    var a = .5;
    var s = 0.;
    for (var i = 0; i < 5; i++) { s += a * vn(p); p = p * 2.03 + 7.1; a *= .5; }
    return s / .97;
}
/// The side of a box the surface faces, laid flat, with up as up.
fn flat_on(P: vec3f, N: vec3f) -> vec2f {
    let w = abs(N);
    if (w.x > w.y && w.x > w.z) { return P.yz; }
    if (w.y > w.z) { return P.xz; }
    return P.xy;
}
fn scratch_lines(q: vec2f, seed: f32) -> f32 {
    var m = 0.;
    for (var i = 0; i < 4; i++) {
        let fi = f32(i);
        let a = h2(vec2f(fi * 3.1 + seed, 7.7)) * 3.14159;
        var p = mat2x2f(cos(a), -sin(a), sin(a), cos(a)) * q * (1. + fi * .55);
        p.x *= .22;
        p += fi * 13.7 + seed;
        let c = floor(p);
        let f = p - c;
        let r = h2(c + .5);
        let y = .15 + .7 * h2(c + 3.3);
        let bend = (h2(c + 9.) - .5) * .3;
        let w = mix(.006, .022, h2(c + 5.)) * (1. + fi * .3);
        let d = abs(f.y - y - bend * (f.x - .5));
        let e = smoothstep(0., .25, f.x) * (1. - smoothstep(.7, 1., f.x));
        m = max(m, (1. - smoothstep(w * .4, w * 1.6, d)) * e * step(.35, r) * mix(.4, 1., h2(c + 1.)));
    }
    return m;
}
/// Nearest and next nearest cell, and a number for the cell.
fn cells(p: vec3f) -> vec3f {
    let i = floor(p);
    let f = p - i;
    var a = 9.;
    var b = 9.;
    var id = 0.;
    for (var z = -1; z <= 1; z++) { for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) {
        let g = vec3f(f32(x), f32(y), f32(z));
        let r = g + h33(i + g) - f;
        let d = dot(r, r);
        if (d < a) { b = a; a = d; id = h1(i + g + .5); } else if (d < b) { b = d; }
    } } }
    return vec3f(sqrt(a), sqrt(b), id);
}

/// x: how much of the second colour. y: height, -1 to 1. `t`: tiles across the model.
fn pattern(kind: u32, P: vec3f, N: vec3f, t: f32, seed: f32) -> vec2f {
    let q = P * .5 * t + seed * 3.17;
    let u = flat_on(P, N) * .5 * t + seed * .37;
    let c = floor(u);
    let f = u - c;
    switch (kind) {
        case 1u: { let n = vn(q); return vec2f(n, n * 2. - 1.); }
        case 2u: {
            let n = vn(vec3f(u.x * .03, u.y, seed)) * .6 + vn(vec3f(u.x * .08, u.y * 2.3, seed + 4.)) * .4;
            return vec2f(n, n * 2. - 1.);
        }
        case 3u: { let v = cells(q); return vec2f(v.z, 1. - v.x * 1.6); }
        case 4u: {
            let over = (i32(c.x) + i32(c.y)) % 2 == 0;
            let s = select(vec2f(f.y, f.x), f, over);
            let h = sin(s.x * 3.14159) * (1. - pow(abs(s.y * 2. - 1.), 4.));
            return vec2f(1. - h, h * 2. - 1.);
        }
        case 5u: {
            let w = fbm(vec3f(u.x * .5, u.y * .08, seed)) * 6.;
            let ring = abs(fract(u.x * .8 + w) * 2. - 1.);
            let fine = vn(vec3f(u.x * 28., u.y * .7, seed));
            let v = clamp(ring * .75 + fine * .4 - .1, 0., 1.);
            return vec2f(v, .3 - v);
        }
        case 6u: { let v = cells(q); return vec2f(1. - v.x, clamp(v.x * 2. - 1., -1., 1.)); }
        case 7u: { let v = f32((i32(c.x) + i32(c.y)) & 1); return vec2f(v, v * 2. - 1.); }
        case 8u: { let v = smoothstep(.47, .5, f.x) * (1. - smoothstep(.97, 1., f.x)); return vec2f(v, v * 2. - 1.); }
        case 9u: { let v = 1. - smoothstep(.28, .36, length(f - .5)); return vec2f(v, v * 2. - 1.); }
        case 10u: {
            var b = vec2f(u.x * .5, u.y);
            b.x += .5 * f32(i32(floor(b.y)) & 1);
            let g = fract(b);
            let d = min(min(g.x, 1. - g.x) * 2., min(g.y, 1. - g.y));
            let face = smoothstep(.03, .09, d);
            let own = h2(floor(b) + 3.) * .35;
            return vec2f(mix(1., own, face), face * 1.6 - 1. - own * .4);
        }
        case 11u: {
            let s = vec2f(1., 1.7320508);
            let a = (u / s - floor(u / s)) * s - s * .5;
            let b = ((u - s * .5) / s - floor((u - s * .5) / s)) * s - s * .5;
            let g = abs(select(b, a, dot(a, a) < dot(b, b)));
            let d = .5 - max(g.x, dot(g, s * .5));
            let face = smoothstep(.02, .07, d);
            return vec2f(1. - face, face * 2. - 1.);
        }
        case 12u: {
            let v = cells(q + (fbm(q * .6) - .5));
            let edge = smoothstep(0., .22, v.y - v.x);
            return vec2f(1. - edge * (.7 + .3 * v.z), edge * 1.6 - 1.);
        }
        case 13u: {
            let w = fbm(q * .7) * 5. + fbm(q * 2.1 + 9.) * 1.6;
            let v = pow(1. - abs(sin(q.x * 1.3 + q.z * .7 + w)), 6.);
            return vec2f(clamp(v + fbm(q * 1.5) * .22 - .05, 0., 1.), 0.);
        }
        case 14u: {
            let turned = (i32(c.x) + i32(c.y)) % 2 == 0;
            var g = f - .5;
            g = select(vec2f(g.x - g.y, g.x + g.y), vec2f(g.x + g.y, g.x - g.y), turned) * .7071;
            let d = pow(abs(g.x) / .46, 1.7) + pow(abs(g.y) / .13, 1.7);
            let v = 1. - smoothstep(.55, 1.05, d);
            return vec2f(v, v * 2. - 1.);
        }
        case 15u: {
            let over = ((i32(c.x) + i32(c.y)) & 3) < 2;
            let s = select(f.x, f.y, over);
            let h = 1. - pow(abs(s * 2. - 1.), 3.);
            let v = select(h * .35, h, over);
            return vec2f(v, h - .5);
        }
        case 16u: { let n = clamp((fbm(q) - .5) * 1.7 + .5, 0., 1.); return vec2f(n, n * 2. - 1.); }
        case 17u: { let v = cells(q); return vec2f(v.z, v.z * 2. - 1.); }
        case 18u: {
            let v = cells(q);
            let r = .16 + .3 * v.z;
            let pit = (1. - smoothstep(r * .55, r, v.x)) * step(.3, v.z);
            return vec2f(1. - pit, -pit);
        }
        case 19u: { let n = smoothstep(.15, .36, fbm(q) * fbm(q * 3.7 + 5.)); return vec2f(n, n * 2. - 1.); }
        case 20u: {
            let n = vn(vec3f(u.x, u.y * .083, seed)) * .6 + vn(vec3f(u.x * 2.7, u.y * .2, seed + 4.)) * .4;
            return vec2f(n, n * 2. - 1.);
        }
        case 21u: {
            let d = min(min(f.x, 1. - f.x), min(f.y, 1. - f.y));
            let face = smoothstep(.015, .03, d);
            return vec2f(face * (1. - .12 * h2(c + 3.)), face - 1.);
        }
        case 22u: {
            let s = u.x + u.y;
            let h = sin(fract(s) * 3.14159);
            let v = h * (.75 + .25 * vn(vec3f(floor(s) * 7.3, (u.x - u.y) * 3., seed)));
            return vec2f(v, v * 2. - 1.);
        }
        case 23u: {
            // Corners all over: the numbers of large and small cells together, so that any share of it can be cut out.
            let bent = q + (vn(q * 2.) - .5) * .4;
            let v = cells(bent).z * .55 + cells(bent * 2.6 + 11.).z * .45;
            return vec2f(v, step(.5, v) - 1.);
        }
        case 24u: {
            let a = cells(q);
            let b = cells(q * 3.1 + 7.);
            let ra = .5 * a.z * a.z;
            let rb = .5 * b.z * b.z;
            let v = max(1. - smoothstep(ra * .85, ra + .01, a.x), 1. - smoothstep(rb * .85, rb + .01, b.x));
            return vec2f(v, v);
        }
        default: { return vec2f(0.); }
    }
}

/// Wear and dirt. `a`: amount, contrast, scale, break-up. ao 0 to 1, cv -1 to 1, `z`: lowest and highest.
fn wear(kind: u32, a: vec4f, s: f32, P: vec3f, N: vec3f, ao: f32, cv: f32, z: vec2f) -> f32 {
    let q = P * a.z + s * 3.71;
    let br = a.w;
    let so = mix(.45, .02, a.y);
    let n = fbm(q * 5.);
    switch (kind) {
        case 0u: {
            let m = cv * 1.15 + (n - .5) * br * 1.9 + (fbm(q * 17.) - .5) * br * .5;
            let t = mix(1.05, -.12, a.x);
            return smoothstep(t, t + so, m) * smoothstep(0., .03, a.x);
        }
        case 1u: {
            let m = N.z * .62 + (1. - ao) * .55 + (n - .5) * br * 1.2 + (fbm(q * 24.) - .5) * .22;
            let t = mix(1.25, -.35, a.x);
            return smoothstep(t, t + so + .12, m);
        }
        case 2u: {
            let m = (1. - ao) * 1.15 + max(-cv, 0.) * .7 + (n - .5) * br * 1.1;
            let t = mix(1.3, .05, a.x);
            return smoothstep(t, t + so + .05, m);
        }
        case 3u: {
            let u = flat_on(q, N);
            let l = max(scratch_lines(u * 3.2, s), scratch_lines(u * 7. + 3., s + 4.) * .7);
            let g = smoothstep(.75 - a.x * .75, 1. - a.x * .55, fbm(q * 2.2 + 4.) * .8 + max(cv, 0.) * .4 + br * .12);
            return clamp(l * g * mix(.8, 2.2, a.y), 0., 1.);
        }
        case 4u: {
            let st = vn(vec3f(q.xy * 15., q.z * .8)) * .6 + vn(vec3f(q.xy * 34., q.z * 1.4 + 5.)) * .4;
            let m = st * .75 + fbm(vec3f(q.xy * 3., q.z * .9)) * .55 + (n - .5) * br * .6 - abs(N.z) * .5;
            let t = mix(1.15, .35, a.x);
            return smoothstep(t, t + so + .04, m);
        }
        case 5u: {
            let m = n + (fbm(q * 19.) - .5) * br * .6;
            let t = mix(.86, .2, a.x);
            return smoothstep(t, t + so * .6, m);
        }
        case 6u: {
            let m = 1. - (P.z - z.x) / max(z.y - z.x, 1e-4) + (n - .5) * br * .9;
            let t = mix(1.1, -.1, a.x);
            return smoothstep(t, t + so + .08, m);
        }
        case 7u: {
            let w = q * 2. + vec3f(fbm(q * 3.), fbm(q * 3. + 5.), fbm(q * 3. + 9.)) * 2.2 * br;
            let m = fbm(w) * .8 + vn(q * 40.) * .1;
            let t = mix(.75, .2, a.x);
            return smoothstep(t, t + so + .1, m);
        }
        case 8u: {
            let m = mix(vn(q * 4.), n, br);
            let t = mix(1., 0., a.x);
            return smoothstep(t - so * .5 - .01, t + so * .5 + .01, m);
        }
        default: { return 1.; }
    }
}
fn linear(c: vec3f) -> vec3f { return pow(max(c, vec3f(0.)), vec3f(2.2)); }
