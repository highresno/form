//! One model baked onto another, and what is kept of it in the file.
#![allow(clippy::unwrap_used)]
use app_mesh::Source;
use app_project::{Given, MapKind, Model, Other, Others, Picture, Project, in_parts_of, lie_together};
use glam::{Vec3, vec3};
use std::sync::Arc;

/// A flat square in `n` by `n` pieces.
fn sheet(name: &str, at: Vec3, wide: f32, n: u32) -> Source {
    let points =
        (0..(n + 1) * (n + 1)).map(|i| at + vec3((i % (n + 1)) as f32, (i / (n + 1)) as f32, 0.0) * wide / n as f32);
    let triangles = (0..n * n).flat_map(|i| {
        let a = i / n * (n + 1) + i % n;
        [[a, a + 1, a + n + 2], [a, a + n + 2, a + n + 1]]
    });
    Source::solid(name, points.collect(), triangles.collect())
}

fn low() -> Source {
    let mut low = sheet("plate", Vec3::ZERO, 1.0, 1);
    low.append(&sheet("lid", vec3(0.0, 0.0, 2.0), 1.0, 1));
    low
}

#[test]
fn a_screw_belongs_to_the_part_it_sits_in() {
    let mut high = sheet("lid", vec3(0.0, 0.0, 2.01), 1.0, 8);
    high.append(&sheet("screw", vec3(0.4, 0.4, 0.1), 0.1, 3));
    high.append(&sheet("plate", Vec3::ZERO, 1.0, 9));
    let (sorted, is_whole) = in_parts_of(&high, &low());
    assert!(is_whole);
    let counts: Vec<(&str, u32)> = sorted.parts.iter().map(|p| (p.name.as_str(), p.count)).collect();
    assert_eq!(counts, [("plate", 2 * (81 + 9)), ("lid", 2 * 64)]);
    assert!(sorted.triangles[..180].iter().flatten().all(|i| sorted.points[*i as usize].z < 0.5));
    let (_, is_whole) = in_parts_of(&sheet("all", Vec3::ZERO, 1.0, 4), &low());
    assert!(!is_whole, "one part has nothing to be baked from");
}

#[test]
fn he_is_told_when_two_models_lie_apart() {
    let one = low();
    assert!(lie_together(&one, &low()));
    let mut far = low();
    far.points.iter_mut().for_each(|p| *p *= 100.0);
    assert!(!lie_together(&one, &far), "another unit");
    let mut away = low();
    away.points.iter_mut().for_each(|p| p.x += 3.0);
    assert!(!lie_together(&one, &away));
}

#[test]
fn both_models_and_the_maps_are_in_the_file() {
    let high = sheet("heavy", Vec3::ZERO, 1.0, 20);
    let mut project = Project::default();
    project.others = Others { high: Some(Other(Arc::new(high.clone()))), low: None };
    let picture = Picture::new(vec![1, 2, 3, 250]);
    project.bake.given.push(Given { kind: MapKind::Normal, name: "n.png".into(), flip: true, picture });
    let path = std::env::temp_dir().join("form_two_models.form");
    app_project::save(&path, &project, &Model::new(low())).unwrap();
    let (read, model) = app_project::open(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!((read.bake, model.source.points.len()), (project.bake, 8));
    let back = read.others.high.unwrap().0;
    assert_eq!((&back.points, &back.triangles, &back.normals), (&high.points, &high.triangles, &high.normals));
}
