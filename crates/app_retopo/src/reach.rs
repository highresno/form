//! How large the quads are, along each of the two directions: smaller where it bends, and always a whole number of them
//! between two sharp edges.

use crate::field::{Bend, Field};
use crate::surf::Surf;
use app_mesh::NONE;
use glam::{DVec2, DVec3};
use rayon::prelude::*;
use std::f64::consts::TAU;

/// From the middle of a triangle straight on over the surface. How far to the first sharp edge.
fn to_edge(s: &Surf, base: &[[DVec3; 2]], face: usize, along: DVec3, farthest: f64) -> Option<f64> {
    let mut f = face;
    let mut p = s.f[f].map(|v| s.at(v)).iter().sum::<DVec3>() / 3.0;
    let mut d = along;
    let mut gone = 0.0;
    let mut came = NONE;
    for _ in 0..400 {
        let [x, y] = base[f];
        let flat = |q: DVec3| DVec2::new((q - p).dot(x), (q - p).dot(y));
        let dir = DVec2::new(d.dot(x), d.dot(y)).normalize_or_zero();
        let mut best: Option<(f64, u32)> = None;
        for h in f as u32 * 3..f as u32 * 3 + 3 {
            if h == came {
                continue;
            }
            let (a, b) = (flat(s.at(s.from(h))), flat(s.at(s.to(h))));
            let e = b - a;
            // Leaving over this edge: it runs to the left.
            let det = dir.perp_dot(e);
            if det <= 1e-15 {
                continue;
            }
            let t = a.perp_dot(e) / det;
            if t > -1e-9 && best.is_none_or(|(least, _)| t < least) {
                best = Some((t.max(0.0), h));
            }
        }
        let (t, h) = best?;
        gone += t;
        if s.sharp[h as usize] {
            // Only one that lies across.
            let e = (s.at(s.to(h)) - s.at(s.from(h))).normalize_or_zero();
            return (e.dot((x * dir.x + y * dir.y).normalize_or_zero()).abs() < 0.6).then_some(gone);
        }
        let g = s.twin[h as usize];
        if g == NONE || gone > farthest {
            return None;
        }
        p += (x * dir.x + y * dir.y) * t;
        // Turned with the surface around the edge.
        let e = (s.at(s.to(h)) - s.at(s.from(h))).normalize_or_zero();
        let dir3 = x * dir.x + y * dir.y;
        let (n1, n2) = (s.normal(f), s.normal(g as usize / 3));
        d = e * dir3.dot(e) + n2.cross(e) * dir3.dot(n1.cross(e));
        f = g as usize / 3;
        came = g;
    }
    None
}

pub struct Wishes {
    /// How many quads he wants.
    pub count: f64,
    /// How many quads go around something round, at least.
    pub around: f64,
    /// Finer or coarser here, by triangle: 2 is twice as many along each side.
    pub finer: Option<Vec<f64>>,
}

/// The length of a quad along each direction of the cross, for every triangle.
pub fn reach(s: &Surf, field: &Field, bend: &Bend, wishes: &Wishes) -> Vec<[f64; 2]> {
    let count = s.f.len();
    let area: Vec<f64> = (0..count).map(|f| s.cross(f).length() / 2.0).collect();
    let whole: f64 = area.iter().sum();
    let first = (whole / wishes.count.max(1.0)).sqrt();
    let bends: Vec<[f64; 2]> = (0..count)
        .into_par_iter()
        .map(|f| {
            let [a, b, c] = bend.form(s, &field.base, f);
            let (sin, cos) = field.angle[f].sin_cos();
            let along = |x: f64, y: f64| (a * x * x + 2.0 * b * x * y + c * y * y).abs();
            [along(cos, sin), along(-sin, cos)]
        })
        .collect();
    let bends = even(s, field, bends, 3);
    let far = first * 6.0;
    let widths: Vec<[Option<f64>; 2]> = (0..count)
        .into_par_iter()
        .map(|f| {
            [0u8, 1].map(|k| {
                let a = to_edge(s, &field.base, f, field.axis(f, k), far)?;
                Some(a + to_edge(s, &field.base, f, field.axis(f, k + 2), far)?)
            })
        })
        .collect();
    let finer = |f: usize| wishes.finer.as_ref().map_or(1.0, |w| w[f].max(0.05));
    let at = |h: f64| -> Vec<[f64; 2]> {
        (0..count)
            .map(|f| {
                [0, 1].map(|k| {
                    let own = h / finer(f);
                    let round = TAU / wishes.around.max(3.0) / bends[f][k].max(1e-9);
                    let wanted = own.min(round).max(own * 0.06);
                    match widths[f][k] {
                        Some(w) => w / (w / wanted).round().max(1.0),
                        None => wanted,
                    }
                })
            })
            .collect()
    };
    // The length that gives as many quads as he wants.
    let quads = |sizes: &[[f64; 2]]| -> f64 { sizes.iter().zip(&area).map(|(s, a)| a / (s[0] * s[1])).sum() };
    let (mut low, mut high) = (first * 0.25, first * 8.0);
    for _ in 0..24 {
        let mid = (low * high).sqrt();
        if quads(&at(mid)) > wishes.count { low = mid } else { high = mid }
    }
    let sizes = at((low * high).sqrt());
    let logs = sizes.iter().map(|s| s.map(f64::ln)).collect();
    even(s, field, logs, 4).into_iter().map(|s| s.map(f64::exp)).collect()
}

/// Every pair becomes more like those beside it, the directions kept apart.
fn even(s: &Surf, field: &Field, mut pairs: Vec<[f64; 2]>, rounds: usize) -> Vec<[f64; 2]> {
    for _ in 0..rounds {
        pairs = (0..s.f.len())
            .into_par_iter()
            .map(|f| {
                let (mut sum, mut weight) = (pairs[f], 1.0);
                for h in f as u32 * 3..f as u32 * 3 + 3 {
                    let g = s.twin[h as usize];
                    if g == NONE || s.sharp[h as usize] {
                        continue;
                    }
                    let other = pairs[g as usize / 3];
                    let odd = field.turns(s, h) % 2 == 1;
                    sum[0] += other[usize::from(odd)];
                    sum[1] += other[usize::from(!odd)];
                    weight += 1.0;
                }
                sum.map(|x| x / weight)
            })
            .collect();
    }
    pairs
}
