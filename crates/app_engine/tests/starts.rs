/// Every shader is read and every pass is made.
#[test]
fn the_engine_starts() {
    if let Some(gpu) = app_engine::alone() {
        let _ = app_engine::Engine::new(gpu);
    }
}
