//! What the app remembers between times it is open.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub recent: Vec<PathBuf>,
    /// The one he was in last: a model opens there.
    pub workspace: usize,
    /// The brush: size as part of the model, hardness, flow, grain.
    pub brush: [f32; 4],
    /// The picture the brush stamps. None: a round one.
    pub tip: Option<app_project::Tip>,
    pub color: [f32; 3],
    /// What X changes the colour with.
    pub back: [f32; 3],
    /// Where a mask hides, that is coloured while he works on it: whether, how strongly, and the colour.
    pub overlay: bool,
    pub overlay_strength: f32,
    pub overlay_color: [f32; 3],
    /// Size of the area the retopo tools work on, as part of the model.
    pub reach: f32,
    /// The same for Tweak, that moves the points in it.
    pub tweak_reach: f32,
    /// How many points a ring around something has.
    pub around: f32,
    pub finer: f32,
    /// How the quads look over the model.
    pub mesh_look: crate::mesh::MeshLook,
    pub smooth: f32,
    /// What the next shape is like.
    pub shape: crate::shape::ShapeLook,
    pub whole_seam: bool,
    /// What a press with the selection takes, and how sharp an edge it stops at, in degrees.
    pub pick_by: crate::pick::PickBy,
    pub pick_sharp: f32,
    pub light: String,
    pub light_turn: f32,
    pub light_strength: f32,
    pub export_glb: bool,
    pub export_obj: bool,
    pub export_inside: bool,
    pub export_textures: bool,
    pub export_baked: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recent: Vec::new(),
            workspace: 0,
            brush: [0.05, 0.6, 1.0, 0.0],
            tip: None,
            color: [0.93, 0.92, 0.88],
            back: [0.08, 0.08, 0.09],
            overlay: true,
            overlay_strength: 0.5,
            overlay_color: app_ui_kit::tokens::OVERLAY,
            reach: 0.08,
            tweak_reach: 0.06,
            around: 12.0,
            finer: 1.6,
            mesh_look: Default::default(),
            smooth: 0.6,
            shape: Default::default(),
            whole_seam: true,
            pick_by: Default::default(),
            pick_sharp: 30.0,
            light: "studio".into(),
            light_turn: 0.0,
            light_strength: 1.0,
            export_glb: true,
            export_obj: true,
            export_inside: true,
            export_textures: true,
            export_baked: false,
        }
    }
}

const RECENT: usize = 8;

fn file() -> Option<PathBuf> {
    Some(crate::home::folder()?.join(crate::home::SETTINGS))
}

impl Settings {
    pub fn read() -> Self {
        let mut all: Self = file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        all.recent.retain(|p| p.exists());
        all
    }

    pub fn write(&self) {
        let Some(file) = file() else { return };
        let Ok(text) = serde_json::to_string_pretty(self) else { return };
        let done = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, text));
        if let Err(e) = done {
            log::warn!("settings were not kept: {e}");
        }
    }

    pub fn used(&mut self, path: &std::path::Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(RECENT);
    }
}
