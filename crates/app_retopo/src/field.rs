//! Which way the quads run: a cross on every triangle, along sharp edges and guides, along the bends, even in between.

use crate::surf::{Surf, prev};
use crate::solve::Solver;
use app_mesh::NONE;
use glam::{DVec2, DVec3};
use rayon::prelude::*;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

pub struct Field {
    /// The two directions in the plane of each triangle, and the angle of the cross to the first.
    pub base: Vec<[DVec3; 2]>,
    pub angle: Vec<f64>,
}

/// He wants the quads to run this way here.
#[derive(Clone, Copy, Debug)]
pub struct Pull {
    pub face: u32,
    pub along: DVec3,
    pub strength: f64,
}

/// How much and which way the surface turns inside each triangle, from the normals at its corners.
pub struct Bend {
    pub normals: Vec<[DVec3; 3]>,
}

impl Bend {
    /// `rounds` evens the normals out, so that small details do not decide.
    pub fn new(s: &Surf, rounds: usize) -> Self {
        let flat: Vec<DVec3> = (0..s.f.len()).map(|f| s.cross(f)).collect();
        let mut normals = vec![[DVec3::Z; 3]; s.f.len()];
        for v in 0..s.p.len() as u32 {
            for group in smooth_groups(s, v) {
                let sum: DVec3 = group.iter().map(|&h| flat[h as usize / 3]).sum();
                let n = sum.normalize_or_zero();
                group.iter().for_each(|&h| normals[h as usize / 3][h as usize % 3] = n);
            }
        }
        for _ in 0..rounds {
            let faces: Vec<DVec3> =
                (0..s.f.len()).map(|f| normals[f].iter().sum::<DVec3>() * flat[f].length()).collect();
            for v in 0..s.p.len() as u32 {
                for group in smooth_groups(s, v) {
                    let sum: DVec3 = group.iter().map(|&h| faces[h as usize / 3]).sum();
                    let n = sum.normalize_or_zero();
                    group.iter().for_each(|&h| normals[h as usize / 3][h as usize % 3] = n);
                }
            }
        }
        Self { normals }
    }

    /// The bend along `a` seen from `b`: the change of the normal, one over a length.
    pub fn form(&self, s: &Surf, base: &[[DVec3; 2]], f: usize) -> [f64; 3] {
        let [a, b, c] = s.f[f].map(|v| s.at(v));
        let [x, y] = base[f];
        let (e1, e2) = (b - a, c - a);
        let (d1, d2) = (self.normals[f][1] - self.normals[f][0], self.normals[f][2] - self.normals[f][0]);
        let (u, v) = (DVec2::new(e1.dot(x), e1.dot(y)), DVec2::new(e2.dot(x), e2.dot(y)));
        let det = u.perp_dot(v);
        if det.abs() < 1e-30 {
            return [0.0; 3];
        }
        let column = |axis: DVec3| {
            let (p, q) = (d1.dot(axis), d2.dot(axis));
            DVec2::new(p * v.y - q * u.y, q * u.x - p * v.x) / det
        };
        let (gx, gy) = (column(x), column(y));
        [gx.x, (gx.y + gy.x) / 2.0, gy.y]
    }
}

/// The corners around a point, apart where a sharp edge goes through.
pub fn smooth_groups(s: &Surf, v: u32) -> Vec<Vec<u32>> {
    let fan = s.fan(v);
    let mut groups: Vec<Vec<u32>> = Vec::new();
    for (i, &h) in fan.iter().enumerate() {
        if i == 0 || s.sharp[h as usize] {
            groups.push(Vec::new());
        }
        if let Some(last) = groups.last_mut() {
            last.push(h);
        }
    }
    // All the way around, and the first edge is not sharp: the last belongs to the first.
    if groups.len() > 1 && !s.sharp[fan[0] as usize] && s.twin[fan[0] as usize] != NONE {
        let last = groups.pop().unwrap_or_default();
        groups[0].extend(last);
    }
    groups
}

/// The angle of an edge in the plane of its triangle.
pub fn edge_angle(s: &Surf, base: &[[DVec3; 2]], h: u32) -> f64 {
    let d = s.at(s.to(h)) - s.at(s.from(h));
    let [x, y] = base[h as usize / 3];
    d.dot(y).atan2(d.dot(x))
}

/// What an angle in the triangle of `h` is in the triangle on the other side.
pub fn carry(s: &Surf, base: &[[DVec3; 2]], h: u32) -> f64 {
    let g = s.twin[h as usize];
    edge_angle(s, base, g) + PI - edge_angle(s, base, h)
}

pub fn grow(s: &Surf, bend: &Bend, pulls: &[Pull], length: f64) -> Field {
    let count = s.f.len();
    let base: Vec<[DVec3; 2]> = (0..count)
        .map(|f| {
            let n = s.normal(f);
            let x = (s.at(s.f[f][1]) - s.at(s.f[f][0])).normalize_or(DVec3::X);
            [x, n.cross(x)]
        })
        .collect();
    let mut wish = vec![DVec2::ZERO; count];
    let mut force = vec![1e-6; count];
    let four = |angle: f64| DVec2::from_angle(4.0 * angle);
    for f in 0..count {
        let [a, b, c] = bend.form(s, &base, f);
        let (half, off) = ((a - c) / 2.0, b);
        let uneven = half.hypot(off) * 2.0 * length;
        let along = off.atan2(half) / 2.0;
        let w = 0.06 * uneven.min(1.0).powi(2);
        wish[f] += four(along) * w;
        force[f] += w;
        for h in f as u32 * 3..f as u32 * 3 + 3 {
            if s.sharp[h as usize] {
                wish[f] += four(edge_angle(s, &base, h)) * 200.0;
                force[f] += 200.0;
            }
        }
    }
    for p in pulls {
        let [x, y] = base[p.face as usize];
        let angle = p.along.dot(y).atan2(p.along.dot(x));
        wish[p.face as usize] += four(angle) * p.strength;
        force[p.face as usize] += p.strength;
    }
    let mut solver = Solver::new(count * 2);
    let areas: Vec<f64> = (0..count).map(|f| s.cross(f).length() / 2.0).collect();
    let even = areas.iter().sum::<f64>() / count.max(1) as f64;
    let pace = 0.02;
    for f in 0..count {
        let own = force[f] + pace * areas[f] / even;
        solver.add(f * 2, f * 2, own);
        solver.add(f * 2 + 1, f * 2 + 1, own);
        for h in f as u32 * 3..f as u32 * 3 + 3 {
            let g = s.twin[h as usize];
            if g == NONE || g < h {
                continue;
            }
            let o = g as usize / 3;
            // Over a sharp edge the surfaces know little of each other.
            let loose = if s.sharp[h as usize] { 0.02 } else { 1.0 };
            let w = loose * (s.length(h).powi(2) * 1.5 / (areas[f] + areas[o]).max(1e-30)).min(20.0);
            let r = four(carry(s, &base, h));
            for k in 0..2 {
                solver.add(f * 2 + k, f * 2 + k, w);
                solver.add(o * 2 + k, o * 2 + k, w);
            }
            // z_o = r z_f
            solver.add(o * 2, f * 2, -w * r.x);
            solver.add(o * 2, f * 2 + 1, w * r.y);
            solver.add(o * 2 + 1, f * 2, -w * r.y);
            solver.add(o * 2 + 1, f * 2 + 1, -w * r.x);
        }
    }
    let mut z = vec![DVec2::ZERO; count];
    let bad = (0..count).filter(|&f| !wish[f].is_finite() || !force[f].is_finite() || !(areas[f] > 0.0)).count();
    let ready = solver.prepare();
    log::debug!("field: {bad} bad, ready {ready}, {:?}", (0..count).filter(|&f| !wish[f].is_finite() || !(areas[f] > 0.0)).take(3).map(|f| (wish[f], force[f], areas[f], bend.normals[f], bend.form(s, &base, f))).collect::<Vec<_>>());
    if ready {
        for _ in 0..12 {
            let mut right = vec![0.0; count * 2];
            for f in 0..count {
                let r = wish[f] + z[f].normalize_or_zero() * pace * areas[f] / even;
                (right[f * 2], right[f * 2 + 1]) = (r.x, r.y);
            }
            let x = solver.solve(&right);
            z.par_iter_mut().enumerate().for_each(|(f, z)| *z = DVec2::new(x[f * 2], x[f * 2 + 1]));
        }
    }
    let angle = z.iter().map(|z| z.y.atan2(z.x) / 4.0).collect();
    Field { base, angle }
}

impl Field {
    pub fn axis(&self, f: usize, turn: u8) -> DVec3 {
        let a = self.angle[f] + f64::from(turn) * FRAC_PI_2;
        self.base[f][0] * a.cos() + self.base[f][1] * a.sin()
    }

    /// How many quarter turns the cross here is ahead of the cross on the other side of `h`.
    pub fn turns(&self, s: &Surf, h: u32) -> u8 {
        let (f, g) = (h as usize / 3, s.twin[h as usize] as usize / 3);
        let ahead = self.angle[f] + carry(s, &self.base, h) - self.angle[g];
        ((ahead / FRAC_PI_2).round() as i64).rem_euclid(4) as u8
    }

    /// Points inside the surface around which the cross turns: where three or five quads meet.
    pub fn odd_points(&self, s: &Surf) -> Vec<bool> {
        (0..s.p.len() as u32)
            .map(|v| {
                let fan = s.fan(v);
                if fan.is_empty() || fan.iter().any(|&h| s.twin[h as usize] == NONE || s.twin[prev(h) as usize] == NONE) {
                    return false;
                }
                fan.iter().map(|&h| u32::from(self.turns(s, h))).sum::<u32>() % 4 != 0
            })
            .collect()
    }
}

/// The nearest of the four directions to an angle, 0 to 3, and how far it is.
pub fn nearest_turn(angle: f64) -> (u8, f64) {
    let a = angle.rem_euclid(TAU);
    let turn = (a / FRAC_PI_2).round();
    ((turn as i64).rem_euclid(4) as u8, a - turn * FRAC_PI_2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_tube_has_no_odd_points() {
        let (n, m) = (24u32, 10u32);
        let mut p = Vec::new();
        for j in 0..=m {
            for i in 0..n {
                let a = (f64::from(i) + f64::from(j) * 0.5) / f64::from(n) * TAU;
                p.push(DVec3::new(a.cos(), a.sin(), f64::from(j) * 0.22));
            }
        }
        let mut f = Vec::new();
        for j in 0..m {
            for i in 0..n {
                let at = |i: u32, j: u32| j * n + i % n;
                f.push([at(i, j), at(i + 1, j), at(i, j + 1)]);
                f.push([at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
            }
        }
        let mut s = Surf::new(p, f);
        s.find_sharp(35.0);
        s.find_corners(0.1);
        assert_eq!(s.fault(), None);
        let bend = Bend::new(&s, 1);
        let field = grow(&s, &bend, &[], 0.3);
        assert_eq!(field.odd_points(&s).iter().filter(|o| **o).count(), 0);
        for f in 0..s.f.len() {
            let up = field.axis(f, 0).z.abs();
            assert!(!(0.05..0.95).contains(&up), "{f}: {up}");
        }
    }
}
