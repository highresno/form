//! The maps, and how they are baked.

use super::retopo::ends;
use super::scroll;
use crate::app::App;
use crate::work::Want;
use app_engine::Channel;
use app_labels::label;
use app_project::{Bake, MapKind, Project};
use app_ui_kit::tokens::{self, Type};
use app_ui_kit::{
    Pick, Row, Spec, button, dropdown, heading, icon_button_at, list_row, note_line, text, toggle, value, words,
};
use egui::Ui;

const MAPS: [(Channel, &str); 6] = [
    (Channel::BakedNormal, "map.normal"),
    (Channel::Shade, "map.shade"),
    (Channel::Edges, "map.edges"),
    (Channel::Thickness, "map.thickness"),
    (Channel::Place, "map.place"),
    (Channel::Part, "map.part"),
];

/// A size to choose from, as a menu.
fn sizes(ui: &mut Ui, code: &str, all: &[u32], now: u32) -> Option<u32> {
    let rect = words(ui, label(code));
    let all: Vec<Pick<u32>> = all.iter().map(|n| Pick { value: *n, words: n.to_string(), icon: None }).collect();
    dropdown(ui, Some(rect), code, &all, &now)
}

impl App {
    pub fn map_list(&mut self, ui: &mut Ui) {
        scroll(ui, "bake list", |ui| {
            for (channel, code) in MAPS {
                let on = self.map == channel;
                let row = Row { icon: Some("bake"), words: label(code), on, tall: 32.0, ..Row::default() };
                if list_row(ui, code, &row).clicked() {
                    self.map = channel;
                }
            }
        });
    }

    /// What is baked from, and what it is baked onto.
    fn model_rows(&mut self, ui: &mut Ui, project: &Project) {
        let Some(loaded) = self.doc.as_ref().map(|d| d.loaded.clone()) else { return };
        if loaded.base.source.points.is_empty() {
            return;
        }
        heading(ui, label("bake.models"));
        let others = &project.others;
        let new_quads = label("bake.new_quads").to_owned();
        let low = if project.retopo.is_by_hand() {
            label("retopo.hand").to_owned()
        } else if project.retopo.keep {
            loaded.low.name.clone()
        } else {
            new_quads
        };
        for (want, code, name, has_other) in [
            (Want::High, "bake.high", loaded.high.source.name.clone(), others.high.is_some()),
            (Want::Low, "bake.low", low, others.low.is_some()),
        ] {
            let rect = words(ui, label(code));
            let [first, second] = ends(rect);
            let (folder, bin) = if has_other { (second, Some(first)) } else { (first, None) };
            let at = egui::pos2(folder.min.x - tokens::SPACE_1, rect.center().y);
            let wide = rect.width() * 0.45;
            text(ui.painter(), at, egui::Align2::RIGHT_CENTER, &name, Type::Label, tokens::TEXT, wide);
            if icon_button_at(ui, folder, "folder", label("bake.choose_model"), false, true).clicked() {
                self.pick(want);
            }
            if bin.is_some_and(|b| icon_button_at(ui, b, "close", label("bake.use_opened"), false, true).clicked()) {
                self.edit("done.model", |p| {
                    let other = if want == Want::High { &mut p.others.high } else { &mut p.others.low };
                    *other = None;
                    p.bake.by_part |= p.others.is_empty();
                });
            }
        }
        if loaded.has_two() && project.retopo.keep && !self.lie_together(&loaded) {
            note_line(ui, "", label("bake.apart"));
        }
        ui.add_space(8.0);
    }

    /// Asked once for each pair of models.
    fn lie_together(&mut self, loaded: &std::sync::Arc<crate::work::Loaded>) -> bool {
        let key = std::sync::Arc::as_ptr(loaded) as usize;
        if self.near.0 != key {
            self.near = (key, app_project::lie_together(&loaded.high.source, &loaded.low));
        }
        self.near.1
    }

    /// The map that is seen: baked, or from a file.
    fn given_rows(&mut self, ui: &mut Ui, project: &Project) {
        let kind = match self.map {
            Channel::BakedNormal => MapKind::Normal,
            Channel::Shade => MapKind::Shade,
            Channel::Edges => MapKind::Edges,
            Channel::Thickness => MapKind::Thickness,
            _ => return,
        };
        let name = MAPS.iter().find(|m| m.0 == self.map).map_or("", |m| m.1);
        heading(ui, label(name));
        let given = project.bake.given(kind);
        let rect = words(ui, label("bake.from"));
        let [first, second] = ends(rect);
        let folder = if given.is_some() { second } else { first };
        let at = egui::pos2(folder.min.x - tokens::SPACE_1, rect.center().y);
        let (of, ink) = given.map_or((label("bake.baked"), tokens::TEXT_MUTED), |g| (g.name.as_str(), tokens::TEXT));
        text(ui.painter(), at, egui::Align2::RIGHT_CENTER, of, Type::Label, ink, rect.width() * 0.6);
        if icon_button_at(ui, folder, "folder", label("bake.choose_map"), false, true).clicked() {
            self.pick(Want::Map(kind));
        }
        if let Some(given) = given {
            if icon_button_at(ui, first, "close", label("bake.use_baked"), false, true).clicked() {
                self.edit("done.map", |p| p.bake.given.retain(|g| g.kind != kind));
            }
            if kind == MapKind::Normal && toggle(ui, label("bake.flip"), given.flip) {
                self.edit("bake.flip", |p| {
                    p.bake.given.iter_mut().filter(|g| g.kind == kind).for_each(|g| g.flip = !g.flip);
                });
            }
        }
        ui.add_space(8.0);
    }

    pub fn bake_values(&mut self, ui: &mut Ui, project: &Project) {
        scroll(ui, "bake side", |ui| {
            self.model_rows(ui, project);
            self.given_rows(ui, project);
            heading(ui, label("bake.settings"));
            let (now, start) = (&project.bake, Bake::default());
            if let Some(size) = sizes(ui, "bake.size", &[512, 1024, 2048, 4096], now.size) {
                self.edit("bake.size", |p| p.bake.size = size);
            }
            let mut cage = now.cage;
            let did = value(ui, label("bake.cage"), &mut cage, Spec::new(0.001, 0.2, start.cage).percent().curved());
            self.apply(did, "bake.cage", |p| p.bake.cage = cage);
            if toggle(ui, label("bake.by_part"), now.by_part) {
                self.edit("bake.by_part", |p| p.bake.by_part = !p.bake.by_part);
            }
            if let Some(smooth) = sizes(ui, "bake.smooth", &[1, 2, 4], now.smooth) {
                self.edit("bake.smooth", |p| p.bake.smooth = smooth);
            }
            ui.add_space(8.0);
            let mut shade = now.shade;
            let did = value(ui, label("bake.shade"), &mut shade, Spec::new(0.01, 1.0, start.shade).percent().curved());
            self.apply(did, "bake.shade", |p| p.bake.shade = shade);
            if let Some(rays) = sizes(ui, "bake.rays", &[16, 32, 64, 128, 256], now.rays) {
                self.edit("bake.rays", |p| p.bake.rays = rays);
            }
            let mut edge = now.edge;
            let did = value(ui, label("bake.edge"), &mut edge, Spec::new(0.001, 0.1, start.edge).percent().curved());
            self.apply(did, "bake.edge", |p| p.bake.edge = edge);
            let mut padding = now.padding as f32;
            let did =
                value(ui, label("bake.padding"), &mut padding, Spec::whole(0.0, 64.0, start.padding as f32).unit("px"));
            self.apply(did, "bake.padding", |p| p.bake.padding = padding as u32);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add_space(tokens::SPACE_2);
                if button(ui, Some("bake"), label("action.bake_now"), self.is_shaped() && self.baking.is_none())
                    .clicked()
                {
                    self.bake_again();
                }
            });
        });
    }
}
