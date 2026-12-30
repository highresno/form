//! The picture in the middle: the model, the flat map, and what lies over them.

use crate::app::{App, Show, Workspace, inside};
use crate::camera::Eye;
use crate::mesh::MeshLook;
use crate::tools::{Hold, Hover, Part, Tool, line, path};
use app_docking::Panel;
use app_engine::{Channel, Line, Look, Mode, Scene};
use app_labels::label;
use app_mesh::NONE;
use app_project::mirrors;
use app_retopo::hand::Kind;
use app_retopo::steps::Step;
use app_ui_kit::tokens::{self, Type};
use app_ui_kit::{
    Pick, Spec, chip, dropdown, icon_button, icon_button_at, menu_heading, menu_row, menu_under, segmented, separator,
    text, tool_button, value_small,
};
use egui::{Align2, Color32, Key, PointerButton, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use glam::{Mat4, Vec3};

/// The hand goes this far for all of the hardness.
const WHOLE: f32 = 385.0;
const AXIS_RADIUS: f32 = 32.0;

/// The flat map on the screen.
#[derive(Clone, Copy)]
pub struct FlatEye {
    pub mid: Vec2,
    pub wide: f32,
    pub rect: Rect,
}

impl FlatEye {
    /// V goes down.
    pub fn uv(&self, p: Pos2) -> glam::Vec2 {
        let d = (p - self.rect.center()) / self.wide + self.mid;
        glam::Vec2::new(d.x, d.y)
    }

    /// The other way.
    pub fn screen(&self, uv: glam::Vec2) -> Pos2 {
        self.rect.center() + (vec2(uv.x, uv.y) - self.mid) * self.wide
    }

    fn clip(&self) -> Mat4 {
        let s = vec2(self.wide * 2.0 / self.rect.width(), self.wide * 2.0 / self.rect.height());
        Mat4::from_scale_rotation_translation(
            Vec3::new(s.x, -s.y, 0.0),
            glam::Quat::IDENTITY,
            Vec3::new(-self.mid.x * s.x, self.mid.y * s.y, 0.5),
        )
    }
}

fn shown(color: Color32, part: f32) -> Color32 {
    let [r, g, b, _] = color.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (part * 255.0) as u8)
}

/// With more edges than this the lines would cover the whole model.
pub const MOST_LINES: usize = 120_000;

impl App {
    pub fn canvas_panel(&mut self, ui: &mut Ui) {
        let body = ui.max_rect();
        self.sizing(ui);
        self.carry_decal(ui);
        self.carry_mesh(ui);
        self.space(&mut inside(ui, body.expand(1.0), "space"));
        self.tool_column(ui, body);
    }

    pub fn map_panel(&mut self, ui: &mut Ui) {
        let body = ui.max_rect();
        if self.canvas.is_none() {
            self.sizing(ui);
        }
        self.carry_island(ui);
        self.flat_view(&mut inside(ui, body.expand(1.0), "flat"));
        if self.canvas.is_none() {
            self.tool_column(ui, body);
        }
    }

    // ---- the model ----

    fn space(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let r = ui.interact(rect, ui.scope_id().with("space"), Sense::click_and_drag());
        let Some(size) = self.doc.as_ref().map(|d| d.loaded.model.size) else { return };
        let eye = self.eye(rect, size);
        self.hands(ui, &r, Some(&eye));
        let eye = self.eye(rect, size);
        self.space_eye = Some(eye);
        self.draw_space(ui, &eye);
        self.over(ui, &eye, r.contains_pointer() && !self.shelf.is_carrying);
        if self.clean {
            return;
        }
        self.gizmo(ui, rect);
        self.first_thing(ui, rect);
        let b = tokens::CONTROL;
        let at = pos2(rect.min.x + 8.0, rect.max.y - 8.0 - b);
        let place = |i: f32| Rect::from_min_size(at + vec2(i * (b + 4.0), 0.0), vec2(b, b));
        if icon_button_at(ui, place(0.0), "frame", &tip("action.frame_all", "F F"), false, true).clicked() {
            self.frame(true);
        }
        let ortho = self.camera.end().ortho;
        if icon_button_at(ui, place(1.0), "cube", &tip("action.perspective", "5"), !ortho, true).clicked() {
            self.camera.toggle_ortho();
        }
    }

    /// In an empty project: what he can begin with.
    fn first_thing(&mut self, ui: &mut Ui, rect: Rect) {
        let is_empty = |d: &crate::app::Doc| d.loaded.base.source.points.is_empty() && d.store.get().forms.is_empty();
        if !self.doc.as_ref().is_some_and(is_empty) {
            return;
        }
        let place = Rect::from_center_size(rect.center(), vec2(150.0, 4.0 * (tokens::CONTROL + tokens::SPACE_2)));
        let layout = egui::Layout::top_down_justified(egui::Align::Center);
        let mut own = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(layout));
        self.first_things(&mut own);
    }

    /// The mouse on a picture: the camera first, then the tool. The same in both views.
    fn hands(&mut self, ui: &Ui, r: &egui::Response, eye: Option<&Eye>) {
        let rect = r.rect;
        let (delta, at, mods, wheel, pinch) = ui.input(|i| {
            (i.pointer.delta(), i.pointer.latest_pos(), i.modifiers, i.smooth_scroll_delta().y, i.zoom_delta())
        });
        let Some(at) = at else { return };
        if r.hovered() && (wheel != 0.0 || pinch != 1.0) {
            let by = wheel / 60.0 + pinch.ln() * 5.0;
            match (eye, &mut self.flat) {
                (Some(eye), _) => self.zoom_to(eye, at, by),
                (None, Some((mid, wide))) => {
                    let to = (*wide * 1.2f32.powf(by)).clamp(40.0, 60_000.0);
                    let off = at - rect.center();
                    *mid += off / *wide - off / to;
                    *wide = to;
                }
                _ => {}
            }
        }
        if r.contains_pointer() {
            self.over_flat = eye.is_none();
        }
        // A quick click can come and go within one picture.
        let is_mine = r.is_pointer_button_down_on() || r.clicked();
        let pressed = |b| ui.input(|i| i.pointer.button_pressed(b));
        if self.hold.is_none() && is_mine {
            if pressed(PointerButton::Secondary) && (mods.alt || mods.shift || mods.command) {
                self.hold_flat = eye.is_none();
                let part = match (mods.alt, mods.shift) {
                    (true, _) => Part::Size,
                    (_, true) => Part::Hardness,
                    _ => Part::Flow,
                };
                self.start_sizing(at, part);
                return;
            }
            let camera = if pressed(PointerButton::Middle) {
                Some(PointerButton::Middle)
            } else if pressed(PointerButton::Primary) && mods.alt && !self.is_picking() {
                Some(PointerButton::Primary)
            } else {
                None
            };
            if let Some(b) = camera {
                if let Some(eye) = eye {
                    self.take_grip(eye, at, !mods.shift && !mods.command);
                }
                self.hold = match (mods.shift, mods.command, eye.is_some()) {
                    (_, true, _) => Hold::Zoom(b),
                    (true, ..) | (_, _, false) => Hold::Pan(b),
                    _ => Hold::Turn(b),
                };
                self.hold_flat = eye.is_none();
                self.turned_from = (b == PointerButton::Primary && eye.is_some()).then_some(at);
            } else if pressed(PointerButton::Primary) {
                self.hold_flat = eye.is_none();
                let flat = self.flat_now.filter(|_| eye.is_none()).map(|f| f.uv(at));
                self.press(ui, eye, at, flat);
            }
        } else if !self.hold.is_none() && self.hold_flat == eye.is_none() {
            let held = match self.hold {
                Hold::Turn(b) | Hold::Pan(b) | Hold::Zoom(b) => b,
                _ => PointerButton::Primary,
            };
            match self.hold {
                Hold::Turn(_) => self.camera.turn(glam::Vec2::new(delta.x, delta.y), None),
                Hold::Pan(_) => match (eye, &mut self.flat) {
                    (None, Some((mid, wide))) => *mid -= delta / *wide,
                    _ => self.camera.pan(glam::Vec2::new(delta.x, delta.y), rect.height()),
                },
                Hold::Zoom(_) => match (eye, &mut self.flat) {
                    (None, Some((_, wide))) => *wide = (*wide * 1.01f32.powf(-delta.y)).clamp(40.0, 60_000.0),
                    _ => self.camera.zoom(-delta.y * 0.04, None, self.size()),
                },
                Hold::Size { .. } => return,
                Hold::Decal(crate::decals::Held { by_key: true, .. }) => return,
                Hold::Island(crate::islands::Held { by_key: true, .. }) => return,
                Hold::Mesh(ref h) if h.by_key => return,
                _ if ui.input(|i| i.key_pressed(Key::Escape) || i.pointer.button_pressed(PointerButton::Secondary)) => {
                    self.cancel();
                    return;
                }
                _ if delta != Vec2::ZERO => {
                    let flat = self.flat_now;
                    self.pull(ui, eye, at - delta, at, &move |p| flat.map_or(glam::Vec2::splat(-1.0), |f| f.uv(p)));
                }
                _ => {}
            }
            if !ui.input(|i| i.pointer.button_down(held)) {
                match self.hold {
                    Hold::Turn(_) | Hold::Pan(_) | Hold::Zoom(_) => {
                        self.hold = Hold::None;
                        // Alt and a click, without turning.
                        if let (Some(from), Some(eye)) = (self.turned_from.take(), eye)
                            && from.distance(at) < 4.0
                        {
                            self.pick_loop(eye, at, mods.shift);
                        }
                    }
                    _ => self.release(),
                }
            }
        }
        if self.hold.is_none() {
            if r.contains_pointer() {
                let flat = self.flat_now.filter(|_| eye.is_none()).map(|f| f.uv(at));
                self.point_at(ui, eye, at, flat);
                self.hover_flat = eye.is_none();
            } else if self.hover_flat == eye.is_none() {
                self.hover = Hover::default();
            }
        }
    }

    /// Then Alt takes away from what is chosen, and does not turn the view.
    fn is_picking(&self) -> bool {
        self.workspace == Workspace::Paint && self.now_tool() == Tool::Pick
    }

    /// To the right it grows, until he lets go.
    fn sizing(&mut self, ui: &Ui) {
        let Hold::Size { part, start, from } = self.hold else { return };
        let (at, stop, held) = ui.input(|i| {
            let stop = i.key_pressed(Key::Escape) || i.pointer.button_pressed(PointerButton::Primary);
            (i.pointer.latest_pos(), stop, i.pointer.secondary_down())
        });
        if stop {
            self.cancel();
            self.hold = Hold::Swallow;
            return;
        }
        if let (Some(at), Some(d)) = (at, &self.doc) {
            let by = at.x - from.x;
            let size = d.loaded.model.size;
            let flat = self.flat_now.filter(|_| self.hold_flat).map(|f| 1.0 / f.wide);
            let space = self.space_eye.map(|eye| eye.point_size(self.camera.now.target) / size);
            let one = if part == Part::Size { flat.or(space).unwrap_or(0.001) } else { 1.0 / WHOLE };
            self.set_part(part, start + by * one);
        }
        if !held {
            self.hold = Hold::None;
        }
    }

    /// The camera as it is now. Nothing of the model is so near that it is cut away.
    pub fn eye(&self, rect: Rect, size: f32) -> Eye {
        let from = self.camera.now.eye();
        let near = self.doc.as_ref().and_then(|d| d.loaded.tree.nearest(from));
        Eye::new(self.camera.now, rect, size, near.map_or(size, |n| n.distance))
    }

    /// The middle of the model, when all of it can be seen.
    fn middle_in_view(&self) -> Option<Vec3> {
        let model = &self.doc.as_ref()?.loaded.model;
        (self.camera.now.tall() > model.size).then_some(model.middle)
    }

    /// On what the tool works on, else on the model under it.
    fn on_anything(&self, eye: &Eye, at: Pos2) -> Option<Vec3> {
        let d = self.doc.as_ref()?;
        let source = &d.loaded.model.source;
        let below = || crate::tools::hit(&d.loaded.tree, |t| source.corners(t as usize), eye.ray(at));
        self.under(eye, at).or_else(below).map(|p| p.0)
    }

    /// Far away he turns the whole model around; close to it he turns around the place he points at.
    fn take_grip(&mut self, eye: &Eye, at: Pos2, turns: bool) {
        let under = self.on_anything(eye, at);
        let middle = self.middle_in_view().filter(|_| turns);
        self.camera.grip(middle.or(under));
    }

    /// Towards what is under the pointer; beside the model, towards the place there that is as far away as before.
    pub fn zoom_to(&mut self, eye: &Eye, at: Pos2, by: f32) {
        let under = self.on_anything(eye, at).unwrap_or_else(|| {
            let (from, along) = eye.ray(at);
            let back = eye.camera.back();
            from + along * ((eye.camera.target - from).dot(back) / along.dot(back))
        });
        self.camera.zoom(by, Some(under), self.size());
    }

    fn look(&self) -> Look {
        let mut look =
            Look { exposure: self.settings.light_strength, turn: self.settings.light_turn / 360.0, ..Look::default() };
        let is_shaped = self.doc.as_ref().is_some_and(|d| d.shaped.is_some());
        match self.workspace {
            Workspace::Retopo => {
                let (quads, triangles, solid) = (tokens::MESH_QUADS, tokens::MESH_TRIANGLES, tokens::ACCENT);
                let color = |c: Color32, cover: f32| {
                    let [r, g, b, _] = c.to_normalized_gamma_f32();
                    [r, g, b, cover]
                };
                look.source = self.show == Show::Source || !is_shaped;
                look.under = !look.source && self.has_under();
                (look.mode, look.quads, look.triangles) = match self.settings.mesh_look {
                    _ if look.source => (Mode::Clay, look.quads, look.triangles),
                    MeshLook::Topology => (Mode::Quads, color(quads, 1.0), color(triangles, 1.0)),
                    MeshLook::Glass => {
                        let glass = color(solid, tokens::MESH_GLASS);
                        (Mode::Quads, glass, glass)
                    }
                    MeshLook::Wire => (Mode::Quads, [0.0; 4], [0.0; 4]),
                    MeshLook::Solid => (Mode::Clay, look.quads, look.triangles),
                    MeshLook::Parts => (Mode::Parts, look.quads, look.triangles),
                };
                look.part = self.chosen.part;
                look.lift = if look.under { self.lift() } else { 0.0025 };
            }
            Workspace::Uv => {
                look.mode = Mode::Islands;
                look.checker = if self.checker { 32.0 } else { 0.0 };
                look.island = self.island_now();
            }
            Workspace::Bake => (look.mode, look.channel) = (Mode::Map, self.map),
            Workspace::Paint => {
                (look.picked, look.aim) = (true, self.aim);
                (look.mode, look.channel) = self.channel.map_or((Mode::Finished, Channel::Color), |c| (Mode::Map, c));
                if self.sees_alone() {
                    (look.mode, look.channel) = (Mode::Map, Channel::Mask);
                } else if self.has_overlay() {
                    let [r, g, b] = self.settings.overlay_color;
                    look.hidden = [r, g, b, self.settings.overlay_strength];
                }
            }
        }
        look
    }

    /// How far the quads are drawn in front of the model. Large ones lie further from it where it bends.
    fn lift(&self) -> f32 {
        let Some(shaped) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) else { return 0.02 };
        let ends = &shaped.edges.ends;
        if ends.is_empty() || ends.len() > 4000 {
            return 0.02;
        }
        let points = &shaped.surface.mesh.points;
        let all: f32 = ends.iter().map(|e| points[e[0] as usize].distance(points[e[1] as usize])).sum();
        (all / ends.len() as f32 / self.size() * 0.7).clamp(0.02, 0.05)
    }

    pub fn island_now(&self) -> Option<u32> {
        let shaped = self.doc.as_ref()?.shaped.as_ref()?;
        shaped.surface.unwrap.island_at(&shaped.surface.mesh, self.chosen.island?)
    }

    /// The lines that lie still on the model.
    fn space_lines(&mut self) {
        let Some(d) = &self.doc else { return };
        let is_quads = self.workspace == Workspace::Retopo && self.show != Show::Source;
        let has_wire = is_quads || self.workspace == Workspace::Uv || self.wire;
        let locked: u64 = d.store.get().retopo.locked.keys().fold(7, |h, k| h * 31 + u64::from(*k));
        let points = self.picked.kind == Kind::Point && self.now_tool() == Tool::Select;
        let kind = if is_quads { self.settings.mesh_look as u64 * 2 + u64::from(points) } else { 0 };
        let state = (d.surface_number, self.workspace as u64 * 4 + u64::from(has_wire), locked * 16 + kind);
        let lines = &mut self.lines[0];
        if lines.made_for == Some(state) {
            return;
        }
        self.line_keys += 1;
        (lines.made_for, lines.key) = (Some(state), self.line_keys);
        lines.all.clear();
        ground(&d.loaded.model, &mut lines.all);
        if is_quads {
            let mut own = Vec::new();
            self.mesh_lines(&mut own);
            self.lines[0].all.extend(own);
            return;
        }
        let Some(shaped) = d.shaped.as_ref().filter(|_| has_wire) else { return };
        let mesh = &shaped.surface.mesh;
        let locked: Vec<u32> = d.store.get().retopo.locked.keys().copied().collect();
        let is_dense = shaped.edges.ends.len() > MOST_LINES;
        let (dark, held) = (shown(Color32::BLACK, if is_quads { 0.75 } else { 0.35 }), shown(tokens::LOCKED, 0.7));
        for (e, ends) in shaped.edges.ends.iter().enumerate() {
            let [a, b] = ends.map(|i| mesh.points[i as usize]);
            let is_seam = self.workspace == Workspace::Uv && shaped.surface.unwrap.is_seam.get(e) == Some(&true);
            let face = shaped.edges.faces[e][0];
            let is_locked = is_quads && face != NONE && locked.contains(&mesh.part[face as usize]);
            if is_dense && !is_seam {
                continue;
            }
            let (width, color) = match (is_seam, is_locked) {
                (true, _) => (2.5, tokens::WARN),
                (_, true) => (1.2, held),
                _ => (1.0, dark),
            };
            lines.all.push(line(a, b, width, color));
        }
    }

    fn flat_lines(&mut self) {
        let Some(d) = &self.doc else { return };
        let state = (d.surface_number, self.workspace as u64, u64::from(self.wire));
        let lines = &mut self.lines[1];
        if lines.made_for == Some(state) {
            return;
        }
        self.line_keys += 1;
        (lines.made_for, lines.key) = (Some(state), self.line_keys);
        lines.all.clear();
        let Some(shaped) = &d.shaped else { return };
        let is_uv = self.workspace == Workspace::Uv;
        let mut put = |all: &[Line], width: f32, color: Color32| {
            let color = color.to_srgba_unmultiplied();
            lines.all.extend(all.iter().map(|l| Line { width, color, ..*l }));
        };
        if is_uv || self.wire {
            put(&shaped.flat_wire, 1.0, shown(Color32::BLACK, if is_uv { 0.45 } else { 0.3 }));
        }
        let edge = if is_uv { shown(tokens::TEXT, 0.9) } else { shown(tokens::TEXT, 0.28) };
        put(&shaped.flat_seams, 1.4, edge);
        for (a, b) in
            [([0.0, 0.0], [1.0, 0.0]), ([1.0, 0.0], [1.0, 1.0]), ([1.0, 1.0], [0.0, 1.0]), ([0.0, 1.0], [0.0, 0.0])]
        {
            let at = |p: [f32; 2]| Vec3::new(p[0], p[1], 0.0);
            lines.all.push(line(at(a), at(b), 1.0, tokens::EDGE));
        }
    }

    fn draw_space(&mut self, ui: &Ui, eye: &Eye) {
        self.space_lines();
        let mut more = self.hover.lines.clone();
        self.step_lines(&mut more);
        let mut fills = Vec::new();
        self.mesh_marks(&mut more, &mut fills);
        if let Hold::Shape(held) = &self.hold {
            path(held.line(), 3.0, tokens::ACCENT, &mut more);
        }
        if let Hold::Line(points) = &self.hold {
            let color = if self.now_tool() == Tool::Guide { tokens::ACCENT } else { shown(tokens::ACCENT, 0.6) };
            path(points, 3.0, color, &mut more);
        }
        let points = ui.pixels_per_point();
        let size = [(eye.rect.width() * points).round() as u32, (eye.rect.height() * points).round() as u32];
        if size[0] < 8 || size[1] < 8 {
            return;
        }
        let camera = eye.camera;
        let scene = Scene {
            size,
            points,
            clip: eye.clip,
            eye: if camera.ortho { camera.back() } else { camera.eye() },
            ortho: camera.ortho,
            look: self.look(),
            background: background(),
            lines_key: self.lines[0].key,
            lines: &self.lines[0].all,
            more: &more,
            fills: &fills,
        };
        let number = self.doc.as_ref().map_or(0, |d| d.surface_number);
        let state = [number, self.engine.made(), u64::from(self.engine.has_maps()), self.bakes];
        if let Some(id) = self.pictures[0].draw(&mut self.engine, &self.render, &scene, false, &state) {
            ui.painter().image(id, eye.rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    /// Guides and the other steps, where they lie on the model.
    fn step_lines(&self, to: &mut Vec<Line>) {
        let Some(d) = self.doc.as_ref().filter(|_| self.workspace == Workspace::Retopo) else { return };
        let retopo = &d.store.get().retopo;
        let mirrors = mirrors(retopo, d.loaded.main());
        for item in retopo.now().filter(|s| s.on) {
            let is_chosen = self.chosen.step == Some(item.id);
            let (points, width) = match &*item.step {
                Step::Guide { line, .. } => (line, 3.0),
                Step::Density { path, .. } | Step::Relax { path, .. } if is_chosen => (path, 2.0),
                _ => continue,
            };
            let color = if is_chosen { tokens::ACCENT } else { shown(tokens::ACCENT, 0.55) };
            path(points, width, color, to);
            let mut all = vec![points.clone()];
            for &(axis, at) in &mirrors {
                let more: Vec<Vec<Vec3>> = all
                    .iter()
                    .map(|l| {
                        l.iter()
                            .map(|p| {
                                let mut p = *p;
                                p[axis] = 2.0 * at - p[axis];
                                p
                            })
                            .collect()
                    })
                    .collect();
                more.iter().for_each(|l| path(l, width * 0.7, shown(tokens::ACCENT, 0.35), to));
                all.extend(more);
            }
        }
    }

    /// What is drawn straight on the screen: the brush, and the point under the pointer.
    fn over(&self, ui: &Ui, eye: &Eye, is_over: bool) {
        let painter = ui.painter();
        let ring = |at: Vec3, normal: Vec3, radius: f32, color: Color32| {
            let side = normal.any_orthonormal_vector();
            let up = normal.cross(side);
            let points: Vec<Pos2> = (0..48)
                .filter_map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / 48.0;
                    eye.point(at + (side * a.cos() + up * a.sin()) * radius)
                })
                .collect();
            painter.add(Shape::closed_line(points.clone(), Stroke::new(3.0, tokens::HALO)));
            painter.add(Shape::closed_line(points, Stroke::new(1.5, color)));
        };
        if let Hold::Size { part, from, .. } = self.hold {
            let radius = self.reach() / eye.point_size(self.camera.now.target);
            painter.circle_stroke(from, radius, Stroke::new(3.0, tokens::HALO));
            painter.circle_stroke(from, radius, Stroke::new(1.5, tokens::ACCENT));
            if self.workspace == Workspace::Paint {
                painter.circle_stroke(from, radius * self.settings.brush[1], Stroke::new(1.0, tokens::TEXT_MUTED));
            }
            let value = self.part_now(part);
            text(
                painter,
                from,
                Align2::CENTER_CENTER,
                &format!("{:.1} %", value * 100.0),
                Type::Number,
                tokens::TEXT,
                80.0,
            );
            return;
        }
        if let Hold::Point { at, by } = self.hold {
            dot(painter, eye.point(at + by), tokens::ACCENT);
        }
        if let Hold::Box { from, to, .. } = self.hold {
            let rect = Rect::from_two_pos(from, to);
            painter.rect_filled(rect, 0.0, shown(tokens::ACCENT, 0.08));
            painter.rect_stroke(rect, 0.0, Stroke::new(1.0, tokens::ACCENT), egui::StrokeKind::Middle);
        }
        if let Hold::Pen(crate::pen::PenHold::Cut { from, to }) = self.hold {
            painter.line_segment([from, to], Stroke::new(3.0, tokens::HALO));
            painter.line_segment([from, to], Stroke::new(1.0, tokens::TEXT));
        }
        if let Hold::Lasso(line) = &self.hold {
            painter.add(Shape::closed_line(line.clone(), Stroke::new(3.0, tokens::HALO)));
            painter.add(Shape::closed_line(line.clone(), Stroke::new(1.0, tokens::TEXT)));
        }
        self.decal_frame(ui, eye);
        if !is_over {
            return;
        }
        if let (true, Some((at, normal))) =
            (self.now_tool().has_area(), if self.hold.is_none() { self.hover.at } else { self.last_at(ui, eye) })
        {
            let color = if self.now_tool() == Tool::Eraser { tokens::DANGER } else { tokens::TEXT };
            ring(at, normal, self.reach(), color);
        }
        if let (Some(p), Hold::None) = (self.hover.point, &self.hold) {
            dot(painter, eye.point(p), tokens::TEXT);
            if self.settings.move_reach > 0.0
                && let Some((_, normal)) = self.hover.at
            {
                ring(
                    p,
                    normal,
                    self.settings.move_reach * self.doc.as_ref().map_or(1.0, |d| d.loaded.model.size),
                    tokens::TEXT_MUTED,
                );
            }
        }
        let cursor = match (&self.hold, self.now_tool()) {
            (Hold::Turn(_) | Hold::Pan(_), _) => egui::CursorIcon::Grabbing,
            (_, Tool::Select) => egui::CursorIcon::Default,
            (_, Tool::Pen | Tool::Knife) => egui::CursorIcon::Crosshair,
            _ if self.hover.at.is_some() => egui::CursorIcon::Crosshair,
            _ => egui::CursorIcon::Default,
        };
        ui.set_cursor_icon(cursor);
    }

    /// While he paints the pointer still shows where it is.
    fn last_at(&self, ui: &Ui, eye: &Eye) -> Option<(Vec3, Vec3)> {
        let at = ui.input(|i| i.pointer.latest_pos())?;
        self.under(eye, at).map(|p| (p.0, p.1))
    }

    fn gizmo(&mut self, ui: &mut Ui, rect: Rect) {
        let mid = pos2(rect.max.x - 50.0, rect.min.y + 50.0);
        let r = ui.interact(
            Rect::from_center_size(mid, vec2(84.0, 84.0)),
            ui.scope_id().with("gizmo"),
            Sense::click_and_drag(),
        );
        if r.dragged() {
            let d = r.drag_delta();
            self.camera.turn(glam::Vec2::new(d.x, d.y), self.middle_in_view());
        }
        let back = self.camera.now.back();
        let (right, up) = self.camera.now.axes();
        let mut ends: Vec<(f32, Pos2, usize, bool)> = (0..6)
            .map(|i| {
                let mut v = Vec3::ZERO;
                v[i / 2] = if i % 2 == 0 { 1.0 } else { -1.0 };
                (v.dot(back), mid + vec2(v.dot(right), -v.dot(up)) * AXIS_RADIUS, i / 2, i % 2 == 0)
            })
            .collect();
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        let painter = ui.painter();
        if r.hovered() {
            painter.circle_filled(mid, 42.0, shown(tokens::TEXT, 0.06));
        }
        for (_, at, axis, plus) in &ends {
            let color = tokens::AXES[*axis];
            if *plus {
                painter.line_segment([mid, *at], Stroke::new(2.0, color));
                painter.circle_filled(*at, 8.5, color);
                text(painter, *at, Align2::CENTER_CENTER, ["X", "Y", "Z"][*axis], Type::Small, tokens::BG, 20.0);
            } else {
                painter.circle(*at, 6.5, tokens::SURFACE, Stroke::new(1.5, color));
            }
        }
        if r.clicked()
            && let Some(p) = r.interact_pointer_pos()
            && let Some((_, _, axis, plus)) = ends.iter().rev().find(|e| e.1.distance(p) < 11.0)
        {
            let (around, up) = match (axis, plus) {
                (0, true) => (90.0, 0.0),
                (0, false) => (-90.0, 0.0),
                (1, true) => (180.0, 0.0),
                (1, false) => (0.0, 0.0),
                (_, true) => (0.0, 90.0),
                _ => (0.0, -90.0),
            };
            self.camera.look_from(around, up);
        }
    }

    // ---- the flat map ----

    fn flat_view(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let r = ui.interact(rect, ui.scope_id().with("flat"), Sense::click_and_drag());
        let start = (vec2(0.5, 0.5), rect.width().min(rect.height()) * 0.9);
        let now = |flat: (Vec2, f32)| FlatEye { mid: flat.0, wide: flat.1, rect };
        self.flat_now = Some(now(*self.flat.get_or_insert(start)));
        self.hands(ui, &r, None);
        let eye = now(*self.flat.get_or_insert(start));
        self.flat_now = Some(eye);
        self.flat_lines();
        let points = ui.pixels_per_point();
        let size = [(rect.width() * points).round() as u32, (rect.height() * points).round() as u32];
        if size[0] < 8 || size[1] < 8 {
            return;
        }
        let mut look = self.look();
        if self.workspace == Workspace::Paint && look.mode == Mode::Finished {
            (look.mode, look.channel) = (Mode::Map, Channel::Color);
        }
        let mut more = Vec::new();
        self.island_lines(&mut more);
        let scene = Scene {
            size,
            points,
            clip: eye.clip(),
            eye: Vec3::Z,
            ortho: true,
            look,
            background: background(),
            lines_key: self.lines[1].key,
            lines: &self.lines[1].all,
            more: &more,
            fills: &[],
        };
        let number = self.doc.as_ref().map_or(0, |d| d.surface_number);
        let state = [number, self.engine.made(), u64::from(self.engine.has_maps()), self.bakes];
        if let Some(id) = self.pictures[1].draw(&mut self.engine, &self.render, &scene, true, &state) {
            ui.painter().image(id, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if let (true, Some(at)) = (r.contains_pointer() && !self.shelf.is_carrying, self.held_at(ui))
            && matches!(self.now_tool(), Tool::Brush | Tool::Eraser)
        {
            // As large as it is there: how much of the map one length of the model takes.
            let scale = self.doc.as_ref().and_then(|d| d.shaped.as_ref()).and_then(|s| {
                let t = s.from_flat(eye.uv(at))?.2 as usize * 3;
                let [a, b, c] = [0, 1, 2].map(|k| s.surface.corners[t + k]);
                let real = (b.point - a.point).cross(c.point - a.point).length();
                Some(((b.uv - a.uv).perp_dot(c.uv - a.uv).abs() / real.max(1e-12)).sqrt())
            });
            if let Some(scale) = scale {
                let radius = self.reach() * scale * eye.wide;
                ui.painter().circle_stroke(at, radius, Stroke::new(3.0, tokens::HALO));
                ui.painter().circle_stroke(at, radius, Stroke::new(1.5, tokens::TEXT));
            }
        }
    }

    // ---- over the picture ----

    fn tool_column(&mut self, ui: &mut Ui, body: Rect) {
        if self.clean {
            return;
        }
        let mut y = body.min.y + 10.0;
        for tool in Tool::all(self.workspace) {
            let rect = Rect::from_min_size(pos2(body.min.x + 10.0, y), vec2(tokens::TOOL, tokens::TOOL));
            let (on, can) = (self.now_tool() == *tool, self.can_use(*tool));
            if tool_button(ui, rect, tool.icon(), &tip(tool.code(), tool.key()), on, can).clicked() {
                self.tool[self.workspace as usize] = *tool;
                self.hover = Hover::default();
            }
            y += tokens::TOOL + 4.0;
        }
    }

    /// What the canvas and the tool are set to. When there is too little room for it, it can be pulled sideways.
    pub fn view_bar(&mut self, ui: &mut Ui) {
        let whole = ui.max_rect();
        let needs = self.bar_wide[0] + self.bar_wide[1] + tokens::SPACE_6;
        let is_tight = needs > whole.width();
        let mut place = whole;
        let mut scroll = egui::ScrollArea::horizontal().id_salt("bar").auto_shrink([false, false]);
        scroll = scroll.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        ui.style_mut().always_scroll_the_only_direction = true;
        scroll.show(ui, |ui| {
            if is_tight {
                place = Rect::from_min_size(ui.max_rect().min, vec2(needs, whole.height()));
                ui.allocate_exact_size(place.size(), Sense::hover());
            }
            self.bar_sides(ui, place);
        });
    }

    fn bar_sides(&mut self, ui: &mut Ui, place: Rect) {
        let side = |ui: &mut Ui, layout: egui::Layout| {
            let mut own = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(layout));
            own.spacing_mut().item_spacing.x = tokens::SPACE_1;
            own
        };
        let mut left = side(ui, egui::Layout::left_to_right(egui::Align::Center));
        match self.workspace {
            Workspace::Retopo => self.retopo_bar(&mut left),
            Workspace::Uv => self.uv_bar(&mut left),
            Workspace::Bake => {}
            Workspace::Paint => self.paint_bar(&mut left),
        }
        let mut right = side(ui, egui::Layout::right_to_left(egui::Align::Center));
        self.right_bar(&mut right);
        let wide = [left.min_rect().width(), right.min_rect().width()];
        if wide.iter().zip(self.bar_wide).any(|(a, b)| (a - b).abs() > 0.5) {
            self.bar_wide = wide;
            ui.request_repaint();
        }
    }

    fn right_bar(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        if self.workspace == Workspace::Retopo {
            self.symmetry(ui);
            return;
        }
        if self.workspace == Workspace::Paint {
            self.light_menu(ui);
        }
        if icon_button(ui, "island", label("panel.map"), self.has_map, true).clicked() {
            self.toggled.push(Panel::Map);
        }
        if self.workspace != Workspace::Uv
            && icon_button(ui, "wire", &tip("show.quads", "Shift+Z"), self.wire, true).clicked()
        {
            self.wire = !self.wire;
        }
        if self.workspace == Workspace::Paint {
            ui.add_space(4.0);
            for (k, letter) in ["Z", "Y", "X"].into_iter().enumerate() {
                if chip(ui, letter, label("retopo.symmetry"), self.mirror[2 - k]).clicked() {
                    self.mirror[2 - k] = !self.mirror[2 - k];
                }
            }
        }
    }

    fn symmetry(&mut self, ui: &mut Ui) {
        let Some(project) = self.project() else { return };
        for (k, letter) in ["Z", "Y", "X"].into_iter().enumerate() {
            let k = 2 - k;
            if chip(ui, letter, label("retopo.symmetry"), project.retopo.mirror[k]).clicked() {
                self.edit("retopo.symmetry", |p| p.retopo.mirror[k] = !p.retopo.mirror[k]);
            }
        }
    }

    fn retopo_bar(&mut self, ui: &mut Ui) {
        let all = [(Show::Source, label("show.source")), (Show::Quads, label("show.quads"))];
        if let Some(show) = segmented(ui, &all, self.show) {
            self.show = show;
        }
        let looks = MeshLook::ALL.map(|l| Pick { value: l, icon: None, words: label(l.code()).to_owned() });
        if let Some(look) = dropdown(ui, None, "mesh look", &looks, &self.settings.mesh_look) {
            self.settings.mesh_look = look;
        }
        if self.doc.is_some() {
            let on = self.snaps();
            if icon_button(ui, "magnet", label("retopo.snap"), on, true).clicked() {
                self.edit("retopo.snap", |p| p.retopo.snap = Some(!on));
            }
        }
        ui.add_space(8.0);
        let tool = self.now_tool();
        let size = Spec::new(0.005, 0.5, 0.08).percent();
        match tool {
            Tool::Density | Tool::Relax => {
                value_small(ui, label("step.radius"), &mut self.settings.reach, size.curved());
                if tool == Tool::Density {
                    value_small(ui, label("step.finer"), &mut self.settings.finer, FINER);
                } else {
                    value_small(ui, label("step.amount"), &mut self.settings.smooth, Spec::part(0.6));
                }
            }
            Tool::Shape => self.shape_bar(ui),
            Tool::Fill => self.fill_bar(ui, size.curved()),
            Tool::Move => {
                let spec = Spec::new(0.0, 0.5, 0.0).percent().curved();
                value_small(ui, label("step.radius"), &mut self.settings.move_reach, spec);
            }
            Tool::Select => {
                let all = [
                    (Kind::Point, label("mesh.point")),
                    (Kind::Edge, label("mesh.edge")),
                    (Kind::Face, label("mesh.face")),
                ];
                if let Some(kind) = segmented(ui, &all, self.picked.kind) {
                    self.pick_kind(kind);
                }
            }
            _ => {}
        }
        if let Some(shaped) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) {
            let mesh = &shaped.surface.mesh;
            let words = format!("{} {}", mesh.quad_count(), label("retopo.count"));
            ui.add_space(4.0);
            let at = ui.cursor().left_center();
            text(ui.painter(), at, Align2::LEFT_CENTER, &words, Type::NumberThin, tokens::TEXT_MUTED, 120.0);
        }
    }

    fn fill_bar(&mut self, ui: &mut Ui, size: Spec) {
        value_small(ui, label("step.radius"), &mut self.settings.reach, size);
        self.topo();
        let now = self.quad_long();
        let mut long = now;
        value_small(ui, label("fill.quad"), &mut long, Spec::new(0.002, 0.3, now).percent().curved());
        if long != now {
            self.filling.quad = Some(long);
        }
        let all = app_ui_kit::button(ui, Some("grid"), label("fill.all"), true);
        if app_ui_kit::tip(all, label("fill.all_tip")).clicked() {
            self.mark_all();
        }
        let is_ready = self.filling.is_ready();
        if app_ui_kit::button(ui, Some("check"), label("action.accept"), is_ready).clicked() && is_ready {
            self.accept_fill();
        }
    }

    fn uv_bar(&mut self, ui: &mut Ui) {
        if self.now_tool() == Tool::Seam {
            let all = [(true, label("uv.whole")), (false, label("uv.edge"))];
            if let Some(whole) = segmented(ui, &all, self.settings.whole_seam) {
                self.settings.whole_seam = whole;
                self.hover = Hover::default();
            }
        }
        let all = [(false, label("uv.islands")), (true, label("show.checker"))];
        if let Some(checker) = segmented(ui, &all, self.checker) {
            self.checker = checker;
        }
    }

    fn paint_bar(&mut self, ui: &mut Ui) {
        let mut all = vec![Pick { value: None, words: label("channel.material").to_owned(), icon: None }];
        for (c, code) in CHANNELS {
            all.push(Pick { value: Some(c), words: label(code).to_owned(), icon: None });
        }
        if let Some(c) = dropdown(ui, None, "channel", &all, &self.channel) {
            self.channel = c;
        }
        if self.now_tool() == Tool::Decal {
            return;
        }
        ui.add_space(4.0);
        if self.now_tool() == Tool::Pick {
            self.pick_bar(ui);
            return;
        }
        self.brush_colors(ui);
        self.brush_menu(ui);
        ui.add_space(4.0);
        let has_tip = self.settings.tip.is_some();
        let [size, hard, flow, grain] = &mut self.settings.brush;
        value_small(ui, label("paint.size"), size, Spec::new(0.001, 0.5, 0.05).percent().curved());
        if !has_tip {
            value_small(ui, label("paint.hardness"), hard, Spec::part(0.6));
        }
        value_small(ui, label("paint.flow"), flow, Spec::part(1.0));
        value_small(ui, label("paint.grain"), grain, Spec::part(0.0));
    }

    fn light_menu(&mut self, ui: &mut Ui) {
        let r = icon_button(ui, "sun", label("light.light"), false, true);
        let mut chosen = None;
        let more: Vec<(String, String)> =
            self.engine.library.around.iter().map(|e| (e.path.clone(), e.name.clone())).collect();
        menu_under(&r, true, |ui| {
            ui.set_width(tokens::MENU_WIDTH + 20.0);
            for code in ["studio", "overcast", "sunset", "night"] {
                if menu_row(ui, None, &app_labels::of("light", code), "", self.settings.light == code, true) {
                    chosen = Some(code.to_owned());
                }
            }
            if !more.is_empty() {
                separator(ui);
                menu_heading(ui, label("layer.library"));
                for (path, name) in &more {
                    if menu_row(ui, None, name, "", self.settings.light == *path, true) {
                        chosen = Some(path.clone());
                    }
                }
            }
            separator(ui);
            let turn = Spec::whole(-180.0, 180.0, 0.0).unit("\u{b0}");
            app_ui_kit::value(ui, label("light.turn"), &mut self.settings.light_turn, turn);
            app_ui_kit::value(ui, label("light.strength"), &mut self.settings.light_strength, Spec::new(0.1, 3.0, 1.0));
        });
        if let Some(light) = chosen {
            self.settings.light = light;
            self.set_light();
        }
    }
}

pub const FINER: Spec = Spec::new(0.4, 3.0, 1.6).decimals(1).unit("\u{d7}");

pub const CHANNELS: [(Channel, &str); 6] = [
    (Channel::Color, "channel.color"),
    (Channel::Roughness, "channel.roughness"),
    (Channel::Metal, "channel.metallic"),
    (Channel::Height, "channel.height"),
    (Channel::Normal, "channel.normal"),
    (Channel::Mask, "channel.mask"),
];

/// A name with its key, for what shows when he rests on a button.
pub fn tip(code: &str, key: &str) -> String {
    format!("{}   {key}", label(code))
}

fn background() -> [f32; 4] {
    let [r, g, b, _] = tokens::VIEW.to_normalized_gamma_f32();
    [r, g, b, 1.0]
}

fn dot(painter: &egui::Painter, at: Option<Pos2>, color: Color32) {
    if let Some(at) = at {
        painter.circle(at, 5.0, color, Stroke::new(2.0, tokens::HALO));
    }
}

/// The floor under the model, with squares of a round size.
fn ground(model: &app_project::Model, to: &mut Vec<Line>) {
    let [low, _] = model.source.bounds();
    let rough = model.size / 5.0;
    let ten = 10f32.powf(rough.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * ten).find(|s| *s >= rough).unwrap_or(rough);
    const N: i32 = 12;
    let end = N as f32 * step;
    let mid = |k: usize| (model.middle[k] / step).round() * step;
    let (x, y) = (mid(0), mid(1));
    for i in -N..=N {
        let at = i as f32 * step;
        // Fades out towards the edge.
        for part in 0..12 {
            let (a, b) = (-end + end / 6.0 * part as f32, -end + end / 6.0 * (part + 1) as f32);
            let far = (((a + b) / 2.0).hypot(at) / end).min(1.0);
            let part = 0.4 * (1.0 - far * far);
            if part < 0.02 {
                continue;
            }
            let color = |is_axis: bool, axis: usize| {
                if is_axis { shown(tokens::AXES[axis], part) } else { shown(tokens::LINE, part) }
            };
            let p = |u: f32, v: f32| Vec3::new(x + u, y + v, low.z);
            to.push(line(p(a, at), p(b, at), -1.0, color((y + at).abs() < step * 0.01, 0)));
            to.push(line(p(at, a), p(at, b), -1.0, color((x + at).abs() < step * 0.01, 1)));
        }
    }
}
