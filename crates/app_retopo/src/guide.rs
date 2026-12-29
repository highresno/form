//! Lines he draws on the model become edges of quads.

use crate::field::Pull;
use crate::surf::Surf;
use app_mesh::{Bvh, NONE};
use glam::{DVec3, Vec3};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// The nearest place on a line, how far it is, and the way the line goes there.
pub fn nearest_on(line: &[DVec3], p: DVec3) -> (DVec3, f64, DVec3) {
    let mut best = (line[0], line[0].distance(p), DVec3::ZERO);
    for pair in line.windows(2) {
        let d = pair[1] - pair[0];
        let t = ((p - pair[0]).dot(d) / d.length_squared().max(1e-300)).clamp(0.0, 1.0);
        let q = pair[0] + d * t;
        if q.distance(p) < best.1 {
            best = (q, q.distance(p), d.normalize_or_zero());
        }
    }
    best
}

/// Puts a chain of edges right on the line and holds it there. `quad` is how long a quad is.
pub fn press_in(s: &mut Surf, line: &[Vec3], quad: f64, ground: &Bvh) {
    let mut line: Vec<DVec3> = line.iter().map(|p| p.as_dvec3()).collect();
    line.dedup_by(|a, b| a.distance(*b) < quad * 1e-3);
    if line.len() < 2 {
        return;
    }
    let is_round = line.len() > 3 && line[0].distance(line[line.len() - 1]) < quad * 0.7;
    if is_round {
        line.push(line[0]);
    }
    let long: f64 = line.windows(2).map(|p| p[0].distance(p[1])).sum();
    let at = |far: f64| {
        let mut left = far;
        for p in line.windows(2) {
            let d = p[0].distance(p[1]);
            if left <= d {
                return p[0].lerp(p[1], left / d.max(1e-300));
            }
            left -= d;
        }
        line[line.len() - 1]
    };
    // From stop to stop, so that it cannot take a short cut.
    let stops = (long / (quad * 1.5)).ceil().max(if is_round { 4.0 } else { 1.0 }) as usize;
    let nearest = |p: DVec3| {
        (0..s.p.len() as u32)
            .filter(|&v| s.out[v as usize] != NONE)
            .min_by(|a, b| s.at(*a).distance_squared(p).total_cmp(&s.at(*b).distance_squared(p)))
    };
    let mut on: Vec<u32> = Vec::new();
    for i in 0..=stops {
        if is_round && i == stops {
            on.push(on[0]);
        } else if let Some(v) = nearest(at(long * i as f64 / stops as f64)) {
            on.push(v);
        }
    }
    on.dedup();
    let mut chain: Vec<u32> = Vec::new();
    for pair in on.windows(2) {
        let Some(way) = walk(s, &line, pair[0], pair[1], quad) else { return };
        chain.extend(way.iter().skip(usize::from(!chain.is_empty())));
    }
    for &v in &chain {
        if s.sharp_ends(v).is_empty() {
            let (p, far, _) = nearest_on(&line, s.at(v));
            if far < quad {
                s.p[v as usize] = crate::tidy::on(ground, p);
            }
        }
    }
    for pair in chain.windows(2) {
        if let Some(h) = s.fan(pair[0]).into_iter().find(|&h| s.to(h) == pair[1]) {
            s.mark_sharp(h);
        } else if let Some(h) = s.fan(pair[1]).into_iter().find(|&h| s.to(h) == pair[0]) {
            s.mark_sharp(h);
        }
    }
}

/// Along edges from one point to another, as near the line as it goes.
fn walk(s: &Surf, line: &[DVec3], from: u32, to: u32, quad: f64) -> Option<Vec<u32>> {
    let mut best = std::collections::HashMap::from([(from, (0.0, from))]);
    let mut open = BinaryHeap::from([(Reverse(0u64), from)]);
    while let Some((Reverse(_), v)) = open.pop() {
        if v == to {
            let mut way = vec![to];
            while way[way.len() - 1] != from {
                way.push(best[&way[way.len() - 1]].1);
            }
            way.reverse();
            return Some(way);
        }
        let so_far = best[&v].0;
        for o in s.ring(v) {
            let away = nearest_on(line, s.at(o)).1;
            if away > quad * 4.0 {
                continue;
            }
            let cost = so_far + s.at(v).distance(s.at(o)) * (1.0 + 40.0 * (away / quad).powi(2));
            if best.get(&o).is_none_or(|b| cost < b.0) {
                best.insert(o, (cost, v));
                open.push((Reverse((cost / quad * 1e9) as u64), o));
            }
        }
    }
    None
}

/// The quads beside a line run along it.
pub fn pulls(s: &Surf, line: &[Vec3], reach: f64, strength: f64, out: &mut Vec<Pull>) {
    let line: Vec<DVec3> = line.iter().map(|p| p.as_dvec3()).collect();
    if line.len() < 2 {
        return;
    }
    let mut low = DVec3::INFINITY;
    let mut high = DVec3::NEG_INFINITY;
    for p in &line {
        (low, high) = (low.min(*p - reach), high.max(*p + reach));
    }
    for f in 0..s.f.len() {
        let mid = s.f[f].map(|v| s.at(v)).iter().sum::<DVec3>() / 3.0;
        if mid.cmplt(low).any() || mid.cmpgt(high).any() {
            continue;
        }
        let (_, far, along) = nearest_on(&line, mid);
        if far < reach && along != DVec3::ZERO {
            out.push(Pull { face: f as u32, along, strength: strength * (1.0 - far / reach) });
        }
    }
}
