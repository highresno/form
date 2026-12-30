//! Shapes on the model: he drags a circle, a rectangle or a ring, or draws an outline that is filled. The mesh opens for it
//! and joins while he drags.

use crate::app::App;
use crate::camera::Eye;
use crate::tools::Hold;
use app_labels::label;
use app_retopo::hand::{HandMesh, near_of};
use app_retopo::shape::{Laid, Shape, ShapeKind};
use app_ui_kit::{Pick, Spec, dropdown, icon_button, value_small};
use egui::{Pos2, Ui};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Shorter than this is a tap.
const TAP: f32 = 4.0;

pub const KINDS: [(ShapeKind, &str, &str); 4] = [
    (ShapeKind::Circle, "circle", "shape.circle"),
    (ShapeKind::Rectangle, "rectangle", "shape.rectangle"),
    (ShapeKind::Ring, "ring", "shape.ring"),
    (ShapeKind::Free, "lasso", "shape.free"),
];

/// What the next one is like.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShapeLook {
    /// Its place in `KINDS`.
    pub kind: usize,
    pub count: f32,
    pub band: f32,
    pub loops: bool,
}

impl Default for ShapeLook {
    fn default() -> Self {
        Self { kind: 0, count: 16.0, band: 0.3, loops: false }
    }
}

#[derive(Clone, Debug)]
pub struct ShapeHold {
    from: Pos2,
    /// Where he pressed, and which way it faces there.
    at: Vec3,
    normal: Vec3,
    across: Vec3,
    part: u32,
    /// The mesh before it, from when he began to move.
    base: Option<Arc<HandMesh>>,
    line: Vec<Vec3>,
    laid: Option<Laid>,
}

impl PartialEq for ShapeHold {
    fn eq(&self, other: &Self) -> bool {
        self.from == other.from && self.at == other.at
    }
}

impl ShapeHold {
    pub fn line(&self) -> &[Vec3] {
        &self.line
    }
}

impl App {
    fn shape_kind(&self) -> ShapeKind {
        KINDS.get(self.settings.shape.kind).map_or(ShapeKind::Circle, |k| k.0)
    }

    /// Along the nearest edge of the mesh there, else along the model as it stands.
    fn way_across(&self, at: Vec3, normal: Vec3) -> Vec3 {
        let flat = |d: Vec3| (d - normal * d.dot(normal)).normalize_or_zero();
        let near = self.topo.as_ref().zip(self.work_mesh()).and_then(|(topo, mesh)| {
            let far = |e: &&[u32; 2]| {
                let [a, b] = e.map(|i| mesh.points[i as usize]);
                (((a + b) / 2.0).distance(at), a.distance(b))
            };
            let e = topo.edges.ends.iter().min_by(|a, b| far(a).0.total_cmp(&far(b).0))?;
            let (away, long) = far(&e);
            (away < long * 1.5).then(|| flat(mesh.points[e[1] as usize] - mesh.points[e[0] as usize]))
        });
        // Of the ways an edge can be followed, the one that goes most to the side.
        let side = [Vec3::X, Vec3::Y, Vec3::Z].map(flat).into_iter().max_by(|a, b| {
            let of = |d: &Vec3| d.length() * (1.0 - d.z.abs() * 0.5);
            of(a).total_cmp(&of(b))
        });
        let side = side.unwrap_or(Vec3::X);
        match near.filter(|d| *d != Vec3::ZERO) {
            Some(d) => {
                let other = normal.cross(d);
                let own = if d.dot(side).abs() >= other.dot(side).abs() { d } else { other };
                own * own.dot(side).signum()
            }
            None => side,
        }
    }

    pub fn press_shape(&mut self, at: Pos2) {
        self.picked.clear();
        self.choose_shape(None, None, None);
        let Some((p, normal)) = self.hover.at.filter(|_| self.is_in_step()) else { return };
        self.topo();
        // A scan is rough: what counts is how it lies around there.
        let eye = self.space_eye;
        let normal = eye.map_or(normal, |eye| self.even_normal(&eye, at, normal));
        let hold = ShapeHold {
            from: at,
            at: p,
            normal,
            across: self.way_across(p, normal),
            part: self.part_at(p),
            base: None,
            line: vec![p],
            laid: None,
        };
        self.hold = Hold::Shape(Box::new(hold));
    }

    fn even_normal(&self, eye: &Eye, at: Pos2, normal: Vec3) -> Vec3 {
        let around = (0..8).filter_map(|i| {
            let turn = egui::Vec2::angled(std::f32::consts::TAU * i as f32 / 8.0) * 5.0;
            self.under(eye, at + turn).map(|p| p.1).filter(|n| n.dot(normal) > 0.5)
        });
        (around.sum::<Vec3>() + normal).normalize_or(normal)
    }

    /// Where the pointer is on the plane the shape lies in, when it is beside the model.
    fn shape_place(&self, eye: &Eye, held: &ShapeHold, to: Pos2) -> Option<Vec3> {
        if let Some((p, ..)) = self.under(eye, to) {
            return Some(p);
        }
        let (from, along) = eye.ray(to);
        let far = (held.at - from).dot(held.normal) / along.dot(held.normal);
        (far.is_finite() && far > 0.0).then(|| from + along * far)
    }

    pub fn pull_shape(&mut self, eye: &Eye, held: &mut ShapeHold, to: Pos2, is_even: bool) {
        if held.base.is_none() {
            if to.distance(held.from) < TAP || self.take_in_hand().is_none() {
                return;
            }
            held.base = self.hand();
        }
        let Some(place) = self.shape_place(eye, held, to) else { return };
        if self.shape_kind() == ShapeKind::Free {
            if held.line.last().is_none_or(|l| l.distance(place) > self.size() * 0.003) {
                held.line.push(place);
            }
            return;
        }
        self.lay_shape(held, place, is_even);
    }

    fn lay_shape(&mut self, held: &mut ShapeHold, place: Vec3, is_even: bool) {
        let (Some(base), Some(d)) = (&held.base, &self.doc) else { return };
        let look = &self.settings.shape;
        let kind = self.shape_kind();
        let way = place - held.at;
        let way = way - held.normal * way.dot(held.normal);
        let (mut center, mut half) = (held.at, [way.length(); 2]);
        if kind == ShapeKind::Rectangle {
            let up = held.normal.cross(held.across);
            let (mut x, mut y) = (way.dot(held.across), way.dot(up));
            if is_even {
                let most = x.abs().max(y.abs());
                (x, y) = (most.copysign(x), most.copysign(y));
            }
            center += (held.across * x + up * y) / 2.0;
            half = [x.abs() / 2.0, y.abs() / 2.0];
        }
        if kind == ShapeKind::Free {
            center = held.line.iter().sum::<Vec3>() / held.line.len().max(1) as f32;
            half = [held.line.iter().map(|p| p.distance(center)).fold(0.0, f32::max); 2];
        }
        if half[0].min(half[1]) < self.size() * 0.002 {
            return;
        }
        let shape = Shape {
            kind,
            center,
            normal: held.normal,
            across: held.across,
            half,
            line: held.line.clone(),
            band: look.band,
            loops: look.loops,
            count: look.count as u32,
            part: held.part,
        };
        let ground = d.loaded.tree.clone();
        let ground = self.has_under().then_some(&*ground);
        let mut mesh = (**base).clone();
        let quad = self.quad_long() * self.size();
        // Where the model ends it stays as large as it could be.
        if let Some(laid) = shape.lay(&mut mesh, ground, &self.mirrors_now(), near_of(self.size()), quad) {
            held.laid = Some(laid);
            self.put_hand(mesh);
        }
    }

    pub fn release_shape(&mut self, mut held: ShapeHold) {
        if held.base.is_none() {
            return;
        }
        if self.shape_kind() == ShapeKind::Free && held.line.len() > 5 {
            // The way it lies as a whole, and not only where he began.
            let middle = held.line.iter().sum::<Vec3>() / held.line.len() as f32;
            let n = held.line.len();
            let turn: Vec3 =
                (0..n).map(|i| (held.line[i] - middle).cross(held.line[(i + 1) % n] - middle)).sum::<Vec3>();
            let own = turn.normalize_or(held.normal);
            held.normal = if own.dot(held.normal) < 0.0 { -own } else { own };
            self.lay_shape(&mut held, middle, false);
        }
        let Some(d) = &mut self.doc else { return };
        if held.laid.is_some() {
            d.store.end_drag("done.shape");
        } else {
            d.store.cancel_drag();
            self.say_choose("note.no_room");
        }
        self.hover = Default::default();
    }

    pub fn shape_bar(&mut self, ui: &mut Ui) {
        let all = KINDS.map(|(_, icon, code)| (icon, label(code)));
        let picks: [Pick<usize>; 4] =
            std::array::from_fn(|i| Pick { value: i, icon: Some(all[i].0), words: all[i].1.to_owned() });
        if let Some(kind) = dropdown(ui, None, "shape", &picks, &self.settings.shape.kind) {
            self.settings.shape.kind = kind;
        }
        let kind = self.shape_kind();
        let look = &mut self.settings.shape;
        value_small(ui, label("shape.count"), &mut look.count, Spec::whole(8.0, 96.0, 16.0));
        look.count = (look.count / 2.0).round() * 2.0;
        if kind == ShapeKind::Ring {
            value_small(ui, label("shape.band"), &mut look.band, Spec::new(0.05, 0.9, 0.3).percent());
        }
        if icon_button(ui, "loops", label("shape.loops"), look.loops, true).clicked() {
            look.loops = !look.loops;
        }
    }
}
