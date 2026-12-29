//! A number with ticks under it. Pull it sideways, or click it and write. Backspace over it puts it back, Ctrl goes in
//! steps, right-click or Esc while pulling leaves it as it was.

use crate::text;
use crate::tokens::{self, Type};
use egui::{Align2, Key, PointerButton, Rect, Sense, Stroke, Ui, pos2, vec2};

/// What he did with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Did {
    Nothing,
    /// He is pulling: show it, but it is not a step yet.
    Drag,
    Done,
    Cancel,
}

#[derive(Clone, Copy)]
pub struct Spec {
    pub range: [f32; 2],
    pub reset: f32,
    /// 100: shown as percent.
    pub shown: f32,
    pub decimals: usize,
    pub unit: &'static str,
    /// Finer at the low end.
    pub curved: bool,
}

impl Spec {
    pub const fn new(low: f32, high: f32, reset: f32) -> Self {
        Self { range: [low, high], reset, shown: 1.0, decimals: 2, unit: "", curved: false }
    }

    pub const fn part(reset: f32) -> Self {
        Self { range: [0.0, 1.0], reset, shown: 100.0, decimals: 0, unit: "%", curved: false }
    }

    pub const fn whole(low: f32, high: f32, reset: f32) -> Self {
        Self { range: [low, high], reset, shown: 1.0, decimals: 0, unit: "", curved: false }
    }

    pub const fn reset(mut self, to: f32) -> Self {
        self.reset = to;
        self
    }

    /// Shown as percent, with one decimal.
    pub const fn percent(mut self) -> Self {
        (self.shown, self.decimals, self.unit) = (100.0, 1, "%");
        self
    }

    pub const fn unit(mut self, unit: &'static str) -> Self {
        self.unit = unit;
        self
    }

    pub const fn curved(mut self) -> Self {
        self.curved = true;
        self
    }

    pub const fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals;
        self
    }

    fn to_part(self, v: f32) -> f32 {
        let [a, b] = self.range;
        let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
        if self.curved { t.powf(1.0 / 2.5) } else { t }
    }

    fn from_part(self, t: f32) -> f32 {
        let [a, b] = self.range;
        let t = t.clamp(0.0, 1.0);
        a + (b - a) * if self.curved { t.powf(2.5) } else { t }
    }

    fn rounded(self, v: f32) -> f32 {
        let k = 10f32.powi(self.decimals as i32) * self.shown;
        ((v * k).round() / k).clamp(self.range[0], self.range[1])
    }

    fn words(self, v: f32) -> String {
        let v = v * self.shown;
        let s = format!("{v:.*}", self.decimals);
        if s.trim_start_matches(['-', '0', '.']).is_empty() { s.trim_start_matches('-').to_owned() } else { s }
    }
}

/// A row in a panel: the name to the left, the number to the right.
pub fn value(ui: &mut Ui, words: &str, v: &mut f32, spec: Spec) -> Did {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), tokens::ROW), Sense::hover());
    let own = Rect::from_min_max(
        pos2(rect.max.x - tokens::SPACE_1 - tokens::VALUE_WIDTH, rect.min.y),
        rect.max - vec2(tokens::SPACE_1, 0.0),
    );
    let most = own.min.x - rect.min.x - tokens::SPACE_3;
    let at = pos2(rect.min.x + tokens::SPACE_2, rect.center().y);
    text(ui.painter(), at, Align2::LEFT_CENTER, words, Type::Label, tokens::TEXT_MUTED, most);
    ui.painter().hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, tokens::LINE_SOFT));
    scale(ui, own, words, v, spec)
}

/// The same on the bar over a picture.
pub fn value_small(ui: &mut Ui, words: &str, v: &mut f32, spec: Spec) -> Did {
    let name = ui.painter().layout_no_wrap(words.to_owned(), Type::Label.font(), tokens::TEXT_MUTED).size().x;
    let (rect, _) = ui.allocate_exact_size(vec2(name + 8.0 + 70.0 + 10.0, tokens::CONTROL_SMALL), Sense::hover());
    text(ui.painter(), rect.left_center(), Align2::LEFT_CENTER, words, Type::Label, tokens::TEXT_MUTED, name + 2.0);
    scale(ui, Rect::from_min_max(pos2(rect.min.x + name + 8.0, rect.min.y), rect.max - vec2(10.0, 0.0)), words, v, spec)
}

#[derive(Clone, Default)]
struct Held {
    /// What it was, and how far he has pulled.
    start: f32,
    writing: Option<String>,
    off: bool,
}

fn scale(ui: &mut Ui, rect: Rect, words: &str, v: &mut f32, spec: Spec) -> Did {
    let id = ui.scope_id().with(("value", words, rect.min.y as i32, rect.min.x as i32));
    // The place may move while he pulls, so what he holds is kept by name alone.
    let r = ui.interact(rect, id, Sense::click_and_drag());
    let mut held: Held = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    let mut did = Did::Nothing;
    if held.writing.is_some() {
        return write(ui, rect, id, held, v, spec);
    }
    if r.drag_started_by(PointerButton::Primary) {
        held = Held { start: *v, ..Held::default() };
    }
    if r.dragged_by(PointerButton::Primary) && !held.off {
        let stop = ui.input(|i| i.pointer.button_pressed(PointerButton::Secondary) || i.key_pressed(Key::Escape));
        if stop {
            held.off = true;
            did = Did::Cancel;
        } else {
            let far = r.total_drag_delta().map_or(0.0, |d| d.x);
            let fine = if ui.input(|i| i.modifiers.shift) { 0.1 } else { 1.0 };
            let mut next = spec.from_part(spec.to_part(held.start) + far / rect.width() * fine);
            if ui.input(|i| i.modifiers.command) {
                next = spec.range[0] + ((spec.to_part(next) * 20.0).round() / 20.0) * (spec.range[1] - spec.range[0]);
            }
            *v = spec.rounded(next);
            did = Did::Drag;
        }
    }
    if r.drag_stopped_by(PointerButton::Primary) {
        did = if held.off { Did::Nothing } else { Did::Done };
        held = Held::default();
    }
    if r.clicked() {
        held.writing = Some(spec.words(*v));
    }
    if r.hovered() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Backspace)) {
        *v = spec.reset;
        did = Did::Done;
    }
    let hot = r.hovered() || r.dragged();
    let ink = if hot { tokens::TEXT } else { tokens::TEXT };
    let base = rect.max.y - 5.0;
    for i in 0..=10 {
        let x = rect.min.x + rect.width() * i as f32 / 10.0;
        let tall = if i % 5 == 0 { 4.0 } else { 2.5 };
        ui.painter().vline(
            x.round() + 0.5,
            base - tall..=base,
            Stroke::new(1.0, if hot { tokens::BORDER_CONTROL } else { tokens::EDGE }),
        );
    }
    let x = rect.min.x + rect.width() * spec.to_part(*v);
    ui.painter().vline(x, base - 6.0..=base, Stroke::new(2.0, tokens::ACCENT));
    let mut right = rect.max.x - 4.0;
    let y = rect.center().y - 4.0;
    if !spec.unit.is_empty() {
        right -= text(
            ui.painter(),
            pos2(right, y),
            Align2::RIGHT_CENTER,
            spec.unit,
            Type::NumberThin,
            tokens::TEXT_MUTED,
            24.0,
        ) + 2.0;
    }
    text(ui.painter(), pos2(right, y), Align2::RIGHT_CENTER, &spec.words(*v), Type::Number, ink, rect.width());
    if hot {
        ui.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    ui.data_mut(|d| d.insert_temp(id, held));
    did
}

fn write(ui: &mut Ui, rect: Rect, id: egui::Id, mut held: Held, v: &mut f32, spec: Spec) -> Did {
    let mut words = held.writing.take().unwrap_or_default();
    let field = id.with("field");
    let first = !ui.memory(|m| m.has_focus(field)) && !ui.data(|d| d.get_temp::<bool>(field).unwrap_or(false));
    ui.painter().rect(
        rect.shrink2(vec2(0.0, 3.0)),
        tokens::RADIUS,
        tokens::SURFACE_SUNK,
        Stroke::new(1.0, tokens::ACCENT),
        egui::StrokeKind::Inside,
    );
    let edit = egui::TextEdit::singleline(&mut words)
        .id(field)
        .frame(egui::Frame::NONE)
        .font(Type::Number.font())
        .align(egui::Align2::RIGHT_CENTER)
        .margin(vec2(4.0, 6.0));
    let r = ui.put(rect, edit);
    if first {
        r.request_focus();
        ui.data_mut(|d| d.insert_temp(field, true));
        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), field) {
            let end = egui::text::CCursor::new(words.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
            state.store(ui.ctx(), field);
        }
    }
    let mut did = Did::Nothing;
    if r.lost_focus() {
        ui.data_mut(|d| d.insert_temp(field, false));
        if !ui.input(|i| i.key_pressed(Key::Escape))
            && let Ok(n) = words.trim().trim_end_matches('%').replace(',', ".").parse::<f32>()
        {
            *v = (n / spec.shown).clamp(spec.range[0], spec.range[1]);
            did = Did::Done;
        }
    } else {
        held.writing = Some(words);
    }
    ui.data_mut(|d| d.insert_temp(id, held));
    did
}
