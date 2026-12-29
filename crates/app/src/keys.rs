//! What the keys do. The place on the keyboard is that of Blender where Blender has one.

use crate::app::{App, Workspace};
use crate::tools::Tool;
use crate::work::Want;
use egui::{Key, Modifiers, Ui};

/// For the list of keys: what it does, and what to press.
pub const LIST: &[(&str, &str)] = &[
    ("keys.turn", "Middle"),
    ("keys.pan", "Shift + middle"),
    ("keys.zoom", "Wheel, Ctrl + middle"),
    ("keys.views", "1, 3, 7"),
    ("keys.ortho", "5"),
    ("keys.frame", ". or Home"),
    ("keys.brush_size", "F, or [ ]"),
    ("keys.brush_hard", "Shift + F"),
    ("keys.straight", "Shift + click"),
    ("keys.erase", "Ctrl"),
    ("keys.decal", "G, R, S"),
    ("keys.cancel", "Esc, right-click"),
    ("keys.value", "Backspace"),
    ("action.undo", "Ctrl + Z"),
    ("action.redo", "Ctrl + Shift + Z"),
    ("action.save", "Ctrl + S"),
    ("action.export", "Ctrl + E"),
];

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = Modifiers::SHIFT;
const BOTH: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

impl App {
    pub fn keys(&mut self, ui: &Ui) {
        if ui.ctx().memory(|m| m.focused().is_some()) || self.chosen.renaming.is_some() {
            return;
        }
        // The one with more keys held is asked about first.
        let hit = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        if hit(BOTH, Key::Z) || hit(CTRL, Key::Y) {
            self.undo(false);
        }
        if hit(CTRL, Key::Z) {
            self.undo(true);
        }
        if hit(BOTH, Key::S) {
            self.save(true);
        }
        if hit(CTRL, Key::S) {
            self.save(false);
        }
        if hit(CTRL, Key::O) {
            self.ask_open(Want::Model);
        }
        if self.doc.is_none() {
            return;
        }
        if hit(CTRL, Key::E) {
            self.pick(Want::ExportTo);
        }
        for (key, workspace) in [Key::F1, Key::F2, Key::F3, Key::F4].into_iter().zip(Workspace::ALL) {
            if hit(NONE, key) {
                self.go_to(workspace);
            }
        }
        if !self.hold.is_none() {
            return;
        }
        self.decal_keys(ui);
        for (tool, m, key) in Tool::keys(self.workspace) {
            if hit(*m, *key) {
                self.tool[self.workspace as usize] = *tool;
            }
        }
        self.view_keys(ui);
        if hit(NONE, Key::Delete) || (self.workspace != Workspace::Paint && hit(NONE, Key::X)) {
            self.delete_chosen();
        }
        if hit(NONE, Key::OpenBracket) {
            self.settings.brush[0] = (self.settings.brush[0] / 1.15).max(0.001);
        }
        if hit(NONE, Key::CloseBracket) {
            self.settings.brush[0] = (self.settings.brush[0] * 1.15).min(0.5);
        }
        let hard = hit(SHIFT, Key::F);
        if hard || hit(NONE, Key::F) {
            self.start_sizing(ui, hard);
        }
    }

    fn view_keys(&mut self, ui: &Ui) {
        let hit = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        let now = self.camera.end();
        for (key, around, up) in [(Key::Num1, 0.0, 0.0), (Key::Num3, 90.0, 0.0), (Key::Num7, 0.0, 90.0)] {
            if hit(CTRL, key) {
                self.camera.look_from(around + if up == 0.0 { 180.0 } else { 0.0 }, -up);
            }
            if hit(NONE, key) {
                self.camera.look_from(around, up);
            }
        }
        for (key, around, up) in
            [(Key::Num4, -15.0, 0.0), (Key::Num6, 15.0, 0.0), (Key::Num8, 0.0, 15.0), (Key::Num2, 0.0, -15.0)]
        {
            if hit(NONE, key) {
                let up = (now.up + up).clamp(-90.0, 90.0);
                self.camera.go(crate::camera::Camera { around: now.around + around, up, ..now });
            }
        }
        if hit(NONE, Key::Num9) {
            self.camera.go(crate::camera::Camera { around: now.around + 180.0, up: -now.up, ..now });
        }
        if hit(NONE, Key::Num5) {
            self.camera.toggle_ortho();
        }
        if hit(NONE, Key::Home) {
            self.frame(true);
        }
        if hit(NONE, Key::Period) {
            self.frame(false);
        }
    }

    pub fn delete_chosen(&mut self) {
        match self.workspace {
            Workspace::Retopo => {
                if let Some(id) = self.chosen.step.take() {
                    self.edit("done.delete", |p| p.retopo.steps.retain(|s| s.id != id));
                }
            }
            Workspace::Paint => {
                if let Some(id) = self.chosen.layer {
                    self.delete_layer(id);
                }
            }
            _ => {}
        }
    }

    pub fn delete_layer(&mut self, id: u64) {
        let Some(p) = self.project() else { return };
        let Some(i) = p.layers.iter().position(|l| l.id == id) else { return };
        self.edit("done.delete", |p| p.layers.retain(|l| l.id != id));
        let next = if i > 0 { p.layers.get(i - 1) } else { p.layers.get(1) };
        self.chosen.layer = next.map(|l| l.id);
        self.chosen.open = [None; 3];
    }
}
