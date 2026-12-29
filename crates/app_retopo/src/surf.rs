//! A triangle surface that can be changed: edges split, collapsed and flipped. The sharp edges stay where they are.

use app_mesh::NONE;
use glam::DVec3;
use std::collections::HashMap;

/// Edge `3 * f + i` goes from corner `i` of triangle `f` to the next one. `twin` is the same edge in the other triangle.
#[derive(Clone, Default)]
pub struct Surf {
    pub p: Vec<DVec3>,
    pub f: Vec<[u32; 3]>,
    pub twin: Vec<u32>,
    pub sharp: Vec<bool>,
    /// An edge out of each point.
    pub out: Vec<u32>,
    /// Where sharp edges end, meet or turn: these points never move.
    pub corner: Vec<bool>,
    /// How long the edges here should be.
    pub size: Vec<f64>,
    /// Which side of each triangle is out, also when it is too thin to tell by itself.
    pub side: Vec<DVec3>,
}

pub fn next(h: u32) -> u32 {
    if h % 3 == 2 { h - 2 } else { h + 1 }
}

pub fn prev(h: u32) -> u32 {
    if h.is_multiple_of(3) { h + 2 } else { h - 1 }
}

impl Surf {
    /// Edges that more than two triangles share are cut open there.
    pub fn new(p: Vec<DVec3>, f: Vec<[u32; 3]>) -> Self {
        let mut found: HashMap<(u32, u32), u32> = HashMap::with_capacity(f.len() * 3);
        let mut twin = vec![NONE; f.len() * 3];
        let mut bad: Vec<(u32, u32)> = Vec::new();
        for (t, c) in f.iter().enumerate() {
            for i in 0..3 {
                let (a, b) = (c[i], c[(i + 1) % 3]);
                if found.insert((a, b), (t * 3 + i) as u32).is_some() {
                    bad.push((a.min(b), a.max(b)));
                }
            }
        }
        bad.sort_unstable();
        for (&(a, b), &h) in &found {
            if bad.binary_search(&(a.min(b), a.max(b))).is_err()
                && let Some(&g) = found.get(&(b, a))
            {
                twin[h as usize] = g;
            }
        }
        let count = p.len();
        let mut s = Self {
            sharp: vec![false; f.len() * 3],
            out: vec![NONE; count],
            corner: vec![false; count],
            size: vec![1.0; count],
            side: f
                .iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| p[i as usize]);
                    (b - a).cross(c - a).normalize_or_zero()
                })
                .collect(),
            p,
            f,
            twin,
        };
        s.one_fan_each();
        s
    }

    /// A point where several fans of triangles meet becomes one point for each.
    fn one_fan_each(&mut self) {
        let mut seen = vec![false; self.f.len() * 3];
        for start in 0..seen.len() as u32 {
            if seen[start as usize] {
                continue;
            }
            let fan = self.fan_from(start);
            fan.iter().for_each(|&h| seen[h as usize] = true);
            let v = self.from(start) as usize;
            if self.out[v] == NONE {
                self.out[v] = fan[0];
                continue;
            }
            let new = self.p.len() as u32;
            self.p.push(self.p[v]);
            self.out.push(fan[0]);
            self.corner.push(self.corner[v]);
            self.size.push(self.size[v]);
            for h in fan {
                self.f[h as usize / 3][h as usize % 3] = new;
            }
        }
    }

    pub fn from(&self, h: u32) -> u32 {
        self.f[h as usize / 3][h as usize % 3]
    }

    pub fn to(&self, h: u32) -> u32 {
        self.from(next(h))
    }

    pub fn at(&self, v: u32) -> DVec3 {
        self.p[v as usize]
    }

    pub fn is_dead(&self, f: usize) -> bool {
        self.f[f][0] == NONE
    }

    /// The edges out of the point `h` starts in, in order. At a rim it begins there.
    pub fn fan_from(&self, h: u32) -> Vec<u32> {
        let mut first = h;
        let mut steps = 0;
        // Back to the rim, or all the way around.
        while self.twin[first as usize] != NONE {
            first = next(self.twin[first as usize]);
            steps += 1;
            if first == h || steps > 100_000 {
                break;
            }
        }
        let mut fan = vec![first];
        let mut now = first;
        loop {
            now = self.twin[prev(now) as usize];
            if now == NONE || now == first || fan.len() > 100_000 {
                return fan;
            }
            fan.push(now);
        }
    }

    pub fn fan(&self, v: u32) -> Vec<u32> {
        let h = self.out[v as usize];
        if h == NONE { Vec::new() } else { self.fan_from(h) }
    }

    /// Every point one edge away.
    pub fn ring(&self, v: u32) -> Vec<u32> {
        let fan = self.fan(v);
        let mut ring: Vec<u32> = fan.iter().map(|&h| self.to(h)).collect();
        if let Some(&last) = fan.last()
            && self.twin[prev(last) as usize] == NONE
        {
            ring.push(self.from(prev(last)));
        }
        ring
    }

    pub fn cross(&self, f: usize) -> DVec3 {
        let [a, b, c] = self.f[f].map(|i| self.at(i));
        (b - a).cross(c - a)
    }

    pub fn normal(&self, f: usize) -> DVec3 {
        self.cross(f).normalize_or_zero()
    }

    pub fn length(&self, h: u32) -> f64 {
        self.at(self.from(h)).distance(self.at(self.to(h)))
    }

    pub fn mark_sharp(&mut self, h: u32) {
        self.sharp[h as usize] = true;
        let g = self.twin[h as usize];
        if g != NONE {
            self.sharp[g as usize] = true;
        }
    }

    /// The other ends of the sharp edges at a point.
    pub fn sharp_ends(&self, v: u32) -> Vec<u32> {
        let fan = self.fan(v);
        let mut ends: Vec<u32> = fan.iter().filter(|&&h| self.sharp[h as usize]).map(|&h| self.to(h)).collect();
        if let Some(&last) = fan.last()
            && self.twin[prev(last) as usize] == NONE
            && self.sharp[prev(last) as usize]
        {
            ends.push(self.from(prev(last)));
        }
        ends
    }

    /// Rims are sharp, and so is what bends more than `angle` degrees.
    pub fn find_sharp(&mut self, angle: f64) {
        let limit = angle.to_radians().cos();
        for h in 0..self.twin.len() as u32 {
            let g = self.twin[h as usize];
            if self.is_dead(h as usize / 3) {
                continue;
            }
            if g == NONE || (g > h && self.normal(h as usize / 3).dot(self.normal(g as usize / 3)) < limit) {
                self.mark_sharp(h);
            }
        }
    }

    /// `far` is how far along an edge one must look to see whether it turns; a zigzag is not a corner.
    pub fn find_corners(&mut self, far: f64) {
        let ends: Vec<Vec<u32>> = (0..self.p.len() as u32).map(|v| self.sharp_ends(v)).collect();
        let look = |v: u32, first: u32| -> DVec3 {
            let (mut from, mut now) = (v, first);
            for _ in 0..200 {
                if self.at(now).distance(self.at(v)) >= far || ends[now as usize].len() != 2 {
                    break;
                }
                let on = if ends[now as usize][0] == from { ends[now as usize][1] } else { ends[now as usize][0] };
                if on == v {
                    break;
                }
                (from, now) = (now, on);
            }
            (self.at(now) - self.at(v)).normalize_or_zero()
        };
        let turn: Vec<f64> = (0..self.p.len() as u32)
            .map(|v| match ends[v as usize][..] {
                [a, b] => look(v, a).dot(look(v, b)),
                _ => -1.0,
            })
            .collect();
        for v in 0..self.p.len() {
            self.corner[v] = match ends[v][..] {
                [] => false,
                // The sharpest place of the bend, not all of it.
                [a, b] => turn[v] > -0.72 && turn[v] >= turn[a as usize] && turn[v] >= turn[b as usize],
                _ => true,
            };
        }
    }

    /// Sharp edges that are only a small mark on the surface are not worth a line of quads.
    pub fn drop_small_sharp(&mut self, least: f64) {
        let mut seen = vec![false; self.p.len()];
        for start in 0..self.p.len() as u32 {
            if seen[start as usize] {
                continue;
            }
            seen[start as usize] = true;
            let (mut todo, mut edges, mut has_rim) = (vec![start], Vec::new(), false);
            let (mut low, mut high) = (self.at(start), self.at(start));
            while let Some(v) = todo.pop() {
                for h in self.fan(v) {
                    for e in [h, prev(h)] {
                        if !self.sharp[e as usize] {
                            continue;
                        }
                        has_rim |= self.twin[e as usize] == NONE;
                        edges.push(e);
                        for o in [self.from(e), self.to(e)] {
                            if !seen[o as usize] {
                                seen[o as usize] = true;
                                (low, high) = (low.min(self.at(o)), high.max(self.at(o)));
                                todo.push(o);
                            }
                        }
                    }
                }
            }
            if !has_rim && low.distance(high) < least {
                for e in edges {
                    self.sharp[e as usize] = false;
                    self.sharp[self.twin[e as usize] as usize] = false;
                }
            }
        }
    }

    fn pair(&mut self, a: u32, b: u32) {
        if a != NONE {
            self.twin[a as usize] = b;
        }
        if b != NONE {
            self.twin[b as usize] = a;
        }
    }

    /// A new point `t` of the way along the edge.
    pub fn split(&mut self, h: u32, t: f64) -> u32 {
        let g = self.twin[h as usize];
        let (a, b) = (self.from(h), self.to(h));
        let m = self.p.len() as u32;
        self.p.push(self.at(a).lerp(self.at(b), t));
        self.corner.push(false);
        self.size.push(self.size[a as usize] * (1.0 - t) + self.size[b as usize] * t);
        self.out.push(NONE);
        let is_sharp = self.sharp[h as usize];
        // a b c becomes a m c, and m b c is new.
        let half = |s: &mut Self, h: u32| -> [u32; 2] {
            let (n, c) = (next(h), s.from(prev(h)));
            let b = s.to(h);
            let new = s.f.len() as u32 * 3;
            s.f.push([m, b, c]);
            s.side.push(s.side[h as usize / 3]);
            s.twin.extend([NONE; 3]);
            s.sharp.extend([is_sharp, s.sharp[n as usize], false]);
            let outer = s.twin[n as usize];
            s.pair(new + 1, outer);
            s.f[n as usize / 3][n as usize % 3] = m;
            s.sharp[n as usize] = false;
            s.pair(n, new + 2);
            s.out[b as usize] = new + 1;
            s.out[c as usize] = new + 2;
            s.out[m as usize] = new;
            [h, new]
        };
        let [h1, h2] = half(self, h);
        if g != NONE {
            let [g1, g2] = half(self, g);
            self.pair(h1, g2);
            self.pair(h2, g1);
        }
        self.out[a as usize] = h1;
        m
    }

    /// Whether the point `h` starts in may go into the other end.
    fn may_collapse(&self, h: u32) -> bool {
        let (a, b) = (self.from(h), self.to(h));
        if self.corner[a as usize] {
            return false;
        }
        let ends = self.sharp_ends(a);
        if !ends.is_empty() && !self.sharp[h as usize] {
            return false;
        }
        let g = self.twin[h as usize];
        let (ring_a, ring_b) = (self.ring(a), self.ring(b));
        let shared = ring_a.iter().filter(|v| ring_b.contains(v)).count();
        if shared != if g == NONE { 1 } else { 2 } || ring_a.len() < 3 || ring_b.len() < 4 {
            return false;
        }
        // Not across: two rims, or a triangle whose other two edges are both rims.
        for h in [h, g].into_iter().filter(|&h| h != NONE) {
            if self.twin[next(h) as usize] == NONE && self.twin[prev(h) as usize] == NONE {
                return false;
            }
            // Two sharp edges would become one.
            if self.sharp[next(h) as usize] && self.sharp[prev(h) as usize] && ends.len() != 2 {
                return false;
            }
        }
        let target = self.at(b);
        self.fan(a).iter().all(|&o| {
            let (c, d) = (self.to(o), self.from(prev(o)));
            if c == b || d == b {
                return true;
            }
            let (p, q) = (self.at(c), self.at(d));
            let before = self.side[o as usize / 3];
            let after = (p - target).cross(q - target);
            let round = |x: DVec3, y: DVec3, z: DVec3| {
                let long = x.distance_squared(y).max(y.distance_squared(z)).max(z.distance_squared(x));
                (y - x).cross(z - x).length() / long.max(1e-300)
            };
            let new = round(p, q, target);
            (new > 0.1 || new > 1.2 * round(p, q, self.at(a))) && before.dot(after) > 0.6 * after.length()
        })
    }

    pub fn collapse(&mut self, h: u32) -> bool {
        if !self.may_collapse(h) {
            return false;
        }
        let (a, b) = (self.from(h), self.to(h));
        let g = self.twin[h as usize];
        let fan = self.fan(a);
        for o in fan {
            self.f[o as usize / 3][o as usize % 3] = b;
        }
        for h in [h, g].into_iter().filter(|&h| h != NONE) {
            let (n, r) = (next(h), prev(h));
            let (x, y) = (self.twin[n as usize], self.twin[r as usize]);
            let is_sharp = self.sharp[n as usize] || self.sharp[r as usize];
            let c = self.from(r);
            self.pair(x, y);
            if x == NONE && y != NONE {
                self.twin[y as usize] = NONE;
            }
            for e in [x, y].into_iter().filter(|&e| e != NONE) {
                self.sharp[e as usize] = is_sharp;
            }
            // x goes c to b, y goes the other way.
            if x != NONE {
                self.out[c as usize] = x;
                self.out[b as usize] = next(x);
            }
            if y != NONE {
                self.out[b as usize] = y;
                self.out[c as usize] = next(y);
            }
            self.f[h as usize / 3] = [NONE; 3];
        }
        self.out[a as usize] = NONE;
        true
    }

    /// Turns the edge between two triangles so that it joins their other two corners.
    pub fn flip(&mut self, h: u32) {
        let g = self.twin[h as usize];
        let (hn, hp, gn, gp) = (next(h), prev(h), next(g), prev(g));
        let (a, b, c, d) = (self.from(h), self.to(h), self.from(hp), self.from(gp));
        let (bc, ca, ad, db) =
            (self.twin[hn as usize], self.twin[hp as usize], self.twin[gn as usize], self.twin[gp as usize]);
        let s = [hn, hp, gn, gp].map(|e| self.sharp[e as usize]);
        let (f1, f2) = (h as usize / 3, g as usize / 3);
        let side = (self.side[f1] + self.side[f2]).normalize_or_zero();
        (self.side[f1], self.side[f2]) = (side, side);
        self.f[f1] = [c, d, b];
        self.f[f2] = [d, c, a];
        let (x, y) = (f1 as u32 * 3, f2 as u32 * 3);
        self.pair(x, y);
        self.pair(x + 1, db);
        self.pair(x + 2, bc);
        self.pair(y + 1, ca);
        self.pair(y + 2, ad);
        for (e, is) in [(x, false), (y, false), (x + 1, s[3]), (x + 2, s[0]), (y + 1, s[1]), (y + 2, s[2])] {
            self.sharp[e as usize] = is;
        }
        self.out[c as usize] = x;
        self.out[d as usize] = x + 1;
        self.out[b as usize] = x + 2;
        self.out[a as usize] = y + 2;
    }

    /// Whether the edge is on the wrong side of its four corners: the opposite angles are too wide.
    pub fn wants_flip(&self, h: u32) -> bool {
        let g = self.twin[h as usize];
        if g == NONE || self.sharp[h as usize] {
            return false;
        }
        let (a, b, c, d) = (self.from(h), self.to(h), self.from(prev(h)), self.from(prev(g)));
        let [pa, pb, pc, pd] = [a, b, c, d].map(|i| self.at(i));
        let triangles = [(pa, pb, pc), (pb, pa, pd), (pc, pd, pb), (pd, pc, pa)];
        let cross = triangles.map(|(a, b, c)| (b - a).cross(c - a));
        let long = triangles
            .map(|(a, b, c)| a.distance_squared(b).max(b.distance_squared(c)).max(c.distance_squared(a)).max(1e-300));
        let [s1, s2] = [h, g].map(|e| self.side[e as usize / 3]);
        let n = (s1 + s2).normalize_or_zero();
        // How round a triangle is, below zero when it lies on its back.
        let round = [0, 1, 2, 3].map(|i| cross[i].dot(n) / long[i]);
        let (before, after) = (round[0].min(round[1]), round[2].min(round[3]));
        if after <= 1e-6 || self.ring(c).contains(&d) {
            return false;
        }
        let wide = (pa - pc).angle_between(pb - pc) + (pa - pd).angle_between(pb - pd);
        let is_flat = s1.dot(s2) > 0.8 && (2..4).all(|i| cross[i].dot(n) > 0.8 * cross[i].length());
        (is_flat && (wide > std::f64::consts::PI + 1e-6 || (before < 0.01 && after > before * 2.0)))
            || (before < 0.0 && after > 0.1)
    }

    pub fn flip_all(&mut self) {
        for _ in 0..4 {
            let mut count = 0;
            for h in 0..self.twin.len() as u32 {
                if !self.is_dead(h as usize / 3) && self.twin[h as usize] > h && self.wants_flip(h) {
                    self.flip(h);
                    count += 1;
                }
            }
            if count * 200 < self.f.len() {
                break;
            }
        }
    }

    /// Without the dead ones. Gives the old number of each point that is left.
    pub fn compact(&mut self) -> Vec<u32> {
        let mut face = vec![NONE; self.f.len()];
        let mut count = 0;
        for f in 0..self.f.len() {
            if !self.is_dead(f) {
                face[f] = count;
                count += 1;
            }
        }
        let (mut point, mut old) = (vec![NONE; self.p.len()], Vec::new());
        let mut s = Self::default();
        for f in 0..self.f.len() {
            if self.is_dead(f) {
                continue;
            }
            s.f.push(self.f[f].map(|v| {
                if point[v as usize] == NONE {
                    point[v as usize] = old.len() as u32;
                    old.push(v);
                }
                point[v as usize]
            }));
            s.side.push(self.side[f]);
            for h in f * 3..f * 3 + 3 {
                let g = self.twin[h];
                s.twin.push(if g == NONE { NONE } else { face[g as usize / 3] * 3 + g % 3 });
                s.sharp.push(self.sharp[h]);
            }
        }
        for &v in &old {
            let h = self.out[v as usize];
            s.p.push(self.p[v as usize]);
            s.corner.push(self.corner[v as usize]);
            s.size.push(self.size[v as usize]);
            s.out.push(face[h as usize / 3] * 3 + h % 3);
        }
        *self = s;
        old
    }

    pub fn point_normals(&self) -> Vec<DVec3> {
        let mut n = vec![DVec3::ZERO; self.p.len()];
        for f in 0..self.f.len() {
            if !self.is_dead(f) {
                let c = self.cross(f);
                self.f[f].iter().for_each(|&v| n[v as usize] += c);
            }
        }
        n.into_iter().map(DVec3::normalize_or_zero).collect()
    }

    /// What must always be true. For the tests.
    #[cfg(test)]
    pub fn fault(&self) -> Option<String> {
        for h in 0..self.twin.len() as u32 {
            if self.is_dead(h as usize / 3) {
                continue;
            }
            let g = self.twin[h as usize];
            if g != NONE {
                if self.is_dead(g as usize / 3) {
                    return Some(format!("edge {h}: its twin is dead"));
                }
                if self.twin[g as usize] != h || self.from(g) != self.to(h) || self.to(g) != self.from(h) {
                    return Some(format!("edge {h} and {g} do not fit"));
                }
                if self.sharp[g as usize] != self.sharp[h as usize] {
                    return Some(format!("edge {h} is sharp on one side"));
                }
            }
            let v = self.from(h);
            let o = self.out[v as usize];
            if o == NONE || self.is_dead(o as usize / 3) || self.from(o) != v {
                return Some(format!("point {v} has a wrong edge"));
            }
        }
        None
    }
}
