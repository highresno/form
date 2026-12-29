//! Masks painted by hand. Every one of them has the same small picture, clicks, menu, drag and values, wherever it is.

use crate::app::{App, Workspace};
use crate::view::tip;
use app_engine::{Channel, Seen};
use app_labels::label;
use app_project::{Cover, Layer, LayerKind, Spot};
use app_ui_kit::tokens;
use app_ui_kit::{
    Did, Spec, color_field, heading, icon_button, menu_on_right, menu_row, separator, toggle, value, words,
};
use egui::{Color32, CursorIcon, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// Black to paint with, white to erase with: so it is every time he goes into a mask.
pub const INK: [f32; 2] = [0.0, 1.0];

/// How far a softened or moved edge can reach, as part of the size of the model.
const FEATHER: f32 = 0.1;
const EXPAND: f32 = 0.05;

const WHOLE: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };

/// Around the small picture of what the brush is for.
pub fn chosen_edge(ui: &Ui, rect: Rect) {
    ui.painter().rect_stroke(
        rect.expand(2.0),
        tokens::RADIUS_SMALL + 1,
        Stroke::new(1.5, tokens::ACCENT),
        StrokeKind::Inside,
    );
}

impl App {
    /// Goes into a mask, or back to what the layer is made of.
    pub fn choose_mask(&mut self, mask: Option<Spot>) {
        if mask == self.chosen.mask {
            return;
        }
        self.chosen.mask = mask;
        self.last_painted = None;
        (self.ink, self.is_alone) = (INK, false);
    }

    fn cover_now(&self) -> Option<Cover> {
        self.project()?.cover(self.chosen.mask?).cloned()
    }

    pub fn sees_alone(&self) -> bool {
        self.is_alone && self.workspace == Workspace::Paint && self.cover_now().is_some()
    }

    /// Whether what the chosen mask hides is coloured on the model.
    pub fn has_overlay(&self) -> bool {
        self.settings.overlay
            && self.workspace == Workspace::Paint
            && !self.sees_alone()
            && self.channel != Some(Channel::Mask)
            && self.cover_now().is_some_and(|c| c.on)
            && self.project().is_some_and(|p| self.chosen.layer.and_then(|id| p.layer(id)).is_some_and(|l| l.on))
    }

    /// The mask that the engine should keep a picture of.
    pub fn seen_mask(&self) -> Option<Seen> {
        if self.sees_alone() || self.has_overlay() {
            return self.chosen.mask.map(Seen::One);
        }
        self.chosen.layer.filter(|_| self.channel == Some(Channel::Mask)).map(Seen::Whole)
    }

    fn edit_cover(&mut self, name: &'static str, spot: Spot, change: impl FnOnce(&mut Cover)) {
        self.apply(Did::Done, name, |p| p.cover_mut(spot).map(change).unwrap_or_default());
    }

    /// The small picture of a mask, and all that can be done with it there.
    pub fn cover_picture(&mut self, ui: &mut Ui, layer: &Layer, spot: Spot, rect: Rect) {
        let Some(cover) = layer.cover(spot) else { return };
        let faded = if layer.on { 1.0 } else { tokens::DISABLED };
        let painter = ui.painter();
        match self.thumbs.of(&self.engine, &self.render, spot) {
            Some(id) if cover.on => {
                painter.image(id, rect, WHOLE, Color32::WHITE.gamma_multiply(faded));
            }
            _ => {
                painter.rect_filled(rect, tokens::RADIUS_SMALL, Color32::WHITE.gamma_multiply(0.85 * faded));
            }
        }
        painter.rect_stroke(rect, tokens::RADIUS_SMALL, Stroke::new(1.0, tokens::SWATCH_EDGE), StrokeKind::Inside);
        if !cover.on {
            let (inner, line) = (rect.shrink(2.0), Stroke::new(2.0, tokens::DANGER));
            painter.line_segment([inner.left_top(), inner.right_bottom()], line);
            painter.line_segment([inner.right_top(), inner.left_bottom()], line);
        }
        if self.chosen.mask == Some(spot) {
            chosen_edge(ui, rect);
        }
        let r = ui.interact(rect, ui.scope_id().with(("mask", spot)), Sense::click_and_drag());
        if r.clicked() {
            let held = ui.input(|i| i.modifiers);
            if held.shift {
                self.edit_cover(on_or_off(cover), spot, |c| c.on = !c.on);
            } else {
                let again = self.chosen.mask == Some(spot) && self.is_alone;
                self.go_into(layer.id, spot);
                self.is_alone = held.alt && !again;
            }
        }
        if r.drag_started() {
            self.mask_drag = Some(spot);
        }
        if self.mask_drag == Some(spot) {
            self.carry(ui, spot, rect);
        }
        menu_on_right(&r, |ui| self.cover_menu(ui, layer.id, spot, cover));
        app_ui_kit::tip(r, label("cover.master"));
    }

    fn go_into(&mut self, layer: u64, spot: Spot) {
        if self.chosen.layer != Some(layer) {
            (self.chosen.layer, self.chosen.open) = (Some(layer), [None; 3]);
        }
        self.choose_mask(Some(spot));
    }

    fn cover_menu(&mut self, ui: &mut Ui, layer: u64, spot: Spot, cover: &Cover) {
        let name = on_or_off(cover);
        if menu_row(ui, Some(if cover.on { "eyeoff" } else { "eye" }), label(name), "Shift", false, true) {
            self.edit_cover(name, spot, |c| c.on = !c.on);
        }
        if menu_row(ui, Some("invert"), label("cover.invert"), "", false, true) {
            self.edit_cover("cover.invert", spot, |c| c.invert = !c.invert);
        }
        for (code, black) in [("cover.white", false), ("cover.black", true)] {
            if menu_row(ui, Some("fill"), label(code), "", false, true) {
                self.edit_cover(code, spot, |c| c.fill(black));
            }
        }
        if menu_row(ui, Some("bin"), label("cover.clear"), "", false, *cover != Cover::default()) {
            self.edit_cover("cover.clear", spot, Cover::clear);
        }
        separator(ui);
        let is_alone = self.is_alone && self.chosen.mask == Some(spot);
        if menu_row(ui, Some("mask"), label("cover.alone"), "Alt", is_alone, true) {
            self.go_into(layer, spot);
            self.is_alone = !is_alone;
        }
        if menu_row(ui, Some("compare"), label("cover.overlay"), "\\", self.settings.overlay, true) {
            self.settings.overlay = !self.settings.overlay;
        }
    }

    // ---- to another layer ----

    /// The mask hangs under the pointer.
    fn carry(&mut self, ui: &Ui, spot: Spot, rect: Rect) {
        if ui.input(|i| i.key_pressed(Key::Escape) || i.pointer.secondary_pressed()) {
            self.mask_drag = None;
            return;
        }
        let Some(at) = ui.input(|i| i.pointer.latest_pos()).filter(|at| !rect.contains(*at)) else { return };
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("mask drag"));
        let painter = ui.ctx().layer_painter(layer);
        let place = Rect::from_min_size(at + vec2(10.0, 8.0), rect.size());
        if let Some(id) = self.thumbs.of(&self.engine, &self.render, spot) {
            painter.image(id, place, WHOLE, Color32::WHITE.gamma_multiply(0.8));
        }
        painter.rect_stroke(place, tokens::RADIUS_SMALL, Stroke::new(1.0, tokens::ACCENT), StrokeKind::Inside);
        let copies = ui.input(|i| i.modifiers.alt);
        ui.set_cursor_icon(if copies { CursorIcon::Copy } else { CursorIcon::Grabbing });
    }

    /// Takes the mask he drags, when he lets go of it over `row`.
    pub fn drop_mask(&mut self, ui: &Ui, layer: &Layer, row: Rect) {
        let Some(from) = self.mask_drag else { return };
        let to = Spot::Master(layer.id);
        let is_over = ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| row.intersect(ui.clip_rect()).contains(p));
        if !is_over || from == to {
            return;
        }
        ui.painter().rect_stroke(row, 0.0, Stroke::new(2.0, tokens::ACCENT), StrokeKind::Inside);
        if !ui.input(|i| i.pointer.any_released()) {
            return;
        }
        self.mask_drag = None;
        let copies = ui.input(|i| i.modifiers.alt);
        self.edit(if copies { "cover.copied" } else { "cover.replaced" }, |p| {
            let Some(moved) = p.cover(from).cloned() else { return };
            if let Some(old) = p.cover_mut(from).filter(|_| !copies) {
                old.clear();
            }
            if let Some(new) = p.cover_mut(to) {
                *new = moved;
            }
        });
        self.go_into(layer.id, to);
    }

    /// He let go of it where there is no layer.
    pub fn end_mask_drag(&mut self, ui: &Ui) {
        if self.mask_drag.is_some() && !ui.input(|i| i.pointer.any_down()) {
            self.mask_drag = None;
        }
    }

    // ---- its values ----

    pub fn cover_values(&mut self, ui: &mut Ui, spot: Spot, cover: &Cover) {
        heading(ui, label("cover.master"));
        let mut v = [cover.density, cover.feather, cover.expand];
        let far = Spec { range: [-EXPAND, EXPAND], ..Spec::new(0.0, EXPAND, 0.0).percent() };
        let all: [(&'static str, Spec, fn(&mut Cover) -> &mut f32); 3] = [
            ("cover.density", Spec::part(1.0), |c| &mut c.density),
            ("cover.feather", Spec::new(0.0, FEATHER, 0.0).percent().curved(), |c| &mut c.feather),
            ("cover.expand", far, |c| &mut c.expand),
        ];
        for ((code, spec, get), v) in all.into_iter().zip(&mut v) {
            let did = value(ui, label(code), v, spec);
            self.apply(did, code, |p| p.cover_mut(spot).into_iter().for_each(|c| *get(c) = *v));
        }
        ui.add_space(tokens::SPACE_2);
        ui.horizontal(|ui| {
            ui.add_space(tokens::SPACE_2);
            ui.spacing_mut().item_spacing.x = tokens::SPACE_1;
            if icon_button(ui, "invert", label("cover.invert"), cover.invert, true).clicked() {
                self.edit_cover("cover.invert", spot, |c| c.invert = !c.invert);
            }
            let name = on_or_off(cover);
            if icon_button(ui, if cover.on { "eye" } else { "eyeoff" }, label(name), false, true).clicked() {
                self.edit_cover(name, spot, |c| c.on = !c.on);
            }
            if icon_button(ui, "mask", label("cover.alone"), self.is_alone, true).clicked() {
                self.is_alone = !self.is_alone;
            }
            for (code, black) in [("cover.white", false), ("cover.black", true)] {
                let (rect, r) =
                    ui.allocate_exact_size(vec2(tokens::CONTROL_SMALL, tokens::CONTROL_SMALL), Sense::click());
                let edge = if r.hovered() { tokens::TEXT } else { tokens::SWATCH_EDGE };
                let fill = tokens::color([if black { 0.0 } else { 1.0 }; 3]);
                let place = rect.shrink(5.0);
                ui.painter().rect(place, tokens::RADIUS_SMALL, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
                if app_ui_kit::tip(r, label(code)).clicked() {
                    self.edit_cover(code, spot, |c| c.fill(black));
                }
            }
            if icon_button(ui, "bin", label("cover.clear"), false, *cover != Cover::default()).clicked() {
                self.edit_cover("cover.clear", spot, Cover::clear);
            }
        });
        ui.add_space(tokens::SPACE_2);
        if toggle(ui, label("cover.overlay"), self.settings.overlay) {
            self.settings.overlay = !self.settings.overlay;
        }
        value(ui, label("cover.overlay_strength"), &mut self.settings.overlay_strength, Spec::part(0.5));
        let rect = words(ui, label("cover.overlay_color"));
        let own = Rect::from_center_size(rect.right_center() - vec2(24.0, 0.0), vec2(44.0, 20.0));
        color_field(ui, own, "overlay", &mut self.settings.overlay_color);
    }

    // ---- the brush ----

    fn paints_a_mask(&self) -> bool {
        let kind = self.project().and_then(|p| Some(p.layer(self.chosen.layer?)?.kind));
        self.chosen.mask.is_some() || kind.is_some_and(|k| k != LayerKind::Paint)
    }

    /// What the brush lays on, in front of what X changes it with.
    pub fn brush_colors(&mut self, ui: &mut Ui) {
        let is_mask = self.paints_a_mask();
        let mut both = if is_mask { self.ink.map(|v| [v; 3]) } else { [self.settings.color, self.settings.back] };
        for (color, id) in both.iter_mut().zip(["brush", "back"]) {
            let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
            let rect = if id == "back" { rect.shrink(3.0) } else { rect };
            color_field(ui, rect, id, color);
        }
        if is_mask {
            self.ink = both.map(|[r, g, b]| r * 0.3 + g * 0.59 + b * 0.11);
        } else {
            [self.settings.color, self.settings.back] = both;
        }
        if icon_button(ui, "swap", &tip("paint.swap", "X"), false, true).clicked() {
            self.swap_colors();
        }
        ui.add_space(tokens::SPACE_1);
    }

    fn swap_colors(&mut self) {
        if self.paints_a_mask() {
            self.ink.swap(0, 1);
        } else {
            std::mem::swap(&mut self.settings.color, &mut self.settings.back);
        }
    }

    pub fn mask_keys(&mut self, ui: &Ui) {
        if self.workspace != Workspace::Paint {
            return;
        }
        let hit = |k: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if hit(Key::X) {
            self.swap_colors();
        }
        if hit(Key::D) {
            if self.paints_a_mask() {
                self.ink = INK;
            } else {
                [self.settings.color, self.settings.back] = INK.map(|v| [v; 3]);
            }
        }
        if hit(Key::Backslash) {
            self.settings.overlay = !self.settings.overlay;
        }
    }
}

fn on_or_off(cover: &Cover) -> &'static str {
    if cover.on { "cover.disable" } else { "cover.enable" }
}
