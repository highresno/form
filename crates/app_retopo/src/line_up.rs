//! Puts odd points that nearly lie on the same line of the grid exactly on it, so that lines around a model meet
//! themselves instead of going on as a screw thread.

use crate::map::{Laying, Map, turned};
use crate::surf::Surf;
use app_mesh::NONE;
use glam::DVec2;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

/// A sum of unknowns that is to be zero.
pub type Row = Vec<(usize, f64)>;

/// How far along a line to look for the next odd point, in quads.
const FAR: f64 = 90.0;

#[derive(PartialEq)]
struct Near(f64, usize);

impl Eq for Near {}

impl PartialOrd for Near {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Near {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
    }
}

/// A place and a way to go, as seen from one triangle.
#[derive(Clone, Copy)]
struct Eye {
    at: DVec2,
    way: DVec2,
    /// The edge it came in over.
    came: u32,
}

impl Eye {
    /// How far along the line, and how far beside it.
    fn see(&self, p: DVec2) -> DVec2 {
        let r = p - self.at;
        DVec2::new(r.dot(self.way), self.way.perp_dot(r))
    }
}

/// How far beside the line still counts, so far along it.
fn beside(along: f64, wide: f64) -> f64 {
    (along * 0.1 * wide).min(wide)
}

/// One row for every two odd points that should share a line. And how many did not already.
pub fn rows(laying: &Laying, map: &Map, wide: f64) -> (Vec<Row>, usize) {
    let s = laying.s;
    let mut all = Vec::new();
    let mut eyes: Vec<Option<Eye>> = vec![None; s.f.len()];
    let mut used = Vec::new();
    for v in 0..s.p.len() as u32 {
        if !map.odd[v as usize] {
            continue;
        }
        for h in s.fan(v) {
            let (a, b, c) =
                (map.at[h as usize], map.at[crate::surf::next(h) as usize], map.at[crate::surf::prev(h) as usize]);
            for way in [DVec2::X, DVec2::Y, -DVec2::X, -DVec2::Y] {
                // The line leaves through this triangle, or along its first edge.
                if (b - a).perp_dot(way) < -1e-9 || way.perp_dot(c - a) <= 1e-9 || way.dot(b - a + c - a) <= 0.0 {
                    continue;
                }
                let start = Eye { at: a, way, came: NONE };
                if let Some((corner, side)) = follow(s, map, h / 3, start, v, wide, &mut eyes, &mut used) {
                    all.push((side.abs(), row(laying, h, corner, &eyes)));
                }
                for f in used.drain(..) {
                    eyes[f] = None;
                }
            }
        }
    }
    keep(all, &map.x, wide)
}

/// The rows that go together, nearest first. Two that hold alone may ask for the way around a tube to be nothing when
/// taken together: what is left of a row after those before it tells.
fn keep(mut all: Vec<(f64, Row)>, x: &[f64], wide: f64) -> (Vec<Row>, usize) {
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    let mut off = 0;
    let mut solved: HashMap<usize, BTreeMap<usize, f64>> = HashMap::new();
    for (side, row) in all {
        let mut left: BTreeMap<usize, f64> = row.iter().copied().collect();
        while let Some((i, c)) = left.iter().find(|(i, _)| solved.contains_key(i)).map(|(i, c)| (*i, *c)) {
            for (k, v) in &solved[&i] {
                *left.entry(*k).or_insert(0.0) -= c * v;
            }
            left.remove(&i);
            left.retain(|_, v| v.abs() > 1e-9);
        }
        let Some((&pivot, &by)) = left.iter().next() else { continue };
        let value: f64 = left.iter().map(|(i, c)| c * x[*i]).sum();
        if value.abs() > wide + 0.1 {
            continue;
        }
        left.values_mut().for_each(|v| *v /= by);
        solved.insert(pivot, left);
        off += usize::from(side > 0.5);
        out.push(row);
    }
    (out, off)
}

/// The first odd point by the line: its corner, and how far beside the line it is.
#[allow(clippy::too_many_arguments)]
fn follow(
    s: &Surf,
    map: &Map,
    first: u32,
    start: Eye,
    own: u32,
    wide: f64,
    eyes: &mut [Option<Eye>],
    used: &mut Vec<usize>,
) -> Option<(u32, f64)> {
    let mut queue = BinaryHeap::from([Near(0.0, first as usize)]);
    eyes[first as usize] = Some(start);
    used.push(first as usize);
    let mut best: Option<(f64, u32, f64)> = None;
    while let Some(Near(along, f)) = queue.pop() {
        if best.is_some_and(|b| along > b.0) || along > FAR {
            break;
        }
        let Some(eye) = eyes[f] else { continue };
        for h in f as u32 * 3..f as u32 * 3 + 3 {
            let p = eye.see(map.at[h as usize]);
            let v = s.from(h);
            if map.odd[v as usize]
                && v != own
                && p.x > 0.9
                && p.y.abs() <= beside(p.x, wide) + 1e-3
                && best.is_none_or(|b| p.x + p.y.abs() < b.0)
            {
                best = Some((p.x + p.y.abs(), h, p.y));
            }
        }
        for h in f as u32 * 3..f as u32 * 3 + 3 {
            let g = s.twin[h as usize];
            if g == NONE || eyes[g as usize / 3].is_some() {
                continue;
            }
            let (p, q) = (eye.see(map.at[h as usize]), eye.see(map.at[crate::surf::next(h) as usize]));
            let along = p.x.max(q.x);
            let room = beside(along, wide) + 0.05;
            if along <= 0.0 || p.y.min(q.y) > room || p.y.max(q.y) < -room {
                continue;
            }
            let step = map.step[h as usize];
            eyes[g as usize / 3] = Some(Eye { at: step.put_exact(eye.at), way: turned(eye.way, step.turn), came: h });
            used.push(g as usize / 3);
            queue.push(Near(p.x.min(q.x).max(0.0), g as usize / 3));
        }
    }
    best.map(|b| (b.1, b.2))
}

/// The place of the first point, carried over every edge on the way, less the place of the other: beside the line.
fn row(laying: &Laying, first: u32, last: u32, eyes: &[Option<Eye>]) -> Row {
    let mut way = Vec::new();
    let mut f = last as usize / 3;
    while let Some(eye) = eyes[f] {
        if eye.came == NONE {
            break;
        }
        way.push(eye.came);
        f = eye.came as usize / 3;
    }
    let mut now: [Row; 2] = laying.place(first).map(|u| vec![(u, 1.0)]);
    for &h in way.iter().rev() {
        let Some((turn, go)) = laying.over(h) else { continue };
        now = turned_rows(now, turn);
        for (row, more) in now.iter_mut().zip(go) {
            row.extend(more);
        }
    }
    let across = usize::from(eyes[last as usize / 3].is_some_and(|e| e.way.x.abs() > 0.5));
    let mut out = std::mem::take(&mut now[across]);
    out.push((laying.place(last)[across], -1.0));
    out.sort_unstable_by_key(|t| t.0);
    out.dedup_by(|b, a| {
        let is_same = a.0 == b.0;
        if is_same {
            a.1 += b.1;
        }
        is_same
    });
    out.retain(|t| t.1 != 0.0);
    out
}

pub fn turned_rows([x, y]: [Row; 2], turn: u8) -> [Row; 2] {
    let minus = |r: Row| r.into_iter().map(|(i, c)| (i, -c)).collect();
    match turn % 4 {
        0 => [x, y],
        1 => [minus(y), x],
        2 => [minus(x), minus(y)],
        _ => [y, minus(x)],
    }
}
