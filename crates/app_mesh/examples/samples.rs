//! Writes the samples as OBJ, to look at.
fn main() {
    for code in app_mesh::SAMPLES {
        let t = std::time::Instant::now();
        let Some(s) = app_mesh::sample(code) else { continue };
        println!(
            "{code}: {} points, {} triangles, {} parts, {:?}",
            s.points.len(),
            s.triangles.len(),
            s.parts.len(),
            t.elapsed()
        );
        println!("{:?}", s.parts.iter().map(|p| (&p.name, p.count)).collect::<Vec<_>>());
        let t = std::time::Instant::now();
        let b = app_mesh::Bvh::new(&s.points, &s.triangles);
        println!("tree {:?}, {} nodes", t.elapsed(), b.nodes.len());
    }
}
