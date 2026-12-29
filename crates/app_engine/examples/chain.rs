//! The whole chain without a window: `chain <sample|file> <quads> <map size> <out folder> <look or material>...`
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use app_engine::*;
use app_mesh::Bvh;
use app_project::*;
use glam::{Mat4, Vec3};
use rayon::prelude::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let source = app_mesh::sample(&args[0]).unwrap_or_else(|| app_mesh::import(args[0].as_ref()).expect("model"));
    let out = std::path::PathBuf::from(&args[3]);
    std::fs::create_dir_all(&out).unwrap();
    let time = Instant::now();
    let model = Model::new(source);
    let mut project = Project::default();
    project.retopo.settings.quads = args[1].parse().unwrap();
    project.bake.size = args[2].parse().unwrap();
    if let Ok(rays) = std::env::var("RAYS") {
        project.bake.rays = rays.parse().unwrap();
    }
    let tree = Bvh::new(&model.source.points, &model.source.triangles);
    let pieces: Vec<Arc<app_retopo::Piece>> = (0..model.source.parts.len())
        .into_par_iter()
        .map(|i| Arc::new(app_retopo::Piece::new(&model.source, i)))
        .collect();
    let parts: Vec<_> = Laying::all(&project.retopo, &model, &pieces)
        .par_iter()
        .map(|l| lay_part(&pieces[l.part as usize], l).map(Arc::new))
        .collect();
    let shape = Shape::put_together(&project.retopo, &model, &parts, &tree);
    println!("retopo {:?}: {} quads", time.elapsed(), shape.mesh.quad_count());
    let surface = Surface::new(shape.mesh, &project, Some(&model.source));
    println!("uv {:?}", time.elapsed());
    let mut engine = Engine::new(alone().expect("a card"));
    println!("engine {:?}", time.elapsed());
    engine.set_model(&model, &tree);
    engine.set_surface(&surface);
    engine.start_baking(&project.bake);
    let start = Instant::now();
    while engine.bake_more(Duration::from_millis(500)).is_some_and(|d| d < 1.0) {}
    engine.gpu.wait();
    println!("bake {:?}", start.elapsed());
    let png = |name: &str, bytes: &[u8], w: u32, h: u32| {
        image::save_buffer(out.join(name), bytes, w, h, image::ColorType::Rgba8).unwrap();
    };
    let n = project.bake.size;
    for (name, c) in [
        ("normal", Channel::BakedNormal),
        ("shade", Channel::Shade),
        ("edges", Channel::Edges),
        ("thickness", Channel::Thickness),
    ] {
        png(&format!("baked-{name}.png"), &engine.read_baked(c).unwrap(), n, n);
    }
    let shelf = shelf();
    let mut view = View::default();
    let turn = std::env::var("TURN").ok().and_then(|t| t.parse().ok()).unwrap_or(-55.0f32).to_radians();
    let eye = model.middle + Vec3::new(turn.cos(), turn.sin(), 0.5).normalize() * model.size * 2.1;
    let clip = Mat4::perspective_rh(0.6, 1.0, model.size * 0.1, model.size * 10.0)
        * Mat4::look_at_rh(eye, model.middle, Vec3::Z);
    let mut draw = |engine: &mut Engine, name: &str, look: Look| {
        let scene = Scene {
            size: [900, 900],
            points: 1.0,
            clip,
            eye,
            ortho: false,
            look,
            background: [0.094, 0.094, 0.106, 1.0],
            lines_key: 1,
            lines: &[],
            more: &[],
        };
        engine.draw(&mut view, &scene);
        let bytes = engine.gpu.read(view.shown.as_ref().unwrap(), 4).unwrap();
        png(name, &bytes, 900, 900);
    };
    draw(&mut engine, "view-islands.png", Look { mode: Mode::Islands, ..Look::default() });
    for want in &args[4..] {
        project.layers.clear();
        for code in want.split('+') {
            let all = shelf.looks.iter().chain(&shelf.materials).chain(&shelf.wear).chain(&shelf.filters);
            let preset = all.clone().find(|p| p.code == code).unwrap_or_else(|| panic!("no {code}"));
            project.add_layers(preset.layers.clone(), None);
        }
        let start = Instant::now();
        while engine.update(&project, None, None) {}
        engine.gpu.wait();
        println!("{want}: {} layers {:?}", project.layers.len(), start.elapsed());
        draw(&mut engine, &format!("look-{want}.png"), Look { mode: Mode::Finished, ..Look::default() });
    }
    if let Some([c, nm, p]) = engine.read_maps() {
        png("color.png", &c, n, n);
        png("normal.png", &nm, n, n);
        png("packed.png", &p, n, n);
    }
}
