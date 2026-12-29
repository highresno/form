//! Handles, pipes and rods. They are cut off as they are, so that they lie flat as one straight strip.

use app_mesh::{Edges, NONE, QuadMesh};
use glam::Vec3;
use std::collections::{HashMap, HashSet};

struct Ring {
    faces: Vec<u32>,
    /// How far it is around it, and how far across.
    around: f32,
    across: f32,
}

/// The longest tube in a piece, if there is one: rings of quads that lie one after another.
pub fn tube(
    mesh: &QuadMesh,
    edges: &Edges,
    faces: &[u32],
    normal: &[Vec3],
    may_cut: impl Fn(u32) -> bool,
) -> Option<Vec<u32>> {
    let inside: HashSet<u32> = faces.iter().copied().collect();
    let mid = |e: u32| edges.ends[e as usize].map(|v| mesh.points[v as usize]).iter().sum::<Vec3>() / 2.0;
    let other = |f: u32, e: u32| {
        let [a, b] = edges.faces[e as usize];
        if a == f { b } else { a }
    };
    // Every ring, and for each quad and way through it the ring it is in.
    let mut rings: Vec<Ring> = Vec::new();
    let mut of: HashMap<(u32, usize), usize> = HashMap::new();
    let mut seen: HashSet<(u32, usize)> = HashSet::new();
    for &start in faces {
        for way in 0..2 {
            if seen.contains(&(start, way)) {
                continue;
            }
            let (mut all, mut f, mut k) = (Vec::new(), start, way);
            let (mut around, mut across) = (0.0, 0.0);
            let closed = loop {
                if mesh.faces[f as usize][3] == NONE || !seen.insert((f, k % 2)) {
                    break false;
                }
                all.push((f, k % 2));
                let own = edges.of_face[f as usize];
                around += mid(own[k]).distance(mid(own[(k + 2) % 4]));
                across += mid(own[(k + 1) % 4]).distance(mid(own[(k + 3) % 4]));
                let e = own[(k + 2) % 4];
                let g = other(f, e);
                if g == NONE || !inside.contains(&g) {
                    break false;
                }
                let Some(at) = edges.of_face[g as usize].iter().position(|x| *x == e) else { break false };
                (f, k) = (g, at);
                if f == start {
                    break k % 2 == way;
                }
            };
            let turn: Vec3 = all.iter().map(|(f, _)| normal[*f as usize]).sum();
            if closed && all.len() >= 3 && turn.length() < all.len() as f32 * 0.4 {
                let id = rings.len();
                across /= all.len() as f32;
                rings.push(Ring { faces: all.iter().map(|(f, _)| *f).collect(), around, across });
                all.into_iter().for_each(|x| {
                    of.insert(x, id);
                });
            }
        }
    }
    // The rings on both sides, when the whole side meets one and the same.
    let beside = |id: usize| -> Vec<usize> {
        let mut out = Vec::new();
        let ring = &rings[id];
        let Some(&first) = ring.faces.first() else { return out };
        for way in 0..2usize {
            if of.get(&(first, way)) != Some(&id) {
                continue;
            }
            for side in [way + 1, (way + 3) % 4] {
                let e = edges.of_face[first as usize][side];
                let g = other(first, e);
                if g == NONE || !inside.contains(&g) || !may_cut(e) {
                    continue;
                }
                let Some(at) = edges.of_face[g as usize].iter().position(|x| *x == e) else { continue };
                if let Some(&next) = of.get(&(g, (at + 1) % 2))
                    && next != id
                    && rings[next].faces.len() == ring.faces.len()
                {
                    out.push(next);
                }
            }
        }
        out
    };
    let mut best: Option<(f32, Vec<u32>)> = None;
    let mut used = vec![false; rings.len()];
    for start in 0..rings.len() {
        if used[start] {
            continue;
        }
        let mut chain = vec![start];
        used[start] = true;
        let mut own: HashSet<u32> = rings[start].faces.iter().copied().collect();
        let mut todo = vec![start];
        while let Some(id) = todo.pop() {
            for next in beside(id) {
                let r = &rings[next];
                let alike = (0.6..1.7).contains(&(r.around / rings[start].around.max(1e-9)));
                if !used[next] && alike && r.faces.iter().all(|f| !own.contains(f)) {
                    used[next] = true;
                    own.extend(&r.faces);
                    chain.push(next);
                    todo.push(next);
                }
            }
        }
        let long: f32 = chain.iter().map(|&i| rings[i].across).sum();
        let around = chain.iter().map(|&i| rings[i].around).sum::<f32>() / chain.len() as f32;
        if chain.len() >= 2 && long > around * 0.8 && best.as_ref().is_none_or(|b| long > b.0) {
            let mut all: Vec<u32> = own.into_iter().collect();
            all.sort_unstable();
            best = Some((long, all));
        }
    }
    best.map(|b| b.1)
}

/// A long closed piece, such as a handle with its ends: the two ends and what is between them.
pub fn rod(mesh: &QuadMesh, edges: &Edges, faces: &[u32], normal: &[Vec3]) -> Option<Vec<Vec<u32>>> {
    let (sum, all) = faces
        .iter()
        .map(|&f| mesh.area_normal(f as usize))
        .fold((Vec3::ZERO, 0.0), |(s, a), n| (s + n, a + n.length()));
    if sum.length() > all * 0.35 {
        return None;
    }
    let place: HashMap<u32, usize> = faces.iter().enumerate().map(|(i, f)| (*f, i)).collect();
    let mids: Vec<Vec3> = faces.iter().map(|&f| mesh.center(f as usize)).collect();
    let near = |i: usize| {
        let f = faces[i];
        let all = edges.of_face[f as usize].iter().filter(|e| **e != NONE).flat_map(|&e| edges.faces[e as usize]);
        all.filter_map(|g| place.get(&g).copied()).filter(move |&j| j != i).collect::<Vec<_>>()
    };
    // How far every quad is from one of them, along the surface.
    let far_from = |start: usize| {
        let mut far = vec![f32::INFINITY; faces.len()];
        far[start] = 0.0;
        let mut todo = std::collections::VecDeque::from([start]);
        while let Some(i) = todo.pop_front() {
            for j in near(i) {
                let d = far[i] + mids[i].distance(mids[j]);
                if d < far[j] - 1e-6 {
                    far[j] = d;
                    todo.push_back(j);
                }
            }
        }
        far
    };
    let top = |far: &[f32]| (0..far.len()).max_by(|a, b| far[*a].total_cmp(&far[*b])).unwrap_or(0);
    let a = top(&far_from(0));
    let from_a = far_from(a);
    let b = top(&from_a);
    let long = from_a[b];
    let around = all / 2.0 / long.max(1e-9);
    if !long.is_finite() || long < around * 2.2 {
        return None;
    }
    // The ends: all that faces out at the tip.
    let end = |tip: usize, far: &[f32]| {
        let some = |low: f32, high: f32| {
            let all: Vec<usize> = (0..faces.len()).filter(|&i| far[i] >= low && far[i] < high).collect();
            all.iter().map(|&i| mids[i]).sum::<Vec3>() / all.len().max(1) as f32
        };
        let out = (some(0.0, around * 0.35) - some(around * 0.35, around * 0.8)).normalize_or_zero();
        let mut own = HashSet::from([tip]);
        let mut todo = vec![tip];
        while let Some(i) = todo.pop() {
            for j in near(i) {
                if far[j] < around * 0.6 && normal[faces[j] as usize].dot(out) > 0.62 && own.insert(j) {
                    todo.push(j);
                }
            }
        }
        own
    };
    let (one, two) = (end(a, &from_a), end(b, &far_from(b)));
    if !one.is_disjoint(&two) || one.len() + two.len() >= faces.len() {
        return None;
    }
    let part = |own: &HashSet<usize>| own.iter().map(|&i| faces[i]).collect::<Vec<u32>>();
    let rest = (0..faces.len()).filter(|i| !one.contains(i) && !two.contains(i)).map(|i| faces[i]).collect();
    Some(vec![part(&one), part(&two), rest])
}
