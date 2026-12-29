//! Takes the quads out of the map: every point goes to the nearest crossing of the grid, and what is left between the
//! crossings are halves of quads.

use crate::map::{Map, Step};
use crate::surf::{Surf, prev};
use app_mesh::NONE;
use glam::{DVec2, DVec3, IVec2};
use std::collections::HashMap;

/// How a point of the result is bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hold {
    Free,
    Edge,
    Corner,
}

#[derive(Default)]
pub struct Pulled {
    pub points: Vec<DVec3>,
    pub hold: Vec<Hold>,
    pub faces: Vec<[u32; 4]>,
}

/// Splits until no edge goes over more than one line of the grid.
fn refine(s: &mut Surf, map: &mut Map) {
    for _ in 0..12 {
        let mut count = 0;
        for h in 0..s.twin.len() as u32 {
            let g = s.twin[h as usize];
            if g != NONE && g < h {
                continue;
            }
            let long = |a: DVec2, b: DVec2| (a - b).abs().max_element();
            let (a, b) = (map.at[h as usize], map.at[crate::surf::next(h) as usize]);
            if long(a, b) <= 0.9 {
                continue;
            }
            count += 1;
            let mut half = |h: u32| {
                let (n, p) = (crate::surf::next(h) as usize, prev(h) as usize);
                let (a, b, c) = (map.at[h as usize], map.at[n], map.at[p]);
                let m = (a + b) / 2.0;
                // The new triangle is m b c, the old one a m c.
                map.at.extend([m, b, c]);
                map.step.extend([map.step[h as usize], map.step[n], Step::default()]);
                map.at[n] = m;
                map.step[n] = Step::default();
            };
            half(h);
            if g != NONE {
                half(g);
            }
            s.split(h, 0.5);
            map.odd.push(false);
        }
        if count == 0 {
            break;
        }
    }
}

struct Same(Vec<u32>);

impl Same {
    fn find(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            self.0[i as usize] = self.0[self.0[i as usize] as usize];
            i = self.0[i as usize];
        }
        i
    }
}

pub fn pull(mut s: Surf, mut map: Map) -> Pulled {
    refine(&mut s, &mut map);
    // The crossing each point goes to, in the coordinates of each corner.
    let mut to = vec![IVec2::ZERO; s.twin.len()];
    for v in 0..s.p.len() as u32 {
        let fan = s.fan(v);
        let Some(&first) = fan.first() else { continue };
        let mut now = map.at[first as usize].round().as_ivec2();
        to[first as usize] = now;
        for pair in fan.windows(2) {
            now = map.step[prev(pair[0]) as usize].put(now);
            to[pair[1] as usize] = now;
        }
    }
    let mut same = Same((0..s.p.len() as u32).collect());
    for f in 0..s.f.len() {
        for i in 0..3 {
            let j = (i + 1) % 3;
            if to[f * 3 + i] == to[f * 3 + j] {
                let (a, b) = (same.find(s.f[f][i]), same.find(s.f[f][j]));
                same.0[a.max(b) as usize] = a.min(b);
            }
        }
    }
    let mut number = HashMap::new();
    let mut out = Pulled::default();
    let mut near: Vec<f64> = Vec::new();
    let group: Vec<u32> = (0..s.p.len() as u32)
        .map(|v| {
            let r = same.find(v);
            *number.entry(r).or_insert_with(|| {
                out.points.push(DVec3::ZERO);
                out.hold.push(Hold::Free);
                near.push(f64::INFINITY);
                out.points.len() as u32 - 1
            })
        })
        .collect();
    // Where the crossing is: at the nearest point, or better inside a triangle, or better on a sharp edge.
    let rank = |v: u32, ends: usize| {
        if s.corner[v as usize] {
            Hold::Corner
        } else if ends > 0 {
            Hold::Edge
        } else {
            Hold::Free
        }
    };
    let mut ends = vec![0usize; s.p.len()];
    for h in 0..s.twin.len() as u32 {
        if s.sharp[h as usize] {
            ends[s.from(h) as usize] += 1;
            ends[s.to(h) as usize] += 1;
        }
    }
    let mut offer = |g: u32, hold: Hold, away: f64, p: DVec3| {
        let g = g as usize;
        if hold > out.hold[g] || (hold == out.hold[g] && away < near[g]) {
            (out.hold[g], near[g], out.points[g]) = (hold, away, p);
        }
    };
    for h in 0..s.twin.len() as u32 {
        let v = s.from(h);
        offer(
            group[v as usize],
            rank(v, ends[v as usize]),
            map.at[h as usize].distance(to[h as usize].as_dvec2()),
            s.at(v),
        );
        if s.sharp[h as usize] {
            let n = crate::surf::next(h);
            let (a, b) = (map.at[h as usize], map.at[n as usize]);
            for (own, target) in [(v, to[h as usize]), (s.to(h), to[n as usize])] {
                let d = b - a;
                let t = ((target.as_dvec2() - a).dot(d) / d.length_squared().max(1e-30)).clamp(0.0, 1.0);
                let away = (a + d * t).distance(target.as_dvec2());
                offer(group[own as usize], Hold::Edge, away, s.at(v).lerp(s.at(s.to(h)), t));
            }
        }
    }
    for f in 0..s.f.len() {
        let c = [0, 1, 2].map(|i| map.at[f * 3 + i]);
        let whole = (c[1] - c[0]).perp_dot(c[2] - c[0]);
        if whole.abs() < 1e-12 {
            continue;
        }
        for i in 0..3 {
            let t = to[f * 3 + i].as_dvec2();
            let w = [0, 1, 2].map(|k| (c[(k + 2) % 3] - c[(k + 1) % 3]).perp_dot(t - c[(k + 1) % 3]) / whole);
            if w.iter().all(|w| *w >= -1e-9) {
                let p = (0..3).map(|k| s.at(s.f[f][k]) * w[k]).sum();
                offer(group[s.f[f][i] as usize], Hold::Free, 0.0, p);
            }
        }
    }
    // Halves of quads. Two that lie on each other face to face are a fold and go away.
    let mut halves: HashMap<[u32; 3], (i32, u32)> = HashMap::new();
    for f in 0..s.f.len() {
        let t = [0, 1, 2].map(|i| to[f * 3 + i]);
        let g = s.f[f].map(|v| group[v as usize]);
        if (t[1] - t[0]).perp_dot(t[2] - t[0]) == 0 || g[0] == g[1] || g[1] == g[2] || g[2] == g[0] {
            continue;
        }
        let square = |i: usize| (t[(i + 1) % 3] - t[i]).dot(t[(i + 2) % 3] - t[i]) == 0;
        let right = g[(0..3).find(|&i| square(i)).unwrap_or(0)];
        let mut key = g;
        key.sort_unstable();
        let up = (0..3).filter(|&i| g[i] < g[(i + 1) % 3]).count();
        halves.entry(key).or_insert((0, right)).0 += if up == 2 { 1 } else { -1 };
    }
    // The corner with the right angle first, then around.
    let mut keys: Vec<[u32; 3]> = halves
        .into_iter()
        .filter(|(_, (n, _))| *n != 0)
        .map(|(key, (n, right))| {
            let i = key.iter().position(|&k| k == right).unwrap_or(0);
            let [r, a, b] = [key[i], key[(i + 1) % 3], key[(i + 2) % 3]];
            if n > 0 { [r, a, b] } else { [r, b, a] }
        })
        .collect();
    keys.sort_unstable();
    let mut waiting: HashMap<(u32, u32), [u32; 3]> = HashMap::new();
    let mut lonely: Vec<[u32; 3]> = Vec::new();
    for [r, a, b] in keys {
        // Its long side goes a to b; the other half has it b to a.
        if let Some([q, _, _]) = waiting.remove(&(b, a)) {
            out.faces.push([r, a, q, b]);
        } else if let Some(old) = waiting.insert((a, b), [r, a, b]) {
            lonely.push(old);
        }
    }
    lonely.extend(waiting.into_values());
    lonely.sort_unstable();
    out.faces.extend(lonely.into_iter().map(|[a, b, c]| [a, b, c, NONE]));
    out
}
