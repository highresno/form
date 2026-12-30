use crate::tokens::{self, Type};
use crate::{Did, icon, text};
use egui::{Align2, Color32, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// Bold words over some rows. The room to the right is given back for buttons.
pub fn heading(ui: &mut Ui, words: &str) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let at = pos2(rect.min.x + tokens::SPACE_2, rect.center().y);
    text(ui.painter(), at, Align2::LEFT_CENTER, words, Type::Heading, tokens::TEXT, rect.width() - 70.0);
    rect
}

/// Quiet words over a list.
pub fn line(ui: &mut Ui, words: &str) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let at = pos2(rect.min.x + tokens::SPACE_3, rect.center().y);
    text(ui.painter(), at, Align2::LEFT_CENTER, words, Type::Label, tokens::TEXT_MUTED, rect.width() - 70.0);
    rect
}

/// A name and what belongs to it, to read only.
pub fn note_line(ui: &mut Ui, words: &str, value: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let y = rect.center().y;
    let wide = text(
        ui.painter(),
        pos2(rect.min.x + tokens::SPACE_2, y),
        Align2::LEFT_CENTER,
        words,
        Type::Label,
        tokens::TEXT_MUTED,
        rect.width(),
    );
    text(
        ui.painter(),
        pos2(rect.max.x - tokens::SPACE_2, y),
        Align2::RIGHT_CENTER,
        value,
        Type::NumberThin,
        tokens::TEXT_MUTED,
        rect.width() - wide - 24.0,
    );
}

/// A name to the left with room to the right, which is given back.
pub fn words(ui: &mut Ui, words: &str) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), tokens::ROW), Sense::hover());
    let at = pos2(rect.min.x + tokens::SPACE_2, rect.center().y);
    text(ui.painter(), at, Align2::LEFT_CENTER, words, Type::Label, tokens::TEXT_MUTED, rect.width() * 0.55);
    ui.painter().hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, tokens::LINE_SOFT));
    rect.shrink2(vec2(tokens::SPACE_1, 0.0))
}

/// On or off. True: he pressed it.
pub fn toggle(ui: &mut Ui, name: &str, on: bool) -> bool {
    let rect = words(ui, name);
    let [w, h] = tokens::SWITCH;
    let own = Rect::from_center_size(pos2(rect.max.x - w / 2.0 - 2.0, rect.center().y), vec2(w, h));
    let r = ui.interact(rect, ui.scope_id().with(("toggle", name, rect.min.y as i32)), Sense::click());
    let t = ui.ctx().animate_bool(r.id, on);
    let fill = tokens::mix(tokens::ACCENT, t, tokens::SURFACE_HOVER);
    ui.painter().rect_filled(own, tokens::RADIUS_PILL, fill);
    let x = egui::lerp(own.min.x + h / 2.0..=own.max.x - h / 2.0, t);
    let knob = if on { tokens::ON_ACCENT } else { tokens::BORDER_CONTROL };
    ui.painter().circle_filled(pos2(x, own.center().y), h / 2.0 - 3.0, knob);
    r.clicked()
}

/// What a row in a list looks like.
#[derive(Default)]
pub struct Row<'a> {
    pub icon: Option<&'a str>,
    pub words: &'a str,
    /// To the right, quiet.
    pub count: Option<String>,
    pub on: bool,
    pub faded: bool,
    pub warn: bool,
    pub tall: f32,
    /// Room before the words, for pictures that the panel draws itself.
    pub before: f32,
    /// Room after them, for buttons.
    pub after: f32,
}

/// A row in a list. The panel draws what is before and after the words in the place it is given.
pub fn list_row(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, row: &Row) -> Response {
    let tall = if row.tall > 0.0 { row.tall } else { tokens::CONTROL };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
    let r = ui.interact(rect, ui.scope_id().with(("row", id)), Sense::click_and_drag());
    if row.on {
        ui.painter().rect_filled(rect, 0.0, tokens::ACCENT_FILL);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, 0.0, tokens::SURFACE_RAISED);
    }
    let mut ink = if row.on { tokens::ACCENT } else { tokens::TEXT };
    if row.faded {
        ink = ink.gamma_multiply(tokens::DISABLED);
    }
    if row.warn {
        ink = tokens::WARN;
    }
    let mut x = rect.min.x + tokens::SPACE_3 + row.before;
    if let Some(name) = row.icon {
        let quiet = if row.on { ink } else { tokens::TEXT_MUTED };
        icon(ui.painter(), name, pos2(x + 7.0, rect.center().y), tokens::ICON_SMALL, quiet);
        x += 22.0;
    }
    let mut right = rect.max.x - row.after - tokens::SPACE_2;
    if let Some(count) = &row.count {
        right -= text(
            ui.painter(),
            pos2(right, rect.center().y),
            Align2::RIGHT_CENTER,
            count,
            Type::NumberThin,
            tokens::TEXT_MUTED,
            60.0,
        ) + 6.0;
    }
    text(ui.painter(), pos2(x, rect.center().y), Align2::LEFT_CENTER, row.words, Type::Label, ink, right - x);
    r
}

/// A field to write a name in, in place of the words of a row. True when he is done.
pub fn name_field(ui: &mut Ui, rect: Rect, words: &mut String) -> bool {
    ui.painter().rect(rect, tokens::RADIUS, tokens::SURFACE_SUNK, Stroke::new(1.0, tokens::ACCENT), StrokeKind::Inside);
    let edit = egui::TextEdit::singleline(words)
        .frame(egui::Frame::NONE)
        .font(Type::Label.font())
        .margin(vec2(4.0, 3.0))
        .align(Align2::LEFT_CENTER);
    let r = ui.put(rect, edit);
    if !r.has_focus() && !r.lost_focus() {
        r.request_focus();
        // All of it is chosen, so that what he writes takes its place.
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
        let (start, end) = (egui::text::CCursor::new(0), egui::text::CCursor::new(words.chars().count()));
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(start, end)));
        state.store(ui.ctx(), r.id);
    }
    r.lost_focus()
}

/// Where he looks for something in a long list. It has the keys at once.
pub fn search_field(ui: &mut Ui, words: &mut String) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), tokens::CONTROL), Sense::hover());
    let field = Rect::from_min_max(pos2(rect.min.x + 28.0, rect.min.y), rect.max);
    icon(ui.painter(), "search", pos2(rect.min.x + 16.0, rect.center().y), tokens::ICON_SMALL, tokens::TEXT_MUTED);
    let edit = egui::TextEdit::singleline(words)
        .frame(egui::Frame::NONE)
        .font(Type::Label.font())
        .margin(vec2(4.0, 6.0))
        .align(Align2::LEFT_CENTER);
    let r = ui.put(field, edit);
    if !r.has_focus() && !r.lost_focus() {
        r.request_focus();
    }
    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// Words he writes over several lines. Every letter is seen at once, and is one step when he goes elsewhere. `now`: it
/// takes the keys, with all of it chosen.
pub fn words_field(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, words: &mut String, now: bool) -> Did {
    let id = ui.scope_id().with(id);
    let has_focus = ui.memory(|m| m.has_focus(id));
    let edge = if has_focus { tokens::ACCENT } else { tokens::LINE };
    let frame = egui::Frame::new()
        .fill(tokens::SURFACE_SUNK)
        .corner_radius(tokens::RADIUS)
        .stroke(Stroke::new(1.0, edge))
        .inner_margin(vec2(6.0, 5.0))
        .outer_margin(vec2(tokens::SPACE_1, tokens::SPACE_1));
    let rows = words.lines().count().clamp(2, 8);
    let edit = egui::TextEdit::multiline(words)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(Type::Label.font())
        .desired_rows(rows)
        .desired_width(f32::INFINITY);
    let r = frame.show(ui, |ui| ui.add(edit)).inner;
    if now {
        r.request_focus();
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
        let (start, end) = (egui::text::CCursor::new(0), egui::text::CCursor::new(words.chars().count()));
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(start, end)));
        state.store(ui.ctx(), id);
    }
    if r.lost_focus() {
        Did::Done
    } else if r.changed() {
        Did::Drag
    } else {
        Did::Nothing
    }
}

/// A small dark plate with words, over a picture.
pub fn plate(ui: &Ui, at: egui::Pos2, align: Align2, name: Option<&str>, words: &str, ink: Color32) -> Rect {
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("plate")));
    let galley = painter.layout_no_wrap(words.to_owned(), Type::Label.font(), ink);
    let before = if name.is_some() { 22.0 } else { 0.0 };
    let rect = align.anchor_size(at, vec2(galley.size().x + before + 24.0, 30.0));
    painter.rect(rect, tokens::RADIUS_FLOATING, tokens::FLOATING, Stroke::new(1.0, tokens::EDGE), StrokeKind::Inside);
    if let Some(name) = name {
        icon(&painter, name, pos2(rect.min.x + 19.0, rect.center().y), tokens::ICON_SMALL, tokens::ACCENT);
    }
    painter.galley(pos2(rect.min.x + 12.0 + before, rect.center().y - galley.size().y / 2.0), galley, ink);
    rect
}
