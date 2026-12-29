//! The layers, the highest first.

use super::inside::{List, Place, has_inside};
use super::retopo::ends;
use super::scroll;
use crate::app::App;
use app_labels::{find, label, of};
use app_project::{FilterKind, Layer, LayerKind, Project, Spot, Where};
use app_ui_kit::tokens;
use app_ui_kit::{
    Row, heading, icon, icon_button_at, list_row, menu_heading, menu_on_right, menu_row, menu_under, name_field,
};
use egui::{Color32, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

const TALL: f32 = 38.0;
/// How far in the layers of a group are.
pub const STEP: f32 = 12.0;

/// The words for a layer: his own, else those for what it is.
pub fn name_of(layer: &Layer) -> String {
    if layer.is_named || find(&format!("preset.{}", layer.name)).is_none() {
        layer.name.clone()
    } else {
        of("preset", &layer.name)
    }
}

impl App {
    /// After undo the layer may be gone.
    pub fn choose_a_layer(&mut self, project: &Project) {
        let layer = self.chosen.layer;
        if self.chosen.mask.is_some_and(|m| project.layer_of(m).is_none_or(|l| Some(l.id) != layer)) {
            self.choose_mask(None);
        }
        if self.chosen.layer.is_none_or(|id| project.layer(id).is_none()) {
            self.chosen.layer = project.layers.last().map(|l| l.id);
        }
        let layer = self.chosen.layer.and_then(|id| project.layer(id));
        self.chosen.more.retain(|id| project.layer(*id).is_some());
        self.chosen.item = self.chosen.item.filter(|id| layer.is_some_and(|l| l.has(*id)));
    }

    pub fn layer_side(&mut self, ui: &mut Ui, project: &Project) {
        let Some(layer) = self.chosen.layer.and_then(|id| project.layer(id)).cloned() else { return };
        egui::ScrollArea::vertical().id_salt(("layer side", layer.id)).auto_shrink([false, false]).show(ui, |ui| {
            let item = self.chosen.item;
            if let Some(mask) = item.and_then(|id| layer.mask(id)) {
                self.mask_values(ui, &layer, mask);
            } else if let Some(filter) = item.and_then(|id| layer.filter(id)) {
                self.filter_values(ui, &layer, filter);
            } else if let Some(spot) = self.chosen.mask {
                heading(ui, label("cover.master"));
                self.cover_values(ui, &layer, spot);
            } else {
                self.layer_values(ui, &layer);
            }
        });
    }

    pub fn layer_head(&mut self, ui: &mut Ui, project: &Project) {
        let [bin, copy, add] = ends(ui.max_rect());
        let r = icon_button_at(ui, add, "plus", label("action.add"), false, true);
        let mut new = None;
        menu_under(&r, false, |ui| {
            if menu_row(ui, Some("fill"), label("layer.fill"), "", false, true) {
                new = Some(Layer::default());
            }
            if menu_row(ui, Some("brush"), label("layer.paint"), "", false, true) {
                new = Some(Layer::paint());
            }
            if menu_row(ui, Some("folder"), label("layer.group"), "", false, true) {
                new = Some(Layer::group());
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
        if icon_button_at(ui, copy, "copy", label("action.duplicate"), false, now.is_some()).clicked() {
            self.duplicate_chosen();
        }
        if icon_button_at(ui, bin, "bin", label("action.delete"), false, now.is_some()).clicked() {
            self.delete_layers();
        }
    }

    /// Over the chosen one, or in it if it is a group. The new one is chosen then.
    pub fn add_layers(&mut self, name: &'static str, layers: Vec<Layer>) {
        let over = self.chosen.layer;
        let is_group = self.project().is_some_and(|p| over.and_then(|id| p.layer(id)).is_some_and(Layer::is_group));
        let place = if is_group { Where::Into } else { Where::Over };
        let mut id = None;
        self.edit(name, |p| {
            let old: Vec<u64> = p.layers.iter().map(|l| l.id).collect();
            id = p.add_layers_at(layers, over.map(|o| (o, place)));
            let new: Vec<u64> = p.layers.iter().map(|l| l.id).filter(|l| !old.contains(l)).collect();
            Self::hold_within(p, &new);
        });
        self.choose_layer(id.or(over));
    }

    pub fn layer_list(&mut self, ui: &mut Ui, project: &Project) {
        scroll(ui, "layer list", |ui| self.layers(ui, project));
    }

    fn layers(&mut self, ui: &mut Ui, project: &Project) {
        let mut places: Vec<Place> = Vec::new();
        let mut held = None;
        let mut over = None;
        for layer in project
            .layers
            .iter()
            .rev()
            .filter(|l| l.parent.is_none() || self.is_listed(project, l))
            .cloned()
            .collect::<Vec<_>>()
        {
            let layer = &layer;
            let name = name_of(layer);
            let on = self.chosen.layer == Some(layer.id) || self.chosen.more.contains(&layer.id);
            let is_full = has_inside(layer) || layer.is_group();
            let after = if is_full { 20.0 } else { 0.0 };
            let is_here = on && self.chosen.item.is_none();
            let deep = project.parents(layer.id).len() as f32 * STEP + if layer.clip { STEP } else { 0.0 };
            let row = Row {
                words: &name,
                on: is_here,
                faded: !layer.on,
                tall: TALL,
                before: 76.0 + deep,
                after,
                ..Row::default()
            };
            let r = list_row(ui, layer.id, &row);
            let is_line = self.press_line(ui, project, layer, over, &r);
            over = Some(layer.id);
            places.push(Place { rect: r.rect, layer: layer.id, item: None });
            let mid = r.rect.center().y;
            let at = |x: f32| Rect::from_center_size(pos2(r.rect.min.x + x, mid), vec2(tokens::THUMB, tokens::THUMB));
            let (shown, tip) = if layer.on { ("eye", "action.hide") } else { ("eyeoff", "action.show") };
            if icon_button_at(ui, at(16.0).shrink(1.0), shown, label(tip), false, true).clicked() {
                let id = layer.id;
                self.edit("done.layer", |p| p.layer_mut(id).into_iter().for_each(|l| l.on = !l.on));
            }
            if layer.clip {
                icon(ui.painter(), "clip", at(22.0 + deep).center(), tokens::ICON_SMALL * 0.8, tokens::TEXT_MUTED);
            }
            self.layer_pictures(ui, layer, at(43.0 + deep), at(72.0 + deep));
            self.drop_mask(ui, layer, Spot::Master(layer.id), r.rect);
            let is_open = is_full && self.open_layers.contains(&layer.id);
            if is_full {
                let place = Rect::from_center_size(pos2(r.rect.max.x - 13.0, mid), vec2(18.0, 24.0));
                let name = if is_open { "down" } else { "right" };
                if icon_button_at(ui, place, name, label("layer.fold"), false, true).clicked() {
                    if is_open {
                        self.open_layers.remove(&layer.id);
                    } else {
                        self.open_layers.insert(layer.id);
                    }
                }
            }
            if r.clicked() && !is_line {
                let held = ui.input(|i| i.modifiers);
                self.press_layer(project, layer.id, held);
            }
            menu_on_right(&r, |ui| self.layer_menu(ui, project, layer));
            if r.double_clicked() {
                self.chosen.renaming = Some((layer.id, name.clone()));
            }
            if let Some((id, words)) = &mut self.chosen.renaming
                && *id == layer.id
            {
                let field = Rect::from_min_max(
                    pos2(r.rect.min.x + 86.0 + deep, mid - 12.0),
                    pos2(r.rect.max.x - 6.0, mid + 12.0),
                );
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
            if r.dragged() || r.drag_stopped() {
                held = Some((layer.id, r.rect, r.drag_stopped()));
            }
            if is_open {
                self.inside_rows(ui, layer, &List::ALL, Some(&mut places));
            }
        }
        if let Some((id, rect, ends)) = held {
            self.carry_layer(ui, project, &places, id, rect, ends);
        }
        self.carry_item(ui, &places);
        self.end_mask_drag(ui);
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
                let name = match kind {
                    LayerKind::Paint => "brush",
                    LayerKind::Group => "folder",
                    _ => "adjust",
                };
                icon(ui.painter(), name, what.center(), tokens::ICON_SMALL, tokens::TEXT_MUTED);
            }
        }
        let r = ui.interact(what, ui.scope_id().with(("content", layer.id)), egui::Sense::click());
        if r.clicked() {
            self.choose_layer(Some(layer.id));
        }
        if self.chosen.layer == Some(layer.id) && self.chosen.mask.is_none() && self.chosen.item.is_none() {
            super::covers::chosen_edge(ui, what);
        }
        self.cover_picture(ui, layer, Spot::Master(layer.id), mask);
    }
}
