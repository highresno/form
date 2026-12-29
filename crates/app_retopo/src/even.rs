//! The model with even triangles, small enough for the quads that will be laid over it.

use crate::surf::{Surf, next, prev};
use app_mesh::{Bvh, NONE};
use glam::{DVec3, Vec3};
use rayon::prelude::*;

/// The surface it must stay on.
pub struct Ground<'a> {
    pub tree: &'a Bvh,
    pub points: &'a [Vec3],
    pub triangles: &'a [[u32; 3]],
    /// How long edges should be, at every point of the surface.
    pub size: Vec<f32>,
}

impl Ground<'_> {
    fn land(&self, p: DVec3) -> Option<(DVec3, f64)> {
        let near = self.tree.nearest(p.as_vec3())?;
        let t = self.triangles[near.triangle as usize];
        let size = (0..3).map(|i| self.size[t[i] as usize] * near.weights[i]).sum::<f32>();
        Some((near.point.as_dvec3(), f64::from(size)))
    }
}

/// For every point how long the edges should be: shorter where it bends.
pub fn sizes(s: &Surf, longest: f64, shortest: f64, part_of_radius: f64) -> Vec<f64> {
    // Thin triangles know nothing about how the surface lies, so they are not asked.
    let normals = crate::field::Bend::new(s, 0).normals;
    let mut bend = vec![0f64; s.p.len()];
    for h in 0..s.twin.len() as u32 {
        let (f, n) = (h as usize / 3, next(h));
        let long = s.length(h);
        if long < shortest * 0.02 || s.cross(f).length() < 0.05 * long * long {
            continue;
        }
        let turn = normals[f][h as usize % 3].distance(normals[f][n as usize % 3]);
        let k = (turn - 1e-3).max(0.0) / long;
        for v in [s.from(h), s.to(h)] {
            bend[v as usize] = bend[v as usize].max(k);
        }
    }
    let mut size: Vec<f64> = bend.iter().map(|k| (part_of_radius / k.max(1e-9)).clamp(shortest, longest)).collect();
    // Never much larger than the neighbours.
    for _ in 0..12 {
        size = (0..s.p.len() as u32)
            .into_par_iter()
            .map(|v| {
                let near = s.ring(v).into_iter().map(|o| size[o as usize] + 0.35 * s.at(o).distance(s.at(v)));
                near.fold(size[v as usize], f64::min)
            })
            .collect();
    }
    size
}

fn wanted(s: &Surf, h: u32) -> f64 {
    (s.size[s.from(h) as usize] + s.size[s.to(h) as usize]) / 2.0
}

pub fn even_out(s: &mut Surf, ground: &Ground<'_>, rounds: usize) {
    for round in 0..rounds {
        for _ in 0..if round == 0 { 24 } else { 4 } {
            let before = s.f.len();
            let mut long: Vec<(f64, u32)> = (0..s.twin.len() as u32)
                .filter(|&h| !s.is_dead(h as usize / 3) && (s.twin[h as usize] == NONE || s.twin[h as usize] > h))
                .map(|h| (s.length(h) / wanted(s, h), h))
                .filter(|(l, _)| *l > 1.4)
                .collect();
            long.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
            // The longest first, and of the others only those that are about as long.
            let least = long.first().map_or(0.0, |l| l.0 * 0.5);
            for (_, h) in long.into_iter().take_while(|(l, _)| *l > least) {
                s.split(h, 0.5);
            }
            s.flip_all();
            if (s.f.len() - before) * 100 < before {
                break;
            }
        }
        shorten(s, ground);
        s.compact();
        s.flip_all();
        smooth(s, ground);
        s.flip_all();
    }
}

/// Takes the short edges away, the shortest first, and never two beside each other at once.
fn shorten(s: &mut Surf, ground: &Ground<'_>) {
    let part = |s: &Surf, h: u32| s.length(h) / wanted(s, h);
    let lives = |s: &Surf, h: u32| !s.is_dead(h as usize / 3) && (s.twin[h as usize] == NONE || s.twin[h as usize] > h);
    for _ in 0..40 {
        let mut short: Vec<(f64, u32)> = (0..s.twin.len() as u32)
            .filter(|&h| lives(s, h))
            .map(|h| (part(s, h), h))
            .filter(|(p, _)| *p < 0.72)
            .collect();
        if short.is_empty() {
            return;
        }
        short.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        // The shorter half, or all when there are few.
        let until = short[(short.len() * 2 / 3).min(short.len() - 1)].0.max(0.3);
        let mut touched = vec![false; s.p.len()];
        let mut count = 0;
        for &(p, h) in short.iter().take_while(|(p, _)| *p <= until) {
            if s.is_dead(h as usize / 3) {
                continue;
            }
            let g = s.twin[h as usize];
            for e in [h, g].into_iter().filter(|&e| e != NONE) {
                let (a, b) = (s.from(e), s.to(e));
                if touched[a as usize] || touched[b as usize] {
                    continue;
                }
                let grows = s.ring(a).iter().any(|&o| {
                    o != b && s.at(o).distance(s.at(b)) > 1.35 * (s.size[o as usize] + s.size[b as usize]) / 2.0
                });
                if grows && p > 0.1 {
                    continue;
                }
                let ring = s.ring(a);
                if s.collapse(e) {
                    ring.iter().for_each(|&o| touched[o as usize] = true);
                    count += 1;
                    break;
                }
            }
        }
        if count * 400 < s.p.len() {
            return;
        }
        s.compact();
        s.flip_all();
        smooth(s, ground);
    }
}

fn smooth(s: &mut Surf, ground: &Ground<'_>) {
    let normals = s.point_normals();
    let moved: Vec<(DVec3, f64)> = (0..s.p.len() as u32)
        .into_par_iter()
        .map(|v| {
            let here = s.at(v);
            let keep = (here, s.size[v as usize]);
            if s.corner[v as usize] {
                return keep;
            }
            let ends = s.sharp_ends(v);
            if let [a, b] = ends[..] {
                // Along its own edge only.
                let (pa, pb) = (s.at(a), s.at(b));
                let (la, lb) = (pa.distance(here), pb.distance(here));
                let far = (lb - la) / 2.0 * 0.7;
                let (end, long) = if far > 0.0 { (pb, lb) } else { (pa, la) };
                return (here.lerp(end, (far.abs() / long.max(1e-12)).min(0.5)), keep.1);
            }
            if !ends.is_empty() {
                return keep;
            }
            let (mut sum, mut weight) = (DVec3::ZERO, 0.0);
            for h in s.fan(v) {
                let f = h as usize / 3;
                let area = s.cross(f).length();
                sum += s.f[f].map(|i| s.at(i)).iter().sum::<DVec3>() / 3.0 * area;
                weight += area;
            }
            if weight <= 0.0 {
                return keep;
            }
            let n = normals[v as usize];
            let mut to = sum / weight - here;
            to -= n * n.dot(to);
            ground.land(here + to * 0.8).map_or(keep, |(p, size)| {
                let far = p.distance(here) > 2.0 * s.size[v as usize];
                if far { keep } else { (p, size) }
            })
        })
        .collect();
    let before = s.p.clone();
    for (v, (p, size)) in moved.into_iter().enumerate() {
        s.p[v] = p;
        s.size[v] = size;
    }
    // Nothing may turn over.
    for _ in 0..3 {
        let turned: Vec<u32> = (0..s.f.len())
            .into_par_iter()
            .filter(|&f| {
                let round = |[x, y, z]: [DVec3; 3]| {
                    let long = x.distance_squared(y).max(y.distance_squared(z)).max(z.distance_squared(x));
                    (y - x).cross(z - x).dot(s.side[f]) / long.max(1e-300)
                };
                let new = round(s.f[f].map(|v| s.at(v)));
                let is_over = s.side[f].dot(s.cross(f)) < 0.5 * s.cross(f).length();
                (is_over || new < 0.1) && new < round(s.f[f].map(|v| before[v as usize])) - 1e-9
            })
            .flat_map_iter(|f| s.f[f])
            .collect();
        if turned.is_empty() {
            break;
        }
        turned.into_iter().for_each(|v| s.p[v as usize] = before[v as usize]);
    }
    s.side = (0..s.f.len())
        .into_par_iter()
        .map(|f| {
            let c = s.cross(f);
            let [a, b, d] = s.f[f].map(|v| s.at(v));
            let long = a.distance_squared(b).max(b.distance_squared(d)).max(d.distance_squared(a));
            if s.side[f].dot(c) > 0.5 * c.length() && c.length() > 0.02 * long { c.normalize() } else { s.side[f] }
        })
        .collect();
}
