//! Automatic quads where he asks for them. What he has made by hand is not touched, and the new quads end on its edges:
//! the free part of the model is cut out with a gap to the mesh, laid over, and sewn to it.

use crate::hand::{Mirror, Near, flipped, sides};
use crate::patch::patch;
use crate::pull::{Hold, Pulled};
use crate::surf::Surf;
use crate::{Piece, Settings, Step, remesh, steps, tidy};
use app_mesh::{Bvh, NONE, QuadMesh};
use glam::{DVec3, Vec3};
use std::collections::{HashMap, HashSet, VecDeque};

/// A stroke over what is to be filled, or over what is not.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub path: Vec<Vec3>,
    pub radius: f32,
    pub away: bool,
}

#[derive(Clone, Debug)]
pub struct Job<'a> {
    pub part: u32,
    pub marks: &'a [Mark],
    /// All of the part, and not only what is marked.
    pub is_whole: bool,
    /// How long the sides of a quad are.
    pub quad: f32,
    pub settings: &'a Settings,
    pub steps: &'a [Step],
    pub mirrors: &'a [Mirror],
    /// How near two points must be to be each other's mirror image.
    pub near: f32,
}

/// The new faces. A number below the count of the points of the mesh is one of those; the rest are `points`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Added {
    pub points: Vec<Vec3>,
    pub faces: Vec<[u32; 4]>,
    pub part: Vec<u32>,
}

impl Added {
    pub fn put_on(&self, mesh: &mut QuadMesh) {
        mesh.points.extend(&self.points);
        mesh.faces.extend(&self.faces);
        mesh.part.extend(&self.part);
    }

    /// Another one made for the same mesh of `count` points.
    pub fn join(&mut self, other: Self, count: usize) {
        let more = self.points.len() as u32;
        let to = |i: u32| if i == NONE || (i as usize) < count { i } else { i + more };
        self.faces.extend(other.faces.iter().map(|f| f.map(to)));
        self.points.extend(other.points);
        self.part.extend(other.part);
    }
}

/// What he has made on this part, and where it is.
struct Own<'a> {
    /// All of it, for the points.
    mesh: &'a QuadMesh,
    tree: Bvh,
    from: Vec<u32>,
    /// How long the edges of each face are.
    long: Vec<f32>,
    normals: Vec<Vec3>,
    point_normals: Vec<Vec3>,
    rims: Vec<Vec<u32>>,
}

/// Two places that look opposite ways are on different sides of something thin.
const TURNED: f32 = -0.3;

impl<'a> Own<'a> {
    fn new(mesh: &'a QuadMesh, part: u32) -> Self {
        let (mut triangles, mut from) = mesh.triangles();
        let is_own = |f: &u32| mesh.part[*f as usize] == part;
        let mut each = from.iter();
        triangles.retain(|_| each.next().is_some_and(is_own));
        from.retain(is_own);
        let faces: Vec<[u32; 4]> =
            (0..mesh.faces.len() as u32).filter(is_own).map(|f| mesh.faces[f as usize]).collect();
        let long = |f: &[u32; 4]| {
            let all: Vec<f32> =
                sides(f).map(|(a, b)| mesh.points[a as usize].distance(mesh.points[b as usize])).collect();
            all.iter().sum::<f32>() / all.len() as f32
        };
        Self {
            tree: Bvh::new(&mesh.points, &triangles),
            from,
            long: mesh.faces.iter().map(long).collect(),
            normals: (0..mesh.faces.len()).map(|f| mesh.area_normal(f).normalize_or_zero()).collect(),
            point_normals: mesh.point_normals(),
            rims: rims(&faces),
            mesh,
        }
    }

    /// How far away it is, and how long the edges are there.
    fn near(&self, p: Vec3, normal: Vec3) -> Option<(f32, f32)> {
        let is_side = |t: u32| self.normals[self.from[t as usize] as usize].dot(normal) > TURNED;
        let found = self.tree.nearest_where(p, is_side)?;
        Some((found.distance, self.long[self.from[found.triangle as usize] as usize]))
    }
}

/// The rims of some faces, each once around, the way the faces beside them go.
pub(crate) fn rims(faces: &[[u32; 4]]) -> Vec<Vec<u32>> {
    let all: HashSet<(u32, u32)> = faces.iter().flat_map(sides).collect();
    let mut open: Vec<(u32, u32)> = all.iter().filter(|(a, b)| !all.contains(&(*b, *a))).copied().collect();
    open.sort_unstable();
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    open.iter().for_each(|(a, b)| next.entry(*a).or_default().push(*b));
    let mut out = Vec::new();
    for (start, _) in open {
        let mut ring = Vec::new();
        let mut now = start;
        while let Some(to) = next.get_mut(&now).and_then(Vec::pop) {
            ring.push(now);
            now = to;
            if now == start {
                break;
            }
        }
        if ring.len() > 2 && now == start {
            out.push(ring);
        }
    }
    out
}

/// More triangles than this are not split further.
const MOST: usize = 600_000;

/// How far inside what he marked a place is.
fn inside(marks: &[Mark], p: Vec3) -> f32 {
    let mut level = f32::NEG_INFINITY;
    for m in marks {
        let deep = m.radius - steps::from_path(&m.path, p);
        level = if m.away { level.min(-deep) } else { level.max(deep) };
    }
    level
}

/// The free part, cut out. The edges of the cut run smoothly through the triangles.
fn cut_out(piece: &Piece, own: &Own<'_>, job: &Job<'_>) -> Vec<Piece> {
    let quad = f64::from(job.quad);
    let triangles: Vec<[u32; 3]> = if job.is_whole {
        piece.triangles.clone()
    } else {
        // Only those that may be reached.
        let boxes: Vec<[Vec3; 2]> = job
            .marks
            .iter()
            .filter(|m| !m.away)
            .map(|m| {
                let grow = Vec3::splat(m.radius * 1.05 + job.quad);
                let [a, b] =
                    m.path.iter().fold([Vec3::INFINITY, Vec3::NEG_INFINITY], |[a, b], p| [a.min(*p), b.max(*p)]);
                [a - grow, b + grow]
            })
            .collect();
        let is_near = |t: &&[u32; 3]| {
            let c = t.map(|i| piece.points[i as usize]);
            let (low, high) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
            boxes.iter().any(|[a, b]| low.cmple(*b).all() && high.cmpge(*a).all())
        };
        piece.triangles.iter().filter(is_near).copied().collect()
    };
    if triangles.is_empty() {
        return Vec::new();
    }
    let mut s = Surf::new(piece.points.iter().map(|p| p.as_dvec3()).collect(), triangles);
    s.compact();
    split_long(&mut s, |_, _, long| long > quad);
    let marked = |s: &Surf, v: usize| if job.is_whole { f32::INFINITY } else { inside(job.marks, s.p[v].as_vec3()) };
    let level = |s: &Surf, normals: &[DVec3], v: usize| -> f64 {
        let free = own.near(s.p[v].as_vec3(), normals[v].as_vec3()).map_or(f32::INFINITY, |(far, long)| {
            // About one quad between them, as large as the two sides want it.
            far - (long + job.quad) * 0.42
        });
        // A mark that nearly reaches what he has made goes all the way.
        let pull = job.quad * (1.0 - free.max(0.0) / (job.quad * 1.5)).max(0.0);
        f64::from((marked(s, v) + pull).min(free))
    };
    for _ in 0..2 {
        let normals = s.point_normals();
        let levels: Vec<f64> = (0..s.p.len()).map(|v| level(&s, &normals, v)).collect();
        let near = |v: u32, long: f64| levels.get(v as usize).is_none_or(|l| l.abs() < long * 1.2);
        split_long(&mut s, |a, b, long| long > quad * 0.35 && (near(a, long) || near(b, long)));
    }
    let normals = s.point_normals();
    let mut levels: Vec<f64> = (0..s.p.len()).map(|v| level(&s, &normals, v)).collect();
    if !job.is_whole {
        hold_together(&s, &normals, job.marks, piece, job.quad, &mut levels);
        no_thin_ends(&s, job, &mut levels);
    }
    // A split moves an edge to the end of the list, so the list is followed as it grows.
    let mut at = 0;
    while at < s.twin.len() {
        let h = at as u32;
        at += 1;
        let (a, b) = (s.from(h) as usize, s.to(h) as usize);
        let (x, y) = (levels[a], levels[b]);
        if !x.is_finite() || !y.is_finite() || x * y >= 0.0 {
            continue;
        }
        let t = x / (x - y);
        if t < 0.06 {
            levels[a] = 0.0;
        } else if t > 0.94 {
            levels[b] = 0.0;
        } else {
            s.split(h, t);
            levels.push(0.0);
        }
    }
    let is_in =
        |f: &[u32; 3]| f.iter().all(|v| levels[*v as usize] >= 0.0) && f.iter().any(|v| levels[*v as usize] > 0.0);
    let kept: Vec<[u32; 3]> = s.f.iter().filter(|f| is_in(f)).copied().collect();
    let points: Vec<Vec3> = s.p.iter().map(|p| p.as_vec3()).collect();
    apart(&points, &kept)
}

/// Splits the edges that are too long. A triangle is only split across its longest side, so when another side is to be
/// split the longest one goes first, also in the triangles beside it. Otherwise they become thin as needles.
fn split_long(s: &mut Surf, wanted: impl Fn(u32, u32, f64) -> bool) {
    for _ in 0..40 {
        let long: Vec<f64> = (0..s.twin.len() as u32).map(|h| s.length(h)).collect();
        let longest = |f: usize| {
            // Equal ones: the same edge from both sides.
            let of = |h: usize| (long[h], (h as u32).max(if s.twin[h] == NONE { 0 } else { s.twin[h] }));
            (f * 3..f * 3 + 3)
                .max_by(|a, b| {
                    let (a, b) = (of(*a), of(*b));
                    a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))
                })
                .unwrap_or(f * 3)
        };
        let mut is_wanted = vec![false; s.f.len()];
        let has = |f: &usize| (f * 3..f * 3 + 3).any(|h| wanted(s.from(h as u32), s.to(h as u32), long[h]));
        let mut todo: Vec<usize> = (0..s.f.len()).filter(has).collect();
        let mut split = Vec::new();
        while let Some(f) = todo.pop() {
            if std::mem::replace(&mut is_wanted[f], true) {
                continue;
            }
            let h = longest(f);
            let g = s.twin[h];
            if g == NONE || longest(g as usize / 3) == g as usize {
                split.push(if g == NONE { h } else { h.min(g as usize) } as u32);
            } else {
                todo.push(g as usize / 3);
            }
        }
        split.sort_unstable();
        split.dedup();
        if split.is_empty() || s.f.len() > MOST {
            break;
        }
        // No two of them are in the same triangle.
        split.into_iter().for_each(|h| {
            s.split(h, 0.5);
        });
    }
}

/// Where what he marked runs out in a point beside what he has made there is no room for a quad.
fn no_thin_ends(s: &Surf, job: &Job<'_>, levels: &mut [f64]) {
    let quad = job.quad;
    let deep: Vec<Vec3> =
        (0..s.p.len()).filter(|v| levels[*v] > f64::from(quad) * 0.45).map(|v| s.p[v].as_vec3()).collect();
    let tree = Bvh::new(&deep, &(0..deep.len() as u32).map(|i| [i; 3]).collect::<Vec<_>>());
    for (v, level) in levels.iter_mut().enumerate().filter(|(_, l)| **l > 0.0) {
        let p = s.p[v].as_vec3();
        let left = quad * 0.9 - tree.nearest(p).map_or(f32::INFINITY, |n| n.distance);
        *level = level.min(f64::from(left.max(inside(job.marks, p) - quad * 0.7).max(-quad)));
    }
}

/// What is marked through something thin, on its other side, is not meant.
fn hold_together(s: &Surf, normals: &[DVec3], marks: &[Mark], piece: &Piece, quad: f32, levels: &mut [f64]) {
    let mut seen = vec![false; s.p.len()];
    let mut queue = VecDeque::new();
    for m in marks.iter().filter(|m| !m.away) {
        let step = (m.path.len() / 60).max(1);
        for p in m.path.iter().step_by(step).chain(m.path.last()) {
            let Some(near) = piece.tree.nearest(*p) else { continue };
            let up =
                app_mesh::triangle_normal(piece.triangles[near.triangle as usize].map(|i| piece.points[i as usize]))
                    .as_dvec3();
            let p = p.as_dvec3();
            let far = |v: &usize| s.p[*v].distance_squared(p);
            let first = (0..s.p.len()).filter(|v| normals[*v].dot(up) > 0.0).min_by(|a, b| far(a).total_cmp(&far(b)));
            if let Some(v) = first.filter(|v| !seen[*v]) {
                seen[v] = true;
                queue.push_back(v as u32);
            }
        }
    }
    while let Some(v) = queue.pop_front() {
        for o in s.ring(v) {
            if !seen[o as usize] && inside(marks, s.p[o as usize].as_vec3()) > -quad {
                seen[o as usize] = true;
                queue.push_back(o);
            }
        }
    }
    let least = -levels.iter().filter(|l| l.is_finite()).fold(0.0, |m: f64, l| m.max(l.abs())).max(1e-9);
    // A place beside one that counts keeps its level, so that the cut is where it should be.
    let is_beside: Vec<bool> = (0..s.p.len() as u32).map(|v| s.ring(v).iter().any(|o| seen[*o as usize])).collect();
    for v in 0..s.p.len() {
        if !seen[v] && (!is_beside[v] || levels[v] > 0.0) {
            levels[v] = least;
        }
    }
}

/// One piece for each that hangs together.
fn apart(points: &[Vec3], triangles: &[[u32; 3]]) -> Vec<Piece> {
    let mut group: Vec<u32> = (0..points.len() as u32).collect();
    fn root(group: &mut [u32], mut i: u32) -> u32 {
        while group[i as usize] != i {
            group[i as usize] = group[group[i as usize] as usize];
            i = group[i as usize];
        }
        i
    }
    for t in triangles {
        for i in 1..3 {
            let (a, b) = (root(&mut group, t[0]), root(&mut group, t[i]));
            group[a as usize] = b;
        }
    }
    let mut all: HashMap<u32, Vec<[u32; 3]>> = HashMap::new();
    let mut order = Vec::new();
    for t in triangles {
        let r = root(&mut group, t[0]);
        all.entry(r).or_insert_with(|| {
            order.push(r);
            Vec::new()
        });
        all.get_mut(&r).into_iter().for_each(|a| a.push(*t));
    }
    order.iter().filter_map(|r| all.remove(r)).map(|own| Piece::of(points, &own)).collect()
}

/// Lays new quads where he wants them. None: there is no room for any.
pub fn fill(piece: &Piece, mesh: &QuadMesh, job: &Job<'_>) -> Option<Added> {
    let [low, high] = piece.bounds();
    let size = (high - low).max_element();
    let through = |&&(axis, at): &&Mirror| at > low[axis] + size * 1e-3 && at < high[axis] - size * 1e-3;
    let through: Vec<Mirror> = job.mirrors.iter().filter(through).copied().collect();
    // What he marked on one side of a mirror is marked on the other. One side is made and the other is its image.
    let mut marks = job.marks.to_vec();
    for &(axis, at) in job.mirrors {
        if through.contains(&(axis, at)) {
            let fold = |p: &mut Vec3| p[axis] = at + (p[axis] - at).abs();
            marks.iter_mut().flat_map(|m| &mut m.path).for_each(fold);
        } else {
            let more: Vec<Mark> = marks
                .iter()
                .map(|m| Mark { path: m.path.iter().map(|p| flipped(*p, (axis, at))).collect(), ..m.clone() })
                .collect();
            marks.extend(more);
        }
    }
    let half;
    let mut on = piece;
    if let Some((&first, more)) = through.split_first() {
        half = more.iter().fold(piece.half(first.0, first.1), |now, m| now.half(m.0, m.1));
        on = &half;
    }
    let mut steps = job.steps.to_vec();
    for &(axis, at) in job.mirrors {
        let more: Vec<Step> = steps.iter().map(|s| s.mirrored(axis, at)).collect();
        steps.extend(more);
    }
    let own = Own::new(mesh, job.part);
    let count = mesh.points.len();
    let inner = Job { marks: &marks, steps: &steps, mirrors: &[], ..job.clone() };
    let parts = if job.is_whole && !mesh.part.contains(&job.part) {
        vec![Piece::of(&on.points, &on.triangles)]
    } else {
        cut_out(on, &own, &inner)
    };
    let mut all = Added::default();
    let made: Vec<Added> = {
        use rayon::prelude::*;
        parts.par_iter().filter_map(|p| lay_and_sew(p, on, &own, &inner, &through)).collect()
    };
    for one in made {
        all.join(one, count);
    }
    close(&mut all, piece, mesh, &inner, &through);
    for &mirror in through.iter().rev() {
        double(&mut all, mesh, mirror, job.near, size * 1e-3);
    }
    if !through.is_empty() {
        // Those across a mirror.
        close(&mut all, piece, mesh, &inner, &[]);
    }
    (!all.faces.is_empty()).then_some(all)
}

/// Holes with no room for a gap are filled from rim to rim, and so is what was left open where the two did not meet.
fn close(all: &mut Added, piece: &Piece, mesh: &QuadMesh, job: &Job<'_>, through: &[Mirror]) {
    let count = mesh.points.len();
    let mut faces: Vec<[u32; 4]> =
        mesh.faces.iter().zip(&mesh.part).filter(|(_, p)| **p == job.part).map(|(f, _)| *f).collect();
    faces.extend(&all.faces);
    let points: Vec<Vec3> = mesh.points.iter().chain(&all.points).copied().collect();
    let mut up = vec![Vec3::ZERO; points.len()];
    for f in &faces {
        let c = QuadMesh::corners(f);
        let n = (points[c[2] as usize] - points[c[0] as usize])
            .cross(points[c[c.len() - 1] as usize] - points[c[1] as usize]);
        c.iter().for_each(|i| up[*i as usize] += n);
    }
    for rim in rims(&faces) {
        let n = rim.len();
        let new = rim.iter().filter(|i| **i as usize >= count).count();
        if n > 160 || new == n || new > 0 && n > 24 {
            continue;
        }
        let at: Vec<Vec3> = rim.iter().rev().map(|i| points[*i as usize]).collect();
        let is_side = through.iter().all(|&(axis, on)| at.iter().all(|p| p[axis] > on - job.near));
        let is_marked = job.is_whole || new > 0 || at.iter().all(|p| inside(job.marks, *p) > 0.0);
        let middle = at.iter().sum::<Vec3>() / n as f32;
        // A hole in the model itself stays a hole.
        let far = if new > 0 { 0.5 } else { 2.0 };
        let is_here = piece.tree.nearest(middle).is_some_and(|n| n.distance < job.quad * far)
            && piece.tree.nearest(at[0]).is_some_and(|n| n.distance < job.quad * 0.5);
        let up = rim.iter().map(|i| up[*i as usize]).sum::<Vec3>();
        let around: Vec3 = (0..n).map(|i| (at[i] - middle).cross(at[(i + 1) % n] - middle)).sum();
        // Inside the rim, and not around all he has made.
        let is_hole = around.dot(up) > 0.0;
        if !(is_side && is_marked && is_here && is_hole) || rim.iter().collect::<HashSet<_>>().len() < n {
            continue;
        }
        if let Some((points, faces)) = patch(&at, Some(&piece.tree)) {
            let first = count + all.points.len();
            let to = |i: u32| match i as usize {
                _ if i == NONE => NONE,
                k if k < n => rim[n - 1 - k],
                k => (first + k - n) as u32,
            };
            all.faces.extend(faces.iter().map(|f| f.map(to)));
            all.part.extend(faces.iter().map(|_| job.part));
            all.points.extend(points);
        }
    }
}

/// The same behind the mirror, sewn to the points of the mesh there.
fn double(all: &mut Added, mesh: &QuadMesh, mirror: Mirror, near: f32, plane: f32) {
    let count = mesh.points.len();
    let find = Near::new(mesh, near);
    let (axis, at) = mirror;
    let rim: HashSet<u32> = rims(&all.faces).into_iter().flatten().collect();
    let mut twin: HashMap<u32, u32> = HashMap::new();
    let mut points = std::mem::take(&mut all.points);
    let used: HashSet<u32> = all.faces.iter().flatten().filter(|i| **i != NONE).copied().collect();
    let mut used: Vec<u32> = used.into_iter().collect();
    used.sort_unstable();
    for i in used {
        let to = if (i as usize) < count {
            let p = flipped(mesh.points[i as usize], mirror);
            find.at(p).unwrap_or_else(|| {
                points.push(p);
                (count + points.len() - 1) as u32
            })
        } else {
            let k = i as usize - count;
            if rim.contains(&i) && (points[k][axis] - at).abs() < plane {
                points[k][axis] = at;
                i
            } else {
                points.push(flipped(points[k], mirror));
                (count + points.len() - 1) as u32
            }
        };
        twin.insert(i, to);
    }
    for f in 0..all.faces.len() {
        let mut turned: Vec<u32> = QuadMesh::corners(&all.faces[f]).iter().rev().map(|i| twin[i]).collect();
        turned.resize(4, NONE);
        all.faces.push([turned[0], turned[1], turned[2], turned[3]]);
        all.part.push(all.part[f]);
    }
    all.points = points;
    // Two triangles with the mirror between them are one quad.
    let half = all.faces.len() / 2;
    let mut keep = vec![true; all.faces.len()];
    for f in 0..half {
        let [a, b, c, d] = all.faces[f];
        let on = |i: u32| twin.get(&i) == Some(&i);
        let Some((x, y, z)) = [(a, b, c), (b, c, a), (c, a, b)].into_iter().find(|t| d == NONE && on(t.0) && on(t.1))
        else {
            continue;
        };
        if let Some(&w) = twin.get(&z).filter(|w| **w != z) {
            all.faces[f] = [x, w, y, z];
            keep[half + f] = false;
        }
    }
    let mut k = keep.iter();
    all.faces.retain(|_| k.next() == Some(&true));
    let mut k = keep.iter();
    all.part.retain(|_| k.next() == Some(&true));
}

/// Quads over one free piece, joined to what lies around it.
fn lay_and_sew(piece: &Piece, ground: &Piece, own: &Own<'_>, job: &Job<'_>, mirrors: &[Mirror]) -> Option<Added> {
    let quads = piece.area() / f64::from(job.quad).powi(2);
    if quads < 1.5 {
        return None;
    }
    let settings = Settings { quads: quads.round().max(4.0) as u32, ..job.settings.clone() };
    let new = remesh(piece, job.part, &settings, job.steps, &[])?;
    Some(sew_on(&new, &ground.tree, own, job, mirrors, false))
}

/// Joins quads that lie beside what he has made to it. The mesh stays; `new` too when it `is_held`.
pub fn join_to(mesh: &QuadMesh, new: &QuadMesh, tree: &Bvh, quad: f32, part: u32) -> Added {
    let settings = Settings::default();
    let job = Job { part, marks: &[], is_whole: true, quad, settings: &settings, steps: &[], mirrors: &[], near: 0.0 };
    sew_on(new, tree, &Own::new(mesh, part), &job, &[], true)
}

fn sew_on(new: &QuadMesh, tree: &Bvh, own: &Own<'_>, job: &Job<'_>, mirrors: &[Mirror], is_held: bool) -> Added {
    let count = own.mesh.points.len();
    let to = |i: u32| if i == NONE { NONE } else { i + count as u32 };
    let mut out = Pulled {
        points: own.mesh.points.iter().chain(&new.points).map(|p| p.as_dvec3()).collect(),
        hold: vec![Hold::Corner; count],
        faces: new.faces.iter().map(|f| f.map(to)).collect(),
    };
    out.hold.resize(count + new.points.len(), Hold::Free);
    hold_sharp(&mut out, new, count);
    let mut near_seam: HashSet<u32> = HashSet::new();
    let normals = new.point_normals();
    // The gap was made for one quad, or it is as wide as what was taken away left it.
    let reach = if is_held { 1.1 } else { 0.57 };
    for rim in rims(&new.faces) {
        // The other way around, side by side with the rim of what he has made.
        let rim: Vec<u32> = rim.into_iter().rev().collect();
        for (theirs, ours) in seams(own, new, &normals, &rim, job.quad, reach) {
            let at = |i: &u32| out.points[*i as usize].as_vec3();
            let ours: Vec<u32> = ours.iter().map(|i| to(*i)).collect();
            let (a, b): (Vec<Vec3>, Vec<Vec3>) = (theirs.iter().map(at).collect(), ours.iter().map(at).collect());
            for (i, j) in sew(&a, &b, job.quad).windows(2).map(|w| (w[0], w[1])) {
                let face = match (j.0 - i.0, j.1 - i.1) {
                    (1, 1) => [theirs[j.0], theirs[i.0], ours[i.1], ours[j.1]],
                    (1, _) => [theirs[j.0], theirs[i.0], ours[i.1], NONE],
                    _ => [theirs[i.0], ours[i.1], ours[j.1], NONE],
                };
                out.faces.push(face);
            }
            near_seam.extend(&ours);
        }
    }
    for i in &near_seam {
        out.hold[*i as usize] = Hold::Free;
    }
    // What lies on a mirror stays there, and so does the edge of what he marked.
    for rim in rims(&out.faces) {
        rim.iter().filter(|i| **i as usize >= count).for_each(|i| out.hold[*i as usize] = Hold::Edge);
    }
    let on_mirror =
        |p: DVec3| mirrors.iter().any(|&(axis, at)| (p[axis] - f64::from(at)).abs() < f64::from(job.quad) * 0.01);
    for p in count..out.points.len() {
        if on_mirror(out.points[p]) {
            out.hold[p] = Hold::Edge;
        }
    }
    if is_held {
        (count..out.points.len()).for_each(|p| out.hold[p] = Hold::Corner);
    }
    tidy::join_up(&mut out);
    tidy::pair_triangles(&mut out);
    end_at_rim(&mut out, count, &on_mirror);
    tidy::relax(&mut out, tree, 12);
    // Only what is new, with new numbers.
    let mut number: HashMap<u32, u32> = HashMap::new();
    let mut points = Vec::new();
    let faces: Vec<[u32; 4]> = out
        .faces
        .iter()
        .map(|f| {
            f.map(|i| {
                if i == NONE || (i as usize) < count {
                    return i;
                }
                *number.entry(i).or_insert_with(|| {
                    points.push(out.points[i as usize].as_vec3());
                    (count + points.len() - 1) as u32
                })
            })
        })
        .collect();
    Added { part: vec![job.part; faces.len()], points, faces }
}

/// Points on edges that bend stay on them.
fn hold_sharp(out: &mut Pulled, new: &QuadMesh, count: usize) {
    let edges = new.edges();
    for (ends, faces) in edges.ends.iter().zip(&edges.faces) {
        let is_sharp = faces[1] != NONE && {
            let [a, b] = faces.map(|f| new.area_normal(f as usize).normalize_or_zero());
            a.dot(b) < 0.8
        };
        if is_sharp {
            ends.iter().for_each(|i| out.hold[count + *i as usize] = Hold::Edge);
        }
    }
}

/// Where the rim of the new quads runs beside his: the points of both, the same way.
fn seams(
    own: &Own<'_>,
    new: &QuadMesh,
    normals: &[Vec3],
    rim: &[u32],
    quad: f32,
    reach: f32,
) -> Vec<(Vec<u32>, Vec<u32>)> {
    let n = rim.len();
    let beside = |i: u32| -> Option<(usize, usize)> {
        let (p, up) = (new.points[i as usize], normals[i as usize]);
        let (far, long) = own.near(p, up)?;
        if far > (long + quad) * reach {
            return None;
        }
        let mut best = None;
        let mut least = f32::INFINITY;
        for (l, ring) in own.rims.iter().enumerate() {
            for (k, v) in ring.iter().enumerate() {
                let d = own.mesh.points[*v as usize].distance(p);
                if d < least && own.point_normals[*v as usize].dot(up) > TURNED {
                    (least, best) = (d, Some((l, k)));
                }
            }
        }
        best.filter(|_| least < (long + quad) * 1.5)
    };
    let found: Vec<Option<(usize, usize)>> = rim.iter().map(|i| beside(*i)).collect();
    // Around both of them, once.
    if let Some((ring, first)) = found[0]
        && found.iter().all(|f| f.is_some_and(|f| f.0 == ring))
    {
        let theirs = &own.rims[ring];
        let m = theirs.len();
        let place = |i: usize| found[i % n].map_or(0, |f| f.1);
        let around: i64 = (0..n)
            .map(|i| {
                let d = (place(i + 1) + m - place(i)) % m;
                if d * 2 > m { d as i64 - m as i64 } else { d as i64 }
            })
            .sum();
        if around == m as i64 {
            let a = (0..=m).map(|i| theirs[(first + i) % m]).collect();
            let b = (0..=n).map(|i| rim[i % n]).collect();
            return vec![(a, b)];
        }
    }
    // Else in stretches, from where it leaves one of his rims.
    let ring_of = |i: usize| found[i % n].map(|f| f.0);
    let Some(start) = (0..n).find(|&i| ring_of(i) != ring_of(i + n - 1)) else { return Vec::new() };
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let Some((ring, from)) = found[(start + i) % n] else {
            i += 1;
            continue;
        };
        let count = (i..n).take_while(|k| ring_of(start + k) == Some(ring)).count();
        let Some((_, to)) = found[(start + i + count - 1) % n] else { break };
        let ours: Vec<u32> = (0..count).map(|k| rim[(start + i + k) % n]).collect();
        i += count;
        let theirs = &own.rims[ring];
        let m = theirs.len();
        let steps = (to + m - from) % m;
        let theirs: Vec<u32> = (0..=steps).map(|k| theirs[(from + k) % m]).collect();
        let long = |mesh: &QuadMesh, all: &[u32]| -> f32 {
            all.windows(2).map(|w| mesh.points[w[0] as usize].distance(mesh.points[w[1] as usize])).sum()
        };
        let (a, b) = (long(own.mesh, &theirs), long(new, &ours));
        if ours.len() > 1 && theirs.len() > 1 && a < b * 2.5 + quad * 2.0 && b < a * 2.5 + quad * 2.0 {
            out.push((theirs, ours));
        }
    }
    out
}

/// Two lines side by side sewn together, with as many quads as will do. Gives the pairs of points that are joined.
fn sew(a: &[Vec3], b: &[Vec3], quad: f32) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let mut cost = vec![f32::INFINITY; n * m];
    let mut from = vec![0u8; n * m];
    cost[0] = 0.0;
    for i in 0..n {
        for j in 0..m {
            if (i, j) == (0, 0) {
                continue;
            }
            let rung = (a[i].distance(b[j]) / quad).powi(2);
            let come = |i: usize, j: usize, more: f32| cost[i * m + j] + rung + more;
            let mut best = (f32::INFINITY, 0);
            if i > 0 && j > 0 {
                best = (come(i - 1, j - 1, 0.0), 3);
            }
            // A triangle must be worth it.
            if i > 0 && come(i - 1, j, 1.2) < best.0 {
                best = (come(i - 1, j, 1.2), 1);
            }
            if j > 0 && come(i, j - 1, 1.2) < best.0 {
                best = (come(i, j - 1, 1.2), 2);
            }
            (cost[i * m + j], from[i * m + j]) = best;
        }
    }
    let mut out = vec![(n - 1, m - 1)];
    let (mut i, mut j) = (n - 1, m - 1);
    while (i, j) != (0, 0) {
        let way = from[i * m + j];
        if way == 0 {
            break;
        }
        i -= usize::from(way & 1);
        j -= usize::from(way >> 1);
        out.push((i, j));
    }
    out.reverse();
    out
}

/// A triangle that is left alone walks to the edge of what he marked, where a point more makes it a
/// quad, or to a mirror.
fn end_at_rim(out: &mut Pulled, count: usize, on_mirror: &dyn Fn(DVec3) -> bool) {
    let triangles =
        |out: &Pulled| -> Vec<usize> { (0..out.faces.len()).filter(|f| out.faces[*f][3] == NONE).collect() };
    for _ in 0..40 {
        let left = triangles(out);
        let Some(&start) = left.first() else { return };
        let all: HashSet<(u32, u32)> = out.faces.iter().flat_map(sides).collect();
        let at = |i: u32| out.points[i as usize];
        let middle = |c: &[u32]| c.iter().map(|i| at(*i)).sum::<DVec3>() / c.len() as f64;
        let from = middle(&out.faces[start][..3]);
        let far = |s: &(u32, u32, usize)| middle(&[s.0, s.1]).distance_squared(from);
        let free = out
            .faces
            .iter()
            .enumerate()
            .flat_map(|(f, face)| sides(face).map(move |(a, b)| (a, b, f)))
            .filter(|(a, b, _)| *a as usize >= count && *b as usize >= count && !all.contains(&(*b, *a)))
            .map(|s| (on_mirror(at(s.0)) && on_mirror(at(s.1)), s))
            .min_by(|(x, a), (y, b)| x.cmp(y).then(far(a).total_cmp(&far(b))));
        let Some((is_mirror, (a, b, f))) = free else { return };
        // One more triangle just outside: the two find each other, and the rim has one point more.
        let inner = middle(QuadMesh::corners(&out.faces[f]));
        let edge = middle(&[a, b]);
        let point = edge + (edge - inner).normalize_or_zero() * at(a).distance(at(b)) * 0.1;
        let before = (out.points.clone(), out.hold.clone(), out.faces.clone());
        out.points.push(point);
        out.hold.push(Hold::Edge);
        out.faces.push([b, a, out.points.len() as u32 - 1, NONE]);
        tidy::join_up(out);
        tidy::pair_triangles(out);
        if triangles(out).len() >= left.len() {
            (out.points, out.hold, out.faces) = before;
            return;
        }
        // At a mirror the triangle stays, for there it becomes a quad with its image.
        if is_mirror {
            let new = out.points.len() as u32 - 1;
            for face in out.faces.iter_mut().filter(|f| f.contains(&new)) {
                let own: Vec<u32> = QuadMesh::corners(face).iter().copied().filter(|v| *v != new).collect();
                if let [a, b, c] = own[..] {
                    *face = [a, b, c, NONE];
                }
            }
            out.points.pop();
            out.hold.pop();
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_mesh::Source;
    use glam::vec3;

    /// A flat sheet of triangles, 4 by 4, looking up.
    fn sheet() -> Piece {
        let n = 24u32;
        let at = |i: u32| i as f32 / n as f32 * 4.0 - 2.0;
        let points = (0..=n).flat_map(|y| (0..=n).map(move |x| vec3(at(x), at(y), 0.0))).collect();
        let mut triangles = Vec::new();
        for y in 0..n {
            for x in 0..n {
                let i = y * (n + 1) + x;
                triangles.extend([[i, i + 1, i + n + 2], [i, i + n + 2, i + n + 1]]);
            }
        }
        Piece::new(&Source::solid("sheet", points, triangles), 0)
    }

    /// Quads from one corner to the other, `q` long, without those in the middle.
    fn frame(from: i32, to: i32, hole: i32, q: f32) -> QuadMesh {
        let mut mesh = QuadMesh::default();
        let n = (to - from + 1) as u32;
        for y in from..=to {
            mesh.points.extend((from..=to).map(|x| vec3(x as f32 * q, y as f32 * q, 0.0)));
        }
        for y in from..to {
            for x in from..to {
                if (-hole..hole).contains(&x) && (-hole..hole).contains(&y) {
                    continue;
                }
                let i = (y - from) as u32 * n + (x - from) as u32;
                mesh.faces.push([i, i + 1, i + n + 1, i + n]);
                mesh.part.push(0);
            }
        }
        mesh.compact();
        mesh
    }

    fn job<'a>(marks: &'a [Mark], quad: f32, settings: &'a Settings, mirrors: &'a [Mirror]) -> Job<'a> {
        Job { part: 0, marks, is_whole: marks.is_empty(), quad, settings, steps: &[], mirrors, near: 1e-3 }
    }

    /// All hangs together, looks up, and has this many rims.
    fn check(mesh: &QuadMesh, rim_count: usize) {
        let mut seen = HashSet::new();
        assert!(mesh.faces.iter().flat_map(sides).all(|s| seen.insert(s)), "two faces go the same way");
        assert!((0..mesh.faces.len()).all(|f| mesh.area_normal(f).z > 0.0), "a fold");
        let all = rims(&mesh.faces);
        let show: Vec<Vec<[f32; 2]>> =
            all.iter().map(|r| r.iter().map(|i| mesh.points[*i as usize].truncate().to_array()).collect()).collect();
        assert_eq!(all.len(), rim_count, "{show:?}");
    }

    #[test]
    fn a_large_hole_is_filled_and_joined_all_around() {
        for (hole, q, quad) in [(3, 0.3, 0.3), (4, 0.25, 0.2), (2, 0.4, 0.2)] {
            let mut mesh = frame(-hole - 2, hole + 2, hole, q);
            let settings = Settings::default();
            let marks = [Mark { path: vec![Vec3::ZERO], radius: hole as f32 * q * 1.45, away: false }];
            let added = fill(&sheet(), &mesh, &job(&marks, quad, &settings, &[])).unwrap();
            let before = mesh.clone();
            added.put_on(&mut mesh);
            assert_eq!(mesh.points[..before.points.len()], before.points[..]);
            check(&mesh, 1);
            let area: f32 = (0..mesh.faces.len()).map(|f| mesh.area_normal(f).z / 2.0).sum();
            assert!((area - ((hole + 2) as f32 * 2.0 * q).powi(2)).abs() < 1e-2);
            assert!(mesh.faces.len() - mesh.quad_count() <= 1, "{hole}: {}", mesh.faces.len() - mesh.quad_count());
        }
    }

    #[test]
    fn a_small_hole_is_filled_with_a_grid() {
        let mut mesh = frame(-3, 3, 1, 0.3);
        let settings = Settings::default();
        let marks = [Mark { path: vec![Vec3::ZERO], radius: 0.6, away: false }];
        fill(&sheet(), &mesh, &job(&marks, 0.3, &settings, &[])).unwrap().put_on(&mut mesh);
        check(&mesh, 1);
        assert_eq!((mesh.faces.len(), mesh.quad_count()), (36, 36));
    }

    #[test]
    fn all_around_what_he_has_made_is_filled() {
        let mut mesh = frame(-2, 2, 0, 0.3);
        let settings = Settings::default();
        fill(&sheet(), &mesh, &job(&[], 0.3, &settings, &[])).unwrap().put_on(&mut mesh);
        check(&mesh, 1);
        let area: f32 = (0..mesh.faces.len()).map(|f| mesh.area_normal(f).z / 2.0).sum();
        assert!((area - 16.0).abs() < 0.05, "{area}");
        assert_eq!(mesh.faces.len(), mesh.quad_count());
    }

    #[test]
    fn beside_what_he_has_made_it_joins_only_there() {
        let _ = env_logger::try_init();
        let mut mesh = frame(-3, 3, 0, 0.2);
        let before = mesh.faces.len();
        let settings = Settings::default();
        let marks = [Mark { path: vec![vec3(0.7, -0.2, 0.0), vec3(0.7, 0.2, 0.0)], radius: 0.6, away: false }];
        fill(&sheet(), &mesh, &job(&marks, 0.2, &settings, &[])).unwrap().put_on(&mut mesh);
        check(&mesh, 1);
        assert!(mesh.faces.len() > before + 12, "{}", mesh.faces.len() - before);
        // Nothing marked, nothing made.
        assert!(fill(&sheet(), &mesh, &job(&[Mark { away: true, ..marks[0].clone() }], 0.2, &settings, &[])).is_none());
    }

    #[test]
    fn both_sides_of_a_mirror_are_alike() {
        let mut mesh = frame(-2, 2, 0, 0.3);
        let settings = Settings::default();
        let marks = [Mark { path: vec![vec3(-0.8, 0.0, 0.0), vec3(0.0, 1.0, 0.0)], radius: 0.6, away: false }];
        fill(&sheet(), &mesh, &job(&marks, 0.25, &settings, &[(0, 0.0)])).unwrap().put_on(&mut mesh);
        check(&mesh, 1);
        let has = |p: Vec3| mesh.points.iter().any(|q| q.distance(p) < 1e-3);
        assert!(mesh.points.iter().all(|p| has(vec3(-p.x, p.y, p.z))));
    }
}
