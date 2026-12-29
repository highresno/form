//! Decals and signs: put on the model, then moved, turned and scaled where they lie.

use crate::app::{App, Workspace};
use crate::camera::Eye;
use crate::tools::{Hold, Tool};
use app_project::{Decal, Layer, Mask, MaskKind, Spot};
use app_ui_kit::tokens;
use egui::{Color32, Key, PointerButton, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
use glam::Vec3;

/// What is done to it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grab {
    Move,
    Turn,
    Size,
    /// How far something that goes on, goes on.
    Long,
    /// How wide or how tall a shape is.
    Wide,
    Tall,
    /// A gradient from one place to another. One of them stays: the light end or the dark one.
    Draw {
        stays: Vec3,
        is_light: bool,
    },
}

/// A decal in his hand, and how it was when he took it.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub on: Spot,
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
    ends: Vec<(Pos2, Grab)>,
    turn: [Pos2; 2],
}

impl Handles {
    fn of(eye: &Eye, d: &Decal, kind: Option<MaskKind>) -> Option<Self> {
        let at = |x: f32, y: f32| eye.point(d.point(x, y));
        let corners = [at(-1.0, 1.0)?, at(1.0, 1.0)?, at(1.0, -1.0)?, at(-1.0, -1.0)?];
        let mut ends = Vec::new();
        if d.repeats[0] {
            ends.extend([(at(-1.0, 0.0)?, Grab::Long), (at(1.0, 0.0)?, Grab::Long)]);
        }
        if d.repeats[1] {
            ends.extend([(at(0.0, -1.0)?, Grab::Long), (at(0.0, 1.0)?, Grab::Long)]);
        }
        match kind {
            Some(MaskKind::Linear) => {
                let (light, dark) = (d.point(0.0, 1.0), d.point(0.0, -1.0));
                ends.push((at(0.0, 1.0)?, Grab::Draw { stays: dark, is_light: false }));
                ends.push((at(0.0, -1.0)?, Grab::Draw { stays: light, is_light: true }));
                ends.push((at(0.0, 0.0)?, Grab::Move));
            }
            Some(_) => {
                ends.extend([(at(-1.0, 0.0)?, Grab::Wide), (at(1.0, 0.0)?, Grab::Wide)]);
                ends.extend([(at(0.0, -1.0)?, Grab::Tall), (at(0.0, 1.0)?, Grab::Tall)]);
            }
            None => {}
        }
        let (mid, top) = (at(0.0, 0.0)?, at(0.0, 1.0)?);
        let way = (top - mid).normalized();
        let way = if way.is_finite() && way != egui::Vec2::ZERO { way } else { vec2(0.0, -1.0) };
        Some(Self { corners, ends, turn: [top, top + way * STALK] })
    }

    fn grab(&self, at: Pos2, kind: Option<MaskKind>) -> Option<Grab> {
        let near = |p: &Pos2| p.distance(at) < HANDLE + 2.0;
        let end = self.ends.iter().find(|(p, _)| near(p)).map(|(_, g)| *g);
        if kind == Some(MaskKind::Linear) {
            return end;
        }
        if near(&self.turn[1]) {
            Some(Grab::Turn)
        } else if self.corners.iter().any(near) {
            Some(Grab::Size)
        } else {
            end
        }
    }
}

impl App {
    /// The mask he has chosen, if it is a shape or a gradient.
    fn chosen_shape(&self) -> Option<Mask> {
        let project = self.project()?;
        let layer = project.layer(self.chosen.layer?)?;
        layer.mask(self.chosen.item?).filter(|m| m.kind.is_shape()).cloned()
    }

    /// The shape he has chosen, else the decal of the chosen layer.
    pub fn chosen_decal(&self) -> Option<(Spot, Decal)> {
        if let Some(m) = self.chosen_shape() {
            return Some((Spot::Mask(m.id), m.place.clone()));
        }
        let project = self.project()?;
        let layer = project.layer(self.chosen.layer?)?;
        Some((Spot::Content(layer.id), layer.decal.clone()?))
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
        let Some(decal) = self.laid_here(decal, at, 0.24) else { return };
        self.add_layers("done.decal", vec![Layer::decal(name, decal)]);
        self.tool[Workspace::Paint as usize] = Tool::Decal;
        self.wanted = Some(app_docking::Panel::Canvas);
    }

    /// A mask with a shape begins in the middle of what he sees, and he can move it at once.
    pub fn shape_here(&mut self, mask: &mut Mask) {
        let part = if mask.kind.is_gradient() { 0.8 } else { 0.4 };
        if let Some(place) = self.laid_here(Decal::default(), None, part) {
            mask.place = place;
        }
        self.tool[Workspace::Paint as usize] = Tool::Decal;
    }

    fn laid_here(&self, decal: Decal, at: Option<Pos2>, part: f32) -> Option<Decal> {
        let size = self.doc.as_ref().map(|d| d.loaded.model.size)?;
        let eye = self.space_eye.unwrap_or_else(|| {
            let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0));
            self.eye(rect, size)
        });
        let (place, normal) = self.nearest_place(&eye, at.unwrap_or(eye.rect.center()))?;
        let seen = eye.point_size(place) * eye.rect.height().min(eye.rect.width());
        let size = (seen * part).min(size * part * 2.0);
        let normal = self.faces(place, normal, size);
        Some(Decal { at: place, normal, up: self.upright(normal), size, ..decal })
    }

    /// He pressed with the tool: on a handle, on the decal itself, or on another one.
    pub fn press_decal(&mut self, eye: Option<&Eye>, at: Pos2) {
        let Some(eye) = eye else { return };
        let kind = self.chosen_shape().map(|m| m.kind);
        if let Some((on, was)) = self.chosen_decal()
            && let Some(grab) = Handles::of(eye, &was, kind).and_then(|h| h.grab(at, kind))
        {
            self.hold = Hold::Decal(Held { on, was, grab, from: at, by_key: false });
            return;
        }
        let Some((p, normal, _)) = self.under(eye, at) else { return };
        if let (Some((on, was)), Some(kind)) = (self.chosen_decal(), kind) {
            let grab = if kind == MaskKind::Linear {
                // Drawn anew from here, as in Imagine.
                Some(Grab::Draw { stays: p, is_light: true })
            } else {
                was.covers(p, normal).then_some(Grab::Move)
            };
            if let Some(grab) = grab {
                let was = if kind == MaskKind::Linear { Decal { normal, ..was } } else { was };
                self.hold = Hold::Decal(Held { on, was, grab, from: at, by_key: false });
                return;
            }
        }
        let Some(project) = self.project() else { return };
        let is_there = |l: &&Layer| project.is_shown(l.id) && l.decal.as_ref().is_some_and(|d| d.covers(p, normal));
        // The one he has chosen comes before those that lie over it.
        let chosen = self.chosen.layer.and_then(|id| project.layer(id)).filter(is_there);
        if let Some(l) = chosen.or_else(|| project.layers.iter().rev().find(is_there))
            && let Some(was) = l.decal.clone()
        {
            if self.chosen.layer != Some(l.id) {
                self.choose_layer(Some(l.id));
            }
            self.hold = Hold::Decal(Held { on: Spot::Content(l.id), was, grab: Grab::Move, from: at, by_key: false });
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
        if let (Some((on, was)), Some(from)) = (self.chosen_decal(), ui.input(|i| i.pointer.latest_pos())) {
            self.tool[Workspace::Paint as usize] = Tool::Decal;
            self.hold_flat = false;
            self.hold = Hold::Decal(Held { on, was, grab, from, by_key: true });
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
                // A gradient goes through everything, so it keeps the way it goes.
                let is_gradient = self.chosen_shape().is_some_and(|m| m.kind.is_gradient());
                let normal = if is_gradient { was.normal } else { self.faces(at, normal, was.size) };
                was.moved(at, normal)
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
            Grab::Wide | Grab::Tall => {
                let (x, y) = if held.grab == Grab::Wide { (1.0, 0.0) } else { (0.0, 1.0) };
                let Some(end) = eye.point(was.point(x, y)) else { return };
                let way = (end - mid).normalized();
                let times = (b.dot(way) / a.dot(way)).abs();
                let times = if times.is_finite() { times.clamp(0.02, 50.0) } else { 1.0 };
                let sides = was.sides();
                was.with_sides(sides.x * (1.0 + x * (times - 1.0)), sides.y * (1.0 + y * (times - 1.0)))
            }
            Grab::Draw { stays, is_light } => {
                if held.from.distance(to) < 3.0 {
                    return;
                }
                // Beside the model it lies on the plane through the end that stays.
                let ray = eye.ray(to);
                let facing = -eye.camera.back();
                let on_plane = || ray.0 + ray.1 * ((stays - ray.0).dot(facing) / ray.1.dot(facing).max(1e-6));
                let at = self.under(eye, to).map_or_else(on_plane, |p| p.0);
                if is_light { was.between(stays, at) } else { was.between(at, stays) }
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
        self.show_place(held.on, &next);
    }

    fn show_place(&mut self, on: Spot, next: &Decal) {
        if let Some(d) = &mut self.doc {
            d.store.drag(|p| {
                let place = p.layer_of_mut(on).and_then(|l| l.place_mut(on));
                place.into_iter().for_each(|d| d.clone_from(next));
            });
        }
    }

    pub fn release_decal(&mut self) {
        let is_shape = self.chosen_shape().is_some();
        if let Some(d) = &mut self.doc {
            d.store.end_drag(if is_shape { "done.shape" } else { "done.decal" });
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
        let kind = self.chosen_shape().map(|m| m.kind);
        let Some(h) = Handles::of(eye, &decal, kind) else { return };
        // Turned away: only a thin frame, so that it can be found.
        let is_front = eye.towards(decal.at).dot(decal.axes()[2]) > 0.0 || kind.is_some_and(MaskKind::is_gradient);
        let painter = ui.painter();
        let color = if is_front { tokens::ACCENT } else { tokens::TEXT_MUTED };
        let halo = Stroke::new(3.0, tokens::HALO);
        let line = Stroke::new(1.5, color);
        let at = ui.input(|i| i.pointer.latest_pos()).filter(|_| self.hold.is_none());
        let dot = |p: Pos2, color| {
            let is_near = at.is_some_and(|at| at.distance(p) < HANDLE + 2.0);
            painter.circle(p, HANDLE / 2.0, if is_near { tokens::TEXT } else { color }, Stroke::new(1.5, tokens::HALO));
        };
        if kind == Some(MaskKind::Linear) {
            let [(light, _), (dark, _), (middle, _)] = h.ends[..] else { return };
            painter.line_segment([light, dark], halo);
            painter.line_segment([light, dark], line);
            dot(middle, color);
            for (p, fill) in [(light, Color32::WHITE), (dark, Color32::BLACK)] {
                painter.circle(p, HANDLE / 2.0 + 2.0, fill, line);
            }
            return;
        }
        // The shape itself, inside its frame.
        let corners = self.chosen_shape().map_or(0, |m| match m.kind {
            MaskKind::Circle | MaskKind::Radial => 48,
            MaskKind::Polygon => m.corners.round().clamp(3.0, 64.0) as usize,
            _ => 0,
        });
        if corners > 0 {
            let around = (0..corners).filter_map(|i| {
                let (x, y) = (std::f32::consts::TAU * i as f32 / corners as f32).sin_cos();
                eye.point(decal.point(x, y))
            });
            let around: Vec<Pos2> = around.collect();
            painter.add(Shape::closed_line(around.clone(), halo));
            painter.add(Shape::closed_line(around, line));
        }
        let frame = h.corners.to_vec();
        if corners == 0 {
            painter.add(Shape::closed_line(frame.clone(), halo));
        }
        painter.add(Shape::closed_line(frame, if corners == 0 { line } else { Stroke::new(1.0, tokens::TEXT_MUTED) }));
        painter.line_segment(h.turn, halo);
        painter.line_segment(h.turn, line);
        for p in h.corners.iter().chain(h.ends.iter().map(|(p, _)| p)).chain(&h.turn[1..]) {
            dot(*p, color);
        }
    }
}
