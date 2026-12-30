//! Lays one piece flat, with every quad as near its own shape as it can be.

use app_mesh::{Edges, NONE, QuadMesh};
use app_retopo::Solver;
use glam::{DVec2, DVec3, Vec2, Vec3};
use std::collections::HashMap;

pub struct Laid {
    pub at: Vec<[Vec2; 4]>,
    pub flips: usize,
    pub stretch: f32,
}

impl Laid {
    pub fn empty(count: usize) -> Self {
        Self { at: vec![[Vec2::ZERO; 4]; count], flips: 0, stretch: 0.0 }
    }
}

/// Seen straight from the front, in one piece with its holes. None: something would lie over something else.
pub fn seen(mesh: &QuadMesh, faces: &[u32]) -> Option<Laid> {
    let out = faces.iter().map(|&f| mesh.area_normal(f as usize)).sum::<Vec3>().try_normalize()?;
    let (x, y) = out.any_orthonormal_pair();
    let at: Vec<[Vec2; 4]> = faces
        .iter()
        .map(|&f| {
            let mut at = [Vec2::ZERO; 4];
            for (p, &v) in at.iter_mut().zip(QuadMesh::corners(&mesh.faces[f as usize])) {
                let q = mesh.points[v as usize];
                *p = Vec2::new(q.dot(x), q.dot(y));
            }
            at
        })
        .collect();
    let is_turned = faces.iter().any(|&f| mesh.area_normal(f as usize).dot(out) <= 0.0);
    (!is_turned && !folds_over(mesh, faces, &at)).then_some(Laid { at, flips: 0, stretch: 0.0 })
}

/// Whether a piece lies over itself: then two places on the model would share what is painted.
pub fn folds_over(mesh: &QuadMesh, faces: &[u32], at: &[[Vec2; 4]]) -> bool {
    const N: usize = 384;
    let shape = |i: usize| &at[i][..QuadMesh::corners(&mesh.faces[faces[i] as usize]).len()];
    let all = || (0..faces.len()).flat_map(shape);
    let low = all().fold(Vec2::INFINITY, |a, p| a.min(*p));
    let high = all().fold(Vec2::NEG_INFINITY, |a, p| a.max(*p));
    let one = (high - low).max_element() / N as f32;
    if !(one.is_finite() && one > 0.0) {
        return false;
    }
    let mut taken = vec![false; N * N];
    let mut twice = 0;
    for i in 0..faces.len() {
        let c = shape(i);
        let n = c.len();
        let (a, b) = c.iter().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)));
        let (a, b) = ((a - low) / one, (b - low) / one);
        for y in a.y as usize..(b.y as usize + 1).min(N) {
            for x in a.x as usize..(b.x as usize + 1).min(N) {
                let p = low + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * one;
                // Well inside, so that neighbours do not count.
                let is_in = (0..n).all(|k| {
                    let way = c[(k + 1) % n] - c[k];
                    way.perp_dot(p - c[k]) > way.length() * one * 0.05
                });
                if is_in {
                    twice += usize::from(taken[y * N + x]);
                    taken[y * N + x] = true;
                }
            }
        }
    }
    twice > 3
}

/// A triangle of the piece: its corners, and where they are in its own plane.
struct Bit {
    at: [usize; 3],
    own: [DVec2; 3],
    weight: [f64; 3],
}

pub fn lay_flat(mesh: &QuadMesh, edges: &Edges, faces: &[u32], is_cut: impl Fn(u32) -> bool) -> Option<Laid> {
    // Each corner gets a number; those on the same side of all cuts share it.
    let place: HashMap<u32, usize> = faces.iter().enumerate().map(|(i, &f)| (f, i)).collect();
    let mut root: Vec<usize> = (0..faces.len() * 4).collect();
    fn find(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    for (i, &f) in faces.iter().enumerate() {
        for &e in edges.of_face[f as usize].iter().filter(|e| **e != NONE && !is_cut(**e)) {
            let [a, b] = edges.faces[e as usize];
            let Some(&j) = place.get(&if a == f { b } else { a }) else { continue };
            for v in edges.ends[e as usize] {
                let corner = |i: usize| mesh.faces[faces[i] as usize].iter().position(|&x| x == v).unwrap_or(0) + i * 4;
                let (x, y) = (find(&mut root, corner(i)), find(&mut root, corner(j)));
                root[x.max(y)] = x.min(y);
            }
        }
    }
    let mut number: HashMap<usize, usize> = HashMap::new();
    let mut solid: Vec<DVec3> = Vec::new();
    let mut of = vec![[0usize; 4]; faces.len()];
    for (i, &f) in faces.iter().enumerate() {
        for (k, &v) in QuadMesh::corners(&mesh.faces[f as usize]).iter().enumerate() {
            let r = find(&mut root, i * 4 + k);
            of[i][k] = *number.entry(r).or_insert_with(|| {
                solid.push(mesh.points[v as usize].as_dvec3());
                solid.len() - 1
            });
        }
    }
    let count = solid.len();
    let mut bits = Vec::new();
    for (i, &f) in faces.iter().enumerate() {
        let c = of[i];
        let halves: &[[usize; 3]] = if mesh.faces[f as usize][3] == NONE {
            &[[0, 1, 2]]
        } else {
            &[[0, 1, 2], [0, 2, 3], [0, 1, 3], [1, 2, 3]]
        };
        for t in halves {
            let at = t.map(|k| c[k]);
            let [a, b, d] = at.map(|i| solid[i]);
            let x = (b - a).normalize_or_zero();
            let n = (b - a).cross(d - a);
            if n.length() < 1e-14 {
                continue;
            }
            let y = n.normalize().cross(x);
            let own = [DVec2::ZERO, DVec2::new((b - a).dot(x), 0.0), DVec2::new((d - a).dot(x), (d - a).dot(y))];
            // The cotangent opposite to each side, the side from corner k on.
            let weight = [0, 1, 2].map(|k| {
                let (p, q, o) = (own[k], own[(k + 1) % 3], own[(k + 2) % 3]);
                ((p - o).dot(q - o) / (p - o).perp_dot(q - o).abs().max(1e-14)).clamp(0.05, 10.0)
            });
            bits.push(Bit { at, own, weight });
        }
    }
    if bits.is_empty() || count < 3 {
        return None;
    }
    let mut flat = conform(&bits, &solid)?;
    let first = flips(&bits, &flat);
    let kept = flat.clone();
    settle(&bits, &mut flat);
    if flips(&bits, &flat) > first {
        flat = kept;
    }
    let flips = flips(&bits, &flat);
    let stretch = stretch(&bits, &flat);
    let at = of.iter().map(|c| c.map(|i| flat[i].as_vec2())).collect();
    Some(Laid { at, flips, stretch })
}

/// The angles kept as they are (least squares conformal maps).
fn conform(bits: &[Bit], solid: &[DVec3]) -> Option<Vec<DVec2>> {
    let count = solid.len();
    let mut solver = Solver::new(count * 2);
    let mut right = vec![0.0; count * 2];
    for b in bits {
        let area = (b.own[1] - b.own[0]).perp_dot(b.own[2] - b.own[0]).abs().max(1e-14);
        let w = 1.0 / area;
        // Sum over corners of (opposite side) x (corner), as complex numbers, is nothing.
        let side = [0, 1, 2].map(|k| b.own[(k + 2) % 3] - b.own[(k + 1) % 3]);
        let mut re = Vec::with_capacity(6);
        let mut im = Vec::with_capacity(6);
        for k in 0..3 {
            let i = b.at[k] * 2;
            re.extend([(i, side[k].x), (i + 1, -side[k].y)]);
            im.extend([(i, side[k].y), (i + 1, side[k].x)]);
        }
        solver.square(&mut right, &re, 0.0, w);
        solver.square(&mut right, &im, 0.0, w);
    }
    // Two points far apart are held.
    let far = |from: usize| {
        (0..count)
            .max_by(|a, b| solid[*a].distance(solid[from]).total_cmp(&solid[*b].distance(solid[from])))
            .unwrap_or(0)
    };
    let a = far(0);
    let b = far(a);
    let long = solid[a].distance(solid[b]);
    for (i, goal) in [(a * 2, 0.0), (a * 2 + 1, 0.0), (b * 2, long), (b * 2 + 1, 0.0)] {
        solver.square(&mut right, &[(i, 1.0)], goal, 1e4);
    }
    for i in 0..count * 2 {
        solver.add(i, i, 1e-10);
    }
    if !solver.prepare() {
        return None;
    }
    let x = solver.solve(&right);
    let mut flat: Vec<DVec2> = (0..count).map(|i| DVec2::new(x[i * 2], x[i * 2 + 1])).collect();
    // As large as it is on the model.
    let (own, laid) = bits.iter().fold((0.0, 0.0), |(a, b), t| {
        let area = |c: [DVec2; 3]| (c[1] - c[0]).perp_dot(c[2] - c[0]).abs();
        (a + area(t.own), b + area(t.at.map(|i| flat[i])))
    });
    let scale = (own / f64::max(laid, 1e-30)).sqrt();
    if !scale.is_finite() || !flat.iter().all(|p| p.is_finite()) {
        return None;
    }
    flat.iter_mut().for_each(|p| *p *= scale);
    Some(flat)
}

/// Each triangle only turned, not stretched, as far as they agree.
fn settle(bits: &[Bit], flat: &mut [DVec2]) {
    let count = flat.len();
    let mut solver = Solver::new(count);
    for b in bits {
        for k in 0..3 {
            let (i, j, w) = (b.at[k], b.at[(k + 1) % 3], b.weight[k]);
            solver.add(i, i, w);
            solver.add(j, j, w);
            solver.add(i, j, -w);
        }
    }
    solver.add(0, 0, 1.0);
    for i in 0..count {
        solver.add(i, i, 1e-9);
    }
    if !solver.prepare() {
        return;
    }
    for _ in 0..25 {
        let (mut x, mut y) = (vec![0.0; count], vec![0.0; count]);
        for b in bits {
            let (mut dot, mut cross) = (0.0, 0.0);
            for k in 0..3 {
                let o = b.own[(k + 1) % 3] - b.own[k];
                let f = flat[b.at[(k + 1) % 3]] - flat[b.at[k]];
                dot += b.weight[k] * o.dot(f);
                cross += b.weight[k] * o.perp_dot(f);
            }
            let turn = DVec2::new(dot, cross).normalize_or(DVec2::X);
            for k in 0..3 {
                let d = turn.rotate(b.own[(k + 1) % 3] - b.own[k]) * b.weight[k];
                let (i, j) = (b.at[k], b.at[(k + 1) % 3]);
                (x[j], y[j]) = (x[j] + d.x, y[j] + d.y);
                (x[i], y[i]) = (x[i] - d.x, y[i] - d.y);
            }
        }
        let (x, y) = (solver.solve(&x), solver.solve(&y));
        for i in 0..count {
            flat[i] = DVec2::new(x[i], y[i]);
        }
    }
}

fn flips(bits: &[Bit], flat: &[DVec2]) -> usize {
    bits.iter()
        .filter(|b| {
            let c = b.at.map(|i| flat[i]);
            (c[1] - c[0]).perp_dot(c[2] - c[0]) <= 0.0
        })
        .count()
}

/// How far the two sizes of each triangle are from 1, on average.
fn stretch(bits: &[Bit], flat: &[DVec2]) -> f32 {
    let (mut sum, mut whole) = (0.0, 0.0);
    for b in bits {
        let c = b.at.map(|i| flat[i]);
        let (e, f) = (b.own[1], b.own[2]);
        let det = e.perp_dot(f);
        let (u, v) = (c[1] - c[0], c[2] - c[0]);
        let dx = u / e.x.max(1e-14);
        let dy = (v - dx * f.x) / f.y.max(1e-14);
        let (p, q) = ((dx.x + dy.y) / 2.0, (dx.y - dy.x) / 2.0);
        let (r, s) = ((dx.x - dy.y) / 2.0, (dx.y + dy.x) / 2.0);
        let (large, small) = (p.hypot(q) + r.hypot(s), (p.hypot(q) - r.hypot(s)).abs());
        let off = (large.max(1e-6).ln().abs()).max(small.max(1e-6).ln().abs());
        sum += off * det.abs();
        whole += det.abs();
    }
    (sum / f64::max(whole, 1e-30)) as f32
}
