//! Everything about the chosen layer: how it looks, where it shows, and its smart filters.

use super::layers::name_of;
use super::retopo::ends;
use crate::app::App;
use app_labels::{label, of};
use app_project::{Blend, Decal, Filter, FilterKind, Layer, LayerKind, Mask, MaskKind, MaskMode, PatternKind};
use app_ui_kit::tokens;
use app_ui_kit::{
    Did, Pick, Row, Spec, button, chip, color_field, dropdown, heading, icon_button_at, list_row, menu_heading,
    menu_row, menu_under, toggle, value, words,
};
use egui::{Rect, Ui, vec2};

/// Which list of filters.
#[derive(Clone, Copy, PartialEq, Eq)]
enum On {
    Layer,
    Mask,
}

impl On {
    fn of(self, layer: &Layer) -> &Vec<Filter> {
        if self == Self::Layer { &layer.filters } else { &layer.mask_filters }
    }

    fn of_mut(self, layer: &mut Layer) -> &mut Vec<Filter> {
        if self == Self::Layer { &mut layer.filters } else { &mut layer.mask_filters }
    }
}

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
        if let Some(b) = choose(ui, label("layer.blend"), "blend", Blend::ALL, layer.blend, Blend::code) {
            self.change(Did::Done, "layer.blend", id, |l| l.blend = b);
        }
        if layer.kind != LayerKind::Adjust {
            self.look_values(ui, layer);
        }
        self.mask_part(ui, layer);
        self.filter_part(ui, layer, On::Layer);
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
            for kind in MaskKind::ALL {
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
            mask.picture = self.engine.library.masks.first().map(|e| e.path.clone());
            if mask.kind == MaskKind::Pattern {
                (mask.pattern, mask.scale) = (PatternKind::Dots, 1.0);
            }
            self.change(Did::Done, "done.mask", id, |l| l.masks.push(mask));
            self.chosen.open = [Some(layer.masks.len()), None, None];
        }
        if let Some(kind) = filter {
            self.add_filter(kind, On::Mask, layer);
        }
        if icon_button_at(ui, invert, "invert", label("layer.invert_mask"), layer.mask_invert, true).clicked() {
            self.change(Did::Done, "layer.invert_mask", id, |l| l.mask_invert = !l.mask_invert);
        }
        for (i, mask) in layer.masks.iter().enumerate() {
            self.one_mask(ui, layer, i, mask);
        }
        for i in 0..layer.mask_filters.len() {
            self.one_filter(ui, layer, On::Mask, i);
        }
        if layer.kind != LayerKind::Paint {
            self.painted_mask(ui, layer);
        }
    }

    fn painted_mask(&mut self, ui: &mut Ui, layer: &Layer) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(tokens::SPACE_2);
            ui.spacing_mut().item_spacing.x = tokens::SPACE_1;
            for (code, hidden) in [("layer.hide_all", true), ("layer.show_all", false)] {
                if button(ui, None, label(code), true).clicked() {
                    self.change(Did::Done, code, layer.id, |l| {
                        l.hidden_first = hidden;
                        l.strokes.retain(|s| s.to != app_project::StrokeTo::Mask);
                    });
                }
            }
        });
        ui.add_space(6.0);
    }

    fn one_mask(&mut self, ui: &mut Ui, layer: &Layer, i: usize, mask: &Mask) {
        let id = layer.id;
        let is_open = self.chosen.open[0] == Some(i);
        let name = of("mask", mask.kind.code());
        let row = Row { icon: Some("mask"), words: &name, on: is_open, faded: !mask.on, after: 72.0, ..Row::default() };
        let r = list_row(ui, ("mask", i), &row);
        let [close, eye, shuffle] = ends(r.rect);
        if icon_button_at(ui, close, "close", label("action.delete"), false, true).clicked() {
            self.change(Did::Done, "done.delete", id, |l| drop(l.masks.remove(i)));
            self.chosen.open[0] = None;
            return;
        }
        let mut change = |did: Did, name: &'static str, change: &mut dyn FnMut(&mut Mask)| {
            self.change(did, name, id, |l| l.masks.get_mut(i).into_iter().for_each(change));
        };
        let (icon, tip) = if mask.on { ("eye", "action.hide") } else { ("eyeoff", "action.show") };
        if icon_button_at(ui, eye, icon, label(tip), false, true).clicked() {
            change(Did::Done, "done.mask", &mut |m| m.on = !m.on);
        }
        if icon_button_at(ui, shuffle, "refresh", label("action.shuffle"), false, true).clicked() {
            change(Did::Done, "action.shuffle", &mut |m| m.seed = m.seed.wrapping_mul(7).wrapping_add(3) % 997);
        }
        if is_open {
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
                        self.change(Did::Done, "mask.part_of", id, |l| l.masks[i].part = part);
                    }
                }
                MaskKind::Pattern => {
                    let all = &PatternKind::ALL[1..];
                    if let Some(p) = choose(ui, label("pattern.kind"), "pattern", all, mask.pattern, PatternKind::code)
                    {
                        self.change(Did::Done, "layer.pattern", id, |l| l.masks[i].pattern = p);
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
                        self.change(Did::Done, "layer.library", id, |l| l.masks[i].picture = p);
                    }
                }
                _ => {}
            }
            // One part has no pattern of its own to change.
            for (code, spec, get) in MASK.iter().filter(|_| mask.kind != MaskKind::Part) {
                let mut own = mask.clone();
                let mut v = *get(&mut own);
                let did = value(ui, label(code), &mut v, *spec);
                self.change(did, code, id, |l| *get(&mut l.masks[i]) = v);
            }
            if let Some(m) = choose(ui, label("mask.mode"), "mode", MaskMode::ALL, mask.mode, MaskMode::code) {
                self.change(Did::Done, "mask.mode", id, |l| l.masks[i].mode = m);
            }
            if toggle(ui, label("action.invert"), mask.invert) {
                self.change(Did::Done, "action.invert", id, |l| l.masks[i].invert = !l.masks[i].invert);
            }
            ui.add_space(6.0);
        }
        if r.clicked() {
            self.chosen.open[0] = if is_open { None } else { Some(i) };
        }
    }

    // ---- smart filters ----

    fn add_filter(&mut self, kind: FilterKind, on: On, layer: &Layer) {
        let at = on.of(layer).len();
        self.change(Did::Done, "done.filter", layer.id, |l| on.of_mut(l).push(Filter::new(kind)));
        self.chosen.open = if on == On::Layer { [None, Some(at), None] } else { [None, None, Some(at)] };
    }

    /// From the shelf: on the layer that is chosen.
    pub fn add_filters(&mut self, filters: Vec<Filter>) -> bool {
        let Some(layer) = self.project().and_then(|p| p.layer(self.chosen.layer?).cloned()) else { return false };
        let at = layer.filters.len();
        self.change(Did::Done, "done.filter", layer.id, |l| l.filters.extend(filters));
        self.chosen.open = [None, Some(at), None];
        true
    }

    fn filter_part(&mut self, ui: &mut Ui, layer: &Layer, on: On) {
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
            self.add_filter(kind, on, layer);
        }
        for i in 0..on.of(layer).len() {
            self.one_filter(ui, layer, on, i);
        }
    }

    fn one_filter(&mut self, ui: &mut Ui, layer: &Layer, on: On, i: usize) {
        let filter = &on.of(layer)[i];
        let slot = if on == On::Layer { 1 } else { 2 };
        let id = layer.id;
        let is_open = self.chosen.open[slot] == Some(i);
        let name = of("filter", filter.kind.code());
        let row =
            Row { icon: Some("adjust"), words: &name, on: is_open, faded: !filter.on, after: 72.0, ..Row::default() };
        let r = list_row(ui, ("filter", slot, i), &row);
        let [close, eye, up] = ends(r.rect);
        if icon_button_at(ui, close, "close", label("action.delete"), false, true).clicked() {
            self.change(Did::Done, "done.delete", id, |l| drop(on.of_mut(l).remove(i)));
            self.chosen.open[slot] = None;
            return;
        }
        let (icon, tip) = if filter.on { ("eye", "action.hide") } else { ("eyeoff", "action.show") };
        if icon_button_at(ui, eye, icon, label(tip), false, true).clicked() {
            self.change(Did::Done, "done.filter", id, |l| on.of_mut(l)[i].on = !filter.on);
        }
        if i > 0 && icon_button_at(ui, up, "up", label("action.up"), false, true).clicked() {
            self.change(Did::Done, "done.order", id, |l| on.of_mut(l).swap(i, i - 1));
            self.chosen.open[slot] = self.chosen.open[slot].map(|o| {
                if o == i {
                    i - 1
                } else if o == i - 1 {
                    i
                } else {
                    o
                }
            });
            return;
        }
        if is_open {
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
                self.change(did, "done.filter", id, |l| on.of_mut(l)[i].values[k] = v);
            }
            if filter.kind.has_colors() {
                for (k, code) in ["value.dark", "value.mid", "value.light"].into_iter().enumerate() {
                    let mut color = filter.colors[k];
                    let did = color_row(ui, code, code, &mut color);
                    self.change(did, "done.filter", id, |l| on.of_mut(l)[i].colors[k] = color);
                }
            }
            let mut opacity = filter.opacity;
            let did = value(ui, label("value.opacity"), &mut opacity, Spec::part(1.0));
            self.change(did, "done.filter", id, |l| on.of_mut(l)[i].opacity = opacity);
            ui.add_space(6.0);
        }
        if r.clicked() {
            self.chosen.open[slot] = if is_open { None } else { Some(i) };
        }
    }
}

fn color_row(ui: &mut Ui, code: &str, id: &str, color: &mut [f32; 3]) -> Did {
    let rect = words(ui, label(code));
    let own = Rect::from_center_size(rect.right_center() - vec2(24.0, 0.0), vec2(44.0, 20.0));
    color_field(ui, own, id, color)
}
