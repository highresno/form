//! Layers among each other: more than one chosen, groups, clipping, and what a layer row has in its menu.

use super::inside::Place;
use crate::app::App;
use app_labels::label;
use app_project::{Layer, Project, Spot, Where};
use app_ui_kit::tokens;
use app_ui_kit::{menu_row, separator};
use egui::{Key, Modifiers, Rect, Response, Stroke, StrokeKind, Ui, pos2};

/// How near the line between two layers a press with Alt counts.
const NEAR: f32 = 6.0;

/// The next one below it that it can be clipped to.
fn has_below(project: &Project, layer: &Layer) -> bool {
    project.layers.iter().take_while(|l| l.id != layer.id).any(|l| l.parent == layer.parent)
}

impl App {
    /// All the layers he has chosen, the lowest first.
    pub fn chosen_layers(&self) -> Vec<u64> {
        let Some(p) = self.project() else { return Vec::new() };
        let is_chosen = |id: &u64| self.chosen.layer == Some(*id) || self.chosen.more.contains(id);
        p.layers.iter().map(|l| l.id).filter(is_chosen).collect()
    }

    /// He pressed a row: with Ctrl one more, with Shift all on the way.
    pub fn press_layer(&mut self, project: &Project, id: u64, held: Modifiers) {
        let Some(now) = self.chosen.layer.filter(|now| *now != id && (held.command || held.shift)) else {
            self.choose_layer(Some(id));
            return;
        };
        if held.command {
            match self.chosen.more.iter().position(|m| *m == id) {
                Some(i) => drop(self.chosen.more.remove(i)),
                None => self.chosen.more.push(id),
            }
            return;
        }
        let place = |id: u64| project.layers.iter().position(|l| l.id == id).unwrap_or(0);
        let (a, b) = (place(now).min(place(id)), place(now).max(place(id)));
        self.chosen.more = project.layers[a..=b].iter().map(|l| l.id).filter(|l| *l != now).collect();
    }

    pub fn is_open(&self, layer: &Layer) -> bool {
        self.open_layers.contains(&layer.id)
    }

    /// Whether its row is there: no group it is in is folded.
    pub fn is_listed(&self, project: &Project, layer: &Layer) -> bool {
        layer.parent.is_none() || project.parents(layer.id).iter().all(|p| self.open_layers.contains(p))
    }

    pub fn group_chosen(&mut self) {
        let ids = self.chosen_layers();
        let mut group = None;
        self.edit("layer.group_these", |p| group = p.group_layers(&ids));
        if let Some(id) = group {
            self.choose_layer(Some(id));
            self.open_layers.insert(id);
        }
    }

    fn ungroup_chosen(&mut self) {
        let Some(p) = self.project() else { return };
        let groups: Vec<u64> =
            self.chosen_layers().into_iter().filter(|id| p.layer(*id).is_some_and(Layer::is_group)).collect();
        let Some(first) = groups.first() else { return };
        let inner = p.layers.iter().rev().find(|l| l.parent == Some(*first)).map(|l| l.id);
        self.edit("layer.ungroup", |p| groups.iter().for_each(|id| p.ungroup(*id)));
        self.choose_layer(inner);
    }

    fn clip(&mut self, project: &Project, id: u64) {
        let Some(layer) = project.layer(id) else { return };
        if layer.clip || has_below(project, layer) {
            self.edit(clip_words(layer), |p| p.layer_mut(id).into_iter().for_each(|l| l.clip = !l.clip));
        }
    }

    pub fn duplicate_chosen(&mut self) {
        let Some(p) = self.project() else { return };
        let ids = self.chosen_layers();
        let Some(top) = ids.last().copied() else { return };
        // What lies in a chosen group comes with it.
        let own: Vec<Layer> = ids
            .iter()
            .filter(|id| !p.parents(**id).iter().any(|up| ids.contains(up)))
            .flat_map(|id| p.block(*id))
            .collect();
        let mut new = None;
        self.edit("action.duplicate", |p| new = p.add_layers(own, Some(top)));
        self.choose_layer(new.or(Some(top)));
    }

    pub fn delete_layers(&mut self) {
        let Some(p) = self.project() else { return };
        let ids = self.chosen_layers();
        self.edit("done.delete", |p| p.delete_layers(&ids));
        let Some(left) = self.project() else { return };
        // The nearest one below what went, else the lowest.
        let below = p.layers.iter().take_while(|l| !ids.contains(&l.id)).filter(|l| left.layer(l.id).is_some()).last();
        self.choose_layer(below.or(left.layers.first()).map(|l| l.id));
    }

    pub fn group_keys(&mut self, ui: &Ui) {
        let hit = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        if hit(Modifiers::COMMAND | Modifiers::ALT, Key::G)
            && let (Some(p), Some(id)) = (self.project(), self.chosen.layer)
        {
            self.clip(&p, id);
        }
        if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::G) {
            self.ungroup_chosen();
        }
        if hit(Modifiers::COMMAND, Key::G) {
            self.group_chosen();
        }
    }

    /// With Alt on the line between two layers. `over`: the one above this row. True: that was it.
    pub fn press_line(&mut self, ui: &Ui, project: &Project, layer: &Layer, over: Option<u64>, r: &Response) -> bool {
        let Some(at) = ui.input(|i| i.pointer.latest_pos().filter(|_| i.modifiers.alt)) else { return false };
        if !r.contains_pointer() {
            return false;
        }
        let id = if r.rect.max.y - at.y < NEAR {
            layer.id
        } else if let Some(over) = over.filter(|_| at.y - r.rect.min.y < NEAR) {
            over
        } else {
            return false;
        };
        ui.set_cursor_icon(egui::CursorIcon::VerticalText);
        if r.clicked() {
            self.clip(project, id);
        }
        true
    }

    pub fn layer_menu(&mut self, ui: &mut Ui, project: &Project, layer: &Layer) {
        if !self.chosen_layers().contains(&layer.id) {
            self.choose_layer(Some(layer.id));
        }
        if menu_row(ui, None, label("action.rename"), "F2", false, true) {
            self.chosen.renaming = Some((layer.id, super::name_of(layer)));
        }
        if menu_row(ui, Some("copy"), label("action.duplicate"), "Shift+D", false, true) {
            self.duplicate_chosen();
        }
        if menu_row(ui, Some("bin"), label("action.delete"), "Delete", false, true) {
            self.delete_layers();
        }
        separator(ui);
        if menu_row(ui, Some("folder"), label("layer.group_these"), "Ctrl+G", false, true) {
            self.group_chosen();
        }
        if layer.is_group() && menu_row(ui, None, label("layer.ungroup"), "Ctrl+Shift+G", false, true) {
            self.ungroup_chosen();
        }
        let can = layer.clip || has_below(project, layer);
        if menu_row(ui, Some("clip"), label(clip_words(layer)), "", false, can) {
            self.clip(project, layer.id);
        }
        separator(ui);
        if menu_row(ui, Some("select"), label("pick.to_mask"), "", false, self.has_selection()) {
            self.mask_from_pick();
        }
        if menu_row(ui, Some("save"), label("own.keep"), "", false, self.can_keep()) {
            self.keep_recipe();
        }
        self.paste_rows(ui, layer, Spot::Master(layer.id));
    }

    // ---- dragging ----

    /// Shows where the chosen layers would go, and moves them when he lets go.
    pub fn carry_layer(&mut self, ui: &Ui, project: &Project, places: &[Place], id: u64, from: Rect, ends: bool) {
        let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
        if from.contains(at) {
            return;
        }
        let Some((to, mark)) = target(project, places, at, |l| self.is_open(l)) else { return };
        let ids = if self.chosen_layers().contains(&id) { self.chosen_layers() } else { vec![id] };
        if ids.contains(&to.0) || project.parents(to.0).iter().any(|p| ids.contains(p)) {
            return;
        }
        let line = Stroke::new(2.0, tokens::ACCENT);
        if mark.height() > 0.0 {
            ui.painter().rect_stroke(mark, 0.0, line, StrokeKind::Inside);
        } else {
            ui.painter().hline(mark.x_range(), mark.min.y, line);
        }
        if ends {
            self.edit("done.order", |p| p.move_layers(&ids, to));
            if to.1 == Where::Into {
                self.open_layers.insert(to.0);
            }
            if !ids.contains(&self.chosen.layer.unwrap_or(0)) {
                self.choose_layer(Some(id));
            }
        }
    }
}

fn clip_words(layer: &Layer) -> &'static str {
    if layer.clip { "layer.unclip" } else { "layer.clip" }
}

/// What a layer let go of there goes beside, and the line or the frame that shows it.
fn target(
    project: &Project,
    places: &[Place],
    at: egui::Pos2,
    is_open: impl Fn(&Layer) -> bool,
) -> Option<((u64, Where), Rect)> {
    let last = places.last()?;
    let line = |rect: Rect, y: f32| Rect::from_min_max(pos2(rect.min.x, y), pos2(rect.max.x, y));
    let Some(place) = places.iter().find(|p| at.y >= p.rect.min.y && at.y < p.rect.max.y) else {
        if at.y < last.rect.max.y {
            let first = places.first()?;
            return Some(((first.layer, Where::Over), line(first.rect, first.rect.min.y)));
        }
        // Below all of them: out of every group.
        let root = project.parents(last.layer).last().copied().unwrap_or(last.layer);
        return Some(((root, Where::Under), line(last.rect, last.rect.max.y)));
    };
    let layer = project.layer(place.layer)?;
    let part = (at.y - place.rect.min.y) / place.rect.height();
    if place.item.is_some() {
        let place_ = if layer.is_group() { Where::Into } else { Where::Under };
        let own = places.iter().rfind(|p| p.layer == place.layer).unwrap_or(place);
        return Some(((layer.id, place_), line(own.rect, own.rect.max.y)));
    }
    if layer.is_group() && part > 0.3 && (part < 0.7 || is_open(layer)) {
        return Some(((layer.id, Where::Into), place.rect));
    }
    if part < 0.5 {
        return Some(((layer.id, Where::Over), line(place.rect, place.rect.min.y)));
    }
    Some(((layer.id, Where::Under), line(place.rect, place.rect.max.y)))
}
