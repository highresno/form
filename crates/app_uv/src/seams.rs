//! Where to cut. By itself at sharp turns, then more where a piece would stretch, and always as he has marked it.

use crate::Settings;
use crate::flat::{Laid, folds_over, lay_flat, seen};
use crate::tubes::{rod, tube};
use app_mesh::{Edges, NONE, QuadMesh};
use app_retopo::steps::{line, nearest_edge};
use glam::{Vec2, Vec3};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet, VecDeque};

/// The pieces the seams leave.
pub fn charts_of(mesh: &QuadMesh, edges: &Edges, is_seam: &[bool]) -> Vec<Vec<u32>> {
    let all: Vec<u32> = (0..mesh.faces.len() as u32).collect();
    pieces(&all, edges, |e, _, _| !is_seam[e as usize])
}

/// Those of `faces` that hang together over edges `through` says yes to.
fn pieces(faces: &[u32], edges: &Edges, through: impl Fn(u32, u32, u32) -> bool) -> Vec<Vec<u32>> {
    let mut left: HashSet<u32> = faces.iter().copied().collect();
    let mut out = Vec::new();
    for &start in faces {
        if !left.remove(&start) {
            continue;
        }
        let (mut one, mut queue) = (vec![start], VecDeque::from([start]));
        while let Some(f) = queue.pop_front() {
            for &e in edges.of_face[f as usize].iter().filter(|e| **e != NONE) {
                let [a, b] = edges.faces[e as usize];
                let g = if a == f { b } else { a };
                if g != NONE && left.contains(&g) && through(e, f, g) {
                    left.remove(&g);
                    one.push(g);
                    queue.push_back(g);
                }
            }
        }
        out.push(one);
    }
    out
}

type Cut = (Vec<bool>, Vec<Vec<u32>>, Vec<Vec<[Vec2; 4]>>);

pub fn cut_up(mesh: &QuadMesh, edges: &Edges, settings: &Settings, side: &[u8]) -> Cut {
    let normal: Vec<Vec3> = (0..mesh.faces.len()).map(|f| mesh.area_normal(f).normalize_or_zero()).collect();
    let limit = settings.angle.to_radians().cos();
    let mut is_seam: Vec<bool> =
        edges.faces.iter().map(|&[f, g]| g == NONE || normal[f as usize].dot(normal[g as usize]) < limit).collect();
    // What he has marked, and what follows from it.
    let mut held: HashMap<u32, bool> = HashMap::new();
    for (e, &[f, g]) in edges.faces.iter().enumerate() {
        if g != NONE && side.get(f as usize) != side.get(g as usize) {
            held.insert(e as u32, true);
        }
    }
    for mark in &settings.marks {
        let Some(e) = nearest_edge(mesh, edges, mark.at, mark.along) else { continue };
        let all = if mark.whole { line_or_as_far(mesh, edges, e) } else { vec![e] };
        for e in all {
            if edges.faces[e as usize][1] != NONE {
                held.insert(e, mark.cut);
            }
        }
    }
    held.iter().for_each(|(&e, &cut)| is_seam[e as usize] = cut);
    let on_line = lines_from_odd(mesh, edges);
    let may_cut = |e: u32| held.get(&e) != Some(&false);
    close_gaps(edges, &mut is_seam, &held, &normal);
    join_crumbs(mesh, edges, &mut is_seam, &held, &normal);
    let mut todo = charts_of(mesh, edges, &is_seam);
    // What was cut out of a long closed piece, by one of its quads.
    let mut rods: HashSet<u32> = HashSet::new();
    let mut done: Vec<(Vec<u32>, Laid)> = Vec::new();
    // The front of a text or a shape: whole, as he drew it.
    let front = |faces: &[u32]| {
        let own = side.get(*faces.first()? as usize).filter(|s| matches!(s, 1 | 2))?;
        if faces.iter().all(|f| side.get(*f as usize) == Some(own)) { seen(mesh, faces) } else { None }
    };
    for round in 0..8 {
        let laid: Vec<(Vec<u32>, HashSet<u32>, Option<Laid>)> = todo
            .into_par_iter()
            .map(|faces| {
                if let Some(l) = front(&faces) {
                    return (faces, HashSet::new(), Some(l));
                }
                let cuts = open_up(edges, &faces, &is_seam);
                let lay = |c: &HashSet<u32>| lay_flat(mesh, edges, &faces, |e| is_seam[e as usize] || c.contains(&e));
                if let Some(c) = join_rims(mesh, edges, &faces, &is_seam) {
                    let l = lay(&c);
                    return (faces, c, l);
                }
                let laid = cuts.as_ref().and_then(lay);
                (faces, cuts.unwrap_or_default(), laid)
            })
            .collect();
        todo = Vec::new();
        for (faces, cuts, laid) in laid {
            let good = |most: f32| laid.as_ref().is_some_and(|l| l.flips == 0 && l.stretch <= most);
            let tube = if good(settings.stretch) { None } else { tube(mesh, edges, &faces, &normal, may_cut) };
            // A bent tube may stretch more: one straight strip is worth it.
            let is_tube =
                tube.as_ref().is_some_and(|t| t.len() == faces.len()) || faces.iter().any(|f| rods.contains(f));
            // And a few quads by themselves are not worth cutting up further.
            let good = good(match (is_tube, faces.len() < 9) {
                (_, true) => settings.stretch.max(0.5),
                (true, _) => settings.stretch.max(0.3),
                _ => settings.stretch,
            });
            // One that is closed all around opens up in rags, so it is always taken apart.
            let is_closed = !faces
                .iter()
                .flat_map(|&f| edges.of_face[f as usize])
                .any(|e| e != NONE && (is_seam[e as usize] || edges.faces[e as usize][1] == NONE));
            let is_over = good && !is_closed && laid.as_ref().is_some_and(|l| folds_over(mesh, &faces, &l.at));
            let is_good = good && !is_closed && !is_over;
            let ends = if is_closed || (!is_good && !is_tube) { rod(mesh, edges, &faces, &normal) } else { None };
            let parts = if (is_good && ends.is_none()) || faces.len() < 2 || (round > 5 && laid.is_some()) {
                vec![]
            } else if let Some(ends) = ends {
                rods.extend(ends.last().and_then(|r| r.first()));
                ends
            } else if let Some(tube) = tube.filter(|t| t.len() < faces.len()) {
                let own: HashSet<u32> = tube.iter().copied().collect();
                let rest: Vec<u32> = faces.iter().copied().filter(|f| !own.contains(f)).collect();
                let mut parts = pieces(&rest, edges, |e, _, _| !is_seam[e as usize]);
                parts.push(tube);
                parts
            } else {
                split(mesh, edges, &faces, &normal, &on_line, may_cut)
            };
            if parts.len() < 2 {
                cuts.iter().filter(|e| !lies_together(mesh, edges, &faces, laid.as_ref(), **e)).for_each(|&e| {
                    is_seam[e as usize] = true;
                });
                let laid = laid.or_else(|| lay_flat(mesh, edges, &faces, |e| is_seam[e as usize]));
                done.push((faces.clone(), laid.unwrap_or_else(|| Laid::empty(faces.len()))));
                continue;
            }
            let mut part = HashMap::new();
            for (i, p) in parts.iter().enumerate() {
                p.iter().for_each(|&f| {
                    part.insert(f, i);
                });
            }
            for &f in &faces {
                for &e in edges.of_face[f as usize].iter().filter(|e| **e != NONE) {
                    let [a, b] = edges.faces[e as usize];
                    if part.contains_key(&a) && part.contains_key(&b) && part[&a] != part[&b] {
                        is_seam[e as usize] = true;
                    }
                }
            }
            todo.extend(parts);
        }
        if todo.is_empty() {
            break;
        }
    }
    for faces in todo {
        let laid = lay_flat(mesh, edges, &faces, |e| is_seam[e as usize]).unwrap_or_else(|| Laid::empty(faces.len()));
        done.push((faces, laid));
    }
    give_away_crumbs(mesh, edges, &mut is_seam, &held, &normal, &mut done);
    // A strip longer than the square is wide would make everything small.
    let area: f32 = (0..mesh.faces.len()).map(|f| mesh.area_normal(f).length() / 2.0).sum();
    let most = area.sqrt() * 1.05;
    let mut cut = Vec::with_capacity(done.len());
    for (faces, laid) in done {
        let middles: Vec<Vec2> = faces
            .iter()
            .zip(&laid.at)
            .map(|(&f, at)| {
                let n = QuadMesh::corners(&mesh.faces[f as usize]).len();
                at[..n].iter().sum::<Vec2>() / n as f32
            })
            .collect();
        let middle = middles.iter().sum::<Vec2>() / middles.len().max(1) as f32;
        let tip = middles.iter().copied().max_by(|a, b| a.distance(middle).total_cmp(&b.distance(middle)));
        let along = (tip.unwrap_or(middle) - middle).normalize_or(Vec2::X);
        let (low, high) = middles
            .iter()
            .map(|p| p.dot(along))
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
        let wide = middles.iter().map(|p| (*p - middle).perp_dot(along).abs()).fold(0.0, f32::max) * 2.0;
        let is_strip = wide < (high - low) * 0.4;
        let count = if is_strip { ((high - low) / most).ceil().max(1.0) as usize } else { 1 };
        if count < 2 || !settings.marks.is_empty() && faces.len() < 4 {
            cut.push((faces, laid));
            continue;
        }
        let side = |p: &Vec2| (((p.dot(along) - low) / (high - low) * count as f32) as usize).min(count - 1);
        let own: HashMap<u32, usize> = faces.iter().zip(&middles).map(|(f, p)| (*f, side(p))).collect();
        let goals: Vec<f32> = (1..count).map(|i| low + (high - low) * i as f32 / count as f32).collect();
        let how_far: HashMap<u32, f32> = faces.iter().zip(&middles).map(|(f, p)| (*f, p.dot(along))).collect();
        let own = across(mesh, edges, &is_seam, &how_far, &goals, (high - low) * 0.12).unwrap_or(own);
        let at: HashMap<u32, [Vec2; 4]> = faces.iter().copied().zip(laid.at.iter().copied()).collect();
        for part in pieces(&faces, edges, |e, f, g| own[&f] == own[&g] && !is_seam[e as usize]) {
            let laid = Laid { at: part.iter().map(|f| at[f]).collect(), ..laid };
            cut.push((part, laid));
        }
        for &e in faces.iter().flat_map(|&f| &edges.of_face[f as usize]).filter(|e| **e != NONE) {
            let [a, b] = edges.faces[e as usize];
            if own.get(&a).zip(own.get(&b)).is_some_and(|(x, y)| x != y) {
                is_seam[e as usize] = true;
            }
        }
    }
    let (charts, flat) = cut.into_iter().map(|(f, l)| (f, l.at)).unzip();
    (is_seam, charts, flat)
}

/// An edge that turns a little less than those before and after it on the same line is a seam as well.
fn close_gaps(edges: &Edges, is_seam: &mut [bool], held: &HashMap<u32, bool>, normal: &[Vec3]) {
    let mut around: HashMap<u32, Vec<u32>> = HashMap::new();
    for e in (0..is_seam.len() as u32).filter(|e| is_seam[*e as usize]) {
        edges.ends[e as usize].iter().for_each(|&v| around.entry(v).or_default().push(e));
    }
    let gaps: Vec<usize> = (0..is_seam.len())
        .filter(|&e| {
            let own = edges.faces[e];
            let goes_on = |v: &u32| {
                let near = around.get(v).into_iter().flatten();
                near.into_iter().any(|&o| !edges.faces[o as usize].iter().any(|f| *f != NONE && own.contains(f)))
            };
            !is_seam[e]
                && !held.contains_key(&(e as u32))
                && normal[own[0] as usize].dot(normal[own[1] as usize]) < 0.85
                && edges.ends[e].iter().all(goes_on)
        })
        .collect();
    gaps.into_iter().for_each(|e| is_seam[e] = true);
}

/// Islands of a few quads grow together with a neighbour when that still lies flat.
fn give_away_crumbs(
    mesh: &QuadMesh,
    edges: &Edges,
    is_seam: &mut [bool],
    held: &HashMap<u32, bool>,
    normal: &[Vec3],
    done: &mut Vec<(Vec<u32>, Laid)>,
) {
    let mut own: HashMap<u32, usize> =
        done.iter().enumerate().flat_map(|(i, d)| d.0.iter().map(move |f| (*f, i))).collect();
    let mut small: Vec<usize> = (0..done.len()).filter(|&i| done[i].0.len() < 6).collect();
    small.sort_by_key(|&i| done[i].0.len());
    for i in small {
        let mut ways: HashMap<usize, (f32, Vec<u32>)> = HashMap::new();
        for &e in done[i].0.iter().flat_map(|&f| &edges.of_face[f as usize]).filter(|e| **e != NONE) {
            let [f, g] = edges.faces[e as usize];
            if g == NONE || held.get(&e) == Some(&true) || own[&f] == own[&g] {
                continue;
            }
            let to = if own[&f] == i { own[&g] } else { own[&f] };
            let turn = normal[f as usize].dot(normal[g as usize]);
            let way = ways.entry(to).or_insert((0.0, Vec::new()));
            way.0 += turn;
            way.1.push(e);
        }
        let mut ways: Vec<(usize, (f32, Vec<u32>))> = ways.into_iter().collect();
        ways.sort_by(|a, b| b.1.0.total_cmp(&a.1.0).then(a.0.cmp(&b.0)));
        for (to, (_, mut over)) in ways {
            let faces: Vec<u32> = done[to].0.iter().chain(&done[i].0).copied().collect();
            // All of the border between them, or else only the flattest edge.
            over.sort_by(|a, b| {
                let turn = |e: &u32| {
                    let [f, g] = edges.faces[*e as usize];
                    normal[f as usize].dot(normal[g as usize])
                };
                turn(b).total_cmp(&turn(a))
            });
            let most = done[to].1.stretch.max(0.25);
            let fits = [over.len(), 1].into_iter().find_map(|n| {
                let open = &over[..n];
                let laid = lay_flat(mesh, edges, &faces, |e| is_seam[e as usize] && !open.contains(&e))?;
                (laid.flips == 0 && laid.stretch <= most).then_some((n, laid))
            });
            if let Some((n, laid)) = fits {
                over[..n].iter().for_each(|&e| is_seam[e as usize] = false);
                done[i].0.iter().for_each(|&f| {
                    own.insert(f, to);
                });
                done[to] = (faces, laid);
                done[i].0.clear();
                break;
            }
        }
    }
    done.retain(|d| !d.0.is_empty());
}

/// Cuts a piece along whole lines of edges near these places. The number of the part for every face.
fn across(
    mesh: &QuadMesh,
    edges: &Edges,
    is_seam: &[bool],
    how_far: &HashMap<u32, f32>,
    goals: &[f32],
    room: f32,
) -> Option<HashMap<u32, usize>> {
    let faces: Vec<u32> = how_far.keys().copied().collect();
    let place = |e: u32| {
        let [a, b] = edges.faces[e as usize];
        Some((how_far.get(&a)? + how_far.get(&b)?) / 2.0)
    };
    let mut all: Vec<u32> = faces.iter().flat_map(|f| edges.of_face[*f as usize]).filter(|e| *e != NONE).collect();
    all.sort_unstable();
    all.dedup();
    let mut cut: HashSet<u32> = HashSet::new();
    for &goal in goals {
        let mut tried: HashSet<u32> = HashSet::new();
        let mut best: Option<(f32, Vec<u32>)> = None;
        for &e in &all {
            if is_seam[e as usize] || tried.contains(&e) || place(e).is_none_or(|p| (p - goal).abs() > room) {
                continue;
            }
            let line: Vec<u32> = line_or_as_far(mesh, edges, e).into_iter().filter(|e| place(*e).is_some()).collect();
            tried.extend(&line);
            let off = line.iter().filter_map(|e| place(*e)).map(|p| (p - goal).abs()).fold(0.0, f32::max);
            if off < room * 2.0 && best.as_ref().is_none_or(|b| off < b.0) {
                let cuts: HashSet<u32> = line.iter().copied().collect();
                let parts = pieces(&faces, edges, |e, _, _| !is_seam[e as usize] && !cuts.contains(&e));
                if parts.len() == 2 && parts.iter().all(|p| p.len() * 5 * goals.len() > faces.len()) {
                    best = Some((off, line));
                }
            }
        }
        cut.extend(best?.1);
    }
    let parts = pieces(&faces, edges, |e, _, _| !is_seam[e as usize] && !cut.contains(&e));
    Some(parts.iter().enumerate().flat_map(|(i, p)| p.iter().map(move |f| (*f, i))).collect())
}

/// A cut that did not need to open is no seam.
fn lies_together(mesh: &QuadMesh, edges: &Edges, faces: &[u32], laid: Option<&Laid>, e: u32) -> bool {
    let Some(laid) = laid else { return false };
    let at = |g: u32, v: u32| {
        let i = faces.iter().position(|f| *f == g)?;
        laid.at[i].get(mesh.faces[g as usize].iter().position(|x| *x == v)?).copied()
    };
    let [f, g] = edges.faces[e as usize];
    let [a, b] = edges.ends[e as usize];
    let long = mesh.points[a as usize].distance(mesh.points[b as usize]);
    [a, b].iter().all(|&v| at(f, v).zip(at(g, v)).is_some_and(|(p, q)| p.distance(q) < long * 2e-3))
}

/// Pieces of a quad or two that sharp turns have cut out go back to a neighbour.
fn join_crumbs(mesh: &QuadMesh, edges: &Edges, is_seam: &mut [bool], held: &HashMap<u32, bool>, normal: &[Vec3]) {
    let area = |f: u32| mesh.area_normal(f as usize).length();
    let usual = (0..mesh.faces.len() as u32).map(area).sum::<f32>() / mesh.faces.len().max(1) as f32;
    for _ in 0..3 {
        let mut any = false;
        for faces in charts_of(mesh, edges, is_seam) {
            if faces.len() > 3 || faces.iter().map(|f| area(*f)).sum::<f32>() > usual * 1.5 {
                continue;
            }
            // The side where it turns the least.
            let turn = |e: u32| {
                let [f, g] = edges.faces[e as usize];
                normal[f as usize].dot(normal[g as usize])
            };
            let sides = faces.iter().flat_map(|&f| edges.of_face[f as usize]).filter(|&e| {
                e != NONE && is_seam[e as usize] && edges.faces[e as usize][1] != NONE && held.get(&e) != Some(&true)
            });
            if let Some(e) = sides.filter(|e| turn(*e) > 0.1).max_by(|a, b| turn(*a).total_cmp(&turn(*b))) {
                is_seam[e as usize] = false;
                any = true;
            }
        }
        if !any {
            break;
        }
    }
}

/// The line of edges through this one, or as far as it goes before a point that is not regular.
pub fn line_or_as_far(mesh: &QuadMesh, edges: &Edges, e: u32) -> Vec<u32> {
    if let Some(all) = line(mesh, edges, e) {
        return all;
    }
    let mut around: HashMap<u32, Vec<u32>> = HashMap::new();
    for (i, ends) in edges.ends.iter().enumerate() {
        ends.iter().for_each(|&p| around.entry(p).or_default().push(i as u32));
    }
    let mut out = vec![e];
    for end in 0..2 {
        let (mut edge, mut point) = (e, edges.ends[e as usize][end]);
        while let Some(near) = around.get(&point).filter(|n| n.len() == 4) {
            let own = edges.faces[edge as usize];
            let next = near.iter().find(|&&n| n != edge && !edges.faces[n as usize].iter().any(|f| own.contains(f)));
            let Some(&next) = next.filter(|n| !out.contains(n)) else { break };
            out.push(next);
            let [a, b] = edges.ends[next as usize];
            (edge, point) = (next, if a == point { b } else { a });
        }
    }
    out
}

/// Cuts that let a piece lie flat when it is a tube, a ball or has holes. None when there is nothing to do it with.
fn open_up(edges: &Edges, faces: &[u32], is_seam: &[bool]) -> Option<HashSet<u32>> {
    let inside: HashSet<u32> = faces.iter().copied().collect();
    // A tree through all faces; every edge it does not cross is a cut, until the loose ends are taken away.
    let mut cut: HashSet<u32> = faces
        .iter()
        .flat_map(|&f| edges.of_face[f as usize])
        .filter(|&e| {
            e != NONE
                && !is_seam[e as usize]
                && edges.faces[e as usize].iter().all(|f| *f != NONE && inside.contains(f))
        })
        .collect();
    let (mut seen, mut queue) = (HashSet::from([faces[0]]), VecDeque::from([faces[0]]));
    while let Some(f) = queue.pop_front() {
        for &e in edges.of_face[f as usize].iter().filter(|e| **e != NONE) {
            let [a, b] = edges.faces[e as usize];
            let g = if a == f { b } else { a };
            if cut.contains(&e) && !seen.contains(&g) {
                seen.insert(g);
                cut.remove(&e);
                queue.push_back(g);
            }
        }
    }
    let mut at: HashMap<u32, Vec<u32>> = HashMap::new();
    for &e in &cut {
        edges.ends[e as usize].iter().for_each(|&v| at.entry(v).or_default().push(e));
    }
    let rim: HashSet<u32> = faces
        .iter()
        .flat_map(|&f| edges.of_face[f as usize])
        .filter(|&e| {
            e != NONE
                && (is_seam[e as usize] || edges.faces[e as usize].iter().any(|f| *f == NONE || !inside.contains(f)))
        })
        .flat_map(|e| edges.ends[e as usize])
        .collect();
    let mut ends: Vec<u32> = at.iter().filter(|(v, l)| l.len() == 1 && !rim.contains(v)).map(|(v, _)| *v).collect();
    while let Some(v) = ends.pop() {
        let Some(e) = at.get(&v).and_then(|l| l.iter().find(|e| cut.contains(e))).copied() else { continue };
        cut.remove(&e);
        let [a, b] = edges.ends[e as usize];
        let o = if a == v { b } else { a };
        let left = at.get(&o).map_or(0, |l| l.iter().filter(|e| cut.contains(e)).count());
        if left == 1 && !rim.contains(&o) {
            ends.push(o);
        }
    }
    if cut.is_empty() {
        // A closed piece without a cut is a ball: it must be opened somewhere.
        return if rim.is_empty() { None } else { Some(cut) };
    }
    Some(cut)
}

/// The shortest cuts that join all the rims of a piece, so that it can lie flat. None when it has a handle of its own,
/// as a ring does: then the tree has to do it.
fn join_rims(mesh: &QuadMesh, edges: &Edges, faces: &[u32], is_seam: &[bool]) -> Option<HashSet<u32>> {
    let inside: HashSet<u32> = faces.iter().copied().collect();
    let mut near: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
    let mut rims: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut all: HashSet<u32> = HashSet::new();
    let mut open_ends: Vec<u32> = Vec::new();
    for &e in faces.iter().flat_map(|&f| &edges.of_face[f as usize]).filter(|e| **e != NONE) {
        if !all.insert(e) {
            continue;
        }
        let [a, b] = edges.ends[e as usize];
        let on_rim = is_seam[e as usize] || edges.faces[e as usize].iter().any(|g| !inside.contains(g));
        if edges.faces[e as usize].iter().any(|g| !inside.contains(g)) {
            open_ends.push(a);
        }
        if on_rim {
            rims.entry(a).or_default().push(b);
            rims.entry(b).or_default().push(a);
        } else {
            near.entry(a).or_default().push((b, e));
            near.entry(b).or_default().push((a, e));
        }
    }
    let mut group: HashMap<u32, usize> = HashMap::new();
    let mut starts: Vec<u32> = rims.keys().copied().collect();
    starts.sort_unstable();
    let mut count = 0;
    for start in starts {
        if group.contains_key(&start) {
            continue;
        }
        let mut todo = vec![start];
        while let Some(v) = todo.pop() {
            if group.insert(v, count).is_none() {
                todo.extend(rims.get(&v).into_iter().flatten().filter(|o| !group.contains_key(*o)));
            }
        }
        count += 1;
    }
    let points: HashSet<u32> = all.iter().flat_map(|&e| edges.ends[e as usize]).collect();
    let round = points.len() as i64 - all.len() as i64 + faces.len() as i64;
    // Of a ball with holes: two, less one for each hole. Cuts that lie inside the piece are no holes.
    let holes: HashSet<usize> = open_ends.iter().filter_map(|v| group.get(v).copied()).collect();
    if count == 0 || round + (holes.len() as i64) < 2 {
        return None;
    }
    let length = |e: u32| {
        let [a, b] = edges.ends[e as usize].map(|v| mesh.points[v as usize]);
        a.distance(b)
    };
    let mut out = HashSet::new();
    let mut joined: HashSet<usize> = HashSet::from([0]);
    while joined.len() < count {
        // By the point and the edge it was reached over, since going straight on is worth something.
        let mut best: HashMap<(u32, u32), (f32, u32)> = HashMap::new();
        let mut open = std::collections::BinaryHeap::new();
        let key = |far: f32| std::cmp::Reverse((far * 1e6) as u64);
        let mut from: Vec<u32> = group.iter().filter(|(_, g)| joined.contains(g)).map(|(v, _)| *v).collect();
        from.sort_unstable();
        for v in from {
            best.insert((v, NONE), (0.0, NONE));
            open.push((key(0.0), (v, NONE)));
        }
        let mut found = None;
        while let Some((_, (v, came))) = open.pop() {
            if group.get(&v).is_some_and(|g| !joined.contains(g)) {
                found = Some((v, came));
                break;
            }
            let far = best[&(v, came)].0;
            for &(o, e) in near.get(&v).into_iter().flatten() {
                let turns = came != NONE
                    && edges.faces[came as usize].iter().any(|f| *f != NONE && edges.faces[e as usize].contains(f));
                let next = far + length(e) * if turns { 3.0 } else { 1.0 };
                if e != came && best.get(&(o, e)).is_none_or(|b| next < b.0) {
                    best.insert((o, e), (next, came));
                    open.push((key(next), (o, e)));
                }
            }
        }
        let (end, last) = found?;
        joined.insert(*group.get(&end)?);
        let (mut now, mut came) = (end, last);
        while came != NONE {
            let e = came;
            came = best[&(now, e)].1;
            out.insert(e);
            let [a, b] = edges.ends[e as usize];
            // What is cut now is a rim too.
            group.entry(now).or_insert(0);
            now = if a == now { b } else { a };
        }
    }
    Some(out)
}

/// The edges on the lines that go straight on from every point where not four quads meet.
fn lines_from_odd(mesh: &QuadMesh, edges: &Edges) -> Vec<bool> {
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); mesh.points.len()];
    let mut is_rim = vec![false; mesh.points.len()];
    for (e, ends) in edges.ends.iter().enumerate() {
        for &v in ends {
            around[v as usize].push(e as u32);
            is_rim[v as usize] |= edges.faces[e][1] == NONE;
        }
    }
    let mut out = vec![false; edges.ends.len()];
    for v in (0..mesh.points.len()).filter(|&v| around[v].len() != if is_rim[v] { 3 } else { 4 }) {
        for &first in &around[v] {
            let (mut edge, mut at) = (first, v as u32);
            for _ in 0..edges.ends.len() {
                out[edge as usize] = true;
                let [a, b] = edges.ends[edge as usize];
                at = if a == at { b } else { a };
                if is_rim[at as usize] || around[at as usize].len() != 4 {
                    break;
                }
                let own = edges.faces[edge as usize];
                let next =
                    around[at as usize].iter().find(|&&n| !edges.faces[n as usize].iter().any(|f| own.contains(f)));
                let Some(&next) = next else { break };
                edge = next;
            }
        }
    }
    out
}

/// Two or more pieces that each look more one way.
fn split(
    mesh: &QuadMesh,
    edges: &Edges,
    faces: &[u32],
    normal: &[Vec3],
    on_line: &[bool],
    may_cut: impl Fn(u32) -> bool,
) -> Vec<Vec<u32>> {
    let bends = |patch: &Vec<u32>| {
        let mean = patch.iter().map(|&f| normal[f as usize]).sum::<Vec3>().normalize_or_zero();
        patch.iter().any(|&f| normal[f as usize].dot(mean) < 0.4)
    };
    let patches: Vec<HashSet<u32>> = pieces(faces, edges, |e, _, _| !on_line[e as usize])
        .into_iter()
        .filter(|p| p.len() > 1 && !bends(p))
        .map(|p| p.into_iter().collect())
        .collect();
    let axes = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
    let sorted = |centers: &[Vec3]| -> Vec<Vec<u32>> {
        let nearest =
            |n: Vec3| (0..centers.len()).max_by(|a, b| n.dot(centers[*a]).total_cmp(&n.dot(centers[*b]))).unwrap_or(0);
        let mut own: HashMap<u32, usize> = faces.iter().map(|&f| (f, nearest(normal[f as usize]))).collect();
        // Straight borders: a face goes with most of its neighbours when it is about as good there.
        for _ in 0..8 {
            let before = own.clone();
            for &f in faces {
                let mut votes = vec![0.0f32; centers.len()];
                for (k, c) in centers.iter().enumerate() {
                    votes[k] += normal[f as usize].dot(*c) * 3.0;
                }
                for &e in edges.of_face[f as usize].iter().filter(|e| **e != NONE) {
                    let [a, b] = edges.faces[e as usize];
                    let g = if a == f { b } else { a };
                    if let Some(&k) = before.get(&g) {
                        votes[k] += if may_cut(e) { 0.7 } else { 100.0 };
                    }
                }
                let best = (0..votes.len()).max_by(|a, b| votes[*a].total_cmp(&votes[*b])).unwrap_or(0);
                own.insert(f, best);
            }
        }
        // Whole patches go together, so that the seams follow the lines of the quads.
        for _ in 0..8 {
            let before = own.clone();
            for patch in &patches {
                let mut votes = vec![0.0f32; centers.len()];
                for &f in patch {
                    for (k, c) in centers.iter().enumerate() {
                        votes[k] += normal[f as usize].dot(*c) * 3.0;
                    }
                    for &e in edges.of_face[f as usize].iter().filter(|e| **e != NONE) {
                        let [a, b] = edges.faces[e as usize];
                        let g = if a == f { b } else { a };
                        if let Some(&k) = before.get(&g).filter(|_| !patch.contains(&g)) {
                            votes[k] += if may_cut(e) { 0.7 } else { 100.0 };
                        }
                    }
                }
                let best = (0..votes.len()).max_by(|a, b| votes[*a].total_cmp(&votes[*b])).unwrap_or(0);
                patch.iter().for_each(|&f| {
                    own.insert(f, best);
                });
            }
        }
        pieces(faces, edges, |e, f, g| own[&f] == own[&g] || !may_cut(e))
    };
    let mut parts = sorted(&axes);
    if parts.len() < 2 {
        // All about the same way: the two halves that differ the most.
        let mean = faces.iter().map(|&f| normal[f as usize]).sum::<Vec3>().normalize_or(Vec3::Z);
        let far = |from: Vec3| {
            let by = |f: &&u32| normal[**f as usize].dot(from);
            faces.iter().min_by(|a, b| by(a).total_cmp(&by(b))).map_or(from, |&f| normal[f as usize])
        };
        let a = far(mean);
        let b = far(a);
        if a.dot(b) < 0.97 {
            parts = sorted(&[a, b]);
        }
        if parts.len() < 2 {
            // Or simply across the middle.
            let mids: Vec<Vec3> = faces.iter().map(|&f| mesh.center(f as usize)).collect();
            let (low, high) =
                mids.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)));
            let wide = high - low;
            let k = if wide.x > wide.y && wide.x > wide.z {
                0
            } else if wide.y > wide.z {
                1
            } else {
                2
            };
            let side: HashMap<u32, bool> =
                faces.iter().zip(&mids).map(|(&f, p)| (f, p[k] > (low[k] + high[k]) / 2.0)).collect();
            parts = pieces(faces, edges, |e, f, g| side[&f] == side[&g] || !may_cut(e));
        }
    }
    // Crumbs go with the largest neighbour.
    let least = (faces.len() / 25).clamp(2, 12);
    while parts.len() > 2 {
        let Some(i) = (0..parts.len()).filter(|&i| parts[i].len() <= least).min_by_key(|&i| parts[i].len()) else {
            break;
        };
        let small = parts.swap_remove(i);
        let mut touch: HashMap<usize, usize> = HashMap::new();
        for &f in &small {
            for &e in edges.of_face[f as usize].iter().filter(|e| **e != NONE) {
                for g in edges.faces[e as usize] {
                    if let Some(k) = parts.iter().position(|p| p.contains(&g)) {
                        *touch.entry(k).or_default() += 1;
                    }
                }
            }
        }
        match touch.into_iter().max_by_key(|&(k, n)| (n, k)) {
            Some((k, _)) => parts[k].extend(small),
            None => {
                parts.push(small);
                break;
            }
        }
    }
    parts
}
