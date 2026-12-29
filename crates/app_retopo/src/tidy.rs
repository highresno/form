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
