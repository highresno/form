//! Steps and parts, and the values of the step or part that is chosen.

use super::scroll;
use crate::app::App;
use crate::view::FINER;
use app_labels::{label, of};
use app_project::Project;
use app_retopo::steps::Step;
use app_ui_kit::tokens::{self, Type};
use app_ui_kit::{Row, Spec, button, heading, icon_button_at, line, list_row, note_line, text, toggle, value};
use egui::{Align2, Rect, Ui, pos2, vec2};
use std::sync::Arc;

/// Places for small buttons at the end of a row, from the right.
pub fn ends<const N: usize>(row: Rect) -> [Rect; N] {
    std::array::from_fn(|i| {
        let mid = pos2(row.max.x - 14.0 - i as f32 * 24.0, row.center().y);
        Rect::from_center_size(mid, vec2(22.0, 22.0))
    })
}

/// A button under the values.
fn in_line(ui: &mut Ui, icon: &str, code: &str) -> bool {
    ui.add_space(12.0);
    let r = ui.horizontal(|ui| {
        ui.add_space(tokens::SPACE_2);
        button(ui, Some(icon), label(code), true)
    });
    r.inner.clicked()
}

fn head_of(project: &Project) -> &'static str {
    match (project.retopo.is_by_hand(), project.retopo.keep) {
        (true, _) => "retopo.hand",
        (_, true) => "retopo.own",
        _ => "retopo.automatic",
    }
}

/// The mesh that is used.
enum Which {
    Automatic,
    File,
    Hand,
    /// None yet: he draws them himself.
    New,
}

impl App {
    pub fn retopo_list(&mut self, ui: &mut Ui, project: &Project) {
        scroll(ui, "retopo list", |ui| {
            self.card(ui, project);
            self.form_list(ui, project);
            self.step_list(ui, project);
            self.part_list(ui, project);
            ui.add_space(16.0);
        });
    }

    pub fn retopo_values(&mut self, ui: &mut Ui, project: &Project) {
        if let Some(form) = self.chosen.form.and_then(|id| project.forms.iter().find(|f| f.id == id)) {
            self.form_values(ui, form);
            return;
        }
        scroll(ui, "retopo side", |ui| {
            if let Some(step) = self.chosen.step.filter(|id| project.retopo.now().any(|s| s.id == *id)) {
                self.step_values(ui, project, step);
            } else if let Some(part) = self.chosen.part {
                self.part_values(ui, project, part);
            } else {
                self.whole_values(ui, project);
            }
        });
    }

    /// The way back from a step or a part to all of it.
    fn card(&mut self, ui: &mut Ui, project: &Project) {
        if self.has_only_forms() {
            return;
        }
        let is_on = self.chosen.step.is_none() && self.chosen.part.is_none() && self.chosen.form.is_none();
        let head = head_of(project);
        let row = Row { icon: Some("grid"), words: label(head), on: is_on, tall: 40.0, ..Row::default() };
        let r = list_row(ui, "automatic", &row);
        if r.clicked() {
            self.choose_shape(None, None, None);
        }
        if !project.retopo.is_automatic() {
            return;
        }
        let words = project.retopo.settings.quads.to_string();
        let at = r.rect.right_center() - vec2(tokens::SPACE_2, 0.0);
        text(ui.painter(), at, Align2::RIGHT_CENTER, &words, Type::NumberThin, tokens::TEXT_MUTED, 60.0);
    }

    fn step_list(&mut self, ui: &mut Ui, project: &Project) {
        if project.retopo.now().next().is_none() {
            return;
        }
        line(ui, label("retopo.steps"));
        let idle = self.doc.as_ref().and_then(|d| d.shaped.as_ref()).map(|s| s.idle.clone()).unwrap_or_default();
        for item in project.retopo.now() {
            let words = of("step", item.step.code());
            let icon = match &*item.step {
                Step::Guide { .. } => "guide",
                Step::Density { .. } => "density",
                Step::Move { .. } => "move",
                Step::Relax { .. } => "relax",
                Step::AddLoop { .. } => "addloop",
                Step::RemoveLoop { .. } => "removeloop",
            };
            let is_idle = item.on && idle.contains(&item.id);
            let row = Row {
                icon: Some(icon),
                words: &words,
                on: self.chosen.step == Some(item.id),
                faded: !item.on,
                warn: is_idle,
                after: 48.0,
                ..Row::default()
            };
            let r = list_row(ui, item.id, &row);
            let r = if is_idle { app_ui_kit::tip(r, label("step.idle")) } else { r };
            if r.clicked() {
                self.choose_shape(Some(item.id), None, None);
            }
            let [bin, eye] = ends(r.rect);
            let (icon, tip) = if item.on { ("eye", "action.hide") } else { ("eyeoff", "action.show") };
            if icon_button_at(ui, eye, icon, label(tip), false, true).clicked() {
                self.edit("done.step", |p| {
                    p.retopo.steps.iter_mut().filter(|s| s.id == item.id).for_each(|s| s.on = !s.on);
                });
            }
            if icon_button_at(ui, bin, "bin", label("action.delete"), false, true).clicked() {
                self.edit("done.delete", |p| p.retopo.steps.retain(|s| s.id != item.id));
            }
        }
    }

    fn part_list(&mut self, ui: &mut Ui, project: &Project) {
        let Some(d) = &self.doc else { return };
        let loaded = d.loaded.clone();
        // The letters of a text are not parts to him: he finds them under the text.
        if loaded.pieces.is_empty() {
            return;
        }
        let head = line(ui, label("retopo.parts"));
        let (counts, failed) = self
            .doc
            .as_ref()
            .and_then(|d| d.shaped.as_ref())
            .map_or((vec![], vec![]), |s| (s.quads.clone(), s.failed.clone()));
        let any = !project.retopo.locked.is_empty();
        let [all] = ends(head);
        let (icon, tip) = if any { ("unlock", "action.unlock_all") } else { ("lock", "action.lock") };
        if any && icon_button_at(ui, all, icon, label(tip), false, true).clicked() {
            self.edit("done.lock", |p| p.retopo.locked.clear());
        }
        // A model from a scan can have thousands.
        for (i, part) in loaded.model.source.parts.iter().enumerate().take(loaded.part_count.min(400)) {
            let id = i as u32;
            let is_locked = project.retopo.locked.contains_key(&id);
            let is_failed = failed.contains(&id);
            let name = of("part", &part.name);
            let row = Row {
                words: &name,
                count: counts.get(i).map(ToString::to_string),
                on: self.chosen.part == Some(id),
                warn: is_failed,
                after: 26.0,
                ..Row::default()
            };
            let r = list_row(ui, ("part", id), &row);
            let r = if is_failed { app_ui_kit::tip(r, label("retopo.failed")) } else { r };
            if r.clicked() {
                self.choose_shape(None, Some(id), None);
            }
            let [lock] = ends(r.rect);
            let (icon, tip) = if is_locked { ("lock", "action.unlock") } else { ("unlock", "action.lock") };
            if (is_locked || r.contains_pointer())
                && icon_button_at(ui, lock, icon, label(tip), is_locked, project.retopo.is_automatic()).clicked()
            {
                self.lock(id, !is_locked);
            }
        }
    }

    /// A part that is locked keeps its quads whatever else is changed.
    fn lock(&mut self, part: u32, on: bool) {
        let Some(shaped) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) else { return };
        let mesh = &shaped.surface.mesh;
        let mut own = app_mesh::QuadMesh { points: mesh.points.clone(), ..Default::default() };
        for (face, _) in mesh.faces.iter().zip(&mesh.part).filter(|(_, p)| **p == part) {
            own.faces.push(*face);
            own.part.push(part);
        }
        own.compact();
        self.edit("done.lock", |p| {
            if on {
                p.retopo.locked.insert(part, Arc::new(own));
            } else {
                p.retopo.locked.remove(&part);
            }
        });
    }

    fn whole_values(&mut self, ui: &mut Ui, project: &Project) {
        if self.has_only_forms() {
            heading(ui, label("form.all"));
            self.numbers(ui);
            return;
        }
        if !project.retopo.is_automatic() {
            heading(ui, label(head_of(project)));
            self.numbers(ui);
            ui.add_space(10.0);
            heading(ui, label("retopo.automatic"));
            self.quad_count(ui, project);
            if in_line(ui, "grid", "action.make_quads") {
                self.use_mesh(Which::Automatic);
            }
            self.other_meshes(ui, project);
            return;
        }
        heading(ui, label("retopo.automatic"));
        let (s, start) = (&project.retopo.settings, app_project::Retopo::default().settings);
        self.quad_count(ui, project);
        let mut sharp = s.sharp;
        let did = value(ui, label("retopo.sharp"), &mut sharp, Spec::whole(5.0, 90.0, start.sharp).unit("\u{b0}"));
        self.apply(did, "retopo.sharp", |p| p.retopo.settings.sharp = sharp);
        let mut around = s.around;
        let did = value(ui, label("retopo.around"), &mut around, Spec::whole(0.0, 48.0, start.around));
        self.apply(did, "retopo.around", |p| p.retopo.settings.around = around);
        let mut detail = s.detail;
        let did = value(ui, label("retopo.detail"), &mut detail, Spec::part(start.detail));
        self.apply(did, "retopo.detail", |p| p.retopo.settings.detail = detail);
        self.numbers(ui);
        self.other_meshes(ui, project);
    }

    /// The meshes he can go back to.
    fn other_meshes(&mut self, ui: &mut Ui, project: &Project) {
        let retopo = &project.retopo;
        if retopo.hand.is_some() && !retopo.by_hand && in_line(ui, "grid", "action.use_hand") {
            self.use_mesh(Which::Hand);
        }
        let is_new = retopo.is_by_hand() && retopo.hand.as_ref().is_some_and(|h| h.0.mesh.faces.is_empty());
        if !is_new && in_line(ui, "pen", "action.draw_quads") {
            self.use_mesh(Which::New);
        }
        if !retopo.is_from_file() && in_line(ui, "cube", "action.use_own") {
            self.use_mesh(Which::File);
        }
    }

    fn quad_count(&mut self, ui: &mut Ui, project: &Project) {
        let start = app_project::Retopo::default().settings.quads as f32;
        let mut quads = project.retopo.settings.quads as f32;
        let did = value(ui, label("retopo.quads"), &mut quads, Spec::whole(100.0, 50_000.0, start).curved());
        self.apply(did, "retopo.quads", |p| p.retopo.settings.quads = quads as u32);
    }

    /// The mesh the model came with, or new quads over it. What he has done to one of them is there when he comes back.
    fn use_mesh(&mut self, which: Which) {
        let (name, keep, by_hand) = match which {
            Which::Automatic => ("action.make_quads", Some(false), false),
            Which::File => ("action.use_own", Some(true), false),
            Which::Hand => ("action.use_hand", None, true),
            Which::New => ("action.draw_quads", Some(false), true),
        };
        self.edit(name, |p| {
            p.retopo.keep = keep.unwrap_or(p.retopo.keep);
            p.retopo.by_hand = by_hand;
            if matches!(which, Which::New) {
                p.retopo.hand = Some(app_project::Hand::new(Default::default()));
                p.retopo.snap = None;
            }
        });
        self.picked.clear();
        self.choose_shape(None, None, None);
        if matches!(which, Which::New) {
            self.tool[self.workspace as usize] = crate::tools::Tool::Pen;
        }
    }

    /// No model was opened: what is or will be here is text and shapes, which have quads of their own.
    fn has_only_forms(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.loaded.pieces.is_empty())
    }

    fn numbers(&self, ui: &mut Ui) {
        let Some(d) = &self.doc else { return };
        ui.add_space(10.0);
        note_line(
            ui,
            label("show.source"),
            &format!("{} {}", d.loaded.model.source.triangles.len(), label("retopo.triangles")),
        );
        let Some(s) = &d.shaped else { return };
        let mesh = &s.surface.mesh;
        note_line(ui, label("show.quads"), &format!("{} {}", mesh.quad_count(), label("retopo.count")));
        if s.tris > 0 {
            note_line(ui, "", &format!("{} {}", s.tris, label("retopo.tris")));
        }
    }

    fn part_values(&mut self, ui: &mut Ui, project: &Project, part: u32) {
        let Some(d) = &self.doc else { return };
        let Some(own) = d.loaded.model.source.parts.get(part as usize) else { return };
        let name = of("part", &own.name);
        let triangles = own.count;
        let head = heading(ui, &name);
        let is_locked = project.retopo.locked.contains_key(&part);
        let [lock, frame] = ends(head);
        let (icon, tip) = if is_locked { ("lock", "action.unlock") } else { ("unlock", "action.lock") };
        if icon_button_at(ui, lock, icon, label(tip), is_locked, project.retopo.is_automatic()).clicked() {
            self.lock(part, !is_locked);
        }
        if icon_button_at(ui, frame, "frame", label("action.frame"), false, true).clicked() {
            self.frame(false);
        }
        if !is_locked && project.retopo.is_automatic() {
            let mut finer = project.retopo.finer.get(&part).copied().unwrap_or(1.0);
            let did = value(ui, label("retopo.finer"), &mut finer, FINER.reset(1.0));
            self.apply(did, "retopo.finer", |p| {
                p.retopo.finer.insert(part, finer);
            });
        }
        ui.add_space(10.0);
        note_line(ui, label("show.source"), &format!("{triangles} {}", label("retopo.triangles")));
        if let Some(n) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()).and_then(|s| s.quads.get(part as usize)) {
            note_line(ui, label("show.quads"), &format!("{n} {}", label("retopo.count")));
        }
    }

    fn step_values(&mut self, ui: &mut Ui, project: &Project, id: u64) {
        let Some(item) = project.retopo.steps.iter().find(|s| s.id == id) else { return };
        let head = heading(ui, &of("step", item.step.code()));
        let [bin] = ends(head);
        if icon_button_at(ui, bin, "bin", label("action.delete"), false, true).clicked() {
            self.delete_chosen();
            return;
        }
        let size = self.doc.as_ref().map_or(1.0, |d| d.loaded.model.size);
        let mut step = (*item.step).clone();
        let share = |r: &f32| r / size;
        let reach = Spec::new(0.0, 0.5, 0.08).percent().curved();
        let mut did = app_ui_kit::Did::Nothing;
        let mut take = |d: app_ui_kit::Did| {
            if d != app_ui_kit::Did::Nothing {
                did = d;
            }
        };
        match &mut step {
            Step::Guide { firm, .. } => {
                if toggle(ui, label("step.firm"), *firm) {
                    *firm = !*firm;
                    take(app_ui_kit::Did::Done);
                }
            }
            Step::Density { radius, finer, .. } => {
                let mut r = share(radius);
                take(value(ui, label("step.radius"), &mut r, reach));
                *radius = r * size;
                take(value(ui, label("step.finer"), finer, FINER));
            }
            Step::Move { radius, .. } => {
                let mut r = share(radius);
                take(value(ui, label("step.radius"), &mut r, reach.reset(0.0)));
                *radius = r * size;
            }
            Step::Relax { radius, amount, .. } => {
                let mut r = share(radius);
                take(value(ui, label("step.radius"), &mut r, reach));
                *radius = r * size;
                take(value(ui, label("step.amount"), amount, Spec::part(0.6)));
            }
            Step::AddLoop { place, .. } => take(value(ui, label("step.place"), place, Spec::part(0.5))),
            Step::RemoveLoop { .. } => {}
        }
        self.apply(did, "done.step", |p| {
            if let Some(s) = p.retopo.steps.iter_mut().find(|s| s.id == id) {
                s.step = Arc::new(step);
            }
        });
    }
}
