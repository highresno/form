//! The islands, and how the model is cut and packed.

use super::retopo::ends;
use super::scroll;
use crate::app::App;
use app_labels::label;
use app_project::Project;
use app_ui_kit::{Row, Spec, heading, icon_button_at, line, list_row, note_line, value};
use egui::Ui;

impl App {
    pub fn uv_panels(&mut self, list: &mut Ui, side: &mut Ui) {
        let Some(project) = self.project() else { return };
        scroll(list, "uv list", |ui| self.island_list(ui));
        scroll(side, "uv side", |ui| {
            self.island_values(ui, &project);
            self.uv_values(ui, &project);
        });
    }

    fn island_list(&mut self, ui: &mut Ui) {
        line(ui, label("uv.islands"));
        let now = self.island_now();
        let Some(s) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) else { return };
        let mut chosen = None;
        for (i, island) in s.surface.unwrap.islands.iter().enumerate().take(400) {
            let words = format!("{} {}", label("uv.island"), i + 1);
            let row = Row {
                icon: Some("island"),
                words: &words,
                count: Some(island.faces.len().to_string()),
                on: now == Some(i as u32),
                ..Row::default()
            };
            if list_row(ui, i, &row).clicked() {
                chosen = island.faces.first().map(|f| s.surface.mesh.center(*f as usize));
            }
        }
        if chosen.is_some() {
            self.chosen.island = chosen;
        }
    }

    fn island_values(&mut self, ui: &mut Ui, project: &Project) {
        let (Some(at), Some(island)) = (self.chosen.island, self.island_now()) else { return };
        let head = heading(ui, &format!("{} {}", label("uv.island"), island + 1));
        let Some(d) = &mut self.doc else { return };
        let Some(shaped) = &d.shaped else { return };
        let of = |at: glam::Vec3| shaped.surface.unwrap.island_at(&shaped.surface.mesh, at);
        let place = project.uv.places.iter().find(|p| of(p.at) == Some(island));
        let (mut turn, mut scale) = place.map_or((0.0, 1.0), |p| (p.turn, p.scale));
        let [back] = ends(head);
        let is_moved = place.is_some();
        if icon_button_at(ui, back, "undo", label("action.reset"), false, is_moved).clicked() {
            d.store.edit("done.island", |p| p.uv.places.retain(|o| of(o.at) != Some(island)));
            return;
        }
        let one = value(ui, label("uv.turn"), &mut turn, Spec::whole(-180.0, 180.0, 0.0).unit("\u{b0}"));
        let two = value(ui, label("uv.scale"), &mut scale, Spec::new(0.1, 3.0, 1.0).percent().decimals(0));
        let did = if one == app_ui_kit::Did::Nothing { two } else { one };
        let mut change = |p: &mut Project| {
            Self::place_island(p, shaped, at, |o: &mut app_uv::Place| (o.turn, o.scale) = (turn, scale))
        };
        match did {
            app_ui_kit::Did::Nothing => {}
            app_ui_kit::Did::Drag => d.store.drag(change),
            app_ui_kit::Did::Done => {
                d.store.drag(&mut change);
                d.store.end_drag("done.island");
            }
            app_ui_kit::Did::Cancel => d.store.cancel_drag(),
        }
        ui.add_space(8.0);
    }

    fn uv_values(&mut self, ui: &mut Ui, project: &Project) {
        let head = heading(ui, label("uv.settings"));
        let [back] = ends(head);
        let any = !project.uv.marks.is_empty() || !project.uv.places.is_empty();
        if icon_button_at(ui, back, "undo", label("action.reset_uv"), false, any).clicked() {
            self.edit("done.seam", |p| {
                p.uv.marks.clear();
                p.uv.places.clear();
            });
        }
        let start = app_uv::Settings::default();
        let mut angle = project.uv.angle;
        let did = value(ui, label("uv.angle"), &mut angle, Spec::whole(15.0, 180.0, start.angle).unit("\u{b0}"));
        self.apply(did, "uv.angle", |p| p.uv.angle = angle);
        let mut stretch = project.uv.stretch;
        let did = value(ui, label("uv.stretch"), &mut stretch, Spec::part(start.stretch));
        self.apply(did, "uv.stretch", |p| p.uv.stretch = stretch);
        let mut margin = project.uv.margin;
        let did = value(ui, label("uv.margin"), &mut margin, Spec::new(0.0, 0.05, start.margin).percent());
        self.apply(did, "uv.margin", |p| p.uv.margin = margin);
        ui.add_space(10.0);
        let Some(s) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) else { return };
        let u = &s.surface.unwrap;
        note_line(ui, label("uv.islands"), &u.islands.len().to_string());
        note_line(ui, label("uv.used"), &format!("{:.0} %", u.used * 100.0));
        note_line(ui, label("uv.stretched"), &format!("{:.1} %", u.stretch * 100.0));
    }
}
