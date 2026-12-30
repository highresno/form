//! How long a model takes that is used as it is: `own <sample|file>`.
use app_project::{Model, Project, Shape, Surface};
use std::time::Instant;

fn main() {
    let code = std::env::args().nth(1).unwrap_or_default();
    let Some(source) = app_mesh::sample(&code).or_else(|| app_mesh::import(code.as_ref()).ok()) else {
        return println!("no model");
    };
    let model = Model::new(source);
    let tree = app_mesh::Bvh::new(&model.source.points, &model.source.triangles);
    let mut project = Project::default();
    project.retopo.keep = true;
    let clock = Instant::now();
    let shape = Shape::put_together(&project.retopo, &model, &model.source, &[], &[], &tree);
    println!("{} triangles, {} faces, {:?}", model.source.triangles.len(), shape.mesh.faces.len(), clock.elapsed());
    let clock = Instant::now();
    let _ = Surface::quick(shape.mesh.clone(), &project);
    println!("without a map {:?}", clock.elapsed());
    let clock = Instant::now();
    let s = Surface::new(shape.mesh, &project, Some(&model.source), &[]);
    let u = &s.unwrap;
    println!("with a map {:?}: {} islands, {:.0} % used", clock.elapsed(), u.islands.len(), u.used * 100.0);
}
