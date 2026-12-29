//! Decals and signs: put on the model, then moved, turned and scaled where they lie.

use crate::app::{App, Split, Workspace};
use crate::camera::Eye;
use crate::tools::{Hold, Tool};
use app_project::{Decal, Layer};
use app_ui_kit::tokens;
use egui::{Key, PointerButton, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
use glam::Vec3;

/// What is done to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grab {
    Move,
    Turn,
    Size,
    /// How far something that goes on, goes on.
    Long,
}

/// A decal in his hand, and how it was when he took it.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub layer: u64,
    pub was: Decal,
    pub grab: Grab,
    pub from: Pos2,
    /// Begun with a key: it follows the mouse until he presses.
    pub by_key: bool,
}

const HANDLE: f32 = 9.0;
/// From the edge to the handle that turns it.
const STALK: f32 = 24.0;

/// The handles on the screen.
struct Handles {
    corners: [Pos2; 4],
    ends: Vec<Pos2>,
    turn: [Pos2; 2],
}

impl Handles {
    fn of(eye: &Eye, d: &Decal) -> Option<Self> {
        let at = |x: f32, y: f32| eye.point(d.point(x, y));
        let corners = [at(-1.0, 1.0)?, at(1.0, 1.0)?, at(1.0, -1.0)?, at(-1.0, -1.0)?];
        let mut ends = Vec::new();
        if d.repeats[0] {
            ends.extend([at(-1.0, 0.0)?, at(1.0, 0.0)?]);
        }
        if d.repeats[1] {
            ends.extend([at(0.0, -1.0)?, at(0.0, 1.0)?]);
        }
        let (mid, top) = (at(0.0, 0.0)?, at(0.0, 1.0)?);
        let way = (top - mid).normalized();
        let way = if way.is_finite() && way != egui::Vec2::ZERO { way } else { vec2(0.0, -1.0) };
        Some(Self { corners, ends, turn: [top, top + way * STALK] })
    }

    fn grab(&self, at: Pos2) -> Option<Grab> {
        let near = |p: &Pos2| p.distance(at) < HANDLE + 2.0;
        if near(&self.turn[1]) {
            Some(Grab::Turn)
        } else if self.corners.iter().any(near) {
            Some(Grab::Size)
        } else if self.ends.iter().any(near) {
            Some(Grab::Long)
        } else {
            None
        }
    }
}

impl App {
    /// The decal of the chosen layer.
    pub fn chosen_decal(&self) -> Option<(u64, Decal)> {
        let project = &self.doc.as_ref()?.store.get();
        let layer = project.layer(self.chosen.layer?)?;
        Some((layer.id, layer.decal.clone()?))
    }

    /// Up for something that is put on by hand: straight up on a wall, and as he sees it on what lies flat.
    fn upright(&self, normal: Vec3) -> Vec3 {
        if normal.z.abs() < 0.75 {
            return Vec3::Z;
        }
        let (_, up) = self.camera.now.axes();
        let up = if up.x.abs() + up.y.abs() < 0.1 { -self.camera.now.back() } else { up };
        if up.x.abs() > up.y.abs() { Vec3::X * up.x.signum() } else { Vec3::Y * up.y.signum() }
    }

    /// Which way the surface faces over the whole of what is laid there, so that a rib or a groove does not tilt it.
    fn faces(&self, at: Vec3, normal: Vec3, size: f32) -> Vec3 {
        let Some(shaped) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) else { return normal };
        let side = normal.any_orthonormal_vector();
        let up = normal.cross(side);
        let mut sum = normal * 0.5;
        for i in 0..18 {
            let a = i as f32 * 2.4;
            let far = size * 0.35 * ((i as f32 + 0.5) / 18.0).sqrt();
            let from = at + (side * a.cos() + up * a.sin()) * far + normal * size * 0.25;
            if let Some((p, n, _)) = shaped.hit((from, -normal))
                && n.dot(normal) > 0.5
                && p.distance(from) < size * 0.5
            {
                sum += n;
            }
        }
        sum.normalize_or(normal)
    }

    /// The place on the model that is nearest to `at` on the screen.
    fn nearest_place(&self, eye: &Eye, at: Pos2) -> Option<(Vec3, Vec3)> {
        let step = eye.rect.width().min(eye.rect.height()) / 24.0;
        (0..12).find_map(|ring| {
            let n = (ring * 6).max(1);
            (0..n).find_map(|i| {
                let a = std::f32::consts::TAU * i as f32 / n as f32;
                self.under(eye, at + egui::Vec2::angled(a) * step * ring as f32).map(|p| (p.0, p.1))
            })
        })
    }

    /// Puts one on the model: where he lets go of it, else in the middle of what he sees.
    pub fn put_decal(&mut self, name: &str, decal: Decal, at: Option<Pos2>) {
        let Some(size) = self.doc.as_ref().map(|d| d.loaded.model.size) else { return };
        let eye = self.space_eye.unwrap_or_else(|| {
            let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0));
            Eye::new(self.camera.now, rect, size)
        });
        let Some((place, normal)) = self.nearest_place(&eye, at.unwrap_or(eye.rect.center())) else { return };
        let seen = eye.point_size(place) * eye.rect.height().min(eye.rect.width());
        let size = (seen * 0.24).min(size * 0.5);
        let normal = self.faces(place, normal, size);
        let decal = Decal { at: place, normal, up: self.upright(normal), size, ..decal };
        self.add_layers("done.decal", vec![Layer::decal(name, decal)]);
        self.tool[Workspace::Paint as usize] = Tool::Decal;
        if self.split[Workspace::Paint as usize] == Split::Flat {
            self.split[Workspace::Paint as usize] = Split::Both;
        }
    }

    /// He pressed with the tool: on a handle, on the decal itself, or on another one.
    pub fn press_decal(&mut self, eye: Option<&Eye>, at: Pos2) {
        let Some(eye) = eye else { return };
        if let Some((layer, was)) = self.chosen_decal()
            && let Some(grab) = Handles::of(eye, &was).and_then(|h| h.grab(at))
        {
            self.hold = Hold::Decal(Held { layer, was, grab, from: at, by_key: false });
            return;
        }
        let Some((p, normal, _)) = self.under(eye, at) else { return };
        let Some(project) = self.project() else { return };
        let is_there = |l: &&Layer| l.on && l.decal.as_ref().is_some_and(|d| d.covers(p, normal));
        // The one he has chosen comes before those that lie over it.
        let chosen = self.chosen.layer.and_then(|id| project.layer(id)).filter(is_there);
        if let Some(l) = chosen.or_else(|| project.layers.iter().rev().find(is_there))
            && let Some(was) = l.decal.clone()
        {
            if self.chosen.layer != Some(l.id) {
                (self.chosen.layer, self.chosen.open) = (Some(l.id), [None; 3]);
            }
            self.hold = Hold::Decal(Held { layer: l.id, was, grab: Grab::Move, from: at, by_key: false });
        }
    }

    /// G, S and R, as in Blender: it follows the mouse until he presses.
    pub fn decal_keys(&mut self, ui: &Ui) {
        if self.workspace != Workspace::Paint {
            return;
        }
        for (key, grab) in [(Key::G, Grab::Move), (Key::S, Grab::Size), (Key::R, Grab::Turn)] {
            if self.hold.is_none() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                self.grab_decal(ui, grab);
            }
        }
    }

    /// The chosen one follows the mouse until he presses.
    pub fn grab_decal(&mut self, ui: &Ui, grab: Grab) {
        if let (Some((layer, was)), Some(from)) = (self.chosen_decal(), ui.input(|i| i.pointer.latest_pos())) {
            self.tool[Workspace::Paint as usize] = Tool::Decal;
            self.hold_flat = false;
            self.hold = Hold::Decal(Held { layer, was, grab, from, by_key: true });
        }
    }

    /// Shows it where it is on its way to.
    pub fn pull_decal(&mut self, eye: &Eye, held: &Held, to: Pos2, snap: bool) {
        let Some(mid) = eye.point(held.was.at) else { return };
        let was = &held.was;
        let (a, b) = (held.from - mid, to - mid);
        let next = match held.grab {
            Grab::Move => {
                let Some((at, normal, _)) = self.under(eye, to - a) else { return };
                was.moved(at, self.faces(at, normal, was.size))
            }
            Grab::Turn => {
                // Seen from behind it turns the other way, but it is never seen from behind.
                let by = (b.angle() - a.angle()).to_degrees();
                let turn = was.turn - by;
                let turn = if snap { (turn / 15.0).round() * 15.0 } else { turn };
                Decal { turn: (turn + 180.0).rem_euclid(360.0) - 180.0, ..was.clone() }
            }
            Grab::Size => {
                let times = (b.length() / a.length().max(4.0)).clamp(0.02, 50.0);
                Decal { size: was.size * times, ..was.clone() }
            }
            Grab::Long => {
                let (x, y) = if was.repeats[0] { (1.0, 0.0) } else { (0.0, 1.0) };
                let Some(end) = eye.point(was.point(x, y)) else { return };
                let way = (end - mid).normalized();
                let times = (b.dot(way) / a.dot(way)).abs();
                let long = (was.long * if times.is_finite() { times } else { 1.0 }).clamp(0.1, 100.0);
                Decal { long: if snap { long.round().max(1.0) } else { long }, ..was.clone() }
            }
        };
        let layer = held.layer;
        if let Some(d) = &mut self.doc {
            d.store.drag(|p| p.layer_mut(layer).into_iter().for_each(|l| l.decal = Some(next.clone())));
        }
    }

    pub fn release_decal(&mut self) {
        if let Some(d) = &mut self.doc {
            d.store.end_drag("done.decal");
        }
    }

    /// Follows the mouse when it was begun with a key.
    pub fn carry_decal(&mut self, ui: &Ui) {
        let Hold::Decal(held) = &self.hold else { return };
        if !held.by_key {
            return;
        }
        let held = held.clone();
        let (at, stop, done, snap) = ui.input(|i| {
            let stop = i.key_pressed(Key::Escape) || i.pointer.button_pressed(PointerButton::Secondary);
            let done = i.pointer.button_pressed(PointerButton::Primary) || i.key_pressed(Key::Enter);
            (i.pointer.latest_pos(), stop, done, i.modifiers.command)
        });
        if stop {
            self.cancel();
            return;
        }
        if let (Some(at), Some(eye)) = (at, self.space_eye) {
            self.pull_decal(&eye, &held, at, snap);
        }
        if done {
            self.release_decal();
            self.hold = Hold::Swallow;
        }
    }

    /// The frame around the chosen one, with what he can take hold of.
    pub fn decal_frame(&self, ui: &Ui, eye: &Eye) {
        if self.workspace != Workspace::Paint || self.now_tool() != Tool::Decal {
            return;
        }
        let Some((_, decal)) = self.chosen_decal() else { return };
        let Some(h) = Handles::of(eye, &decal) else { return };
        // Turned away: only a thin frame, so that it can be found.
        let is_front = eye.towards(decal.at).dot(decal.axes()[2]) > 0.0;
        let painter = ui.painter();
        let color = if is_front { tokens::ACCENT } else { tokens::TEXT_MUTED };
        let frame = h.corners.to_vec();
        painter.add(Shape::closed_line(frame.clone(), Stroke::new(3.0, tokens::HALO)));
        painter.add(Shape::closed_line(frame, Stroke::new(1.5, color)));
        painter.line_segment(h.turn, Stroke::new(3.0, tokens::HALO));
        painter.line_segment(h.turn, Stroke::new(1.5, color));
        let at = ui.input(|i| i.pointer.latest_pos()).filter(|_| self.hold.is_none());
        for p in h.corners.iter().chain(&h.ends).chain(&h.turn[1..]) {
            let is_near = at.is_some_and(|at| at.distance(*p) < HANDLE + 2.0);
            let fill = if is_near { tokens::TEXT } else { color };
            painter.circle(*p, HANDLE / 2.0, fill, Stroke::new(1.5, tokens::HALO));
        }
    }
}
