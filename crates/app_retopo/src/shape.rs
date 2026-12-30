//! A circle, a rectangle, a ring or an outline drawn by hand, laid on the model as quads. Where there is a mesh it is
//! opened under the shape and joined to it at once, point to point, so that there are quads alone. Beside an open edge the
//! two are sewn together instead.

use crate::fill::{Added, join_to};
use crate::hand::{HandMesh, Mirror, Near, flipped, sides};
use crate::patch::{Patch, grid, patch};
use crate::steps::relax;
use app_mesh::{Bvh, NONE, QuadMesh};
use glam::{Vec2, Vec3, vec2};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShapeKind {
    #[default]
    Circle,
    Rectangle,
    Ring,
    Free,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub kind: ShapeKind,
    pub center: Vec3,
    /// Straight out from the model there.
    pub normal: Vec3,
    /// Along the first side of a rectangle.
    pub across: Vec3,
    /// From the middle to the side. The same twice for a circle.
    pub half: [f32; 2],
    /// Once around, for one drawn by hand.
    pub line: Vec<Vec3>,
    /// How wide the band of a ring is, as a part of its size.
    pub band: f32,
    /// One more loop on each side of the outline, so that it stays sharp when it is smoothed.
    pub loops: bool,
    /// Points around, where there is no mesh to join.
    pub count: u32,
    pub part: u32,
}

/// How it went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Laid {
    /// There was nothing to join.
    Alone,
    Joined,
    /// The mesh ends under it or beside it.
    Sewn,
}

/// The flat place a shape is thought out in.
#[derive(Clone, Copy)]
struct Frame {
    center: Vec3,
    u: Vec3,
    v: Vec3,
    n: Vec3,
}

impl Frame {
    fn flat(&self, p: Vec3) -> Vec2 {
        let d = p - self.center;
        vec2(d.dot(self.u), d.dot(self.v))
    }

    fn height(&self, p: Vec3) -> f32 {
        (p - self.center).dot(self.n)
    }

    /// On the model, right over or under that place.
    fn on(&self, at: Vec2, ground: Option<&Bvh>) -> Vec3 {
        let mut probe = self.center + self.u * at.x + self.v * at.y;
        let Some(ground) = ground else { return probe };
        let mut best = (f32::INFINITY, probe);
        for _ in 0..8 {
            let Some(near) = ground.nearest(probe) else { break };
            let off = at - self.flat(near.point);
            if off.length() < best.0 {
                best = (off.length(), near.point);
            }
            probe = near.point + self.u * off.x + self.v * off.y;
        }
        best.1
    }
}

/// An outline, once around to the left, with the places of its corners.
struct Outline {
    points: Vec<Vec2>,
    /// How far around each point is.
    far: Vec<f32>,
    corners: Vec<f32>,
}

impl Outline {
    fn new(points: Vec<Vec2>, corners: &[usize]) -> Self {
        let mut far = vec![0.0];
        for i in 0..points.len() {
            far.push(far[i] + points[i].distance(points[(i + 1) % points.len()]));
        }
        let corners = corners.iter().map(|c| far[*c]).collect();
        Self { points, far, corners }
    }

    fn long(&self) -> f32 {
        self.far.last().copied().unwrap_or(0.0)
    }

    fn at(&self, far: f32) -> Vec2 {
        let n = self.points.len();
        let far = far.rem_euclid(self.long().max(1e-20));
        let i = self.far.partition_point(|f| *f <= far).clamp(1, n) - 1;
        let step = (self.far[i + 1] - self.far[i]).max(1e-20);
        self.points[i].lerp(self.points[(i + 1) % n], (far - self.far[i]) / step)
    }

    fn holds(&self, p: Vec2) -> bool {
        is_inside(&self.points, p)
    }
}

fn is_inside(all: &[Vec2], p: Vec2) -> bool {
    let mut is_in = false;
    for i in 0..all.len() {
        let (a, b) = (all[i], all[(i + 1) % all.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            is_in = !is_in;
        }
    }
    is_in
}

fn area(all: &[Vec2]) -> f32 {
    (0..all.len()).map(|i| all[i].perp_dot(all[(i + 1) % all.len()])).sum::<f32>() / 2.0
}

fn to_side(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-20)).clamp(0.0, 1.0))
}

/// Out from the outline, or in when `by` is below nothing.
fn moved_out(all: &[Vec2], by: f32) -> Vec<Vec2> {
    let n = all.len();
    (0..n)
        .map(|i| {
            let (a, b) = (all[i] - all[(i + n - 1) % n], all[(i + 1) % n] - all[i]);
            let (a, b) = (a.normalize_or_zero(), b.normalize_or_zero());
            let out = -(a + b).normalize_or_zero().perp();
            all[i] + out * by / a.dot(b).mul_add(0.5, 0.5).max(0.0).sqrt().max(0.6)
        })
        .collect()
}

/// A line drawn by hand, evened out, with the sharp places that were meant.
fn free_outline(mut line: Vec<Vec2>) -> Option<Outline> {
    if area(&line) < 0.0 {
        line.reverse();
    }
    let whole = Outline::new(line, &[]);
    let long = whole.long();
    if long <= 0.0 {
        return None;
    }
    let n = 160;
    let mut all: Vec<Vec2> = (0..n).map(|i| whole.at(long * i as f32 / n as f32)).collect();
    let smooth = |all: &[Vec2], held: &[usize]| -> Vec<Vec2> {
        let one = |i: usize| {
            if held.contains(&i) { all[i] } else { (all[(i + n - 1) % n] + all[i] * 2.0 + all[(i + 1) % n]) / 4.0 }
        };
        (0..n).map(one).collect()
    };
    for _ in 0..3 {
        all = smooth(&all, &[]);
    }
    let step = 6;
    let turn = |i: usize| {
        let (a, b) = (all[i] - all[(i + n - step) % n], all[(i + step) % n] - all[i]);
        a.angle_to(b).abs()
    };
    let turns: Vec<f32> = (0..n).map(turn).collect();
    let is_top = |i: &usize| {
        turns[*i] > 0.95
            && (1..=step * 2).all(|k| turns[*i] >= turns[(i + k) % n] && turns[*i] > turns[(i + n - k) % n])
    };
    let corners: Vec<usize> = (0..n).filter(is_top).collect();
    for _ in 0..10 {
        all = smooth(&all, &corners);
    }
    (area(&all) > 0.0).then(|| Outline::new(all, &corners))
}

/// What is taken away and what comes.
#[derive(Clone, Debug, Default)]
struct Change {
    gone: HashSet<u32>,
    /// Faces of the points that are there and of new ones after them.
    added: Added,
    /// Points around it that may even out a little, and how much.
    eases: Vec<(u32, f32)>,
}

/// Where the mesh was opened.
enum Hole {
    None,
    /// Once around, to the left.
    Round(Vec<u32>),
    Open,
}

impl Shape {
    fn frame(&self) -> Frame {
        let n = self.normal.normalize_or(Vec3::Z);
        let u = (self.across - n * self.across.dot(n)).normalize_or(n.any_orthonormal_vector());
        Frame { center: self.center, u, v: n.cross(u), n }
    }

    fn outline(&self, frame: &Frame) -> Option<Outline> {
        let [w, h] = self.half;
        match self.kind {
            ShapeKind::Circle | ShapeKind::Ring => {
                let turn = |i: usize| std::f32::consts::TAU * (i as f32 / 96.0 - 0.375);
                Some(Outline::new((0..96).map(|i| Vec2::from_angle(turn(i)) * w).collect(), &[]))
            }
            ShapeKind::Rectangle => {
                Some(Outline::new(vec![vec2(-w, -h), vec2(w, -h), vec2(w, h), vec2(-w, h)], &[0, 1, 2, 3]))
            }
            ShapeKind::Free => free_outline(self.line.iter().map(|p| frame.flat(*p)).collect()),
        }
    }

    fn mirrored(&self, mirror: Mirror) -> Self {
        let turn = |d: Vec3| flipped(d, (mirror.0, 0.0));
        Self {
            center: flipped(self.center, mirror),
            normal: turn(self.normal),
            across: turn(self.across),
            line: self.line.iter().map(|p| flipped(*p, mirror)).collect(),
            ..self.clone()
        }
    }

    /// One that lies over a mirror stands in the middle of it. False: it lies on one side.
    fn put_on_mirror(&mut self, (axis, at): Mirror) -> bool {
        let far = self.center[axis] - at;
        let reach = match self.kind {
            ShapeKind::Free => {
                let first = self.line.first().map_or(0.0, |p| p[axis] - at);
                if self.line.iter().all(|p| (p[axis] - at) * first > 0.0) {
                    return false;
                }
                // The longest stretch on one side, and the same on the other.
                let n = self.line.len();
                let is_new = |i: usize| (self.line[i][axis] > at) != (self.line[(i + n - 1) % n][axis] > at);
                let starts: Vec<usize> = (0..n).filter(|i| is_new(*i)).collect();
                let runs = starts.iter().enumerate().map(|(k, s)| {
                    let end = starts[(k + 1) % starts.len()];
                    (0..(end + n - s - 1) % n + 1).map(|i| self.line[(s + i) % n]).collect::<Vec<_>>()
                });
                let Some(run) = runs.max_by_key(Vec::len) else { return false };
                let mut line = run.clone();
                line.extend(run.iter().rev().map(|p| flipped(*p, (axis, at))));
                self.line = line;
                f32::INFINITY
            }
            _ => {
                let frame = self.frame();
                let [w, h] = self.half;
                (frame.u[axis] * w).abs() + (frame.v[axis] * h).abs()
            }
        };
        if far.abs() >= reach {
            return false;
        }
        self.center[axis] = at;
        if self.normal[axis].abs() < 0.9 {
            self.normal[axis] = 0.0;
            self.normal = self.normal.normalize_or(Vec3::Z);
        }
        let frame = self.frame();
        self.across = if frame.u[axis].abs() > 0.7 {
            let mut along = Vec3::ZERO;
            along[axis] = frame.u[axis].signum();
            along
        } else {
            let mut along = frame.u;
            along[axis] = 0.0;
            along
        };
        true
    }

    /// Opens the mesh under it.
    fn open(&self, mesh: &QuadMesh, frame: &Frame, outline: &Outline) -> (HashSet<u32>, Hole) {
        let size = outline.points.iter().map(|p| p.length()).fold(0.0, f32::max);
        let flat: Vec<Vec2> = mesh.points.iter().map(|p| frame.flat(*p)).collect();
        // Those that may be reached at all.
        let within = |far: f32| -> Vec<u32> {
            (0..mesh.faces.len() as u32)
                .filter(|&f| {
                    let c = QuadMesh::corners(&mesh.faces[f as usize]);
                    let (low, high) = c.iter().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(a, b), i| {
                        (a.min(flat[*i as usize]), b.max(flat[*i as usize]))
                    });
                    mesh.part[f as usize] == self.part
                        && low.cmple(Vec2::splat(far)).all()
                        && high.cmpge(Vec2::splat(-far)).all()
                        && frame.height(mesh.center(f as usize)).abs() < far * 0.8
                        && mesh.area_normal(f as usize).normalize_or_zero().dot(frame.n) > 0.15
                })
                .collect()
        };
        let near = within(size * 1.6);
        let (mut sum, mut count) = (0.0, 0);
        for f in &near {
            for (a, b) in sides(&mesh.faces[*f as usize]) {
                sum += mesh.points[a as usize].distance(mesh.points[b as usize]);
                count += 1;
            }
        }
        let quad = sum / count.max(1) as f32;
        // A small one may need some around it too.
        let near = within((size * 1.6).max(size + quad * 2.0));
        let margin = (quad * 0.4).min(size * 0.3);
        let step = (quad * 0.3).max(outline.long() / 400.0);
        let steps = (outline.long() / step.max(1e-20)).ceil().clamp(24.0, 400.0) as usize;
        let around: Vec<Vec2> = (0..steps).map(|i| outline.at(outline.long() * i as f32 / steps as f32)).collect();
        let is_under = |f: &u32| {
            let c: Vec<Vec2> = QuadMesh::corners(&mesh.faces[*f as usize]).iter().map(|i| flat[*i as usize]).collect();
            let (low, high) = c.iter().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)));
            let (low, high) = (low - margin, high + margin);
            let touches = |p: &Vec2| {
                p.cmpge(low).all()
                    && p.cmple(high).all()
                    && (is_inside(&c, *p) || (0..c.len()).any(|i| to_side(*p, c[i], c[(i + 1) % c.len()]) < margin))
            };
            outline.holds(c.iter().sum::<Vec2>() / c.len() as f32) || around.iter().any(touches)
        };
        let mut gone: HashSet<u32> = near.iter().filter(|f| is_under(f)).copied().collect();
        if gone.is_empty() {
            return (gone, Hole::None);
        }
        let all: HashMap<(u32, u32), u32> =
            (0..mesh.faces.len() as u32).flat_map(|f| sides(&mesh.faces[f as usize]).map(move |s| (s, f))).collect();
        let grow = |gone: &mut HashSet<u32>, points: &[u32]| {
            let new =
                near.iter().filter(|f| QuadMesh::corners(&mesh.faces[**f as usize]).iter().any(|p| points.contains(p)));
            let before = gone.len();
            gone.extend(new);
            gone.len() > before
        };
        for _ in 0..12 {
            let rim: Vec<(u32, u32)> = gone
                .iter()
                .flat_map(|f| sides(&mesh.faces[*f as usize]))
                .filter(|(a, b)| all.get(&(*b, *a)).is_none_or(|g| !gone.contains(g)))
                .collect();
            let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
            rim.iter().for_each(|(a, b)| next.entry(*a).or_default().push(*b));
            // Two holes that meet in a point become one.
            let mut pinched: Vec<u32> = next.iter().filter(|(_, to)| to.len() > 1).map(|(p, _)| *p).collect();
            pinched.sort_unstable();
            if !pinched.is_empty() {
                if grow(&mut gone, &pinched) {
                    continue;
                }
                return (gone, Hole::Open);
            }
            let mut loops: Vec<Vec<u32>> = Vec::new();
            let mut left: HashSet<u32> = next.keys().copied().collect();
            let mut starts: Vec<u32> = next.keys().copied().collect();
            starts.sort_unstable();
            for start in starts {
                let (mut ring, mut now) = (Vec::new(), start);
                while left.remove(&now) {
                    ring.push(now);
                    now = next[&now][0];
                }
                if !ring.is_empty() {
                    loops.push(ring);
                }
            }
            let turns = |l: &Vec<u32>| area(&l.iter().map(|i| flat[*i as usize]).collect::<Vec<_>>());
            let is_joined = |l: &Vec<u32>| (0..l.len()).all(|i| all.contains_key(&(l[(i + 1) % l.len()], l[i])));
            let outer: Vec<&Vec<u32>> = loops.iter().filter(|l| turns(l) > 0.0).collect();
            // A hole that was in the mesh already is filled over. A piece of mesh left inside is not.
            let has_island = loops.iter().any(|l| turns(l) <= 0.0 && is_joined(l));
            let [ring] = outer[..] else { return (gone, Hole::Open) };
            if has_island || !is_joined(ring) {
                return (gone, Hole::Open);
            }
            // Around fewer than eight points it would not be round.
            if ring.len() < 8 && self.kind != ShapeKind::Rectangle {
                let far = |i: &u32| flat[*i as usize].length();
                let nearest = ring.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)));
                if nearest.is_some_and(|p| grow(&mut gone, &[p])) {
                    continue;
                }
            }
            let is_around = is_inside(&ring.iter().map(|i| flat[*i as usize]).collect::<Vec<_>>(), outline.at(0.0));
            return if is_around { (gone, Hole::Round(ring.clone())) } else { (gone, Hole::Open) };
        }
        (gone, Hole::Open)
    }

    /// Where on the outline each point goes: beside those of `rim`, or as many as he asked for. And where a grid inside
    /// has its first corner, and how wide it is, when that is known.
    fn places(&self, outline: &Outline, rim: Option<&[Vec2]>) -> (Vec<Vec2>, Option<(usize, usize)>) {
        let m = rim.map_or((self.count.clamp(8, 400) / 2 * 2) as usize, <[Vec2]>::len);
        let long = outline.long();
        if self.kind == ShapeKind::Rectangle && m >= 4 && m.is_multiple_of(2) {
            let half = m / 2;
            let sides = outline.corners.clone();
            let (start, wide) = match rim {
                None => {
                    let [w, h] = self.half;
                    (0, ((half as f32 * w / (w + h).max(1e-20)).round() as usize).clamp(1, half - 1))
                }
                Some(rim) => {
                    let grow = rim.iter().map(|p| p.length()).sum::<f32>()
                        / rim.len() as f32
                        / outline.points.iter().map(|p| p.length() * 0.8).sum::<f32>().max(1e-20)
                        * 4.0;
                    let cost = |&(s, w): &(usize, usize)| -> f32 {
                        [s, s + w, s + half, s + half + w]
                            .iter()
                            .zip(&outline.points)
                            .map(|(i, c)| rim[i % m].distance_squared(*c * grow))
                            .sum()
                    };
                    (0..m)
                        .flat_map(|s| (1..half).map(move |w| (s, w)))
                        .min_by(|a, b| cost(a).total_cmp(&cost(b)))
                        .unwrap_or((0, half / 2))
                }
            };
            let mut out = vec![Vec2::ZERO; m];
            let counts = [wide, half - wide, wide, half - wide];
            let mut i = 0;
            for (k, count) in counts.into_iter().enumerate() {
                let (a, b) = (sides[k], if k == 3 { long } else { sides[k + 1] });
                for j in 0..count {
                    out[(start + i) % m] = outline.at(a + (b - a) * j as f32 / count as f32);
                    i += 1;
                }
            }
            return (out, Some((start, wide)));
        }
        let step = long / m as f32;
        let phase = rim.map_or(0.0, |rim| {
            let tries = 4 * m;
            // Only so many are looked at of a very long one.
            let skip = (m / 64).max(1);
            let cost = |t: usize| -> f32 {
                let first = long * t as f32 / tries as f32;
                (0..m).step_by(skip).map(|i| rim[i].distance_squared(outline.at(first + step * i as f32))).sum()
            };
            let best = (0..tries).min_by(|a, b| cost(*a).total_cmp(&cost(*b))).unwrap_or(0);
            long * best as f32 / tries as f32
        });
        // Each corner gets the point that is nearest, and the others share what is between.
        let mut held: Vec<(usize, f32)> = Vec::new();
        for c in &outline.corners {
            let i = ((c - phase) / step).round().rem_euclid(m as f32) as usize % m;
            if held.iter().all(|h| h.0 != i) {
                held.push((i, *c));
            }
        }
        held.sort_unstable_by_key(|h| h.0);
        let mut out: Vec<Vec2> = (0..m).map(|i| outline.at(phase + step * i as f32)).collect();
        for k in 0..held.len() {
            let ((i, a), (j, b)) = (held[k], held[(k + 1) % held.len()]);
            let count = if held.len() == 1 { m } else { (j + m - i) % m };
            let far = if held.len() == 1 { long } else { (b - a).rem_euclid(long) };
            (0..count).for_each(|n| out[(i + n) % m] = outline.at(a + far * n as f32 / count as f32));
        }
        if !m.is_multiple_of(2) {
            return (out, None);
        }
        // A grid that stands the same way as the frame, and so as the mesh around.
        let half = m / 2;
        let (low, high) =
            outline.points.iter().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)));
        let ideal = [low, vec2(high.x, low.y), high, vec2(low.x, high.y)];
        let cost = |&(s, w): &(usize, usize)| -> f32 {
            let own = [s, s + w, s + half, s + half + w];
            own.iter().zip(&ideal).map(|(i, c)| out[i % m].distance_squared(*c)).sum()
        };
        let wide = if self.kind == ShapeKind::Free { 1..half } else { half / 2..half - half / 2 + 1 };
        let best = (0..m).flat_map(|s| wide.clone().map(move |w| (s, w))).min_by(|a, b| cost(a).total_cmp(&cost(b)));
        (out, best)
    }

    fn change(&self, mesh: &QuadMesh, ground: Option<&Bvh>, quad: f32) -> Option<(Change, Laid)> {
        let frame = self.frame();
        let outline = self.outline(&frame)?;
        let (gone, hole) = self.open(mesh, &frame, &outline);
        // Past the end of the model it would be bent out of shape. One drawn by hand goes as far as it can.
        let size = outline.points.iter().map(|p| p.length()).fold(0.0, f32::max);
        let is_off = |i: usize| {
            let at = outline.at(outline.long() * i as f32 / 24.0);
            frame.flat(frame.on(at, ground)).distance(at) > size * 0.04
        };
        if self.kind != ShapeKind::Free && (0..24).any(is_off) {
            return None;
        }
        let count = mesh.points.len();
        let rim = match &hole {
            Hole::Round(rim) => Some(rim),
            _ => None,
        };
        let flat: Option<Vec<Vec2>> = rim.map(|r| r.iter().map(|i| frame.flat(mesh.points[*i as usize])).collect());
        let (places, corners) = self.places(&outline, flat.as_deref());
        let m = places.len();
        let wide = (area(&places).abs() / std::f32::consts::PI).sqrt() * 0.13;
        let mut offs = if self.loops { vec![wide, 0.0, -wide] } else { vec![0.0] };
        if self.kind == ShapeKind::Ring {
            let band = self.half[0] * self.band.clamp(0.05, 0.9);
            offs.push(-band);
            if self.loops {
                offs.last_mut().into_iter().for_each(|o| *o = -band.max(wide * 2.0));
            }
        }
        // The outer loop needs room before the rim.
        if let (true, Some(flat)) = (self.loops, &flat) {
            let room = (0..m).map(|i| flat[i].distance(places[i])).fold(f32::INFINITY, f32::min);
            offs[0] = offs[0].min(room * 0.6);
        }
        let mut points: Vec<Vec3> = Vec::new();
        let mut faces: Vec<[u32; 4]> = Vec::new();
        let mut last: Option<Vec<u32>> = rim.cloned();
        for off in offs {
            let first = (count + points.len()) as u32;
            points.extend(moved_out(&places, off).into_iter().map(|p| frame.on(p, ground)));
            let own: Vec<u32> = (first..first + m as u32).collect();
            if let Some(out) = last {
                faces.extend((0..m).map(|i| [out[i], out[(i + 1) % m], own[(i + 1) % m], own[i]]));
            }
            last = Some(own);
        }
        if self.kind != ShapeKind::Ring {
            let last = last?;
            let at: Vec<Vec3> = last.iter().map(|i| points[*i as usize - count]).collect();
            let inside: Option<Patch> = match corners {
                Some((start, wide)) => grid(&at, start, wide, ground),
                None => patch(&at, ground),
            };
            let (more, own) = inside?;
            let first = (count + points.len()) as u32;
            let to = |i: u32| match i as usize {
                _ if i == NONE => NONE,
                k if k < m => last[k],
                k => first + (k - m) as u32,
            };
            faces.extend(own.iter().map(|f| f.map(to)));
            points.extend(more);
        }
        let part = vec![self.part; faces.len()];
        let mut added = Added { points, faces, part };
        let mut eases = Vec::new();
        let laid = match (&hole, ground) {
            (Hole::Round(rim), _) => {
                eases.extend(rim.iter().map(|i| (*i, 1.0)));
                Laid::Joined
            }
            (Hole::Open, Some(ground)) => {
                let mut left = QuadMesh { points: mesh.points.clone(), ..QuadMesh::default() };
                for f in (0..mesh.faces.len()).filter(|f| !gone.contains(&(*f as u32))) {
                    left.faces.push(mesh.faces[f]);
                    left.part.push(mesh.part[f]);
                }
                let mut own = QuadMesh { points: added.points.clone(), ..QuadMesh::default() };
                own.faces =
                    added.faces.iter().map(|f| f.map(|i| if i == NONE { NONE } else { i - count as u32 })).collect();
                own.part.clone_from(&added.part);
                added = join_to(&left, &own, ground, quad.min(outline.long() / m as f32 * 1.5), self.part);
                Laid::Sewn
            }
            (Hole::Open, None) => Laid::Sewn,
            (Hole::None, _) => Laid::Alone,
        };
        Some((Change { gone, added, eases }, laid))
    }

    /// Lays it on the mesh, and behind every mirror. None: the model ends under it.
    pub fn lay(
        &self,
        hand: &mut HandMesh,
        ground: Option<&Bvh>,
        mirrors: &[Mirror],
        near: f32,
        quad: f32,
    ) -> Option<Laid> {
        let mut own = self.clone();
        let twice: Vec<Mirror> = mirrors.iter().copied().filter(|m| !own.put_on_mirror(*m)).collect();
        let over: Vec<Mirror> = mirrors.iter().copied().filter(|m| !twice.contains(m)).collect();
        // Without a model to lie on it follows the mesh that is there.
        let shell = ground.is_none().then(|| Bvh::new(&hand.mesh.points, &hand.mesh.triangles().0));
        let ground = ground.or(shell.as_ref().filter(|_| !hand.mesh.faces.is_empty()));
        let (mut change, laid) = own.change(&hand.mesh, ground, quad)?;
        for mirror in over {
            even(&mut change.added, mirror);
        }
        let mut all = vec![(own, change)];
        for mirror in twice {
            for (shape, change) in all.clone() {
                let twin = shape.mirrored(mirror);
                let is_apart = |c: &Change| all.iter().all(|a| a.1.gone.is_disjoint(&c.gone));
                let new = change.mirrored(&hand.mesh, mirror, near);
                let new = new.or_else(|| twin.change(&hand.mesh, ground, quad).map(|c| c.0)).filter(is_apart);
                all.extend(new.map(|c| (twin, c)));
            }
        }
        let count = hand.mesh.points.len();
        let mut added = Added::default();
        let mut gone = HashSet::new();
        let mut eases = Vec::new();
        for (_, change) in all {
            gone.extend(change.gone);
            eases.extend(change.eases);
            added.join(change.added, count);
        }
        hand.add(&added);
        ease(&mut hand.mesh, &gone, &eases, count, ground);
        hand.keep_faces(|f| !gone.contains(&(f as u32)));
        Some(laid)
    }
}

/// What is around the shape evens out a little, so that the quads between are not squeezed.
fn ease(mesh: &mut QuadMesh, gone: &HashSet<u32>, eases: &[(u32, f32)], count: usize, ground: Option<&Bvh>) {
    if eases.is_empty() {
        return;
    }
    let mut left = QuadMesh { points: mesh.points.clone(), ..QuadMesh::default() };
    for f in (0..mesh.faces.len()).filter(|f| !gone.contains(&(*f as u32))) {
        left.faces.push(mesh.faces[f]);
        left.part.push(mesh.part[f]);
    }
    let mut part = vec![0.0f32; mesh.points.len()];
    eases.iter().for_each(|(i, by)| part[*i as usize] = *by);
    let rim: HashSet<u32> = eases.iter().map(|e| e.0).collect();
    for (a, b) in left.faces.iter().flat_map(sides) {
        for (a, b) in [(a, b), (b, a)] {
            if rim.contains(&a) && !rim.contains(&b) && (b as usize) < count {
                part[b as usize] = 0.4;
            }
        }
    }
    relax(&mut left, ground, &part, 6);
    mesh.points = left.points;
}

/// Both halves of one that lies over a mirror become alike.
fn even(added: &mut Added, mirror: Mirror) {
    let (axis, at) = mirror;
    let old = added.points.clone();
    let long: Vec<f32> = {
        let mut near = vec![f32::INFINITY; old.len()];
        for f in added.faces.iter().filter(|_| !old.is_empty()) {
            let low =
                added.faces.iter().flatten().filter(|i| **i != NONE).max().map_or(0, |m| *m as usize + 1 - old.len());
            for (a, b) in sides(f) {
                if let (Some(a), Some(b)) = ((a as usize).checked_sub(low), (b as usize).checked_sub(low)) {
                    let d = old[a].distance(old[b]);
                    (near[a], near[b]) = (near[a].min(d), near[b].min(d));
                }
            }
        }
        near
    };
    for (i, p) in added.points.iter_mut().enumerate() {
        let twin = flipped(*p, mirror);
        let nearest =
            (0..old.len()).min_by(|a, b| old[*a].distance_squared(twin).total_cmp(&old[*b].distance_squared(twin)));
        let Some(j) = nearest.filter(|j| old[*j].distance(twin) < long[i] * 0.45) else { continue };
        *p = (old[i] + flipped(old[j], mirror)) / 2.0;
        if i == j {
            p[axis] = at;
        }
    }
}

impl Change {
    /// The same behind a mirror, when the mesh is alike there.
    fn mirrored(&self, mesh: &QuadMesh, mirror: Mirror, near: f32) -> Option<Self> {
        let find = Near::new(mesh, near);
        let count = mesh.points.len();
        let to = |i: u32| -> Option<u32> {
            if i == NONE || i as usize >= count { Some(i) } else { find.at(flipped(mesh.points[i as usize], mirror)) }
        };
        let sorted = |f: &[u32]| {
            let mut own = f.to_vec();
            own.sort_unstable();
            own
        };
        let mut gone = HashSet::new();
        if !self.gone.is_empty() {
            let of: HashMap<Vec<u32>, u32> =
                mesh.faces.iter().enumerate().map(|(f, c)| (sorted(QuadMesh::corners(c)), f as u32)).collect();
            for f in &self.gone {
                let own: Option<Vec<u32>> =
                    QuadMesh::corners(&mesh.faces[*f as usize]).iter().map(|i| to(*i)).collect();
                gone.insert(*of.get(&sorted(&own?))?);
            }
        }
        let mut faces = Vec::with_capacity(self.added.faces.len());
        for f in &self.added.faces {
            let mut own: Vec<u32> = QuadMesh::corners(f).iter().rev().map(|i| to(*i)).collect::<Option<_>>()?;
            own.resize(4, NONE);
            faces.push([own[0], own[1], own[2], own[3]]);
        }
        let points = self.added.points.iter().map(|p| flipped(*p, mirror)).collect();
        let eases = self.eases.iter().map(|(i, by)| Some((to(*i)?, *by))).collect::<Option<_>>()?;
        Some(Self { gone, added: Added { points, faces, part: self.added.part.clone() }, eases })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    fn sheet(n: i32, q: f32) -> HandMesh {
        let mut mesh = QuadMesh::default();
        for y in -n..=n {
            mesh.points.extend((-n..=n).map(|x| vec3(x as f32 * q, y as f32 * q, 0.0)));
        }
        let w = 2 * n as u32 + 1;
        for y in 0..w - 1 {
            for x in 0..w - 1 {
                let i = y * w + x;
                mesh.faces.push([i, i + 1, i + w + 1, i + w]);
                mesh.part.push(0);
            }
        }
        mesh.into()
    }

    fn shape(kind: ShapeKind, center: Vec3, half: [f32; 2]) -> Shape {
        Shape {
            kind,
            center,
            normal: Vec3::Z,
            across: Vec3::X,
            half,
            line: Vec::new(),
            band: 0.3,
            loops: false,
            count: 16,
            part: 0,
        }
    }

    /// No edge twice, all of it looking up, and how much it covers and how many open edges it has.
    fn check(mesh: &QuadMesh) -> (f32, usize) {
        let all: Vec<(u32, u32)> = mesh.faces.iter().flat_map(sides).collect();
        let set: HashSet<(u32, u32)> = all.iter().copied().collect();
        assert_eq!(all.len(), set.len(), "an edge has two faces on one side");
        assert!((0..mesh.faces.len()).all(|f| mesh.area_normal(f).z > 0.0), "a fold");
        let area = (0..mesh.faces.len()).map(|f| mesh.area_normal(f).z / 2.0).sum();
        (area, set.iter().filter(|(a, b)| !set.contains(&(*b, *a))).count())
    }

    #[test]
    fn a_circle_opens_the_mesh_and_joins_with_quads_alone() {
        for (at, r) in [(vec3(0.03, 0.02, 0.0), 0.45), (vec3(0.1, 0.1, 0.0), 0.05), (vec3(-0.3, 0.2, 0.0), 1.1)] {
            for loops in [false, true] {
                let mut hand = sheet(10, 0.2);
                let own = Shape { loops, ..shape(ShapeKind::Circle, at, [r, r]) };
                assert_eq!(own.lay(&mut hand, None, &[], 1e-4, 0.2), Some(Laid::Joined));
                let (area, open) = check(&hand.mesh);
                assert!((area - 16.0).abs() < 1e-3, "{area}");
                assert_eq!((open, hand.mesh.quad_count()), (80, hand.mesh.faces.len()));
                let on = hand.mesh.points.iter().filter(|p| (p.distance(at) - r).abs() < 1e-3).count();
                assert!(on >= 8, "{on}");
            }
        }
    }

    #[test]
    fn a_rectangle_keeps_its_corners() {
        let mut hand = sheet(10, 0.2);
        let own = shape(ShapeKind::Rectangle, vec3(0.05, -0.03, 0.0), [0.72, 0.33]);
        assert_eq!(own.lay(&mut hand, None, &[], 1e-4, 0.2), Some(Laid::Joined));
        assert_eq!(check(&hand.mesh).1, 80);
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let corner = vec3(0.05 + x * 0.72, -0.03 + y * 0.33, 0.0);
            assert!(hand.mesh.points.iter().any(|p| p.distance(corner) < 1e-4));
        }
        assert_eq!(hand.mesh.quad_count(), hand.mesh.faces.len());
    }

    #[test]
    fn a_ring_is_open_in_the_middle() {
        let mut hand = sheet(10, 0.2);
        let own = shape(ShapeKind::Ring, Vec3::ZERO, [0.6, 0.6]);
        own.lay(&mut hand, None, &[], 1e-4, 0.2).unwrap();
        let (area, open) = check(&hand.mesh);
        assert!(open > 80 && area < 15.6, "{area} {open}");
        assert!(hand.mesh.points.iter().all(|p| p.length() > 0.41));
    }

    #[test]
    fn alone_it_has_the_points_he_asked_for() {
        for kind in [ShapeKind::Circle, ShapeKind::Rectangle, ShapeKind::Ring] {
            let mut hand = HandMesh::default();
            let own = Shape { count: 12, ..shape(kind, vec3(1.0, 0.0, 0.0), [0.5, 0.5]) };
            assert_eq!(own.lay(&mut hand, None, &[(0, 0.0)], 1e-4, 0.2), Some(Laid::Alone));
            let rims = if kind == ShapeKind::Ring { 4 } else { 2 };
            assert_eq!(check(&hand.mesh).1, 12 * rims);
        }
    }

    #[test]
    fn both_sides_of_the_mirror_are_alike() {
        let middle = |kind| shape(kind, vec3(0.13, 0.31, 0.0), [0.5, 0.5]);
        let beside = |kind| shape(kind, vec3(1.0, 0.31, 0.0), [0.37, 0.37]);
        for kind in [ShapeKind::Circle, ShapeKind::Rectangle, ShapeKind::Ring] {
            for own in [middle(kind), beside(kind)] {
                let mut hand = sheet(10, 0.2);
                own.lay(&mut hand, None, &[(0, 0.0)], 1e-4, 0.2).unwrap();
                check(&hand.mesh);
                let find = Near::new(&hand.mesh, 1e-3);
                let alone = hand.mesh.points.iter().filter(|p| find.at(flipped(**p, (0, 0.0))).is_none()).count();
                assert_eq!(alone, 0, "{kind:?} at {}", own.center);
            }
        }
    }

    #[test]
    fn an_outline_by_hand_is_followed() {
        // A drop: round, with one sharp end.
        let at = |i: usize| {
            let t = std::f32::consts::TAU * i as f32 / 60.0;
            vec3(t.cos() * 0.8, t.sin() * 0.7 * (t / 2.0).sin(), 0.0)
        };
        let line: Vec<Vec3> = (0..60).map(at).collect();
        for n in [0, 10] {
            let mut hand = if n == 0 { HandMesh::default() } else { sheet(n, 0.2) };
            let own = Shape { line: line.clone(), ..shape(ShapeKind::Free, Vec3::ZERO, [0.8, 0.7]) };
            own.lay(&mut hand, None, &[], 1e-4, 0.2).unwrap();
            check(&hand.mesh);
            assert!(hand.mesh.points.iter().any(|p| p.distance(vec3(0.8, 0.0, 0.0)) < 0.06));
            assert_eq!(hand.mesh.quad_count(), hand.mesh.faces.len());
        }
    }

    #[test]
    fn at_the_end_of_the_mesh_it_is_sewn_on() {
        let mut hand = sheet(5, 0.2);
        let points = [vec3(-4.0, -4.0, 0.0), vec3(4.0, -4.0, 0.0), vec3(4.0, 4.0, 0.0), vec3(-4.0, 4.0, 0.0)];
        let ground = Bvh::new(&points, &[[0, 1, 2], [0, 2, 3]]);
        let own = shape(ShapeKind::Circle, vec3(1.0, 0.0, 0.0), [0.4, 0.4]);
        assert_eq!(own.lay(&mut hand, Some(&ground), &[], 1e-4, 0.2), Some(Laid::Sewn));
        check(&hand.mesh);
        // One piece.
        let mut group: Vec<usize> = (0..hand.mesh.points.len()).collect();
        for _ in 0..100 {
            for (a, b) in hand.mesh.faces.iter().flat_map(sides) {
                let low = group[a as usize].min(group[b as usize]);
                (group[a as usize], group[b as usize]) = (low, low);
            }
        }
        assert_eq!(group.iter().collect::<HashSet<_>>().len(), 1);
        let past = shape(ShapeKind::Circle, vec3(3.8, 0.0, 0.0), [0.4, 0.4]);
        assert_eq!(past.lay(&mut hand, Some(&ground), &[], 1e-4, 0.2), None);
    }
}
