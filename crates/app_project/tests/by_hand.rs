//! A mesh he works on by hand: it begins as what he saw, and is his from then on.
#![allow(clippy::unwrap_used)]
use app_mesh::{Bvh, QuadMesh, Source};
use app_project::{
    Form, FormMemory, Hand, Model, Outline, Project, Shape, Surface, What, file_places, open, save, with_forms,
};
use app_retopo::Step;
use glam::{Vec2, Vec3, vec2, vec3};

/// A sheet of four quads with a map.
fn sheet() -> Source {
    let points: Vec<Vec3> = (0..9u32).map(|i| vec3((i % 3) as f32, (i / 3) as f32, 0.0)).collect();
    let quads = [0, 1, 3, 4].map(|i| [i, i + 1, i + 4, i + 3]);
    let triangles: Vec<[u32; 3]> = quads.iter().flat_map(|&[a, b, c, d]| [[a, b, c], [a, c, d]]).collect();
    let mut source = Source::solid("sheet", points, triangles);
    let flat = |i: &u32| vec2((i % 3) as f32, (i / 3) as f32) * 0.4 + 0.05;
    source.uvs = Some(source.triangles.iter().map(|t| [flat(&t[0]), flat(&t[1]), flat(&t[2])]).collect());
    source
}

fn made(project: &Project, model: &Model, own: &Source, forms: &[QuadMesh]) -> (Shape, Surface) {
    let tree = Bvh::new(&model.source.points, &model.source.triangles);
    let shape = Shape::put_together(&project.retopo, model, own, &[], forms, &tree);
    let surface = Surface::new(shape.mesh.clone(), project, Some(own), &[]);
    (shape, surface)
}

fn in_hand() -> (Project, Model) {
    let model = Model::new(sheet());
    let mut project = Project::default();
    project.retopo.keep = true;
    let mesh = made(&project, &model, &model.source, &[]).0.mesh;
    let uvs = file_places(&mesh, &model.source);
    assert!(uvs.is_some());
    project.take_in_hand(&mesh, 1, uvs);
    (project, model)
}

#[test]
fn it_begins_as_what_he_saw_and_keeps_the_map_of_the_file() {
    let (mut project, model) = in_hand();
    let (shape, surface) = made(&project, &model, &model.source, &[]);
    assert_eq!((shape.mesh.faces.len(), surface.unwrap.is_given), (4, true));
    assert_eq!(surface.unwrap.at[0][0], vec2(0.05, 0.05));
    let mut hand = (*project.retopo.hand.clone().unwrap().0).clone();
    hand.mesh.points[4].z = 0.5;
    hand.keep_faces(|f| f != 0);
    project.retopo.hand = Some(Hand::new(hand));
    let (shape, surface) = made(&project, &model, &model.source, &[]);
    assert_eq!((shape.mesh.faces.len(), surface.unwrap.is_given), (3, true));
    assert!(surface.unwrap.at[0][0].distance(vec2(0.45, 0.05)) < 1e-5);
    // Back to the mesh from the file, which is as it was. The other one is still there.
    project.retopo.by_hand = false;
    assert_eq!(made(&project, &model, &model.source, &[]).0.mesh.faces.len(), 4);
    assert!(project.retopo.hand.is_some());
}

#[test]
fn it_is_the_same_when_the_project_is_opened_again() {
    let (project, model) = in_hand();
    let path = std::env::temp_dir().join("form_by_hand.form");
    save(&path, &project, &model).unwrap();
    let (again, _) = open(&path).unwrap();
    assert_eq!(*again.retopo.hand.unwrap().0, *project.retopo.hand.clone().unwrap().0);
    assert!(again.retopo.by_hand);
    // One without it can still be opened by a program from before.
    save(&path, &Project::default(), &model).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.windows(10).any(|w| w == b"\"format\":2") && !bytes.windows(7).any(|w| w == b"by_hand"));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn text_and_shapes_beside_it_keep_their_own_quads_and_steps() {
    let model = Model::new(sheet());
    let shape = app_outline::Drawn::ALL[3];
    let outline = Outline::new(app_outline::drawn("star", &shape), true);
    let form = Form { id: 1, what: What::Drawn(shape), outline, at: vec3(5.0, 0.0, 1.0), ..Form::default() };
    let mut project = Project { forms: vec![form], next_id: 2, ..Project::default() };
    project.retopo.keep = true;
    let mut memory = FormMemory::default();
    let parts = memory.parts(&project.forms);
    let whole = Model::new(with_forms(&model.source, &project.forms, &parts));
    let forms: Vec<QuadMesh> =
        memory.lay(&project.forms, &parts, &[], 1, &|| false, &|_, _| {}).unwrap().into_iter().flatten().collect();
    let at = forms[0].points[0];
    project.add_step(Step::Move { at, by: vec3(0.0, 0.0, 0.01), radius: 0.0 });
    project.add_step(Step::Move { at: Vec3::new(2.0, 2.0, 0.0), by: Vec3::new(-0.1, 0.0, 0.0), radius: 0.0 });
    let before = made(&project, &whole, &model.source, &forms).0.mesh;
    let new = project.take_in_hand(&before, 1, None::<Vec<[Vec2; 4]>>);
    assert_eq!(new.iter().filter(|n| **n != app_mesh::NONE).count(), 9);
    assert_eq!(project.retopo.now().count(), 1);
    let after = made(&project, &whole, &model.source, &forms).0.mesh;
    assert_eq!((after.faces.len(), after.points.len()), (before.faces.len(), before.points.len()));
    let places = |m: &QuadMesh| -> Vec<Vec3> { m.faces.iter().flatten().map(|i| m.points[*i as usize]).collect() };
    assert!(places(&after).iter().zip(places(&before)).all(|(a, b)| a.distance(b) < 1e-5));
}
