//! The model he opens: triangles, in the parts they hang together in.

use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Triangles `first .. first + count` that hang together.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub first: u32,
    pub count: u32,
}

/// Points are shared between triangles where they touch. Z is up.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Source {
    pub name: String,
    pub points: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    /// For every corner of every triangle, so that sharp edges stay sharp.
    pub normals: Vec<[Vec3; 3]>,
    /// The UV map the file had, if it had one, corner by corner.
    pub uvs: Option<Vec<[Vec2; 3]>>,
    pub parts: Vec<Part>,
    /// Whether a triangle and the next one were a quad in the file, a b c and then a c d. Empty: it did not say.
    #[serde(default)]
    pub quads: Vec<bool>,
}

pub fn triangle_normal([a, b, c]: [Vec3; 3]) -> Vec3 {
    (b - a).cross(c - a).normalize_or_zero()
}

/// What a file gives before it is put in order.
#[derive(Default)]
pub(crate) struct Raw {
    pub points: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    pub normals: Vec<[Vec3; 3]>,
    pub uvs: Vec<[Vec2; 3]>,
    pub quads: Vec<bool>,
    /// The name of the object a triangle came from.
    pub objects: Vec<(String, u32)>,
}

impl Source {
    pub fn corners(&self, triangle: usize) -> [Vec3; 3] {
        self.triangles[triangle].map(|i| self.points[i as usize])
    }

    /// With nothing in it: the room something is going to stand in.
    pub fn bounds(&self) -> [Vec3; 2] {
        if self.points.is_empty() {
            return [Vec3::NEG_ONE, Vec3::ONE];
        }
        self.points.iter().fold([Vec3::INFINITY, Vec3::NEG_INFINITY], |[a, b], p| [a.min(*p), b.max(*p)])
    }

    /// The largest side of the box around it.
    pub fn size(&self) -> f32 {
        let [a, b] = self.bounds();
        (b - a).max_element().max(1e-9)
    }

    pub fn part_of(&self, triangle: u32) -> usize {
        self.parts.partition_point(|p| p.first <= triangle).saturating_sub(1)
    }

    /// One part, smooth where it bends little.
    pub fn solid(name: &str, points: Vec<Vec3>, triangles: Vec<[u32; 3]>) -> Self {
        let normals = smooth_normals(&points, &triangles, 35.0);
        Self::with_normals(name, points, triangles, normals)
    }

    /// One part. Triangles without area go.
    pub fn with_normals(
        name: &str,
        points: Vec<Vec3>,
        mut triangles: Vec<[u32; 3]>,
        mut normals: Vec<[Vec3; 3]>,
    ) -> Self {
        let [low, high] = points.iter().fold([Vec3::INFINITY, Vec3::NEG_INFINITY], |[a, b], p| [a.min(*p), b.max(*p)]);
        let least = f64::from((high - low).max_element()).powi(2) * 1e-14;
        let keep: Vec<bool> = triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| points[i as usize].as_dvec3());
                (b - a).cross(c - a).length() > least
            })
            .collect();
        let mut one = keep.iter();
        triangles.retain(|_| one.next() == Some(&true));
        let mut one = keep.iter();
        normals.retain(|_| one.next() == Some(&true));
        let parts = vec![Part { name: name.to_owned(), first: 0, count: triangles.len() as u32 }];
        Self { name: name.to_owned(), points, triangles, normals, uvs: None, parts, quads: Vec::new() }
    }

    /// Which triangles begin a quad. Files with only triangles still have them in pairs, as exporters cut quads.
    pub fn quad_starts(&self) -> Vec<bool> {
        if self.quads.len() == self.triangles.len() {
            return self.quads.clone();
        }
        let mut out = vec![false; self.triangles.len()];
        for part in &self.parts {
            let (mut i, end) = (part.first as usize, (part.first + part.count) as usize);
            while i + 1 < end {
                let ([a, b, c], [x, y, d]) = (self.triangles[i], self.triangles[i + 1]);
                let n = |t: usize| triangle_normal(self.corners(t));
                out[i] = x == a && y == c && d != b && n(i).dot(n(i + 1)) > 0.95;
                i += if out[i] { 2 } else { 1 };
            }
        }
        out
    }

    /// Another one beside this one. A flat map that not both have goes away.
    pub fn append(&mut self, other: &Self) {
        let (first, from) = (self.points.len() as u32, self.triangles.len() as u32);
        self.uvs = match (self.uvs.take(), &other.uvs) {
            (Some(mut own), Some(more)) => {
                own.extend_from_slice(more);
                Some(own)
            }
            _ => None,
        };
        if !self.quads.is_empty() || !other.quads.is_empty() {
            self.quads = self.quad_starts();
            self.quads.extend(other.quad_starts());
        }
        self.points.extend_from_slice(&other.points);
        self.triangles.extend(other.triangles.iter().map(|t| t.map(|i| i + first)));
        self.normals.extend_from_slice(&other.normals);
        self.parts.extend(other.parts.iter().map(|p| Part { first: p.first + from, ..p.clone() }));
    }

    /// Points in the same place become one, triangles without area go, and what hangs together becomes a part.
    pub(crate) fn from_raw(name: &str, raw: Raw) -> Self {
        let size = raw.points.iter().fold([Vec3::INFINITY, Vec3::NEG_INFINITY], |[a, b], p| [a.min(*p), b.max(*p)]);
        let step = f64::from((size[1] - size[0]).max_element().max(1e-9)) * 1e-6;
        let mut places: HashMap<[i64; 3], u32> = HashMap::with_capacity(raw.points.len());
        let mut points: Vec<Vec3> = Vec::with_capacity(raw.points.len() / 2);
        let mut same = Vec::with_capacity(raw.points.len());
        for p in &raw.points {
            let place = p.as_dvec3().to_array().map(|x| (x / step).round() as i64);
            // A neighbour may have been rounded to the other side.
            same.push(*places.entry(place).or_insert_with(|| {
                points.push(*p);
                points.len() as u32 - 1
            }));
        }
        let welded: Vec<[u32; 3]> = raw.triangles.iter().map(|t| t.map(|i| same[i as usize])).collect();
        let keep: Vec<usize> = (0..welded.len())
            .filter(|&i| {
                let [a, b, c] = welded[i];
                let [p, q, r] = welded[i].map(|i| points[i as usize].as_dvec3());
                a != b && b != c && c != a && (q - p).cross(r - p).length() > step * step * 0.01
            })
            .collect();
        // What hangs together, through points.
        let mut root: Vec<u32> = (0..points.len() as u32).collect();
        fn find(root: &mut [u32], mut i: u32) -> u32 {
            while root[i as usize] != i {
                root[i as usize] = root[root[i as usize] as usize];
                i = root[i as usize];
            }
            i
        }
        for &i in &keep {
            let [a, b, c] = welded[i];
            for other in [b, c] {
                let (x, y) = (find(&mut root, a), find(&mut root, other));
                root[x.max(y) as usize] = x.min(y);
            }
        }
        let mut number: HashMap<u32, usize> = HashMap::new();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for &i in &keep {
            let at = *number.entry(find(&mut root, welded[i][0])).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[at].push(i);
        }
        let object = |triangle: usize| {
            let at = raw.objects.partition_point(|(_, first)| *first as usize <= triangle);
            raw.objects.get(at.wrapping_sub(1)).map_or("", |(name, _)| name.as_str())
        };
        let mut in_object: HashMap<&str, usize> = HashMap::new();
        for group in &groups {
            *in_object.entry(object(group[0])).or_default() += 1;
        }
        let mut seen: HashMap<&str, usize> = HashMap::new();
        let (mut parts, mut order) = (Vec::new(), Vec::with_capacity(keep.len()));
        for group in &groups {
            let from = object(group[0]);
            let nth = seen.entry(from).or_default();
            *nth += 1;
            let base = if from.is_empty() { "Part" } else { from };
            let alone = in_object[from] == 1 && !from.is_empty();
            let name = if alone { base.to_owned() } else { format!("{base} {nth}") };
            parts.push(Part { name, first: order.len() as u32, count: group.len() as u32 });
            order.extend_from_slice(group);
        }
        let triangles: Vec<[u32; 3]> = order.iter().map(|&i| welded[i]).collect();
        let normals = if raw.normals.len() == raw.triangles.len() {
            let given = |i: usize| {
                let flat = triangle_normal(welded[i].map(|i| points[i as usize]));
                raw.normals[i].map(|n| if n.length_squared() > 0.25 { n.normalize() } else { flat })
            };
            order.iter().map(|&i| given(i)).collect()
        } else {
            smooth_normals(&points, &triangles, 35.0)
        };
        let uvs = (raw.uvs.len() == raw.triangles.len()).then(|| order.iter().map(|&i| raw.uvs[i]).collect());
        let mut quads = Vec::new();
        if raw.quads.len() == raw.triangles.len() {
            // Both halves must still be there, one right after the other.
            let is_whole = |k: usize| raw.quads[order[k]] && order.get(k + 1) == Some(&(order[k] + 1));
            quads = (0..order.len()).map(is_whole).collect();
        }
        Self { name: name.to_owned(), points, triangles, normals, uvs, parts, quads }
    }
}

/// Smooth over edges that bend less than `angle` degrees.
pub(crate) fn smooth_normals(points: &[Vec3], triangles: &[[u32; 3]], angle: f32) -> Vec<[Vec3; 3]> {
    let limit = angle.to_radians().cos();
    let flat: Vec<Vec3> = triangles.iter().map(|t| triangle_normal(t.map(|i| points[i as usize]))).collect();
    let mut start = vec![0u32; points.len() + 1];
    for t in triangles {
        t.iter().for_each(|&i| start[i as usize + 1] += 1);
    }
    for i in 0..points.len() {
        start[i + 1] += start[i];
    }
    let mut fill = start.clone();
    let mut around = vec![(0u32, 0f32); triangles.len() * 3];
    for (f, t) in triangles.iter().enumerate() {
        for k in 0..3 {
            let [p, a, b] = [0, 1, 2].map(|o| points[t[(k + o) % 3] as usize]);
            let at = &mut fill[t[k] as usize];
            around[*at as usize] = (f as u32, (a - p).angle_between(b - p));
            *at += 1;
        }
    }
    let corner = |f: usize, i: u32| {
        let near = &around[start[i as usize] as usize..start[i as usize + 1] as usize];
        let sum: Vec3 = near
            .iter()
            .filter(|(g, _)| flat[*g as usize].dot(flat[f]) >= limit)
            .map(|(g, w)| flat[*g as usize] * *w)
            .sum();
        sum.try_normalize().unwrap_or(flat[f])
    };
    triangles.iter().enumerate().map(|(f, t)| t.map(|i| corner(f, i))).collect()
}
