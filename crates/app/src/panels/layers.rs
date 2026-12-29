//! The layers, the highest first.

use super::retopo::ends;
use super::scroll;
use crate::app::App;
use app_labels::{find, label, of};
use app_project::{FilterKind, Layer, LayerKind, Project};
use app_ui_kit::tokens;
use app_ui_kit::{Row, heading, icon, icon_button_at, list_row, menu_heading, menu_row, menu_under, name_field};
use egui::{Color32, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

const TALL: f32 = 38.0;

/// The words for a layer: his own, else those for what it is.
pub fn name_of(layer: &Layer) -> String {
    if layer.is_named || find(&format!("preset.{}", layer.name)).is_none() {
        layer.name.clone()
    } else {
        of("preset", &layer.name)
    }
}

impl App {
    pub fn paint_panels(&mut self, list: &mut Ui, side: &mut Ui) {
        let Some(project) = self.project() else { return };
        // After undo the layer may be gone.
        if self.chosen.layer.is_none_or(|id| project.layer(id).is_none()) {
            self.chosen.layer = project.layers.last().map(|l| l.id);
        }
        self.layer_head(list, &project);
        scroll(list, "layer list", |ui| self.layer_list(ui, &project));
        let Some(layer) = self.chosen.layer.and_then(|id| project.layer(id)).cloned() else { return };
        egui::ScrollArea::vertical()
            .id_salt(("layer side", layer.id))
            .auto_shrink([false, false])
            .show(side, |ui| self.layer_values(ui, &layer));
    }

    fn layer_head(&mut self, ui: &mut Ui, project: &Project) {
        let head = heading(ui, label("layer.layers"));
        let [bin, copy, add] = ends(head);
        let r = icon_button_at(ui, add, "plus", label("action.add"), false, true);
        let mut new = None;
        menu_under(&r, false, |ui| {
            if menu_row(ui, Some("fill"), label("layer.fill"), "", false, true) {
                new = Some(Layer::default());
            }
            if menu_row(ui, Some("brush"), label("layer.paint"), "", false, true) {
                new = Some(Layer::paint());
            }
            menu_heading(ui, label("layer.adjust"));
            for kind in FilterKind::ALL {
                if menu_row(ui, Some("adjust"), &of("filter", kind.code()), "", false, true) {
                    new = Some(Layer::adjust(*kind));
                }
            }
        });
        if let Some(layer) = new {
            self.add_layers("done.add_layer", vec![layer]);
        }
        let now = self.chosen.layer.and_then(|id| project.layer(id));
        if icon_button_at(ui, copy, "copy", label("action.duplicate"), false, now.is_some()).clicked()
            && let Some(layer) = now
        {
            self.add_layers("action.duplicate", vec![layer.clone()]);
        }
        if icon_button_at(ui, bin, "bin", label("action.delete"), false, now.is_some()).clicked()
            && let Some(layer) = now
        {
            self.delete_layer(layer.id);
        }
    }

    /// Over the chosen one, which the new one then is.
    pub fn add_layers(&mut self, name: &'static str, layers: Vec<Layer>) {
        let over = self.chosen.layer;
        let mut id = None;
        self.edit(name, |p| id = p.add_layers(layers, over));
        self.chosen.layer = id.or(over);
        self.chosen.open = [None; 3];
    }

    fn layer_list(&mut self, ui: &mut Ui, project: &Project) {
        let top = ui.cursor().min.y;
        let count = project.layers.len();
        let mut moved = None;
        for layer in project.layers.iter().rev() {
            let name = name_of(layer);
            let on = self.chosen.layer == Some(layer.id);
            let row = Row { words: &name, on, faded: !layer.on, tall: TALL, before: 76.0, ..Row::default() };
            let r = list_row(ui, layer.id, &row);
            let mid = r.rect.center().y;
            let at = |x: f32| Rect::from_center_size(pos2(r.rect.min.x + x, mid), vec2(tokens::THUMB, tokens::THUMB));
            let (shown, tip) = if layer.on { ("eye", "action.hide") } else { ("eyeoff", "action.show") };
            if icon_button_at(ui, at(16.0).shrink(1.0), shown, label(tip), false, true).clicked() {
                let id = layer.id;
                self.edit("done.layer", |p| p.layer_mut(id).into_iter().for_each(|l| l.on = !l.on));
            }
            self.layer_pictures(ui, layer, at(43.0), at(72.0));
            if r.clicked() && !on {
                self.chosen.layer = Some(layer.id);
                self.chosen.open = [None; 3];
            }
            if r.double_clicked() {
                self.chosen.renaming = Some((layer.id, name.clone()));
            }
            if let Some((id, words)) = &mut self.chosen.renaming
                && *id == layer.id
            {
                let field =
                    Rect::from_min_max(pos2(r.rect.min.x + 86.0, mid - 12.0), pos2(r.rect.max.x - 6.0, mid + 12.0));
                if name_field(ui, field, words) {
                    let (id, words) = (*id, words.trim().to_owned());
                    self.chosen.renaming = None;
                    if !words.is_empty() && words != name && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.edit("action.rename", |p| {
                            if let Some(l) = p.layer_mut(id) {
                                (l.name, l.is_named) = (words, true);
                            }
                        });
                    }
                }
            }
            if (r.dragged() || r.drag_stopped())
                && let Some(p) = ui.input(|i| i.pointer.latest_pos())
            {
                let place = (((p.y - top) / TALL).round().max(0.0) as usize).min(count);
                let y = top + place as f32 * TALL;
                if (p - r.rect.center()).y.abs() > TALL * 0.6 {
                    ui.painter().hline(r.rect.x_range(), y, Stroke::new(2.0, tokens::ACCENT));
                    if r.drag_stopped() {
                        moved = Some((layer.id, count - place));
                    }
                }
            }
        }
        if let Some((id, to)) = moved {
            self.chosen.layer = Some(id);
            self.edit("done.order", |p| {
                if let Some(from) = p.layers.iter().position(|l| l.id == id) {
                    let layer = p.layers.remove(from);
                    let to = if from < to { to - 1 } else { to };
                    p.layers.insert(to.min(p.layers.len()), layer);
                }
            });
        }
    }

    /// What it is, and what its mask looks like on the flat map.
    fn layer_pictures(&mut self, ui: &mut Ui, layer: &Layer, what: Rect, mask: Rect) {
        let edge = Stroke::new(1.0, tokens::SWATCH_EDGE);
        let faded = if layer.on { 1.0 } else { tokens::DISABLED };
        let sticker = layer.decal.as_ref().and_then(|d| self.decal_picture(ui.ctx(), &d.picture));
        match layer.kind {
            LayerKind::Fill if sticker.is_some() => {
                let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                if let Some(t) = sticker {
                    ui.painter().image(t.id(), what, whole, Color32::WHITE.gamma_multiply(faded));
                }
                ui.painter().rect_stroke(what, tokens::RADIUS_SMALL, edge, StrokeKind::Inside);
            }
            LayerKind::Fill => {
                let color = tokens::color(layer.color).gamma_multiply(faded);
                ui.painter().rect(what, tokens::RADIUS_SMALL, color, edge, StrokeKind::Inside);
            }
            kind => {
                ui.painter().rect(what, tokens::RADIUS_SMALL, tokens::SURFACE_SUNK, edge, StrokeKind::Inside);
                let name = if kind == LayerKind::Paint { "brush" } else { "adjust" };
                icon(ui.painter(), name, what.center(), tokens::ICON_SMALL, tokens::TEXT_MUTED);
            }
        }
        let has_mask = layer.decal.is_some()
            || !layer.masks.is_empty()
            || layer.has_painted_mask()
            || layer.kind == LayerKind::Paint;
        let thumb = self.thumbs.of(&self.engine, &self.render, layer.id).filter(|_| has_mask);
        if let Some(id) = thumb {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(id, mask, uv, Color32::WHITE.gamma_multiply(faded));
        } else {
            ui.painter().rect_filled(mask, tokens::RADIUS_SMALL, Color32::WHITE.gamma_multiply(0.85 * faded));
        }
        ui.painter().rect_stroke(mask, tokens::RADIUS_SMALL, edge, StrokeKind::Inside);
    }
}
