use crate::tokens::{self, Type};
use crate::{icon, text};
use egui::{Align2, Popup, PopupCloseBehavior, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

/// A row in a menu. True: he chose it.
pub fn menu_row(ui: &mut Ui, name: Option<&str>, words: &str, keys: &str, on: bool, enabled: bool) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width().max(tokens::MENU_WIDTH), tokens::CONTROL), sense);
    if r.hovered() && enabled {
        ui.painter().rect_filled(rect, tokens::RADIUS, tokens::SURFACE_HOVER);
    }
    let ink = if on { tokens::ACCENT } else { tokens::TEXT };
    let ink = if enabled { ink } else { ink.gamma_multiply(tokens::DISABLED) };
    let mut x = rect.min.x + tokens::SPACE_2;
    if let Some(name) = name {
        icon(
            ui.painter(),
            name,
            pos2(x + 8.0, rect.center().y),
            tokens::ICON_SMALL,
            if on { ink } else { tokens::TEXT_MUTED },
        );
        x += 24.0;
    }
    let right = rect.max.x - tokens::SPACE_2;
    let wide = text(
        ui.painter(),
        pos2(right, rect.center().y),
        Align2::RIGHT_CENTER,
        keys,
        Type::Small,
        tokens::TEXT_MUTED,
        90.0,
    );
    text(ui.painter(), pos2(x, rect.center().y), Align2::LEFT_CENTER, words, Type::Label, ink, right - wide - x);
    if r.clicked() {
        ui.close();
    }
    r.clicked()
}

pub fn separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, tokens::LINE));
}

pub fn menu_heading(ui: &mut Ui, words: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(tokens::MENU_WIDTH), 24.0), Sense::hover());
    let at = pos2(rect.min.x + tokens::SPACE_2, rect.center().y);
    text(ui.painter(), at, Align2::LEFT_CENTER, words, Type::Small, tokens::TEXT_MUTED, rect.width());
}

/// What opens when he presses `r`.
pub fn menu_under<R>(r: &Response, stays: bool, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let behavior = if stays { PopupCloseBehavior::CloseOnClickOutside } else { PopupCloseBehavior::CloseOnClick };
    Popup::menu(r)
        .close_behavior(behavior)
        .gap(2.0)
        .show(|ui| {
            egui::ScrollArea::vertical()
                .max_height(ui.ctx().content_rect().height() * 0.7)
                .show(ui, |ui| {
                    ui.set_width(tokens::MENU_WIDTH);
                    add(ui)
                })
                .inner
        })
        .map(|r| r.inner)
}

/// What opens where he presses `r` with the right button.
pub fn menu_on_right(r: &Response, add: impl FnOnce(&mut Ui)) {
    Popup::context_menu(r).show(|ui| {
        ui.set_width(tokens::MENU_WIDTH);
        add(ui);
    });
}

pub struct Pick<'a, T> {
    pub value: T,
    pub words: String,
    pub icon: Option<&'a str>,
}

/// What is chosen, and the others when he presses it. `rect` None: as wide as the words.
pub fn dropdown<T: Clone + PartialEq>(
    ui: &mut Ui,
    rect: Option<Rect>,
    id: &str,
    all: &[Pick<T>],
    now: &T,
) -> Option<T> {
    let words = all.iter().find(|p| p.value == *now).map_or("", |p| p.words.as_str());
    let r = under_button(ui, rect, id, words);
    menu_under(&r, false, |ui| {
        let mut out = None;
        for p in all {
            if menu_row(ui, p.icon, &p.words, "", p.value == *now, true) {
                out = Some(p.value.clone());
            }
        }
        out
    })
    .flatten()
}

/// What a dropdown looks like when it is closed, at the end of a row.
pub fn dropdown_button(ui: &mut Ui, rect: Rect, id: &str, words: &str) -> Response {
    under_button(ui, Some(rect), id, words)
}

fn under_button(ui: &mut Ui, rect: Option<Rect>, id: &str, words: &str) -> Response {
    let wide = ui.painter().layout_no_wrap(words.to_owned(), Type::Strong.font(), tokens::TEXT).size().x;
    let rect = match rect {
        Some(r) => Rect::from_min_max(
            pos2((r.max.x - wide - 28.0).max(r.min.x + r.width() * 0.4), r.center().y - 12.0),
            pos2(r.max.x, r.center().y + 12.0),
        ),
        None => ui.allocate_exact_size(vec2(wide + 30.0, tokens::CONTROL_SMALL), Sense::hover()).0,
    };
    let r = ui.interact(rect, ui.scope_id().with(("dropdown", id)), Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, tokens::RADIUS, tokens::SURFACE_HOVER);
    }
    text(
        ui.painter(),
        pos2(rect.max.x - 24.0, rect.center().y),
        Align2::RIGHT_CENTER,
        words,
        Type::Strong,
        tokens::TEXT,
        rect.width() - 28.0,
    );
    icon(ui.painter(), "down", pos2(rect.max.x - 12.0, rect.center().y), 12.0, tokens::TEXT_MUTED);
    r
}
