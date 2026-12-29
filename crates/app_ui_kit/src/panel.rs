//! The frame around every panel: edge, tabs, head with its sign, and the space between two.

use crate::tokens::{self, Type};
use crate::{icon, icon_button_at, text, width};
use egui::{Align2, CursorIcon, Id, PointerButton, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// The parts of an area, from the top.
#[derive(Debug, Clone, Copy)]
pub struct Parts {
    /// The row of tabs, when it has one.
    pub tabs: Option<Rect>,
    pub head: Rect,
    pub body: Rect,
}

/// The ground and the edge of an area. `hot`: the pointer is in it, so keys go to it.
pub fn area(ui: &Ui, rect: Rect, hot: bool, tabbed: bool) -> Parts {
    let painter = ui.painter();
    let edge = Stroke::new(tokens::HAIRLINE, if hot { tokens::EDGE } else { tokens::LINE });
    painter.rect(rect, tokens::RADIUS, tokens::SURFACE, edge, StrokeKind::Inside);
    let inner = rect.shrink(tokens::HAIRLINE);
    let (tabs, rest) = inner.split_top_bottom_at_y(inner.top() + if tabbed { tokens::CONTROL } else { 0.0 });
    let head = rest.with_max_y(rest.top() + tokens::VIEW_BAR);
    let line = Stroke::new(tokens::HAIRLINE, tokens::LINE);
    if tabbed {
        painter.rect_filled(tabs, tokens::RADIUS, tokens::BG);
        painter.hline(tabs.x_range(), tabs.bottom(), line);
    }
    painter.hline(head.x_range(), head.bottom(), line);
    Parts { tabs: tabbed.then_some(tabs), head, body: rest.with_min_y(head.bottom() + tokens::HAIRLINE) }
}

/// The panel's own sign at the left of its head; its menu is behind it. Also gives the room right of it.
pub fn sign(ui: &Ui, id: Id, head: Rect, name: &str, words: &str) -> (Response, Rect) {
    let at = pos2(head.left() + tokens::SPACE_1, head.center().y - tokens::CONTROL_SMALL / 2.0);
    let room = head.right() - at.x - tokens::SPACE_1;
    let wide = (width(ui.painter(), words, Type::Heading) + 48.0).min(room);
    let rect = Rect::from_min_size(at, vec2(wide, tokens::CONTROL_SMALL));
    let response = ui.interact(rect, id, Sense::click());
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, tokens::RADIUS, tokens::SURFACE_HOVER);
    }
    let ink = if response.hovered() { tokens::TEXT } else { tokens::TEXT_MUTED };
    icon(painter, name, pos2(rect.left() + 12.0, rect.center().y), tokens::ICON, ink);
    let at = pos2(rect.left() + 26.0, rect.center().y);
    text(painter, at, Align2::LEFT_CENTER, words, Type::Heading, tokens::TEXT, rect.width() - 42.0);
    icon(painter, "down", pos2(rect.right() - 7.0, rect.center().y), 9.0, tokens::TEXT_MUTED);
    (response, head.with_min_x(rect.right() + tokens::SPACE_1))
}

/// What he does with the row of tabs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TabAsk {
    Show(usize),
    Close(usize),
    /// He takes hold of it.
    Drag(usize),
}

/// The tabs of an area, above its head: names with their icons. Also gives the button for one more.
pub fn tab_row(ui: &mut Ui, id: Id, row: Rect, tabs: &[(&str, &str)], shown: usize) -> (Option<TabAsk>, Response) {
    let mut ask = None;
    let small = tokens::CONTROL_SMALL;
    let room = (row.width() - small - tokens::SPACE_1) / tabs.len().max(1) as f32;
    let place = |left: f32| Rect::from_center_size(pos2(left + small / 2.0, row.center().y), vec2(small, small));
    let mut left = row.left();
    for (n, (words, name)) in tabs.iter().enumerate() {
        let current = n == shown;
        let own = width(ui.painter(), words, Type::Label) + tokens::ICON + 3.0 * tokens::SPACE_2 + small;
        let rect = Rect::from_min_size(pos2(left, row.top()), vec2(own.min(room), row.height()));
        let response = ui.interact(rect, id.with(n), Sense::click_and_drag());
        let over = ui.rect_contains_pointer(rect);
        let painter = ui.painter();
        if current || over {
            let fill = if current { tokens::SURFACE } else { tokens::SURFACE_RAISED };
            painter.rect_filled(rect, tokens::RADIUS, fill);
        }
        let color = if current || over { tokens::TEXT } else { tokens::TEXT_MUTED };
        let at = pos2(rect.left() + tokens::SPACE_2, rect.center().y);
        icon(painter, name, at + vec2(tokens::ICON / 2.0, 0.0), tokens::ICON, color);
        let most = rect.width() - tokens::ICON - 2.0 * tokens::SPACE_2 - small;
        let words_at = at + vec2(tokens::ICON + tokens::SPACE_2, 0.0);
        text(painter, words_at, Align2::LEFT_CENTER, words, Type::Label, color, most);
        if response.clicked() {
            ask = Some(TabAsk::Show(n));
        } else if response.drag_started_by(PointerButton::Primary) {
            ask = Some(TabAsk::Drag(n));
        } else if response.middle_clicked() && tabs.len() > 1 {
            ask = Some(TabAsk::Close(n));
        }
        if tabs.len() > 1
            && (current || over)
            && icon_button_at(ui, place(rect.right() - small), "close", "", false, true).clicked()
        {
            ask = Some(TabAsk::Close(n));
        }
        left = rect.right() + tokens::HAIRLINE;
    }
    (ask, icon_button_at(ui, place(left), "plus", "", false, true))
}

/// The space between two panels, that he can take hold of. It is easier to hit than it looks. `held`: it, or one on the
/// same line, is being dragged.
pub fn divider(ui: &Ui, id: Id, rect: Rect, held: bool) -> Response {
    let standing = rect.height() > rect.width();
    let wider = if standing { vec2(tokens::SPACE_1 / 2.0, 0.0) } else { vec2(0.0, tokens::SPACE_1 / 2.0) };
    let cursor = if standing { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical };
    let response = ui.interact(rect.expand2(wider), id, Sense::click_and_drag()).on_hover_and_drag_cursor(cursor);
    if held || response.hovered() {
        let length = if standing { vec2(1.0, tokens::SPACE_2) } else { vec2(tokens::SPACE_2, 1.0) };
        let color = if held { tokens::TEXT_MUTED } else { tokens::EDGE };
        ui.painter().rect_filled(rect.shrink2(length), tokens::RADIUS_SMALL, color);
    }
    response
}

/// The ground under what floats in a window.
pub fn window(ui: &Ui, rect: Rect) {
    let edge = Stroke::new(tokens::HAIRLINE, tokens::BORDER_CONTROL);
    ui.painter().rect(rect, tokens::RADIUS, tokens::BG, edge, StrokeKind::Inside);
}
