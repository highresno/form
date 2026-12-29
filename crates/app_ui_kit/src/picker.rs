//! A colour: a field of light and strength, a strip of hues, and the number.

use crate::tokens::{self, Type};
use crate::{Did, menu_under};
use egui::{Color32, Mesh, PointerButton, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

pub fn swatch(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, color: [f32; 3]) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(("swatch", id)), Sense::click());
    let edge = if r.hovered() { tokens::TEXT } else { tokens::SWATCH_EDGE };
    ui.painter().rect(rect, tokens::RADIUS_SMALL, tokens::color(color), Stroke::new(1.0, edge), StrokeKind::Inside);
    r
}

/// A swatch that opens the picker.
pub fn color_field(ui: &mut Ui, rect: Rect, id: &str, color: &mut [f32; 3]) -> Did {
    let r = swatch(ui, rect, id, *color);
    menu_under(&r, true, |ui| pick(ui, color)).unwrap_or(Did::Nothing)
}

fn rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    // In the space of the screen, as every picker shows it.
    let f = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)]
}

fn pick(ui: &mut Ui, color: &mut [f32; 3]) -> Did {
    let id = ui.scope_id().with("picker");
    // Grey has no hue of its own, so the last one is kept.
    let now = {
        let [r, g, b] = *color;
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        let d = high - low;
        let h = if d < 1e-5 {
            None
        } else if high == r {
            Some(((g - b) / d).rem_euclid(6.0) / 6.0)
        } else if high == g {
            Some(((b - r) / d + 2.0) / 6.0)
        } else {
            Some(((r - g) / d + 4.0) / 6.0)
        };
        (h, if high > 0.0 { d / high } else { 0.0 }, high)
    };
    let kept: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let mut hue = if now.1 > 0.02 && now.2 > 0.02 { now.0.unwrap_or(kept) } else { kept };
    if (hue - kept).abs() > 0.98 {
        hue = kept;
    }
    let (mut s, mut v) = (now.1, now.2);
    let mut did = Did::Nothing;
    let mut take = |r: &Response| {
        if r.dragged_by(PointerButton::Primary) || r.is_pointer_button_down_on() {
            did = Did::Drag;
        }
        if r.drag_stopped() || r.clicked() {
            did = Did::Done;
        }
        did == Did::Drag || did == Did::Done
    };
    let [w, h] = tokens::PICKER;
    let (field, r) = ui.allocate_exact_size(vec2(w, h), Sense::click_and_drag());
    if take(&r)
        && let Some(p) = r.interact_pointer_pos()
    {
        s = ((p.x - field.min.x) / field.width()).clamp(0.0, 1.0);
        v = 1.0 - ((p.y - field.min.y) / field.height()).clamp(0.0, 1.0);
        *color = rgb(hue, s, v);
    }
    const N: usize = 16;
    let mut mesh = Mesh::default();
    for y in 0..=N {
        for x in 0..=N {
            let t = vec2(x as f32, y as f32) / N as f32;
            mesh.colored_vertex(field.min + t * field.size(), tokens::color(rgb(hue, t.x, 1.0 - t.y)));
        }
    }
    let row = N as u32 + 1;
    for y in 0..N as u32 {
        for x in 0..N as u32 {
            let a = y * row + x;
            mesh.add_triangle(a, a + 1, a + row);
            mesh.add_triangle(a + 1, a + row + 1, a + row);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    let at = pos2(field.min.x + s * field.width(), field.max.y - v * field.height());
    ui.painter().circle_stroke(at, 6.0, Stroke::new(3.0, tokens::HALO));
    ui.painter().circle_stroke(at, 6.0, Stroke::new(1.5, Color32::WHITE));
    ui.add_space(8.0);
    let (strip, r) = ui.allocate_exact_size(vec2(w, 14.0), Sense::click_and_drag());
    if take(&r)
        && let Some(p) = r.interact_pointer_pos()
    {
        hue = ((p.x - strip.min.x) / strip.width()).clamp(0.0, 0.9999);
        *color = rgb(hue, s, v);
    }
    let mut mesh = Mesh::default();
    for x in 0..=36u32 {
        let t = x as f32 / 36.0;
        let c = tokens::color(rgb(t, 0.85, 0.95));
        mesh.colored_vertex(pos2(strip.min.x + t * strip.width(), strip.min.y), c);
        mesh.colored_vertex(pos2(strip.min.x + t * strip.width(), strip.max.y), c);
        if x > 0 {
            let i = x * 2;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    let x = strip.min.x + hue * strip.width();
    ui.painter().vline(x, strip.expand(2.0).y_range(), Stroke::new(4.0, tokens::HALO));
    ui.painter().vline(x, strip.expand(2.0).y_range(), Stroke::new(2.0, Color32::WHITE));
    ui.data_mut(|d| d.insert_temp(id, hue));
    ui.add_space(8.0);
    let c = tokens::color(*color);
    let field = id.with("number");
    let own = format!("{:02X}{:02X}{:02X}", c.r(), c.g(), c.b());
    let mut words: String = ui.data(|d| d.get_temp(field)).filter(|_| ui.memory(|m| m.has_focus(field))).unwrap_or(own);
    let (rect, _) = ui.allocate_exact_size(vec2(w, tokens::CONTROL), Sense::hover());
    ui.painter().rect(rect, tokens::RADIUS, tokens::SURFACE_SUNK, Stroke::new(1.0, tokens::LINE), StrokeKind::Inside);
    let edit = egui::TextEdit::singleline(&mut words)
        .id(field)
        .frame(egui::Frame::NONE)
        .font(Type::Number.font())
        .margin(vec2(8.0, 6.0));
    let r = ui.put(rect, edit);
    if r.changed() {
        ui.data_mut(|d| d.insert_temp(field, words.clone()));
    }
    let hex = words.trim().trim_start_matches('#');
    if r.lost_focus()
        && hex.len() == 6
        && let Ok(n) = u32::from_str_radix(hex, 16)
    {
        *color = [n >> 16 & 255, n >> 8 & 255, n & 255].map(|x| x as f32 / 255.0);
        did = Did::Done;
    }
    did
}
