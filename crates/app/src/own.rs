//! His own recipes of smart masks and filters: kept as files, shown in the Asset browser, laid on any layer.

use crate::app::App;
use app_engine::{Look, Mode, Scene, View};
use app_labels::label;
use app_project::OwnRecipe;
use glam::{Mat4, Vec3};
use std::path::{Path, PathBuf};

const SIDE: u32 = 176;

/// Those in the folder, the first made first.
pub fn read() -> Vec<(PathBuf, OwnRecipe)> {
    let Some(files) = crate::home::recipes().and_then(|d| std::fs::read_dir(d).ok()) else { return Vec::new() };
    let files = files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json"));
    let mut all: Vec<_> = files
        .filter_map(|p| {
            let own = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str(&t).ok());
            if own.is_none() {
                log::warn!("not a recipe: {}", p.display());
            }
            Some((p, own?))
        })
        .collect();
    all.sort_by_key(|(p, _)| p.file_stem().and_then(|s| s.to_str()?.parse::<u64>().ok()));
    all
}

fn write(file: &Path, own: &OwnRecipe) -> std::io::Result<()> {
    file.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    std::fs::write(file, serde_json::to_string_pretty(own)?)
}

impl App {
    /// What there is to keep of the chosen layer.
    fn own_of_chosen(&self) -> Option<OwnRecipe> {
        let project = self.project()?;
        let layer = project.layer(self.chosen.layer?)?;
        OwnRecipe::of(layer, &crate::panels::name_of(layer))
    }

    pub fn can_keep(&self) -> bool {
        self.own_of_chosen().is_some()
    }

    /// Keeps the smart masks and filters of the chosen layer, and lets him write a name at once.
    pub fn keep_recipe(&mut self) {
        let (Some(own), Some(dir)) = (self.own_of_chosen(), crate::home::recipes()) else {
            self.say("mask", label("own.about").to_owned());
            return;
        };
        let number = |p: &Path| p.file_stem().and_then(|s| s.to_str()?.parse::<u64>().ok());
        let mut next = self.own.iter().filter_map(|(p, _)| number(p)).max().unwrap_or(0) + 1;
        while dir.join(format!("{next}.png")).exists() || dir.join(format!("{next}.json")).exists() {
            next += 1;
        }
        let file = dir.join(format!("{next}.json"));
        if let Err(e) = write(&file, &own) {
            self.say_wrong(format!("{}: {e}", label("own.not_saved")));
            return;
        }
        if let Some(picture) = self.look_of_model() {
            let to = file.with_extension("png");
            if let Err(e) = image::save_buffer(&to, &picture, SIDE, SIDE, image::ColorType::Rgba8) {
                log::warn!("no picture of the recipe: {e}");
            }
        }
        self.shelf.renaming = Some((self.own.len(), own.name.clone()));
        self.own.push((file, own));
        self.shelf.tab = crate::shelf::Tab::Own;
        self.wanted = Some(app_docking::Panel::Assets);
    }

    /// The model as it is now, as small as a card.
    fn look_of_model(&mut self) -> Option<Vec<u8>> {
        let model = self.doc.as_ref()?.loaded.model.clone();
        let eye = model.middle + Vec3::new(0.57, -0.82, 0.5).normalize() * model.size * 2.1;
        let clip = Mat4::perspective_rh(0.5, 1.0, model.size * 0.1, model.size * 10.0)
            * Mat4::look_at_rh(eye, model.middle, Vec3::Z);
        let scene = Scene {
            size: [SIDE; 2],
            points: 1.0,
            clip,
            eye,
            ortho: false,
            look: Look { mode: Mode::Finished, ..Look::default() },
            background: [0.094, 0.094, 0.106, 1.0],
            lines_key: 1,
            lines: &[],
            more: &[],
            fills: &[],
        };
        let mut view = View::default();
        self.engine.draw(&mut view, &scene);
        self.engine.gpu.read(view.shown.as_ref()?, 4)
    }

    pub fn use_recipe(&mut self, index: usize) {
        let Some((_, own)) = self.own.get(index).cloned() else { return };
        let Some(layer) = self.chosen.layer else {
            self.say("mask", label("own.no_layer").to_owned());
            return;
        };
        self.edit("done.recipe", |p| own.put_on(p, layer));
        self.open_layers.insert(layer);
    }

    pub fn name_recipe(&mut self, index: usize, name: &str) {
        let Some((file, own)) = self.own.get_mut(index) else { return };
        own.name = name.to_owned();
        if let Err(e) = write(file, own) {
            self.say_wrong(format!("{}: {e}", label("own.not_saved")));
        }
    }

    /// It is laid aside in a folder of its own, so a slip can be mended.
    pub fn drop_recipe(&mut self, index: usize) {
        if index >= self.own.len() {
            return;
        }
        let (file, _) = self.own.remove(index);
        let (Some(dir), Some(name)) = (file.parent().map(|d| d.join("deleted")), file.file_name()) else { return };
        let to = dir.join(name);
        let done = std::fs::create_dir_all(&dir).and_then(|()| std::fs::rename(&file, &to));
        if let Err(e) = done {
            log::warn!("the recipe is still there: {e}");
        }
        let _ = std::fs::rename(file.with_extension("png"), to.with_extension("png"));
    }
}
