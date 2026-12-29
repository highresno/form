//! Puts the islands into the square, all at the same scale, turned as they fit best.

use app_mesh::QuadMesh;
use glam::Vec2;

/// Cells along each side while packing.
const N: usize = 384;
const WORDS: usize = N / 64;

struct Shape {
    /// The corners of each face, turned so that the box around them is as small as it gets, from 0 up.
    corners: Vec<Vec<Vec2>>,
    size: Vec2,
}

/// Which cells an island covers, row by row.
struct Mask {
    wide: usize,
    rows: Vec<[u64; WORDS]>,
}

pub fn pack(charts: &[Vec<u32>], flat: Vec<Vec<[Vec2; 4]>>, mesh: &QuadMesh, margin: f32) -> Vec<[Vec2; 4]> {
    let mut out = vec![[Vec2::ZERO; 4]; mesh.faces.len()];
    let shapes: Vec<Shape> = charts
        .iter()
        .zip(&flat)
        .map(|(faces, at)| {
            let corners = faces
                .iter()
                .zip(at)
                .map(|(&f, c)| c[..QuadMesh::corners(&mesh.faces[f as usize]).len()].to_vec())
                .collect();
            upright(corners)
        })
        .collect();
    let area: f32 = shapes.iter().map(area).sum();
    if area <= 0.0 {
        return out;
    }
    let mut order: Vec<usize> = (0..shapes.len()).collect();
    order.sort_by(|a, b| shapes[*b].size.max_element().total_cmp(&shapes[*a].size.max_element()).then(a.cmp(b)));
    let most = shapes.iter().map(|s| s.size.max_element()).fold(0.0, f32::max);
    let (mut low, mut high) = (0.0f32, (1.0 / area.sqrt()).min((1.0 - 2.0 * margin) / most));
    let mut best = None;
    for i in 0..11 {
        let scale = if i == 0 { high } else { (low + high) / 2.0 };
        if let Some(places) = fit(&shapes, &order, scale, margin) {
            best = Some((scale, places));
            low = scale;
            if i == 0 {
                break;
            }
        } else {
            high = scale;
        }
    }
    let Some((scale, places)) = best else { return out };
    for (i, shape) in shapes.iter().enumerate() {
        let (turn, at) = places[i];
        for (&f, corners) in charts[i].iter().zip(&shape.corners) {
            for (k, p) in corners.iter().enumerate() {
                out[f as usize][k] = turned(*p, shape.size, turn) * scale + at;
            }
        }
    }
    out
}

fn area(s: &Shape) -> f32 {
    let one = |c: &Vec<Vec2>| (0..c.len()).map(|i| c[i].perp_dot(c[(i + 1) % c.len()])).sum::<f32>().abs() / 2.0;
    s.corners.iter().map(one).sum()
}

/// So many quarter turns inside its own box.
fn turned(p: Vec2, size: Vec2, turn: u8) -> Vec2 {
    match turn {
        0 => p,
        1 => Vec2::new(size.y - p.y, p.x),
        2 => size - p,
        _ => Vec2::new(p.y, size.x - p.x),
    }
}

/// The turn where most of the border is level or upright, and the box is small.
fn upright(mut corners: Vec<Vec<Vec2>>) -> Shape {
    let key = |p: Vec2| [(p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64];
    let size = corners.iter().flatten().fold(0.0f32, |m, p| m.max(p.abs().max_element())).max(1e-9);
    let mut border: std::collections::HashMap<[[i64; 2]; 2], (Vec2, u32)> = std::collections::HashMap::new();
    for c in &corners {
        for i in 0..c.len() {
            let (p, q) = (c[i], c[(i + 1) % c.len()]);
            let (a, b) = (key(p / size), key(q / size));
            border.entry(if a < b { [a, b] } else { [b, a] }).or_insert((q - p, 0)).1 += 1;
        }
    }
    // One pile for each degree of a quarter turn; the tallest wins.
    let mut piles = [0.0f32; 90];
    let quarter = std::f32::consts::FRAC_PI_2;
    let edges: Vec<(f32, f32)> = border
        .values()
        .filter(|(d, n)| *n == 1 && d.length() > 0.0)
        .map(|(d, _)| (d.y.atan2(d.x).rem_euclid(quarter), d.length()))
        .collect();
    for (a, long) in &edges {
        let at = (a / quarter * 90.0) as usize % 90;
        [(89, 0.6), (0, 1.0), (1, 0.6)].iter().for_each(|(o, w)| piles[(at + o) % 90] += long * w);
    }
    let top = (0..90).max_by(|a, b| piles[*a].total_cmp(&piles[*b])).unwrap_or(0);
    let middle = (top as f32 + 0.5) / 90.0 * quarter;
    let (mut off, mut all) = (0.0, 1e-9);
    for (a, long) in &edges {
        let d = (a - middle + quarter / 2.0).rem_euclid(quarter) - quarter / 2.0;
        if d.abs() < 0.035 {
            off += d * long;
            all += long;
        }
    }
    let first = -(middle + off / all);
    let size_at = |angle: f32| {
        let turn = Vec2::from_angle(angle);
        let (low, high) = corners
            .iter()
            .flatten()
            .fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(a, b), p| (a.min(turn.rotate(*p)), b.max(turn.rotate(*p))));
        (low, high - low)
    };
    let by_box = |angle: f32| {
        let s = size_at(angle).1;
        s.x * s.y
    };
    let smallest = (0..45).map(|i| (i as f32 * 2.0).to_radians()).min_by(|a, b| by_box(*a).total_cmp(&by_box(*b)));
    let angle = smallest.filter(|a| by_box(*a) < by_box(first) * 0.85).unwrap_or(first);
    let (low, size) = size_at(angle);
    let turn = Vec2::from_angle(angle);
    corners.iter_mut().flatten().for_each(|p| *p = turn.rotate(*p) - low);
    Shape { corners, size }
}

fn mask(shape: &Shape, scale: f32, turn: u8, margin: f32) -> Option<Mask> {
    let size = if turn.is_multiple_of(2) { shape.size } else { Vec2::new(shape.size.y, shape.size.x) } * scale;
    let grow = margin / 2.0;
    let cells = ((size + 2.0 * grow) * N as f32).ceil();
    let (wide, tall) = (cells.x as usize + 1, cells.y as usize + 1);
    if wide > N || tall > N {
        return None;
    }
    let mut rows = vec![[0u64; WORDS]; tall];
    for face in &shape.corners {
        let c: Vec<Vec2> = face.iter().map(|p| turned(*p, shape.size, turn) * scale + grow).collect();
        let (low, high) = c.iter().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)));
        let (low, high) = (((low - grow) * N as f32).max(Vec2::ZERO), (high + grow) * N as f32);
        let n = c.len();
        let reach = grow + 0.71 / N as f32;
        for y in low.y as usize..(high.y as usize + 1).min(tall) {
            for x in low.x as usize..(high.x as usize + 1).min(wide) {
                if rows[y][x / 64] >> (x % 64) & 1 == 1 {
                    continue;
                }
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / N as f32;
                let inside = (0..n).all(|i| (c[(i + 1) % n] - c[i]).perp_dot(p - c[i]) >= 0.0);
                let near = || {
                    (0..n).any(|i| {
                        let d = c[(i + 1) % n] - c[i];
                        let t = ((p - c[i]).dot(d) / d.length_squared().max(1e-20)).clamp(0.0, 1.0);
                        p.distance(c[i] + d * t) < reach
                    })
                };
                if inside || near() {
                    rows[y][x / 64] |= 1 << (x % 64);
                }
            }
        }
    }
    Some(Mask { wide, rows })
}

fn shifted(row: &[u64; WORDS], by: usize) -> [u64; WORDS] {
    let (words, bits) = (by / 64, by % 64);
    let mut out = [0; WORDS];
    for i in words..WORDS {
        out[i] = row[i - words] << bits;
        if bits > 0 && i > words {
            out[i] |= row[i - words - 1] >> (64 - bits);
        }
    }
    out
}

fn fit(shapes: &[Shape], order: &[usize], scale: f32, margin: f32) -> Option<Vec<(u8, Vec2)>> {
    let mut taken = [[0u64; WORDS]; N];
    let mut places = vec![(0, Vec2::ZERO); shapes.len()];
    for &i in order {
        let mut best: Option<(usize, usize, usize, u8, Mask)> = None;
        for turn in 0..4 {
            let Some(m) = mask(&shapes[i], scale, turn, margin) else { continue };
            let tall = m.rows.len();
            // The place that ends lowest.
            let most = best.as_ref().map_or(N, |b| b.0 - 1);
            if tall > most {
                continue;
            }
            let ways: Vec<Vec<[u64; WORDS]>> =
                (0..=N - m.wide).map(|x| m.rows.iter().map(|r| shifted(r, x)).collect()).collect();
            'found: for y in 0..=most - tall {
                for (x, rows) in ways.iter().enumerate() {
                    let is_free = rows.iter().zip(&taken[y..]).all(|(a, b)| a.iter().zip(b).all(|(a, b)| a & b == 0));
                    if is_free {
                        best = Some((y + tall, x, y, turn, m));
                        break 'found;
                    }
                }
            }
        }
        let (_, x, y, turn, m) = best?;
        for (row, own) in m.rows.iter().enumerate() {
            let own = shifted(own, x);
            taken[y + row].iter_mut().zip(own).for_each(|(a, b)| *a |= b);
        }
        places[i] = (turn, Vec2::new(x as f32, y as f32) / N as f32 + margin / 2.0);
    }
    Some(places)
}
