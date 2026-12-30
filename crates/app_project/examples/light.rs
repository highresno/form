//! A light model with a flat map, to try things on: `light <sample|file> <quads> <out.obj>`. With HEAVY=<out.obj> also
//! the model it was made from.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use app_project::{Laying, Model, Project, Shape, Surface, lay_part};
use std::sync::Arc;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let source = app_mesh::sample(&args[0]).unwrap_or_else(|| app_mesh::import(args[0].as_ref()).expect("model"));
    let model = Model::new(source);
    let mut project = Project::default();
    project.retopo.settings.quads = args[1].parse().unwrap();
    let pieces: Vec<_> =
        (0..model.source.parts.len()).map(|i| Arc::new(app_retopo::Piece::new(&model.source, i))).collect();
    let parts: Vec<_> = Laying::all(&project.retopo, &model, &pieces)
        .iter()
        .map(|l| lay_part(&pieces[l.part as usize], l).map(Arc::new))
        .collect();
    let tree = app_mesh::Bvh::new(&model.source.points, &model.source.triangles);
    let names: Vec<String> = model.source.parts.iter().map(|p| p.name.clone()).collect();
    let write = |project: &Project, parts: &[Option<Arc<app_mesh::QuadMesh>>], has_map: bool, to: &str| {
        let shape = Shape::put_together(&project.retopo, &model, &model.source, parts, &[], &tree);
        let make =
            if has_map { Surface::new(shape.mesh, project, None, &[]) } else { Surface::quick(shape.mesh, project) };
        let uv = has_map.then_some(&make.unwrap.at);
        std::fs::write(to, app_mesh::write_obj(&make.mesh, &make.normals, uv.map(|u| &**u), &names)).unwrap();
        println!("{to}: {} quads", make.mesh.quad_count());
    };
    write(&project, &parts, true, &args[2]);
    if let Ok(to) = std::env::var("HEAVY") {
        project.retopo.keep = true;
        write(&project, &[], false, &to);
    }
}
