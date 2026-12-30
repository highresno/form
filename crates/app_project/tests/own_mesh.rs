//! A model that is used as it came: nothing changes until he changes it.
#![allow(clippy::unwrap_used)]
use app_mesh::{Bvh, Source};
use app_project::{Mask, MaskKind, Model, Project, Shape, Surface};
use app_retopo::Step;
use glam::{Vec2, Vec3, vec2, vec3};

/// A sheet of four quads, with a map that begins at `from`.
fn sheet(from: Vec2) -> Source {
    let at = |x: u32, y: u32| vec3(x as f32, y as f32, 0.0);
    let points: Vec<Vec3> = (0..9).map(|i| at(i % 3, i / 3)).collect();
    let quads = [0, 1, 3, 4].map(|i| [i, i + 1, i + 4, i + 3]);
    let triangles: Vec<[u32; 3]> = quads.iter().flat_map(|&[a, b, c, d]| [[a, b, c], [a, c, d]]).collect();
    let mut source = Source::solid("sheet", points, triangles);
    let flat = |i: &u32| vec2((i % 3) as f32, (i / 3) as f32) * 0.4 + 0.05 + from;
    source.uvs = Some(source.triangles.iter().map(|t| [flat(&t[0]), flat(&t[1]), flat(&t[2])]).collect());
    source
}

fn made(project: &Project, source: Source) -> (Shape, Surface) {
    let model = Model::new(source);
    let tree = Bvh::new(&model.source.points, &model.source.triangles);
    let shape = Shape::put_together(&project.retopo, &model, &model.source, &[], &[], &tree);
    let surface = Surface::new(shape.mesh.clone(), project, Some(&model.source), &[]);
    (shape, surface)
}

fn own() -> Project {
    let mut project = Project::default();
    project.retopo.keep = true;
    project
}

#[test]
fn points_faces_and_map_are_those_of_the_file() {
    let source = sheet(Vec2::ZERO);
    let (shape, surface) = made(&own(), source.clone());
    assert_eq!(shape.mesh.points, source.points);
    assert_eq!((shape.mesh.faces.len(), shape.mesh.quad_count()), (4, 4));
    assert!(surface.unwrap.is_given);
    assert_eq!(surface.unwrap.at[0][0], vec2(0.05, 0.05));
}

#[test]
fn a_map_in_another_square_is_moved_and_not_made_anew() {
    let (_, surface) = made(&own(), sheet(vec2(2.0, -1.0)));
    assert!(surface.unwrap.is_given);
    assert!(surface.unwrap.at[0][0].distance(vec2(0.05, 0.05)) < 1e-4);
}

#[test]
fn a_map_of_zeros_or_one_he_does_not_want_gives_a_new_one() {
    let mut source = sheet(Vec2::ZERO);
    let mut project = own();
    project.uv.anew = true;
    assert!(!made(&project, source.clone()).1.unwrap.is_given);
    source.uvs.iter_mut().flatten().for_each(|t| *t = [Vec2::ZERO; 3]);
    let (_, surface) = made(&own(), source);
    assert!(!surface.unwrap.is_given && surface.unwrap.used > 0.1);
}

#[test]
fn steps_belong_to_the_mesh_they_were_made_on() {
    let mut project = own();
    let by = vec3(0.2, 0.0, 0.0);
    project.add_step(Step::Move { at: vec3(1.0, 1.0, 0.0), by, radius: 0.0 });
    let (shape, surface) = made(&project, sheet(Vec2::ZERO));
    assert!(shape.mesh.points[4].distance(vec3(1.2, 1.0, 0.0)) < 1e-4, "{:?}", shape.mesh.points[4]);
    assert!(surface.unwrap.is_given, "a point that moves keeps its place in the map");
    assert_eq!(project.retopo.now().count(), 1);
    project.retopo.keep = false;
    assert_eq!(project.retopo.now().count(), 0);
}

#[test]
fn steps_in_files_from_before_are_of_automatic_quads() {
    let mut project = Project::default();
    project.add_step(Step::RemoveLoop { at: Vec3::ZERO, along: Vec3::X });
    let mut text = serde_json::to_value(&project).unwrap();
    text["retopo"]["steps"][0].as_object_mut().unwrap().remove("on_own");
    let read: Project = serde_json::from_value(text).unwrap();
    assert_eq!(read.retopo.now().count(), 1);
}

#[test]
fn only_masks_that_look_at_the_surface_need_shade_and_edges() {
    let mut project = Project::default();
    let mut layer = app_project::Layer::default();
    layer.masks.push(Mask { kind: MaskKind::Spots, ..Mask::default() });
    project.layers.push(layer);
    assert!(!project.reads_light());
    project.layers[0].masks.push(Mask { kind: MaskKind::EdgeWear, ..Mask::default() });
    assert!(project.reads_light());
}

#[test]
fn quads_in_a_file_are_quads_here_and_after_saving() {
    // One flat, one bent far more than two triangles by chance would be, one triangle, and one with five corners.
    let text = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 2 0 0\nv 2 1 1\nv 3 0 0\nv 4 0 0\nv 5 0 1\nv 4 0 2\nv 3 0 1\n\
        f 1 2 3 4\nf 2 5 6 3\nf 1 4 3\nf 7 8 9 10 11\n";
    let folder = std::env::temp_dir().join("form_own_mesh");
    std::fs::create_dir_all(&folder).unwrap();
    let (obj, file) = (folder.join("a.obj"), folder.join("a.form"));
    std::fs::write(&obj, text).unwrap();
    let source = app_mesh::import(&obj).unwrap();
    let count = |source: &Source| {
        let (shape, _) = made(&own(), source.clone());
        (shape.mesh.quad_count(), shape.mesh.faces.len())
    };
    assert_eq!(count(&source), (2, 6));
    app_project::save(&file, &own(), &Model::new(source.clone())).unwrap();
    let (_, model) = app_project::open(&file).unwrap();
    assert_eq!(model.source.quads, source.quads);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn quads_that_go_out_as_triangles_come_in_as_quads() {
    let (shape, surface) = made(&own(), sheet(Vec2::ZERO));
    let glb = app_mesh::write_glb(
        &shape.mesh,
        &surface.normals,
        Some(&surface.unwrap.at),
        None,
        &["sheet".to_owned()],
        &app_mesh::Material { name: "sheet".into(), color: None, normal: None, packed: None },
    );
    let path = std::env::temp_dir().join("form_quads.glb");
    std::fs::write(&path, glb).unwrap();
    let source = app_mesh::import(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let (again, map) = made(&own(), source);
    assert_eq!((again.mesh.faces.len(), again.mesh.quad_count()), (4, 4));
    assert!(map.unwrap.is_given);
}
