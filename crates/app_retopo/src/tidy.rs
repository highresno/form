//! Puts the result in order: no points with only two quads, evenly spread, and lying on the model.

use crate::pull::{Hold, Pulled};
use app_mesh::{Bvh, NONE, QuadMesh};
use glam::{DVec3, Vec3};
use rayon::prelude::*;
use std::collections::HashMap;

/// Two quads around one point become one, two triangles side by side become a quad.
pub fn join_up(out: &mut Pulled) {
    for _ in 0..20 {
        let mut around: Vec<Vec<u32>> = vec![Vec::new(); out.points.len()];
        let mut rim: HashMap<(u32, u32), u32> = HashMap::new();
        for (f, face) in out.faces.iter().enumerate() {
            let c = QuadMesh::corners(face);
            for i in 0..c.len() {
                around[c[i] as usize].push(f as u32);
                rim.insert((c[i], c[(i + 1) % c.len()]), f as u32);
            }
        }
        let mut dead = vec![false; out.faces.len()];
        let mut count = 0;
        for v in 0..out.points.len() as u32 {
            let [f, g] = around[v as usize][..] else { continue };
            let (f, g) = (f as usize, g as usize);
            if dead[f] || dead[g] || f == g || out.hold[v as usize] == Hold::Corner {
                continue;
            }
            let (a, b) = (out.faces[f], out.faces[g]);
            if a[3] == NONE || b[3] == NONE {
                continue;
            }
            let (Some(i), Some(j)) = (a.iter().position(|&x| x == v), b.iter().position(|&x| x == v)) else { continue };
            let (p, q) = ([a[(i + 1) % 4], a[(i + 2) % 4], a[(i + 3) % 4]], b[(j + 2) % 4]);
            // All the way around, not two quads at a rim.
            if b[(j + 1) % 4] != p[2] || b[(j + 3) % 4] != p[0] {
                continue;
            }
            dead[g] = true;
            count += 1;
            // The same three points twice: nothing is left between them.
            if q == p[1] { dead[f] = true } else { out.faces[f] = [p[0], p[1], p[2], q] }
        }
        for f in 0..out.faces.len() {
            let [a, b, c, NONE] = out.faces[f] else { continue };
            if dead[f] {
                continue;
            }
            for (x, y, z) in [(a, b, c), (b, c, a), (c, a, b)] {
                let Some(&g) = rim.get(&(y, x)) else { continue };
                let g = g as usize;
                if g == f || dead[g] || out.faces[g][3] != NONE {
                    continue;
                }
                let Some(&w) = out.faces[g][..3].iter().find(|&&w| w != x && w != y) else { continue };
                if w == z {
                    dead[g] = true;
                    dead[f] = true;
                } else {
                    out.faces[f] = [x, w, y, z];
                    dead[g] = true;
                }
                count += 1;
                break;
            }
        }
        let mut f = 0;
        out.faces.retain(|_| {
            f += 1;
            !dead[f - 1]
        });
        if count == 0 {
            break;
        }
    }
}

/// Two triangles that are apart walk towards each other through the quads between them and become one quad.
pub fn pair_triangles(out: &mut Pulled) {
    for _ in 0..200 {
        let mut side: HashMap<(u32, u32), u32> = HashMap::new();
        for (f, face) in out.faces.iter().enumerate() {
            let c = QuadMesh::corners(face);
            (0..c.len()).for_each(|i| {
                side.insert((c[i], c[(i + 1) % c.len()]), f as u32);
            });
        }
        let is_triangle = |f: usize| out.faces[f][3] == NONE;
        // The shortest way from one triangle to another.
        let mut best: Option<Vec<usize>> = None;
        for start in (0..out.faces.len()).filter(|&f| is_triangle(f)) {
            let mut from = HashMap::from([(start, start)]);
            let mut queue = std::collections::VecDeque::from([start]);
            while let Some(f) = queue.pop_front() {
                if f != start && is_triangle(f) {
                    let mut way = vec![f];
                    while way.last() != Some(&start) {
                        way.push(from[&way[way.len() - 1]]);
                    }
                    if best.as_ref().is_none_or(|b| way.len() < b.len()) {
                        way.reverse();
                        best = Some(way);
                    }
                    break;
                }
                let c = QuadMesh::corners(&out.faces[f]);
                for i in 0..c.len() {
                    let Some(&g) = side.get(&(c[(i + 1) % c.len()], c[i])) else { continue };
                    if let std::collections::hash_map::Entry::Vacant(e) = from.entry(g as usize) {
                        e.insert(f);
                        queue.push_back(g as usize);
                    }
                }
            }
        }
        let Some(way) = best else { return };
        for step in way.windows(2) {
            let (f, g) = (step[0], step[1]);
            let [a, b, c, _] = out.faces[f];
            if out.faces[g][3] == NONE {
                break;
            }
            // The next triangle on the way, to know which side to leave by.
            let after = way.iter().position(|&w| w == g).and_then(|i| way.get(i + 1)).copied();
            let shared = [(a, b, c), (b, c, a), (c, a, b)].into_iter().find(|&(x, y, _)| {
                let q = out.faces[g];
                (0..4).any(|i| q[i] == y && q[(i + 1) % 4] == x)
            });
            let (Some((x, y, z)), Some(after)) = (shared, after) else { return };
            let i = out.faces[g].iter().position(|&v| v == y).unwrap_or(0);
            let (p, q) = (out.faces[g][(i + 2) % 4], out.faces[g][(i + 3) % 4]);
            let next = QuadMesh::corners(&out.faces[after]).to_vec();
            let leaves = |t: &[u32; 3]| {
                (0..3).any(|i| {
                    let (u, v) = (t[i], t[(i + 1) % 3]);
                    (0..next.len()).any(|k| next[k] == v && next[(k + 1) % next.len()] == u)
                })
            };
            // Five corners in a ring: z x p q y. One is cut off as the new triangle.
            let ring = [z, x, p, q, y];
            let cut = (0..5)
                .map(|k| {
                    let at = |o: usize| ring[(k + o) % 5];
                    ([at(0), at(1), at(2)], [at(0), at(2), at(3), at(4)])
                })
                .filter(|(t, _)| leaves(t))
                .max_by(|a, b| shape(out, &a.0, &a.1).total_cmp(&shape(out, &b.0, &b.1)));
            let Some((t, r)) = cut else { return };
            out.faces[f] = r;
            out.faces[g] = [t[0], t[1], t[2], NONE];
        }
        join_up(out);
    }
}

/// How square the worst corner is.
fn shape(out: &Pulled, triangle: &[u32; 3], quad: &[u32; 4]) -> f64 {
    let least = |c: &[u32]| {
        let n = c.len();
        (0..n)
            .map(|i| {
                let [a, b, d] = [(i + n - 1) % n, i, (i + 1) % n].map(|k| out.points[c[k] as usize]);
                (b - a).normalize_or_zero().cross((d - b).normalize_or_zero()).length()
            })
            .fold(1.0, f64::min)
    };
    least(quad) + 0.5 * least(triangle)
}

/// Spreads the free points evenly and lays them on the model again.
pub fn relax(out: &mut Pulled, tree: &Bvh, rounds: usize) {
    let mut near: Vec<Vec<u32>> = vec![Vec::new(); out.points.len()];
    for face in &out.faces {
        let c = QuadMesh::corners(face);
        for i in 0..c.len() {
            for (a, b) in [(c[i], c[(i + 1) % c.len()]), (c[(i + 1) % c.len()], c[i])] {
                if !near[a as usize].contains(&b) {
                    near[a as usize].push(b);
                }
            }
        }
    }
    for _ in 0..rounds {
        out.points = (0..out.points.len())
            .into_par_iter()
            .map(|v| {
                let here = out.points[v];
                if out.hold[v] != Hold::Free || near[v].is_empty() {
                    return here;
                }
                let sum: DVec3 = near[v].iter().map(|&o| out.points[o as usize]).sum();
                on(tree, here.lerp(sum / near[v].len() as f64, 0.35))
            })
            .collect();
    }
}

pub fn on(tree: &Bvh, p: DVec3) -> DVec3 {
    tree.nearest(p.as_vec3()).map_or(p, |n| n.point.as_dvec3())
}

pub fn finish(out: Pulled, part: u32) -> QuadMesh {
    let points: Vec<Vec3> = out.points.iter().map(|p| p.as_vec3()).collect();
    let mut mesh = QuadMesh { part: vec![part; out.faces.len()], points, faces: out.faces };
    mesh.compact();
    mesh
}
