//! A picture of the model on the screen. It is only drawn again when something in it has changed.

use app_engine::{Engine, Scene, Tex, View};
use app_project::Spot;
use eframe::egui_wgpu::RenderState;
use egui::TextureId;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

#[derive(Default)]
pub struct Picture {
    view: View,
    id: Option<TextureId>,
    made: u64,
    state: Option<u64>,
}

impl Picture {
    pub fn forget(&mut self) {
        self.state = None;
    }

    /// `more`: numbers for whatever else is seen in it.
    pub fn draw(
        &mut self,
        engine: &mut Engine,
        render: &RenderState,
        scene: &Scene,
        is_flat: bool,
        more: &[u64],
    ) -> Option<TextureId> {
        let mut state = DefaultHasher::new();
        more.hash(&mut state);
        (scene.size, scene.lines_key, scene.points.to_bits(), scene.ortho).hash(&mut state);
        scene.clip.to_cols_array().map(f32::to_bits).hash(&mut state);
        scene.background.map(f32::to_bits).hash(&mut state);
        format!("{:?}", scene.look).hash(&mut state);
        for line in scene.more {
            line.a.map(f32::to_bits).hash(&mut state);
            line.b.map(f32::to_bits).hash(&mut state);
            (line.width.to_bits(), line.color).hash(&mut state);
        }
        for fill in scene.fills {
            fill.corners.map(|p| p.to_array().map(f32::to_bits)).hash(&mut state);
            fill.color.hash(&mut state);
        }
        let state = Some(state.finish());
        if state != self.state {
            self.state = state;
            if is_flat { engine.draw_flat(&mut self.view, scene) } else { engine.draw(&mut self.view, scene) }
        }
        let shown = self.view.shown.as_ref()?;
        if self.id.is_none() || self.made != self.view.made {
            self.made = self.view.made;
            put(render, shown, &mut self.id);
        }
        self.id
    }
}

fn put(render: &RenderState, tex: &Tex, id: &mut Option<TextureId>) {
    let filter = wgpu::FilterMode::Linear;
    let mut renderer = render.renderer.write();
    match *id {
        Some(id) => renderer.update_egui_texture_from_wgpu_texture(&render.device, &tex.view, filter, id),
        None => *id = Some(renderer.register_native_texture(&render.device, &tex.view, filter)),
    }
}

/// The small pictures of the masks in the layer list.
#[derive(Default)]
pub struct Thumbs {
    all: HashMap<Spot, (wgpu::Texture, Option<TextureId>)>,
}

impl Thumbs {
    pub fn of(&mut self, engine: &Engine, render: &RenderState, mask: Spot) -> Option<TextureId> {
        let tex = engine.thumb(mask)?;
        let own = self.all.entry(mask).or_insert_with(|| (tex.texture.clone(), None));
        if own.1.is_none() || own.0 != tex.texture {
            own.0 = tex.texture.clone();
            put(render, tex, &mut own.1);
        }
        own.1
    }
}
