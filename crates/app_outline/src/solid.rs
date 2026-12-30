//! From the flat piece to something that stands: front, edge loop, bevel, sides and back.

use crate::inset::{Inset, follow, inset};
use crate::ring::fill;
use crate::sheet::{Base, Flat, folds, lie, stand};
use app_mesh::{QuadMesh, Source};
use glam::{DVec2, Vec3};

/// Everything in the measure of the flat piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dress {
    pub depth: f32,
    pub bevel: f32,
    /// Rows of quads in the bevel.
    pub rounds: u32,
    /// How wide the edge loop is.
    pub edge: f32,
}

/// Where the outline is at each step from the front to the back: how much of the bevel inwards, how deep, and which way
/// it looks: outwards and forwards.
struct Step {
    inwards: f64,
    deep: f64,
    out: f64,
    front: f64,
}

/// The bevel at the front, or none.
fn steps(bevel: f64, rounds: u32) -> Vec<Step> {
    if bevel <= 0.0 {
        return vec![Step { inwards: 0.0, deep: 0.0, out: 1.0, front: 0.0 }];
    }
    let n = rounds.max(1);
    (0..=n)
        .map(|k| {
            let (sin, cos) = (f64::from(k) / f64::from(n) * std::f64::consts::FRAC_PI_2).sin_cos();
            Step { inwards: 1.0 - sin, deep: bevel * (1.0 - cos), out: sin, front: cos }
        })
        .collect()
}

impl Dress {
    /// How far in the quads of the front begin.
    pub fn inwards(&self, base: &Base) -> f32 {
        let (_, bevel, edge) = fit(base, self);
        (bevel + edge) as f32
    }
}

/// The bevel and the edge loop as there is room for them.
fn fit(base: &Base, d: &Dress) -> (f64, f64, f64) {
    let depth = f64::from(d.depth.max(0.0));
    let bevel = if depth > 0.0 { f64::from(d.bevel.max(0.0)).min(base.room * 0.75).min(depth * 0.49) } else { 0.0 };
    let edge = f64::from(d.edge.max(0.0)).min(base.room - bevel).max(base.room * 0.05);
    (depth, if bevel < base.room * 1e-3 { 0.0 } else { bevel }, edge)
}

fn moved(base: &Base, wide: f64) -> Vec<Inset> {
    let own = if wide > 0.0 { inset(&base.lines, wide) } else { None };
    own.unwrap_or_else(|| base.lines.iter().map(Inset::none).collect())
}

/// Quads all over, in one piece.
pub fn dress(base: &Base, flat: &Flat, d: &Dress) -> QuadMesh {
    let (depth, bevel, edge) = fit(base, d);
    let places: Vec<Vec<f64>> = flat.rims.iter().map(|r| r.iter().map(|p| p.1).collect()).collect();
    let go = |to: &[Inset]| -> Vec<Vec<DVec2>> {
        let all = flat.lines.iter().zip(to).zip(&places);
        all.map(|((from, to), at)| {
            let pins: Vec<(f64, f64)> = from.marks.iter().zip(&to.marks).map(|(a, b)| (a.1, b.1)).collect();
            follow(&from.line, &to.line, &pins, at, true)
        })
        .collect()
    };
    let outline = go(&moved(base, 0.0));
    let is_same = (flat.wide - bevel - edge).abs() < flat.wide * 1e-6;
    let inner = if is_same {
        flat.lines.iter().zip(&places).map(|(l, at)| at.iter().map(|p| l.line.at(*p)).collect()).collect()
    } else {
        go(&moved(base, bevel + edge))
    };
    let on_front: Vec<Vec<DVec2>> = if bevel > 0.0 {
        let part = bevel / (bevel + edge);
        let land = |((a, b), own): ((&Vec<DVec2>, &Vec<DVec2>), &Inset)| {
            let to = |(a, b): (&DVec2, &DVec2)| own.line.at(own.line.nearest(a.lerp(*b, part)).0);
            a.iter().zip(b).map(to).collect()
        };
        outline.iter().zip(&inner).zip(&moved(base, bevel)).map(land).collect()
    } else {
        outline.clone()
    };
    let front = pushed_in(flat, &inner);

    let mut out = QuadMesh::default();
    let half = depth as f32 / 2.0;
    let set = |p: Vec3, y: f32| Vec3::new(p.x, y, p.z);
    out.points.extend(front.points.iter().map(|p| set(*p, -half)));
    out.faces.extend_from_slice(&front.faces);
    // The rim of the front, then one row after the other to the rim of the back.
    let mut rows: Vec<Vec<Vec<u32>>> = vec![flat.rims.iter().map(|r| r.iter().map(|p| p.0).collect()).collect()];
    let mut row = |out: &mut QuadMesh, y: f32, part: f64| {
        let ring = |(a, b): (&Vec<DVec2>, &Vec<DVec2>)| {
            let first = out.points.len() as u32;
            out.points.extend(a.iter().zip(b).map(|(a, b)| set(stand(a.lerp(*b, part)), y)));
            (first..out.points.len() as u32).collect()
        };
        rows.push(outline.iter().zip(&on_front).map(ring).collect());
    };
    if depth <= 0.0 {
        row(&mut out, 0.0, 0.0);
    } else {
        let all = steps(bevel, d.rounds);
        all.iter().for_each(|s| row(&mut out, s.deep as f32 - half, s.inwards));
        let gaps: f64 =
            base.lines.iter().map(|l| l.long).sum::<f64>() / places.iter().map(Vec::len).sum::<usize>().max(1) as f64;
        let straight = depth - bevel * 2.0;
        let count = ((straight / gaps.max(1e-9)).round() as usize).clamp(1, 64);
        for k in 1..count {
            row(&mut out, (bevel + straight * k as f64 / count as f64) as f32 - half, 0.0);
        }
        all.iter().rev().for_each(|s| row(&mut out, half - s.deep as f32, s.inwards));
        let first = out.points.len() as u32;
        out.points.extend(front.points.iter().map(|p| set(*p, half)));
        out.faces.extend(front.faces.iter().map(|f| [f[0], f[3], f[2], f[1]].map(|i| i + first)));
        rows.push(flat.rims.iter().map(|r| r.iter().map(|p| p.0 + first).collect()).collect());
    }
    for pair in rows.windows(2) {
        for (a, b) in pair[0].iter().zip(&pair[1]) {
            let n = a.len();
            for k in 0..n {
                let next = (k + 1) % n;
                out.faces.push([a[next], a[k], b[k], b[next]]);
            }
        }
    }
    out.part = vec![0; out.faces.len()];
    out
}

/// The flat quads with their rim moved in to make room; the rest follows as if it were rubber.
fn pushed_in(flat: &Flat, inner: &[Vec<DVec2>]) -> QuadMesh {
    let mesh = &flat.mesh;
    let count = mesh.points.len();
    let mut by = vec![DVec2::ZERO; count];
    let mut is_rim = vec![false; count];
    for (rim, to) in flat.rims.iter().zip(inner) {
        for ((i, _), to) in rim.iter().zip(to) {
            by[*i as usize] = *to - lie(mesh.points[*i as usize]);
            is_rim[*i as usize] = true;
        }
    }
    let mut near: Vec<Vec<u32>> = vec![Vec::new(); count];
    for [a, b] in mesh.edges().ends {
        near[a as usize].push(b);
        near[b as usize].push(a);
    }
    for _ in 0..250 {
        let mut most = 0.0f64;
        for i in (0..count).filter(|i| !is_rim[*i] && !near[*i].is_empty()) {
            let sum: DVec2 = near[i].iter().map(|j| by[*j as usize]).sum();
            let new = sum / near[i].len() as f64;
            most = most.max(new.distance_squared(by[i]));
            // A little too far each time: there sooner.
            let old = by[i];
            by[i] = old + (new - old) * 1.6;
        }
        if most < 1e-14 {
            break;
        }
    }
    let mut out = mesh.clone();
    out.points.iter_mut().zip(&by).for_each(|(p, d)| *p += stand(*d));
    let mut bad = folds(&out);
    let mut now = out.clone();
    for _ in 0..30 {
        if bad == 0 {
            break;
        }
        for i in (0..count).filter(|i| !is_rim[*i] && !near[*i].is_empty()) {
            let sum: Vec3 = near[i].iter().map(|j| now.points[*j as usize]).sum();
            now.points[i] = now.points[i].lerp(sum / near[i].len() as f32, 0.5);
        }
        let own = folds(&now);
        if own < bad {
            (bad, out) = (own, now.clone());
        }
    }
    out
}

/// The same thing with a smooth bevel and exact normals: what the quads are baked from.
pub fn source(base: &Base, d: &Dress) -> Source {
    let (depth, bevel, _) = fit(base, d);
    let own = moved(base, bevel);
    let half = depth as f32 / 2.0;
    let (mut points, mut triangles, mut normals) = (Vec::new(), Vec::new(), Vec::new());
    let set = |p: DVec2, y: f32| Vec3::new(p.x as f32, y, p.y as f32);
    let front: Vec<Vec<DVec2>> = base
        .lines
        .iter()
        .zip(&own)
        .map(
            |(line, own)| {
                if bevel > 0.0 { follow(line, &own.line, &own.marks, &line.far, false) } else { line.points.clone() }
            },
        )
        .collect();
    let rings: Vec<Vec<glam::Vec2>> = front.iter().map(|r| r.iter().map(|p| p.as_vec2()).collect()).collect();
    let (flat, inside) = fill(&rings);
    points.extend(flat.iter().map(|p| Vec3::new(p.x, -half, p.y)));
    triangles.extend_from_slice(&inside);
    normals.extend(inside.iter().map(|_| [Vec3::NEG_Y; 3]));
    let back = points.len() as u32;
    if depth > 0.0 {
        points.extend(flat.iter().map(|p| Vec3::new(p.x, half, p.y)));
        triangles.extend(inside.iter().map(|t| [t[0], t[2], t[1]].map(|i| i + back)));
        normals.extend(inside.iter().map(|_| [Vec3::Y; 3]));
    }
    let mut from = 0u32;
    for (line, front) in base.lines.iter().zip(&front) {
        let n = line.points.len();
        let first = from;
        from += n as u32;
        if depth <= 0.0 {
            continue;
        }
        let steps = steps(bevel, 10);
        // Depth, how far in, outwards, along Y, and the first point of the row.
        let mut rows: Vec<(f64, f64, u32)> = Vec::new();
        for (k, s) in steps.iter().chain(steps.iter().rev()).enumerate() {
            let is_back = k >= steps.len();
            let y = if is_back { half - s.deep as f32 } else { s.deep as f32 - half };
            let is_end = k == 0 || k + 1 == steps.len() * 2;
            let start = if is_end {
                if is_back { back + first } else { first }
            } else {
                points.extend(line.points.iter().zip(front).map(|(a, b)| set(a.lerp(*b, s.inwards), y)));
                (points.len() - n) as u32
            };
            rows.push((s.out, if is_back { s.front } else { -s.front }, start));
        }
        // Away from the inside, on each side of every point.
        let sides: Vec<[DVec2; 2]> = (0..n)
            .map(|i| {
                let (p, q, r) = (line.points[(i + n - 1) % n], line.points[i], line.points[(i + 1) % n]);
                let (a, b) = (-(q - p).normalize_or_zero().perp(), -(r - q).normalize_or_zero().perp());
                if line.is_corner(i) { [a, b] } else { [(a + b).normalize_or_zero(); 2] }
            })
            .collect();
        for pair in rows.windows(2) {
            let ((out_a, y_a, a), (out_b, y_b, b)) = (pair[0], pair[1]);
            for i in 0..n {
                let j = (i + 1) % n;
                let look = |side: DVec2, out: f64, y: f64| {
                    Vec3::new((side.x * out) as f32, y as f32, (side.y * out) as f32).normalize_or_zero()
                };
                let (one, other) = (sides[i][1], sides[j][0]);
                let (i, j) = (i as u32, j as u32);
                let (na, nb) = (look(one, out_a, y_a), look(one, out_b, y_b));
                let (ma, mb) = (look(other, out_a, y_a), look(other, out_b, y_b));
                triangles.push([a + j, a + i, b + i]);
                normals.push([ma, na, nb]);
                triangles.push([a + j, b + i, b + j]);
                normals.push([ma, nb, mb]);
            }
        }
    }
    Source::with_normals(&base.sheet.name, points, triangles, normals)
}
