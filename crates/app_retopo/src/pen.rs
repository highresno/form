//! Drawing quads one by one or in a row, and cutting the ones that are there.

use crate::hand::{Ends, HandMesh, Mirror, Near, ends, flipped, sides};
use app_mesh::{Edges, NONE, QuadMesh};
use glam::{Vec2, Vec3};
use std::collections::{HashMap, HashSet};

/// A corner of what is being drawn: a point that is there already, or a new one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dot {
    Point(u32),
    New(Vec3),
}

impl Dot {
    pub fn at(self, mesh: &QuadMesh) -> Vec3 {
        match self {
            Self::Point(p) => mesh.points.get(p as usize).copied().unwrap_or_default(),
            Self::New(p) => p,
        }
    }
}

/// An edge with a face on one side only, and which way the free side is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Open {
    pub ends: [u32; 2],
    out: Vec3,
    /// The way its face looks.
    pub up: Vec3,
}

impl Open {
    /// Which way the free side is.
    pub fn out(&self) -> Vec3 {
        self.out
    }
}

pub fn open_edges(mesh: &QuadMesh, edges: &Edges) -> Vec<Open> {
    let all = edges.ends.iter().zip(&edges.faces).filter(|(_, f)| f[1] == NONE && f[0] != NONE);
    all.map(|(e, f)| free_side(mesh, *e, f[0] as usize)).collect()
}

/// Straight out from the edge, away from its face.
fn free_side(mesh: &QuadMesh, ends: [u32; 2], face: usize) -> Open {
    let [a, b] = ends;
    let (a, b) = (mesh.points[a as usize], mesh.points[b as usize]);
    let (along, d) = ((b - a).normalize_or_zero(), (a + b) / 2.0 - mesh.center(face));
    let out = (d - along * d.dot(along)).normalize_or_zero();
    Open { ends, out, up: mesh.area_normal(face).normalize_or_zero() }
}

/// The free side of an edge. None: it has a face on both sides, or on none.
pub fn open_at(mesh: &QuadMesh, a: u32, b: u32) -> Option<Open> {
    let is_own = |f: &&[u32; 4]| sides(f).any(|(c, d)| ends(c, d) == ends(a, b));
    let mut own = mesh.faces.iter().enumerate().filter(|(_, f)| is_own(f));
    let (face, _) = own.next()?;
    own.next().is_none().then(|| free_side(mesh, [a, b], face))
}

/// The edges whose free side looks at a place, the best one first.
pub fn facing(mesh: &QuadMesh, open: &[Open], to: Vec3) -> Vec<Open> {
    let cost = |e: &Open| {
        let [a, b] = e.ends.map(|p| mesh.points[p as usize]);
        let d = to - (a + b) / 2.0;
        let far = d.length();
        let straight = d.dot(e.out) / far.max(1e-12);
        (far < a.distance(b) * 2.2 && straight > 0.35).then(|| far / (straight * straight))
    };
    let mut all: Vec<(f32, Open)> = open.iter().filter_map(|e| Some((cost(e)?, *e))).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|(_, e)| e).collect()
}

/// The quad between an open edge and a place: the middle of its far side lies there, and turns with the pull. A far
/// corner goes to a point that is near it. `wide`: how long the far side is, else as the edge.
pub fn reach(
    mesh: &QuadMesh,
    edge: Open,
    to: Vec3,
    wide: Option<f32>,
    rim: &[Open],
    land: &dyn Fn(Vec3) -> Vec3,
) -> Option<[Dot; 4]> {
    let [a, b] = edge.ends;
    let (from, till) = (mesh.points[a as usize], mesh.points[b as usize]);
    let (side, middle) = (till - from, (from + till) / 2.0);
    let (length, along, d) = (side.length(), side.normalize_or_zero(), to - middle);
    let out = d - along * d.dot(along);
    if length < 1e-9 || d.length() < length * 0.08 || out.normalize_or_zero().dot(edge.out) < -0.25 {
        return None;
    }
    // Close to the edge it turns less, else a side would shrink to nothing.
    let most = (out.length() / wide.unwrap_or(length)).clamp(0.0, 0.75).asin();
    let turn = (d.dot(along).atan2(out.length()) * 0.85).clamp(-most, most);
    let half = (along * turn.cos() - out.normalize_or_zero() * turn.sin()) * wide.unwrap_or(length) / 2.0;
    let near = |p: Vec3| {
        let p = land(p);
        let far = |i: &u32| mesh.points[*i as usize].distance(p);
        let all = rim.iter().flat_map(|e| e.ends).filter(|i| *i != a && *i != b && far(i) < length * 0.38);
        all.min_by(|i, j| far(i).total_cmp(&far(j))).map_or(Dot::New(p), Dot::Point)
    };
    let (c, mut e) = (near(to + half), near(to - half));
    if c == e {
        e = Dot::New(land(to - half));
    }
    Some([Dot::Point(a), Dot::Point(b), c, e])
}

/// Around their middle, so that the sides do not cross.
fn in_order(points: &[(Dot, Vec3)], up: Vec3) -> Vec<(Dot, Vec3)> {
    let middle = points.iter().map(|p| p.1).sum::<Vec3>() / points.len().max(1) as f32;
    let up = up.try_normalize().unwrap_or(Vec3::Z);
    let side = up.any_orthonormal_vector();
    let other = up.cross(side);
    let turn = |p: Vec3| (p - middle).dot(other).atan2((p - middle).dot(side));
    let mut all = points.to_vec();
    all.sort_by(|a, b| turn(a.1).total_cmp(&turn(b.1)));
    all
}

/// What is drawn stays on the side it began on. New corners near a mirror, or past it, are put on it.
fn put_on_mirrors(all: &mut [(Dot, Vec3)], mirrors: &[Mirror], near: f32) {
    let mean = |of: &mut dyn Iterator<Item = Vec3>| {
        let (sum, count) = of.fold((Vec3::ZERO, 0), |(s, n), p| (s + p, n + 1));
        (count > 0).then(|| sum / count as f32)
    };
    let Some(middle) = mean(&mut all.iter().map(|p| p.1)) else { return };
    let there = mean(&mut all.iter().filter(|p| matches!(p.0, Dot::Point(_))).map(|p| p.1));
    let wide = all.iter().map(|p| p.1.distance(middle)).sum::<f32>() / all.len() as f32;
    for &(axis, at) in mirrors {
        let side = there.map(|p| p[axis] - at).filter(|s| s.abs() > near).unwrap_or(middle[axis] - at);
        for (dot, p) in all.iter_mut() {
            let off = p[axis] - at;
            if matches!(dot, Dot::New(_)) && (off * side <= 0.0 || off.abs() < wide * 0.4) {
                p[axis] = at;
                *dot = Dot::New(*p);
            }
        }
    }
}

/// How dots will lie when they are laid.
pub fn as_laid(mesh: &QuadMesh, dots: [Dot; 4], mirrors: &[Mirror], near: f32) -> [Dot; 4] {
    let mut all = dots.map(|d| (d, d.at(mesh)));
    put_on_mirrors(&mut all, mirrors, near);
    all.map(|d| d.0)
}

impl HandMesh {
    /// A face between dots, and the same behind every mirror. A new corner near a mirror, or past it, is put on it.
    /// `is_loose`: the dots come in any order. `part`: for a face that touches no other. Gives the points it got.
    pub fn lay(
        &mut self,
        dots: &[Dot],
        is_loose: bool,
        up: Vec3,
        part: u32,
        mirrors: &[Mirror],
        near: f32,
    ) -> Option<Vec<u32>> {
        if !(3..=4).contains(&dots.len()) {
            return None;
        }
        let mut all: Vec<(Dot, Vec3)> = dots.iter().map(|d| (*d, d.at(&self.mesh))).collect();
        if is_loose {
            all = in_order(&all, up);
        }
        put_on_mirrors(&mut all, mirrors, near);
        let middle = all.iter().map(|p| p.1).sum::<Vec3>() / all.len() as f32;
        let normal =
            (0..all.len()).map(|i| (all[i].1 - middle).cross(all[(i + 1) % all.len()].1 - middle)).sum::<Vec3>();
        if normal.length() < 1e-12 {
            return None;
        }
        if normal.dot(up) < 0.0 {
            all.reverse();
        }
        let count = self.mesh.points.len();
        let own: Vec<u32> = all.iter().map(|(dot, p)| self.point_for(*dot, *p)).collect();
        if !self.lay_one(&own, part) {
            self.mesh.points.truncate(count);
            return None;
        }
        let mut made = vec![own.clone()];
        for &mirror in mirrors {
            for face in made.clone() {
                let find = Near::new(&self.mesh, near);
                let places: Vec<Vec3> = face.iter().map(|p| flipped(self.mesh.points[*p as usize], mirror)).collect();
                let twins: Vec<Dot> = places.iter().map(|p| find.at(*p).map_or(Dot::New(*p), Dot::Point)).collect();
                let count = self.mesh.points.len();
                let mut twin: Vec<u32> = twins.iter().zip(&places).map(|(d, p)| self.point_for(*d, *p)).collect();
                twin.reverse();
                if self.lay_one(&twin, part) {
                    made.push(twin);
                } else {
                    self.mesh.points.truncate(count);
                }
            }
        }
        // In the order the dots came.
        let mut own = own;
        if normal.dot(up) < 0.0 {
            own.reverse();
        }
        Some(own)
    }

    fn point_for(&mut self, dot: Dot, at: Vec3) -> u32 {
        match dot {
            Dot::Point(p) => p,
            Dot::New(_) => {
                self.mesh.points.push(at);
                self.mesh.points.len() as u32 - 1
            }
        }
    }

    fn lay_one(&mut self, face: &[u32], part: u32) -> bool {
        let is_whole = face.iter().collect::<HashSet<_>>().len() == face.len();
        let touches = self.mesh.faces.iter().any(|f| QuadMesh::corners(f).iter().any(|p| face.contains(p)));
        let edges = self.mesh.edges();
        let did = is_whole && self.add_between(face, &edges);
        if let (true, false, Some(last)) = (did, touches, self.mesh.part.last_mut()) {
            *last = part;
        }
        did
    }
}

// ---- the knife ----

/// Where a cut goes: how far along each edge it crosses, from the lower number, and the points it goes through.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cut {
    pub edges: HashMap<Ends, f32>,
    pub points: HashSet<u32>,
    pub faces: HashSet<u32>,
}

impl Cut {
    pub fn is_empty(&self) -> bool {
        self.edges.is_empty() && self.points.len() < 2
    }

    /// With the same behind every mirror.
    pub fn on_both_sides(&self, mesh: &QuadMesh, mirrors: &[Mirror], near: f32) -> Self {
        let mut all = self.clone();
        for &mirror in mirrors {
            let find = Near::new(mesh, near);
            let twin = |p: u32| find.at(flipped(mesh.points[p as usize], mirror));
            for (e, t) in all.edges.clone() {
                let (Some(a), Some(b)) = (twin(e[0]), twin(e[1])) else { continue };
                let t = if a < b { t } else { 1.0 - t };
                // An edge right across the mirror is cut in the middle.
                all.edges.entry(ends(a, b)).and_modify(|old| *old = (*old + t) / 2.0).or_insert(t);
            }
            let points: Vec<u32> = all.points.iter().filter_map(|p| twin(*p)).collect();
            all.points.extend(points);
            let key = |own: Option<Vec<u32>>| {
                own.map(|mut o| {
                    o.sort_unstable();
                    o
                })
            };
            let own = |f: &u32| QuadMesh::corners(&mesh.faces[*f as usize]).to_vec();
            let wanted: HashSet<Vec<u32>> =
                all.faces.iter().filter_map(|f| key(own(f).into_iter().map(twin).collect())).collect();
            let twins = (0..mesh.faces.len() as u32).filter(|f| key(Some(own(f))).is_some_and(|k| wanted.contains(&k)));
            all.faces.extend(twins.collect::<Vec<_>>());
        }
        all
    }
}

/// Everything about one corner of a face that is being cut.
type Around = (u32, Vec2);

impl HandMesh {
    /// Cuts the faces. The ones beside that only got a point on an edge are split too, so nothing comes apart.
    pub fn cut(&mut self, cut: &Cut, land: &dyn Fn(Vec3) -> Vec3) -> bool {
        let has_map = !self.uvs.is_empty();
        let mut made: HashMap<Ends, u32> = HashMap::new();
        let (mut faces, mut parts, mut uvs) = (Vec::new(), Vec::new(), Vec::new());
        let mut did = false;
        for f in 0..self.mesh.faces.len() {
            let face = self.mesh.faces[f];
            let corners = QuadMesh::corners(&face);
            let uv = self.uvs.get(f).copied().unwrap_or_default();
            let n = corners.len();
            let (mut ring, mut on_line): (Vec<Around>, Vec<usize>) = Default::default();
            let is_cut = cut.faces.contains(&(f as u32));
            for k in 0..n {
                let (a, b) = (corners[k], corners[(k + 1) % n]);
                if is_cut && cut.points.contains(&a) {
                    on_line.push(ring.len());
                }
                ring.push((a, uv[k]));
                let Some(&t) = cut.edges.get(&ends(a, b)) else { continue };
                let [low, high] = ends(a, b);
                let new = *made.entry([low, high]).or_insert_with(|| {
                    let points = &mut self.mesh.points;
                    points.push(land(points[low as usize].lerp(points[high as usize], t)));
                    points.len() as u32 - 1
                });
                if is_cut {
                    on_line.push(ring.len());
                }
                ring.push((new, uv[k].lerp(uv[(k + 1) % n], if a == low { t } else { 1.0 - t })));
            }
            let halves = match on_line[..] {
                [i, j] if j - i > 1 && ring.len() - (j - i) > 1 => {
                    vec![ring[i..=j].to_vec(), ring[j..].iter().chain(&ring[..=i]).copied().collect()]
                }
                _ => vec![ring],
            };
            did |= halves.len() > 1;
            for half in halves {
                for own in self.in_quads(&half) {
                    faces.push(std::array::from_fn(|k| own.get(k).map_or(NONE, |c| c.0)));
                    uvs.push(std::array::from_fn(|k| own.get(k).map_or(Vec2::ZERO, |c| c.1)));
                    parts.push(self.mesh.part[f]);
                }
            }
        }
        if did {
            (self.mesh.faces, self.mesh.part) = (faces, parts);
            self.uvs = if has_map { uvs } else { Vec::new() };
        }
        did
    }

    /// As few and as even faces as a ring of corners can be made of.
    fn in_quads(&self, ring: &[Around]) -> Vec<Vec<Around>> {
        let n = ring.len();
        if n <= 4 {
            return vec![ring.to_vec()];
        }
        let worst = |own: &[Around]| {
            let at = |i: usize| self.mesh.points[own[i % own.len()].0 as usize];
            let normal: Vec3 = (1..own.len() - 1).map(|i| (at(i) - at(0)).cross(at(i + 1) - at(0))).sum();
            let up = normal.normalize_or_zero();
            let turn = |i: usize| {
                let (a, b) = (at(i + 1) - at(i), at(i + 2) - at(i + 1));
                a.normalize_or_zero().cross(b.normalize_or_zero()).dot(up)
            };
            (0..own.len()).map(turn).fold(1.0, f32::min)
        };
        let mut best: (f32, Vec<Vec<Around>>) = (f32::NEG_INFINITY, Vec::new());
        for start in 0..n {
            let turned: Vec<Around> = (0..n).map(|k| ring[(start + k) % n]).collect();
            let quad = turned[..4].to_vec();
            let rest: Vec<Around> = turned[3..].iter().chain(&turned[..1]).copied().collect();
            let mut all = vec![quad];
            all.extend(self.in_quads(&rest));
            let score = all.iter().map(|f| worst(f)).fold(1.0, f32::min);
            if score > best.0 {
                best = (score, all);
            }
        }
        best.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    fn one() -> HandMesh {
        let points = vec![Vec3::ZERO, Vec3::X, vec3(1.0, 1.0, 0.0), Vec3::Y];
        let uvs = vec![[0, 1, 2, 3].map(|i: usize| points[i].truncate())];
        HandMesh { mesh: QuadMesh { points, faces: vec![[0, 1, 2, 3]], part: vec![4] }, uvs }
    }

    fn is_right(hand: &HandMesh) {
        let mut seen = HashSet::new();
        assert!(hand.mesh.faces.iter().flat_map(sides).all(|s| seen.insert(s)));
        assert!((0..hand.mesh.faces.len()).all(|f| hand.mesh.area_normal(f).z > 1e-6));
        for (face, uv) in hand.mesh.faces.iter().zip(&hand.uvs) {
            let c = QuadMesh::corners(face);
            c.iter().zip(uv).for_each(|(p, uv)| assert!(hand.mesh.points[*p as usize].truncate().distance(*uv) < 1e-6));
        }
    }

    fn rim(hand: &HandMesh) -> Vec<Open> {
        open_edges(&hand.mesh, &hand.mesh.edges())
    }

    #[test]
    fn a_row_is_drawn_from_an_edge_and_joins_what_is_near() {
        let mut hand = one();
        let mut edge = open_at(&hand.mesh, 1, 2).unwrap();
        for x in [2.0, 3.0] {
            let quad = reach(&hand.mesh, edge, vec3(x, 0.5, 0.0), None, &rim(&hand), &|p| p).unwrap();
            let own = hand.lay(&quad, false, Vec3::Z, 0, &[], 1e-3).unwrap();
            edge = open_at(&hand.mesh, own[3], own[2]).unwrap();
        }
        assert_eq!((hand.mesh.points.len(), hand.mesh.faces.len()), (8, 3));
        assert!(hand.mesh.part == [4, 4, 4]);
        is_right(&hand);
        // Back into the quad it came from there is nothing to draw.
        assert!(reach(&hand.mesh, edge, vec3(2.0, 0.5, 0.0), None, &rim(&hand), &|p| p).is_none());
        // Beside the first and under the second: the corner between them is taken.
        let low = open_at(&hand.mesh, 0, 1).unwrap();
        let quad = reach(&hand.mesh, low, vec3(0.5, -1.0, 0.0), None, &rim(&hand), &|p| p).unwrap();
        let own = hand.lay(&quad, false, Vec3::Z, 0, &[], 1e-3).unwrap();
        let second = hand.mesh.faces[1];
        let next = [second[0], second[1], second[2], second[3]]
            .into_iter()
            .find(|p| hand.mesh.points[*p as usize].distance(vec3(2.0, 0.0, 0.0)) < 1e-5)
            .unwrap();
        let under = open_at(&hand.mesh, 1, next).unwrap();
        let quad = reach(&hand.mesh, under, vec3(1.6, -1.0, 0.0), None, &rim(&hand), &|p| p).unwrap();
        assert!(quad.iter().any(|d| own[2..].iter().any(|p| *d == Dot::Point(*p))));
        hand.lay(&quad, false, Vec3::Z, 0, &[], 1e-3).unwrap();
        is_right(&hand);
    }

    #[test]
    fn a_row_ends_at_the_mirror() {
        let (mut hand, mirrors) = (one(), [(0, 2.7)]);
        hand.lay(
            &[(4.4, 0.0), (5.4, 0.0), (5.4, 1.0), (4.4, 1.0)].map(|(x, y)| Dot::New(vec3(x, y, 0.0))),
            true,
            Vec3::Z,
            0,
            &[],
            1e-3,
        );
        let mut edge = open_at(&hand.mesh, 1, 2);
        let mut count = 0;
        while let Some(e) = edge {
            let x = hand.mesh.points[e.ends[0] as usize].x + 1.0;
            let quad = reach(&hand.mesh, e, vec3(x, 0.5, 0.0), Some(1.0), &rim(&hand), &|p| p).unwrap();
            let Some(own) = hand.lay(&quad, false, Vec3::Z, 0, &mirrors, 1e-3) else { break };
            edge = open_at(&hand.mesh, own[3], own[2]);
            count += 1;
        }
        assert_eq!((count, hand.mesh.faces.len()), (2, 6));
        is_right(&hand);
        let area: f32 = (0..6).map(|f| hand.mesh.area_normal(f).z / 2.0).sum();
        assert!((area - 5.4).abs() < 1e-4, "{area}");
    }

    #[test]
    fn a_tap_belongs_to_the_edge_that_looks_at_it() {
        let hand = one();
        let best = |x, y| facing(&hand.mesh, &rim(&hand), vec3(x, y, 0.0)).first().map(|e| ends(e.ends[0], e.ends[1]));
        assert_eq!(best(1.8, 0.5), Some([1, 2]));
        assert_eq!(best(0.4, -0.7), Some([0, 1]));
        assert_eq!(best(9.0, 0.5), None);
        assert_eq!(best(0.5, 0.5), None);
    }

    #[test]
    fn dots_in_any_order_become_a_face_on_both_sides() {
        let mut hand = HandMesh::default();
        let dots = [(1.0, 0.0), (2.0, 1.0), (0.05, 1.0), (-0.1, 0.0)].map(|(x, y)| Dot::New(vec3(x, y, 0.0)));
        hand.lay(&dots, true, Vec3::Z, 7, &[(0, 0.0)], 1e-3).unwrap();
        assert_eq!((hand.mesh.points.len(), hand.mesh.faces.len()), (6, 2));
        assert_eq!(hand.mesh.part, [7, 7]);
        is_right(&hand);
        assert!(hand.lay(&dots[..2], true, Vec3::Z, 7, &[], 1e-3).is_none());
        // A face that is there already is not laid again, and leaves nothing behind.
        let own = QuadMesh::corners(&hand.mesh.faces[0]).to_vec();
        let again: Vec<Dot> = own.iter().map(|p| Dot::Point(*p)).collect();
        assert!(hand.lay(&again, true, Vec3::Z, 7, &[], 1e-3).is_none());
        assert_eq!(hand.mesh.points.len(), 6);
    }

    #[test]
    fn a_cut_right_through_gives_quads() {
        let mut hand = one();
        let cut = Cut { edges: [([0, 1], 0.5), ([2, 3], 0.5)].into(), faces: [0].into(), ..Cut::default() };
        assert!(hand.cut(&cut, &|p| p));
        assert_eq!((hand.mesh.faces.len(), hand.mesh.quad_count(), hand.mesh.points.len()), (2, 2, 6));
        is_right(&hand);
    }

    #[test]
    fn a_cut_over_a_corner_keeps_everything_together() {
        let mut hand = one();
        let e = open_at(&hand.mesh, 1, 2).unwrap();
        let quad = reach(&hand.mesh, e, vec3(2.0, 0.5, 0.0), None, &rim(&hand), &|p| p).unwrap();
        hand.lay(&quad, false, Vec3::Z, 0, &[], 1e-3).unwrap();
        // The first is cut over a corner; the one beside it only gets a point on the edge between them.
        let cut = Cut { edges: [([0, 1], 0.5), ([1, 2], 0.3)].into(), faces: [0].into(), ..Cut::default() };
        assert!(hand.cut(&cut, &|p| p));
        is_right(&hand);
        assert_eq!(hand.mesh.points.len(), 8);
        let area: f32 = (0..hand.mesh.faces.len()).map(|f| hand.mesh.area_normal(f).z / 2.0).sum();
        assert!((area - 2.0).abs() < 1e-5, "{area}");
        // From corner to corner: two triangles.
        let mut hand = one();
        assert!(hand.cut(&Cut { points: [0, 2].into(), faces: [0].into(), ..Cut::default() }, &|p| p));
        assert_eq!((hand.mesh.faces.len(), hand.mesh.quad_count()), (2, 0));
        // Along an edge there is nothing to cut.
        assert!(!one().cut(&Cut { points: [0, 1].into(), faces: [0].into(), ..Cut::default() }, &|p| p));
    }

    #[test]
    fn a_cut_is_done_on_the_other_side_too() {
        let mut hand = one();
        let e = open_at(&hand.mesh, 1, 2).unwrap();
        let quad = reach(&hand.mesh, e, vec3(2.0, 0.5, 0.0), None, &rim(&hand), &|p| p).unwrap();
        hand.lay(&quad, false, Vec3::Z, 0, &[], 1e-3).unwrap();
        let cut = Cut { edges: [([0, 1], 0.25), ([2, 3], 0.75)].into(), faces: [0].into(), ..Cut::default() };
        let both = cut.on_both_sides(&hand.mesh, &[(0, 1.0)], 1e-3);
        assert_eq!((both.edges.len(), both.faces.len()), (4, 2));
        assert!(hand.cut(&both, &|p| p));
        assert_eq!((hand.mesh.faces.len(), hand.mesh.quad_count()), (4, 4));
        is_right(&hand);
        let has = |x: f32| hand.mesh.points.iter().any(|p| p.distance(vec3(x, 0.0, 0.0)) < 1e-5);
        assert!(has(0.25) && has(1.75));
    }
}
