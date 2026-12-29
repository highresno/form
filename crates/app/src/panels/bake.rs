//! The maps, and how they are baked.

use super::scroll;
use crate::app::App;
use app_engine::Channel;
use app_labels::label;
use app_project::{Bake, Project};
use app_ui_kit::tokens;
use app_ui_kit::{Pick, Row, Spec, button, dropdown, heading, list_row, toggle, value, words};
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

    pub fn bake_values(&mut self, ui: &mut Ui, project: &Project) {
        scroll(ui, "bake side", |ui| {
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
