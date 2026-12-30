//! Lays quads over any model. Written from the ground up: even triangles, a field of crosses, a flat map with whole
//! numbers, and the quads taken out of it.

mod even;
mod field;
mod guide;
pub mod hand;
mod line_up;
mod map;
mod mirror;
pub mod pen;
mod pull;
mod reach;
mod solve;
pub mod steps;
mod surf;
mod tidy;

use app_mesh::{Bvh, NONE, QuadMesh, Source};
use glam::{DVec3, Vec3};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
pub use solve::Solver;
use std::sync::{Arc, Mutex};
pub use steps::Step;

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
    pub points: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    pub tree: Bvh,
    /// The same surface with fewer triangles, kept for as long as the same edges are sharp.
    light: Mutex<Option<(f32, Arc<Light>)>>,
}

/// Fine enough for this many quads.
const LIGHT_QUADS: u32 = 2200;

struct Light {
    surf: surf::Surf,
    tree: Bvh,
    triangles: Vec<[u32; 3]>,
}

impl Light {
    fn new(piece: &Piece, sharp: f32) -> Self {
        let clock = std::time::Instant::now();
        let edge = (piece.area() / 30000.0).sqrt();
        let mut s = piece.surf(sharp);
        s.drop_small_sharp(edge * 3.0);
        s.find_corners(edge);
        s.size = even::sizes(&s, edge, edge * 0.7, 0.5);
        let ground = even::Ground {
            tree: &piece.tree,
            triangles: &piece.triangles,
            size: s.size[..piece.points.len()].iter().map(|x| *x as f32).collect(),
        };
        log::debug!("light from {} {:?}", s.f.len(), clock.elapsed());
        even::even_out(&mut s, &ground, 1);
        log::debug!("light {} {:?}", s.f.len(), clock.elapsed());
        let points: Vec<Vec3> = s.p.iter().map(|p| p.as_vec3()).collect();
        let tree = Bvh::new(&points, &s.f);
        Self { triangles: s.f.clone(), tree, surf: s }
    }
}

impl Piece {
    fn surf(&self, sharp: f32) -> surf::Surf {
        let points: Vec<DVec3> = self.points.iter().map(|p| p.as_dvec3()).collect();
        let mut s = surf::Surf::new(points, self.triangles.clone());
        s.find_sharp(f64::from(sharp));
        s
    }

    fn light(&self, sharp: f32) -> Arc<Light> {
        let mut kept = self.light.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, l)) = kept.as_ref().filter(|(s, _)| *s == sharp) {
            return l.clone();
        }
        let light = Arc::new(Light::new(self, sharp));
        *kept = Some((sharp, light.clone()));
        light
    }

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
        Self { points, triangles, tree, light: Mutex::default() }
    }

    pub fn bounds(&self) -> [Vec3; 2] {
        self.points.iter().fold([Vec3::INFINITY, Vec3::NEG_INFINITY], |[a, b], p| [a.min(*p), b.max(*p)])
    }

    /// The side of the plane where the axis grows.
    fn half(&self, axis: usize, at: f32) -> Self {
        let [low, high] = self.bounds();
        let near = (high - low).max_element() * 1e-5;
        let (all, triangles) = mirror::half(&self.points, &self.triangles, axis, at, near);
        let mut number = vec![NONE; all.len()];
        let mut points = Vec::new();
        let triangles: Vec<[u32; 3]> = triangles
            .iter()
            .map(|t| {
                t.map(|i| {
                    if number[i as usize] == NONE {
                        number[i as usize] = points.len() as u32;
                        points.push(all[i as usize]);
                    }
                    number[i as usize]
                })
            })
            .collect();
        let tree = Bvh::new(&points, &triangles);
        Self { points, triangles, tree, light: Mutex::default() }
    }

    pub fn area(&self) -> f64 {
        let at = |i: u32| self.points[i as usize].as_dvec3();
        self.triangles.iter().map(|t| (at(t[1]) - at(t[0])).cross(at(t[2]) - at(t[0])).length() / 2.0).sum()
    }
}

/// Lays quads over a part. `mirrors`: planes it is the same on both sides of, as an axis and a place on it.
pub fn remesh(
    piece: &Piece,
    part: u32,
    settings: &Settings,
    steps: &[Step],
    mirrors: &[(usize, f32)],
) -> Option<QuadMesh> {
    let [low, high] = piece.bounds();
    let size = (high - low).max_element();
    let through: Vec<(usize, f32)> = mirrors
        .iter()
        .copied()
        .filter(|&(axis, at)| at > low[axis] + size * 1e-3 && at < high[axis] - size * 1e-3)
        .collect();
    let own;
    let mut piece = piece;
    if !through.is_empty() {
        let mut now = piece.half(through[0].0, through[0].1);
        for &(axis, at) in &through[1..] {
            now = now.half(axis, at);
        }
        own = now;
        piece = &own;
    }
    let mut wanted = settings.clone();
    wanted.quads = (settings.quads >> through.len()).max(4);
    let steps: Vec<Step> = steps
        .iter()
        .flat_map(|s| {
            let mut all = vec![s.clone()];
            for &(axis, at) in mirrors {
                let more: Vec<Step> = all.iter().map(|s| s.mirrored(axis, at)).collect();
                all.extend(more);
            }
            all
        })
        .collect();
    // Now and then a grid folds over itself. Another way along the relief, or a little finer,
    // it does not.
    let mut best: Option<(usize, QuadMesh)> = None;
    for (finer, relief) in [(1.0, false), (1.0, true), (1.25, false), (1.6, true), (2.2, false)] {
        let settings = Settings { quads: (f64::from(wanted.quads) * finer) as u32, ..wanted.clone() };
        let Some((mesh, torn)) = lay(piece, part, &settings, &steps, relief) else { continue };
        let faults = faults(&mesh, piece) + torn.min(12);
        log::debug!("faults {faults}, {} quads, finer {finer}", mesh.faces.len());
        // More quads than he asked for must be worth it.
        if best.as_ref().is_none_or(|b| faults * 2 < b.0) {
            best = Some((faults, mesh));
        } else if faults > 60 || finer > 1.0 && faults > 12 {
            break;
        }
        if best.as_ref().is_some_and(|b| b.0 == 0) || settings.quads > 4000 {
            break;
        }
    }
    let (_, mut mesh) = best?;
    for &(axis, at) in through.iter().rev() {
        mirror::double(&mut mesh, axis, at, size * 1e-3);
    }
    Some(mesh)
}

/// How many times to even normals out to reach about one quad and a half.
fn wide_rounds(s: &surf::Surf, quad: f64) -> usize {
    let count = s.f.len().max(1);
    let area: f64 = (0..s.f.len()).map(|f| s.cross(f).length() / 2.0).sum();
    let edge = (area / count as f64 * 2.3).sqrt();
    // Evening out spreads as the root of the number of times.
    ((quad * 1.5 / edge).powi(2) as usize).clamp(6, 150)
}

/// Quads that lean over at one of their corners.
fn bent(mesh: &QuadMesh) -> usize {
    let normals = mesh.point_normals();
    let leans = |f: &usize| {
        let n = mesh.area_normal(*f);
        QuadMesh::corners(&mesh.faces[*f]).iter().any(|&v| n.dot(normals[v as usize]) < 0.0)
    };
    (0..mesh.faces.len()).filter(leans).count()
}

/// How far the quads are from the model, and how uneven their edges are: a part of a quad, in the middle.
fn rough(mesh: &QuadMesh, piece: &Piece, quad: f64) -> f64 {
    let quad = quad as f32;
    let one = |f: &[u32; 4]| {
        let c = QuadMesh::corners(f);
        let at = |i: usize| mesh.points[c[i % c.len()] as usize];
        let off = |p: Vec3| piece.tree.nearest(p).map_or(quad, |n| n.distance) / quad;
        let middle = (0..c.len()).map(at).sum::<Vec3>() / c.len() as f32;
        let sides = (0..c.len()).map(|i| {
            let long = at(i).distance(at(i + 1)) / quad;
            off((at(i) + at(i + 1)) / 2.0) + (long - 2.0).max(0.0) * 0.25
        });
        off(middle) + sides.sum::<f32>() / c.len() as f32
    };
    mesh.faces.iter().map(|f| f64::from(one(f))).sum::<f64>() / mesh.faces.len().max(1) as f64
}

/// Quads that lie on their back, triangles, and holes that the model does not have.
fn faults(mesh: &QuadMesh, piece: &Piece) -> usize {
    let normals = mesh.point_normals();
    let folds = (0..mesh.faces.len())
        .filter(|&f| {
            let n = mesh.area_normal(f);
            let over = piece.tree.nearest(mesh.center(f)).is_some_and(|near| {
                let own = app_mesh::triangle_normal(
                    piece.triangles[near.triangle as usize].map(|i| piece.points[i as usize]),
                );
                own.dot(n) < -0.2 * n.length()
            });
            over || QuadMesh::corners(&mesh.faces[f]).iter().all(|&v| n.dot(normals[v as usize]) < 0.0)
        })
        .count();
    let rims = |ends: &[[u32; 2]], points: usize| {
        let mut seen = vec![false; points];
        ends.iter().flatten().for_each(|&i| seen[i as usize] = true);
        seen.iter().filter(|s| **s).count()
    };
    let edges = mesh.edges();
    let open: Vec<[u32; 2]> =
        edges.ends.iter().zip(&edges.faces).filter(|(_, f)| f[1] == NONE).map(|(e, _)| *e).collect();
    let is_closed = surf::Surf::new(piece.points.iter().map(|p| p.as_dvec3()).collect(), piece.triangles.clone())
        .twin
        .iter()
        .all(|t| *t != NONE);
    folds * 4 + mesh.faces.len() - mesh.quad_count() + if is_closed { rims(&open, mesh.points.len()) } else { 0 }
}

/// How the quads are shared between the parts: small parts get more than their area says.
pub fn share(pieces: &[&Piece], quads: u32) -> Vec<u32> {
    let weight: Vec<f64> = pieces.iter().map(|p| p.area().powf(0.7)).collect();
    let whole: f64 = weight.iter().sum::<f64>().max(1e-300);
    let least = (f64::from(quads) / 2.0 / pieces.len().max(1) as f64).clamp(10.0, 40.0);
    weight.iter().map(|w| (f64::from(quads) * w / whole).max(least) as u32).collect()
}

/// The quads, and how many edges of the map did not meet.
fn lay(piece: &Piece, part: u32, settings: &Settings, steps: &[Step], relief: bool) -> Option<(QuadMesh, usize)> {
    let clock = std::time::Instant::now();
    let area = piece.area();
    if area <= 0.0 {
        return None;
    }
    let quad = (area / f64::from(settings.quads.max(4))).sqrt();
    // Everything is measured in quads from here on.
    let light = (piece.triangles.len() > 90_000 && settings.quads <= LIGHT_QUADS).then(|| piece.light(settings.sharp));
    let mut s = light.as_ref().map_or_else(|| piece.surf(settings.sharp), |l| l.surf.clone());
    s.join_close_sharp(quad * 0.3);
    s.drop_small_sharp(quad * 1.5);
    s.find_corners(quad * 0.3);
    let detail = f64::from(settings.detail.clamp(0.0, 1.0));
    // Many quads need fewer triangles under each.
    let coarse = if settings.quads > 2500 { 0.5 } else { 0.38 };
    let shortest = quad * (0.34 - 0.26 * detail);
    s.size = even::sizes(&s, quad * coarse, shortest, 0.5);
    let ground = even::Ground {
        tree: light.as_ref().map_or(&piece.tree, |l| &l.tree),
        triangles: light.as_ref().map_or(&piece.triangles, |l| &l.triangles),
        size: s.size.iter().map(|x| *x as f32).collect(),
    };
    even::even_out(&mut s, &ground, 5);
    log::debug!("{:?} even: {} triangles", clock.elapsed(), s.f.len());
    let near =
        |line: &[Vec3]| line.iter().any(|p| piece.tree.nearest(*p).is_some_and(|n| f64::from(n.distance) < quad * 0.5));
    let mut pulls = Vec::new();
    for step in steps {
        if let Step::Guide { line, firm } = step
            && near(line)
        {
            if *firm {
                guide::press_in(&mut s, line, quad, &piece.tree);
            } else {
                guide::pulls(&s, line, quad * 1.5, 30.0, &mut pulls);
            }
        }
    }
    if steps.iter().any(|s| matches!(s, Step::Guide { firm: true, .. })) {
        s.find_corners(quad * 0.3);
    }
    let bend = field::Bend::new(&s, (6.0 - 5.0 * detail) as usize);
    // Relief that lies on a face, such as a pressed cross, is not to turn the quads: what is left of the bend when the
    // surface is evened out over a few quads decides. With more detail the relief counts too.
    let wide = field::Bend::new(&s, wide_rounds(&s, quad));
    let field =
        field::grow(&s, &bend, &wide, if relief { 1.0 } else { ((detail - 0.25) / 0.75).max(0.0) }, &pulls, quad);
    log::debug!("{:?} field: {} odd points", clock.elapsed(), field.odd_points(&s).iter().filter(|o| **o).count());
    let denser: Vec<(&[Vec3], f32, f32)> = steps
        .iter()
        .filter_map(|s| {
            if let Step::Density { path, radius, finer } = s { Some((&path[..], *radius, *finer)) } else { None }
        })
        .collect();
    let finer = (!denser.is_empty()).then(|| {
        let one = |f: &[u32; 3]| {
            let mid = f.map(|v| s.at(v)).iter().sum::<DVec3>().as_vec3() / 3.0;
            let all = denser.iter().map(|(path, radius, finer)| {
                let t = (1.5 - 1.5 * steps::from_path(path, mid) / radius).clamp(0.0, 1.0);
                f64::from(finer.max(0.05).powf(t))
            });
            all.product::<f64>().clamp(0.15, 6.0)
        };
        s.f.iter().map(one).collect()
    });
    let wishes = reach::Wishes { count: f64::from(settings.quads), around: f64::from(settings.around), finer };
    let sizes = reach::reach(&s, &field, &bend, &wishes);
    log::debug!("{:?} sizes", clock.elapsed());
    let laying = map::Laying::new(&s, &field);
    let first = map::lay(&laying, &sizes)?;
    log::debug!("{:?} map", clock.elapsed());
    let take = |map: &map::Map| {
        let mut out = pull::pull(s.clone(), map.clone());
        tidy::join_up(&mut out);
        tidy::pair_triangles(&mut out);
        tidy::relax(&mut out, &piece.tree, 6);
        tidy::finish(out, part)
    };
    // Lines that meet are not worth a fold, nor a shape that is less like the model.
    let plain = take(&first);
    let (most, rough) = (faults(&plain, piece), rough(&plain, piece, quad));
    let creased = bent(&plain);
    let is_good = |m: &QuadMesh| {
        let own = self::rough(m, piece, quad);
        log::debug!("{} faces, {} faults, rough {own:.3}, was {rough:.3}", m.faces.len(), faults(m, piece));
        m.faces.len() * 100 > plain.faces.len() * 85
            && own <= rough * 1.1 + 0.01
            && faults(m, piece) <= most
            && bent(m) <= creased
    };
    // On a shape with many corners a try takes long and seldom ends well.
    let odd = laying.odd_count();
    let tries: &[f64] = match (most > 12, laying.is_large(), odd > 24) {
        (true, ..) => &[],
        (_, true, true) => &[1.2],
        (_, true, false) => &[3.0, 1.2],
        _ => &[3.0, 2.0, 1.2],
    };
    let lined = tries
        .par_iter()
        .filter_map(|wide| map::line_up(&laying, &sizes, &first, *wide))
        .filter(|m| m.torn <= first.torn)
        .map(|m| (take(&m), m.torn))
        .find_first(|(m, _)| is_good(m));
    let out = lined.unwrap_or((plain, first.torn));
    log::debug!("{:?} done: {} faces", clock.elapsed(), out.0.faces.len());
    Some(out)
}
