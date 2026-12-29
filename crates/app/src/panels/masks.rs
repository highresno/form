//! Everything about the chosen layer: how it looks, where it shows, and its smart filters.

use super::inside::List;
use super::layers::name_of;
use super::retopo::ends;
use crate::app::App;
use app_labels::{label, of};
use app_project::{Blend, Decal, Filter, FilterKind, Layer, LayerKind, Mask, MaskKind, MaskMode, PatternKind, Spot};
use app_ui_kit::{
    Did, Pick, Spec, chip, color_field, dropdown, heading, icon_button_at, menu_heading, menu_row, menu_under, toggle,
    value, words,
};
use egui::{Rect, Ui, vec2};

fn choose<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    family: &str,
    all: &[T],
    now: T,
    code: fn(T) -> &'static str,
) -> Option<T> {
    let rect = words(ui, name);
    let all: Vec<Pick<T>> = all.iter().map(|k| Pick { value: *k, words: of(family, code(*k)), icon: None }).collect();
    dropdown(ui, Some(rect), name, &all, &now)
}

/// Every number a layer has, as the panel shows it.
type Number = (&'static str, Spec, fn(&mut Layer) -> &mut f32);

const LOOKS: [Number; 3] = [
    ("layer.roughness", Spec::part(0.5), |l| &mut l.roughness),
    ("layer.metallic", Spec::part(0.0), |l| &mut l.metallic),
    ("layer.height", Spec { range: [-1.0, 1.0], ..Spec::part(0.0) }, |l| &mut l.height),
];
const EFFECTS: [Number; 3] = [
    ("layer.vary", Spec::part(0.0), |l| &mut l.vary),
    ("layer.grain", Spec::part(0.0), |l| &mut l.grain),
    ("layer.rim", Spec { range: [-1.0, 1.0], ..Spec::part(0.0) }, |l| &mut l.rim),
];
const PATTERN: [Number; 3] = [
    ("mask.scale", Spec::new(0.2, 64.0, 6.0).decimals(1).curved(), |l| &mut l.pattern.scale),
    ("pattern.amount", Spec::part(0.5), |l| &mut l.pattern.amount),
    ("pattern.relief", Spec { range: [-1.0, 1.0], ..Spec::part(0.0) }, |l| &mut l.pattern.relief),
];
type MaskNumber = (&'static str, Spec, fn(&mut Mask) -> &mut f32);
const MASK: [MaskNumber; 4] = [
    ("mask.amount", Spec::part(0.5), |m| &mut m.amount),
    ("mask.contrast", Spec::part(0.5), |m| &mut m.contrast),
    ("mask.scale", Spec::new(0.1, 8.0, 1.0).curved(), |m| &mut m.scale),
    ("mask.breakup", Spec::part(0.5), |m| &mut m.breakup),
];

impl App {
    fn change(&mut self, did: Did, name: &'static str, id: u64, change: impl FnOnce(&mut Layer)) {
        self.apply(did, name, |p| p.layer_mut(id).map(change).unwrap_or_default());
    }

    fn numbers_of(&mut self, ui: &mut Ui, layer: &Layer, all: &[Number]) {
        for (code, spec, get) in all {
            let mut own = layer.clone();
            let mut v = *get(&mut own);
            let did = value(ui, label(code), &mut v, *spec);
            self.change(did, code, layer.id, |l| {
                let was = [l.height, l.rim];
                *get(l) = v;
                // Something raised should be seen at once.
                l.channels[3] |= was == [0.0; 2] && was != [l.height, l.rim];
            });
        }
    }

    pub fn layer_values(&mut self, ui: &mut Ui, layer: &Layer) {
        let id = layer.id;
        heading(ui, &name_of(layer));
        let mut opacity = layer.opacity;
        let did = value(ui, label("layer.opacity"), &mut opacity, Spec::part(1.0));
        self.change(did, "layer.opacity", id, |l| l.opacity = opacity);
        // A group is what its layers make of what is below, so there is nothing more to choose.
        if layer.is_group() {
            self.mask_part(ui, layer);
            return;
        }
        if let Some(b) = choose(ui, label("layer.blend"), "blend", Blend::ALL, layer.blend, Blend::code) {
            self.change(Did::Done, "layer.blend", id, |l| l.blend = b);
        }
        if layer.kind != LayerKind::Adjust {
            self.look_values(ui, layer);
        }
        self.mask_part(ui, layer);
        self.filter_part(ui, layer);
        if layer.kind == LayerKind::Fill {
            self.pattern_part(ui, layer);
        }
        if layer.kind != LayerKind::Adjust {
            heading(ui, label("layer.effects"));
            self.numbers_of(ui, layer, &EFFECTS);
        }
        ui.add_space(24.0);
    }

    fn look_values(&mut self, ui: &mut Ui, layer: &Layer) {
        if layer.kind == LayerKind::Fill {
            let name = if layer.picture.is_some() || layer.decal.is_some() { "layer.tint" } else { "layer.colour" };
            let mut color = layer.color;
            let did = color_row(ui, name, "layer", &mut color);
            self.change(did, "layer.colour", layer.id, |l| l.color = color);
        }
        if layer.decal.is_some() {
            self.decal_values(ui, layer);
        }
        self.numbers_of(ui, layer, &LOOKS);
        let rect = words(ui, label("layer.channels"));
        let place = Rect::from_min_max(egui::pos2(rect.max.x - 4.0 * 26.0, rect.min.y), rect.max);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let mut own = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(layout));
        own.spacing_mut().item_spacing.x = 2.0;
        let all =
            [("C", "channel.color"), ("R", "channel.roughness"), ("M", "channel.metallic"), ("H", "channel.height")];
        for (k, (letter, code)) in all.into_iter().enumerate() {
            if chip(&mut own, letter, label(code), layer.channels[k]).clicked() {
                self.change(Did::Done, "layer.channels", layer.id, |l| l.channels[k] = !l.channels[k]);
            }
        }
    }

    fn decal_values(&mut self, ui: &mut Ui, layer: &Layer) {
        let (Some(d), Some(whole)) = (&layer.decal, self.doc.as_ref().map(|d| d.loaded.model.size)) else { return };
        let mut size = d.size / whole;
        let did = value(ui, label("paint.size"), &mut size, Spec::new(0.002, 2.0, 0.2).percent().curved());
        let set = |l: &mut Layer, f: &dyn Fn(&mut Decal)| l.decal.iter_mut().for_each(f);
        self.change(did, "done.decal", layer.id, |l| set(l, &|d| d.size = size * whole));
        let mut turn = d.turn;
        let did = value(ui, label("decal.turn"), &mut turn, Spec::whole(-180.0, 180.0, 0.0).unit("\u{b0}"));
        self.change(did, "done.decal", layer.id, |l| set(l, &|d| d.turn = turn));
        if d.repeats != [false; 2] {
            let mut long = d.long;
            let did = value(ui, label("decal.long"), &mut long, Spec::new(0.1, 50.0, 1.0).decimals(1).curved());
            self.change(did, "done.decal", layer.id, |l| set(l, &|d| d.long = long));
        }
        let mut reach = d.reach;
        let did = value(ui, label("decal.reach"), &mut reach, Spec::new(0.01, 2.0, 0.5).curved());
        self.change(did, "done.decal", layer.id, |l| set(l, &|d| d.reach = reach));
    }

    fn pattern_part(&mut self, ui: &mut Ui, layer: &Layer) {
        let id = layer.id;
        heading(ui, label("layer.pattern"));
        let materials: Vec<Pick<Option<String>>> = std::iter::once((None, label("pattern.none").to_owned()))
            .chain(self.engine.library.materials.iter().map(|e| (Some(e.path.clone()), e.name.clone())))
            .map(|(value, words)| Pick { value, words, icon: None })
            .collect();
        if materials.len() > 1 && layer.decal.is_none() {
            let rect = words(ui, label("layer.library"));
            if let Some(picture) = dropdown(ui, Some(rect), "picture", &materials, &layer.picture) {
                self.change(Did::Done, "layer.library", id, |l| l.picture = picture);
            }
            if layer.picture.is_some() {
                let mut v = layer.picture_scale;
                let did = value(ui, label("layer.tiles"), &mut v, Spec::new(0.2, 32.0, 1.0).decimals(1).curved());
                self.change(did, "layer.tiles", id, |l| l.picture_scale = v);
            }
        }
        if let Some(kind) =
            choose(ui, label("pattern.kind"), "pattern", PatternKind::ALL, layer.pattern.kind, PatternKind::code)
        {
            self.change(Did::Done, "layer.pattern", id, |l| {
                l.pattern.kind = kind;
                l.pattern.scale = kind.tiles();
                if l.pattern.amount == 0.0 {
                    l.pattern.amount = 0.5;
                }
            });
        }
        if layer.pattern.kind != PatternKind::None {
            self.numbers_of(ui, layer, &PATTERN);
            let mut color = layer.pattern.color;
            let did = color_row(ui, "pattern.colour", "pattern", &mut color);
            self.change(did, "pattern.colour", id, |l| l.pattern.color = color);
        }
    }

    // ---- where it shows ----

    fn mask_part(&mut self, ui: &mut Ui, layer: &Layer) {
        let id = layer.id;
        let head = heading(ui, label("layer.mask"));
        let [add, invert] = ends(head);
        let r = icon_button_at(ui, add, "plus", label("action.add"), false, true);
        let (mut new, mut filter) = (None, None);
        menu_under(&r, false, |ui| {
            if menu_row(ui, Some("brush"), label("mask.painted"), "", false, true) {
                new = Some(Mask::painted());
            }
            for kind in MaskKind::SHAPES {
                if menu_row(ui, Some(kind.code()), &of("mask", kind.code()), "", false, true) {
                    new = Some(Mask { kind, ..Mask::default() });
                }
            }
            menu_heading(ui, label("mask.smart"));
            for kind in MaskKind::ALL.iter().filter(|k| **k != MaskKind::Painted && !k.is_shape()) {
                if *kind == MaskKind::Library && self.engine.library.masks.is_empty() {
                    continue;
                }
                if menu_row(ui, Some("mask"), &of("mask", kind.code()), "", false, true) {
                    new = Some(Mask { kind: *kind, ..Mask::default() });
                }
            }
            menu_heading(ui, label("layer.mask_filters"));
            for kind in FilterKind::ALL.iter().filter(|k| !matches!(k, FilterKind::Hsl | FilterKind::GradientMap)) {
                if menu_row(ui, Some("adjust"), &of("filter", kind.code()), "", false, true) {
                    filter = Some(*kind);
                }
            }
        });
        if let Some(mut mask) = new {
            mask.part = self.chosen.part.unwrap_or(0);
            if mask.kind == MaskKind::Library {
                mask.picture = self.engine.library.masks.first().map(|e| e.path.clone());
            }
            if mask.kind == MaskKind::Pattern {
                (mask.pattern, mask.scale) = (PatternKind::Dots, 1.0);
            }
            if mask.kind.is_shape() {
                self.shape_here(&mut mask);
            }
            // A painted one shows what he has chosen, to begin with.
            let within = self.project().and_then(|p| p.selection.filter(|_| mask.is_painted()));
            if within.is_some() {
                mask.cover = crate::pick::only_within(within);
            }
            self.add_inside(id, "done.mask", |l, new| l.masks.push(Mask { id: new, ..mask }));
        }
        if let Some(kind) = filter {
            self.add_inside(id, "done.filter", |l, new| {
                l.mask_filters.push(Filter { id: new, ..Filter::new(kind) });
            });
        }
        if icon_button_at(ui, invert, "invert", label("layer.invert_mask"), layer.mask_invert, true).clicked() {
            self.change(Did::Done, "layer.invert_mask", id, |l| l.mask_invert = !l.mask_invert);
        }
        self.inside_rows(ui, layer, &[List::MaskFilters, List::Masks], None);
    }

    /// One mask alone.
    pub fn mask_values(&mut self, ui: &mut Ui, layer: &Layer, mask: &Mask) {
        self.inside_head(ui, layer, mask.id);
        self.kind_values(ui, mask);
        // One part has no pattern of its own to change.
        let has_pattern = !mask.kind.is_shape() && !matches!(mask.kind, MaskKind::Part | MaskKind::Painted);
        for (code, spec, get) in MASK.iter().filter(|_| has_pattern) {
            let mut own = mask.clone();
            let mut v = *get(&mut own);
            let did = value(ui, label(code), &mut v, *spec);
            self.change_mask(did, code, mask.id, |m| *get(m) = v);
        }
        if !mask.is_painted()
            && let Some(m) = choose(ui, label("mask.mode"), "mode", MaskMode::ALL, mask.mode, MaskMode::code)
        {
            self.change_mask(Did::Done, "mask.mode", mask.id, |own| own.mode = m);
        }
        if mask.kind.reads_surface() && toggle(ui, label("mask.below"), mask.below) {
            self.change_mask(Did::Done, "mask.below", mask.id, |m| m.below = !m.below);
        }
        self.cover_values(ui, layer, Spot::Mask(mask.id));
    }

    fn change_mask(&mut self, did: Did, name: &'static str, id: u64, change: impl FnOnce(&mut Mask)) {
        self.apply(did, name, |p| {
            p.layer_of_mut(Spot::Mask(id)).and_then(|l| l.mask_mut(id)).map(change).unwrap_or_default();
        });
    }

    /// Which part, pattern or picture it is made from.
    fn kind_values(&mut self, ui: &mut Ui, mask: &Mask) {
        match mask.kind {
            MaskKind::Part => {
                let rect = words(ui, label("mask.part_of"));
                let parts = self.doc.as_ref().map(|d| d.loaded.model.source.parts.clone()).unwrap_or_default();
                let all: Vec<Pick<u32>> = parts
                    .iter()
                    .enumerate()
                    .map(|(k, p)| Pick { value: k as u32, words: p.name.clone(), icon: None })
                    .collect();
                if let Some(part) = dropdown(ui, Some(rect), "mask part", &all, &mask.part) {
                    self.change_mask(Did::Done, "mask.part_of", mask.id, |m| m.part = part);
                }
            }
            MaskKind::Pattern => {
                let all = &PatternKind::ALL[1..];
                if let Some(p) = choose(ui, label("pattern.kind"), "pattern", all, mask.pattern, PatternKind::code) {
                    self.change_mask(Did::Done, "layer.pattern", mask.id, |m| m.pattern = p);
                }
            }
            MaskKind::Library => {
                let rect = words(ui, label("layer.library"));
                let all: Vec<Pick<Option<String>>> = self
                    .engine
                    .library
                    .masks
                    .iter()
                    .map(|e| Pick { value: Some(e.path.clone()), words: e.name.clone(), icon: None })
                    .collect();
                if let Some(p) = dropdown(ui, Some(rect), "mask picture", &all, &mask.picture) {
                    self.change_mask(Did::Done, "layer.library", mask.id, |m| m.picture = p);
                }
            }
            _ if mask.kind.is_shape() => self.shape_values(ui, mask),
            _ => {}
        }
    }

    fn shape_values(&mut self, ui: &mut Ui, mask: &Mask) {
        let Some(whole) = self.doc.as_ref().map(|d| d.loaded.model.size) else { return };
        let (d, kind) = (&mask.place, mask.kind);
        let length = Spec::new(0.002, 2.0, 0.2).percent().curved();
        if kind == MaskKind::Linear {
            let mut size = d.size / whole;
            let did = value(ui, label("decal.long"), &mut size, length);
            self.change_mask(did, "done.shape", mask.id, |m| m.place.size = size * whole);
        } else {
            let sides = d.sides() / whole;
            for (code, k) in [("shape.wide", 0), ("shape.tall", 1)] {
                let mut now = sides;
                let did = value(ui, label(code), &mut now[k], length);
                self.change_mask(did, "done.shape", mask.id, |m| {
                    m.place = m.place.with_sides(now.x * whole, now.y * whole);
                });
            }
        }
        let mut turn = d.turn;
        let did = value(ui, label("decal.turn"), &mut turn, Spec::whole(-180.0, 180.0, 0.0).unit("\u{b0}"));
        self.change_mask(did, "done.shape", mask.id, |m| m.place.turn = turn);
        if kind.is_gradient() {
            return;
        }
        let mut set = |code: &str, spec: Spec, get: fn(&mut Mask) -> &mut f32| {
            let mut v = *get(&mut mask.clone());
            let did = value(ui, label(code), &mut v, spec);
            self.change_mask(did, "done.shape", mask.id, |m| *get(m) = v);
        };
        if kind == MaskKind::Polygon {
            set("shape.corners", Spec::whole(3.0, 12.0, 6.0), |m| &mut m.corners);
        }
        if kind != MaskKind::Circle {
            set("shape.round", Spec::part(0.0), |m| &mut m.round);
        }
        set("shape.soft", Spec::part(0.0), |m| &mut m.soft);
        set("decal.reach", Spec::new(0.01, 2.0, 0.5).curved(), |m| &mut m.place.reach);
    }

    // ---- smart filters ----

    /// From the shelf: on the layer that is chosen.
    pub fn add_filters(&mut self, filters: Vec<Filter>) -> bool {
        let Some(layer) = self.project().and_then(|p| p.layer(self.chosen.layer?).cloned()) else { return false };
        let mut last = None;
        self.edit("done.filter", |p| {
            let new: Vec<Filter> = filters.into_iter().map(|f| Filter { id: p.new_id(), ..f }).collect();
            last = new.last().map(|f| f.id);
            p.layer_mut(layer.id).into_iter().for_each(|l| l.filters.extend(new.iter().cloned()));
        });
        if let Some(id) = last {
            self.go_to_item(layer.id, id);
        }
        true
    }

    fn filter_part(&mut self, ui: &mut Ui, layer: &Layer) {
        let head = heading(ui, label("layer.filters"));
        let [add] = ends(head);
        let r = icon_button_at(ui, add, "plus", label("action.add"), false, true);
        let new = menu_under(&r, false, |ui| {
            let mut new = None;
            for kind in FilterKind::ALL {
                if menu_row(ui, Some("adjust"), &of("filter", kind.code()), "", false, true) {
                    new = Some(*kind);
                }
            }
            new
        });
        if let Some(Some(kind)) = new {
            self.add_inside(layer.id, "done.filter", |l, id| l.filters.push(Filter { id, ..Filter::new(kind) }));
        }
        self.inside_rows(ui, layer, &[List::Filters], None);
    }

    /// One filter alone.
    pub fn filter_values(&mut self, ui: &mut Ui, layer: &Layer, filter: &Filter) {
        let id = filter.id;
        self.inside_head(ui, layer, id);
        let mut set = |did: Did, change: &dyn Fn(&mut Filter)| {
            self.change(did, "done.filter", layer.id, |l| l.filter_mut(id).into_iter().for_each(change));
        };
        for (k, spec) in filter.kind.values().iter().enumerate() {
            let [low, high] = spec.range;
            let own = match spec.code {
                "angle" => Spec::whole(low, high, spec.start).unit("\u{b0}"),
                "steps" => Spec::whole(low, high, spec.start),
                _ if high <= 1.0 => Spec { range: spec.range, ..Spec::part(spec.start) },
                _ => Spec::new(low, high, spec.start).curved(),
            };
            let mut v = filter.values[k];
            let did = value(ui, &of("value", spec.code), &mut v, own);
            set(did, &|f| f.values[k] = v);
        }
        if filter.kind.has_colors() {
            for (k, code) in ["value.dark", "value.mid", "value.light"].into_iter().enumerate() {
                let mut color = filter.colors[k];
                let did = color_row(ui, code, code, &mut color);
                set(did, &|f| f.colors[k] = color);
            }
        }
        let mut opacity = filter.opacity;
        let did = value(ui, label("value.opacity"), &mut opacity, Spec::part(1.0));
        set(did, &|f| f.opacity = opacity);
        heading(ui, label("cover.filter"));
        self.cover_values(ui, layer, Spot::Filter(id));
    }
}

fn color_row(ui: &mut Ui, code: &str, id: &str, color: &mut [f32; 3]) -> Did {
    let rect = words(ui, label(code));
    let own = Rect::from_center_size(rect.right_center() - vec2(24.0, 0.0), vec2(44.0, 20.0));
    color_field(ui, own, id, color)
}
