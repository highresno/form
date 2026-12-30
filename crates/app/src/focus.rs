//! F: what is chosen fills the view he points at, else all of it.

use crate::app::{App, Workspace};
use app_retopo::steps::Step;
use egui::{Pos2, Ui};
use glam::Vec3;

/// How much of the flat view what is shown there takes.
const FILL: f32 = 0.85;

impl App {
    /// `all`: the whole model and the whole map, whatever is chosen.
    pub fn frame(&mut self, all: bool) {
        if all {
            self.flat = None;
            self.frame_model();
            return;
        }
        if self.over_flat {
            let Some(rect) = self.flat_now.map(|f| f.rect) else { return };
            self.flat = self.island_box().filter(|_| self.workspace == Workspace::Uv).map(|[low, high]| {
                let (mid, size) = ((low + high) / 2.0, (high - low).max(glam::Vec2::splat(1e-3)));
                let wide = (rect.width() / size.x).min(rect.height() / size.y) * FILL;
                (egui::vec2(mid.x, mid.y), wide.clamp(40.0, 60_000.0))
            });
            return;
        }
        match self.chosen_bounds() {
            Some(bounds) => self.camera.frame(bounds),
            None => self.frame_model(),
        }
    }

    fn frame_model(&mut self) {
        if let Some(d) = &self.doc {
            self.camera.frame(d.loaded.model.source.bounds());
        }
    }

    /// Around what is chosen, on the model.
    fn chosen_bounds(&self) -> Option<[Vec3; 2]> {
        let d = self.doc.as_ref()?;
        let (source, size) = (&d.loaded.model.source, d.loaded.model.size);
        let (points, more): (Vec<Vec3>, f32) = match self.workspace {
            Workspace::Retopo if !self.picked.is_empty() => (self.picked_points(), size * 0.03),
            Workspace::Retopo => {
                if let Some(id) = self.chosen.step {
                    let step = d.store.get().retopo.steps.iter().find(|s| s.id == id)?;
                    match &*step.step {
                        Step::Guide { line, .. } => (line.clone(), size * 0.03),
                        Step::Density { path, radius, .. } | Step::Relax { path, radius, .. } => {
                            (path.clone(), *radius)
                        }
                        Step::Move { at, by, radius } => (vec![*at, *at + *by], radius.max(size * 0.08)),
                        Step::AddLoop { at, .. } | Step::RemoveLoop { at, .. } => (vec![*at], size * 0.15),
                    }
                } else if let Some(id) = self.chosen.form {
                    let own = source.parts.iter().enumerate().filter(|(i, _)| d.loaded.form_of(*i as u32) == Some(id));
                    let all = own.flat_map(|(_, p)| p.first..p.first + p.count);
                    (all.flat_map(|t| source.corners(t as usize)).collect(), 0.0)
                } else {
                    let part = source.parts.get(self.chosen.part? as usize)?;
                    let all = part.first..part.first + part.count;
                    (all.flat_map(|t| source.corners(t as usize)).collect(), 0.0)
                }
            }
            Workspace::Uv => {
                let shaped = d.shaped.as_ref()?;
                let island = shaped.surface.unwrap.islands.get(self.island_now()? as usize)?;
                let mesh = &shaped.surface.mesh;
                let corners = island.faces.iter().flat_map(|f| app_mesh::QuadMesh::corners(&mesh.faces[*f as usize]));
                (corners.map(|i| mesh.points[*i as usize]).collect(), 0.0)
            }
            Workspace::Bake => return None,
            Workspace::Paint => {
                let (_, decal) = self.chosen_decal()?;
                let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
                (corners.map(|(x, y)| decal.point(x, y)).to_vec(), decal.size * 0.3)
            }
        };
        if points.is_empty() {
            return None;
        }
        let [low, high] =
            points.into_iter().fold([Vec3::INFINITY, Vec3::NEG_INFINITY], |[a, b], p| [a.min(p), b.max(p)]);
        Some([low - more, high + more])
    }

    /// Where the pointer is, or where it was when he began to change the size of the brush.
    pub fn held_at(&self, ui: &Ui) -> Option<Pos2> {
        match self.hold {
            crate::tools::Hold::Size { from, .. } => Some(from),
            _ => ui.input(|i| i.pointer.latest_pos()),
        }
    }
}
