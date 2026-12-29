//! Lays quads over any model. Written from the ground up: even triangles, a field of crosses, a flat map with whole
//! numbers, and the quads taken out of it.

mod even;
mod field;
mod map;
mod pull;
mod reach;
mod solve;
mod surf;
mod tidy;

use app_mesh::{Bvh, NONE, QuadMesh, Source};
use glam::DVec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub quads: u32,
    /// An edge that bends more than this many degrees stays sharp.
    pub sharp: f32,
    /// How many quads go around something round, at least.
    pub around: f32,
    /// How much of the small details the quads follow, 0 to 1.
    pub detail: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { quads: 800, sharp: 35.0, around: 8.0, detail: 0.25 }
    }
}

/// A part of the model by itself, with its own tree.
pub struct Piece {
    pub points: Vec<glam::Vec3>,
    pub triangles: Vec<[u32; 3]>,
    pub tree: Bvh,
}

impl Piece {
    pub fn new(source: &Source, part: usize) -> Self {
        let p = &source.parts[part];
        let mut number = vec![NONE; source.points.len()];
        let mut points = Vec::new();
        let range = p.first as usize..(p.first + p.count) as usize;
        let triangles: Vec<[u32; 3]> = source.triangles[range]
            .iter()
            .map(|t| {
                t.map(|i| {
                    if number[i as usize] == NONE {
                        number[i as usize] = points.len() as u32;
                        points.push(source.points[i as usize]);
                    }
                    number[i as usize]
                })
            })
            .collect();
        let tree = Bvh::new(&points, &triangles);
        Self { points, triangles, tree }
    }

    pub fn area(&self) -> f64 {
        let at = |i: u32| self.points[i as usize].as_dvec3();
        self.triangles.iter().map(|t| (at(t[1]) - at(t[0])).cross(at(t[2]) - at(t[0])).length() / 2.0).sum()
    }
}

pub fn remesh(piece: &Piece, part: u32, settings: &Settings) -> Option<QuadMesh> {
    let clock = std::time::Instant::now();
    let area = piece.area();
    if area <= 0.0 {
        return None;
    }
    let quad = (area / f64::from(settings.quads.max(4))).sqrt();
    // Everything is measured in quads from here on.
    let points: Vec<DVec3> = piece.points.iter().map(|p| p.as_dvec3()).collect();
    let mut s = surf::Surf::new(points, piece.triangles.clone());
    s.find_sharp(f64::from(settings.sharp));
    s.drop_small_sharp(quad * 1.5);
    s.find_corners(quad * 0.3);
    let detail = f64::from(settings.detail.clamp(0.0, 1.0));
    let shortest = quad * (0.34 - 0.26 * detail);
    s.size = even::sizes(&s, quad * 0.38, shortest, 0.5);
    let ground = even::Ground {
        tree: &piece.tree,
        points: &piece.points,
        triangles: &piece.triangles,
        size: s.size[..piece.points.len()].iter().map(|x| *x as f32).collect(),
    };
    even::even_out(&mut s, &ground, 5);
    log::debug!("{:?} even: {} triangles, {} sharp, {} corners {:?}", clock.elapsed(), s.f.len(), s.sharp.iter().filter(|x| **x).count(), s.corner.iter().filter(|x| **x).count(), s.fault());
    if std::env::var("DENSE").is_ok() {
        let faces: Vec<[u32; 4]> = s.f.iter().map(|t| [t[0], t[1], t[2], NONE]).collect();
        return Some(QuadMesh { points: s.p.iter().map(|p| p.as_vec3()).collect(), part: vec![part; faces.len()], faces });
    }
    let bend = field::Bend::new(&s, (6.0 - 5.0 * detail) as usize);
    let field = field::grow(&s, &bend, &[], quad);
    log::debug!("{:?} field: {} odd points", clock.elapsed(), field.odd_points(&s).iter().filter(|o| **o).count());
    let wishes = reach::Wishes { count: f64::from(settings.quads), around: f64::from(settings.around), finer: None };
    let sizes = reach::reach(&s, &field, &bend, &wishes);
    log::debug!("{:?} sizes", clock.elapsed());
    let map = map::lay(&s, &field, &sizes, &[])?;
    log::debug!("{:?} map", clock.elapsed());
    let mut out = pull::pull(s, map);
    tidy::join_up(&mut out);
    tidy::relax(&mut out, &piece.tree, 6);
    log::debug!("{:?} done: {} faces", clock.elapsed(), out.faces.len());
    Some(tidy::finish(out, part))
}
