//! The islands of the flat map in his hand: moved, turned and scaled, and shown on their way.

use crate::app::{App, Workspace};
use crate::decals::Grab;
use crate::tools::{Hold, Tool, line};
use app_engine::Line;
use app_mesh::NONE;
use app_ui_kit::tokens;
use egui::{Key, Modifiers, PointerButton, Pos2, Ui};
use glam::{Vec2, Vec3};

/// An island he has taken hold of, and what has been done to it since. V goes up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    /// A place on the model that is on it.
    pub at: Vec3,
    pub grab: Grab,
    pub from: Pos2,
    pub by_key: bool,
    /// What it is turned and scaled around.
    mid: Vec2,
    by: Vec2,
    turn: f32,
    scale: f32,
}

impl Held {
    fn moved(&self, p: Vec2) -> Vec2 {
        Vec2::from_angle(self.turn.to_radians()).rotate(p - self.mid) * self.scale + self.mid + self.by
    }

    fn is_changed(&self) -> bool {
        self.by != Vec2::ZERO || self.turn != 0.0 || self.scale != 1.0
    }
}

impl App {
    /// Every place of the island on the map.
    fn on_map(&self, island: u32) -> Vec<Vec2> {
        let Some(shaped) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) else { return Vec::new() };
        let (unwrap, mesh) = (&shaped.surface.unwrap, &shaped.surface.mesh);
        let Some(island) = unwrap.islands.get(island as usize) else { return Vec::new() };
        let corners = |f: u32| (0..app_mesh::QuadMesh::corners(&mesh.faces[f as usize]).len()).map(move |k| (f, k));
        island.faces.iter().flat_map(|f| corners(*f)).map(|(f, k)| unwrap.at[f as usize][k]).collect()
    }

    /// How much the chosen one is turned already.
    fn turned(&self, island: u32) -> f32 {
        let Some(d) = &self.doc else { return 0.0 };
        let Some(shaped) = &d.shaped else { return 0.0 };
        let of = |at: Vec3| shaped.surface.unwrap.island_at(&shaped.surface.mesh, at);
        d.store.get().uv.places.iter().find(|p| of(p.at) == Some(island)).map_or(0.0, |p| p.turn)
    }

    pub fn hold_island(&mut self, at: Vec3, grab: Grab, from: Pos2, by_key: bool) {
        let Some(island) = self.island_now() else { return };
        // The box it had before it was turned is what it turns in.
        let turn = Vec2::from_angle(self.turned(island).to_radians());
        let back = Vec2::new(turn.x, -turn.y);
        let [low, high] = around(self.on_map(island).into_iter().map(|p| back.rotate(p)));
        let mid = turn.rotate((low + high) / 2.0);
        self.hold_flat = true;
        self.hold = Hold::Island(Held { at, grab, from, by_key, mid, by: Vec2::ZERO, turn: 0.0, scale: 1.0 });
    }

    /// G, R and S, as in Blender: it follows the mouse until he presses.
    pub fn island_keys(&mut self, ui: &Ui) {
        if self.workspace != Workspace::Uv || self.flat_now.is_none() {
            return;
        }
        let Some(at) = self.chosen.island.filter(|_| self.island_now().is_some()) else { return };
        for (key, grab) in [(Key::G, Grab::Move), (Key::S, Grab::Size), (Key::R, Grab::Turn)] {
            if self.hold.is_none()
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, key))
                && let Some(from) = ui.input(|i| i.pointer.latest_pos())
            {
                self.tool[Workspace::Uv as usize] = Tool::Island;
                self.hold_island(at, grab, from, true);
            }
        }
    }

    pub fn pull_island(&self, held: Held, to: Pos2, snap: bool) -> Held {
        let Some(flat) = self.flat_now else { return held };
        let mid = flat.screen(Vec2::new(held.mid.x, 1.0 - held.mid.y));
        let (a, b) = (held.from - mid, to - mid);
        match held.grab {
            Grab::Turn => {
                let turn = (a.angle() - b.angle()).to_degrees();
                Held { turn: if snap { (turn / 15.0).round() * 15.0 } else { turn }, ..held }
            }
            Grab::Size | Grab::Long | Grab::Wide | Grab::Tall | Grab::Draw { .. } => {
                let scale = (b.length() / a.length().max(4.0)).clamp(0.05, 20.0);
                Held { scale: if snap { (scale * 10.0).round().max(1.0) / 10.0 } else { scale }, ..held }
            }
            Grab::Move => {
                let by = (to - held.from) / flat.wide;
                Held { by: Vec2::new(by.x, -by.y), ..held }
            }
        }
    }

    pub fn carry_island(&mut self, ui: &Ui) {
        let Hold::Island(held) = self.hold else { return };
        if !held.by_key {
            return;
        }
        let (at, stop, done, snap) = ui.input(|i| {
            let stop = i.key_pressed(Key::Escape) || i.pointer.button_pressed(PointerButton::Secondary);
            let done = i.pointer.button_pressed(PointerButton::Primary) || i.key_pressed(Key::Enter);
            (i.pointer.latest_pos(), stop, done, i.modifiers.command)
        });
        if stop {
            self.cancel();
            return;
        }
        let held = at.map_or(held, |at| self.pull_island(held, at, snap));
        self.hold = Hold::Island(held);
        if done {
            self.release_island(&held);
            self.hold = Hold::Swallow;
        }
    }

    pub fn release_island(&mut self, held: &Held) {
        if !held.is_changed() {
            return;
        }
        self.chosen.island = Some(held.at);
        self.change_island(|o| {
            o.by += held.by;
            o.turn = (o.turn + held.turn + 180.0).rem_euclid(360.0) - 180.0;
            o.scale = (o.scale * held.scale).clamp(0.1, 3.0);
        });
    }

    /// Changes where the chosen one lies.
    pub fn change_island(&mut self, change: impl FnOnce(&mut app_uv::Place)) {
        let Some(at) = self.chosen.island else { return };
        let Some(d) = &mut self.doc else { return };
        let Some(shaped) = &d.shaped else { return };
        d.store.edit("done.island", |p| Self::place_island(p, shaped, at, change));
    }

    /// The box around the chosen one on the map, V down.
    pub fn island_box(&self) -> Option<[Vec2; 2]> {
        let all = self.on_map(self.island_now()?);
        (!all.is_empty()).then(|| around(all.into_iter().map(|p| Vec2::new(p.x, 1.0 - p.y))))
    }

    /// The island that is chosen, and where it is on its way to. Also the edge under the pointer.
    pub fn island_lines(&self, to: &mut Vec<Line>) {
        let Some(shaped) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) else { return };
        if self.workspace != Workspace::Uv || shaped.quick {
            return;
        }
        let unwrap = &shaped.surface.unwrap;
        let mesh = &shaped.surface.mesh;
        let flat = |p: Vec2| Vec3::new(p.x, 1.0 - p.y, 0.0);
        let at = |f: usize, k: usize| unwrap.at[f][k];
        if let Some(edge) = self.hover.edge {
            for f in shaped.edges.faces[edge.edge as usize].into_iter().filter(|f| *f != NONE) {
                let n = app_mesh::QuadMesh::corners(&mesh.faces[f as usize]).len();
                for k in (0..n).filter(|k| shaped.edges.of_face[f as usize][*k] == edge.edge) {
                    let ends = [k, (k + 1) % n].map(|k| flat(at(f as usize, k)));
                    to.push(line(ends[0], ends[1], 3.0, tokens::ACCENT));
                }
            }
        }
        let Some(island) = self.island_now().and_then(|i| unwrap.islands.get(i as usize)) else { return };
        let held = if let Hold::Island(held) = self.hold { Some(held) } else { None };
        let place = |p: Vec2| flat(held.map_or(p, |h| h.moved(p)));
        for &f in &island.faces {
            let n = app_mesh::QuadMesh::corners(&mesh.faces[f as usize]).len();
            for k in 0..n {
                let e = shaped.edges.of_face[f as usize][k];
                if shaped.edges.faces[e as usize][1] == NONE || unwrap.is_seam.get(e as usize) == Some(&true) {
                    let ends = [k, (k + 1) % n].map(|k| place(at(f as usize, k)));
                    to.push(line(ends[0], ends[1], 2.0, tokens::ACCENT));
                }
            }
        }
    }
}

fn around(all: impl Iterator<Item = Vec2>) -> [Vec2; 2] {
    all.fold([Vec2::INFINITY, Vec2::NEG_INFINITY], |[a, b], p| [a.min(p), b.max(p)])
}
