//! From curves to clean rings: every piece that hangs together by itself, nothing lying over anything else.

use glam::{DVec2, Vec2};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;
use serde::{Deserialize, Serialize};

/// No piece of a curve turns more than this, in degrees.
const TURN: f64 = 3.0;
/// What turns more in one point is a corner.
pub(crate) const CORNER: f64 = 14.0;

/// A closed line under way, made of straight pieces and curves.
#[derive(Clone, Debug, Default)]
pub struct Path {
    pub rings: Vec<Vec<DVec2>>,
    now: Vec<DVec2>,
}

impl Path {
    pub fn move_to(&mut self, p: DVec2) {
        self.close();
        self.now.push(p);
    }

    pub fn line_to(&mut self, p: DVec2) {
        self.now.push(p);
    }

    pub fn quad_to(&mut self, b: DVec2, c: DVec2) {
        let a = self.now.last().copied().unwrap_or(b);
        self.cubic_to(a + (b - a) * (2.0 / 3.0), c + (b - c) * (2.0 / 3.0), c);
    }

    pub fn cubic_to(&mut self, b: DVec2, c: DVec2, d: DVec2) {
        let a = self.now.last().copied().unwrap_or(b);
        let ways = [b - a, c - b, d - c];
        let turn: f64 = ways.windows(2).map(|w| w[0].angle_to(w[1]).abs()).filter(|t| t.is_finite()).sum();
        // The curve turns fastest where it is tightest: some to spare.
        let n = ((turn.to_degrees() / TURN * 1.4).ceil() as usize).clamp(1, 96);
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let s = 1.0 - t;
            self.now.push(a * (s * s * s) + b * (3.0 * s * s * t) + c * (3.0 * s * t * t) + d * (t * t * t));
        }
    }

    pub fn close(&mut self) {
        let mut ring = std::mem::take(&mut self.now);
        while ring.len() > 1 && ring.first().zip(ring.last()).is_some_and(|(a, b)| a.distance(*b) < 1e-9) {
            ring.pop();
        }
        if ring.len() > 2 && ring.iter().all(|p| p.is_finite()) {
            self.rings.push(ring);
        }
    }
}

/// One piece that hangs together, in its own measure, and where it lies.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub name: String,
    pub at: Vec2,
    /// The outer one first, counterclockwise; then the holes, clockwise. What is inside lies to the left.
    pub rings: Vec<Vec<Vec2>>,
}

fn area(ring: &[[f64; 2]]) -> f64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            a[0] * b[1] - a[1] * b[0]
        })
        .sum::<f64>()
        / 2.0
}

/// Points that say nothing go: twice the same place, or on a straight line.
pub(crate) fn tidy(ring: &[[f64; 2]], small: f64) -> Vec<DVec2> {
    let mut out: Vec<DVec2> = Vec::with_capacity(ring.len());
    for p in ring.iter().map(|p| DVec2::from(*p)) {
        if out.last().is_none_or(|l| l.distance(p) > small) {
            out.push(p);
        }
    }
    while out.len() > 1 && out[0].distance(out[out.len() - 1]) <= small {
        out.pop();
    }
    let mut i = 0;
    while out.len() > 3 && i < out.len() {
        let n = out.len();
        let (a, b, c) = (out[(i + n - 1) % n], out[i], out[(i + 1) % n]);
        let long = a.distance(c).max(1e-12);
        if (b - a).perp_dot(c - a).abs() / long < small * 0.2 && (b - a).dot(c - b) > 0.0 {
            out.remove(i);
        } else {
            i += 1;
        }
    }
    out
}

/// Everything the rings cover, put together. `even`: what lies twice within is a hole, as drawings may have it.
pub fn sheets(name: &str, rings: &[Vec<DVec2>], even: bool) -> Vec<Sheet> {
    let all: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| r.iter().map(|p| p.to_array()).collect()).collect();
    if all.is_empty() {
        return Vec::new();
    }
    let points = || rings.iter().flatten();
    let low = points().fold(DVec2::INFINITY, |a, p| a.min(*p));
    let high = points().fold(DVec2::NEG_INFINITY, |a, p| a.max(*p));
    let size = (high - low).max_element().max(1e-12);
    let rule = if even { FillRule::EvenOdd } else { FillRule::NonZero };
    let shapes = all.simplify_shape(rule);
    let mut out = Vec::new();
    for shape in shapes {
        let mut own: Vec<Vec<DVec2>> = Vec::new();
        for (k, ring) in shape.iter().enumerate() {
            let a = area(ring);
            // Crumbs where two lines nearly meet.
            if a.abs() < size * size * 1e-6 {
                if k == 0 {
                    break;
                }
                continue;
            }
            let mut ring = tidy(ring, size * 1e-5);
            if (a > 0.0) != (k == 0) {
                ring.reverse();
            }
            if ring.len() > 2 {
                own.push(ring);
            }
        }
        let Some(first) = own.first() else { continue };
        let at = first.iter().fold(DVec2::INFINITY, |a, p| a.min(*p));
        // Each begins at the same kind of place, so that the same letter gives the same numbers again.
        let rings = own.iter().map(|r| r.iter().map(|p| (*p - at).as_vec2()).collect()).collect();
        out.push(Sheet { name: name.to_owned(), at: at.as_vec2(), rings });
    }
    out
}

impl Sheet {
    pub fn bounds(&self) -> [Vec2; 2] {
        let all = || self.rings.iter().flatten();
        [all().fold(Vec2::INFINITY, |a, p| a.min(*p)), all().fold(Vec2::NEG_INFINITY, |a, p| a.max(*p))]
    }

    pub(crate) fn area(&self) -> f32 {
        let own = |r: &Vec<Vec2>| (0..r.len()).map(|i| r[i].perp_dot(r[(i + 1) % r.len()])).sum::<f32>() / 2.0;
        self.rings.iter().map(own).sum()
    }

    /// Whether its box touches that of another.
    pub(crate) fn meets(&self, other: &Self) -> bool {
        let ([a, b], [c, d]) = (self.bounds(), other.bounds());
        let (a, b, c, d) = (a + self.at, b + self.at, c + other.at, d + other.at);
        a.x < d.x && c.x < b.x && a.y < d.y && c.y < b.y
    }

    pub(crate) fn placed(&self) -> Vec<Vec<DVec2>> {
        self.rings.iter().map(|r| r.iter().map(|p| (*p + self.at).as_dvec2()).collect()).collect()
    }

    /// Triangles over the flat of it.
    pub fn triangles(&self) -> (Vec<Vec2>, Vec<[u32; 3]>) {
        fill(&self.rings)
    }
}

fn size(points: &[Vec2]) -> f32 {
    points.iter().fold(0.0, |s, p| s.max(p.abs().max_element()))
}

/// Triangles between a ring and its holes, counterclockwise.
pub(crate) fn fill(rings: &[Vec<Vec2>]) -> (Vec<Vec2>, Vec<[u32; 3]>) {
    let points: Vec<Vec2> = rings.iter().flatten().copied().collect();
    let mut holes: Vec<u32> = Vec::new();
    let mut from = 0;
    for ring in rings.iter().take(rings.len().saturating_sub(1)) {
        from += ring.len() as u32;
        holes.push(from);
    }
    // Three points on a line leave a crack where the triangle between them would be. Here none are: each lies a hair off.
    let hair = f64::from(size(&points)) * 2e-7;
    let flat: Vec<DVec2> = points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            p.as_dvec2() + DVec2::from_angle(i as f64 * 2.399_963) * hair * (0.5 + (i as f64 * 0.618_034).fract())
        })
        .collect();
    let mut out: Vec<u32> = Vec::new();
    earcut::Earcut::<f64>::new().earcut(flat.iter().map(|p| p.to_array()), &holes, &mut out);
    let turned = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| flat[i as usize]);
        if (b - a).perp_dot(c - a) < 0.0 { [t[0], t[2], t[1]] } else { *t }
    };
    let mut triangles: Vec<[u32; 3]> = out.as_chunks::<3>().0.iter().map(turned).collect();
    no_slivers(&points, &mut triangles);
    (points, triangles)
}

/// A triangle whose three points lie on a line gives its long side to the one beside it.
fn no_slivers(points: &[Vec2], triangles: &mut [[u32; 3]]) {
    let at = |i: u32| points[i as usize].as_dvec2();
    let high = |t: &[u32; 3]| {
        let [a, b, c] = t.map(at);
        let long = a.distance(b).max(b.distance(c)).max(c.distance(a)).max(1e-300);
        (b - a).perp_dot(c - a) / long
    };
    let least = f64::from(size(points)) * 1e-6;
    for _ in 0..points.len() {
        let thin: Vec<usize> = (0..triangles.len()).filter(|t| high(&triangles[*t]) < least).collect();
        let mut any = false;
        for t in thin {
            let own = triangles[t];
            if high(&own) >= least {
                continue;
            }
            let long = |k: &usize| at(own[*k]).distance(at(own[(*k + 1) % 3]));
            let Some(k) = (0..3).max_by(|a, b| long(a).total_cmp(&long(b))) else { continue };
            let (a, b, c) = (own[k], own[(k + 1) % 3], own[(k + 2) % 3]);
            let beside = (0..triangles.len()).find_map(|o| {
                (0..3).find(|j| triangles[o][*j] == b && triangles[o][(*j + 1) % 3] == a).map(|j| (o, j))
            });
            let Some((o, j)) = beside else { continue };
            let d = triangles[o][(j + 2) % 3];
            // From a b c and b a d to a d c and d b c.
            let new = [[a, d, c], [d, b, c]];
            if high(&new[0]).min(high(&new[1])) > high(&own).min(high(&triangles[o])) {
                (triangles[t], triangles[o]) = (new[0], new[1]);
                any = true;
            }
        }
        if !any {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(low: f64, high: f64) -> Vec<DVec2> {
        vec![DVec2::new(low, low), DVec2::new(high, low), DVec2::new(high, high), DVec2::new(low, high)]
    }

    #[test]
    fn what_lies_over_each_other_becomes_one_and_a_hole_stays() {
        let two = sheets("x", &[square(0.0, 2.0), square(1.0, 3.0)], false);
        assert_eq!((two.len(), two[0].rings.len(), two[0].rings[0].len()), (1, 1, 8));
        let mut hole = square(1.0, 2.0);
        hole.reverse();
        let ring = sheets("o", &[square(0.0, 3.0), hole], false);
        assert_eq!((ring.len(), ring[0].rings.len()), (1, 2));
        let area: f32 = ring[0].triangles().1.len() as f32;
        assert_eq!(area, 8.0);
        assert_eq!(sheets("o", &[square(0.0, 3.0), square(1.0, 2.0)], true)[0].rings.len(), 2);
    }
}
