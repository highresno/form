//! Symmetry: one side is made, and the other is its mirror image.

use app_mesh::{NONE, QuadMesh};
use glam::Vec3;
use std::collections::HashMap;

/// What lies on the plus side of the plane. New points are made where the plane goes through.
pub fn half(points: &[Vec3], triangles: &[[u32; 3]], axis: usize, at: f32, near: f32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let mut points = points.to_vec();
    // What nearly lies on the plane is put on it.
    points.iter_mut().filter(|p| (p[axis] - at).abs() < near).for_each(|p| p[axis] = at);
    let mut made: HashMap<[u32; 2], u32> = HashMap::new();
    let mut out = Vec::with_capacity(triangles.len());
    for t in triangles {
        let side = t.map(|i| points[i as usize][axis] - at);
        if side.iter().all(|s| *s <= 0.0) {
            continue;
        }
        if side.iter().all(|s| *s >= 0.0) {
            out.push(*t);
            continue;
        }
        let mut ring: Vec<u32> = Vec::with_capacity(4);
        for i in 0..3 {
            let j = (i + 1) % 3;
            if side[i] >= 0.0 {
                ring.push(t[i]);
            }
            if side[i] * side[j] < 0.0 {
                let key = [t[i].min(t[j]), t[i].max(t[j])];
                ring.push(*made.entry(key).or_insert_with(|| {
                    let [a, b] = key.map(|i| points[i as usize]);
                    let mut p = a.lerp(b, (at - a[axis]) / (b[axis] - a[axis]));
                    p[axis] = at;
                    points.push(p);
                    points.len() as u32 - 1
                }));
            }
        }
        for k in 2..ring.len() {
            out.push([ring[0], ring[k - 1], ring[k]]);
        }
    }
    (points, out)
}

/// Adds the mirror image, joined along the plane.
pub fn double(mesh: &mut QuadMesh, axis: usize, at: f32, near: f32) {
    let count = mesh.points.len();
    let edges = mesh.edges();
    let mut is_rim = vec![false; count];
    for (ends, faces) in edges.ends.iter().zip(&edges.faces) {
        if faces[1] == NONE {
            ends.iter().for_each(|&i| is_rim[i as usize] = true);
        }
    }
    let other: Vec<u32> = (0..count)
        .map(|i| {
            if is_rim[i] && (mesh.points[i][axis] - at).abs() < near {
                mesh.points[i][axis] = at;
                return i as u32;
            }
            let mut p = mesh.points[i];
            p[axis] = 2.0 * at - p[axis];
            mesh.points.push(p);
            mesh.points.len() as u32 - 1
        })
        .collect();
    for f in 0..mesh.faces.len() {
        let mut turned: Vec<u32> = QuadMesh::corners(&mesh.faces[f]).iter().rev().map(|&i| other[i as usize]).collect();
        turned.resize(4, NONE);
        mesh.faces.push([turned[0], turned[1], turned[2], turned[3]]);
        mesh.part.push(mesh.part[f]);
    }
}
