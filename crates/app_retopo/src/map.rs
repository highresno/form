//! Lays the surface out flat so that the lines of a grid of whole numbers become the edges of the quads.

use crate::field::{Field, edge_angle, nearest_turn};
use crate::line_up::{self, Row, turned_rows};
use crate::solve::Solver;
use crate::surf::{Surf, next, prev};
use app_mesh::NONE;
use glam::{DVec2, IVec2};
use std::collections::VecDeque;

/// From the coordinates in one triangle to those in the next: quarter turns, then a move.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    pub turn: u8,
    pub go: IVec2,
}

pub fn turned(p: DVec2, turn: u8) -> DVec2 {
    match turn % 4 {
        0 => p,
        1 => DVec2::new(-p.y, p.x),
        2 => -p,
        _ => DVec2::new(p.y, -p.x),
    }
}

impl Step {
    pub fn put(self, p: IVec2) -> IVec2 {
        turned(p.as_dvec2(), self.turn).round().as_ivec2() + self.go
    }

    pub fn put_exact(self, p: DVec2) -> DVec2 {
        turned(p, self.turn) + self.go.as_dvec2()
    }

    pub fn back(self) -> Self {
        let turn = (4 - self.turn % 4) % 4;
        Self { turn, go: turned(-self.go.as_dvec2(), turn).round().as_ivec2() }
    }
}

#[derive(Clone)]
pub struct Map {
    /// Coordinates of every corner of every triangle.
    pub at: Vec<DVec2>,
    /// Over every edge, to the triangle on the other side.
    pub step: Vec<Step>,
    pub odd: Vec<bool>,
    /// Every unknown as it was found.
    pub x: Vec<f64>,
    /// Edges where the two sides do not meet: the numbers did not go together there.
    pub torn: usize,
}

struct Same(Vec<usize>);

impl Same {
    fn find(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a.max(b)] = a.min(b);
    }
}

/// Edges to cut so that the surface can lie flat, with every odd point on a cut.
fn cuts(s: &Surf, odd: &[bool]) -> Vec<bool> {
    let mut cut = vec![true; s.twin.len()];
    let mut seen = vec![false; s.f.len()];
    for start in 0..s.f.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut queue = VecDeque::from([start]);
        while let Some(f) = queue.pop_front() {
            for h in f as u32 * 3..f as u32 * 3 + 3 {
                let g = s.twin[h as usize];
                if g != NONE && !seen[g as usize / 3] {
                    seen[g as usize / 3] = true;
                    (cut[h as usize], cut[g as usize]) = (false, false);
                    queue.push_back(g as usize / 3);
                }
            }
        }
    }
    // Loose ends that lead to nothing go away.
    let mut ends = vec![0u32; s.p.len()];
    let mut is_rim = vec![false; s.p.len()];
    for h in 0..s.twin.len() as u32 {
        let (a, b) = (s.from(h) as usize, s.to(h) as usize);
        if s.twin[h as usize] == NONE {
            (is_rim[a], is_rim[b]) = (true, true);
        } else if cut[h as usize] && s.twin[h as usize] > h {
            ends[a] += 1;
            ends[b] += 1;
        }
    }
    let mut todo: Vec<u32> = (0..s.p.len() as u32).collect();
    while let Some(v) = todo.pop() {
        if ends[v as usize] != 1 || odd[v as usize] || is_rim[v as usize] {
            continue;
        }
        for h in s.fan(v) {
            let g = s.twin[h as usize];
            if g != NONE && cut[h as usize] {
                (cut[h as usize], cut[g as usize]) = (false, false);
                ends[v as usize] -= 1;
                ends[s.to(h) as usize] -= 1;
                todo.push(s.to(h));
                break;
            }
        }
    }
    cut
}

/// Turns the crosses so that they agree over every edge that is not cut. How far each is turned.
fn comb(s: &Surf, field: &Field, cut: &[bool]) -> Vec<u8> {
    let mut turn = vec![u8::MAX; s.f.len()];
    for start in 0..s.f.len() {
        if turn[start] != u8::MAX {
            continue;
        }
        turn[start] = 0;
        let mut queue = VecDeque::from([start]);
        while let Some(f) = queue.pop_front() {
            for h in f as u32 * 3..f as u32 * 3 + 3 {
                let g = s.twin[h as usize];
                if g != NONE && !cut[h as usize] && turn[g as usize / 3] == u8::MAX {
                    turn[g as usize / 3] = (turn[f] + field.turns(s, h)) % 4;
                    queue.push_back(g as usize / 3);
                }
            }
        }
    }
    turn
}

const SEAM: f64 = 10_000.0;
const FIXED: f64 = 100_000.0;
const LINE: f64 = 2_000.0;

pub struct Laying<'a> {
    pub s: &'a Surf,
    odd: Vec<bool>,
    field: &'a Field,
    turn: Vec<u8>,
    cut: Vec<bool>,
    /// Which piece of a point each corner belongs to.
    node: Vec<usize>,
    /// Which unknown stands for each coordinate of each node.
    unknown: Vec<usize>,
    /// The two unknowns for the move over each cut edge, and whether it is told from the other side.
    moves: Vec<Option<usize>>,
    count: usize,
    whole: Vec<usize>,
    late: Vec<usize>,
}

impl<'a> Laying<'a> {
    pub fn new(s: &'a Surf, field: &'a Field) -> Self {
        let odd = &field.odd_points(s)[..];
        let cut = cuts(s, odd);
        let turn = comb(s, field, &cut);
        let mut node = vec![usize::MAX; s.twin.len()];
        let mut nodes = 0;
        for h in 0..s.twin.len() as u32 {
            if node[h as usize] != usize::MAX {
                continue;
            }
            // From a cut edge around to the next.
            let mut first = h;
            while s.twin[first as usize] != NONE && !cut[first as usize] {
                first = next(s.twin[first as usize]);
                if first == h {
                    break;
                }
            }
            let mut now = first;
            loop {
                node[now as usize] = nodes;
                let back = prev(now);
                if s.twin[back as usize] == NONE || cut[back as usize] {
                    break;
                }
                now = s.twin[back as usize];
                if now == first {
                    break;
                }
            }
            nodes += 1;
        }
        let mut same = Same((0..nodes * 2).collect());
        let mut whole = Vec::new();
        for h in 0..s.twin.len() as u32 {
            let (f, a, b) = (h as usize / 3, node[h as usize], node[next(h) as usize]);
            if s.sharp[h as usize] {
                let along = edge_angle(s, &field.base, h) - field.angle[f];
                let (k, _) = nearest_turn(along);
                // Along X: V stays the same.
                let axis = usize::from((k + 4 - turn[f]).is_multiple_of(2));
                same.join(a * 2 + axis, b * 2 + axis);
                whole.push(a * 2 + axis);
            }
            if odd[s.from(h) as usize] {
                whole.extend([a * 2, a * 2 + 1]);
            }
        }
        let mut number = vec![usize::MAX; nodes * 2];
        let mut count = 0;
        let unknown: Vec<usize> = (0..nodes * 2)
            .map(|i| {
                let r = same.find(i);
                if number[r] == usize::MAX {
                    number[r] = count;
                    count += 1;
                }
                number[r]
            })
            .collect();
        let mut whole: Vec<usize> = whole.into_iter().map(|i| unknown[i]).collect();
        whole.sort_unstable();
        whole.dedup();
        let mut all = Self {
            s,
            odd: odd.to_vec(),
            field,
            turn,
            cut,
            node,
            unknown,
            moves: vec![None; s.twin.len()],
            count,
            whole,
            late: vec![],
        };
        all.name_moves(odd);
        all
    }

    /// One move for a whole line of cut edges.
    fn name_moves(&mut self, odd: &[bool]) {
        let s = self.s;
        let cut = |h: u32| self.cut[h as usize] && s.twin[h as usize] != NONE;
        // The next cut edge after `h`, with the same sheet on its left.
        let follow = |h: u32| -> Option<u32> {
            let v = s.to(h);
            if odd[v as usize] {
                return None;
            }
            let fan = s.fan(v);
            let ends = fan.iter().filter(|&&e| cut(e)).count();
            let is_rim = fan.iter().any(|&e| s.twin[e as usize] == NONE || s.twin[prev(e) as usize] == NONE);
            if ends != 2 || is_rim {
                return None;
            }
            fan.into_iter().find(|&e| cut(e) && e != s.twin[h as usize])
        };
        for start in 0..s.twin.len() as u32 {
            if !cut(start)
                || self.moves[start as usize].is_some()
                || self.moves[s.twin[start as usize] as usize].is_some()
            {
                continue;
            }
            let id = self.count;
            self.count += 2;
            self.late.extend([id, id + 1]);
            self.moves[start as usize] = Some(id);
            let mut now = start;
            while let Some(e) = follow(now) {
                if self.moves[e as usize].is_some() || self.moves[s.twin[e as usize] as usize].is_some() {
                    break;
                }
                self.moves[e as usize] = Some(id);
                now = e;
            }
            // And the other way.
            let mut now = s.twin[start as usize];
            while let Some(e) = follow(now) {
                let g = s.twin[e as usize];
                if self.moves[e as usize].is_some() || self.moves[g as usize].is_some() {
                    break;
                }
                self.moves[g as usize] = Some(id);
                now = e;
            }
        }
    }

    fn turn_over(&self, h: u32) -> u8 {
        let (f, g) = (h as usize / 3, self.s.twin[h as usize] as usize / 3);
        // The cross of f, turned, is the cross of g and so many quarter turns.
        (self.field.turns(self.s, h) + self.turn[f] + 8 - self.turn[g]) % 4
    }

    pub fn odd_count(&self) -> usize {
        self.odd.iter().filter(|o| **o).count()
    }

    /// So many unknowns that solving takes seconds.
    pub fn is_large(&self) -> bool {
        self.count > 25_000
    }

    /// The two unknowns of a corner.
    pub fn place(&self, h: u32) -> [usize; 2] {
        let n = self.node[h as usize] * 2;
        [self.unknown[n], self.unknown[n + 1]]
    }

    /// The turn and the move over an edge that is cut, in unknowns.
    pub fn over(&self, h: u32) -> Option<(u8, [Row; 2])> {
        if let Some(id) = self.moves[h as usize] {
            return Some((self.turn_over(h), [vec![(id, 1.0)], vec![(id + 1, 1.0)]]));
        }
        let g = self.s.twin[h as usize];
        let id = self.moves[g as usize]?;
        let turn = (4 - self.turn_over(g)) % 4;
        Some((turn, turned_rows([vec![(id, -1.0)], vec![(id + 1, -1.0)]], turn)))
    }

    fn equations(&self, sizes: &[[f64; 2]], rows: &[Row]) -> (Solver, Vec<f64>) {
        let s = self.s;
        let mut solver = Solver::new(self.count);
        let mut right = vec![0.0; self.count];
        for f in 0..s.f.len() {
            let c = s.f[f].map(|v| s.at(v));
            let (tx, ty) = (self.field.axis(f, self.turn[f]), self.field.axis(f, self.turn[f] + 1));
            let odd = usize::from(self.turn[f] % 2 == 1);
            let (sx, sy) = (sizes[f][odd], sizes[f][1 - odd]);
            for i in 0..3 {
                let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                let (a, b) = (c[i] - c[k], c[j] - c[k]);
                let w = (a.dot(b) / a.cross(b).length().max(1e-30)).clamp(0.02, 8.0) / 2.0;
                let e = c[j] - c[i];
                let (p, q) = (self.node[f * 3 + i] * 2, self.node[f * 3 + j] * 2);
                let goal = [e.dot(tx) / sx, e.dot(ty) / sy];
                for axis in 0..2 {
                    let (p, q) = (self.unknown[p + axis], self.unknown[q + axis]);
                    if p != q {
                        solver.square(&mut right, &[(q, 1.0), (p, -1.0)], goal[axis], w);
                    }
                }
            }
        }
        for h in 0..s.twin.len() as u32 {
            let Some(id) = self.moves[h as usize] else { continue };
            let g = s.twin[h as usize];
            let turn = self.turn_over(h);
            for (a, b) in [(h, next(g)), (next(h), g)] {
                let (a, b) = (self.node[a as usize] * 2, self.node[b as usize] * 2);
                let (u, v) = (self.unknown[a], self.unknown[a + 1]);
                let (x, y) = match turn {
                    0 => ((u, 1.0), (v, 1.0)),
                    1 => ((v, -1.0), (u, 1.0)),
                    2 => ((u, -1.0), (v, -1.0)),
                    _ => ((v, 1.0), (u, -1.0)),
                };
                solver.square(&mut right, &[x, (id, 1.0), (self.unknown[b], -1.0)], 0.0, SEAM);
                solver.square(&mut right, &[y, (id + 1, 1.0), (self.unknown[b + 1], -1.0)], 0.0, SEAM);
            }
        }
        for row in rows {
            solver.square(&mut right, row, 0.0, LINE);
        }
        for i in 0..self.count {
            solver.add(i, i, 1e-7);
        }
        (solver, right)
    }

    /// Solves, takes those that are nearest to a whole number and holds them there, and solves again.
    fn solve(&self, sizes: &[[f64; 2]], rows: &[Row]) -> Option<Vec<f64>> {
        let clock = std::time::Instant::now();
        let mut rounds = 0;
        let (mut solver, mut right) = self.equations(sizes, rows);
        if !solver.prepare() {
            return None;
        }
        let start = solver.solve(&right);
        let mut x = start.clone();
        // Numbers that could not be whole after all the others were. They choose first in the next try.
        let mut early: Vec<usize> = Vec::new();
        let away = |x: &[f64], i: usize| (x[i] - x[i].round()).abs();
        'again: loop {
            let mut all_held: Vec<(usize, f64)> = Vec::new();
            for list in [early.clone(), self.whole.clone(), self.late.clone()] {
                let mut open: Vec<usize> =
                    list.iter().copied().filter(|i| !all_held.iter().any(|h| h.0 == *i)).collect();
                let mut limit = usize::MAX;
                while !open.is_empty() {
                    open.sort_unstable_by(|a, b| away(&x, *a).total_cmp(&away(&x, *b)));
                    let sure = open.iter().take_while(|&&i| away(&x, i) < 0.06).count();
                    let take = sure.max(open.len().div_ceil(7)).min(limit).min(open.len());
                    let held: Vec<(usize, f64)> = open.drain(..take).map(|i| (i, x[i].round())).collect();
                    let all_there = held.iter().all(|&(i, _)| away(&x, i) < 1e-4);
                    for &(i, to) in &held {
                        solver.hold(i, FIXED);
                        right[i] += FIXED * to;
                    }
                    all_held.extend(&held);
                    if all_there && open.is_empty() {
                        break;
                    }
                    if !solver.prepare() {
                        return None;
                    }
                    let new = solver.solve(&right);
                    rounds += 1;
                    if held.iter().all(|&(i, to)| (new[i] - to).abs() <= 0.006) {
                        limit = limit.saturating_mul(2);
                        x = new;
                        continue;
                    }
                    let is_new = take == 1 && !early.contains(&held[0].0);
                    let back = if take > 1 {
                        // Two that hang together may both have been rounded the same way: then fewer at a time.
                        &held
                    } else if is_new && early.len() < 4 {
                        &all_held
                    } else {
                        x = new;
                        continue;
                    };
                    for &(i, to) in back {
                        solver.hold(i, -FIXED);
                        right[i] -= FIXED * to;
                    }
                    if is_new {
                        early.push(held[0].0);
                        x.clone_from(&start);
                        continue 'again;
                    }
                    all_held.truncate(all_held.len() - take);
                    open.extend(held.iter().map(|h| h.0));
                    limit = take / 2;
                }
            }
            break;
        }
        if !rows.is_empty() {
            // The whole numbers are found. Rows that could not be kept are not to bend anything.
            (solver, right) = self.equations(sizes, &[]);
            if !solver.prepare() {
                return None;
            }
            for &i in self.whole.iter().chain(&self.late) {
                solver.hold(i, FIXED);
                right[i] += FIXED * x[i].round();
            }
            if !solver.prepare() {
                return None;
            }
            x = solver.solve(&right);
        }
        log::debug!("{} unknown, solved {rounds} times in {:?}", self.count, clock.elapsed());
        Some(x)
    }
}

/// The map as it comes.
pub fn lay(laying: &Laying, sizes: &[[f64; 2]]) -> Option<Map> {
    Some(finish(laying, laying.solve(sizes, &[])?))
}

/// The map with odd points that nearly share a line put on it. `wide`: how many quads beside a line they may be.
pub fn line_up(laying: &Laying, sizes: &[[f64; 2]], first: &Map, wide: f64) -> Option<Map> {
    let mut best = None;
    let mut last = usize::MAX;
    for _ in 0..3 {
        let (rows, off) = line_up::rows(laying, best.as_ref().unwrap_or(first), wide);
        log::debug!("{} odd points share a line, {off} not yet", rows.len());
        if off == 0 || off >= last {
            break;
        }
        last = off;
        let Some(x) = laying.solve(sizes, &rows) else { break };
        best = Some(finish(laying, x));
    }
    best
}

fn finish(laying: &Laying, x: Vec<f64>) -> Map {
    let s = laying.s;
    let mut at: Vec<DVec2> =
        laying.node.iter().map(|&n| DVec2::new(x[laying.unknown[n * 2]], x[laying.unknown[n * 2 + 1]])).collect();
    let mut step = vec![Step::default(); s.twin.len()];
    for h in 0..s.twin.len() as u32 {
        if let Some(id) = laying.moves[h as usize] {
            let go = DVec2::new(x[id], x[id + 1]).round().as_ivec2();
            let one = Step { turn: laying.turn_over(h), go };
            step[h as usize] = one;
            step[s.twin[h as usize] as usize] = one.back();
        }
    }
    let is_torn = |h: u32| {
        let g = s.twin[h as usize];
        let off = |a: u32, b: u32| step[h as usize].put_exact(at[a as usize]).distance(at[b as usize]);
        off(h, next(g)).max(off(next(h), g)) > 0.05
    };
    let torn = (0..s.twin.len() as u32).filter(|&h| laying.moves[h as usize].is_some() && is_torn(h)).count();
    if torn > 0 {
        log::debug!("torn at {torn} edges");
    }
    // What was only nearly true is made exactly true: each point is told once, and carried around.
    let mut is_whole = vec![false; x.len()];
    laying.whole.iter().for_each(|&i| is_whole[i] = true);
    for v in 0..s.p.len() as u32 {
        let fan = s.fan(v);
        let Some(&first) = fan.first() else { continue };
        let n = laying.node[first as usize] * 2;
        let mut now = at[first as usize];
        if is_whole[laying.unknown[n]] {
            now.x = now.x.round();
        }
        if is_whole[laying.unknown[n + 1]] {
            now.y = now.y.round();
        }
        at[first as usize] = now;
        for pair in fan.windows(2) {
            now = step[prev(pair[0]) as usize].put_exact(now);
            // A sharp edge that only this sheet knows of.
            let n = laying.node[pair[1] as usize] * 2;
            if is_whole[laying.unknown[n]] && (now.x - now.x.round()).abs() < 0.02 {
                now.x = now.x.round();
            }
            if is_whole[laying.unknown[n + 1]] && (now.y - now.y.round()).abs() < 0.02 {
                now.y = now.y.round();
            }
            at[pair[1] as usize] = now;
        }
    }
    Map { at, step, odd: laying.odd.clone(), x, torn }
}
