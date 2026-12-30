//! The whole chain without a window: `chain <sample|file> <quads> <map size> <out folder> <look or material>...`
//! With FORM_LIBRARY set also `materials/…`, `recipes/….json`, and `pattern:<kind>`, `filter:<kind>`, `tip:<brush>`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use app_engine::*;
use app_mesh::Bvh;
use app_project::*;
use glam::{Mat4, Vec3};
use rayon::prelude::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Layers that are not on the shelf.
fn more(code: &str, library: Option<&str>, engine: &Engine, model: &Model, tree: &Bvh) -> Option<Vec<Layer>> {
    if let Some(kind) = code.strip_prefix("pattern:") {
        let mut l = Layer { color: [0.85; 3], channels: [true; 4], ..Layer::default() };
        l.pattern.kind = PatternKind::of(kind).unwrap();
        l.pattern.amount = 1.0;
        return Some(vec![l]);
    }
    if let Some(kind) = code.strip_prefix("filter:") {
        return Some(vec![Layer::adjust(FilterKind::of(kind).unwrap())]);
    }
    if let Some(name) = code.strip_prefix("tip:") {
        let (_, tip, flow) = engine.library.brushes.iter().find(|(e, ..)| e.path.contains(name)).unwrap();
        // Along the front of the model, seen from there.
        let side = Vec3::new(0.0, -1.0, 0.0);
        let points = (0..60).map(|i| {
            let t = i as f32 / 59.0;
            let p = model.middle + Vec3::new((t - 0.5) * 0.5, -0.5, (t * 5.0).sin() * 0.12) * model.size;
            let far = tree.ray(p, Vec3::Y, f32::INFINITY).map_or(0.0, |h| h.distance);
            [p.x, p.y + far, p.z, 1.0]
        });
        let stroke = Stroke {
            color: [0.9, 0.35, 0.1],
            radius: model.size * 0.05,
            hardness: 0.6,
            flow: *flow,
            tip: Some(tip.clone()),
            seed: 3,
            points: points.collect(),
            side,
            ..Stroke::default()
        };
        let mut l = Layer { height: 0.8, channels: [true; 4], ..Layer::paint() };
        l.strokes.push(Arc::new(stroke));
        return Some(vec![Layer::default(), l]);
    }
    if let Some(name) = code.strip_prefix("decal:") {
        let (e, decal) = engine.library.decals.iter().find(|(e, _)| e.path.contains(name)).unwrap();
        let from = model.middle - Vec3::Y * model.size;
        let hit = tree.ray(from, Vec3::Y, f32::INFINITY).unwrap();
        let at = from + Vec3::Y * hit.distance;
        let size = std::env::var("SIZE").ok().and_then(|s| s.parse().ok()).unwrap_or(0.4f32) * model.size;
        let l = Layer::decal(&e.name, Decal { at, size, long: 2.0, ..decal.clone() });
        return Some(vec![Layer::default(), l]);
    }
    if code.starts_with("materials/") {
        let picture = Some(code.to_owned());
        return Some(vec![Layer { color: [1.0; 3], picture, channels: [true; 4], ..Layer::default() }]);
    }
    let text = std::fs::read_to_string(std::path::Path::new(library?).join(code)).ok()?;
    let (preset, unknown) = read_recipe(&text)?;
    println!("{code}: unknown {unknown:?}");
    Some(preset.layers)
}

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
    let shape = Shape::put_together(&project.retopo, &model, &model.source, &parts, &[], &tree);
    println!("retopo {:?}: {} quads", time.elapsed(), shape.mesh.quad_count());
    let surface = Surface::new(shape.mesh, &project, Some(&model.source), &[]);
    println!("uv {:?}", time.elapsed());
    let mut engine = Engine::new(alone().expect("a card"));
    println!("engine {:?}", time.elapsed());
    engine.set_model(&model, &tree);
    engine.set_surface(&surface);
    engine.start_baking(&project.bake, true);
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
    let library = std::env::var("FORM_LIBRARY").ok();
    if let Some(root) = &library {
        engine.library = Library::open(root.as_ref());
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
            fills: &[],
        };
        engine.draw(&mut view, &scene);
        let bytes = engine.gpu.read(view.shown.as_ref().unwrap(), 4).unwrap();
        png(name, &bytes, 900, 900);
    };
    draw(&mut engine, "view-islands.png", Look { mode: Mode::Islands, ..Look::default() });
    for want in &args[4..] {
        project.layers.clear();
        for code in want.split('+') {
            if let Some(layers) = more(code, library.as_deref(), &engine, &model, &tree) {
                project.add_layers(layers, None);
                continue;
            }
            let all = shelf.looks.iter().chain(&shelf.materials).chain(&shelf.wear).chain(&shelf.filters);
            let preset = all.clone().find(|p| p.code == code).unwrap_or_else(|| panic!("no {code}"));
            project.add_layers(preset.layers.clone(), None);
        }
        let start = Instant::now();
        while engine.update(&project, None, None) {}
        engine.gpu.wait();
        println!("{want}: {} layers {:?}", project.layers.len(), start.elapsed());
        draw(
            &mut engine,
            &format!("look-{}.png", want.replace(['/', ':'], "_")),
            Look { mode: Mode::Finished, ..Look::default() },
        );
    }
    if let Some([c, nm, p]) = engine.read_maps() {
        png("color.png", &c, n, n);
        png("normal.png", &nm, n, n);
        png("packed.png", &p, n, n);
    }
}
