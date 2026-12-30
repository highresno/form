//! Rings around something round, such as a handle or a neck: the model is cut across, and the cut becomes a ring of
//! points. Between two rings there is a row of quads.

use crate::fill::Added;
use crate::hand::{HandMesh, Mirror, flipped};
use crate::under::{Curve, Ground, Under, on_all_sides};
use app_mesh::QuadMesh;
use glam::Vec3;
use std::collections::HashMap;

/// A flat cut through the model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub at: Vec3,
    pub normal: Vec3,
}

/// What a ring became.
#[derive(Clone, Debug, PartialEq)]
pub enum Laid {
    /// Nothing to join. Its points wait for the next one.
    Alone(Vec<Vec3>),
    /// So many quads.
    Joined(usize),
}

impl Cut {
    /// Once around the model where it is cut, nearest to `near`. None: the cut does not come back to where it began.
    pub fn around(&self, model: &Ground, near: Vec3) -> Option<Vec<Vec3>> {
        let key = |p: Vec3| (p + Vec3::ZERO).to_array().map(f32::to_bits);
        let mut points: Vec<Vec3> = Vec::new();
        let mut number: HashMap<[u32; 3], usize> = HashMap::new();
        let mut next: Vec<Vec<usize>> = Vec::new();
        for corners in model.all() {
            let high = corners.map(|p| (p - self.at).dot(self.normal));
            let up = high.map(|h| h >= 0.0);
            if up[0] == up[1] && up[1] == up[2] {
                continue;
            }
            let mut ends = Vec::with_capacity(2);
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                if up[i] == up[j] {
                    continue;
                }
                // Always from the same end, so that both triangles beside an edge find the same place.
                let (i, j) = if up[i] { (i, j) } else { (j, i) };
                let p = corners[i].lerp(corners[j], high[i] / (high[i] - high[j]));
                let i = *number.entry(key(p)).or_insert_with(|| {
                    points.push(p);
                    next.push(Vec::new());
                    points.len() - 1
                });
                ends.push(i);
            }
            if let [a, b] = ends[..]
                && a != b
                && !next[a].contains(&b)
            {
                next[a].push(b);
                next[b].push(a);
            }
        }
        let far = |a: usize, b: usize| {
            let (p, d) = (points[a], points[b] - points[a]);
            near.distance(p + d * ((near - p).dot(d) / d.length_squared().max(1e-30)).clamp(0.0, 1.0))
        };
        let pairs = (0..points.len()).flat_map(|a| next[a].iter().map(move |b| (a, *b)));
        let (start, mut now) = pairs.min_by(|a, b| far(a.0, a.1).total_cmp(&far(b.0, b.1)))?;
        let (mut before, mut out) = (start, vec![points[start]]);
        let mut seen = vec![false; points.len()];
        while now != start {
            if std::mem::replace(&mut seen[now], true) {
                return None;
            }
            out.push(points[now]);
            let to = next[now].iter().copied().find(|n| *n != before && !seen[*n])?;
            (before, now) = (now, to);
        }
        (out.len() > 2).then_some(out)
    }
}

/// How much the line turns there counts as a corner, in radians.
const SHARP: f32 = 0.9;

/// One half of it and its picture, when it goes through the mirror twice. Gives the places on the mirror.
fn alike(line: &mut Vec<Vec3>, (axis, at): Mirror, near: f32) -> bool {
    let n = line.len();
    let up = |i: usize| line[i % n][axis] >= at;
    let through: Vec<usize> = (0..n).filter(|i| up(*i) != up(i + 1)).collect();
    let most = line.iter().map(|p| p[axis] - at).fold((0.0f32, 0.0f32), |(a, b), o| (a.max(o), b.max(-o)));
    let [i, j] = through[..] else { return false };
    if most.0.min(most.1) < near.max((most.0 + most.1) * 0.1) {
        return false;
    }
    let on = |i: usize| {
        let (a, b) = (line[i], line[(i + 1) % n]);
        let mut p = a.lerp(b, (at - a[axis]) / (b[axis] - a[axis]));
        p[axis] = at;
        p
    };
    let one: Vec<Vec3> = (i + 1..=j).map(|k| line[k]).collect();
    let two: Vec<Vec3> = (j + 1..=i + n).map(|k| line[k % n]).collect();
    // The longer half is the one that is kept.
    let long = |half: &[Vec3]| Curve::new(half.to_vec(), false).long();
    let (from, half, to) = if long(&one) >= long(&two) { (on(i), one, on(j)) } else { (on(j), two, on(i)) };
    let twin: Vec<Vec3> = half.iter().rev().map(|p| flipped(*p, (axis, at))).collect();
    *line = [vec![from], half, vec![to], twin].concat();
    line.dedup_by(|a, b| a.distance(*b) < near * 0.01);
    true
}

/// `count` places around it: one at every corner, and the rest evenly between them. `turn`: how far around the first
/// one is moved, in parts of a step, when there is no corner to begin at.
fn places(line: &Curve, count: usize, held: &[Vec3], turn: f32) -> Vec<Vec3> {
    let long = line.long();
    let window = long / 60.0;
    let fine = line.even(long / 240.0);
    let steps = fine.points().len();
    let bend: Vec<f32> = (0..steps)
        .map(|i| {
            let far = long * i as f32 / steps as f32;
            let p = fine.at(far);
            (p - fine.at(far - window)).angle_between(fine.at(far + window) - p)
        })
        .collect();
    let wide = 6;
    let is_most = |i: usize| {
        let around = (1..=wide).flat_map(|k| [(i + k) % steps, (i + steps - k) % steps]);
        bend[i] > SHARP && around.into_iter().all(|j| bend[j] < bend[i] || bend[j] == bend[i] && i < j)
    };
    let mut fixed: Vec<f32> = (0..steps).filter(|i| is_most(*i)).map(|i| long * i as f32 / steps as f32).collect();
    if fixed.len() + held.len() > count {
        fixed.clear();
    }
    for p in held {
        let far = line.points().iter().enumerate().min_by(|a, b| a.1.distance(*p).total_cmp(&b.1.distance(*p)));
        let far = far.map_or(0.0, |(i, _)| line.far_of(i));
        let apart = |f: f32| ((f - far).abs()).min(long - (f - far).abs());
        fixed.retain(|f| apart(*f) > window * 2.0);
        fixed.push(far);
    }
    fixed.sort_by(f32::total_cmp);
    if fixed.is_empty() {
        return (0..count).map(|i| line.at(long * (i as f32 + turn) / count as f32)).collect();
    }
    let n = fixed.len();
    let pieces: Vec<f32> =
        (0..n).map(|i| if i + 1 < n { fixed[i + 1] - fixed[i] } else { fixed[0] + long - fixed[i] }).collect();
    let mut shares: Vec<usize> = pieces.iter().map(|p| ((p / long * count as f32).round() as usize).max(1)).collect();
    while shares.iter().sum::<usize>() != count {
        let is_more = shares.iter().sum::<usize>() < count;
        let size = |i: usize| pieces[i] / if is_more { shares[i] as f32 } else { shares[i] as f32 - 0.999 };
        let all = (0..n).filter(|i| is_more || shares[*i] > 1);
        let found = if is_more {
            all.max_by(|a, b| size(*a).total_cmp(&size(*b)))
        } else {
            all.min_by(|a, b| size(*a).total_cmp(&size(*b)))
        };
        let Some(i) = found else { break };
        shares[i] = if is_more { shares[i] + 1 } else { shares[i] - 1 };
    }
    (0..n)
        .flat_map(|i| (0..shares[i]).map(move |k| (i, k)))
        .map(|(i, k)| line.at(fixed[i] + pieces[i] * k as f32 / shares[i] as f32))
        .collect()
}

/// How the points of `b` are turned so that they lie beside those of `a`, and how far apart they are then.
fn beside(a: &[Vec3], b: &[Vec3]) -> (Vec<usize>, f32) {
    let n = a.len();
    let mut best: (Vec<usize>, f32) = ((0..n).collect(), f32::INFINITY);
    // Seen from their middles, so that a long way between them does not hide how they are turned.
    let middle = |all: &[Vec3]| all.iter().sum::<Vec3>() / n as f32;
    let (ma, mb) = (middle(a), middle(b));
    for turned in [false, true] {
        for by in 0..n {
            let to = |i: usize| if turned { (by + n - i) % n } else { (by + i) % n };
            let cost: f32 = (0..n).map(|i| (a[i] - ma).distance_squared(b[to(i)] - mb)).sum();
            if cost < best.1 {
                best = ((0..n).map(to).collect(), cost);
            }
        }
    }
    let far = (0..n).map(|i| a[i].distance(b[best.0[i]])).sum::<f32>() / n as f32;
    (best.0, far)
}

/// Something a ring can be joined to.
struct Rim {
    part: Option<u32>,
    /// Points of the mesh, or none for the ring that waits.
    own: Option<Vec<u32>>,
    at: Vec<Vec3>,
}

/// Lays a ring that is `line` around, with `count` points unless what it joins has another number of them. `waiting`:
/// the ring before it, when that one joined nothing. None: the mesh is there already.
#[allow(clippy::too_many_arguments)]
pub fn lay(
    hand: &mut HandMesh,
    under: &Under,
    cut: Cut,
    mut line: Vec<Vec3>,
    count: usize,
    waiting: &[Vec3],
    part: u32,
    mirrors: &[Mirror],
    near: f32,
) -> Option<Laid> {
    let mesh = &hand.mesh;
    let over: Vec<Mirror> = mirrors.iter().copied().filter(|m| alike(&mut line, *m, near)).collect();
    let held: Vec<Vec3> = line.iter().filter(|p| over.iter().any(|(axis, at)| p[*axis] == *at)).copied().collect();
    let line = Curve::new(line, true);
    let step = line.long() / count.max(3) as f32;
    let looks = (0..16).map(|i| under.land(line.at(line.long() * i as f32 / 16.0)));
    if looks.filter(|(p, up)| under.is_covered(*p, *up, step)).count() > 5 {
        return None;
    }
    let middle = |all: &[Vec3]| all.iter().sum::<Vec3>() / all.len().max(1) as f32;
    let center = middle(line.points());
    let radius = line.long() / std::f32::consts::TAU;
    let part_at = |rim: &[u32]| {
        let f = mesh.faces.iter().position(|f| rim.first().is_some_and(|p| f.contains(p)))?;
        mesh.part.get(f).copied()
    };
    let mut rims: Vec<Rim> = (under.rims.iter())
        .map(|r| Rim {
            part: part_at(r),
            own: Some(r.clone()),
            at: r.iter().map(|i| mesh.points[*i as usize]).collect(),
        })
        .collect();
    rims.push(Rim { part: None, own: None, at: waiting.to_vec() });
    // On each side of the cut the nearest one, when what is between lies along the model.
    let mut chosen: Vec<(Rim, Vec<Vec3>, Vec<usize>, f32)> = Vec::new();
    for rim in rims.into_iter().filter(|r| (3..=400).contains(&r.at.len()) && r.part.is_none_or(|p| p == part)) {
        let n = rim.at.len();
        let turns = if held.is_empty() { 8 } else { 1 };
        let tries = (0..turns).map(|t| {
            let own = places(&line, n, &held, t as f32 / turns as f32);
            let (order, far) = beside(&rim.at, &own);
            (own, order, far)
        });
        let Some((own, order, far)) = tries.min_by(|a, b| a.2.total_cmp(&b.2)) else { continue };
        let lies_along = (0..n)
            .map(|i| {
                let p = (rim.at[i] + own[order[i]]) / 2.0;
                under.land(p).0.distance(p)
            })
            .sum::<f32>()
            / n as f32;
        let high = rim.at.iter().map(|p| (*p - cut.at).dot(cut.normal)).sum::<f32>() / n as f32;
        // A flat rim, or one that looks another way, is not of the same round thing.
        let is_across = high.abs() > middle(&rim.at).distance(center) * 0.35;
        let rim_long = Curve::new(rim.at.clone(), true).long();
        let is_like = rim_long < line.long() * 4.0 && rim_long > line.long() / 4.0;
        if n == own.len() && is_across && is_like && lies_along < radius.min(rim_long / std::f32::consts::TAU) * 0.5 {
            chosen.push((rim, own, order, far * high.signum()));
        }
    }
    chosen.sort_by(|a, b| a.3.abs().total_cmp(&b.3.abs()));
    let Some((_, ring, ..)) = chosen.first() else {
        let count = count.max(over.len() * 4).max(3);
        // As many on each side of a mirror.
        let count = if over.is_empty() { count } else { count.next_multiple_of(2 * over.len()) };
        return Some(Laid::Alone(places(&line, count, &held, 0.0)));
    };
    let ring = ring.clone();
    let start = mesh.points.len() as u32;
    let mut added = Added { points: ring.clone(), ..Added::default() };
    let mut sides_done = Vec::new();
    for (rim, _, _, far) in &chosen {
        let n = rim.at.len();
        if n != ring.len() || sides_done.contains(&far.is_sign_positive()) {
            continue;
        }
        sides_done.push(far.is_sign_positive());
        let (order, _) = beside(&rim.at, &ring);
        let own: Vec<u32> = rim.own.clone().unwrap_or_else(|| {
            let first = start + added.points.len() as u32;
            added.points.extend(&rim.at);
            (first..first + n as u32).collect()
        });
        let mut faces: Vec<[u32; 4]> = (0..n)
            .map(|i| {
                let j = (i + 1) % n;
                [own[j], own[i], start + order[i] as u32, start + order[j] as u32]
            })
            .collect();
        if rim.own.is_none() {
            // Nothing beside it tells which way it looks: the model does.
            let at = |i: u32| if i < start { mesh.points[i as usize] } else { added.points[(i - start) as usize] };
            let out: f32 = faces
                .iter()
                .map(|f| {
                    let c = f.map(at);
                    (c[2] - c[0]).cross(c[3] - c[1]).dot(under.land(c.iter().sum::<Vec3>() / 4.0).1)
                })
                .sum();
            if out < 0.0 {
                faces.iter_mut().for_each(|f| f.reverse());
            }
        }
        added.part.extend(vec![part; faces.len()]);
        added.faces.extend(faces);
    }
    let added = on_all_sides(added, mesh, mirrors, near);
    let count = added.faces.len();
    hand.add(&added);
    hand.mesh.compact();
    Some(Laid::Joined(count))
}

/// For the look of it: the same ring behind every mirror it does not stand on.
pub fn twins(ring: &[Vec3], mirrors: &[Mirror]) -> Vec<Vec<Vec3>> {
    let mut all = vec![ring.to_vec()];
    for &mirror in mirrors {
        let more: Vec<Vec<Vec3>> = all.iter().map(|r| r.iter().map(|p| flipped(*p, mirror)).collect()).collect();
        all.extend(more);
    }
    all
}

/// Two rims with as many points each, joined by a row of quads.
pub(crate) fn between(mesh: &QuadMesh, a: &[u32], b: &[u32]) -> Option<Vec<[u32; 4]>> {
    let n = a.len();
    if n != b.len() || n < 3 {
        return None;
    }
    let at = |r: &[u32]| -> Vec<Vec3> { r.iter().map(|i| mesh.points[*i as usize]).collect() };
    let (own, other) = (at(a), at(b));
    // Both go the way their faces do, so they are joined against each other.
    let cost = |by: usize| -> f32 { (0..n).map(|i| own[i].distance_squared(other[(by + n - i) % n])).sum() };
    let by = (0..n).min_by(|x, y| cost(*x).total_cmp(&cost(*y)))?;
    let to = |i: usize| b[(by + n - i % n) % n];
    Some((0..n).map(|i| [a[(i + 1) % n], a[i], to(i), to(i + 1)]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hand::sides;
    use app_mesh::Bvh;
    use glam::vec3;
    use std::collections::HashSet;
    use std::sync::Arc;

    /// A tube along X, round or with corners.
    fn tube(count: usize, is_round: bool) -> Ground {
        let mut points = Vec::new();
        for x in 0..=20 {
            for i in 0..count {
                let turn = std::f32::consts::TAU * i as f32 / count as f32;
                let (z, y) = turn.sin_cos();
                let grow = if is_round { 1.0 } else { 1.0 / y.abs().max(z.abs()) };
                points.push(vec3(x as f32 * 0.5 - 5.0, y * grow, z * grow));
            }
        }
        let n = count as u32;
        let mut triangles = Vec::new();
        for x in 0..20 {
            for i in 0..n {
                let [a, b, c, d] = [x * n + i, x * n + (i + 1) % n, (x + 1) * n + (i + 1) % n, (x + 1) * n + i];
                triangles.extend([[a, b, c], [a, c, d]]);
            }
        }
        Ground::new(Arc::new(Bvh::new(&points, &triangles)), &points, &triangles)
    }

    fn put(hand: &mut HandMesh, x: f32, tilt: f32, wait: &mut Vec<Vec3>, is_round: bool, mirrors: &[Mirror]) -> usize {
        let under = Under::new(hand, Some(tube(40, is_round)));
        let cut = Cut { at: vec3(x, 0.0, 0.0), normal: vec3(1.0, tilt, 0.0).normalize() };
        let line = under.model().and_then(|m| cut.around(m, vec3(x, 0.0, 1.0))).unwrap_or_default();
        match lay(hand, &under, cut, line, 8, wait, 0, mirrors, 1e-3) {
            Some(Laid::Alone(ring)) => {
                *wait = ring;
                0
            }
            Some(Laid::Joined(n)) => {
                wait.clear();
                n
            }
            None => 99,
        }
    }

    fn check(mesh: &QuadMesh) {
        let all: Vec<(u32, u32)> = mesh.faces.iter().flat_map(sides).collect();
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
        for f in 0..mesh.faces.len() {
            let c = mesh.center(f);
            assert!(mesh.area_normal(f).dot(vec3(0.0, c.y, c.z)) > 0.1, "{f}");
        }
    }

    #[test]
    fn rings_are_joined_one_after_the_other() {
        let (mut hand, mut wait) = (HandMesh::default(), Vec::new());
        assert_eq!(put(&mut hand, -3.0, 0.1, &mut wait, true, &[]), 0);
        assert_eq!(wait.len(), 8);
        assert_eq!(put(&mut hand, -1.0, 0.0, &mut wait, true, &[]), 8);
        assert_eq!(put(&mut hand, 3.0, 0.2, &mut wait, true, &[]), 8);
        // There is a mesh there already.
        assert_eq!(put(&mut hand, 1.0, 0.0, &mut wait, true, &[]), 99);
        check(&hand.mesh);
        assert_eq!((hand.mesh.points.len(), hand.mesh.faces.len()), (24, 16));
    }

    #[test]
    fn corners_get_a_point_each() {
        let (mut hand, mut wait) = (HandMesh::default(), Vec::new());
        put(&mut hand, -3.0, 0.0, &mut wait, false, &[]);
        let corners = wait.iter().filter(|p| p.y.abs() > 0.97 && p.z.abs() > 0.97).count();
        assert_eq!((corners, wait.len()), (4, 8));
    }

    #[test]
    fn a_ring_through_the_mirror_is_alike_and_one_beside_it_is_made_twice() {
        let (mut hand, mut wait) = (HandMesh::default(), Vec::new());
        put(&mut hand, 1.0, 0.1, &mut wait, true, &[(0, 0.0), (1, 0.0)]);
        assert_eq!(put(&mut hand, 3.0, 0.2, &mut wait, true, &[(0, 0.0), (1, 0.0)]), 16);
        check(&hand.mesh);
        let find = crate::hand::Near::new(&hand.mesh, 1e-3);
        for p in &hand.mesh.points {
            assert!(find.at(flipped(*p, (0, 0.0))).is_some() && find.at(flipped(*p, (1, 0.0))).is_some());
        }
        // Between them there is a gap that one ring closes on both sides.
        assert_eq!(put(&mut hand, 0.0, 0.0, &mut wait, true, &[(1, 0.0)]), 16);
        check(&hand.mesh);
    }
}
