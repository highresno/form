//! Holes in his mesh, filled with quads from rim to rim.

use crate::around::between;
use crate::fill::{Added, rims};
use crate::hand::{HandMesh, Mirror};
use crate::patch::patch;
use crate::under::on_all_sides;
use app_mesh::{Bvh, NONE};
use glam::Vec3;
use std::collections::BTreeSet;

impl HandMesh {
    /// Fills the hole whose rim he has chosen, or joins two rims with a row of quads. False: it is not a rim, or the
    /// two do not have as many points.
    pub fn close(&mut self, chosen: &BTreeSet<u32>, ground: Option<&Bvh>, mirrors: &[Mirror], near: f32) -> bool {
        let rims = rims(&self.mesh.faces);
        let is_on = |r: &&Vec<u32>| r.iter().filter(|p| chosen.contains(p)).count() > 2;
        let own: Vec<&Vec<u32>> = rims.iter().filter(is_on).collect();
        // All he has chosen is on them.
        if chosen.iter().any(|p| !own.iter().any(|r| r.contains(p))) {
            return false;
        }
        let part = own.first().and_then(|r| self.mesh.faces.iter().position(|f| f.contains(&r[0])));
        let part = part.map_or(0, |f| self.mesh.part[f]);
        let mut added = Added::default();
        match own[..] {
            [rim] => {
                // Against the way its faces go.
                let rim: Vec<u32> = rim.iter().rev().copied().collect();
                let at: Vec<Vec3> = rim.iter().map(|i| self.mesh.points[*i as usize]).collect();
                let Some((points, faces)) = patch(&at, ground) else { return false };
                let more = self.mesh.points.len() - rim.len();
                let to = |i: u32| match rim.get(i as usize) {
                    _ if i == NONE => NONE,
                    Some(own) => *own,
                    None => i + more as u32,
                };
                added.faces = faces.iter().map(|f| f.map(to)).collect();
                added.points = points;
            }
            [a, b] => {
                let Some(faces) = between(&self.mesh, a, b) else { return false };
                added.faces = faces;
            }
            _ => return false,
        }
        added.part = vec![part; added.faces.len()];
        let added = on_all_sides(added, &self.mesh, mirrors, near);
        self.add(&added);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hand::sides;
    use app_mesh::QuadMesh;
    use glam::vec3;
    use std::collections::HashSet;

    fn sheet(n: u32, without: impl Fn(u32, u32) -> bool) -> HandMesh {
        let mut mesh = QuadMesh::default();
        for y in 0..=n {
            mesh.points.extend((0..=n).map(|x| vec3(x as f32, y as f32, 0.0)));
        }
        for y in 0..n {
            for x in (0..n).filter(|x| !without(*x, y)) {
                let i = y * (n + 1) + x;
                mesh.faces.push([i, i + 1, i + n + 2, i + n + 1]);
                mesh.part.push(0);
            }
        }
        mesh.compact();
        mesh.into()
    }

    fn rim_at(hand: &HandMesh, is_it: impl Fn(Vec3) -> bool) -> BTreeSet<u32> {
        let on: HashSet<u32> = rims(&hand.mesh.faces).into_iter().flatten().collect();
        on.into_iter().filter(|i| is_it(hand.mesh.points[*i as usize])).collect()
    }

    #[test]
    fn a_hole_becomes_whole_on_both_sides() {
        let mut hand = sheet(12, |x, y| (4..7).contains(&y) && ((2..4).contains(&x) || (8..10).contains(&x)));
        let rim = rim_at(&hand, |p| p.x > 1.5 && p.x < 4.5 && p.y > 3.5 && p.y < 7.5);
        assert_eq!(rim.len(), 10);
        assert!(hand.close(&rim, None, &[(0, 6.0)], 1e-3));
        assert_eq!((hand.mesh.faces.len(), hand.mesh.points.len()), (144, 169));
        let all: Vec<(u32, u32)> = hand.mesh.faces.iter().flat_map(sides).collect();
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
        assert!((0..144).all(|f| hand.mesh.area_normal(f).z > 0.5));
    }

    #[test]
    fn two_rims_are_joined() {
        // A frame, and another one behind it that looks the other way.
        let mut hand = sheet(3, |x, y| x == 1 && y == 1);
        let mut other = hand.mesh.clone();
        other.points.iter_mut().for_each(|p| p.z = -1.0);
        let more = hand.mesh.points.len() as u32;
        hand.mesh.points.extend(&other.points);
        hand.mesh.faces.extend(other.faces.iter().map(|f| {
            let mut f = f.map(|i| i + more);
            f.reverse();
            f
        }));
        hand.mesh.part.extend(&other.part);
        let rim = rim_at(&hand, |p| p.x > 0.5 && p.x < 2.5 && p.y > 0.5 && p.y < 2.5);
        assert!(hand.close(&rim, None, &[], 1e-3));
        assert_eq!(hand.mesh.faces.len(), 20);
        let all: Vec<(u32, u32)> = hand.mesh.faces.iter().flat_map(sides).collect();
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
    }
}
