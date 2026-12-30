//! What retopology gives: quads, and a triangle here and there where nothing else fits.

use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// In the fourth corner of a triangle, and where there is no neighbour.
pub const NONE: u32 = u32::MAX;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuadMesh {
    pub points: Vec<Vec3>,
    pub faces: Vec<[u32; 4]>,
    /// Which part of the source each face belongs to.
    pub part: Vec<u32>,
}

/// Every edge once, with the two faces beside it.
#[derive(Clone, Debug, Default)]
pub struct Edges {
    pub ends: Vec<[u32; 2]>,
    /// The faces, `NONE` at the rim.
    pub faces: Vec<[u32; 2]>,
    /// The edges of a face, the first from corner 0 to corner 1.
    pub of_face: Vec<[u32; 4]>,
}

impl QuadMesh {
    pub fn corners(face: &[u32; 4]) -> &[u32] {
        if face[3] == NONE { &face[..3] } else { face }
    }

    /// Sum of the cross products of its sides: along the normal, twice the area long.
    pub fn area_normal(&self, face: usize) -> Vec3 {
        let c = Self::corners(&self.faces[face]);
        let at = |i: usize| self.points[c[i] as usize];
        if c.len() == 3 { (at(1) - at(0)).cross(at(2) - at(0)) } else { (at(2) - at(0)).cross(at(3) - at(1)) }
    }

    pub fn point_normals(&self) -> Vec<Vec3> {
        let mut sum = vec![Vec3::ZERO; self.points.len()];
        for (f, face) in self.faces.iter().enumerate() {
            let n = self.area_normal(f);
            Self::corners(face).iter().for_each(|&i| sum[i as usize] += n);
        }
        sum.into_iter().map(Vec3::normalize_or_zero).collect()
    }

    pub fn center(&self, face: usize) -> Vec3 {
        let c = Self::corners(&self.faces[face]);
        c.iter().map(|&i| self.points[i as usize]).sum::<Vec3>() / c.len() as f32
    }

    pub fn edges(&self) -> Edges {
        let mut found: HashMap<[u32; 2], u32> = HashMap::with_capacity(self.faces.len() * 2);
        let mut out = Edges { of_face: vec![[NONE; 4]; self.faces.len()], ..Edges::default() };
        for (f, face) in self.faces.iter().enumerate() {
            let c = Self::corners(face);
            for i in 0..c.len() {
                let (a, b) = (c[i], c[(i + 1) % c.len()]);
                let e = *found.entry([a.min(b), a.max(b)]).or_insert_with(|| {
                    out.ends.push([a, b]);
                    out.faces.push([NONE; 2]);
                    out.ends.len() as u32 - 1
                });
                out.of_face[f][i] = e;
                let sides = &mut out.faces[e as usize];
                if sides[0] == NONE {
                    sides[0] = f as u32;
                } else if sides[1] == NONE {
                    sides[1] = f as u32;
                }
            }
        }
        out
    }

    /// Two triangles for a quad, cut where it bends the least, with the face each came from. They always lie as
    /// `Source::quads` wants them.
    pub fn triangles(&self) -> (Vec<[u32; 3]>, Vec<u32>) {
        let (mut out, mut from) = (Vec::with_capacity(self.faces.len() * 2), Vec::with_capacity(self.faces.len() * 2));
        for (f, &[a, b, c, d]) in self.faces.iter().enumerate() {
            if d == NONE {
                out.push([a, b, c]);
                from.push(f as u32);
                continue;
            }
            let at = |i: u32| self.points[i as usize];
            let bend = |[a, b, c]: [u32; 3], [d, e, f]: [u32; 3]| {
                let n = |a, b, c| (at(b) - at(a)).cross(at(c) - at(a)).normalize_or_zero();
                n(a, b, c).dot(n(d, e, f))
            };
            let (one, two) = ([[a, b, c], [a, c, d]], [[b, c, d], [b, d, a]]);
            out.extend(if bend(one[0], one[1]) >= bend(two[0], two[1]) - 1e-4 { one } else { two });
            from.extend([f as u32; 2]);
        }
        (out, from)
    }

    pub fn quad_count(&self) -> usize {
        self.faces.iter().filter(|f| f[3] != NONE).count()
    }

    /// Points that no face uses go away. Gives the new number of every old point.
    pub fn compact(&mut self) -> Vec<u32> {
        let mut new = vec![NONE; self.points.len()];
        let mut points = Vec::new();
        for face in &mut self.faces {
            for i in face.iter_mut().filter(|i| **i != NONE) {
                if new[*i as usize] == NONE {
                    new[*i as usize] = points.len() as u32;
                    points.push(self.points[*i as usize]);
                }
                *i = new[*i as usize];
            }
        }
        self.points = points;
        new
    }

    /// Another mesh beside this one.
    pub fn append(&mut self, other: &QuadMesh) {
        let first = self.points.len() as u32;
        self.points.extend_from_slice(&other.points);
        self.faces.extend(other.faces.iter().map(|f| f.map(|i| if i == NONE { NONE } else { i + first })));
        self.part.extend_from_slice(&other.part);
    }
}
