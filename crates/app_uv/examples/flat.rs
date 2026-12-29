//! Unwraps a sample and draws the map.
use app_mesh::QuadMesh;
use app_retopo::{Piece, remesh};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let source = app_mesh::sample(&args[0]).or_else(|| app_mesh::import(std::path::Path::new(&args[0])).ok());
    let Some(source) = source else { return println!("no model") };
    let pieces: Vec<Piece> = (0..source.parts.len()).map(|i| Piece::new(&source, i)).collect();
    let share = app_retopo::share(&pieces.iter().collect::<Vec<_>>(), args[1].parse().unwrap_or(800));
    let mut mesh = QuadMesh::default();
    for (i, p) in pieces.iter().enumerate() {
        let s = app_retopo::Settings { quads: share[i], ..Default::default() };
        if let Some(m) = remesh(p, i as u32, &s, &[], &[]) {
            mesh.append(&m);
        }
    }
    let clock = std::time::Instant::now();
    let u = app_uv::unwrap(&mesh, &app_uv::Settings::default());
    println!(
        "{} quads, {} islands, {:.0} % used, stretch {:.1} %, overlap {}, {:?}",
        mesh.faces.len(),
        u.islands.len(),
        u.used * 100.0,
        u.stretch * 100.0,
        u.overlaps(&mesh),
        clock.elapsed()
    );
    let n = 900;
    let mut picture = image::RgbImage::from_pixel(n, n, image::Rgb([24, 24, 27]));
    for f in 0..mesh.faces.len() {
        let k = QuadMesh::corners(&mesh.faces[f]).len();
        let c: Vec<_> = u.at[f][..k].iter().map(|p| *p * n as f32).collect();
        let hue = u.island_of[f] as f32 * 0.618 * 6.28;
        let color = [0.0, 2.1, 4.2].map(|o| (130.0 + 70.0 * (hue + o).cos()) as u8);
        let low = c.iter().fold(glam::Vec2::INFINITY, |a, p| a.min(*p));
        let high = c.iter().fold(glam::Vec2::NEG_INFINITY, |a, p| a.max(*p));
        for y in low.y.max(0.0) as u32..=(high.y.max(0.0) as u32).min(n - 1) {
            for x in low.x.max(0.0) as u32..=(high.x.max(0.0) as u32).min(n - 1) {
                let p = glam::Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let least = (0..k)
                    .map(|i| {
                        let d = c[(i + 1) % k] - c[i];
                        d.perp_dot(p - c[i]) / d.length().max(1e-9)
                    })
                    .fold(f32::INFINITY, f32::min);
                if least >= 0.0 {
                    picture.put_pixel(x, n - 1 - y, image::Rgb(if least < 0.7 { [20, 20, 20] } else { color }));
                }
            }
        }
    }
    let _ = picture.save(&args[2]);
}
