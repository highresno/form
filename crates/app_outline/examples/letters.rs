//! Lays quads over words and draws them: `letters <family> <style> <words, or an SVG file> <picture> [quads each] [turn] [tilt]`,
//! or `shapes - -` for the simple shapes.
//! `BEVEL`, `DEPTH`, `EDGE`, `ROUNDS`. With `all` as picture it only tells which letters do not come out well.

use app_mesh::{Bvh, QuadMesh};
use app_outline::{Align, Base, Dress, Fonts, Text, dress};
use app_retopo::Settings;
use glam::{Vec3, vec3};

fn env(name: &str, or: f32) -> f32 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or)
}

fn main() {
    env_logger::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let fonts = Fonts::system();
    let text = Text {
        words: args[2].clone(),
        family: args[0].clone(),
        style: args[1].clone(),
        spacing: 0.0,
        leading: 1.2,
        align: Align::Left,
    };
    let found = match args[2].strip_suffix(".svg") {
        Some(_) => std::fs::read(&args[2]).ok().and_then(|b| app_outline::svg("drawing", &b).ok()),
        None if args[0] == "shapes" => {
            let mut all = Vec::new();
            for (k, shape) in app_outline::Drawn::ALL.iter().enumerate() {
                all.extend(app_outline::drawn(shape.code(), shape).into_iter().map(|mut s| {
                    s.at.x += k as f32 * 1.1;
                    s
                }));
            }
            Some(all)
        }
        None => fonts.set(&text),
    };
    let Some(sheets) = found else { return println!("not found") };
    let quads: u32 = args.get(4).and_then(|t| t.parse().ok()).unwrap_or(200);
    let turn: f32 = args.get(5).and_then(|t| t.parse().ok()).unwrap_or(0.0);
    let tilt: f32 = args.get(6).and_then(|t| t.parse().ok()).unwrap_or(0.0);
    let d = Dress {
        depth: env("DEPTH", 0.2),
        bevel: env("BEVEL", 0.015),
        rounds: env("ROUNDS", 3.0) as u32,
        edge: env("EDGE", 0.02),
    };
    let mut all = QuadMesh::default();
    for sheet in sheets {
        let (name, at) = (sheet.name.clone(), sheet.at);
        let clock = std::time::Instant::now();
        let base = Base::new(sheet);
        let made = clock.elapsed();
        let Some(flat) = base.lay(d.inwards(&base), quads, &Settings::default(), &[]) else {
            println!("{name}: FAILED");
            continue;
        };
        let laid = clock.elapsed();
        let mut mesh = if env("FLAT", 0.0) > 0.0 { flat.mesh.clone() } else { dress(&base, &flat, &d) };
        let source = app_outline::source(&base, &d);
        let edges = mesh.edges();
        let open = edges.faces.iter().filter(|f| f[1] == app_mesh::NONE).count();
        let tree = Bvh::new(&source.points, &source.triangles);
        let is_turned = |f: &usize| {
            let near = tree.nearest(mesh.center(*f));
            let own = near.map(|n| app_mesh::triangle_normal(source.corners(n.triangle as usize)));
            own.is_none_or(|n| n.dot(mesh.area_normal(*f)) <= 0.0)
        };
        let folds = (0..mesh.faces.len()).filter(is_turned).count();
        let size = source.size();
        let off = mesh.points.iter().filter_map(|p| tree.nearest(*p)).map(|n| n.distance / size).fold(0.0, f32::max);
        let word = if folds > 0 || open > 0 || off > 0.004 { "LOOK" } else { "ok" };
        println!(
            "{name}: {word} front {} of {quads}, all {}, folds {folds}, open {open}, off {:.2} %, {made:?} {laid:?} {:?}",
            flat.mesh.faces.len(),
            mesh.faces.len(),
            off * 100.0,
            clock.elapsed()
        );
        mesh.points.iter_mut().for_each(|p| *p += vec3(at.x, 0.0, at.y));
        all.append(&mesh);
    }
    if args[3] != "all" {
        draw(&all, &args[3], turn, tilt);
    }
}

fn draw(mesh: &QuadMesh, path: &str, turn: f32, tilt: f32) {
    let (triangles, from) = mesh.triangles();
    let tree = Bvh::new(&mesh.points, &triangles);
    let (low, high) = mesh.points.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)));
    let mid = (low + high) / 2.0;
    let (sin, cos) = turn.to_radians().sin_cos();
    let look = -vec3(sin, -cos, tilt).normalize();
    let right = look.cross(Vec3::Z).normalize();
    let up = right.cross(look);
    let size = (high - low).max_element() * 1.05;
    let wide = env("SIZE", 1600.0) as u32;
    let tall = ((high.z - low.z).max(0.2) / (high.x - low.x).max(0.2) * wide as f32 * 1.1 + 40.0) as u32;
    let picture = image::RgbImage::from_fn(wide, tall.min(1600), |x, y| {
        let one = size / wide as f32;
        let (u, v) = ((x as f32 - wide as f32 / 2.0) * one, (tall.min(1600) as f32 / 2.0 - y as f32) * one);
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
        let near = line.fold(f32::INFINITY, f32::min) / one;
        let light = 0.3 + 0.7 * mesh.area_normal(f).normalize_or_zero().dot(vec3(0.35, -0.6, 0.7).normalize()).max(0.0);
        let base = if c.len() == 3 { [230.0, 90.0, 80.0] } else { [170.0, 170.0, 195.0] };
        let k = (near / 1.2).clamp(0.0, 1.0);
        image::Rgb(base.map(|b| (b * light * k + 20.0 * (1.0 - k)) as u8))
    });
    if let Err(e) = picture.save(path) {
        println!("{e}");
    }
}
