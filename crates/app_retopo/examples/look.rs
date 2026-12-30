//! Remeshes a model and draws it: `look <sample or file> <quads> <picture> [turn] [part]`.

use app_mesh::{Bvh, QuadMesh};
use app_retopo::{Piece, Settings, remesh};
use glam::{Vec3, vec3};

fn main() {
    env_logger::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = args[0].clone();
    let source = app_mesh::sample(&name).or_else(|| app_mesh::import(std::path::Path::new(&name)).ok());
    let Some(source) = source else { return println!("no model") };
    let quads: f64 = args[1].parse().unwrap_or(800.0);
    let turn: f32 = args.get(3).and_then(|t| t.parse().ok()).unwrap_or(30.0);
    let only: Option<usize> = args.get(4).and_then(|t| t.parse().ok());
    let pieces: Vec<Piece> = (0..source.parts.len()).map(|i| Piece::new(&source, i)).collect();
    let shares = app_retopo::share(&pieces.iter().collect::<Vec<_>>(), quads as u32);
    let mirrors: Vec<(usize, f32)> =
        std::env::var("MIRROR").map_or(vec![], |m| m.chars().map(|c| ("xyz".find(c).unwrap_or(0), 0.0)).collect());
    let steps: Vec<app_retopo::Step> =
        std::env::var("STEPS").ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let mut mesh = QuadMesh::default();
    for (i, piece) in pieces.iter().enumerate() {
        if only.is_some_and(|o| o != i) {
            continue;
        }
        let own = shares[i];
        let own = if only.is_some() { quads as u32 } else { own };
        let clock = std::time::Instant::now();
        let Some(m) = remesh(
            piece,
            i as u32,
            &Settings { quads: own, sharp: env("SHARP", 35.0), detail: env("DETAIL", 0.25), ..Settings::default() },
            &steps,
            &mirrors,
        ) else {
            println!("part {i} failed");
            continue;
        };
        let edges = m.edges();
        let rim = edges.faces.iter().filter(|f| f[1] == app_mesh::NONE).count();
        let normals = m.point_normals();
        let mut count = vec![0; m.points.len()];
        m.faces.iter().for_each(|f| QuadMesh::corners(f).iter().for_each(|&v| count[v as usize] += 1));
        let odd = count.iter().filter(|c| **c != 4).count();
        let folds = (0..m.faces.len())
            .filter(|&f| {
                QuadMesh::corners(&m.faces[f]).iter().any(|&v| m.area_normal(f).dot(normals[v as usize]) < 0.0)
            })
            .count();
        if std::env::var("RINGS").is_ok() {
            let mut long: Vec<usize> =
                (0..edges.ends.len() as u32).map(|e| app_retopo::steps::ring(&m, &edges, e).0.len()).collect();
            long.sort_unstable();
            println!("quads through an edge: middle {}, longest {}", long[long.len() / 2], long[long.len() - 1]);
        }
        println!(
            "{:14} wanted {own:5} got {:5} quads {:3} triangles, rim {rim}, odd points {odd}, folds {folds}, {:?}",
            source.parts[i].name,
            m.quad_count(),
            m.faces.len() - m.quad_count(),
            clock.elapsed()
        );
        mesh.append(&m);
    }
    draw(&mesh, &args[2], turn);
}

fn draw(mesh: &QuadMesh, path: &str, turn: f32) {
    let (triangles, from) = mesh.triangles();
    let tree = Bvh::new(&mesh.points, &triangles);
    let (low, high) = mesh.points.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)));
    let (mid, size) = ((low + high) / 2.0, (high - low).length());
    let (sin, cos) = turn.to_radians().sin_cos();
    let high_up = env("TILT", 0.5);
    let look = -vec3(sin * 0.85, -cos * 0.85, high_up).normalize();
    let right = look.cross(Vec3::Z).normalize();
    let up = right.cross(look);
    let n = env("SIZE", 900.0) as u32;
    let picture = image::RgbImage::from_fn(n, n, |x, y| {
        let (u, v) = ((x as f32 / n as f32 - 0.5) * size * 0.95, (0.5 - y as f32 / n as f32) * size * 0.95);
        let from_point = mid + right * u + up * v - look * size * 2.0;
        let Some(hit) = tree.ray(from_point, look, 1e9) else { return image::Rgb([24, 24, 27]) };
        let f = from[hit.triangle as usize] as usize;
        let p = from_point + look * hit.distance;
        let c = QuadMesh::corners(&mesh.faces[f]);
        let line = (0..c.len()).map(|i| {
            let (a, b) = (mesh.points[c[i] as usize], mesh.points[c[(i + 1) % c.len()] as usize]);
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-20)).clamp(0.0, 1.0);
            p.distance(a.lerp(b, t))
        });
        let near = line.fold(f32::INFINITY, f32::min) / (size * 0.95 / n as f32);
        let light = 0.35 + 0.65 * mesh.area_normal(f).normalize_or_zero().dot(vec3(0.3, -0.5, 0.8).normalize()).abs();
        let base = if c.len() == 3 { [230.0, 90.0, 80.0] } else { [150.0, 150.0, 170.0] };
        let k = (near / 1.3).clamp(0.0, 1.0);
        image::Rgb(base.map(|b| (b * light * k + 20.0 * (1.0 - k)) as u8))
    });
    if let Err(e) = picture.save(path) {
        println!("{e}");
    }
}
fn env(name: &str, or: f32) -> f32 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or)
}
