//! The outline moved inwards by the same distance everywhere, and which place on it belongs to which on the outline.

use crate::ring::{CORNER, tidy};
use glam::DVec2;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};

/// A closed line that can be walked along.
#[derive(Clone, Debug, Default)]
pub(crate) struct Line {
    pub points: Vec<DVec2>,
    /// How far along each point lies.
    pub far: Vec<f64>,
    pub long: f64,
}

impl Line {
    pub fn new(points: Vec<DVec2>) -> Self {
        let mut far = Vec::with_capacity(points.len());
        let mut long = 0.0;
        for (i, p) in points.iter().enumerate() {
            far.push(long);
            long += p.distance(points[(i + 1) % points.len()]);
        }
        Self { points, far, long }
    }

    pub fn at(&self, far: f64) -> DVec2 {
        let far = far.rem_euclid(self.long.max(1e-300));
        let i = self.far.partition_point(|f| *f <= far).saturating_sub(1);
        let (a, b) = (self.points[i], self.points[(i + 1) % self.points.len()]);
        a + (b - a).normalize_or_zero() * (far - self.far[i])
    }

    /// How far along the nearest place is, and how far away.
    pub fn nearest(&self, p: DVec2) -> (f64, f64) {
        let mut best = (0.0, f64::INFINITY);
        for (i, &a) in self.points.iter().enumerate() {
            let way = self.points[(i + 1) % self.points.len()] - a;
            let t = ((p - a).dot(way) / way.length_squared().max(1e-300)).clamp(0.0, 1.0);
            let d = (a + way * t).distance_squared(p);
            if d < best.1 {
                best = (self.far[i] + way.length() * t, d);
            }
        }
        (best.0, best.1.sqrt())
    }

    fn ways(&self, i: usize) -> (DVec2, DVec2) {
        let n = self.points.len();
        let p = self.points[i];
        ((p - self.points[(i + n - 1) % n]).normalize_or_zero(), (self.points[(i + 1) % n] - p).normalize_or_zero())
    }

    /// How much it turns in a point, to the left, in radians.
    pub fn turn(&self, i: usize) -> f64 {
        let (a, b) = self.ways(i);
        a.perp_dot(b).atan2(a.dot(b))
    }

    /// With what lies this near on both sides.
    fn turn_near(&self, i: usize, near: f64) -> f64 {
        let n = self.points.len();
        let mut turn = self.turn(i);
        for step in [1, n - 1] {
            let mut j = (i + step) % n;
            let mut gone = self.points[i].distance(self.points[j]);
            while gone < near && j != i {
                turn += self.turn(j);
                let next = (j + step) % n;
                gone += self.points[j].distance(self.points[next]);
                j = next;
            }
        }
        turn
    }

    pub fn is_corner(&self, i: usize) -> bool {
        self.turn(i).abs() > CORNER.to_radians()
    }

    /// Inwards, as long as it takes for both sides to move by one.
    fn inwards(&self, i: usize) -> DVec2 {
        let (a, b) = self.ways(i);
        let mid = (a.perp() + b.perp()).normalize_or_zero();
        mid / mid.dot(b.perp()).max(0.12)
    }
}

/// The outline moved in, and where each of its corners went: how far along the outline, and how far along here.
#[derive(Clone, Debug, Default)]
pub(crate) struct Inset {
    pub line: Line,
    pub marks: Vec<(f64, f64)>,
}

/// What turns inwards more than this goes around in a curve: two sides that nearly touch would only meet far away.
const NOTCH: f64 = -1.75;

impl Inset {
    fn new(line: &Line, own: Line, wide: f64) -> Self {
        let corners: Vec<usize> = (0..line.points.len()).filter(|i| line.is_corner(*i)).collect();
        let mut points = own.points;
        for &i in &corners {
            let (c, turn) = (line.points[i], line.turn_near(i, wide * 0.6));
            if line.turn(i) >= 0.0 || turn < NOTCH || points.len() < 4 {
                continue;
            }
            // Around a corner that points inwards lies a piece of a circle: a corner is there instead.
            let to = c + line.inwards(i) * wide;
            let is_on = |p: &DVec2| (p.distance(c) - wide).abs() < wide * 0.02 && p.distance(to) < wide * 1.05;
            let n = points.len();
            let near = |k: &usize| points[*k].distance_squared(to);
            let Some(mid) = (0..n).filter(|k| is_on(&points[*k])).min_by(|a, b| near(a).total_cmp(&near(b))) else {
                continue;
            };
            let (mut before, mut after) = (0, 0);
            while before + 3 < n && is_on(&points[(mid + n - before - 1) % n]) {
                before += 1;
            }
            while before + after + 3 < n && is_on(&points[(mid + after + 1) % n]) {
                after += 1;
            }
            let first = (mid + n - before) % n;
            points.rotate_left(first);
            points.splice(..=before + after, [to]);
        }
        let own = Line::new(points);
        let mark = |i: &usize| {
            let way = line.inwards(*i);
            let way = if line.turn_near(*i, wide * 0.6) < NOTCH { way.normalize_or_zero() } else { way };
            (line.far[*i], own.nearest(line.points[*i] + way * wide).0)
        };
        Self { marks: corners.iter().map(mark).collect(), line: own }
    }

    /// The outline itself.
    pub fn none(line: &Line) -> Self {
        let marks = (0..line.points.len()).filter(|i| line.is_corner(*i)).map(|i| (line.far[i], line.far[i]));
        Self { marks: marks.collect(), line: line.clone() }
    }
}

/// None: something would be cut in two, or go away.
pub(crate) fn inset(lines: &[Line], wide: f64) -> Option<Vec<Inset>> {
    let shape: Vec<Vec<[f64; 2]>> = lines.iter().map(|l| l.points.iter().map(|p| p.to_array()).collect()).collect();
    let style = OutlineStyle::new(-wide).line_join(LineJoin::Round(0.12));
    let mut shapes = shape.outline(&style);
    let small = lines.first().map_or(0.0, |l| l.long) * 2e-5;
    if shapes.len() != 1 {
        return None;
    }
    let made: Vec<Line> =
        shapes.pop()?.into_iter().map(|r| tidy(&r, small)).filter(|r| r.len() > 2).map(Line::new).collect();
    if made.len() != lines.len() {
        return None;
    }
    let mut free: Vec<Option<Line>> = made.into_iter().map(Some).collect();
    let mut out = Vec::with_capacity(lines.len());
    let area = |l: &Line| (0..l.points.len()).map(|i| l.points[i].perp_dot(l.points[(i + 1) % l.points.len()])).sum();
    for line in lines {
        let p = line.points[line.points.len() / 2];
        let far = |l: &Option<Line>| l.as_ref().map_or(f64::INFINITY, |l| l.nearest(p).1);
        let k = (0..free.len()).min_by(|a, b| far(&free[*a]).total_cmp(&far(&free[*b])))?;
        let mut own = free[k].take()?;
        // The same way around.
        let (a, b): (f64, f64) = (area(line), area(&own));
        if a * b < 0.0 {
            own.points.reverse();
            own = Line::new(own.points);
        }
        out.push(Inset::new(line, own, wide));
    }
    Some(out)
}

/// Whether every place on the outline still has its own place on the inset one.
fn fits(lines: &[Line], wide: f64) -> bool {
    let Some(made) = inset(lines, wide) else { return false };
    lines.iter().zip(&made).all(|(line, own)| {
        let n = line.points.len();
        let turns: Vec<f64> = (0..n).map(|i| line.turn(i)).collect();
        (0..n).all(|i| {
            let far = own.line.nearest(line.points[i]).1;
            if far <= wide * 1.25 {
                return true;
            }
            // At a tip it is farther, the more it turns.
            [1.2, 2.5, 5.0].iter().any(|k| {
                let reach = k * wide;
                let mut turn = turns[i];
                for step in [1, n - 1] {
                    let (mut j, mut gone) = (i, 0.0);
                    loop {
                        let next = (j + step) % n;
                        gone += line.points[j].distance(line.points[next]);
                        if gone > reach || next == i {
                            break;
                        }
                        turn += turns[next];
                        j = next;
                    }
                }
                turn > 0.0
                    && turn < 2.88
                    && reach <= wide * (1.3 * (turn / 2.0).tan() + 0.3).max(1.2)
                    && far <= wide * 1.3 / (turn / 2.0).cos()
            })
        })
    })
}

/// How far inwards the whole outline can go.
pub(crate) fn room(lines: &[Line]) -> f64 {
    let Some(outer) = lines.first() else { return 0.0 };
    let low = outer.points.iter().fold(DVec2::INFINITY, |a, p| a.min(*p));
    let high = outer.points.iter().fold(DVec2::NEG_INFINITY, |a, p| a.max(*p));
    let (mut good, mut bad) = (0.0, (high - low).min_element() / 2.0);
    for _ in 0..9 {
        let mid = (good + bad) / 2.0;
        if fits(lines, mid) { good = mid } else { bad = mid }
    }
    // Something must be left between the two sides.
    good * 0.6
}

/// Where the places on one line go on another beside it. `pins`: how far along each corner lies on both. `even`: with
/// room between them, for quads. Straight across, but near a corner the room is shared.
pub(crate) fn follow(line: &Line, own: &Line, pins: &[(f64, f64)], places: &[f64], even: bool) -> Vec<DVec2> {
    let n = places.len();
    if n < 3 || own.points.len() < 3 {
        return places.iter().map(|p| line.at(*p)).collect();
    }
    let near = line.long * 1e-6;
    let mut pinned = vec![false; n];
    let mut to: Vec<f64> = Vec::with_capacity(n);
    for (k, place) in places.iter().enumerate() {
        let pin = pins.iter().find(|p| (p.0 - place).abs() < near);
        pinned[k] = pin.is_some();
        to.push(pin.map_or_else(|| own.nearest(line.at(*place)).0, |p| p.1));
    }
    // One long way, never back.
    let long = own.long;
    for k in 1..n {
        let by = (to[k] - to[k - 1]).rem_euclid(long);
        to[k] = to[k - 1] + if by > long * 0.75 { by - long } else { by };
    }
    let gaps: Vec<f64> = (0..n).map(|k| (places[(k + 1) % n] - places[k]).rem_euclid(line.long)).collect();
    let next = |x: &[f64], k: usize| if k + 1 < n { x[k + 1] } else { x[0] + long };
    if !even {
        // What went back goes to the middle of the two.
        for k in 1..n {
            to[k] = to[k].max(to[k - 1]).min(to[0] + long);
        }
        return to.iter().map(|x| own.at(*x)).collect();
    }
    // What each gap should be: its part of the way between two corners.
    let pins: Vec<usize> = (0..n).filter(|k| pinned[*k]).collect();
    let mut wish = vec![0.0; n];
    let mut spread = to.clone();
    if pins.is_empty() {
        let whole: f64 = gaps.iter().sum::<f64>().max(1e-300);
        wish.iter_mut().zip(&gaps).for_each(|(w, g)| *w = g * long / whole);
        let turn = (0..n).map(|k| to[k] - to[0] - wish[..k].iter().sum::<f64>()).sum::<f64>() / n as f64;
        for k in 0..n {
            spread[k] = to[0] + turn + wish[..k].iter().sum::<f64>();
        }
    }
    for (i, &from) in pins.iter().enumerate() {
        let until = pins[(i + 1) % pins.len()];
        let count = if until > from { until - from } else { until + n - from };
        let around = |k: usize| (from + k) % n;
        let whole: f64 = (0..count).map(|k| gaps[around(k)]).sum::<f64>().max(1e-300);
        let way = if until > from { to[until] - to[from] } else { to[until] + long - to[from] };
        let mut gone = 0.0;
        for k in 0..count {
            let j = around(k);
            wish[j] = gaps[j] / whole * way;
            spread[j] = to[from] + gone - if j < from { long } else { 0.0 };
            gone += wish[j];
        }
    }
    // As straight across as it goes; less so where two places come too near each other.
    let mut hold = vec![0.7; n];
    let mut x = spread.clone();
    for _ in 0..80 {
        for _ in 0..80 {
            for k in (0..n).filter(|k| !pinned[*k]) {
                let before = if k > 0 { x[k - 1] } else { x[n - 1] - long };
                // Short gaps give in less than long ones.
                let (a, b) = (wish[(k + n - 1) % n].max(1e-12), wish[k].max(1e-12));
                let (own, held) = ((before + a) / a + (next(&x, k) - b) / b, hold[k] * 2.0 / (a + b));
                x[k] = (own + to[k] * held) / (1.0 / a + 1.0 / b + held);
            }
        }
        let near: Vec<usize> = (0..n).filter(|k| next(&x, *k) - x[*k] < wish[*k] * 0.4).collect();
        if near.is_empty() {
            return x.iter().map(|x| own.at(*x)).collect();
        }
        for k in near {
            for j in [k + n - 1, k, k + 1, k + 2] {
                hold[j % n] *= 0.5;
            }
        }
    }
    spread.iter().map(|x| own.at(*x)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(points: &[(f64, f64)]) -> Line {
        Line::new(points.iter().map(|p| DVec2::new(p.0, p.1)).collect())
    }

    #[test]
    fn a_square_goes_in_by_the_same_everywhere() {
        let square = line(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
        let own = inset(std::slice::from_ref(&square), 0.1).unwrap();
        let places = [0.0, 0.5, 1.0, 1.25, 2.0, 3.0, 3.5];
        let to = follow(&square, &own[0].line, &own[0].marks, &places, true);
        let want = [(0.1, 0.1), (0.5, 0.1), (0.9, 0.1), (0.9, 0.3), (0.9, 0.9), (0.1, 0.9), (0.1, 0.5)];
        for (a, b) in to.iter().zip(want) {
            assert!(a.distance(DVec2::new(b.0, b.1)) < 2e-2, "{a} {b:?}");
        }
        let most = room(std::slice::from_ref(&square)) / 0.6;
        assert!((0.45..=0.5).contains(&most), "{most}");
    }

    #[test]
    fn a_thin_arm_decides_how_far_it_goes() {
        let arm =
            line(&[(0.0, 0.0), (1.0, 0.0), (1.0, 0.45), (2.0, 0.45), (2.0, 0.55), (1.0, 0.55), (1.0, 1.0), (0.0, 1.0)]);
        let most = room(std::slice::from_ref(&arm)) / 0.6;
        assert!((0.04..=0.05).contains(&most), "{most}");
    }
}
