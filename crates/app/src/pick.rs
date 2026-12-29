//! Choosing a part of the surface, and what can be done with it: hold the brush inside, fill it, make a mask of it.

use crate::app::{App, Workspace};
use crate::camera::Eye;
use crate::tools::{Hold, Tool, hit};
use app_labels::label;
use app_project::{Area, Cover, How, Layer, LayerKind, Mask, Piece, Spot, Stroke};
use app_ui_kit::{Did, Spec, icon_button, segmented, tokens, value_small};
use egui::{Key, Modifiers, Pos2, Ui};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What a press takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PickBy {
    #[default]
    Surface,
    Island,
    Face,
    Lasso,
}

/// A second press this soon and this near is one on the whole part.
const TWICE: f64 = 0.35;
const NEAR: f32 = 6.0;

/// The mask that shows only within an area.
pub fn only_within(within: Option<u64>) -> Cover {
    Cover { black: true, strokes: vec![Arc::new(Stroke::fill([1.0; 3], within))], ..Cover::default() }
}

/// Nothing yet: a new choice. Else the keys say how it changes what is chosen.
fn how(held: Modifiers) -> Option<How> {
    match (held.shift, held.alt) {
        (_, true) => Some(How::Take),
        (true, _) => Some(How::Add),
        _ => None,
    }
}

impl App {
    pub fn has_selection(&self) -> bool {
        self.project().is_some_and(|p| p.selected().is_some())
    }

    fn pick_piece(&mut self, how: Option<How>, piece: Piece) {
        self.edit("pick.pick", |p| match how {
            Some(how) => p.select_more(how, piece),
            None => p.select(Some(Area::of(piece))),
        });
    }

    pub fn press_pick(&mut self, ui: &Ui, eye: Option<&Eye>, at: Pos2) {
        let (now, held) = ui.input(|i| (i.time, i.modifiers));
        if self.settings.pick_by == PickBy::Lasso {
            if eye.is_some() {
                self.hold = Hold::Lasso(vec![at]);
            } else {
                self.say("lasso", label("note.lasso_flat").to_owned());
            }
            return;
        }
        let is_twice = self.last_pick.is_some_and(|(t, p)| now - t < TWICE && p.distance(at) < NEAR);
        self.last_pick = (!is_twice).then_some((now, at));
        let piece = self.hover.at.and_then(|(place, normal)| self.piece_at(place, normal, is_twice));
        // The two presses are one choice.
        if is_twice && let Some(d) = &mut self.doc {
            d.store.undo();
        }
        match piece {
            Some(piece) => self.pick_piece(how(held), piece),
            None if how(held).is_none() => self.pick_nothing(),
            None => {}
        }
    }

    /// What lies at a place, as large as he has asked for.
    fn piece_at(&self, place: Vec3, normal: Vec3, whole: bool) -> Option<Piece> {
        let d = self.doc.as_ref()?;
        let source = &d.loaded.model.source;
        if whole || self.settings.pick_by == PickBy::Surface {
            // The model as it came lies a little beside the quads.
            let far = self.size() * 0.03;
            let ray = (place + normal * far, -normal);
            let corners = |t| source.corners(t as usize);
            let near = d.loaded.tree.nearest(place)?;
            let triangle = hit(&d.loaded.tree, corners, ray)
                .filter(|(p, ..)| p.distance(place) < near.distance * 2.0 + self.size() * 0.001)
                .map_or(near.triangle, |(.., t)| t);
            if whole {
                let part = source.parts.get(source.part_of(triangle))?;
                return Some(Piece::Surface(vec![[part.first, part.count]]));
            }
            return Some(Piece::Surface(d.loaded.sides.surface(source, triangle, self.settings.pick_sharp)));
        }
        let shaped = d.shaped.as_ref()?;
        let face = shaped.face(shaped.surface.tree.nearest(place)?.triangle);
        let island = |f: u32| shaped.surface.unwrap.island_of.get(f as usize);
        let is_in = |f: u32| if self.settings.pick_by == PickBy::Face { f == face } else { island(f) == island(face) };
        let all = shaped.surface.corners.as_chunks::<3>().0.iter().zip(shaped.surface.from.iter());
        Some(Piece::Faces(all.filter(|(_, f)| is_in(**f)).map(|(c, _)| c.map(|c| c.point)).collect()))
    }

    pub fn end_lasso(&mut self, held: Modifiers, line: &[Pos2]) {
        let Some(eye) = self.space_eye else { return };
        let rect = egui::Rect::from_points(line);
        if line.len() < 3 || rect.width().max(rect.height()) < NEAR {
            if how(held).is_none() {
                self.pick_nothing();
            }
            return;
        }
        let half = eye.rect.size() / 2.0;
        let line = line.iter().map(|p| *p - eye.rect.center()).map(|p| Vec2::new(p.x / half.x, -p.y / half.y));
        let from = if eye.camera.ortho { eye.camera.back().extend(0.0) } else { eye.camera.eye().extend(1.0) };
        self.pick_piece(how(held), Piece::Lasso { clip: eye.clip, eye: from, line: line.collect() });
    }

    /// Where a mask is white becomes what is chosen.
    pub fn pick_mask(&mut self, layer: &Layer, spot: Spot, held: Modifiers) {
        let mask = match spot {
            Spot::Mask(id) => layer.mask(id).cloned(),
            _ => layer.cover(spot).map(|c| Mask { cover: c.clone(), ..Mask::painted() }),
        };
        if let Some(mut mask) = mask {
            mask.cover.link = 0;
            self.pick_piece(how(held), Piece::Mask(Box::new(mask)));
        }
    }

    fn pick_nothing(&mut self) {
        if self.has_selection() {
            self.edit("pick.none", |p| p.select(None));
        }
    }

    fn turn_pick(&mut self) {
        self.edit("pick.invert", |p| {
            let mut area = p.selected().map(|a| (**a).clone()).unwrap_or_default();
            area.steps.push(None);
            p.select(Some(area));
        });
    }

    /// What he has chosen becomes the mask of the layer.
    pub fn mask_from_pick(&mut self) {
        let Some(id) = self.chosen.layer.filter(|_| self.has_selection()) else { return };
        self.edit("pick.to_mask", |p| {
            let within = p.selection;
            p.layer_mut(id).into_iter().for_each(|l| l.master = only_within(within));
            p.select(None);
        });
        self.choose_layer(Some(id));
        self.choose_mask(Some(Spot::Master(id)));
    }

    /// New layers only show on what he has chosen, as in Imagine.
    pub fn hold_within(p: &mut app_project::Project, ids: &[u64]) {
        let Some(within) = p.selection else { return };
        let fits = |l: &Layer| matches!(l.kind, LayerKind::Fill | LayerKind::Adjust) && l.decal.is_none();
        let ids: Vec<u64> = ids.iter().copied().filter(|id| p.layer(*id).is_some_and(fits)).collect();
        if ids.is_empty() {
            return;
        }
        let link = if ids.len() > 1 { p.new_id() } else { 0 };
        for id in ids {
            let cover = Cover { link, ..only_within(Some(within)) };
            p.layer_mut(id).into_iter().for_each(|l| l.master = cover.clone());
        }
        p.select(None);
    }

    /// A mask in one grey, or only what he has chosen of it.
    pub fn fill_mask(&mut self, spot: Spot, black: bool) {
        let name = if black { "cover.black" } else { "cover.white" };
        self.edit(name, |p| {
            let within = p.selection.filter(|_| p.selected().is_some());
            let is_turned = p.layer_of(spot).is_some_and(|l| l.is_inverted(spot));
            let Some(cover) = p.cover_mut(spot) else { return };
            if within.is_some() {
                let grey = f32::from(u8::from(black == is_turned));
                cover.strokes.push(Arc::new(Stroke::fill([grey; 3], within)));
            } else {
                cover.fill(black);
            }
        });
    }

    /// With the first colour or the one behind it, on what the brush is for.
    fn fill(&mut self, back: bool) {
        let Some(layer) = self.project().and_then(|p| p.layer(self.chosen.layer?).cloned()) else { return };
        let spot = self.spot_to_paint(&layer);
        let color = [self.settings.color, self.settings.back][usize::from(back)];
        let grey = self.ink[usize::from(back)];
        self.apply(Did::Done, "pick.fill", |p| {
            let within = p.selection.filter(|_| p.selected().is_some());
            let is_turned = p.layer_of(spot).is_some_and(|l| l.is_inverted(spot));
            let grey = if is_turned { 1.0 - grey } else { grey };
            let color = if spot.is_mask() { [grey; 3] } else { color };
            // Without a choice all that was painted there would only lie under it.
            if within.is_none()
                && let Some(all) = p.strokes_mut(spot)
            {
                all.clear();
            }
            p.strokes_mut(spot).into_iter().for_each(|all| all.push(Arc::new(Stroke::fill(color, within))));
        });
    }

    pub fn pick_keys(&mut self, ui: &Ui) {
        if self.workspace != Workspace::Paint {
            return;
        }
        let hit = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::I) {
            self.turn_pick();
        }
        if hit(Modifiers::COMMAND, Key::D) {
            self.pick_nothing();
        }
        if hit(Modifiers::COMMAND, Key::A) {
            self.pick_piece(None, Piece::All);
        }
        if hit(Modifiers::ALT, Key::Backspace) {
            self.fill(false);
        }
        if hit(Modifiers::COMMAND, Key::Backspace) {
            self.fill(true);
        }
        for (key, by) in [(Key::W, None), (Key::L, Some(PickBy::Lasso))] {
            if hit(Modifiers::NONE, key) {
                self.tool[Workspace::Paint as usize] = Tool::Pick;
                // Back from the lasso to what a press takes.
                let old = if self.settings.pick_by == PickBy::Lasso { PickBy::Surface } else { self.settings.pick_by };
                self.settings.pick_by = by.unwrap_or(old);
            }
        }
    }

    pub fn pick_bar(&mut self, ui: &mut Ui) {
        let all = [
            (PickBy::Surface, label("pick.surface")),
            (PickBy::Island, label("pick.island")),
            (PickBy::Face, label("pick.face")),
            (PickBy::Lasso, label("pick.lasso")),
        ];
        if let Some(by) = segmented(ui, &all, self.settings.pick_by) {
            self.settings.pick_by = by;
        }
        if self.settings.pick_by == PickBy::Surface {
            let spec = Spec::whole(1.0, 180.0, 30.0).unit("\u{b0}");
            value_small(ui, label("pick.sharp"), &mut self.settings.pick_sharp, spec);
        }
        ui.add_space(tokens::SPACE_1);
        let is_there = self.has_selection();
        if icon_button(ui, "mask", label("pick.to_mask"), false, is_there && self.chosen.layer.is_some()).clicked() {
            self.mask_from_pick();
        }
        if icon_button(ui, "invert", &crate::view::tip("pick.invert", "Ctrl+Shift+I"), false, true).clicked() {
            self.turn_pick();
        }
        if icon_button(ui, "close", &crate::view::tip("pick.none", "Ctrl+D"), false, is_there).clicked() {
            self.pick_nothing();
        }
    }
}
