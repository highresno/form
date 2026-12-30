//! A mesh that is worked on by hand: points, edges and faces are chosen, and moved, drawn out, merged, filled or taken
//! away. What is not touched stays as it is.

use app_mesh::{Edges, NONE, QuadMesh};
use glam::{Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The mesh, and where its corners lie on the map of the file it came from. No places when a new map is to be made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HandMesh {
    pub mesh: QuadMesh,
    pub uvs: Vec<[Vec2; 4]>,
}

impl From<QuadMesh> for HandMesh {
    fn from(mesh: QuadMesh) -> Self {
        Self { mesh, uvs: Vec::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    Point,
    Edge,
    #[default]
    Face,
}

/// An edge by its two points, the lower number first.
pub type Ends = [u32; 2];

pub fn ends(a: u32, b: u32) -> Ends {
    [a.min(b), a.max(b)]
}

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    Point(u32),
    Edge(Ends),
    Face(u32),
}

/// What he has chosen, all of one kind.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Picked {
    pub kind: Kind,
    pub points: BTreeSet<u32>,
    pub edges: BTreeSet<Ends>,
    pub faces: BTreeSet<u32>,
}

pub(crate) fn sides(face: &[u32; 4]) -> impl Iterator<Item = (u32, u32)> + '_ {
    let c = QuadMesh::corners(face);
    (0..c.len()).map(move |i| (c[i], c[(i + 1) % c.len()]))
}

impl Picked {
    pub fn is_empty(&self) -> bool {
        self.points.is_empty() && self.edges.is_empty() && self.faces.is_empty()
    }

    pub fn clear(&mut self) {
        *self = Self { kind: self.kind, ..Self::default() };
    }

    pub fn has(&self, e: Element) -> bool {
        match e {
            Element::Point(p) => self.points.contains(&p),
            Element::Edge(e) => self.edges.contains(&e),
            Element::Face(f) => self.faces.contains(&f),
        }
    }

    pub fn put(&mut self, e: Element, on: bool) {
        match (e, on) {
            (Element::Point(p), true) => _ = self.points.insert(p),
            (Element::Point(p), false) => _ = self.points.remove(&p),
            (Element::Edge(e), true) => _ = self.edges.insert(e),
            (Element::Edge(e), false) => _ = self.edges.remove(&e),
            (Element::Face(f), true) => _ = self.faces.insert(f),
            (Element::Face(f), false) => _ = self.faces.remove(&f),
        }
    }

    /// Every point that is touched.
    pub fn all_points(&self, mesh: &QuadMesh) -> BTreeSet<u32> {
        let mut out = self.points.clone();
        out.extend(self.edges.iter().flatten());
        out.extend(self.faces.iter().filter_map(|f| mesh.faces.get(*f as usize)).flat_map(QuadMesh::corners));
        out
    }

    /// The same place, as another kind: what lies wholly within what was chosen.
    pub fn turn_to(&mut self, kind: Kind, mesh: &QuadMesh) {
        if kind == self.kind {
            return;
        }
        let points = self.all_points(mesh);
        let mut new = Self { kind, ..Self::default() };
        let from_faces = self.kind == Kind::Face;
        match kind {
            Kind::Point => new.points = points,
            Kind::Edge | Kind::Face => {
                for (f, face) in mesh.faces.iter().enumerate() {
                    if from_faces && !self.faces.contains(&(f as u32)) {
                        continue;
                    }
                    if kind == Kind::Face {
                        let is_in = match self.kind {
                            Kind::Edge => sides(face).all(|(a, b)| self.edges.contains(&ends(a, b))),
                            _ => QuadMesh::corners(face).iter().all(|p| points.contains(p)),
                        };
                        if is_in {
                            new.faces.insert(f as u32);
                        }
                        continue;
                    }
                    let own = sides(face).filter(|(a, b)| points.contains(a) && points.contains(b));
                    new.edges.extend(own.map(|(a, b)| ends(a, b)));
                }
            }
        }
        *self = new;
    }

    /// Drops what is not in the mesh, as after a step back.
    pub fn tidy(&mut self, mesh: &QuadMesh) {
        self.points.retain(|p| (*p as usize) < mesh.points.len());
        self.faces.retain(|f| (*f as usize) < mesh.faces.len());
        if !self.edges.is_empty() {
            let all: HashSet<Ends> = mesh.faces.iter().flat_map(sides).map(|(a, b)| ends(a, b)).collect();
            self.edges.retain(|e| all.contains(e));
        }
    }

    /// The same with the points under other numbers. `NONE`: gone.
    pub fn renumber(&mut self, new: &[u32]) {
        let to = |p: u32| new.get(p as usize).copied().filter(|n| *n != NONE);
        self.points = self.points.iter().filter_map(|p| to(*p)).collect();
        self.edges =
            self.edges.iter().filter_map(|[a, b]| Some(ends(to(*a)?, to(*b)?))).filter(|[a, b]| a != b).collect();
    }

    /// All that hangs together with it.
    pub fn grow_whole(&mut self, mesh: &QuadMesh) {
        let kind = self.kind;
        let mut groups: Vec<u32> = (0..mesh.points.len() as u32).collect();
        fn root(groups: &mut [u32], mut i: u32) -> u32 {
            while groups[i as usize] != i {
                groups[i as usize] = groups[groups[i as usize] as usize];
                i = groups[i as usize];
            }
            i
        }
        for face in &mesh.faces {
            for (a, b) in sides(face) {
                let (a, b) = (root(&mut groups, a), root(&mut groups, b));
                groups[a as usize] = b;
            }
        }
        let wanted: HashSet<u32> = self.all_points(mesh).iter().map(|p| root(&mut groups, *p)).collect();
        let mut all = Self { kind: Kind::Face, ..Self::default() };
        for (f, face) in mesh.faces.iter().enumerate() {
            if wanted.contains(&root(&mut groups, face[0])) {
                all.faces.insert(f as u32);
            }
        }
        all.turn_to(kind, mesh);
        *self = all;
    }
}

// ---- symmetry ----

/// A mirror: which way it looks, and where it stands.
pub type Mirror = (usize, f32);

pub(crate) fn flipped(mut p: Vec3, (axis, at): Mirror) -> Vec3 {
    p[axis] = 2.0 * at - p[axis];
    p
}

/// Finds the point at a place.
pub(crate) struct Near<'a> {
    mesh: &'a QuadMesh,
    cells: HashMap<[i32; 3], Vec<u32>>,
    near: f32,
}

impl<'a> Near<'a> {
    pub fn new(mesh: &'a QuadMesh, near: f32) -> Self {
        let mut cells: HashMap<[i32; 3], Vec<u32>> = HashMap::with_capacity(mesh.points.len());
        for (i, p) in mesh.points.iter().enumerate() {
            cells.entry(Self::cell(*p, near)).or_default().push(i as u32);
        }
        Self { mesh, cells, near }
    }

    fn cell(p: Vec3, near: f32) -> [i32; 3] {
        (p / near).to_array().map(|x| x.floor() as i32)
    }

    pub fn at(&self, p: Vec3) -> Option<u32> {
        let [x, y, z] = Self::cell(p, self.near);
        let far = |i: &u32| self.mesh.points[*i as usize].distance(p);
        let around = (0..27).filter_map(|k| {
            let step = |n: i32| n % 3 - 1;
            let key = [x.checked_add(step(k))?, y.checked_add(step(k / 3))?, z.checked_add(step(k / 9))?];
            self.cells.get(&key)
        });
        around.flatten().copied().filter(|i| far(i) < self.near).min_by(|a, b| far(a).total_cmp(&far(b)))
    }
}

/// A point that is moved. It goes where its leader goes, seen in the mirrors it stands behind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Follow {
    pub point: u32,
    pub lead: u32,
    flip: [bool; 3],
    /// It stands on the mirror and stays there.
    pin: [bool; 3],
}

impl Follow {
    /// Where it goes when its leader goes to `p`.
    pub fn place(&self, mut p: Vec3, mirrors: &[Mirror]) -> Vec3 {
        for &(axis, at) in mirrors {
            if self.pin[axis] {
                p[axis] = at;
            } else if self.flip[axis] {
                p[axis] = 2.0 * at - p[axis];
            }
        }
        p
    }

    /// Only put back on the mirrors it stands on.
    pub fn place_on_mirror(&self, mut p: Vec3, mirrors: &[Mirror]) -> Vec3 {
        mirrors.iter().filter(|(axis, _)| self.pin[*axis]).for_each(|&(axis, at)| p[axis] = at);
        p
    }
}

/// The points and those that mirror them. When both of a pair are chosen, the one on the side of `main` leads.
pub fn followers(mesh: &QuadMesh, points: &BTreeSet<u32>, mirrors: &[Mirror], main: Vec3, near: f32) -> Vec<Follow> {
    let alone = |p: u32| Follow { point: p, lead: p, flip: [false; 3], pin: [false; 3] };
    let mut all: BTreeMap<u32, Follow> =
        points.iter().filter(|p| (**p as usize) < mesh.points.len()).map(|p| (*p, alone(*p))).collect();
    if mirrors.is_empty() {
        return all.into_values().collect();
    }
    let find = Near::new(mesh, near);
    for &mirror in mirrors {
        let (axis, at) = mirror;
        let now: Vec<Follow> = all.values().copied().collect();
        for f in now {
            let p = mesh.points[f.point as usize];
            if (p[axis] - at).abs() < near {
                if let Some(f) = all.get_mut(&f.point) {
                    f.pin[axis] = true;
                }
                continue;
            }
            let Some(twin) = find.at(flipped(p, mirror)).filter(|t| *t != f.point) else { continue };
            let leads = (p[axis] - at) * (main[axis] - at) >= 0.0;
            if all.contains_key(&twin) && !leads {
                continue;
            }
            // As it is now, not as it was when this mirror's turn began.
            let mut new = all.get(&f.point).copied().unwrap_or(f);
            new.point = twin;
            new.flip[axis] = !new.flip[axis];
            all.insert(twin, new);
        }
    }
    all.into_values().collect()
}

/// What is chosen, with the same on the other side of each mirror.
pub fn on_both_sides(mesh: &QuadMesh, picked: &Picked, mirrors: &[Mirror], near: f32) -> Picked {
    let mut all = picked.clone();
    if mirrors.is_empty() || picked.is_empty() {
        return all;
    }
    let find = Near::new(mesh, near);
    for &mirror in mirrors {
        let twins: HashMap<u32, u32> = all
            .all_points(mesh)
            .into_iter()
            .filter_map(|p| Some((p, find.at(flipped(*mesh.points.get(p as usize)?, mirror))?)))
            .collect();
        let to = |p: &u32| twins.get(p).copied();
        let points: Vec<u32> = all.points.iter().filter_map(to).collect();
        let edges: HashSet<Ends> = all.edges.iter().filter_map(|[a, b]| Some(ends(to(a)?, to(b)?))).collect();
        let faces: HashSet<Vec<u32>> = all
            .faces
            .iter()
            .filter_map(|f| {
                let mut own: Vec<u32> =
                    QuadMesh::corners(mesh.faces.get(*f as usize)?).iter().map(to).collect::<Option<_>>()?;
                own.sort_unstable();
                Some(own)
            })
            .collect();
        all.points.extend(points);
        if !edges.is_empty() || !faces.is_empty() {
            for (f, face) in mesh.faces.iter().enumerate() {
                all.edges.extend(sides(face).map(|(a, b)| ends(a, b)).filter(|e| edges.contains(e)));
                if !faces.is_empty() {
                    let mut own = QuadMesh::corners(face).to_vec();
                    own.sort_unstable();
                    if faces.contains(&own) {
                        all.faces.insert(f as u32);
                    }
                }
            }
        }
    }
    all
}

// ---- changes ----

/// How far apart two points can be and still be each other's mirror image.
pub fn near_of(size: f32) -> f32 {
    (size * 5e-4).max(1e-6)
}

impl HandMesh {
    /// More faces, some of them between points that are there. The map of the file says nothing about them.
    pub fn add(&mut self, new: &crate::fill::Added) {
        new.put_on(&mut self.mesh);
        self.uvs.clear();
    }

    fn add_face(&mut self, face: [u32; 4], part: u32) {
        self.mesh.faces.push(face);
        self.mesh.part.push(part);
        // It has no place on the map of the file.
        self.uvs.clear();
    }

    /// Only the faces for which `keep` says so, and the points they use. Gives the new number of every point.
    pub fn keep_faces(&mut self, keep: impl Fn(usize) -> bool) -> Vec<u32> {
        let which: Vec<bool> = (0..self.mesh.faces.len()).map(keep).collect();
        let mut a = which.iter();
        self.mesh.faces.retain(|_| a.next() == Some(&true));
        let mut b = which.iter();
        self.mesh.part.retain(|_| b.next() == Some(&true));
        let mut c = which.iter();
        self.uvs.retain(|_| c.next() == Some(&true));
        self.mesh.compact()
    }

    /// New faces out from open edges, or from around the chosen faces. Gives the new point for each old one. The new
    /// points lie where the old ones do. None: there was nothing to draw out.
    pub fn extrude(&mut self, picked: &Picked) -> Option<BTreeMap<u32, u32>> {
        let edges = self.mesh.edges();
        let mut made: BTreeMap<u32, u32> = BTreeMap::new();
        let mut new = |points: &mut Vec<Vec3>, p: u32| {
            *made.entry(p).or_insert_with(|| {
                points.push(points[p as usize]);
                points.len() as u32 - 1
            })
        };
        let mut faces = Vec::new();
        if picked.kind == Kind::Face {
            let inside = |f: u32| f != NONE && picked.faces.contains(&f);
            for (e, own) in edges.faces.iter().enumerate() {
                let f = match own.map(inside) {
                    [true, false] => own[0],
                    [false, true] => own[1],
                    _ => continue,
                };
                let Some((a, b)) = sides(&self.mesh.faces[f as usize])
                    .find(|(a, b)| ends(*a, *b) == ends(edges.ends[e][0], edges.ends[e][1]))
                else {
                    continue;
                };
                let (c, d) = (new(&mut self.mesh.points, b), new(&mut self.mesh.points, a));
                faces.push(([a, b, c, d], self.mesh.part[f as usize]));
            }
        } else {
            let is_in = |[a, b]: Ends| match picked.kind {
                Kind::Edge => picked.edges.contains(&ends(a, b)),
                _ => picked.points.contains(&a) && picked.points.contains(&b),
            };
            for (&[a, b], own) in edges.ends.iter().zip(&edges.faces) {
                if own[1] == NONE && is_in([a, b]) {
                    let (c, d) = (new(&mut self.mesh.points, a), new(&mut self.mesh.points, b));
                    faces.push(([b, a, c, d], self.mesh.part[own[0] as usize]));
                }
            }
        }
        if faces.is_empty() {
            return None;
        }
        for f in &picked.faces {
            let Some(face) = self.mesh.faces.get_mut(*f as usize) else { continue };
            for i in face.iter_mut() {
                *i = made.get(i).copied().unwrap_or(*i);
            }
        }
        faces.into_iter().for_each(|(face, part)| self.add_face(face, part));
        Some(made)
    }

    /// Takes the chosen faces away, or those that touch the chosen edges or points.
    pub fn delete(&mut self, picked: &Picked) -> bool {
        let count = self.mesh.faces.len();
        let faces = self.mesh.faces.clone();
        self.keep_faces(|f| {
            let is_gone = match picked.kind {
                Kind::Face => picked.faces.contains(&(f as u32)),
                Kind::Edge => sides(&faces[f]).any(|(a, b)| picked.edges.contains(&ends(a, b))),
                Kind::Point => QuadMesh::corners(&faces[f]).iter().any(|p| picked.points.contains(p)),
            };
            !is_gone
        });
        self.mesh.faces.len() != count
    }

    /// Each group becomes one point. Gives the new number of every point.
    pub fn merge(&mut self, groups: &[(Vec<u32>, Vec3)]) -> Vec<u32> {
        let mut to: Vec<u32> = (0..self.mesh.points.len() as u32).collect();
        for (group, at) in groups {
            let Some(&first) = group.first() else { continue };
            self.mesh.points[first as usize] = *at;
            group.iter().for_each(|p| to[*p as usize] = first);
        }
        let mut seen: HashSet<Vec<u32>> = HashSet::new();
        let mut keep = Vec::with_capacity(self.mesh.faces.len());
        for (f, face) in self.mesh.faces.iter_mut().enumerate() {
            let count = QuadMesh::corners(face).len();
            if face[..count].iter().all(|p| to[*p as usize] == *p) {
                keep.push(true);
                continue;
            }
            let new: Vec<u32> = face[..count].iter().map(|p| to[*p as usize]).collect();
            // Corners that have fallen together with the one before them go away.
            let left: Vec<usize> = (0..count).filter(|&k| new[k] != new[(k + count - 1) % count]).collect();
            let mut own: Vec<u32> = left.iter().map(|&k| new[k]).collect();
            for k in 0..4 {
                face[k] = own.get(k).copied().unwrap_or(NONE);
            }
            if let Some(uv) = self.uvs.get_mut(f) {
                let old = *uv;
                (0..4).for_each(|k| uv[k] = left.get(k).map_or(Vec2::ZERO, |&l| old[l]));
            }
            own.sort_unstable();
            let is_flat = own.len() < 3 || own.windows(2).any(|w| w[0] == w[1]);
            keep.push(!is_flat && seen.insert(own));
        }
        let new = self.keep_faces(|f| keep[f]);
        to.iter().map(|p| new[*p as usize]).collect()
    }

    /// A face between three or four points, turned as those beside it, else towards `up`. False: it can not be there.
    pub fn fill(&mut self, points: &[u32], up: Vec3) -> bool {
        if !(3..=4).contains(&points.len()) || points.iter().collect::<HashSet<_>>().len() != points.len() {
            return false;
        }
        let edges = self.mesh.edges();
        let at = |p: u32| self.mesh.points[p as usize];
        let middle = points.iter().map(|p| at(*p)).sum::<Vec3>() / points.len() as f32;
        // Around the middle, so that the sides do not cross.
        let flat = {
            let d: Vec<Vec3> = points.iter().map(|p| at(*p) - middle).collect();
            let mut best = Vec3::ZERO;
            for i in 0..d.len() {
                for j in 0..i {
                    let n = d[i].cross(d[j]);
                    if n.length_squared() > best.length_squared() {
                        best = n;
                    }
                }
            }
            if best.dot(up) < 0.0 { -best } else { best }
        }
        .normalize_or_zero();
        if flat == Vec3::ZERO {
            return false;
        }
        let side = flat.any_orthonormal_vector();
        let other = flat.cross(side);
        let turn = |p: &u32| {
            let d = at(*p) - middle;
            d.dot(other).atan2(d.dot(side))
        };
        let mut order = points.to_vec();
        order.sort_by(|a, b| turn(a).total_cmp(&turn(b)));
        self.add_between(&order, &edges)
    }

    /// The face with its corners in this order, or the other way around when those beside it want that.
    pub fn add_between(&mut self, order: &[u32], edges: &Edges) -> bool {
        let n = order.len();
        let wanted: HashMap<Ends, bool> =
            (0..n).map(|i| (order[i], order[(i + 1) % n])).map(|(a, b)| (ends(a, b), a < b)).collect();
        let (mut turned, mut part) = (0i32, None);
        for (e, own) in edges.ends.iter().zip(&edges.faces) {
            if let Some(&is_up) = wanted.get(&ends(e[0], e[1])) {
                if own[1] != NONE {
                    return false;
                }
                // The first face goes from the first end to the second. The one beside it must go back.
                turned += if (e[0] < e[1]) == is_up { 1 } else { -1 };
                part = self.mesh.part.get(own[0] as usize).copied();
            }
        }
        let mut key = order.to_vec();
        key.sort_unstable();
        let is_there = self.mesh.faces.iter().any(|f| {
            let mut own = QuadMesh::corners(f).to_vec();
            own.sort_unstable();
            own == key
        });
        if is_there {
            return false;
        }
        let mut order = order.to_vec();
        if turned > 0 {
            order.reverse();
        }
        // The first corners tell which part it belongs to when no face lies beside it.
        let part = part.unwrap_or_else(|| {
            let near = self.mesh.faces.iter().position(|f| QuadMesh::corners(f).contains(&order[0]));
            near.map_or(0, |f| self.mesh.part[f])
        });
        self.add_face([order[0], order[1], order[2], order.get(3).copied().unwrap_or(NONE)], part);
        true
    }
}

/// The edges end to end through an edge, or along the rim. It stops where it is not clear which way it goes.
pub fn edge_loop(edges: &Edges, start: u32) -> Vec<u32> {
    let mut around: HashMap<u32, Vec<u32>> = HashMap::new();
    for (e, own) in edges.ends.iter().enumerate() {
        own.iter().for_each(|p| around.entry(*p).or_default().push(e as u32));
    }
    let is_rim = |e: u32| edges.faces[e as usize][1] == NONE;
    let next = |edge: u32, point: u32| -> Option<u32> {
        let near = around.get(&point)?;
        if is_rim(edge) {
            let mut others = near.iter().copied().filter(|&e| e != edge && is_rim(e));
            return others.next().filter(|_| others.next().is_none());
        }
        if near.len() != 4 || near.iter().any(|&e| is_rim(e)) {
            return None;
        }
        let own = edges.faces[edge as usize];
        near.iter().copied().find(|&e| e != edge && !edges.faces[e as usize].iter().any(|f| own.contains(f)))
    };
    let mut out = vec![start];
    for end in 0..2 {
        let (mut edge, mut point) = (start, edges.ends[start as usize][end]);
        while let Some(e) = next(edge, point) {
            if out.contains(&e) {
                break;
            }
            out.push(e);
            let [a, b] = edges.ends[e as usize];
            point = if a == point { b } else { a };
            edge = e;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{vec2, vec3};

    /// `n` by `n` quads, from -1 to 1.
    fn sheet(n: u32) -> HandMesh {
        let at = |i: u32| i as f32 / n as f32 * 2.0 - 1.0;
        let mut mesh = QuadMesh::default();
        for y in 0..=n {
            mesh.points.extend((0..=n).map(|x| vec3(at(x), at(y), 0.0)));
        }
        let mut uvs = Vec::new();
        for y in 0..n {
            for x in 0..n {
                let i = y * (n + 1) + x;
                mesh.faces.push([i, i + 1, i + n + 2, i + n + 1]);
                mesh.part.push(0);
                uvs.push([i, i + 1, i + n + 2, i + n + 1].map(|i| mesh.points[i as usize].truncate()));
            }
        }
        HandMesh { mesh, uvs }
    }

    /// Two faces beside each other go opposite ways along the edge between them.
    fn is_even(mesh: &QuadMesh) -> bool {
        let mut seen = HashSet::new();
        mesh.faces.iter().flat_map(sides).all(|s| seen.insert(s))
    }

    fn picked(kind: Kind, points: &[u32], edges: &[Ends], faces: &[u32]) -> Picked {
        let (points, edges) = (points.iter().copied().collect(), edges.iter().copied().collect());
        Picked { kind, points, edges, faces: faces.iter().copied().collect() }
    }

    #[test]
    fn open_edges_are_drawn_out_into_a_row() {
        let mut hand = sheet(2);
        let made = hand.extrude(&picked(Kind::Edge, &[], &[[0, 1], [1, 2]], &[])).unwrap();
        assert_eq!((made.len(), hand.mesh.faces.len(), hand.mesh.points.len()), (3, 6, 12));
        assert!(is_even(&hand.mesh) && hand.uvs.is_empty());
        // An edge with faces on both sides has nowhere to go.
        assert!(sheet(2).extrude(&picked(Kind::Edge, &[], &[[1, 4]], &[])).is_none());
    }

    #[test]
    fn faces_are_drawn_out_with_a_wall_around_them() {
        let mut hand = sheet(3);
        let made = hand.extrude(&picked(Kind::Face, &[], &[], &[4])).unwrap();
        assert_eq!((made.len(), hand.mesh.faces.len()), (4, 13));
        made.values().for_each(|p| hand.mesh.points[*p as usize].z = 1.0);
        assert!(is_even(&hand.mesh));
        assert_eq!(hand.mesh.edges().faces.iter().filter(|f| f[1] == NONE).count(), 12);
        assert!(hand.mesh.area_normal(4).z > 0.0);
    }

    #[test]
    fn what_is_deleted_takes_its_loose_points_and_keeps_the_map() {
        let mut hand = sheet(2);
        assert!(hand.delete(&picked(Kind::Face, &[], &[], &[0])));
        assert_eq!((hand.mesh.points.len(), hand.mesh.faces.len(), hand.uvs.len()), (8, 3, 3));
        for (face, uv) in hand.mesh.faces.iter().zip(&hand.uvs) {
            (0..4).for_each(|k| assert_eq!(hand.mesh.points[face[k] as usize].truncate(), uv[k]));
        }
        let mut hand = sheet(2);
        assert!(hand.delete(&picked(Kind::Point, &[4], &[], &[])));
        assert!(hand.mesh.faces.is_empty() && hand.mesh.points.is_empty());
    }

    #[test]
    fn merged_points_leave_triangles_and_no_flat_faces() {
        let mut hand = sheet(2);
        let new = hand.merge(&[(vec![0, 1], vec3(-0.5, -1.0, 0.0))]);
        assert_eq!((hand.mesh.points.len(), hand.mesh.faces.len(), hand.mesh.quad_count()), (8, 4, 3));
        assert_eq!(new[0], new[1]);
        assert_eq!(hand.mesh.points[new[0] as usize], vec3(-0.5, -1.0, 0.0));
        assert!(is_even(&hand.mesh));
        let mut hand = sheet(1);
        hand.merge(&[(vec![0, 1, 2], Vec3::ZERO)]);
        assert!(hand.mesh.faces.is_empty());
    }

    #[test]
    fn a_hole_is_filled_the_way_its_neighbours_look() {
        for corners in [[5, 6, 10, 9], [10, 5, 9, 6]] {
            let mut hand = sheet(3);
            hand.keep_faces(|f| f != 4);
            let at = |p: u32| sheet(3).mesh.points[p as usize];
            let own = corners.map(|p| hand.mesh.points.iter().position(|q| *q == at(p)).unwrap() as u32);
            assert!(hand.fill(&own, Vec3::NEG_Z));
            assert!(is_even(&hand.mesh));
            assert!(!hand.fill(&own, Vec3::NEG_Z));
            assert_eq!(hand.mesh.faces.len(), 9);
        }
    }

    #[test]
    fn the_other_side_follows_and_the_middle_stays_in_the_mirror() {
        let mesh = sheet(4).mesh;
        let all = followers(&mesh, &[0, 2].into(), &[(0, 0.0)], mesh.points[0], 1e-3);
        let place = |p: u32| {
            let f = all.iter().find(|f| f.point == p).unwrap();
            f.place(mesh.points[f.lead as usize] + vec3(0.1, 0.2, 0.3), &[(0, 0.0)])
        };
        assert_eq!(all.len(), 3);
        assert!(place(0).distance(vec3(-0.9, -0.8, 0.3)) < 1e-6);
        assert!(place(4).distance(vec3(0.9, -0.8, 0.3)) < 1e-6);
        assert!(place(2).distance(vec3(0.0, -0.8, 0.3)) < 1e-6);
        // Both chosen: the one he holds leads.
        let all = followers(&mesh, &[0, 4].into(), &[(0, 0.0)], mesh.points[4], 1e-3);
        assert!(all.len() == 2 && all.iter().all(|f| f.lead == 4));
        // Two mirrors: one point leads three.
        let all = followers(&mesh, &[0].into(), &[(0, 0.0), (1, 0.0)], mesh.points[0], 1e-3);
        assert_eq!(all.iter().map(|f| f.point).collect::<Vec<_>>(), [0, 4, 20, 24]);
        let last = all[3].place(vec3(-0.9, -0.7, 0.0), &[(0, 0.0), (1, 0.0)]);
        assert!(last.distance(vec3(0.9, 0.7, 0.0)) < 1e-6);
    }

    #[test]
    fn the_same_is_chosen_on_the_other_side() {
        let mesh = sheet(4).mesh;
        let both = |p: Picked| on_both_sides(&mesh, &p, &[(0, 0.0)], 1e-3);
        assert_eq!(both(picked(Kind::Face, &[], &[], &[0])).faces, [0, 3].into());
        assert_eq!(both(picked(Kind::Edge, &[], &[[0, 1]], &[])).edges, [[0, 1], [3, 4]].into());
        assert_eq!(both(picked(Kind::Point, &[2], &[], &[])).points, [2].into());
    }

    #[test]
    fn what_is_chosen_is_turned_into_another_kind() {
        let mesh = sheet(2).mesh;
        let mut p = picked(Kind::Face, &[], &[], &[0]);
        p.turn_to(Kind::Edge, &mesh);
        assert_eq!(p.edges, [[0, 1], [0, 3], [1, 4], [3, 4]].into());
        p.turn_to(Kind::Face, &mesh);
        assert_eq!(p.faces, [0].into());
        p.turn_to(Kind::Point, &mesh);
        assert_eq!(p.points, [0, 1, 3, 4].into());
        p.grow_whole(&mesh);
        assert_eq!(p.points.len(), 9);
    }

    #[test]
    fn a_loop_goes_on_to_the_rim_and_around_it() {
        let hand = sheet(3);
        let edges = hand.mesh.edges();
        let of = |a, b| edges.ends.iter().position(|e| ends(e[0], e[1]) == ends(a, b)).unwrap() as u32;
        assert_eq!(edge_loop(&edges, of(5, 6)).len(), 3);
        assert_eq!(edge_loop(&edges, of(0, 1)).len(), 12);
    }

    #[test]
    fn a_loop_put_in_or_taken_out_keeps_the_map() {
        use crate::steps::{Step, apply_on_all_sides};
        let is_right = |h: &HandMesh| {
            assert_eq!(h.uvs.len(), h.mesh.faces.len());
            for (face, uv) in h.mesh.faces.iter().zip(&h.uvs) {
                (0..4).for_each(|k| assert!(h.mesh.points[face[k] as usize].truncate().distance(uv[k]) < 1e-5));
            }
        };
        let mut hand = sheet(3);
        let step = Step::AddLoop { at: vec3(-0.66, -1.0, 0.0), along: Vec3::X, place: 0.25 };
        assert!(apply_on_all_sides(&mut hand, &step, &[(0, 0.0)], None));
        assert_eq!(hand.mesh.faces.len(), 15);
        is_right(&hand);
        let step = Step::RemoveLoop { at: vec3(-0.33, 0.0, 0.0), along: Vec3::Y };
        assert!(apply_on_all_sides(&mut hand, &step, &[], None));
        assert_eq!(hand.mesh.faces.len(), 12);
        is_right(&hand);
        // Where the map is cut along the line, the two sides can not become one.
        let mut hand = sheet(3);
        [0, 3, 6].into_iter().for_each(|f: usize| hand.uvs[f].iter_mut().for_each(|p| *p += vec2(5.0, 0.0)));
        assert!(apply_on_all_sides(&mut hand, &step, &[], None));
        assert!(hand.uvs.is_empty());
    }
}
