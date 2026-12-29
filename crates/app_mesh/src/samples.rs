//! Models to try things on: made from formulas, with far more triangles than anyone wants to paint on.

use crate::source::{Raw, Source};
use glam::{Vec2, Vec3, vec2, vec3};
use rayon::prelude::*;
use std::collections::HashMap;

/// Code names. What he sees is in the labels.
pub const SAMPLES: [&str; 2] = ["fuel_can", "field_case"];

type Form = Box<dyn Fn(Vec3) -> f32 + Sync + Send>;

struct Piece {
    name: &'static str,
    low: Vec3,
    high: Vec3,
    form: Form,
}

pub fn sample(code: &str) -> Option<Source> {
    let pieces = match code {
        "fuel_can" => fuel_can(),
        "field_case" => field_case(),
        _ => return None,
    };
    let mut raw = Raw::default();
    for piece in &pieces {
        raw.objects.push((piece.name.to_owned(), raw.triangles.len() as u32));
        skin(piece, &mut raw);
    }
    Some(Source::from_raw(code, raw))
}

fn step(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn round_box(p: Vec3, half: Vec3, r: f32) -> f32 {
    let q = p.abs() - half + r;
    q.max_element().min(0.0) + q.max(Vec3::ZERO).length() - r
}

fn round_box_2d(p: Vec2, half: Vec2, r: f32) -> f32 {
    let q = p.abs() - half + r;
    q.max_element().min(0.0) + q.max(Vec2::ZERO).length() - r
}

fn round_cylinder(p: Vec3, radius: f32, half: f32, r: f32) -> f32 {
    let q = vec2(vec2(p.x, p.y).length() - radius + r, p.z.abs() - half + r);
    q.max_element().min(0.0) + q.max(Vec2::ZERO).length() - r
}

fn on(center: Vec3, half: Vec3, name: &'static str, form: impl Fn(Vec3) -> f32 + Sync + Send + 'static) -> Piece {
    let more = Vec3::splat(0.04);
    Piece { name, low: center - half - more, high: center + half + more, form: Box::new(form) }
}

/// Up, across and down again, along X.
fn handle(name: &'static str, x: [f32; 2], z: [f32; 2], y: f32, r: f32) -> Piece {
    let mid = vec3((x[0] + x[1]) / 2.0, y, (z[0] + z[1]) / 2.0);
    let half = vec3((x[1] - x[0]) / 2.0, 0.0, (z[1] - z[0]) / 2.0);
    let bend = 0.13f32.min((z[1] - z[0]) * 0.8);
    on(mid, half + vec3(r, r, r), name, move |p| {
        let ring = round_box_2d(vec2(p.x - mid.x, p.z - z[1] + 10.0), vec2(half.x, 10.0), bend);
        (vec2(ring, p.y - y).length() - r).max(z[0] - p.z)
    })
}

fn can_body(p: Vec3) -> f32 {
    let mut d = round_box(p, vec3(0.78, 0.36, 1.0), 0.13);
    let side = step(0.2, 0.3, p.y.abs());
    let q = vec2(p.x, p.z + 0.06);
    let frame = round_box_2d(q, vec2(0.55, 0.7), 0.13);
    let pressed = step(0.02, -0.02, frame);
    let a = q.abs();
    let cross =
        (a.x * std::f32::consts::FRAC_1_SQRT_2 * 1.12 - a.y * std::f32::consts::FRAC_1_SQRT_2 * 0.88).abs() - 0.05;
    let raised = step(0.022, -0.022, cross.max(frame + 0.05)).max(step(0.02, -0.02, q.length() - 0.17));
    d += side * (pressed * 0.034 - raised * 0.032 + step(0.016, -0.016, q.length() - 0.1) * 0.022);
    d -= step(0.022, 0.008, p.y.abs()) * 0.013 * step(-1.2, -0.9, p.z);
    d + step(0.012, 0.004, (p.y.abs() - 0.036).abs()) * 0.006
}

fn can_cap(p: Vec3) -> f32 {
    let p = p - vec3(0.5, 0.0, 1.19);
    let flat = vec2(p.x, p.y);
    let rim = step(0.15, 0.19, flat.length()) * step(0.07, 0.045, p.z.abs());
    let mut d = round_cylinder(p, 0.2, 0.085, 0.03) + rim * 0.011 * step(-0.2, 0.5, (p.y.atan2(p.x) * 20.0).cos());
    let top = if p.z > 0.0 { 1.0 } else { 0.0 };
    d += step(0.012, -0.012, (flat.length() - 0.105).abs() - 0.012) * top * 0.012;
    d - step(0.01, -0.01, round_box_2d(flat, vec2(0.075, 0.02), 0.015)) * top * 0.016
}

fn fuel_can() -> Vec<Piece> {
    vec![
        on(Vec3::ZERO, vec3(0.8, 0.38, 1.0), "Body", can_body),
        handle("Handle left", [-0.52, 0.2], [0.9, 1.21], -0.19, 0.05),
        handle("Handle middle", [-0.52, 0.2], [0.9, 1.21], 0.0, 0.05),
        handle("Handle right", [-0.52, 0.2], [0.9, 1.21], 0.19, 0.05),
        on(vec3(0.5, 0.0, 1.03), vec3(0.155, 0.155, 0.1), "Neck", |p| {
            round_cylinder(p - vec3(0.5, 0.0, 1.03), 0.155, 0.1, 0.02)
        }),
        on(vec3(0.5, 0.0, 1.19), vec3(0.2, 0.2, 0.085), "Cap", can_cap),
    ]
}

fn case_base(p: Vec3) -> f32 {
    let q = p + vec3(0.0, 0.0, 0.2);
    let mut d = round_box(q, vec3(1.05, 0.68, 0.36), 0.09);
    let z = step(0.27, 0.22, q.z.abs());
    let rib = |x: f32, every: f32| (((x + every / 2.0).rem_euclid(every)) - every / 2.0).abs() - 0.055;
    let long = step(0.5, 0.62, p.y.abs()) * step(0.93, 0.88, p.x.abs());
    d += long * z * step(-0.016, 0.016, rib(p.x, 0.35)) * 0.03;
    let short = step(0.88, 1.0, p.x.abs()) * step(0.56, 0.5, p.y.abs());
    d + short * z * step(-0.016, 0.016, rib(p.y, 0.32)) * 0.03
}

fn case_lid(p: Vec3) -> f32 {
    let q = p - vec3(0.0, 0.0, 0.34);
    let mut d = round_box(q, vec3(1.08, 0.71, 0.17), 0.08);
    let top = step(0.1, 0.15, q.z);
    let frame = round_box_2d(vec2(q.x, q.y), vec2(0.86, 0.5), 0.1);
    d += top * step(0.016, -0.016, frame) * 0.028;
    d -= top * step(0.016, -0.016, ((p.y.abs() - 0.3).abs() - 0.05).max(frame + 0.05)) * 0.026;
    d + step(0.014, 0.004, (q.z + 0.1).abs()) * 0.014
}

fn case_latch(p: Vec3, x: f32) -> f32 {
    let q = p - vec3(x, -0.72, 0.17);
    let mut d = round_box(q, vec3(0.12, 0.05, 0.2), 0.025);
    let front = if q.y < 0.0 { 1.0 } else { 0.0 };
    d += step(0.008, -0.008, round_box_2d(vec2(q.x, q.z - 0.03), vec2(0.075, 0.1), 0.02)) * front * 0.016;
    d - step(0.01, -0.01, vec2(q.x, q.z + 0.13).length() - 0.028) * front * 0.012
}

fn field_case() -> Vec<Piece> {
    let latch = |name, x| on(vec3(x, -0.72, 0.17), vec3(0.12, 0.06, 0.2), name, move |p| case_latch(p, x));
    vec![
        on(vec3(0.0, 0.0, -0.2), vec3(1.05, 0.68, 0.36), "Base", case_base),
        on(vec3(0.0, 0.0, 0.34), vec3(1.08, 0.71, 0.17), "Lid", case_lid),
        latch("Latch left", -0.55),
        latch("Latch right", 0.55),
        handle("Handle", [-0.32, 0.32], [0.44, 0.68], 0.0, 0.045),
    ]
}

/// One point in every cube the surface goes through, pulled onto the surface.
fn skin(piece: &Piece, raw: &mut Raw) {
    let size = piece.high - piece.low;
    let cube = (size.max_element() / 190.0).max(0.0045);
    let n = (size / cube).ceil().as_uvec3().to_array().map(|x| x as usize + 1);
    let at = |x: usize, y: usize, z: usize| piece.low + vec3(x as f32, y as f32, z as f32) * cube;
    let index = |x: usize, y: usize, z: usize| (z * n[1] + y) * n[0] + x;
    let form = &piece.form;
    let values: Vec<f32> = (0..n[2])
        .into_par_iter()
        .flat_map_iter(|z| (0..n[1]).flat_map(move |y| (0..n[0]).map(move |x| form(at(x, y, z)))))
        .collect();
    let slope = |p: Vec3| {
        let e = 0.0006;
        let d = |a: Vec3| form(p + a * e) - form(p - a * e);
        vec3(d(Vec3::X), d(Vec3::Y), d(Vec3::Z)).normalize_or_zero()
    };
    let cells: Vec<(usize, Vec3, Vec3)> = (0..n[2] - 1)
        .into_par_iter()
        .flat_map_iter(|z| {
            let values = &values;
            (0..n[1] - 1).flat_map(move |y| {
                (0..n[0] - 1).filter_map(move |x| {
                    let v = |i: usize| values[index(x + (i & 1), y + (i >> 1 & 1), z + (i >> 2))];
                    let (mut sum, mut count) = (Vec3::ZERO, 0.0);
                    for a in 0..8usize {
                        for bit in [1, 2, 4] {
                            let b = a | bit;
                            if b != a && (v(a) < 0.0) != (v(b) < 0.0) {
                                let t = v(a) / (v(a) - v(b));
                                let corner = |i: usize| vec3((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32);
                                sum += corner(a).lerp(corner(b), t);
                                count += 1.0;
                            }
                        }
                    }
                    if count == 0.0 {
                        return None;
                    }
                    let start = at(x, y, z) + sum / count * cube;
                    let mut p = start;
                    for _ in 0..3 {
                        p -= slope(p) * form(p).clamp(-cube, cube) * 0.9;
                    }
                    let p = if p.distance(start) < cube { p } else { start };
                    Some((index(x, y, z), p, slope(p)))
                })
            })
        })
        .collect();
    let first = raw.points.len() as u32;
    let mut number: HashMap<usize, u32> = HashMap::with_capacity(cells.len());
    for (i, (cell, p, _)) in cells.iter().enumerate() {
        number.insert(*cell, i as u32);
        raw.points.push(*p);
    }
    let axis = [1, n[0], n[0] * n[1]];
    for z in 1..n[2] - 1 {
        for y in 1..n[1] - 1 {
            for x in 1..n[0] - 1 {
                let i = index(x, y, z);
                for k in 0..3 {
                    let (inside, next) = (values[i] < 0.0, values[i + axis[k]] < 0.0);
                    if inside == next {
                        continue;
                    }
                    let (u, v) = (axis[(k + 1) % 3], axis[(k + 2) % 3]);
                    let corner = |c: usize| number.get(&c).copied();
                    let (Some(a), Some(b), Some(c), Some(d)) =
                        (corner(i - u - v), corner(i - v), corner(i), corner(i - u))
                    else {
                        continue;
                    };
                    let q = if inside { [a, b, c, d] } else { [a, d, c, b] };
                    for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                        raw.triangles.push(t.map(|i| i + first));
                        raw.normals.push(t.map(|i| cells[i as usize].2));
                    }
                }
            }
        }
    }
}
