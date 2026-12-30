//! Pictures of the presets for the shelf: `thumbs <out folder> [folder with recipes]`. Run it again when a preset has
//! changed.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use app_engine::*;
use app_mesh::Bvh;
use app_project::*;
use glam::{Mat4, Vec3};
use std::fmt::Write;
use std::time::Duration;

const SIZE: u32 = 176;

fn block() -> String {
    const N: usize = 30;
    let (mut out, mut n) = (String::new(), 0);
    for side in 0..6 {
        let (axis, sign) = (side / 2, if side % 2 == 0 { 1.0 } else { -1.0f32 });
        for y in 0..=N {
            for x in 0..=N {
                let mut p = Vec3::ZERO;
                p[axis] = sign;
                p[(axis + 1) % 3] = (x as f32 / N as f32 * 2.0 - 1.0) * sign;
                p[(axis + 2) % 3] = y as f32 / N as f32 * 2.0 - 1.0;
                let inner = p.clamp(Vec3::splat(-0.8), Vec3::splat(0.8));
                let p = inner + (p - inner).normalize_or_zero() * 0.2;
                writeln!(out, "v {} {} {}", p.x, p.z, -p.y).unwrap();
            }
        }
        for y in 0..N {
            for x in 0..N {
                let a = n + y * (N + 1) + x + 1;
                writeln!(out, "f {} {} {} {}", a, a + 1, a + N + 2, a + N + 1).unwrap();
            }
        }
        n += (N + 1) * (N + 1);
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = std::path::PathBuf::from(&args[0]);
    std::fs::create_dir_all(&out).unwrap();
    let file = std::env::temp_dir().join("block.obj");
    std::fs::write(&file, block()).unwrap();
    let block = Model::new(app_mesh::import(&file).unwrap());
    let can = Model::new(app_mesh::sample("fuel_can").unwrap());
    let mut engine = Engine::new(alone().unwrap());
    if let Some(root) = args.get(1) {
        engine.library = Library::open(std::path::Path::new(root));
    }
    let shelf = shelf();
    let mut all: Vec<(String, std::path::PathBuf, Preset, bool)> = Vec::new();
    let from_library: Vec<_> =
        engine.library.recipes.iter().map(|(k, e, p)| (k.clone(), e.path.clone(), p.clone())).collect();
    if let Some(root) = args.get(1) {
        for (kind, path, p) in from_library {
            let to = std::path::Path::new(root).join(path).with_extension("jpg");
            all.push((to.display().to_string(), to, p, kind == "masks" || kind == "filters"));
        }
    } else {
        for (list, on_top) in
            [(&shelf.looks, false), (&shelf.materials, false), (&shelf.wear, true), (&shelf.filters, true)]
        {
            for p in list {
                all.push((p.code.clone(), out.join(format!("{}.jpg", p.code)), p.clone(), on_top));
            }
        }
    }
    let under = shelf.materials.iter().find(|p| p.code == "red_paint").unwrap().clone();
    let worn: Vec<_> = shelf.wear.iter().filter(|p| ["worn_edges", "rust_spots", "dust"].contains(&&*p.code)).collect();
    let mut view = View::default();
    let is_plain = |to: &std::path::Path| {
        shelf.materials.iter().any(|p| to.file_stem().unwrap() == p.code.as_str())
            || to.to_string_lossy().contains("recipes/materials")
    };
    for on_block in [true, false] {
        let model = if on_block { &block } else { &can };
        let mut project = Project::default();
        project.retopo.keep = on_block;
        project.retopo.settings.quads = 1600;
        (project.bake.size, project.bake.rays) = (if on_block { 512 } else { 1024 }, 16);
        let tree = Bvh::new(&model.source.points, &model.source.triangles);
        let pieces: Vec<_> = (0..model.source.parts.len())
            .map(|i| std::sync::Arc::new(app_retopo::Piece::new(&model.source, i)))
            .collect();
        let parts: Vec<_> = if on_block {
            vec![]
        } else {
            Laying::all(&project.retopo, model, &pieces)
                .iter()
                .map(|l| lay_part(&pieces[l.part as usize], l).map(std::sync::Arc::new))
                .collect()
        };
        let shape = Shape::put_together(&project.retopo, model, &model.source, &parts, &[], &tree);
        engine.set_model(model, &tree);
        engine.set_surface(&Surface::new(shape.mesh, &project, Some(&model.source), &[]));
        engine.start_baking(&project.bake, true);
        while engine.bake_more(Duration::from_millis(500)).is_some_and(|d| d < 1.0) {}
        for close in [false, true] {
            if close && on_block {
                continue;
            }
            let target = model.middle
                + if on_block {
                    Vec3::ZERO
                } else if close {
                    Vec3::new(0.09, 0.0, 0.2) * model.size
                } else {
                    Vec3::Z * model.size * 0.12
                };
            let eye = target
                + Vec3::new(0.62, -1.0, if on_block { 0.62 } else { 0.5 }).normalize()
                    * model.size
                    * if on_block {
                        1.9
                    } else if close {
                        0.85
                    } else {
                        1.45
                    };
            let clip = Mat4::perspective_rh(0.62, 1.0, model.size * 0.1, model.size * 10.0)
                * Mat4::look_at_rh(eye, target, Vec3::Z);
            for (name, to, preset, on_top) in &all {
                if is_plain(to) != on_block || !on_block && *on_top != close {
                    continue;
                }
                let on_top = *on_top;
                project.layers.clear();
                if on_top {
                    project.add_layers(under.layers.clone(), None);
                    if preset.is_filter() {
                        worn.iter().for_each(|p| drop(project.add_layers(p.layers.clone(), None)));
                    }
                }
                project.add_layers(preset.layers.clone(), None);
                while engine.update(&project, None, None) {}
                let scene = Scene {
                    size: [SIZE * 2, SIZE * 2],
                    points: 1.0,
                    clip,
                    eye,
                    ortho: false,
                    look: Look { mode: Mode::Finished, turn: 0.3, exposure: 1.35, ..Look::default() },
                    background: [0.0953, 0.0953, 0.1079, 1.0],
                    lines_key: 1,
                    lines: &[],
                    more: &[],
                    fills: &[],
                };
                engine.draw(&mut view, &scene);
                let bytes = engine.gpu.read(view.shown.as_ref().unwrap(), 4).unwrap();
                let picture = image::RgbaImage::from_raw(SIZE * 2, SIZE * 2, bytes).unwrap();
                let picture = image::imageops::resize(&picture, SIZE, SIZE, image::imageops::FilterType::Triangle);
                image::DynamicImage::ImageRgba8(picture).to_rgb8().save(to).unwrap();
                println!("{name}");
            }
        }
    }
}
