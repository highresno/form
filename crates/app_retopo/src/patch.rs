//! A hole with a known rim, filled with quads.

use app_mesh::{Bvh, NONE};
use glam::Vec3;

/// New points and the faces with them.
pub type Patch = (Vec<Vec3>, Vec<[u32; 4]>);

/// `rim`: once around. The faces number the rim first and then the new points. An odd rim gives one triangle.
pub fn patch(rim: &[Vec3], ground: Option<&Bvh>) -> Option<Patch> {
    let n = rim.len();
    if n < 3 {
        return None;
    }
    if n == 3 {
        return Some((Vec::new(), vec![[0, 1, 2, NONE]]));
    }
    let mut faces: Vec<[u32; 4]> = Vec::new();
    let mut ring: Vec<u32> = (0..n as u32).collect();
    if n % 2 == 1 {
        // The sharpest corner is cut off.
        let turn = turns(rim);
        let i = (0..n).max_by(|a, b| turn[*a].total_cmp(&turn[*b]))?;
        faces.push([ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n], NONE]);
        ring.remove(i);
    }
    let at: Vec<Vec3> = ring.iter().map(|i| rim[*i as usize]).collect();
    let (start, wide) = corners(&at)?;
    let (points, own) = grid(&at, start, wide, ground)?;
    let to = |i: u32| {
        let i = i as usize;
        if i < ring.len() { ring[i] } else { (i - ring.len() + rim.len()) as u32 }
    };
    faces.extend(own.iter().map(|f| f.map(to)));
    Some((points, faces))
}

/// A grid inside a rim with an even number of points: its first corner, and how many quads it is wide.
pub fn grid(at: &[Vec3], start: usize, wide: usize, ground: Option<&Bvh>) -> Option<Patch> {
    let n = at.len();
    let tall = (n / 2).checked_sub(wide).filter(|t| *t > 0 && wide > 0 && n.is_multiple_of(2))?;
    let mut faces = Vec::new();
    let side = |i: usize| (start + i) % n;
    // Two sides from corner to corner, and the two across.
    let low = |x: usize| side(x);
    let right = |y: usize| side(wide + y);
    let high = |x: usize| side(wide + tall + (wide - x));
    let left = |y: usize| side((n - y) % n);
    let mut points = Vec::new();
    let mut number = vec![0u32; (wide + 1) * (tall + 1)];
    for y in 0..=tall {
        for x in 0..=wide {
            let on_rim = match (x, y) {
                (x, 0) => Some(low(x)),
                (x, y) if x == wide => Some(right(y)),
                (x, y) if y == tall => Some(high(x)),
                (0, y) => Some(left(y)),
                _ => None,
            };
            number[y * (wide + 1) + x] = on_rim.map_or_else(
                || {
                    let (u, v) = (x as f32 / wide as f32, y as f32 / tall as f32);
                    let across = at[left(y)].lerp(at[right(y)], u) + at[low(x)].lerp(at[high(x)], v);
                    let corners = at[low(0)].lerp(at[low(wide)], u).lerp(at[high(0)].lerp(at[high(wide)], u), v);
                    points.push(across - corners);
                    (n + points.len() - 1) as u32
                },
                |i| i as u32,
            );
        }
    }
    let get = |x: usize, y: usize| number[y * (wide + 1) + x];
    for y in 0..tall {
        for x in 0..wide {
            faces.push([get(x, y), get(x + 1, y), get(x + 1, y + 1), get(x, y + 1)]);
        }
    }
    let land = |p: Vec3| ground.and_then(|g| g.nearest(p)).map_or(p, |n| n.point);
    for _ in 0..8 {
        let place = |i: u32, points: &[Vec3]| {
            let i = i as usize;
            if i < n { at[i] } else { points[i - n] }
        };
        for y in 1..tall {
            for x in 1..wide {
                let near = [get(x - 1, y), get(x + 1, y), get(x, y - 1), get(x, y + 1)];
                let middle = near.iter().map(|i| place(*i, &points)).sum::<Vec3>() / 4.0;
                let i = get(x, y) as usize - n;
                points[i] = land(points[i].lerp(middle, 0.6));
            }
        }
    }
    Some((points, faces))
}

/// How much the rim turns at each point, 0 straight on. Less than nothing: it turns out of the hole.
fn turns(rim: &[Vec3]) -> Vec<f32> {
    let n = rim.len();
    let up = (0..n).map(|i| rim[i].cross(rim[(i + 1) % n])).sum::<Vec3>();
    let one = |i: usize| {
        let (a, b) = (rim[i] - rim[(i + n - 1) % n], rim[(i + 1) % n] - rim[i]);
        let (a, b) = (a.normalize_or_zero(), b.normalize_or_zero());
        let bend = a.dot(b).clamp(-1.0, 1.0).acos();
        if a.cross(b).dot(up) < 0.0 { -bend } else { bend }
    };
    (0..n).map(one).collect()
}

/// Where a grid has its first corner, and how many quads it is wide.
fn corners(rim: &[Vec3]) -> Option<(usize, usize)> {
    let n = rim.len();
    let turn = turns(rim);
    let long = |from: usize, count: usize| -> f32 {
        (0..count).map(|i| rim[(from + i) % n].distance(rim[(from + i + 1) % n])).sum()
    };
    let step = (long(0, n) / n as f32).max(1e-12);
    let mut best = None;
    let mut most = f32::NEG_INFINITY;
    for wide in 1..n / 2 {
        let tall = n / 2 - wide;
        for start in 0..n / 2 {
            let all = [start, start + wide, start + wide + tall, start + 2 * wide + tall];
            let bends: f32 = all.iter().map(|i| turn[i % n].min(1.8)).sum();
            // Sides across from each other should be as long.
            let sides = [long(all[0], wide), long(all[1], tall), long(all[2], wide), long(all[3], tall)];
            let whole = sides.iter().sum::<f32>().max(1e-12);
            let uneven = ((sides[0] - sides[2]).abs() + (sides[1] - sides[3]).abs()) / whole;
            let narrow = 1.0 - wide.min(tall) as f32 / wide.max(tall) as f32;
            // Each quad about as long as it is wide.
            let across = |a: usize, b: usize| rim[a % n].distance(rim[b % n]);
            let up = across(all[0] + wide / 2, all[2] + wide - wide / 2) / (tall as f32 * step);
            let over = across(all[1] + tall / 2, all[3] + tall - tall / 2) / (wide as f32 * step);
            let drawn = up.max(1e-6).ln().max(0.0) + over.max(1e-6).ln().max(0.0);
            let score = bends - uneven * 3.0 - narrow * 0.4 - drawn * 2.5;
            if score > most {
                (most, best) = (score, Some((start, wide)));
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;
    use std::collections::HashSet;

    fn is_whole(rim: usize, faces: &[[u32; 4]]) {
        let sides = |f: &[u32; 4]| {
            let n = if f[3] == NONE { 3 } else { 4 };
            let f = *f;
            (0..n).map(move |i| (f[i], f[(i + 1) % n]))
        };
        let all: HashSet<(u32, u32)> = faces.iter().flat_map(sides).collect();
        assert_eq!(all.len(), faces.iter().flat_map(sides).count());
        let open: Vec<_> = all.iter().filter(|(a, b)| !all.contains(&(*b, *a))).collect();
        assert_eq!(open.len(), rim);
        assert!(open.iter().all(|(a, b)| *b == (*a + 1) % rim as u32));
    }

    #[test]
    fn a_round_hole_is_filled_with_quads_alone() {
        for n in [4, 6, 8, 12, 16, 26] {
            let at = |i: usize| std::f32::consts::TAU * i as f32 / n as f32;
            let rim: Vec<Vec3> = (0..n).map(|i| vec3(at(i).cos(), at(i).sin(), 0.0)).collect();
            let (points, faces) = patch(&rim, None).unwrap();
            assert!(faces.iter().all(|f| f[3] != NONE), "{n}");
            assert!(points.iter().all(|p| p.length() < 1.0));
            is_whole(n, &faces);
        }
        let rim: Vec<Vec3> = (0..7).map(|i| <Vec3 as Angle>::from_angle(i)).collect();
        let (_, faces) = patch(&rim, None).unwrap();
        assert_eq!(faces.iter().filter(|f| f[3] == NONE).count(), 1);
        is_whole(7, &faces);
    }

    trait Angle {
        fn from_angle(i: i32) -> Vec3;
    }

    impl Angle for Vec3 {
        fn from_angle(i: i32) -> Vec3 {
            let a = std::f32::consts::TAU * i as f32 / 7.0;
            vec3(a.cos(), a.sin(), 0.0)
        }
    }

    #[test]
    fn the_corners_of_a_square_hole_are_the_corners_of_the_grid() {
        let mut rim = Vec::new();
        for i in 0..5 {
            rim.push(vec3(i as f32, 0.0, 0.0));
        }
        rim.extend([vec3(5.0, 0.0, 0.0), vec3(5.0, 1.0, 0.0), vec3(5.0, 2.0, 0.0)]);
        rim.extend((0..5).map(|i| vec3(4.0 - i as f32, 2.0, 0.0)));
        rim.push(vec3(0.0, 1.0, 0.0));
        let (points, faces) = patch(&rim, None).unwrap();
        assert_eq!((points.len(), faces.len()), (4, 10));
        assert!(points.iter().all(|p| (p.y - 1.0).abs() < 1e-4 && (p.x - p.x.round()).abs() < 1e-4));
    }
}
