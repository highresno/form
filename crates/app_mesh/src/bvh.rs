//! A tree of boxes over triangles: the nearest point, and where a ray lands. The graphics card reads the same tree.

use glam::Vec3;

/// 32 bytes, as the shaders read it. `count` 0: a branch, its children are `first` and `first + 1`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Node {
    pub low: [f32; 3],
    pub first: u32,
    pub high: [f32; 3],
    pub count: u32,
}

#[derive(Clone, Default)]
pub struct Bvh {
    pub nodes: Vec<Node>,
    /// Which triangle of the mesh stands at each place in the leaves.
    pub order: Vec<u32>,
    corners: Vec<[Vec3; 3]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Near {
    pub triangle: u32,
    pub point: Vec3,
    pub weights: Vec3,
    pub distance: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub triangle: u32,
    pub weights: Vec3,
    pub distance: f32,
}

const LEAF: usize = 4;
const BINS: usize = 12;

impl Bvh {
    pub fn new(points: &[Vec3], triangles: &[[u32; 3]]) -> Self {
        let all: Vec<[Vec3; 3]> = triangles.iter().map(|t| t.map(|i| points[i as usize])).collect();
        let mids: Vec<Vec3> = all.iter().map(|[a, b, c]| (*a + *b + *c) / 3.0).collect();
        let mut order: Vec<u32> = (0..all.len() as u32).collect();
        let mut nodes = vec![Node { low: [0.0; 3], first: 0, high: [0.0; 3], count: 0 }];
        let mut todo = vec![(0usize, 0usize, all.len())];
        while let Some((at, from, to)) = todo.pop() {
            let grow = |[a, b]: [Vec3; 2], i: u32| {
                let [p, q, r] = all[i as usize];
                [a.min(p).min(q).min(r), b.max(p).max(q).max(r)]
            };
            let empty = [Vec3::INFINITY, Vec3::NEG_INFINITY];
            let [low, high] = order[from..to].iter().fold(empty, |b, i| grow(b, *i));
            nodes[at] = Node { low: low.into(), high: high.into(), first: from as u32, count: (to - from) as u32 };
            if to - from <= LEAF {
                continue;
            }
            let [c0, c1] =
                order[from..to].iter().fold(empty, |[a, b], i| [a.min(mids[*i as usize]), b.max(mids[*i as usize])]);
            let wide = c1 - c0;
            let axis = if wide.x > wide.y && wide.x > wide.z {
                0
            } else if wide.y > wide.z {
                1
            } else {
                2
            };
            if wide[axis] <= 0.0 {
                if to - from > 64 {
                    let half = (from + to) / 2;
                    split(&mut nodes, &mut todo, at, from, half, to);
                }
                continue;
            }
            let bin =
                |i: u32| (((mids[i as usize][axis] - c0[axis]) / wide[axis] * BINS as f32) as usize).min(BINS - 1);
            let mut bins = [(empty, 0usize); BINS];
            for i in &order[from..to] {
                let b = &mut bins[bin(*i)];
                *b = (grow(b.0, *i), b.1 + 1);
            }
            let area = |[a, b]: [Vec3; 2]| {
                let d = (b - a).max(Vec3::ZERO);
                d.x * d.y + d.y * d.z + d.z * d.x
            };
            let join = |x: [Vec3; 2], y: [Vec3; 2]| [x[0].min(y[0]), x[1].max(y[1])];
            let mut best = (f32::INFINITY, 0);
            for cut in 1..BINS {
                let l = bins[..cut].iter().fold((empty, 0), |s, b| (join(s.0, b.0), s.1 + b.1));
                let r = bins[cut..].iter().fold((empty, 0), |s, b| (join(s.0, b.0), s.1 + b.1));
                let cost = area(l.0) * l.1 as f32 + area(r.0) * r.1 as f32;
                if l.1 > 0 && r.1 > 0 && cost < best.0 {
                    best = (cost, cut);
                }
            }
            let part = &mut order[from..to];
            let mut half = 0;
            for i in 0..part.len() {
                if bin(part[i]) < best.1 {
                    part.swap(i, half);
                    half += 1;
                }
            }
            if half == 0 || half == to - from {
                half = (to - from) / 2;
            }
            split(&mut nodes, &mut todo, at, from, from + half, to);
        }
        let corners = order.iter().map(|&i| all[i as usize]).collect();
        Self { nodes, order, corners }
    }

    pub fn nearest(&self, p: Vec3) -> Option<Near> {
        self.nearest_where(p, |_| true)
    }

    /// Among those `wanted` says yes to.
    pub fn nearest_where(&self, p: Vec3, wanted: impl Fn(u32) -> bool) -> Option<Near> {
        if self.corners.is_empty() {
            return None;
        }
        let away = |n: &Node| {
            let d = (Vec3::from(n.low) - p).max(p - Vec3::from(n.high)).max(Vec3::ZERO);
            d.length_squared()
        };
        let mut best: Option<Near> = None;
        let mut least = f32::INFINITY;
        let mut stack = vec![(0u32, away(&self.nodes[0]))];
        while let Some((at, d)) = stack.pop() {
            if d >= least {
                continue;
            }
            let node = self.nodes[at as usize];
            if node.count == 0 {
                let [l, r] = [node.first, node.first + 1].map(|c| (c, away(&self.nodes[c as usize])));
                stack.extend(if l.1 < r.1 { [r, l] } else { [l, r] });
                continue;
            }
            for i in node.first..node.first + node.count {
                let weights = nearest_on(p, self.corners[i as usize]);
                let [a, b, c] = self.corners[i as usize];
                let point = a * weights.x + b * weights.y + c * weights.z;
                let d = point.distance_squared(p);
                if d < least && wanted(self.order[i as usize]) {
                    least = d;
                    best = Some(Near { triangle: self.order[i as usize], point, weights, distance: d.sqrt() });
                }
            }
        }
        best
    }

    /// The first triangle along the ray, from either side.
    pub fn ray(&self, from: Vec3, along: Vec3, farthest: f32) -> Option<Hit> {
        if self.corners.is_empty() {
            return None;
        }
        let inverse = along.recip();
        let enter = |n: &Node, most: f32| {
            let a = (Vec3::from(n.low) - from) * inverse;
            let b = (Vec3::from(n.high) - from) * inverse;
            let near = a.min(b).max_element().max(0.0);
            (near <= a.max(b).min_element().min(most)).then_some(near)
        };
        let (mut best, mut least) = (None, farthest);
        let mut stack = vec![0u32];
        while let Some(at) = stack.pop() {
            let node = self.nodes[at as usize];
            if enter(&node, least).is_none() {
                continue;
            }
            if node.count == 0 {
                let [l, r] = [node.first, node.first + 1].map(|c| (c, enter(&self.nodes[c as usize], least)));
                match (l.1, r.1) {
                    (Some(x), Some(y)) if x < y => stack.extend([r.0, l.0]),
                    (Some(_), Some(_)) => stack.extend([l.0, r.0]),
                    (Some(_), None) => stack.push(l.0),
                    (None, Some(_)) => stack.push(r.0),
                    _ => {}
                }
                continue;
            }
            for i in node.first..node.first + node.count {
                let [a, b, c] = self.corners[i as usize];
                let (e1, e2) = (b - a, c - a);
                let p = along.cross(e2);
                let det = e1.dot(p);
                if det.abs() < 1e-20 {
                    continue;
                }
                let s = from - a;
                let u = s.dot(p) / det;
                let q = s.cross(e1);
                let v = along.dot(q) / det;
                let t = e2.dot(q) / det;
                if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t >= 0.0 && t < least {
                    least = t;
                    let weights = Vec3::new(1.0 - u - v, u, v);
                    best = Some(Hit { triangle: self.order[i as usize], weights, distance: t });
                }
            }
        }
        best
    }
}

fn split(nodes: &mut Vec<Node>, todo: &mut Vec<(usize, usize, usize)>, at: usize, from: usize, half: usize, to: usize) {
    let first = nodes.len();
    nodes[at].first = first as u32;
    nodes[at].count = 0;
    let blank = nodes[at];
    nodes.extend([blank, blank]);
    todo.extend([(first, from, half), (first + 1, half, to)]);
}

/// How much of each corner the nearest point on the triangle has.
fn nearest_on(p: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return Vec3::X;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return Vec3::Y;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return Vec3::new(1.0 - v, v, 0.0);
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return Vec3::Z;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return Vec3::new(1.0 - w, 0.0, w);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return Vec3::new(0.0, 1.0 - w, w);
    }
    let sum = va + vb + vc;
    if sum.abs() < 1e-30 {
        return Vec3::X;
    }
    Vec3::new(va, vb, vc) / sum
}
