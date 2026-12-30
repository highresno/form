//! A strip of quads along a line he draws. It begins and ends at an open edge when there is one, and goes around when he
//! comes back to where he began.

use crate::fill::Added;
use crate::hand::{HandMesh, Mirror, sides};
use crate::pen::Open;
use crate::under::{Curve, Under, on_all_sides};
use app_mesh::QuadMesh;
use glam::Vec3;
use std::collections::HashSet;

#[derive(Clone, Debug)]
pub struct Strip {
    pub line: Vec<Vec3>,
    /// How wide it is where no edge tells it.
    pub wide: f32,
    pub part: u32,
}

/// One of the lines across it: the point to the left and to the right, as he draws.
type Across = [End; 2];

#[derive(Clone, Copy, PartialEq)]
enum End {
    Old(u32),
    New(Vec3),
}

impl Strip {
    /// Gives how many quads it became. None: too short, or the mesh is there already.
    pub fn lay(&self, hand: &mut HandMesh, under: &Under, mirrors: &[Mirror], near: f32) -> Option<usize> {
        let mesh = &hand.mesh;
        let (mut line, mut ends) = self.free(mesh, under)?;
        let long = |e: &Open| {
            let [a, b] = e.ends.map(|p| mesh.points[p as usize]);
            a.distance(b)
        };
        let wides = ends.map(|e| e.as_ref().map(long));
        let wides = [wides[0].or(wides[1]).unwrap_or(self.wide), wides[1].or(wides[0]).unwrap_or(self.wide)];
        let wide = (wides[0] + wides[1]) / 2.0;
        let on_mirror = stop_at_mirrors(&mut line, &mut ends, mirrors, wide, near);
        let is_round = ends.iter().all(Option::is_none)
            && on_mirror.iter().all(Option::is_none)
            && line.first()?.distance(*line.last()?) < wide * 1.2
            && Curve::new(line.clone(), false).long() > wide * 5.0;
        if is_round {
            line.pop();
        }
        let line = Curve::new(line, is_round).even(wide / 6.0).calm(12);
        if line.long() < wide * 0.4 {
            return None;
        }
        let count = ((line.long() / wide).round() as usize).max(if is_round { 4 } else { 1 });
        let normal = |far: f32| {
            let all = [-0.3, 0.0, 0.3].map(|d| under.land(line.at(far + d * wide)).1);
            all.iter().sum::<Vec3>().normalize_or(all[1])
        };
        // What stands on an edge or on a mirror is not moved.
        let mut taken: HashSet<u32> = ends.iter().flatten().flat_map(|e| e.ends).collect();
        let mut rows: Vec<Across> = Vec::with_capacity(count + 1);
        let first_side = |p: Vec3, axis: usize, at: f32| {
            let own = line.points().iter().map(|p| p[axis] - at).max_by(|a, b| a.abs().total_cmp(&b.abs()));
            (p[axis] - at) * own.unwrap_or(0.0).signum()
        };
        for i in 0..count + usize::from(!is_round) {
            let far = line.long() * i as f32 / count as f32;
            let (at, step) = (line.at(far), wide * 0.35);
            let along = (line.at(far + step) - line.at(far - step)).normalize_or_zero();
            let left = normal(far).cross(along).normalize_or_zero();
            let end = if i == 0 { Some(0) } else { (i == count).then_some(1) };
            if let Some(edge) = end.and_then(|e| ends[e]) {
                let [a, b] = edge.ends;
                let is_left = (mesh.points[a as usize] - mesh.points[b as usize]).dot(left) > 0.0;
                rows.push(if is_left { [End::Old(a), End::Old(b)] } else { [End::Old(b), End::Old(a)] });
                continue;
            }
            let half = (wides[0] + (wides[1] - wides[0]) * i as f32 / count as f32) / 2.0;
            let pin = end.and_then(|e| on_mirror[e]);
            rows.push([1.0, -1.0].map(|side| {
                let mut p = under.land(at + left * half * side).0;
                for &(axis, plane) in mirrors {
                    if pin == Some((axis, plane)) || first_side(p, axis, plane) < half * 0.4 {
                        p[axis] = plane;
                    }
                }
                if pin.is_none() {
                    let far = |i: &u32| mesh.points[*i as usize].distance(p);
                    let beside = under.rim.iter().flat_map(|e| e.ends).filter(|i| far(i) < half * 0.6);
                    let beside = beside.filter(|i| !taken.contains(i)).min_by(|a, b| far(a).total_cmp(&far(b)));
                    if let Some(i) = beside {
                        taken.insert(i);
                        return End::Old(i);
                    }
                }
                End::New(p)
            }));
        }
        let mut added = Added::default();
        let start = mesh.points.len() as u32;
        let numbers: Vec<[u32; 2]> = rows
            .iter()
            .map(|row| {
                row.map(|end| match end {
                    End::Old(i) => i,
                    End::New(p) => {
                        added.points.push(p);
                        start + added.points.len() as u32 - 1
                    }
                })
            })
            .collect();
        for i in 0..count {
            let ([l, r], [m, s]) = (numbers[i], numbers[(i + 1) % numbers.len()]);
            added.faces.push([r, s, m, l]);
            added.part.push(self.part);
        }
        // Those beside it tell which way it looks, and which part it is of.
        let all: HashSet<(u32, u32)> = added.faces.iter().flat_map(sides).collect();
        let beside = |f: usize, turned: bool| {
            sides(&mesh.faces[f]).any(|(a, b)| all.contains(&if turned { (a, b) } else { (b, a) }))
        };
        let touched: Vec<(usize, bool)> = (0..mesh.faces.len())
            .filter_map(|f| if beside(f, false) { Some((f, false)) } else { beside(f, true).then_some((f, true)) })
            .collect();
        if touched.iter().filter(|t| t.1).count() * 2 > touched.len() {
            added.faces.iter_mut().for_each(|f| f.reverse());
        }
        if let Some((f, _)) = touched.first() {
            added.part.fill(mesh.part[*f]);
        }
        let flat = |f: &[u32; 4]| {
            let own = f.map(|i| if i < start { mesh.points[i as usize] } else { added.points[(i - start) as usize] });
            (own[2] - own[0]).cross(own[3] - own[1]).length() < wide * wide * 0.02
        };
        let is_flat: Vec<bool> = added.faces.iter().map(flat).collect();
        let (mut a, mut b) = (is_flat.iter(), is_flat.iter());
        added.faces.retain(|_| a.next() == Some(&false));
        added.part.retain(|_| b.next() == Some(&false));
        let added = on_all_sides(added, mesh, mirrors, near);
        let count = added.faces.len();
        if count == 0 {
            return None;
        }
        hand.add(&added);
        hand.mesh.compact();
        Some(count)
    }

    /// The longest piece of the line that lies beside the mesh, and the open edges it goes between.
    fn free(&self, mesh: &QuadMesh, under: &Under) -> Option<(Vec<Vec3>, [Option<Open>; 2])> {
        let line = Curve::new(self.line.clone(), false).even(self.wide / 8.0);
        let is_free: Vec<bool> = line
            .points()
            .iter()
            .map(|p| {
                let (at, normal) = under.land(*p);
                !under.is_covered(at, normal, self.wide)
            })
            .collect();
        let mut best = 0..0;
        let mut from = 0;
        for i in 0..=is_free.len() {
            if is_free.get(i) != Some(&true) {
                if i - from > best.len() {
                    best = from..i;
                }
                from = i + 1;
            }
        }
        let mut own = line.points()[best].to_vec();
        if own.len() < 3 {
            return None;
        }
        let whole = Curve::new(own.clone(), false).long();
        let mut ends = [None, None];
        for end in ends.iter_mut() {
            let ahead = (own.len() - 1).min(5);
            let (at, way) = (own[0], (own[ahead] - own[0]).normalize_or_zero());
            let middle = |e: &Open| (mesh.points[e.ends[0] as usize] + mesh.points[e.ends[1] as usize]) / 2.0;
            let long = |e: &Open| mesh.points[e.ends[0] as usize].distance(mesh.points[e.ends[1] as usize]);
            let is_it = |e: &&Open| {
                let far = middle(e).distance(at);
                far < long(e) * 0.7 && far < whole && e.out().dot(way) > 0.25
            };
            let edge = under.rim.iter().filter(is_it);
            *end = edge.min_by(|a, b| middle(a).distance(at).total_cmp(&middle(b).distance(at))).copied();
            if let Some(e) = end {
                let (m, near) = (middle(e), long(e) * 0.4);
                let keep = own.iter().position(|p| p.distance(m) > near).unwrap_or(own.len() - 1);
                own.drain(..keep);
                own.insert(0, m);
            }
            own.reverse();
        }
        if let [Some(a), Some(b)] = ends
            && a.ends == b.ends
        {
            ends[1] = None;
        }
        Some((own, ends))
    }
}

/// It stays on the side most of it is on. Gives the mirror each end stands on.
fn stop_at_mirrors(
    line: &mut Vec<Vec3>,
    ends: &mut [Option<Open>; 2],
    mirrors: &[Mirror],
    wide: f32,
    near: f32,
) -> [Option<Mirror>; 2] {
    let mut on = [None, None];
    for &(axis, at) in mirrors {
        let off = |p: &Vec3| p[axis] - at;
        // The side most of it is on.
        let side: f32 = line.iter().map(off).sum();
        if line.iter().all(|p| off(p).abs() < near.max(wide * 0.5)) {
            continue;
        }
        let is_on = |p: &Vec3| off(p) * side >= 0.0;
        let mut best = 0..0;
        let mut from = 0;
        for i in 0..=line.len() {
            if !line.get(i).is_some_and(is_on) {
                if i - from > best.len() {
                    best = from..i;
                }
                from = i + 1;
            }
        }
        let through = |a: Vec3, b: Vec3| a.lerp(b, off(&a) / (off(&a) - off(&b)));
        let mut own = line[best.clone()].to_vec();
        if best.start > 0 {
            own.insert(0, through(line[best.start], line[best.start - 1]));
            ends[0] = None;
        }
        if best.end < line.len() {
            own.push(through(line[best.end - 1], line[best.end]));
            ends[1] = None;
        }
        *line = own;
        for end in 0..2 {
            let n = line.len();
            let (i, j) = if end == 0 { (0, 5.min(n - 1)) } else { (n - 1, n.saturating_sub(6)) };
            let way = (line[i] - line[j]).normalize_or_zero()[axis].abs();
            if ends[end].is_none() && off(&line[i]).abs() < wide * 0.5 && way > 0.6 {
                line[i][axis] = at;
                on[end] = Some((axis, at));
            }
        }
    }
    on
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    fn lay(hand: &mut HandMesh, line: &[Vec3], mirrors: &[Mirror]) -> Option<usize> {
        let under = Under::new(hand, None);
        Strip { line: line.to_vec(), wide: 1.0, part: 0 }.lay(hand, &under, mirrors, 1e-3)
    }

    fn check(mesh: &QuadMesh) {
        let all: Vec<(u32, u32)> = mesh.faces.iter().flat_map(sides).collect();
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
        for f in 0..mesh.faces.len() {
            assert!(mesh.area_normal(f).z > 0.1, "{f} {:?}", mesh.area_normal(f));
        }
    }

    #[test]
    fn a_line_becomes_even_quads() {
        let mut hand = HandMesh::default();
        assert_eq!(lay(&mut hand, &[Vec3::ZERO, vec3(6.1, 0.0, 0.0)], &[]), Some(6));
        check(&hand.mesh);
        assert_eq!(hand.mesh.points.len(), 14);
    }

    #[test]
    fn it_begins_and_ends_at_open_edges() {
        let mut hand = HandMesh::default();
        lay(&mut hand, &[Vec3::ZERO, vec3(3.0, 0.0, 0.0)], &[]);
        lay(&mut hand, &[vec3(8.0, 0.2, 0.0), vec3(11.0, 0.2, 0.0)], &[]);
        assert_eq!(hand.mesh.points.len(), 16);
        // From on top of one to on top of the other.
        assert_eq!(lay(&mut hand, &[vec3(2.0, 0.1, 0.0), vec3(9.0, 0.1, 0.0)], &[]), Some(5));
        check(&hand.mesh);
        assert_eq!(hand.mesh.points.len(), 24);
    }

    #[test]
    fn beside_another_it_uses_its_points() {
        let mut hand = HandMesh::default();
        lay(&mut hand, &[Vec3::ZERO, vec3(5.0, 0.0, 0.0)], &[]);
        assert_eq!(lay(&mut hand, &[vec3(0.0, 1.05, 0.0), vec3(5.0, 1.05, 0.0)], &[]), Some(5));
        check(&hand.mesh);
        assert_eq!(hand.mesh.points.len(), 18);
    }

    #[test]
    fn back_where_he_began_it_goes_around() {
        let mut hand = HandMesh::default();
        let round = |i: i32| {
            let (y, x) = (i as f32 * 0.1).sin_cos();
            vec3(x, y, 0.0) * 4.0
        };
        let line: Vec<Vec3> = (0..=61).map(round).collect();
        let count = lay(&mut hand, &line, &[]).unwrap_or(0);
        check(&hand.mesh);
        assert!((23..=26).contains(&count) && hand.mesh.points.len() == count * 2, "{count}");
    }

    #[test]
    fn it_ends_at_the_mirror_and_goes_on_behind() {
        let mut hand = HandMesh::default();
        assert_eq!(lay(&mut hand, &[vec3(4.0, 0.0, 0.0), vec3(-2.0, 0.3, 0.0)], &[(0, 0.0)]), Some(8));
        check(&hand.mesh);
        assert_eq!(hand.mesh.points.len(), 18);
        // Begun a little on the other side.
        let mut hand = HandMesh::default();
        assert_eq!(lay(&mut hand, &[vec3(-0.6, 0.0, 0.0), vec3(4.0, 0.0, 0.0)], &[(0, 0.0)]), Some(8));
        check(&hand.mesh);
    }
}
