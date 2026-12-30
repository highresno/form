//! The bar on top: what is open, the four workspaces, and out.

use crate::app::{App, Workspace};
use crate::keys;
use crate::view::tip;
use crate::work::Want;
use app_labels::label;
use app_ui_kit::tokens::{self, Type};
use app_ui_kit::{button, icon, icon_button, menu_row, menu_under, note_line, separator, tab, text, toggle};
use egui::{Align2, Rect, Sense, Ui, UiBuilder, pos2, vec2};

impl App {
    pub fn top_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let lay = |ui: &mut Ui, rect: Rect, layout: egui::Layout| {
            let mut own = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
            own.spacing_mut().item_spacing.x = tokens::SPACE_1;
            own
        };
        let center = egui::Align::Center;
        let mut left = lay(ui, rect.shrink2(vec2(8.0, 0.0)), egui::Layout::left_to_right(center));
        self.file_menu(&mut left);
        let can = self.doc.as_ref().map_or((false, false), |d| (d.store.can_undo(), d.store.can_redo()));
        if self.doc.is_some() {
            if icon_button(&mut left, "undo", &tip("action.undo", "Ctrl+Z"), false, can.0).clicked() {
                self.undo(true);
            }
            if icon_button(&mut left, "redo", &tip("action.redo", "Ctrl+Shift+Z"), false, can.1).clicked() {
                self.undo(false);
            }
        }
        let mut right = lay(ui, rect.shrink2(vec2(6.0, 0.0)), egui::Layout::right_to_left(center));
        self.update_button(&mut right);
        if self.doc.is_none() {
            return;
        }
        let words: Vec<&str> = Workspace::ALL.iter().map(|w| label(w.code())).collect();
        let wide: f32 = words
            .iter()
            .map(|w| ui.painter().layout_no_wrap((*w).to_owned(), Type::Strong.font(), tokens::TEXT).size().x + 24.0)
            .sum::<f32>()
            + 3.0 * 18.0;
        let place = Rect::from_center_size(rect.center(), vec2(wide + 8.0, rect.height()));
        let mut mid = lay(ui, place, egui::Layout::left_to_right(center));
        mid.spacing_mut().item_spacing.x = 0.0;
        let is_baked = self.is_baked();
        for (i, w) in Workspace::ALL.into_iter().enumerate() {
            if i > 0 {
                let (gap, _) = mid.allocate_exact_size(vec2(18.0, 20.0), Sense::hover());
                icon(mid.painter(), "right", gap.center(), 12.0, tokens::EDGE);
            }
            // The maps are older than the quads.
            let dot = w == Workspace::Bake && !is_baked && self.bakes > 0;
            if tab(&mut mid, words[i], self.workspace == w, dot, ["Alt+1", "Alt+2", "Alt+3", "Alt+4"][i]).clicked() {
                self.go_to(w);
            }
        }
        let r = button(&mut right, Some("export"), label("action.export"), true);
        menu_under(&r, true, |ui| self.export_menu(ui));
        let r = icon_button(&mut right, "settings", label("action.keys"), false, true);
        menu_under(&r, true, |ui| {
            ui.set_width(280.0);
            for (code, keys) in keys::LIST {
                note_line(ui, label(code), keys);
            }
        });
        self.layout_menu(&mut right);
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        let (name, is_saved) = match &self.doc {
            Some(d) => (d.store.get().name.clone(), d.store.is_saved() && d.path.is_some()),
            None => (label("app.name").to_owned(), true),
        };
        let words = ui.painter().layout_no_wrap(name.clone(), Type::Strong.font(), tokens::TEXT).size().x.min(220.0);
        let (rect, r) = ui.allocate_exact_size(vec2(words + 62.0, tokens::CONTROL), Sense::click());
        if r.hovered() {
            ui.painter().rect_filled(rect, tokens::RADIUS, tokens::SURFACE_HOVER);
        }
        logo(ui.painter(), Rect::from_center_size(pos2(rect.min.x + 14.0, rect.center().y), vec2(18.0, 18.0)));
        let at = pos2(rect.min.x + 32.0, rect.center().y);
        let wide = text(ui.painter(), at, Align2::LEFT_CENTER, &name, Type::Strong, tokens::TEXT, 220.0);
        if !is_saved {
            ui.painter().circle_filled(at + vec2(wide + 8.0, 1.0), 2.5, tokens::TEXT_MUTED);
        }
        icon(ui.painter(), "down", pos2(rect.max.x - 10.0, rect.center().y), 12.0, tokens::TEXT_MUTED);
        menu_under(&r, false, |ui| {
            ui.set_width(tokens::MENU_WIDTH + 40.0);
            if menu_row(ui, Some("plus"), label("action.new"), "Ctrl+N", false, true) {
                self.new_file();
            }
            if menu_row(ui, Some("cube"), label("action.open_model"), "Ctrl+I", false, true) {
                self.ask_open(Want::Model);
            }
            if menu_row(ui, Some("folder"), label("action.open_project"), "Ctrl+O", false, true) {
                self.ask_open(Want::Project);
            }
            let has = self.doc.is_some();
            if menu_row(ui, Some("save"), label("action.save"), "Ctrl+S", false, has) {
                self.save(false);
            }
            if menu_row(ui, Some("save"), label("action.save_as"), "Ctrl+Shift+S", false, has) {
                self.save(true);
            }
            if has {
                separator(ui);
                if menu_row(ui, Some("grid"), label("action.start"), "", false, true) {
                    self.go_start();
                }
            }
        });
    }

    fn export_menu(&mut self, ui: &mut Ui) {
        ui.set_width(250.0);
        let s = &mut self.settings;
        for (code, on) in [
            ("export.glb", &mut s.export_glb),
            ("export.obj", &mut s.export_obj),
            ("export.textures", &mut s.export_textures),
            ("export.inside", &mut s.export_inside),
            ("export.maps", &mut s.export_baked),
        ] {
            if toggle(ui, label(code), *on) {
                *on = !*on;
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            if button(ui, Some("folder"), label("export.choose"), self.is_shaped()).clicked() {
                self.pick(Want::ExportTo);
                ui.close();
            }
        });
        ui.add_space(4.0);
    }
}

/// Four quads of a sheet that is bent.
pub fn logo(painter: &egui::Painter, rect: Rect) {
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * rect.width();
    let quads = [
        ([(0.5, 0.02), (0.95, 0.26), (0.5, 0.5), (0.05, 0.26)], tokens::BRAND[1]),
        ([(0.05, 0.26), (0.5, 0.5), (0.5, 0.98), (0.05, 0.74)], tokens::BRAND[2]),
        ([(0.95, 0.26), (0.5, 0.5), (0.5, 0.98), (0.95, 0.74)], tokens::BRAND[3]),
    ];
    for (points, color) in quads {
        let points = points.map(|(x, y)| at(x, y)).to_vec();
        painter.add(egui::Shape::convex_polygon(points, color, egui::Stroke::new(1.0, tokens::BRAND[0])));
    }
}
