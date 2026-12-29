//! What the app remembers between times it is open.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub recent: Vec<PathBuf>,
    /// The brush: size as part of the model, hardness, flow, grain.
    pub brush: [f32; 4],
    /// The picture the brush stamps. None: a round one.
    pub tip: Option<app_project::Tip>,
    pub color: [f32; 3],
    /// Size of the area the retopo tools work on, as part of the model.
    pub reach: f32,
    /// How far around a point that is moved the others follow.
    pub move_reach: f32,
    pub finer: f32,
    pub smooth: f32,
    pub whole_seam: bool,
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
            brush: [0.05, 0.6, 1.0, 0.0],
            tip: None,
            color: [0.93, 0.92, 0.88],
            reach: 0.08,
            move_reach: 0.0,
            finer: 1.6,
            smooth: 0.6,
            whole_seam: true,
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
    let dir = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let dir =
        if cfg!(windows) { dir("APPDATA") } else { dir("XDG_CONFIG_HOME").or(Some(dir("HOME")?.join(".config"))) };
    Some(dir?.join("Form").join("settings.json"))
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
