//! What the keys do. The place on the keyboard is that of Blender where Blender has one.

use crate::app::{App, Workspace};
use crate::tools::{Part, Tool};
use crate::work::Want;
use egui::{Key, Modifiers, Ui};

/// For the list of keys: what it does, and what to press.
pub const LIST: &[(&str, &str)] = &[
    ("keys.turn", "Middle"),
    ("keys.pan", "Shift + middle"),
    ("keys.zoom", "Wheel, Ctrl + middle"),
    ("keys.views", "1, 3, 7"),
    ("keys.ortho", "5"),
    ("keys.focus", "F, Num ."),
    ("keys.kinds", "1, 2, 3"),
    ("keys.views_retopo", "Num 1, 3, 7, 5"),
    ("keys.grab", "G, R, S"),
    ("keys.extrude", "E"),
    ("keys.merge", "M"),
    ("keys.fill_between", "F"),
    ("keys.loop", "Alt + click"),
    ("keys.choose_more", "Shift + click"),
    ("tool.pen", "P"),
    ("tool.knife", "K"),
    ("tool.strip", "Q"),
    ("tool.around", "C"),
    ("tool.shape", "O"),
    ("keys.even", "Shift"),
    ("tool.fill", "Shift + F"),
    ("action.accept", "Enter"),
    ("tool.tweak", "Shift + W"),
    ("action.frame_all", "F F, or Home"),
    ("keys.wire", "Shift + Z"),
    ("keys.clean", "N"),
    ("menu.maximize", "Tab"),
    ("keys.workspaces", "Alt + 1 2 3 4"),
    ("keys.brush_size", "Alt + right-drag"),
    ("keys.brush_hard", "Shift + right-drag"),
    ("keys.brush_flow", "Ctrl + right-drag"),
    ("keys.straight", "Shift + click"),
    ("keys.erase", "Ctrl"),
    ("keys.decal", "G, R, S"),
    ("keys.reset_place", "Alt + G R S"),
    ("keys.mute", "M"),
    ("action.duplicate", "Shift + D"),
    ("action.rename", "F2"),
    ("action.delete", "Delete, X"),
    ("keys.swap", "X"),
    ("keys.black_white", "D"),
    ("keys.overlay", "\\"),
    ("keys.alone", "Alt + click"),
    ("keys.mask_off", "Shift + click"),
    ("keys.pick_more", "Shift, Alt"),
    ("keys.pick_part", "Double-click"),
    ("keys.pick_none", "Ctrl + D"),
    ("keys.pick_all", "Ctrl + A"),
    ("keys.pick_turn", "Ctrl + Shift + I"),
    ("keys.pick_mask", "Ctrl + click"),
    ("keys.whole", "Shift + drag"),
    ("keys.fill", "Alt, Ctrl + Backspace"),
    ("keys.mask_copy", "Alt + drag"),
    ("keys.mask_link", "Ctrl + drag"),
    ("keys.group", "Ctrl + G"),
    ("keys.ungroup", "Ctrl + Shift + G"),
    ("keys.clip", "Ctrl + Alt + G"),
    ("keys.cancel", "Esc, right-click"),
    ("keys.value", "Backspace"),
    ("action.undo", "Ctrl + Z"),
    ("action.redo", "Ctrl + Shift + Z"),
    ("action.new", "Ctrl + N"),
    ("action.open_project", "Ctrl + O"),
    ("action.open_model", "Ctrl + I"),
    ("action.save", "Ctrl + S"),
    ("action.export", "Ctrl + E"),
];

/// The same key again this soon means the next thing.
const TWICE: f64 = 0.4;
const ALT: Modifiers = Modifiers::ALT;
const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = Modifiers::SHIFT;
const BOTH: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

impl App {
    pub fn keys(&mut self, ui: &Ui) {
        if ui.ctx().text_edit_focused() || self.chosen.renaming.is_some() {
            return;
        }
        // Tab goes from button to button and would keep the keys from here.
        if let Some(id) = ui.ctx().memory(|m| m.focused()) {
            ui.ctx().memory_mut(|m| m.surrender_focus(id));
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
        if hit(CTRL, Key::N) {
            self.new_file();
        }
        if hit(CTRL, Key::O) {
            self.ask_open(Want::Project);
        }
        if self.doc.is_some() && self.hold.is_none() {
            self.pick_keys(ui);
        }
        if hit(CTRL, Key::I) {
            self.ask_open(Want::Model);
        }
        if self.doc.is_none() {
            return;
        }
        if hit(CTRL, Key::E) {
            self.pick(Want::ExportTo);
        }
        for (key, workspace) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4].into_iter().zip(Workspace::ALL) {
            if hit(ALT, key) {
                self.go_to(workspace);
            }
        }
        if !self.hold.is_none() {
            return;
        }
        self.place_keys(ui);
        self.decal_keys(ui);
        self.island_keys(ui);
        self.layer_keys(ui);
        for (tool, m, key) in Tool::keys(self.workspace) {
            if hit(*m, *key) && self.can_use(*tool) {
                self.tool[self.workspace as usize] = *tool;
            }
        }
        if !self.pen.dots.is_empty() && hit(NONE, Key::Escape) {
            self.pen.dots.clear();
        }
        if !self.waiting.is_empty() && hit(NONE, Key::Escape) {
            self.waiting.clear();
        }
        self.fill_keys(ui);
        self.mesh_keys(ui);
        self.view_keys(ui);
        self.mask_keys(ui);
        if hit(NONE, Key::Delete) || hit(NONE, Key::X) {
            self.delete_chosen();
        }
        for (key, up) in [(Key::OpenBracket, false), (Key::CloseBracket, true)] {
            if hit(SHIFT, key) && self.workspace == Workspace::Paint {
                let quarter = (self.settings.brush[1] * 4.0).round();
                self.set_part(Part::Hardness, (quarter + if up { 1.0 } else { -1.0 }) / 4.0);
            }
            if hit(NONE, key) {
                self.set_part(Part::Size, self.part_now(Part::Size) * if up { 1.15 } else { 1.0 / 1.15 });
            }
        }
    }

    /// What the chosen layer or step has keys for.
    fn layer_keys(&mut self, ui: &Ui) {
        let hit = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        if self.workspace != Workspace::Retopo && hit(NONE, Key::M) {
            match (self.workspace, self.chosen.layer) {
                (Workspace::Paint, Some(id)) => {
                    self.edit("done.layer", |p| p.layer_mut(id).into_iter().for_each(|l| l.on = !l.on));
                }
                _ => {}
            }
        }
        if self.workspace == Workspace::Retopo
            && let Some(id) = self.chosen.form
            && hit(SHIFT, Key::D)
        {
            self.duplicate_form(id);
        }
        if self.workspace != Workspace::Paint {
            return;
        }
        let Some(layer) = self.project().and_then(|p| p.layer(self.chosen.layer?).cloned()) else { return };
        self.group_keys(ui);
        if hit(NONE, Key::F2) {
            self.chosen.renaming = Some((layer.id, crate::panels::name_of(&layer)));
        }
        if hit(SHIFT, Key::D) {
            self.duplicate_chosen();
            self.grab_decal(ui, crate::decals::Grab::Move);
        }
    }

    /// Back to where it was, as it was turned, or as large as it was.
    fn place_keys(&mut self, ui: &Ui) {
        for (key, what) in [(Key::G, 0), (Key::R, 1), (Key::S, 2)] {
            if !ui.input_mut(|i| i.consume_key(ALT, key)) {
                continue;
            }
            match (self.workspace, what) {
                (Workspace::Uv, _) => self.change_island(|o| match what {
                    0 => o.by = glam::Vec2::ZERO,
                    1 => o.turn = 0.0,
                    _ => o.scale = 1.0,
                }),
                (Workspace::Paint, 1) => {
                    if let Some((id, _)) = self.chosen_decal() {
                        self.edit("done.decal", |p| {
                            let decal = p.layer_of_mut(id).and_then(|l| l.place_mut(id));
                            decal.into_iter().for_each(|d| d.turn = 0.0);
                        });
                    }
                }
                _ => {}
            }
        }
    }

    fn view_keys(&mut self, ui: &Ui) {
        let hit = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        // In Retopo the row over the letters is for points, edges and faces.
        let pad = std::mem::take(&mut self.pad);
        let is_retopo = self.workspace == Workspace::Retopo;
        let number = |m: Modifiers, k: Key| {
            if is_retopo { pad.iter().any(|(key, held)| *key == k && held.command == m.command) } else { hit(m, k) }
        };
        let now = self.camera.end();
        for (key, around, up) in [(Key::Num1, 0.0, 0.0), (Key::Num3, 90.0, 0.0), (Key::Num7, 0.0, 90.0)] {
            if number(CTRL, key) {
                self.camera.look_from(around + if up == 0.0 { 180.0 } else { 0.0 }, -up);
            }
            if number(NONE, key) {
                self.camera.look_from(around, up);
            }
        }
        for (key, around, up) in
            [(Key::Num4, -15.0, 0.0), (Key::Num6, 15.0, 0.0), (Key::Num8, 0.0, 15.0), (Key::Num2, 0.0, -15.0)]
        {
            if number(NONE, key) {
                let up = (now.up + up).clamp(-90.0, 90.0);
                self.camera.go(crate::camera::Camera { around: now.around + around, up, ..now });
            }
        }
        if number(NONE, Key::Num9) {
            self.camera.go(crate::camera::Camera { around: now.around + 180.0, up: -now.up, ..now });
        }
        if number(NONE, Key::Num5) {
            self.camera.toggle_ortho();
        }
        if hit(NONE, Key::Home) {
            self.frame(true);
        }
        if number(NONE, Key::Period) || hit(NONE, Key::Period) || hit(NONE, Key::F) {
            let now = ui.input(|i| i.time);
            let again = now - self.last_focus < TWICE;
            self.last_focus = now;
            self.frame(again);
        }
        if hit(SHIFT, Key::Z) {
            self.wire = !self.wire;
        }
        if hit(NONE, Key::Tab) {
            self.docking.maximize_hot();
        }
        if hit(NONE, Key::N) {
            self.clean = !self.clean;
        }
        for (key, by) in [(Key::Plus, 1.0), (Key::Minus, -1.0)] {
            if hit(NONE, key) {
                match &mut self.flat {
                    Some((_, wide)) if self.over_flat => *wide = (*wide * 1.2f32.powf(by)).clamp(40.0, 60_000.0),
                    _ => match (self.space_eye, ui.input(|i| i.pointer.latest_pos())) {
                        (Some(eye), Some(at)) if eye.rect.contains(at) => self.zoom_to(&eye, at, by),
                        _ => self.camera.zoom(by, None, self.size()),
                    },
                }
            }
        }
    }

    pub fn delete_chosen(&mut self) {
        match self.workspace {
            Workspace::Retopo => {
                if let Some(id) = self.chosen.form {
                    self.delete_form(id);
                } else if let Some(id) = self.chosen.step.take() {
                    self.edit("done.delete", |p| p.retopo.steps.retain(|s| s.id != id));
                } else if !self.picked.is_empty() {
                    self.delete_picked();
                }
            }
            Workspace::Paint => self.delete_in_paint(),
            _ => {}
        }
    }
}
