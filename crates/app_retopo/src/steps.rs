//! What he does to the quads by hand. Every step says where on the model it is, so it still fits when the quads under
//! it are made anew.

use crate::hand::HandMesh;
use app_mesh::{Bvh, Edges, NONE, QuadMesh};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    /// A line that becomes an edge between quads. Not `firm`: the quads only run along it.
    Guide {
        line: Vec<Vec3>,
        firm: bool,
    },
    /// More quads here, or fewer: 2 is twice as many along each side.
    Density {
        path: Vec<Vec3>,
        radius: f32,
        finer: f32,
    },
    Move {
        at: Vec3,
        by: Vec3,
        radius: f32,
    },
    Relax {
        path: Vec<Vec3>,
        radius: f32,
        amount: f32,
        /// The way it is done now. Steps from before are done as they were.
        #[serde(default)]
        even: bool,
    },
    AddLoop {
        at: Vec3,
        along: Vec3,
        place: f32,
    },
    RemoveLoop {
        at: Vec3,
        along: Vec3,
    },
}

impl Step {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Guide { .. } => "guide",
            Self::Density { .. } => "density",
            Self::Move { .. } => "move",
            Self::Relax { .. } => "relax",
            Self::AddLoop { .. } => "add_loop",
            Self::RemoveLoop { .. } => "remove_loop",
        }
    }

    /// Whether the quads must be laid anew for it.
    pub fn is_before(&self) -> bool {
        matches!(self, Self::Guide { .. } | Self::Density { .. })
    }

    /// The same step on the other side of the plane.
    pub fn mirrored(&self, axis: usize, at: f32) -> Self {
        let point = |p: &Vec3| {
            let mut p = *p;
            p[axis] = 2.0 * at - p[axis];
            p
        };
        let way = |d: &Vec3| {
            let mut d = *d;
            d[axis] = -d[axis];
            d
        };
        match self {
            Self::Guide { line, firm } => Self::Guide { line: line.iter().map(point).collect(), firm: *firm },
            Self::Density { path, radius, finer } => {
                Self::Density { path: path.iter().map(point).collect(), radius: *radius, finer: *finer }
            }
            Self::Move { at, by, radius } => Self::Move { at: point(at), by: way(by), radius: *radius },
            Self::Relax { path, radius, amount, even } => {
                let path = path.iter().map(point).collect();
                Self::Relax { path, radius: *radius, amount: *amount, even: *even }
            }
            // Turned the other way, the place along the edge is the same.
            Self::AddLoop { at, along, place } => Self::AddLoop { at: point(at), along: way(along), place: *place },
            Self::RemoveLoop { at, along } => Self::RemoveLoop { at: point(at), along: way(along) },
        }
    }

    /// Does it to the mesh, and lays it on the ground if there is one. False when there is nothing it fits on.
    pub fn apply(&self, hand: &mut HandMesh, ground: Option<&Bvh>) -> bool {
        let HandMesh { mesh, uvs } = hand;
        match self {
            Self::Guide { .. } | Self::Density { .. } => true,
            Self::Move { at, by, radius } => {
                let normals = mesh.point_normals();
                let near = nearest_point(mesh, *at);
                let own = normals.get(near.unwrap_or(0) as usize).copied().unwrap_or(Vec3::Z);
                let mut any = false;
                for i in 0..mesh.points.len() {
                    let far = mesh.points[i].distance(*at);
                    let is_it = Some(i as u32) == near;
                    if !is_it && (far >= *radius || normals[i].dot(own) < 0.0) {
                        continue;
                    }
                    let part = if is_it { 1.0 } else { fall(far / radius) };
                    mesh.points[i] = land(ground, mesh.points[i] + *by * part);
                    any = true;
                }
                any
            }
            Self::Relax { path, radius, amount, even } => {
                let part: Vec<f32> = mesh.points.iter().map(|p| fall(from_path(path, *p) / radius) * amount).collect();
                if *even {
                    // The longer he rubs, the more it does.
                    let long: f32 = path.windows(2).map(|p| p[0].distance(p[1])).sum();
                    even_out(mesh, ground, &part, (6.0 + long / radius.max(1e-9) * 3.0).min(30.0) as usize);
                } else {
                    relax(mesh, ground, &part, 5);
                }
                part.iter().any(|p| *p > 0.0)
            }
            Self::AddLoop { at, along, place } => {
                let edges = mesh.edges();
                let Some(e) = nearest_edge(mesh, &edges, *at, *along) else { return false };
                let [a, b] = edges.ends[e as usize].map(|i| mesh.points[i as usize]);
                let place = if (b - a).dot(*along) < 0.0 { 1.0 - place } else { *place };
                add_loop_on(mesh, uvs, &edges, e, place, ground)
            }
            Self::RemoveLoop { at, along } => {
                let edges = mesh.edges();
                nearest_edge(mesh, &edges, *at, *along).is_some_and(|e| remove_loop_on(mesh, uvs, &edges, e))
            }
        }
    }
}

/// 1 in the middle, 0 at the edge.
fn fall(far: f32) -> f32 {
    let t = (1.0 - far).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn land(ground: Option<&Bvh>, p: Vec3) -> Vec3 {
    ground.and_then(|g| g.nearest(p)).map_or(p, |n| n.point)
}

/// Does it here and behind every mirror.
pub fn apply_on_all_sides(hand: &mut HandMesh, step: &Step, mirrors: &[(usize, f32)], ground: Option<&Bvh>) -> bool {
    let mut all = vec![step.clone()];
    for &(axis, at) in mirrors {
        let more: Vec<Step> = all.iter().map(|s| s.mirrored(axis, at)).collect();
        all.extend(more);
    }
    let is_loop = matches!(step, Step::AddLoop { .. } | Step::RemoveLoop { .. });
    let mut any = false;
    for (i, step) in all.iter().enumerate() {
        if hand.mesh.faces.is_empty() {
            break;
        }
        // A loop that goes around both sides is only added once.
        if is_loop && i > 0 && any && goes_through(&hand.mesh, step, &all[0]) {
            continue;
        }
        any |= step.apply(hand, ground);
    }
    any
}

/// Whether the mirrored step would work on the loop the first one has made.
fn goes_through(mesh: &QuadMesh, mirrored: &Step, first: &Step) -> bool {
    let (Step::AddLoop { at, along, .. } | Step::RemoveLoop { at, along }) = mirrored else { return false };
    let (Step::AddLoop { at: old, .. } | Step::RemoveLoop { at: old, .. }) = first else { return false };
    if at.distance(*old) < 1e-4 {
        return true;
    }
    let Step::AddLoop { .. } = mirrored else { return false };
    let edges = mesh.edges();
    let Some(e) = nearest_edge(mesh, &edges, *at, *along) else { return false };
    let [a, b] = edges.ends[e as usize].map(|i| mesh.points[i as usize]);
    // The edge was just cut in two there: one of its ends lies at the place itself.
    a.distance(*at).min(b.distance(*at)) < a.distance(b) * 0.05
}

pub fn from_path(path: &[Vec3], p: Vec3) -> f32 {
    let first = path.first().map_or(f32::INFINITY, |a| a.distance(p));
    path.windows(2).fold(first, |least, pair| {
        let d = pair[1] - pair[0];
        let t = ((p - pair[0]).dot(d) / d.length_squared().max(1e-30)).clamp(0.0, 1.0);
        least.min(p.distance(pair[0] + d * t))
    })
}

pub fn nearest_point(mesh: &QuadMesh, p: Vec3) -> Option<u32> {
    let far = |i: &u32| mesh.points[*i as usize].distance_squared(p);
    (0..mesh.points.len() as u32).min_by(|a, b| far(a).total_cmp(&far(b)))
}

/// The nearest edge that runs that way.
pub fn nearest_edge(mesh: &QuadMesh, edges: &Edges, p: Vec3, along: Vec3) -> Option<u32> {
    let far = |e: &u32| {
        let [a, b] = edges.ends[*e as usize].map(|i| mesh.points[i as usize]);
        let turned = 1.0 - (b - a).normalize_or_zero().dot(along.normalize_or_zero()).abs();
        from_path(&[a, b], p) + turned * a.distance(b) * 1.5
    };
    (0..edges.ends.len() as u32).min_by(|a, b| far(a).total_cmp(&far(b)))
}

/// Moves points towards the middle of their neighbours, as much as `part` says, and back onto the model.
pub fn relax(mesh: &mut QuadMesh, ground: Option<&Bvh>, part: &[f32], rounds: usize) {
    let edges = mesh.edges();
    let count = mesh.points.len();
    let mut is_held = vec![false; count];
    for (ends, faces) in edges.ends.iter().zip(&edges.faces) {
        let sharp = faces[1] == NONE || {
            let [a, b] = faces.map(|f| mesh.area_normal(f as usize).normalize_or_zero());
            a.dot(b) < 0.6
        };
        if sharp {
            ends.iter().for_each(|&i| is_held[i as usize] = true);
        }
    }
    for _ in 0..rounds {
        let mut sum = vec![(Vec3::ZERO, 0.0f32); count];
        for [a, b] in edges.ends.iter().map(|e| e.map(|i| i as usize)) {
            for (x, y) in [(a, b), (b, a)] {
                sum[x].0 += mesh.points[y];
                sum[x].1 += 1.0;
            }
        }
        for i in 0..count {
            if part[i] > 0.0 && !is_held[i] && sum[i].1 > 0.0 {
                mesh.points[i] = land(ground, mesh.points[i].lerp(sum[i].0 / sum[i].1, part[i] * 0.6));
            }
        }
    }
}

/// The neighbours along the rim or a sharp edge, for each point that can slide along one.
enum Hold {
    Free,
    Slides([u32; 2]),
    Stays,
}

fn holds(mesh: &QuadMesh, edges: &Edges) -> Vec<Hold> {
    let mut along: Vec<Vec<u32>> = vec![Vec::new(); mesh.points.len()];
    for (&[a, b], faces) in edges.ends.iter().zip(&edges.faces) {
        let is_sharp = faces[1] == NONE || {
            let [f, g] = faces.map(|f| mesh.area_normal(f as usize).normalize_or_zero());
            // One that lies turned over on its neighbour is a fold and no edge.
            (-0.9..0.6).contains(&f.dot(g))
        };
        if is_sharp {
            along[a as usize].push(b);
            along[b as usize].push(a);
        }
    }
    let one = |(i, own): (usize, &Vec<u32>)| match own[..] {
        [] => Hold::Free,
        [a, b] => {
            let p = mesh.points[i];
            let (from, to) = (p - mesh.points[a as usize], mesh.points[b as usize] - p);
            if from.normalize_or_zero().dot(to.normalize_or_zero()) > 0.7 { Hold::Slides([a, b]) } else { Hold::Stays }
        }
        _ => Hold::Stays,
    };
    along.iter().enumerate().map(one).collect()
}

/// Makes the quads as square and as alike as they can be, as much as `part` says. Points at the rim and on sharp edges
/// slide along them, corners stay.
pub fn even_out(mesh: &mut QuadMesh, ground: Option<&Bvh>, part: &[f32], rounds: usize) {
    let edges = mesh.edges();
    let count = mesh.points.len();
    let holds = holds(mesh, &edges);
    // Only what he touches is looked at.
    let is_near = |f: &&[u32; 4]| QuadMesh::corners(f).iter().any(|i| part[*i as usize] > 0.0);
    let faces: Vec<[u32; 4]> = mesh.faces.iter().filter(is_near).copied().collect();
    let own_edges: Vec<[u32; 2]> =
        edges.ends.iter().filter(|e| e.iter().any(|i| part[*i as usize] > 0.0)).copied().collect();
    let own: Vec<usize> = (0..count).filter(|i| part[*i] > 0.0).collect();
    for _ in 0..rounds {
        let mut sum = vec![(Vec3::ZERO, 0.0f32); count];
        for [a, b] in own_edges.iter().map(|e| e.map(|i| i as usize)) {
            for (x, y) in [(a, b), (b, a)] {
                sum[x].0 += mesh.points[y];
                sum[x].1 += 1.0;
            }
        }
        // What is turned over is turned back, the way it looks around there.
        let mut looks = vec![Vec3::ZERO; count];
        for f in &faces {
            let c = QuadMesh::corners(f);
            let at = |i: usize| mesh.points[c[i] as usize];
            let own = (1..c.len() - 1).map(|i| (at(i) - at(0)).cross(at(i + 1) - at(0))).sum::<Vec3>();
            c.iter().for_each(|i| looks[*i as usize] += own);
        }
        let mut square = vec![(Vec3::ZERO, 0.0f32); count];
        for f in &faces {
            let c = QuadMesh::corners(f);
            let n = c.len();
            let at = |i: usize| mesh.points[c[i % n] as usize];
            let middle = (0..n).map(at).sum::<Vec3>() / n as f32;
            let up = (0..n).map(|i| (at(i) - middle).cross(at(i + 1) - middle)).sum::<Vec3>().normalize_or_zero();
            let around = c.iter().map(|i| looks[*i as usize]).sum::<Vec3>();
            let up = if up.dot(around) < 0.0 { -up } else { up };
            let turn = |i: usize| glam::Quat::from_axis_angle(up, std::f32::consts::TAU * i as f32 / n as f32);
            if up == Vec3::ZERO {
                continue;
            }
            // The even one that lies closest to it.
            let first = (0..n).map(|i| turn(i).inverse() * (at(i) - middle)).sum::<Vec3>() / n as f32;
            for i in 0..n {
                let slot = &mut square[c[i] as usize];
                slot.0 += middle + turn(i) * first;
                slot.1 += 1.0;
            }
        }
        let old = mesh.points.clone();
        for &i in &own {
            let by = part[i].min(1.0) * 0.6;
            match holds[i] {
                Hold::Stays => {}
                Hold::Free if sum[i].1 > 0.0 && square[i].1 > 0.0 => {
                    let to = sum[i].0 / sum[i].1 * 0.5 + square[i].0 / square[i].1 * 0.5;
                    mesh.points[i] = land(ground, old[i].lerp(to, by));
                }
                Hold::Free => {}
                Hold::Slides([a, b]) => {
                    let (a, b) = (old[a as usize], old[b as usize]);
                    let to = old[i].lerp((a + b) / 2.0, by);
                    let on = |from: Vec3| {
                        let d = from - old[i];
                        old[i] + d * ((to - old[i]).dot(d) / d.length_squared().max(1e-30)).clamp(0.0, 0.9)
                    };
                    let (x, y) = (on(a), on(b));
                    mesh.points[i] = if x.distance(to) < y.distance(to) { x } else { y };
                }
            }
        }
    }
}

/// The quads side by side through an edge, each with the edge it is entered by. Whether they go all the way around.
pub fn ring(mesh: &QuadMesh, edges: &Edges, start: u32) -> (Vec<(u32, u32)>, bool) {
    let walk = |mut face: u32, mut edge: u32| {
        let mut out = Vec::new();
        while face != NONE && out.len() <= mesh.faces.len() * 2 {
            out.push((face, edge));
            if mesh.faces[face as usize][3] == NONE {
                break;
            }
            let own = edges.of_face[face as usize];
            let i = own.iter().position(|&e| e == edge).unwrap_or(0);
            edge = own[(i + 2) % 4];
            if edge == start {
                return (out, true);
            }
            let [f, g] = edges.faces[edge as usize];
            face = if f == face { g } else { f };
        }
        (out, false)
    };
    let [f, g] = edges.faces[start as usize];
    let (one, is_round) = walk(f, start);
    if is_round {
        return (one, true);
    }
    let (mut two, _) = walk(g, start);
    two.reverse();
    two.extend(one);
    (two, false)
}

/// A new line of edges through all quads beside each other. `place` is how far along the edge, from its first end.
pub fn add_loop(mesh: &mut QuadMesh, edges: &Edges, start: u32, place: f32, ground: Option<&Bvh>) -> bool {
    add_loop_on(mesh, &mut Vec::new(), edges, start, place, ground)
}

fn add_loop_on(
    mesh: &mut QuadMesh,
    uvs: &mut Vec<[Vec2; 4]>,
    edges: &Edges,
    start: u32,
    place: f32,
    ground: Option<&Bvh>,
) -> bool {
    let (faces, _) = ring(mesh, edges, start);
    if faces.is_empty() {
        return false;
    }
    // A line that goes around and crosses itself comes through some quads twice.
    let mut visits: std::collections::BTreeMap<u32, Vec<u32>> = std::collections::BTreeMap::new();
    faces.iter().for_each(|&(f, e)| visits.entry(f).or_default().push(e));
    let mut made: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    // Between which two points each new one lies, and how far along.
    let mut on: std::collections::HashMap<u32, (u32, u32, f32)> = std::collections::HashMap::new();
    // Which end of each edge is on the side of the first end of the first edge.
    let mut from: std::collections::HashMap<u32, u32> =
        std::collections::HashMap::from([(start, edges.ends[start as usize][0])]);
    for _ in 0..2 {
        for &(f, _) in faces.iter().chain(faces.iter().rev()) {
            let face = mesh.faces[f as usize];
            if face[3] == NONE {
                continue;
            }
            for i in 0..4 {
                let (e, o) = (edges.of_face[f as usize][i], edges.of_face[f as usize][(i + 2) % 4]);
                if let Some(&a) = from.get(&e)
                    && !from.contains_key(&o)
                {
                    let k = face.iter().position(|&v| v == a).unwrap_or(0);
                    let next = if k == i { face[(i + 3) % 4] } else { face[(i + 2) % 4] };
                    from.insert(o, next);
                }
            }
        }
    }
    for (&e, &a) in &from {
        let [x, y] = edges.ends[e as usize];
        let b = if x == a { y } else { x };
        let p = mesh.points[a as usize].lerp(mesh.points[b as usize], place.clamp(0.02, 0.98));
        made.insert(e, mesh.points.len() as u32);
        mesh.points.push(land(ground, p));
        on.insert(mesh.points.len() as u32 - 1, (a, b, place.clamp(0.02, 0.98)));
    }
    for (&f, through) in &visits {
        let face = mesh.faces[f as usize];
        let part = mesh.part[f as usize];
        let first = mesh.faces.len();
        let e = through[0];
        let mids = edges.of_face[f as usize].map(|e| made.get(&e).copied());
        if let (true, [Some(k), Some(l), Some(m), Some(n)]) = (through.len() > 1, mids) {
            let [a, b, c, d] = face;
            let x = mesh.points.len() as u32;
            let middle = [k, l, m, n].map(|i| mesh.points[i as usize]).iter().sum::<Vec3>() / 4.0;
            mesh.points.push(land(ground, middle));
            mesh.faces[f as usize] = [a, k, x, n];
            mesh.faces.extend([[k, b, l, x], [x, l, c, m], [n, x, m, d]]);
            mesh.part.extend([part; 3]);
            place_new(mesh, uvs, &on, f, face, first);
            continue;
        }
        let i = edges.of_face[f as usize].iter().position(|&x| x == e).unwrap_or(0);
        if face[3] == NONE {
            let [a, b, c] = [0, 1, 2].map(|k| face[(i + k) % 3]);
            let m = made[&e];
            mesh.faces[f as usize] = [a, m, c, NONE];
            mesh.faces.push([m, b, c, NONE]);
        } else {
            let [a, b, c, d] = [0, 1, 2, 3].map(|k| face[(i + k) % 4]);
            let (m, n) = (made[&e], made[&edges.of_face[f as usize][(i + 2) % 4]]);
            mesh.faces[f as usize] = [a, m, n, d];
            mesh.faces.push([m, b, c, n]);
        }
        mesh.part.push(part);
        place_new(mesh, uvs, &on, f, face, first);
    }
    true
}

/// The place on the map for a face that was cut, `old`, and for its other pieces, from `first` on.
fn place_new(
    mesh: &QuadMesh,
    uvs: &mut Vec<[Vec2; 4]>,
    on: &std::collections::HashMap<u32, (u32, u32, f32)>,
    face: u32,
    old: [u32; 4],
    first: usize,
) {
    let Some(&was) = uvs.get(face as usize) else { return };
    let corner = |p: u32| old.iter().position(|o| *o == p).map(|k| was[k]);
    let middle = was.iter().sum::<Vec2>() / 4.0;
    let place = |p: u32| {
        let between = || on.get(&p).and_then(|&(a, b, t)| Some(corner(a)?.lerp(corner(b)?, t)));
        if p == NONE { Vec2::ZERO } else { corner(p).or_else(between).unwrap_or(middle) }
    };
    uvs[face as usize] = mesh.faces[face as usize].map(place);
    uvs.extend(mesh.faces[first..].iter().map(|f| f.map(place)));
}

/// The edges end to end through an edge. None when it stops at a point that is not regular.
pub fn line(mesh: &QuadMesh, edges: &Edges, start: u32) -> Option<Vec<u32>> {
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); mesh.points.len()];
    for (e, ends) in edges.ends.iter().enumerate() {
        ends.iter().for_each(|&i| around[i as usize].push(e as u32));
    }
    let next = |edge: u32, point: u32| -> Option<Option<u32>> {
        let near = &around[point as usize];
        let is_rim = near.iter().any(|&e| edges.faces[e as usize][1] == NONE);
        if is_rim {
            // Ends at the rim, or runs along it.
            return (edges.faces[edge as usize][1] != NONE && near.len() == 3).then_some(None);
        }
        if near.len() != 4 {
            return None;
        }
        // The one that shares no face with this one.
        let own = edges.faces[edge as usize];
        near.iter().copied().find(|&e| e != edge && !edges.faces[e as usize].iter().any(|f| own.contains(f))).map(Some)
    };
    let mut out = vec![start];
    for end in 0..2 {
        let (mut edge, mut point) = (start, edges.ends[start as usize][end]);
        while let Some(e) = next(edge, point)? {
            if e == start {
                return Some(out);
            }
            out.push(e);
            if out.len() > edges.ends.len() {
                return None;
            }
            let [a, b] = edges.ends[e as usize];
            point = if a == point { b } else { a };
            edge = e;
        }
    }
    Some(out)
}

/// Takes a line of edges away: the two quads beside each become one.
pub fn remove_loop(mesh: &mut QuadMesh, edges: &Edges, start: u32) -> bool {
    remove_loop_on(mesh, &mut Vec::new(), edges, start)
}

fn remove_loop_on(mesh: &mut QuadMesh, uvs: &mut Vec<[Vec2; 4]>, edges: &Edges, start: u32) -> bool {
    let Some(all) = line(mesh, edges, start) else { return false };
    let mut used = std::collections::HashSet::new();
    let mut new = Vec::with_capacity(all.len());
    for &e in &all {
        let [f, g] = edges.faces[e as usize];
        if g == NONE || !used.insert(f) || !used.insert(g) {
            return false;
        }
        let (a, b) = (mesh.faces[f as usize], mesh.faces[g as usize]);
        if a[3] == NONE || b[3] == NONE {
            return false;
        }
        let far = |face: u32| {
            let i = edges.of_face[face as usize].iter().position(|&x| x == e).unwrap_or(0);
            let c = mesh.faces[face as usize];
            [c[(i + 2) % 4], c[(i + 3) % 4]]
        };
        let ([p, q], [r, s]) = (far(f), far(g));
        new.push((f, g, [p, q, r, s]));
    }
    if new.len() * 2 >= mesh.faces.len() {
        return false;
    }
    let corner = |f: u32, p: u32| mesh.faces[f as usize].iter().position(|c| *c == p).map(|k| uvs[f as usize][k]);
    // Where the map is cut along the line, the two sides lie far apart on it.
    let is_whole = !uvs.is_empty()
        && all.iter().all(|&e| {
            let [f, g] = edges.faces[e as usize];
            edges.ends[e as usize].iter().all(|&p| match (corner(f, p), corner(g, p)) {
                (Some(a), Some(b)) => a.distance(b) < 1e-4,
                _ => false,
            })
        });
    if is_whole {
        let places: Vec<[Vec2; 4]> = new
            .iter()
            .map(|&(f, g, [p, q, r, s])| {
                [(f, p), (f, q), (g, r), (g, s)].map(|(f, p)| corner(f, p).unwrap_or_default())
            })
            .collect();
        new.iter().zip(places).for_each(|((f, ..), place)| uvs[*f as usize] = place);
    } else {
        uvs.clear();
    }
    let mut dead = vec![false; mesh.faces.len()];
    for (f, g, face) in new {
        mesh.faces[f as usize] = face;
        dead[g as usize] = true;
    }
    let keep = |i: &mut usize| {
        *i += 1;
        !dead[*i - 1]
    };
    let (mut i, mut j, mut k) = (0, 0, 0);
    mesh.faces.retain(|_| keep(&mut i));
    mesh.part.retain(|_| keep(&mut j));
    uvs.retain(|_| keep(&mut k));
    mesh.compact();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tube(n: u32, m: u32) -> QuadMesh {
        let mut mesh = QuadMesh::default();
        for j in 0..=m {
            for i in 0..n {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                mesh.points.push(Vec3::new(a.cos(), a.sin(), j as f32 * 0.5));
            }
        }
        for j in 0..m {
            for i in 0..n {
                let at = |i: u32, j: u32| j * n + i % n;
                mesh.faces.push([at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                mesh.part.push(0);
            }
        }
        mesh
    }

    #[test]
    fn a_loop_added_and_taken_away_leaves_nothing_behind() {
        let mut mesh = tube(8, 3);
        let before = mesh.clone();
        let up = Vec3::Z;
        let edges = mesh.edges();
        let at = Vec3::new(1.0, 0.0, 0.75);
        let e = nearest_edge(&mesh, &edges, at, up).unwrap_or(0);
        assert!(add_loop(&mut mesh, &edges, e, 0.25, None));
        assert_eq!(mesh.faces.len(), 32);
        assert!(mesh.points[32..].iter().all(|p| (p.z - 0.625).abs() < 1e-5 || (p.z - 0.875).abs() < 1e-5));
        let flat = mesh.points[32].z;
        assert!(mesh.points[32..].iter().all(|p| (p.z - flat).abs() < 1e-5), "the loop is level");
        let edges = mesh.edges();
        let e = nearest_edge(&mesh, &edges, Vec3::new(0.92, 0.38, flat), Vec3::new(-0.38, 0.92, 0.0)).unwrap_or(0);
        assert!(remove_loop(&mut mesh, &edges, e));
        assert_eq!((mesh.faces.len(), mesh.points.len()), (before.faces.len(), before.points.len()));
    }

    #[test]
    fn relax_makes_quads_square_and_keeps_the_rim() {
        let mut mesh = QuadMesh::default();
        for y in 0..7 {
            for x in 0..7 {
                let is_in = (1..6).contains(&x) && (1..6).contains(&y);
                let off = if is_in { ((x * 5 + y * 3) % 7) as f32 * 0.1 - 0.3 } else { 0.0 };
                let slid = if y == 0 && x == 3 { 0.4 } else { 0.0 };
                mesh.points.push(Vec3::new(x as f32 + off + slid, y as f32 - off, 0.0));
            }
        }
        for y in 0..6 {
            for x in 0..6 {
                let i = y * 7 + x;
                mesh.faces.push([i, i + 1, i + 8, i + 7]);
                mesh.part.push(0);
            }
        }
        // One is pulled over its neighbours.
        mesh.points[24] += Vec3::new(1.6, 0.3, 0.0);
        even_out(&mut mesh, None, &[1.0; 49], 30);
        for (i, p) in mesh.points.iter().enumerate() {
            assert!(p.distance(Vec3::new((i % 7) as f32, (i / 7) as f32, 0.0)) < 0.05, "{i} {p}");
        }
    }

    #[test]
    fn a_loop_up_the_side_goes_from_rim_to_rim() {
        let mut mesh = tube(8, 3);
        let edges = mesh.edges();
        let e = nearest_edge(&mesh, &edges, Vec3::new(1.0, 0.0, 0.75), Vec3::Z).unwrap_or(0);
        assert_eq!(line(&mesh, &edges, e).map(|l| l.len()), Some(3));
        assert!(remove_loop(&mut mesh, &edges, e));
        assert_eq!(mesh.faces.len(), 21);
    }
}
