//! What the hands say while panels are dragged.

use egui::{Context, Key, PointerButton, Pos2};

/// Esc or the right button: put it all back.
pub fn cancelled(ctx: &Context) -> bool {
    ctx.input(|i| i.key_pressed(Key::Escape) || i.pointer.button_pressed(PointerButton::Secondary))
}

pub fn in_steps(ctx: &Context) -> bool {
    ctx.input(|i| i.modifiers.command)
}

/// Only this edge, not those on the same line.
pub fn alone(ctx: &Context) -> bool {
    ctx.input(|i| i.modifiers.alt)
}

/// It floats.
pub fn loose(ctx: &Context) -> bool {
    ctx.input(|i| i.modifiers.shift)
}

/// Where he pressed. A drag is known first when he has moved a little.
pub fn pressed_at(ctx: &Context) -> Option<Pos2> {
    ctx.input(|i| i.pointer.press_origin())
}
