//! What lies in a layer: its filters and masks, as rows under it. The one that works last is on top.

use super::retopo::ends;
use crate::app::App;
use app_labels::{label, of};
use app_project::{Filter, Layer, Mask, MaskKind, Spot};
use app_ui_kit::tokens;
use app_ui_kit::{Row, icon_button_at, list_row, menu_on_right, menu_row};
use egui::{CursorIcon, Key, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

/// Which list in the layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Filters,
    MaskFilters,
    Masks,
}

impl List {
    /// The lists that masks and filters lie in, from the top.
    pub const ALL: [Self; 3] = [Self::Filters, Self::MaskFilters, Self::Masks];

    pub fn filters(self, layer: &Layer) -> &[Filter] {
        match self {
            Self::Filters => &layer.filters,
            Self::MaskFilters => &layer.mask_filters,
            Self::Masks => &[],
        }
    }

    /// The numbers of all in it, from the top.
    pub fn ids(self, layer: &Layer) -> Vec<u64> {
        match self {
            Self::Masks => layer.masks.iter().rev().map(|m| m.id).collect(),
            _ => self.filters(layer).iter().rev().map(|f| f.id).collect(),
        }
    }

    pub fn of(layer: &Layer, id: u64) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.ids(layer).contains(&id))
    }
}

/// Where a row was drawn, so that something can be let go of on it.
pub struct Place {
    pub rect: Rect,
    pub layer: u64,
    pub item: Option<u64>,
}

/// One mask or filter on its way to another place.
enum Moved {
    Mask(Mask),
    Filter(Filter),
}

/// Out of its layer, or a copy of it.
fn take(layer: &mut Layer, list: List, id: u64, copies: bool) -> Option<Moved> {
    if list == List::Masks {
        let i = layer.masks.iter().position(|m| m.id == id)?;
        let own = if copies { layer.masks[i].clone() } else { layer.masks.remove(i) };
        return Some(Moved::Mask(own));
    }
    let all = if list == List::Filters { &mut layer.filters } else { &mut layer.mask_filters };
    let i = all.iter().position(|f| f.id == id)?;
    Some(Moved::Filter(if copies { all[i].clone() } else { all.remove(i) }))
}

/// Over `beside` or under it. None: on top.
fn put(layer: &mut Layer, list: List, own: Moved, beside: Option<(u64, bool)>) {
    fn at(ids: &[u64], beside: Option<(u64, bool)>) -> usize {
        beside.and_then(|(id, over)| Some(ids.iter().position(|i| *i == id)? + usize::from(over))).unwrap_or(ids.len())
    }
    match own {
        Moved::Mask(m) => {
            let ids: Vec<u64> = layer.masks.iter().map(|m| m.id).collect();
            layer.masks.insert(at(&ids, beside), m);
        }
        Moved::Filter(f) => {
            let all = if list == List::MaskFilters { &mut layer.mask_filters } else { &mut layer.filters };
            let ids: Vec<u64> = all.iter().map(|f| f.id).collect();
            all.insert(at(&ids, beside), f);
        }
    }
}

pub fn has_inside(layer: &Layer) -> bool {
    List::ALL.iter().any(|l| !l.ids(layer).is_empty())
}

impl App {
    fn name_of_item(&self, layer: &Layer, id: u64) -> String {
        match (layer.mask(id), layer.filter(id)) {
            (Some(m), _) if m.kind == MaskKind::Part => {
                self.part_name(m.part).unwrap_or_else(|| of("mask", m.kind.code()))
            }
            (Some(m), _) => of("mask", m.kind.code()),
            (_, Some(f)) => of("filter", f.kind.code()),
            _ => String::new(),
        }
    }

    pub fn choose_layer(&mut self, layer: Option<u64>) {
        self.chosen.layer = layer;
        self.chosen.more.clear();
        self.chosen.item = None;
        // It must be there to see.
        if let (Some(p), Some(id)) = (self.project(), layer) {
            self.open_layers.extend(p.parents(id));
        }
        self.choose_mask(None);
    }

    /// Goes to one mask or filter. The brush is for a mask as soon as he is in one that is painted.
    pub fn choose_item(&mut self, layer: &Layer, id: u64) {
        self.open_layers.insert(layer.id);
        self.chosen.layer = Some(layer.id);
        self.chosen.more.clear();
        self.chosen.item = Some(id);
        let is_painted = layer.mask(id).is_some_and(Mask::is_painted);
        self.choose_mask(is_painted.then_some(Spot::Mask(id)));
    }

    /// Puts something new into a layer and goes to it.
    pub fn add_inside(&mut self, layer: u64, name: &'static str, add: impl FnOnce(&mut Layer, u64)) {
        let mut id = 0;
        self.edit(name, |p| {
            id = p.new_id();
            if let Some(l) = p.layer_mut(layer) {
                add(l, id);
            }
        });
        self.go_to_item(layer, id);
    }

    pub fn go_to_item(&mut self, layer: u64, id: u64) {
        if let Some(l) = self.project().and_then(|p| p.layer(layer).cloned()).filter(|l| l.has(id)) {
            self.choose_item(&l, id);
        }
    }

    pub fn copy_item(&mut self, layer: u64, id: u64) {
        let Some(list) = self.project().and_then(|p| List::of(p.layer(layer)?, id)) else { return };
        self.drop_item((layer, list, id), (layer, Some((id, true))), true);
    }

    pub fn delete_item(&mut self, layer: u64, id: u64) {
        self.edit("done.delete", |p| p.layer_mut(layer).into_iter().for_each(|l| l.remove(id)));
        if self.chosen.item == Some(id) {
            self.choose_layer(self.chosen.layer);
        }
    }

    /// What Delete takes: the mask or filter he is in, what is painted on the mask of the layer, or the layer.
    pub fn delete_in_paint(&mut self) {
        let Some(layer) = self.project().and_then(|p| p.layer(self.chosen.layer?).cloned()) else { return };
        match (self.chosen.item, self.chosen.mask) {
            (Some(id), _) => self.delete_item(layer.id, id),
            (_, Some(spot)) if layer.cover(spot).is_some_and(|c| *c != layer.fresh(spot)) => self.clear_mask(spot),
            _ => self.delete_layers(),
        }
    }

    /// The rows of some of the lists. `places`: where they are, when he can drag them.
    pub fn inside_rows(&mut self, ui: &mut Ui, layer: &Layer, lists: &[List], mut places: Option<&mut Vec<Place>>) {
        for list in lists {
            for id in list.ids(layer) {
                self.inside_row(ui, layer, *list, id, places.as_deref_mut());
            }
        }
    }

    fn inside_row(&mut self, ui: &mut Ui, layer: &Layer, list: List, id: u64, places: Option<&mut Vec<Place>>) {
        let name = self.name_of_item(layer, id);
        let is_mask = list == List::Masks;
        let spot = if is_mask { Spot::Mask(id) } else { Spot::Filter(id) };
        let is_on = if is_mask { layer.is_on(spot) } else { layer.filter(id).is_some_and(|f| f.on) };
        let on = self.chosen.layer == Some(layer.id) && self.chosen.item == Some(id);
        let deep = self.project().map_or(0, |p| p.parents(layer.id).len()) as f32 * super::layers::STEP;
        let deep = if places.is_some() { deep } else { 0.0 };
        let before = deep + if is_mask { 56.0 } else { 82.0 };
        let row =
            Row { words: &name, on, faded: !(is_on && layer.on), tall: tokens::ROW_INSIDE, before, ..Row::default() };
        let r = list_row(ui, ("inside", id), &row);
        let mid = r.rect.center().y;
        let small = tokens::THUMB_SMALL;
        let at = |x: f32| Rect::from_center_size(pos2(r.rect.min.x + x, mid), vec2(small, small));
        let (shown, tip) = if is_on { ("eye", "action.hide") } else { ("eyeoff", "action.show") };
        if icon_button_at(ui, at(16.0), shown, label(tip), false, true).clicked() {
            self.edit(if is_mask { "done.mask" } else { "done.filter" }, |p| {
                let Some(l) = p.layer_mut(layer.id) else { return };
                if is_mask {
                    l.switch(spot);
                } else if let Some(f) = l.filter_mut(id) {
                    f.on = !f.on;
                }
            });
        }
        if is_mask {
            self.cover_picture(ui, layer, spot, at(52.0 + deep));
        } else {
            let icon_name = if list == List::Filters { "adjust" } else { "filter" };
            self.drop_mask(ui, layer, spot, r.rect);
            app_ui_kit::icon(ui.painter(), icon_name, at(50.0 + deep).center(), tokens::ICON_SMALL, tokens::TEXT_MUTED);
            self.cover_picture(ui, layer, spot, at(76.0 + deep));
        }
        if r.clicked() {
            self.choose_item(layer, id);
        }
        menu_on_right(&r, |ui| {
            if menu_row(ui, Some("copy"), label("action.duplicate"), "", false, true) {
                self.copy_item(layer.id, id);
            }
            if menu_row(ui, Some("bin"), label("action.delete"), "Delete", false, true) {
                self.delete_item(layer.id, id);
            }
        });
        if let Some(places) = places {
            if r.drag_started() {
                self.item_drag = Some((layer.id, list, id));
            }
            places.push(Place { rect: r.rect, layer: layer.id, item: Some(id) });
        }
    }

    /// Shows where the mask or filter he drags would go, and puts it there when he lets go.
    pub fn carry_item(&mut self, ui: &Ui, places: &[Place]) {
        let Some(from) = self.item_drag else { return };
        if ui.input(|i| i.key_pressed(Key::Escape) || i.pointer.secondary_pressed()) {
            self.item_drag = None;
            return;
        }
        let links = ui.input(|i| i.modifiers.command);
        let (copies, ends) =
            ui.input(|i| (i.modifiers.alt || links, i.pointer.any_released() || !i.pointer.any_down()));
        if ends {
            self.item_drag = None;
        }
        ui.set_cursor_icon(if links {
            CursorIcon::Alias
        } else if copies {
            CursorIcon::Copy
        } else {
            CursorIcon::Grabbing
        });
        let Some(at) = ui.input(|i| i.pointer.latest_pos()).filter(|p| ui.clip_rect().contains(*p)) else { return };
        let Some(place) = places.iter().find(|p| p.rect.contains(at)) else { return };
        let Some(project) = self.project() else { return };
        let same = |id: &u64| project.layer(place.layer).is_some_and(|l| List::of(l, *id) == Some(from.1));
        let line = Stroke::new(2.0, tokens::ACCENT);
        let beside = match place.item.filter(same) {
            Some(id) => {
                let over = at.y < place.rect.center().y;
                let y = if over { place.rect.min.y } else { place.rect.max.y };
                ui.painter().hline(place.rect.x_range(), y, line);
                Some((id, over))
            }
            None => {
                ui.painter().rect_stroke(place.rect, 0.0, line, StrokeKind::Inside);
                None
            }
        };
        let stays =
            !copies && (beside.is_some_and(|(id, _)| id == from.2) || beside.is_none() && place.layer == from.0);
        if ends && !stays {
            if links && from.1 == List::Masks {
                self.link_item(from.2, place.layer);
                return;
            }
            self.drop_item(from, (place.layer, beside), copies);
        }
    }

    fn drop_item(&mut self, from: (u64, List, u64), to: (u64, Option<(u64, bool)>), copies: bool) {
        let (layer, list, id) = from;
        let mut now = id;
        self.edit(if copies { "action.duplicate" } else { "done.order" }, |p| {
            if copies {
                now = p.new_id();
            }
            let Some(mut own) = p.layer_mut(layer).and_then(|l| take(l, list, id, copies)) else { return };
            match &mut own {
                Moved::Mask(m) => {
                    m.id = now;
                    if copies {
                        m.cover.link = 0;
                    }
                }
                Moved::Filter(f) => f.id = now,
            }
            if let Some(l) = p.layer_mut(to.0) {
                put(l, list, own, to.1);
            }
        });
        self.go_to_item(to.0, now);
    }

    /// The same mask in another layer too. What is done to one is done to both.
    pub fn link_item(&mut self, id: u64, to: u64) {
        let mut new = 0;
        self.edit("cover.linked", |p| {
            if p.link(Spot::Mask(id)).is_none() {
                return;
            }
            let Some(mask) = p.layer_of(Spot::Mask(id)).and_then(|l| l.mask(id).cloned()) else { return };
            new = p.new_id();
            p.layer_mut(to).into_iter().for_each(|l| l.masks.push(Mask { id: new, ..mask.clone() }));
        });
        self.go_to_item(to, new);
    }

    /// The name of what he is in, with a way back to the layer.
    pub fn inside_head(&mut self, ui: &mut Ui, layer: &Layer, id: u64) {
        let head = app_ui_kit::heading(ui, &self.name_of_item(layer, id));
        let [back, bin, shuffle] = ends(head);
        if icon_button_at(ui, back, "close", label("layer.back"), false, true).clicked() {
            self.choose_layer(Some(layer.id));
        }
        if icon_button_at(ui, bin, "bin", label("action.delete"), false, true).clicked() {
            self.delete_item(layer.id, id);
        }
        let has_seed =
            layer.mask(id).is_some_and(|m| !m.kind.is_shape() && !matches!(m.kind, MaskKind::Painted | MaskKind::Part));
        if has_seed && icon_button_at(ui, shuffle, "refresh", label("action.shuffle"), false, true).clicked() {
            self.edit("action.shuffle", |p| {
                let mask = p.layer_mut(layer.id).and_then(|l| l.mask_mut(id));
                mask.into_iter().for_each(|m| m.seed = m.seed.wrapping_mul(7).wrapping_add(3) % 997);
            });
        }
    }
}
