//! What the hand does on the model: the tools, what they point at, and what is held.

use crate::app::{App, Workspace};
use crate::camera::Eye;
use crate::work::Shaped;
use app_engine::Line;
use app_labels::label;
use app_mesh::{Bvh, NONE};
use app_project::{Layer, LayerKind, Mask, Spot, Stroke};
use app_retopo::steps::{self, Step};
use app_ui_kit::{Did, tokens};
use app_uv::Place;
use egui::{Color32, Key, Modifiers, Pos2, Ui};
use glam::{Vec2, Vec3};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Pen,
    Knife,
    Strip,
    /// A ring around something round.
    Around,
    Shape,
    /// Automatic quads where he marks.
    Fill,
    Guide,
    Density,
    Move,
    Relax,
    AddLoop,
    RemoveLoop,
    Seam,
    Island,
    Brush,
    Eraser,
    Pick,
    Decal,
}

impl Tool {
    pub fn all(workspace: Workspace) -> &'static [Self] {
        match workspace {
            Workspace::Retopo => &[
                Self::Select,
                Self::Pen,
                Self::Knife,
                Self::Strip,
                Self::Around,
                Self::Shape,
                Self::Fill,
                Self::Move,
                Self::Relax,
                Self::AddLoop,
                Self::RemoveLoop,
                Self::Guide,
                Self::Density,
            ],
            Workspace::Uv => &[Self::Seam, Self::Island],
            Workspace::Bake => &[],
            Workspace::Paint => &[Self::Brush, Self::Eraser, Self::Pick, Self::Decal],
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Select => "tool.select",
            Self::Pen => "tool.pen",
            Self::Knife => "tool.knife",
            Self::Strip => "tool.strip",
            Self::Around => "tool.around",
            Self::Shape => "tool.shape",
            Self::Fill => "tool.fill",
            Self::Guide => "tool.guide",
            Self::Density => "tool.density",
            Self::Move => "tool.tweak",
            Self::Relax => "tool.relax",
            Self::AddLoop => "tool.add_loop",
            Self::RemoveLoop => "tool.remove_loop",
            Self::Seam => "tool.seam",
            Self::Island => "tool.island",
            Self::Brush => "tool.brush",
            Self::Eraser => "tool.eraser",
            Self::Pick => "tool.pick",
            Self::Decal => "tool.decal",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Select => "cursor",
            Self::Pen => "pen",
            Self::Knife => "knife",
            Self::Strip => "strip",
            Self::Around => "around",
            Self::Shape => "circle",
            Self::Fill => "autofill",
            Self::Guide => "guide",
            Self::Density => "density",
            Self::Move => "move",
            Self::Relax => "relax",
            Self::AddLoop => "addloop",
            Self::RemoveLoop => "removeloop",
            Self::Seam => "seam",
            Self::Island => "island",
            Self::Brush => "brush",
            Self::Eraser => "eraser",
            Self::Pick => "select",
            Self::Decal => "decal",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Select => "V",
            Self::Pen => "P",
            Self::Knife => "K",
            Self::Strip => "Q",
            Self::Around => "C",
            Self::Shape => "O",
            Self::Fill => "Shift+F",
            Self::Guide => "D",
            Self::Density => "T",
            Self::Move => "Shift+W",
            Self::Island => "G",
            Self::Relax | Self::Pick => "W",
            Self::AddLoop => "Ctrl+R",
            Self::RemoveLoop => "Shift+R",
            Self::Seam | Self::Eraser => "E",
            Self::Brush => "B",
            Self::Decal => "V",
        }
    }

    pub fn keys(workspace: Workspace) -> &'static [(Self, Modifiers, Key)] {
        const NONE: Modifiers = Modifiers::NONE;
        match workspace {
            Workspace::Retopo => &[
                (Tool::AddLoop, Modifiers::COMMAND, Key::R),
                (Tool::RemoveLoop, Modifiers::SHIFT, Key::R),
                (Tool::Fill, Modifiers::SHIFT, Key::F),
                (Tool::Select, NONE, Key::V),
                (Tool::Pen, NONE, Key::P),
                (Tool::Knife, NONE, Key::K),
                (Tool::Strip, NONE, Key::Q),
                (Tool::Around, NONE, Key::C),
                (Tool::Shape, NONE, Key::O),
                (Tool::Guide, NONE, Key::D),
                (Tool::Density, NONE, Key::T),
                (Tool::Move, Modifiers::SHIFT, Key::W),
                (Tool::Relax, NONE, Key::W),
            ],
            Workspace::Uv => &[(Tool::Seam, NONE, Key::E), (Tool::Island, NONE, Key::G)],
            Workspace::Bake => &[],
            Workspace::Paint => {
                &[(Tool::Brush, NONE, Key::B), (Tool::Eraser, NONE, Key::E), (Tool::Decal, NONE, Key::V)]
            }
        }
    }

    /// Works on an area around the pointer.
    pub fn has_area(self) -> bool {
        matches!(self, Self::Fill | Self::Density | Self::Move | Self::Relax | Self::Brush | Self::Eraser)
    }
}

/// What of the brush he changes by dragging.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Size,
    Hardness,
    Flow,
}

/// What he is in the middle of.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Hold {
    #[default]
    None,
    Turn(egui::PointerButton),
    Pan(egui::PointerButton),
    Zoom(egui::PointerButton),
    /// A line on the model for a guide, denser quads, or to relax along.
    Line(Vec<Vec3>),
    Point {
        at: Vec3,
        by: Vec3,
    },
    Island(crate::islands::Held),
    Paint {
        spot: Spot,
        stroke: Stroke,
    },
    Decal(crate::decals::Held),
    /// The line around what he chooses, on the screen.
    Lasso(Vec<Pos2>),
    /// Points of the mesh he works on by hand.
    Mesh(Box<crate::mesh::Held>),
    Pen(crate::pen::PenHold),
    Shape(Box<crate::shape::ShapeHold>),
    Strip(Box<crate::strip::StripHold>),
    /// A rectangle around what he chooses of the mesh. `add`: to what is chosen already.
    Box {
        from: Pos2,
        to: Pos2,
        add: bool,
        /// What a click takes, without a rectangle.
        click: Option<app_retopo::hand::Element>,
    },
    /// The size of the brush, or how hard it is, by dragging with the right button.
    Size {
        part: Part,
        start: f32,
        from: Pos2,
    },
    /// The press that ended the last one is still down.
    Swallow,
}

impl Hold {
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }
}

/// What is under the pointer.
#[derive(Default)]
pub struct Hover {
    /// On the surface: where, which way it faces.
    pub at: Option<(Vec3, Vec3)>,
    /// Shows what a press would do.
    pub lines: Vec<Line>,
    pub edge: Option<Edge>,
    pub point: Option<Vec3>,
    /// What of the mesh a press would choose.
    pub element: Option<app_retopo::hand::Element>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Edge {
    pub edge: u32,
    pub place: f32,
    /// Whether a press does anything.
    pub works: bool,
}

pub fn line(a: Vec3, b: Vec3, width: f32, color: Color32) -> Line {
    Line { a: a.into(), width, b: b.into(), color: color.to_srgba_unmultiplied() }
}

pub fn path(points: &[Vec3], width: f32, color: Color32, to: &mut Vec<Line>) {
    to.extend(points.windows(2).map(|p| line(p[0], p[1], width, color)));
}

/// Where a ray meets some triangles: the place, which way it faces, and the triangle.
pub fn hit(tree: &Bvh, corners: impl Fn(u32) -> [Vec3; 3], (from, along): (Vec3, Vec3)) -> Option<(Vec3, Vec3, u32)> {
    let hit = tree.ray(from, along, f32::INFINITY)?;
    let [a, b, c] = corners(hit.triangle);
    let normal = (b - a).cross(c - a).normalize_or_zero();
    Some((from + along * hit.distance, normal, hit.triangle))
}

impl Shaped {
    pub fn hit(&self, ray: (Vec3, Vec3)) -> Option<(Vec3, Vec3, u32)> {
        let c = &self.surface.corners;
        hit(&self.surface.tree, |t| [0, 1, 2].map(|k| c[t as usize * 3 + k].point), ray)
    }

    /// The place on the model for a place on the flat map, V down.
    pub fn from_flat(&self, uv: Vec2) -> Option<(Vec3, Vec3, u32)> {
        let hit = self.flat_tree.ray(uv.extend(1.0), Vec3::NEG_Z, 2.0)?;
        let [a, b, c] = [0, 1, 2].map(|k| self.surface.corners[hit.triangle as usize * 3 + k]);
        let w = hit.weights;
        let at = a.point * w.x + b.point * w.y + c.point * w.z;
        Some((at, (b.point - a.point).cross(c.point - a.point).normalize_or_zero(), hit.triangle))
    }

    pub fn face(&self, triangle: u32) -> u32 {
        self.surface.from.get(triangle as usize).copied().unwrap_or(0)
    }

    /// The edge of the face that is nearest, and how far along it.
    fn edge_near(&self, triangle: u32, at: Vec3) -> Option<(u32, f32)> {
        let own = self.edges.of_face.get(self.face(triangle) as usize)?;
        let mut best = None;
        let mut least = f32::INFINITY;
        for &e in own.iter().filter(|e| **e != NONE) {
            let [a, b] = self.ends(e);
            let d = b - a;
            let t = ((at - a).dot(d) / d.length_squared().max(1e-30)).clamp(0.0, 1.0);
            let far = at.distance(a + d * t);
            if far < least {
                least = far;
                best = Some((e, t));
            }
        }
        best
    }

    fn ends(&self, edge: u32) -> [Vec3; 2] {
        self.edges.ends[edge as usize].map(|i| self.surface.mesh.points[i as usize])
    }

    fn edge_line(&self, edge: u32, width: f32, color: Color32) -> Line {
        let [a, b] = self.ends(edge);
        line(a, b, width, color)
    }

    /// The loop that would be added there.
    fn loop_there(&self, edge: u32, place: f32) -> Option<Vec<Line>> {
        let mut mesh = (*self.surface.mesh).clone();
        let first = mesh.points.len() as u32;
        if !steps::add_loop(&mut mesh, &self.edges, edge, place, None) {
            return None;
        }
        let mut out = Vec::new();
        for face in &mesh.faces {
            let c = app_mesh::QuadMesh::corners(face);
            for k in 0..c.len() {
                let (a, b) = (c[k], c[(k + 1) % c.len()]);
                if a >= first && b >= first && a < b {
                    out.push(line(mesh.points[a as usize], mesh.points[b as usize], 2.5, tokens::ACCENT));
                }
            }
        }
        Some(out)
    }
}

impl App {
    pub fn now_tool(&self) -> Tool {
        let tool = self.tool[self.workspace as usize];
        if self.can_use(tool) { tool } else { Tool::Select }
    }

    pub fn size(&self) -> f32 {
        self.doc.as_ref().map_or(1.0, |d| d.loaded.model.size)
    }

    /// How large the area of the tool is, in the world.
    pub fn reach(&self) -> f32 {
        let part = match self.workspace {
            Workspace::Paint => self.settings.brush[0],
            _ if self.now_tool() == Tool::Move => self.settings.tweak_reach,
            _ => self.settings.reach,
        };
        part * self.size()
    }

    /// Where the pointer is on what this tool works on.
    pub fn under(&self, eye: &Eye, at: Pos2) -> Option<(Vec3, Vec3, u32)> {
        let d = self.doc.as_ref()?;
        let is_on_model = d.shaped.is_none()
            || self.workspace == Workspace::Retopo
                && (matches!(self.now_tool(), Tool::Guide | Tool::Density | Tool::Fill)
                    || matches!(self.now_tool(), Tool::Shape | Tool::Strip | Tool::Around) && self.has_under()
                    || self.show == crate::app::Show::Source);
        let ray = eye.ray(at);
        if is_on_model {
            let s = &d.loaded.model.source;
            return hit(&d.loaded.tree, |t| s.corners(t as usize), ray);
        }
        d.shaped.as_ref()?.hit(ray)
    }

    /// Finds what is under the pointer and what a press there would do. `flat`: a place on the map instead.
    pub fn point_at(&mut self, ui: &Ui, eye: Option<&Eye>, at: Pos2, flat: Option<Vec2>) {
        let tool = self.now_tool();
        let place = match (eye, flat) {
            (Some(eye), _) => self.under(eye, at),
            (None, Some(uv)) => {
                self.doc.as_ref().and_then(|d| d.shaped.as_ref()).filter(|s| !s.quick).and_then(|s| s.from_flat(uv))
            }
            _ => None,
        };
        let old = self.hover.edge;
        self.hover.at = place.map(|p| (p.0, p.1));
        self.hover.point = None;
        self.hover.element = match (tool, eye) {
            (Tool::Select, Some(eye)) if self.workspace == Workspace::Retopo => self.element_at(eye, at),
            _ => None,
        };
        match (tool, eye) {
            (Tool::Pen | Tool::Knife, Some(eye)) => self.pen_at(eye, at),
            // What he had begun with the pen is left there.
            _ => self.pen = Default::default(),
        }
        if tool != Tool::Around {
            self.waiting.clear();
        }
        let Some(shaped) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) else { return };
        match (tool, place) {
            (Tool::AddLoop | Tool::RemoveLoop | Tool::Seam, Some((p, _, t))) => {
                let Some((edge, mut along)) = shaped.edge_near(t, p) else { return };
                if ui.input(|i| i.modifiers.command) {
                    along = (along * 10.0).round() / 10.0;
                } else if (along - 0.5).abs() < 0.04 {
                    along = 0.5;
                }
                let along = along.clamp(0.05, 0.95);
                if old.is_some_and(|o| o.edge == edge && (tool != Tool::AddLoop || o.place == along)) {
                    return;
                }
                let (lines, works) = match tool {
                    Tool::AddLoop => {
                        let lines = shaped.loop_there(edge, along);
                        let works = lines.is_some();
                        (lines.unwrap_or_else(|| vec![shaped.edge_line(edge, 3.0, tokens::EDGE)]), works)
                    }
                    Tool::RemoveLoop => match steps::line(&shaped.surface.mesh, &shaped.edges, edge) {
                        Some(all) => (all.iter().map(|e| shaped.edge_line(*e, 3.0, tokens::DANGER)).collect(), true),
                        None => (vec![shaped.edge_line(edge, 3.0, tokens::EDGE)], false),
                    },
                    _ => {
                        let all = if self.settings.whole_seam {
                            app_uv::line_or_as_far(&shaped.surface.mesh, &shaped.edges, edge)
                        } else {
                            vec![edge]
                        };
                        let is_seam = shaped.surface.unwrap.is_seam.get(edge as usize) == Some(&true);
                        let color = if is_seam { tokens::DANGER } else { tokens::ACCENT };
                        (all.iter().map(|e| shaped.edge_line(*e, 3.0, color)).collect(), true)
                    }
                };
                self.hover.lines = lines;
                self.hover.edge = Some(Edge { edge, place: along, works });
            }
            (Tool::Move, Some((p, ..))) => {
                (self.hover.edge, self.hover.lines) = (None, Vec::new());
                let near = steps::nearest_point(&shaped.surface.mesh, p);
                self.hover.point = near.map(|i| shaped.surface.mesh.points[i as usize]);
            }
            _ => (self.hover.edge, self.hover.lines) = (None, Vec::new()),
        }
    }

    /// He pressed on the model or on the map.
    pub fn press(&mut self, ui: &Ui, eye: Option<&Eye>, at: Pos2, flat: Option<Vec2>) {
        let screen = at;
        self.point_at(ui, eye, at, flat);
        let place = self.hover.at.map(|p| p.0);
        match self.now_tool() {
            Tool::Select if self.workspace == Workspace::Retopo => self.select(ui, eye, at),
            Tool::Select => {}
            Tool::Pen | Tool::Knife => self.press_pen(at),
            Tool::Shape => self.press_shape(at),
            Tool::Strip | Tool::Around => self.press_strip(at),
            Tool::Guide | Tool::Density | Tool::Relax | Tool::Fill => {
                if let Some(p) = place {
                    self.hold = Hold::Line(vec![p]);
                    self.relax_live();
                }
            }
            Tool::Move => {
                if let Some(at) = self.hover.point {
                    self.hold = Hold::Point { at, by: Vec3::ZERO };
                }
            }
            Tool::AddLoop | Tool::RemoveLoop => self.press_loop(),
            Tool::Seam => self.press_seam(),
            Tool::Island => {
                self.chosen.island = place;
                if let (Some(at), Some(_)) = (place, flat) {
                    self.hold_island(at, crate::decals::Grab::Move, screen, false);
                }
            }
            Tool::Brush | Tool::Eraser => self.press_brush(ui, eye, at),
            Tool::Pick => self.press_pick(ui, eye, at),
            Tool::Decal => self.press_decal(eye, at),
        }
    }

    fn select(&mut self, ui: &Ui, eye: Option<&Eye>, at: Pos2) {
        let (Some(eye), Some(d)) = (eye, &self.doc) else { return };
        let far_from = |line: &[Vec3]| {
            let points: Vec<Pos2> = line.iter().filter_map(|p| eye.point(*p)).collect();
            points
                .windows(2)
                .map(|p| egui::Rect::from_two_pos(p[0], p[1]).expand(1.0).distance_to_pos(at))
                .fold(1e9, f32::min)
        };
        let step = d.store.get().retopo.now().rev().find(|s| match &*s.step {
            Step::Guide { line, .. } => far_from(line) < 7.0,
            Step::Density { path, .. } | Step::Relax { path, .. } => far_from(path) < 7.0,
            _ => false,
        });
        if let Some(step) = step {
            let id = step.id;
            self.picked.clear();
            self.choose_shape(Some(id), None, None);
            return;
        }
        // Text and shapes have quads of their own, and are chosen whole.
        let form = d.shaped.as_ref().and_then(|s| {
            let face = s.face(s.hit(eye.ray(at))?.2);
            d.loaded.form_of(*s.surface.mesh.part.get(face as usize)?)
        });
        if form.is_some() {
            self.picked.clear();
            self.choose_shape(None, None, form);
            return;
        }
        if !self.press_element(ui, eye, at) {
            self.hold = Hold::Box { from: at, to: at, add: ui.input(|i| i.modifiers.shift), click: None };
        }
    }

    /// Guides and density tell where automatic quads go: all of them, or those he fills in beside his own. A mesh that is
    /// used as it is has no use for them.
    pub fn can_use(&self, tool: Tool) -> bool {
        let is_for_automatic = matches!(tool, Tool::Guide | Tool::Density);
        !is_for_automatic || self.doc.as_ref().is_none_or(|d| !d.store.get().retopo.is_from_file())
    }

    fn press_loop(&mut self) {
        let is_add = self.now_tool() == Tool::AddLoop;
        let Some(Edge { edge, place, works: true }) = self.hover.edge else { return };
        let Some(shaped) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) else { return };
        let [a, b] = shaped.ends(edge);
        let (at, along) = ((a + b) / 2.0, (b - a).normalize_or_zero());
        let step = if is_add { Step::AddLoop { at, along, place } } else { Step::RemoveLoop { at, along } };
        self.do_step(if is_add { "done.add_loop" } else { "done.remove_loop" }, step, at);
        self.hover = Hover::default();
    }

    /// On the mesh itself, or, for text and shapes, as a step on top of their quads.
    fn do_step(&mut self, name: &'static str, step: Step, at: Vec3) {
        if self.is_on_form(at) { self.add_step(name, step) } else { self.step_on_mesh(name, &step, false) }
    }

    fn is_on_form(&self, at: Vec3) -> bool {
        self.doc.as_ref().is_some_and(|d| {
            let Some(s) = d.shaped.as_ref().filter(|_| !d.loaded.forms.is_empty()) else { return false };
            let face = s.surface.tree.nearest(at).map_or(0, |n| s.face(n.triangle));
            s.surface.mesh.part.get(face as usize).is_some_and(|p| *p as usize >= d.loaded.part_count)
        })
    }

    pub fn add_step(&mut self, name: &'static str, step: Step) {
        let mut id = None;
        self.edit(name, |p| id = Some(p.add_step(step)));
        self.choose_shape(id, None, None);
    }

    fn press_seam(&mut self) {
        let Some(Edge { edge, .. }) = self.hover.edge else { return };
        let Some(shaped) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) else { return };
        let is_seam = shaped.surface.unwrap.is_seam.get(edge as usize) == Some(&true);
        let mark = app_uv::mark_of(&shaped.surface.mesh, &shaped.edges, edge, !is_seam, self.settings.whole_seam);
        self.edit("done.seam", |p| {
            p.uv.marks.retain(|m| m.at.distance(mark.at) > 1e-6);
            p.uv.marks.push(mark);
        });
        self.hover = Hover::default();
    }

    // ---- held ----

    /// He moves with something in his hand. `from` is where the pointer was.
    pub fn pull(&mut self, ui: &Ui, eye: Option<&Eye>, from: Pos2, to: Pos2, flat: &dyn Fn(Pos2) -> Vec2) {
        let size = self.size();
        match std::mem::take(&mut self.hold) {
            Hold::Line(mut line) => {
                if let Some(eye) = eye {
                    let least = size * 0.004;
                    for p in between(from, to, 6.0) {
                        if let Some((p, ..)) = self.under(eye, p)
                            && line.last().is_none_or(|l| l.distance(p) > least)
                        {
                            line.push(p);
                        }
                    }
                }
                self.hold = Hold::Line(line);
                self.relax_live();
            }
            Hold::Point { at, .. } => {
                let by = eye.map_or(Vec3::ZERO, |eye| self.new_place(eye, to) - at);
                self.hold = Hold::Point { at, by };
                let step = Step::Move { at, by, radius: self.settings.tweak_reach * size };
                self.drag_step(step, at);
            }
            Hold::Island(held) => {
                self.hold = Hold::Island(self.pull_island(held, to, ui.input(|i| i.modifiers.command)));
            }
            Hold::Paint { spot, mut stroke } => {
                self.paint_along(eye, from, to, flat, &mut stroke, pressure(ui));
                self.hold = Hold::Paint { spot, stroke };
                self.last_painted = Some(to);
            }
            Hold::Lasso(mut line) => {
                if line.last().is_none_or(|l| l.distance(to) > 2.0) {
                    line.push(to);
                }
                self.hold = Hold::Lasso(line);
            }
            Hold::Mesh(held) => {
                self.hold = Hold::Mesh(held);
                if let Some(eye) = eye {
                    self.pull_mesh(eye, to, ui.input(|i| i.modifiers.command));
                }
            }
            Hold::Pen(held) => {
                self.hold = Hold::Pen(held.clone());
                if let Some(eye) = eye {
                    self.pull_pen(eye, held, to);
                }
            }
            Hold::Shape(mut held) => {
                if let Some(eye) = eye {
                    self.pull_shape(eye, &mut held, to, ui.input(|i| i.modifiers.shift));
                }
                self.hold = Hold::Shape(held);
            }
            Hold::Strip(mut held) => {
                if let Some(eye) = eye {
                    self.pull_strip(eye, &mut held, from, to);
                }
                self.hold = Hold::Strip(held);
            }
            Hold::Box { from, add, click, .. } => self.hold = Hold::Box { from, to, add, click },
            Hold::Decal(held) => {
                if let Some(eye) = eye {
                    self.pull_decal(eye, &held, to, ui.input(|i| i.modifiers.command));
                }
                self.hold = Hold::Decal(held);
            }
            other => self.hold = other,
        }
    }

    /// On the model where the pointer is, else straight across from where he looks.
    fn new_place(&self, eye: &Eye, at: Pos2) -> Vec3 {
        let ray = eye.ray(at);
        let Some(d) = &self.doc else { return Vec3::ZERO };
        let s = &d.loaded.model.source;
        if let Some((p, ..)) = hit(&d.loaded.tree, |t| s.corners(t as usize), ray) {
            return p;
        }
        let Hold::Point { at, .. } = &self.hold else {
            let far = (self.camera.now.target - ray.0).dot(ray.1);
            return ray.0 + ray.1 * far;
        };
        ray.0 + ray.1 * (*at - ray.0).dot(ray.1)
    }

    /// Shows a step while it is being made.
    fn drag_step(&mut self, step: Step, at: Vec3) {
        if !self.is_on_form(at) {
            self.step_on_mesh("done.step", &step, true);
            return;
        }
        let Some(d) = &mut self.doc else { return };
        let before = d.store.before_drag().unwrap_or(d.store.get());
        let (count, next) = (before.retopo.steps.len(), before.next_id);
        d.store.drag(|p| {
            p.retopo.steps.truncate(count);
            p.next_id = next;
            p.add_step(step);
        });
    }

    fn relax_live(&mut self) {
        if let (Hold::Line(line), Tool::Relax) = (&self.hold, self.now_tool()) {
            let Some(&at) = line.first() else { return };
            let (path, radius) = (line.clone(), self.reach());
            let step = Step::Relax { path, radius, amount: self.settings.smooth, even: true };
            self.drag_step(step, at);
        }
    }

    /// He let go.
    pub fn release(&mut self) {
        let size = self.size();
        match std::mem::take(&mut self.hold) {
            Hold::Line(line) => match self.now_tool() {
                Tool::Guide if line.len() > 1 => {
                    self.add_step("done.guide", Step::Guide { line: simple(line, size * 0.0015), firm: false });
                }
                Tool::Density => {
                    let step = Step::Density { path: line, radius: self.reach(), finer: self.settings.finer };
                    self.add_step("done.density", step);
                }
                Tool::Relax => self.end_step("done.relax"),
                Tool::Fill => {
                    let away = self.post.ctx.input(|i| i.modifiers.command);
                    self.mark_area(line, away);
                }
                _ => {}
            },
            Hold::Point { by, .. } if by != Vec3::ZERO => self.end_step("done.move"),
            Hold::Island(held) => self.release_island(&held),
            Hold::Decal(_) => self.release_decal(),
            Hold::Mesh(held) => {
                self.hold = Hold::Mesh(held);
                self.release_mesh();
            }
            Hold::Pen(held) => self.release_pen(held),
            Hold::Shape(held) => self.release_shape(*held),
            Hold::Strip(held) => self.release_strip(*held),
            Hold::Box { from, to, add, click } => {
                if let Some(eye) = self.space_eye {
                    self.end_box(&eye, from, to, add, click);
                }
            }
            Hold::Lasso(line) => {
                let held = self.post.ctx.input(|i| i.modifiers);
                self.end_lasso(held, &line);
            }
            Hold::Paint { spot, stroke } => {
                let name = match (spot.is_mask(), stroke.erase) {
                    (true, _) => "done.paint_mask",
                    (_, true) => "done.erase",
                    _ => "done.paint",
                };
                self.apply(Did::Done, name, |p| {
                    if let Some(all) = p.strokes_mut(spot) {
                        all.push(Arc::new(stroke));
                    }
                });
            }
            _ => {}
        }
    }

    fn end_step(&mut self, name: &'static str) {
        self.live = None;
        if let Some(d) = &mut self.doc {
            let count = |p: &app_project::Project| p.retopo.steps.len();
            let before = d.store.before_drag().map_or(0, |p| count(p));
            d.store.end_drag(name);
            let steps = &d.store.get().retopo.steps;
            let last = steps.last().filter(|_| steps.len() > before).map(|s| s.id);
            self.choose_shape(last, None, None);
        }
    }

    pub fn cancel(&mut self) {
        if let Hold::Size { part, start, .. } = self.hold {
            self.set_part(part, start);
        }
        self.drop_mesh();
        self.hold = Hold::None;
        if let Some(d) = &mut self.doc {
            d.store.cancel_drag();
        }
    }

    /// Changes where the island at `at` lies, on top of what was done to it before.
    pub fn place_island(p: &mut app_project::Project, shaped: &Shaped, at: Vec3, change: impl FnOnce(&mut Place)) {
        let of = |at: Vec3| shaped.surface.unwrap.island_at(&shaped.surface.mesh, at);
        let own = of(at);
        let found = p.uv.places.iter().position(|o| of(o.at) == own);
        let i = found.unwrap_or_else(|| {
            p.uv.places.push(Place { at, by: Vec2::ZERO, turn: 0.0, scale: 1.0 });
            p.uv.places.len() - 1
        });
        change(&mut p.uv.places[i]);
    }

    // ---- the brush ----

    fn press_brush(&mut self, ui: &Ui, eye: Option<&Eye>, at: Pos2) {
        if !self.engine.has_maps() || !self.is_shaped() {
            return;
        }
        let Some(project) = self.project() else { return };
        if self.hover.at.is_none() {
            return;
        }
        let layer = match self.chosen.layer.and_then(|id| project.layer(id)) {
            Some(l) => l.clone(),
            None => {
                let mut id = None;
                self.edit("done.add_layer", |p| id = p.add_layers(vec![Layer::paint()], None));
                self.choose_layer(id);
                Layer { id: id.unwrap_or(0), ..Layer::paint() }
            }
        };
        let erase = (self.now_tool() == Tool::Eraser) != ui.input(|i| i.modifiers.command);
        if !project.is_shown(layer.id) {
            self.say("eyeoff", label("note.hidden_layer").to_owned());
            return;
        }
        let spot = self.spot_to_paint(&layer);
        let Some(project) = self.project() else { return };
        let Some(layer) = project.layer(layer.id) else { return };
        let (color, erase, count) = match layer.cover(spot) {
            Some(c) => {
                if !layer.is_on(spot) {
                    self.say("eyeoff", label("note.mask_off").to_owned());
                    return;
                }
                // In the list the eraser makes it see-through again. The others have nothing below them.
                let clears = matches!(spot, Spot::Mask(_)) && self.now_tool() == Tool::Eraser;
                let grey = self.ink[usize::from(erase && !clears)];
                ([if layer.is_inverted(spot) { 1.0 - grey } else { grey }; 3], clears, c.strokes.len())
            }
            None => (self.settings.color, erase, layer.strokes.len()),
        };
        let [_, hardness, flow, grain] = self.settings.brush;
        let side = eye.map_or(Vec3::ZERO, |e| e.towards(self.hover.at.map_or(Vec3::ZERO, |p| p.0)));
        let mut stroke = Stroke {
            erase,
            color,
            radius: self.reach(),
            hardness,
            flow,
            grain,
            tip: self.settings.tip.clone(),
            seed: (project.next_id as u32).wrapping_mul(7).wrapping_add(count as u32 * 13) % 997,
            points: Vec::new(),
            side,
            mirror: self.mirror,
            within: project.selection,
            ..Stroke::default()
        };
        let start = self.last_painted.filter(|_| ui.input(|i| i.modifiers.shift)).unwrap_or(at);
        let flat_view = self.flat_now;
        let flat = move |p: Pos2| flat_view.map_or(Vec2::splat(-1.0), |f| f.uv(p));
        self.paint_along(eye, start, at, &flat, &mut stroke, pressure(ui));
        self.last_painted = Some(at);
        self.hold = Hold::Paint { spot, stroke };
    }

    /// What the brush is for now. A smart mask cannot be painted, so it gets a painted one over it.
    pub fn spot_to_paint(&mut self, layer: &Layer) -> Spot {
        if let Some(id) = self.chosen.item
            && let Some(i) = layer.masks.iter().position(|m| m.id == id && !m.is_painted())
        {
            let over = layer.masks.get(i + 1).filter(|m| m.is_painted() && m.is_on()).map(|m| m.id);
            let mut new = over.unwrap_or(0);
            if over.is_none() {
                // One step back takes both it and the stroke.
                self.apply(Did::Drag, "done.paint_mask", |p| {
                    new = p.new_id();
                    let masks = p.layer_mut(layer.id).map(|l| &mut l.masks);
                    masks.into_iter().for_each(|m| m.insert(i + 1, Mask { id: new, ..Mask::painted() }));
                });
            }
            let ink = self.ink;
            self.go_to_item(layer.id, new);
            self.ink = ink;
        }
        // Only a layer of paint can be painted itself. On the others the brush is for the mask.
        if self.chosen.mask.is_none() && layer.kind != LayerKind::Paint {
            self.chosen.item = None;
            let ink = self.ink;
            self.choose_mask(Some(Spot::Master(layer.id)));
            self.ink = ink;
        }
        self.chosen.mask.unwrap_or(Spot::Content(layer.id))
    }

    fn paint_along(
        &self,
        eye: Option<&Eye>,
        from: Pos2,
        to: Pos2,
        flat: &dyn Fn(Pos2) -> Vec2,
        stroke: &mut Stroke,
        press: f32,
    ) {
        let Some(shaped) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) else { return };
        let least = stroke.radius * 0.08;
        for p in between(from, to, 3.0) {
            let place = match eye {
                Some(eye) => shaped.hit(eye.ray(p)),
                None => shaped.from_flat(flat(p)),
            };
            let Some((at, ..)) = place else { continue };
            let far = stroke.points.last().map_or(f32::INFINITY, |l| Vec3::new(l[0], l[1], l[2]).distance(at));
            // Off one thing and onto another: nothing is painted in between.
            let step = eye.map_or(0.0, |e| e.point_size(at) * 14.0);
            let is_lifted = far.is_finite() && far > step.max(stroke.radius);
            if far > least {
                stroke.points.push([at.x, at.y, at.z, if is_lifted { -press } else { press }]);
            }
        }
    }

    /// `from`: where he pressed.
    pub fn start_sizing(&mut self, from: Pos2, part: Part) {
        if part != Part::Size && self.workspace != Workspace::Paint || !self.now_tool().has_area() {
            return;
        }
        self.hold = Hold::Size { part, start: self.part_now(part), from };
    }

    pub fn part_now(&self, part: Part) -> f32 {
        match (part, self.workspace) {
            (Part::Hardness, _) => self.settings.brush[1],
            (Part::Flow, _) => self.settings.brush[2],
            (_, Workspace::Paint) => self.settings.brush[0],
            _ if self.now_tool() == Tool::Move => self.settings.tweak_reach,
            _ => self.settings.reach,
        }
    }

    pub fn set_part(&mut self, part: Part, to: f32) {
        match (part, self.workspace) {
            (Part::Hardness, _) => self.settings.brush[1] = to.clamp(0.0, 1.0),
            (Part::Flow, _) => self.settings.brush[2] = to.clamp(0.0, 1.0),
            (_, Workspace::Paint) => self.settings.brush[0] = to.clamp(0.001, 0.5),
            _ if self.now_tool() == Tool::Move => self.settings.tweak_reach = to.clamp(0.005, 0.5),
            _ => self.settings.reach = to.clamp(0.005, 0.5),
        }
    }
}

/// How hard he presses a pen. A mouse always presses fully.
fn pressure(ui: &Ui) -> f32 {
    ui.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            egui::Event::Touch { force, .. } => *force,
            _ => None,
        })
    })
    .map_or(1.0, |f| f.clamp(0.05, 1.0))
}

/// Places from one to the other, no further apart than `step` points.
pub fn between(from: Pos2, to: Pos2, step: f32) -> impl Iterator<Item = Pos2> {
    let n = ((from.distance(to) / step).ceil() as usize).clamp(1, 160);
    (1..=n).map(move |i| from.lerp(to, i as f32 / n as f32))
}

/// Without the points that say nothing.
fn simple(line: Vec<Vec3>, near: f32) -> Vec<Vec3> {
    let (Some(&a), Some(&b)) = (line.first(), line.last()) else { return line };
    let far = |p: Vec3| steps::from_path(&[a, b], p);
    let worst = (1..line.len().saturating_sub(1)).max_by(|i, j| far(line[*i]).total_cmp(&far(line[*j])));
    match worst {
        Some(i) if far(line[i]) > near => {
            let mut out = simple(line[..=i].to_vec(), near);
            out.pop();
            out.extend(simple(line[i..].to_vec(), near));
            out
        }
        _ => vec![a, b],
    }
}
