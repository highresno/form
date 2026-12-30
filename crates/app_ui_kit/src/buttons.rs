use crate::tokens::{self, Type};
use crate::{icon, text, tip};
use egui::{Align2, Color32, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// How something that can be pressed looks now: fill, edge, ink.
fn look(r: &Response, on: bool, enabled: bool, plain: bool) -> (Color32, Color32, Color32) {
    let hot = r.hovered() && enabled;
    let (fill, edge, ink) = match (on, hot) {
        (true, _) => (tokens::ACCENT_FILL, tokens::mix(tokens::ACCENT, 0.55, tokens::SURFACE), tokens::ACCENT),
        (false, true) => (tokens::SURFACE_HOVER, tokens::EDGE, tokens::TEXT),
        (false, false) if plain => (Color32::TRANSPARENT, Color32::TRANSPARENT, tokens::TEXT_MUTED),
        (false, false) => (tokens::SURFACE_RAISED, tokens::LINE, tokens::TEXT),
    };
    if enabled { (fill, edge, ink) } else { (fill, edge, ink.gamma_multiply(tokens::DISABLED)) }
}

fn sense(enabled: bool) -> Sense {
    if enabled { Sense::click() } else { Sense::hover() }
}

/// Only an icon, 24 large. It has no box until he points at it.
pub fn icon_button(ui: &mut Ui, name: &str, words: &str, on: bool, enabled: bool) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(tokens::CONTROL_SMALL, tokens::CONTROL_SMALL), Sense::hover());
    icon_button_at(ui, rect, name, words, on, enabled)
}

/// The same in a place that is given.
pub fn icon_button_at(ui: &mut Ui, rect: Rect, name: &str, words: &str, on: bool, enabled: bool) -> Response {
    let id = ui.scope_id().with(("icon", name, rect.min.x as i32, rect.min.y as i32));
    let r = ui.interact(rect, id, sense(enabled));
    let (fill, edge, ink) = look(&r, on, enabled, true);
    ui.painter().rect(rect, tokens::RADIUS, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    icon(ui.painter(), name, rect.center(), tokens::ICON, ink);
    tip(r, words)
}

/// A tool in the column over the picture. It is grey when it has nothing to work on.
pub fn tool_button(ui: &mut Ui, rect: Rect, name: &str, words: &str, on: bool, enabled: bool) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(("tool", name)), sense(enabled));
    let (fill, edge, ink) = look(&r, on && enabled, enabled, false);
    let ink = match enabled {
        false => tokens::TEXT_MUTED.gamma_multiply(tokens::DISABLED),
        true if on || r.hovered() => ink,
        true => tokens::TEXT_MUTED,
    };
    ui.painter().rect(rect, tokens::RADIUS, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    icon(ui.painter(), name, rect.center(), tokens::ICON_LARGE, ink);
    tip(r, words)
}

/// With words, and an icon before them when it has one.
pub fn button(ui: &mut Ui, name: Option<&str>, words: &str, enabled: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(words.to_owned(), Type::Strong.font(), tokens::TEXT);
    let before = if name.is_some() { tokens::ICON + tokens::SPACE_2 } else { 0.0 };
    let size = vec2(galley.size().x + before + tokens::SPACE_3 * 2.0, tokens::CONTROL);
    let (rect, r) = ui.allocate_exact_size(size, sense(enabled));
    let (fill, edge, ink) = look(&r, false, enabled, false);
    ui.painter().rect(rect, tokens::RADIUS, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    let mut x = rect.min.x + tokens::SPACE_3;
    if let Some(name) = name {
        icon(ui.painter(), name, pos2(x + tokens::ICON / 2.0, rect.center().y), tokens::ICON, ink);
        x += before;
    }
    text(ui.painter(), pos2(x, rect.center().y), Align2::LEFT_CENTER, words, Type::Strong, ink, size.x);
    r
}

/// A letter that is on or off: X, Y, Z, or a channel.
pub fn chip(ui: &mut Ui, letter: &str, words: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(tokens::CONTROL_SMALL, 22.0), Sense::click());
    let (fill, edge, ink) = look(&r, on, true, false);
    let ink = if on || r.hovered() { ink } else { tokens::TEXT_MUTED };
    ui.painter().rect(rect, tokens::RADIUS, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    text(ui.painter(), rect.center(), Align2::CENTER_CENTER, letter, Type::NumberThin, ink, 30.0);
    tip(r, words)
}

/// One of a few. Gives the one that was pressed.
pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, all: &[(T, &str)], now: T) -> Option<T> {
    let mut out = None;
    let wide: Vec<f32> = all
        .iter()
        .map(|(_, w)| ui.painter().layout_no_wrap((*w).to_owned(), Type::Label.font(), tokens::TEXT).size().x + 18.0)
        .collect();
    let (whole, _) = ui.allocate_exact_size(vec2(wide.iter().sum(), tokens::CONTROL_SMALL), Sense::hover());
    ui.painter().rect_filled(whole, tokens::RADIUS, tokens::SURFACE_RAISED);
    let mut x = whole.min.x;
    for ((value, words), wide) in all.iter().zip(wide) {
        let rect = Rect::from_min_size(pos2(x, whole.min.y), vec2(wide, whole.height()));
        let r = ui.interact(rect, ui.scope_id().with(("segment", *words, whole.min.x as i32)), Sense::click());
        let on = *value == now;
        if on {
            ui.painter().rect_filled(rect, tokens::RADIUS, tokens::ACCENT_FILL);
        } else if r.hovered() {
            ui.painter().rect_filled(rect, tokens::RADIUS, tokens::SURFACE_HOVER);
        }
        let ink = if on {
            tokens::ACCENT
        } else if r.hovered() {
            tokens::TEXT
        } else {
            tokens::TEXT_MUTED
        };
        text(ui.painter(), rect.center(), Align2::CENTER_CENTER, words, Type::Label, ink, wide);
        if r.clicked() && !on {
            out = Some(*value);
        }
        x += wide;
    }
    ui.painter().rect_stroke(whole, tokens::RADIUS, Stroke::new(1.0, tokens::LINE), StrokeKind::Inside);
    out
}

/// A workspace on the top bar.
pub fn tab(ui: &mut Ui, words: &str, on: bool, hint: &str) -> Response {
    let wide = ui.painter().layout_no_wrap(words.to_owned(), Type::Strong.font(), tokens::TEXT).size().x + 24.0;
    let (rect, r) = ui.allocate_exact_size(vec2(wide, tokens::CONTROL), Sense::click());
    if on {
        ui.painter().rect_filled(rect, tokens::RADIUS, tokens::ACCENT_FILL);
    }
    let ink = if on {
        tokens::ACCENT
    } else if r.hovered() {
        tokens::TEXT
    } else {
        tokens::TEXT_MUTED
    };
    text(ui.painter(), rect.center(), Align2::CENTER_CENTER, words, Type::Strong, ink, wide);
    tip(r, hint)
}

/// The round one, with a dot when something waits, and a ring that fills while something is done.
pub fn round(ui: &mut Ui, name: &str, words: &str, on: bool, dot: bool, part: Option<f32>) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(tokens::CONTROL, tokens::CONTROL), Sense::click());
    let (fill, edge, ink) = look(&r, on, true, false);
    let (mid, radius) = (rect.center(), tokens::CONTROL / 2.0 - 1.0);
    ui.painter().circle(mid, radius, fill, Stroke::new(1.0, edge));
    icon(ui.painter(), name, mid, tokens::ICON, ink);
    if let Some(part) = part {
        let n = (48.0 * part.clamp(0.02, 1.0)) as usize;
        let at = |i: usize| mid + egui::Vec2::angled((i as f32 / 48.0 - 0.25) * std::f32::consts::TAU) * radius;
        ui.painter().add(egui::Shape::line((0..=n).map(at).collect(), Stroke::new(2.0, tokens::ACCENT)));
    } else if dot {
        ui.painter().circle(mid + vec2(9.0, -9.0), 4.0, tokens::ACCENT, Stroke::new(1.5, tokens::BG));
    }
    tip(r, words)
}

/// As wide as there is room for. Strong: what he most likely wants.
pub fn wide_button(ui: &mut Ui, words: &str, strong: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), tokens::CONTROL), Sense::click());
    let (mut fill, mut edge, mut ink) = look(&r, false, true, false);
    if strong {
        let light = if r.hovered() { 0.88 } else { 1.0 };
        fill = tokens::mix(tokens::ACCENT, light, tokens::TEXT);
        (edge, ink) = (fill, tokens::ON_ACCENT);
    }
    ui.painter().rect(rect, tokens::RADIUS, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    text(ui.painter(), rect.center(), Align2::CENTER_CENTER, words, Type::Strong, ink, rect.width() - 16.0);
    r
}
