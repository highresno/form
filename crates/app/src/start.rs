//! What he sees before anything is open.

use crate::app::App;
use crate::bar::logo;
use crate::work::Want;
use app_labels::label;
use app_ui_kit::tokens::{self, Type};
use app_ui_kit::{button, text};
use egui::{Align2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

const CARD: egui::Vec2 = egui::Vec2::new(212.0, 190.0);

impl App {
    pub fn start(&mut self, ui: &mut Ui, rect: Rect) {
        let wide = CARD.x * 2.0 + 16.0;
        let column = Rect::from_center_size(rect.center(), vec2(wide, (rect.height() - 40.0).min(560.0)));
        let mut own = ui.new_child(UiBuilder::new().max_rect(column));
        let ui = &mut own;
        let (head, _) = ui.allocate_exact_size(vec2(wide, 56.0), Sense::hover());
        logo(ui.painter(), Rect::from_min_size(head.min, vec2(34.0, 34.0)));
        let at = head.min + vec2(46.0, 17.0);
        text(ui.painter(), at, Align2::LEFT_CENTER, label("app.name"), Type::Large, tokens::TEXT, 200.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
            if button(ui, Some("plus"), label("action.new"), true).clicked() {
                self.new_file();
            }
            if button(ui, Some("cube"), label("start.open_model"), true).clicked() {
                self.ask_open(Want::Model);
            }
            if button(ui, Some("folder"), label("start.open_project"), true).clicked() {
                self.ask_open(Want::Project);
            }
        });
        ui.add_space(28.0);
        small(ui, "start.examples");
        let (row, _) = ui.allocate_exact_size(vec2(wide, CARD.y), Sense::hover());
        for (i, code) in app_mesh::SAMPLES.iter().enumerate() {
            let card = Rect::from_min_size(row.min + vec2(i as f32 * (CARD.x + 16.0), 0.0), CARD);
            let r = ui.interact(card, ui.scope_id().with(code), Sense::click());
            let edge = if r.hovered() { tokens::EDGE } else { tokens::LINE };
            ui.painter().rect(card, tokens::RADIUS, tokens::SURFACE, Stroke::new(1.0, edge), StrokeKind::Inside);
            let picture = Rect::from_min_max(card.min + vec2(1.0, 1.0), pos2(card.max.x - 1.0, card.max.y - 34.0));
            if let Some(t) = &self.shelf.samples[i] {
                let part = picture.height() / picture.width();
                let uv = Rect::from_min_max(pos2(0.0, 0.5 - part / 2.0), pos2(1.0, 0.5 + part / 2.0));
                ui.painter().image(t.id(), picture, uv, egui::Color32::WHITE);
            }
            let at = pos2(card.min.x + 12.0, card.max.y - 17.0);
            let words = app_labels::of("sample", code);
            text(ui.painter(), at, Align2::LEFT_CENTER, &words, Type::Strong, tokens::TEXT, CARD.x);
            if r.clicked() {
                self.open_sample(code);
            }
        }
        if self.settings.recent.is_empty() {
            return;
        }
        ui.add_space(24.0);
        small(ui, "start.recent");
        for path in self.settings.recent.clone() {
            let (row, r) = ui.allocate_exact_size(vec2(wide, 30.0), Sense::click());
            if r.hovered() {
                ui.painter().rect_filled(row, tokens::RADIUS, tokens::SURFACE_RAISED);
            }
            let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let at = row.left_center() + vec2(8.0, 0.0);
            let used = text(ui.painter(), at, Align2::LEFT_CENTER, &name, Type::Strong, tokens::TEXT, 240.0);
            let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
            let at = at + vec2(used + 12.0, 0.0);
            text(
                ui.painter(),
                at,
                Align2::LEFT_CENTER,
                &folder,
                Type::Small,
                tokens::TEXT_MUTED,
                row.max.x - at.x - 8.0,
            );
            if r.clicked() {
                self.open(path);
            }
        }
    }
}

fn small(ui: &mut Ui, code: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    text(ui.painter(), rect.left_top(), Align2::LEFT_TOP, label(code), Type::Label, tokens::TEXT_MUTED, 200.0);
}
