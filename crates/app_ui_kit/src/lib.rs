//! The parts every panel is made of. Nothing else draws a button, a value or a row. See COMPONENTS.md.

mod buttons;
mod icons;
pub mod landing;
mod menu;
pub mod panel;
mod picker;
mod rows;
pub mod tokens;
mod values;

pub use buttons::{button, chip, icon_button, icon_button_at, round, segmented, tab, tool_button, wide_button};
pub use icons::{exists, icon};
pub use menu::{Pick, dropdown, dropdown_button, menu_heading, menu_on_right, menu_row, menu_under, separator};
pub use picker::{color_field, swatch};
pub use rows::{Row, heading, line, list_row, name_field, note_line, plate, search_field, toggle, words, words_field};
pub use values::{Did, Spec, value, value_small};

use egui::{Align2, Color32, Painter, Pos2, Rect, Response, Ui};
use tokens::Type;

/// Words in one line, cut with dots when there is no room. Gives how wide they became.
pub fn text(painter: &Painter, at: Pos2, align: Align2, words: &str, kind: Type, color: Color32, most: f32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(words.to_owned(), kind.font(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(most.max(4.0));
    let galley = painter.layout_job(job);
    let rect = align.anchor_size(at, galley.size());
    let wide = galley.size().x;
    painter.galley(rect.min, galley, color);
    wide
}

/// How wide the words are in one line.
pub fn width(painter: &Painter, words: &str, kind: Type) -> f32 {
    painter.layout_no_wrap(words.to_owned(), kind.font(), Color32::WHITE).size().x
}

pub fn tip(response: Response, words: &str) -> Response {
    if words.is_empty() {
        response
    } else {
        response.on_hover_text(egui::RichText::new(words).font(Type::Label.font()))
    }
}

/// A panel: its fill and its edge.
pub fn area(ui: &Ui, rect: Rect) {
    let stroke = egui::Stroke::new(tokens::HAIRLINE, tokens::LINE);
    ui.painter().rect(rect, tokens::RADIUS, tokens::SURFACE, stroke, egui::StrokeKind::Inside);
}
