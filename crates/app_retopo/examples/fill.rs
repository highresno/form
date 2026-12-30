//! Lays automatic quads beside ones that are there already and draws both: `fill <sample or file> <quad in % of the size>
//! <picture> [turn]`. `KEEP=x0,x1,y0,y1,z0,z1`: what is kept of a first mesh, as parts of the box; `KEEP2` more of it;
//! `FIRST=<quads>` how fine that one is. `MARK=x,y,z,radius` fills only there. `MIRROR=x`.

use app_mesh::{Bvh, QuadMesh};
use app_retopo::fill::{Added, Job, Mark, fill};
use app_retopo::{Piece, Settings, remesh};
use glam::{Vec3, vec3};

fn numbers(name: &str) -> Vec<f32> {
    std::env::var(name).map_or(vec![], |v| v.split(',').filter_map(|n| n.parse().ok()).collect())
}

fn main() {
    env_logger::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let source = app_mesh::sample(&args[0]).or_else(|| app_mesh::import(std::path::Path::new(&args[0])).ok());
    let Some(source) = source else { return println!("no model") };
    let (size, [low, high]) = (source.size(), source.bounds());
    let quad = args[1].parse::<f32>().unwrap_or(3.0) / 100.0 * size;
    let pieces: Vec<Piece> = (0..source.parts.len()).map(|i| Piece::new(&source, i)).collect();
    let mirrors: Vec<(usize, f32)> =
        std::env::var("MIRROR").map_or(vec![], |m| m.chars().map(|c| ("xyz".find(c).unwrap_or(0), 0.0)).collect());
    let mut mesh = QuadMesh::default();
    let boxes = [numbers("KEEP"), numbers("KEEP2")];
    if boxes[0].len() == 6 {
        let all: Vec<&Piece> = pieces.iter().collect();
        let shares = app_retopo::share(&all, numbers("FIRST").first().map_or(1500, |n| *n as u32));
        for (i, p) in pieces.iter().enumerate() {
            let settings = Settings { quads: shares[i], ..Settings::default() };
            let Some(own) = remesh(p, i as u32, &settings, &[], &mirrors) else { continue };
            let mut kept = QuadMesh { points: own.points.clone(), ..QuadMesh::default() };
            for f in 0..own.faces.len() {
                let at = (own.center(f) - low) / (high - low);
                let is_in = |b: &Vec<f32>| {
                    b.len() == 6 && (0..3).all(|k| at[k] >= b[k * 2] - 1e-3 && at[k] <= b[k * 2 + 1] + 1e-3)
                };
                if boxes.iter().any(is_in) {
                    kept.faces.push(own.faces[f]);
                    kept.part.push(i as u32);
                }
            }
            kept.compact();
            mesh.append(&kept);
        }
    }
    let marks: Vec<Mark> = match numbers("MARK")[..] {
        [x, y, z, r] => {
            let p = low + vec3(x, y, z) * (high - low);
            let near = pieces.iter().filter_map(|q| q.tree.nearest(p)).min_by(|a, b| a.distance.total_cmp(&b.distance));
            vec![Mark { path: vec![near.map_or(p, |n| n.point)], radius: r * size, away: false }]
        }
        _ => vec![],
    };
    let first = mesh.faces.len();
    let mut all = Added::default();
    for (i, p) in pieces.iter().enumerate() {
        let clock = std::time::Instant::now();
        let settings = Settings::default();
        let job = Job {
            part: i as u32,
            marks: &marks,
            is_whole: marks.is_empty(),
            quad,
            settings: &settings,
            steps: &[],
            mirrors: &mirrors,
            near: size * 5e-4,
        };
        let Some(own) = fill(p, &mesh, &job) else {
            println!("{:14} nothing, {:?}", source.parts[i].name, clock.elapsed());
            continue;
        };
        let triangles = own.faces.iter().filter(|f| f[3] == app_mesh::NONE).count();
        println!(
            "{:14} {:5} quads {triangles} triangles, {:?}",
            source.parts[i].name,
            own.faces.len() - triangles,
            clock.elapsed()
        );
        all.join(own, mesh.points.len());
    }
    all.put_on(&mut mesh);
    let (edges, normals) = (mesh.edges(), mesh.point_normals());
    let open = edges.faces.iter().filter(|f| f[1] == app_mesh::NONE).count();
    let folds = (first..mesh.faces.len())
        .filter(|&f| {
            QuadMesh::corners(&mesh.faces[f]).iter().any(|&v| mesh.area_normal(f).dot(normals[v as usize]) < 0.0)
        })
        .count();
    println!("open edges {open}, folds {folds}");
    for (e, _) in edges.ends.iter().zip(&edges.faces).filter(|(_, f)| f[1] == app_mesh::NONE).take(40) {
        log::info!(
            "open at {:.3} {:.3}",
            (mesh.points[e[0] as usize] - low) / (high - low),
            (mesh.points[e[1] as usize] - low) / (high - low)
        );
    }
    draw(&mesh, first, &args[2], args.get(3).and_then(|t| t.parse().ok()).unwrap_or(30.0));
}

fn draw(mesh: &QuadMesh, first: usize, path: &str, turn: f32) {
    let (triangles, from) = mesh.triangles();
    let tree = Bvh::new(&mesh.points, &triangles);
    let (low, high) = mesh.points.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)));
    let (mid, size) = ((low + high) / 2.0, (high - low).length());
    let (sin, cos) = turn.to_radians().sin_cos();
    let look = -vec3(sin * 0.85, -cos * 0.85, 0.5).normalize();
    let right = look.cross(Vec3::Z).normalize();
    let up = right.cross(look);
    let n = numbers("SIZE").first().map_or(900, |n| *n as u32);
    let picture = image::RgbImage::from_fn(n, n, |x, y| {
        let (u, v) = ((x as f32 / n as f32 - 0.5) * size * 0.95, (0.5 - y as f32 / n as f32) * size * 0.95);
        let start = mid + right * u + up * v - look * size * 2.0;
        let Some(hit) = tree.ray(start, look, 1e9) else { return image::Rgb([24, 24, 27]) };
        let f = from[hit.triangle as usize] as usize;
        let p = start + look * hit.distance;
        let c = QuadMesh::corners(&mesh.faces[f]);
        let line = (0..c.len()).map(|i| {
            let (a, b) = (mesh.points[c[i] as usize], mesh.points[c[(i + 1) % c.len()] as usize]);
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-20)).clamp(0.0, 1.0);
            p.distance(a.lerp(b, t))
        });
        let near = line.fold(f32::INFINITY, f32::min) / (size * 0.95 / n as f32);
        let light = 0.35 + 0.65 * mesh.area_normal(f).normalize_or_zero().dot(vec3(0.3, -0.5, 0.8).normalize()).abs();
        let is_back = mesh.area_normal(f).dot(look) > 0.0;
        let base = match (c.len(), f < first) {
            _ if is_back => [90.0, 60.0, 60.0],
            (3, _) => [240.0, 130.0, 50.0],
            (_, true) => [110.0, 150.0, 210.0],
            _ => [185.0, 165.0, 246.0],
        };
        let k = (near / 1.3).clamp(0.0, 1.0);
        image::Rgb(base.map(|b| (b * light * k + 20.0 * (1.0 - k)) as u8))
    });
    if let Err(e) = picture.save(path) {
        println!("{e}");
    }
}
