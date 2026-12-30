//! Sharp tips, cut straight for as long as the quads are laid: a corner that is nearly a needle has no room for a
//! quad, and the whole arm behind it would go. The end of the arm is laid as if it were square, and then drawn out.

use crate::inset::Line;
use glam::DVec2;

/// Sharper than this, in degrees.
const SHARP: f64 = 66.0;

/// The line that is laid, and which place on it belongs to which on the real one.
pub(crate) struct Blunt {
    pub line: Line,
    /// How far along both, in order.
    steps: Vec<(f64, f64)>,
    long: f64,
    pub is_cut: bool,
}

/// How far it goes straight on from a corner, and whether it ends at a corner that is not sharp.
fn straight(line: &Line, i: usize, step: usize) -> (usize, f64, bool) {
    let n = line.points.len();
    let (mut j, mut turned) = ((i + step) % n, 0.0);
    let mut long = line.points[i].distance(line.points[j]);
    loop {
        let turn = line.turn(j);
        turned += turn;
        if j == i || line.is_corner(j) || turned.abs() > 0.2 {
            return (j, long, (0.6..1.9).contains(&turn));
        }
        let next = (j + step) % n;
        long += line.points[j].distance(line.points[next]);
        j = next;
    }
}

/// Goes this far along from a point.
fn along(line: &Line, i: usize, way: f64) -> f64 {
    (line.far[i] + way).rem_euclid(line.long)
}

impl Blunt {
    pub fn new(line: &Line) -> Self {
        let n = line.points.len();
        if (0..n).all(|i| line.turn(i) < std::f64::consts::PI - SHARP.to_radians()) {
            return Self::none(line);
        }
        // From where to where it is cut, and the tip.
        let mut cuts: Vec<(f64, f64, f64)> = Vec::new();
        for i in 0..n {
            let inside = std::f64::consts::PI - line.turn(i);
            if inside > SHARP.to_radians() {
                continue;
            }
            let (after, before) = (straight(line, i, 1), straight(line, i, n - 1));
            let is_after_short = after.1 <= before.1;
            let (short, long) = if is_after_short { (after, before) } else { (before, after) };
            // The whole end of an arm, or a part of a side.
            let whole = short.2 && short.1 * inside.cos() < long.1 * 0.8;
            let on_short = if whole { short.1 } else { (short.1 * 0.4).min(long.1 * 0.4) };
            let on_long = on_short * inside.cos();
            let sign = if is_after_short { 1.0 } else { -1.0 };
            let (a, b) = (along(line, i, on_short * sign), along(line, i, -on_long * sign));
            // `true`: the corner of the quads that becomes the tip lies on the long side.
            cuts.push(if is_after_short { (b, a, b) } else { (a, b, b) });
        }
        let mut points = Vec::new();
        // Where each point lies on the real line, and on which side of it the long side is, if it goes out to a tip.
        let mut marks: Vec<(usize, f64, f64, f64)> = Vec::new();
        let is_within = |far: f64, cut: &(f64, f64, f64)| {
            let long = (cut.1 - cut.0).rem_euclid(line.long);
            let at = (far - cut.0).rem_euclid(line.long);
            let near = line.long * 1e-7;
            at < long + near || at > line.long - near
        };
        // Everything in the order it lies along the line.
        let mut all: Vec<(f64, DVec2, f64, f64)> = (0..n)
            .filter(|i| !cuts.iter().any(|c| is_within(line.far[*i], c)))
            .map(|i| (line.far[i], line.points[i], line.far[i], 0.0))
            .collect();
        for cut in &cuts {
            for end in [cut.0, cut.1] {
                // The one on the long side goes out to the tip.
                let is_long = end == cut.2;
                let side = if !is_long {
                    0.0
                } else if end == cut.0 {
                    -1.0
                } else {
                    1.0
                };
                all.push((end, line.at(end), if is_long { tip(line, cut) } else { end }, side));
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (from, p, to, side) in all {
            marks.push((points.len(), from, to, side));
            points.push(p);
        }
        let own = Line::new(points);
        let bit = line.long * 1e-3;
        let mut steps = Vec::new();
        for (i, from, to, side) in marks {
            let far = own.far[i];
            let beside = ((far + side * bit).rem_euclid(own.long), (from + side * bit).rem_euclid(line.long));
            steps.push((far, to));
            if side != 0.0 {
                steps.push(beside);
            }
        }
        steps.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self { is_cut: !cuts.is_empty() && own.points.len() > 2, line: own, steps, long: line.long }
    }

    /// As it is.
    pub fn none(line: &Line) -> Self {
        let steps = line.far.iter().map(|f| (*f, *f)).collect();
        Self { line: line.clone(), steps, long: line.long, is_cut: false }
    }

    /// Where a place on the cut line lies on the real one. Between the corner of the cut and the point before it
    /// nothing is drawn out: only the corner itself goes to the tip.
    pub fn back(&self, far: f64) -> f64 {
        let n = self.steps.len();
        let i = (self.steps.partition_point(|s| s.0 <= far) + n - 1) % n;
        let (a, b) = (self.steps[i], self.steps[(i + 1) % n]);
        let (own, real) = ((b.0 - a.0).rem_euclid(self.line.long), (b.1 - a.1).rem_euclid(self.long));
        let t = if own > 0.0 { ((far - a.0) / own).clamp(0.0, 1.0) } else { 0.0 };
        (a.1 + real * t).rem_euclid(self.long)
    }
}

fn tip(line: &Line, cut: &(f64, f64, f64)) -> f64 {
    // The sharpest point between both ends.
    let long = (cut.1 - cut.0).rem_euclid(line.long);
    (0..line.points.len())
        .filter(|i| (line.far[*i] - cut.0).rem_euclid(line.long) <= long)
        .max_by(|a, b| line.turn(*a).total_cmp(&line.turn(*b)))
        .map_or(cut.2, |i| line.far[i])
}
