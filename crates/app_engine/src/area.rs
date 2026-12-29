//! Parts of the surface as pictures in the flat map, made from the places on the model that they are kept as.

use crate::gpu::{Give, Pass};
use crate::{Engine, GpuNode, GpuTriangle, Tex};
use app_mesh::Bvh;
use app_project::{How, Layer, Mask, Piece, Project, Spot};
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use wgpu::TextureFormat as F;

/// How many are kept that are not the chosen one.
const KEPT: usize = 4;

#[derive(Default)]
pub struct Areas {
    all: HashMap<u64, Tex>,
    /// What he has chosen, and its number.
    pub shown: Option<(u64, Tex)>,
}

/// How far from the quads a surface is looked for, in the world where the model is two large.
const NEAR: f32 = 0.006;
/// Quads that were chosen before the retopo was changed lie a little beside the new ones.
const NEAR_FACES: f32 = 0.02;

impl Engine {
    /// The picture of an area. None: it is no longer there, and holds nothing back.
    pub(crate) fn area(&mut self, project: &Project, id: Option<u64>) -> Option<Tex> {
        let id = id?;
        if let Some((_, t)) = self.areas.shown.as_ref().filter(|(shown, _)| *shown == id) {
            return Some(t.clone());
        }
        if let Some(t) = self.areas.all.get(&id) {
            return Some(t.clone());
        }
        let area = project.areas.get(&id)?.clone();
        let n = self.maps.as_ref()?.size;
        let mut now = self.black.clone();
        for step in &area.steps {
            let to = self.gpu.square(n, F::R8Unorm);
            match step {
                None => self.area_pass(&to, &now, [2.0, 0.0, 0.0, 0.0], None, &[], None, None),
                Some((how, piece)) => self.lay_piece(project, &to, &now, *how, piece),
            }
            now = to;
        }
        if now.texture.width() == 1 {
            return None;
        }
        if self.areas.all.len() >= KEPT {
            self.areas.all.clear();
        }
        self.areas.all.insert(id, now.clone());
        Some(now)
    }

    fn lay_piece(&mut self, project: &Project, to: &Tex, now: &Tex, how: How, piece: &Piece) {
        let Some(ground) = self.ground.clone() else { return };
        let how = if how == How::Take { 1.0 } else { 0.0 };
        match piece {
            Piece::All => self.area_pass(to, now, [how, 0.0, 0.0, 0.0], None, &[], None, None),
            Piece::Surface(rows) => {
                let mut is_in = vec![false; ground.order.len()];
                for [first, count] in rows {
                    let (first, end) = (*first as usize, (*first as usize).saturating_add(*count as usize));
                    is_in.get_mut(first..end).into_iter().for_each(|r| r.fill(true));
                }
                let mut bits = vec![0u32; ground.order.len() / 32 + 1];
                for (i, _) in ground.order.iter().enumerate().filter(|(_, t)| is_in.get(**t as usize) == Some(&true)) {
                    bits[i / 32] |= 1 << (i % 32);
                }
                self.area_pass(to, now, [how, 1.0, 0.0, NEAR], None, &bits, None, None);
            }
            Piece::Faces(faces) => {
                let points: Vec<Vec3> = faces.iter().flatten().map(|p| ground.fit.point(*p)).collect();
                let triangles: Vec<[u32; 3]> = (0..faces.len() as u32).map(|i| [i * 3, i * 3 + 1, i * 3 + 2]).collect();
                let tree = Bvh::new(&points, &triangles);
                let nodes: Vec<GpuNode> = tree
                    .nodes
                    .iter()
                    .map(|n| GpuNode { low: n.low, first: n.first, high: n.high, count: n.count })
                    .collect();
                let list: Vec<GpuTriangle> = tree
                    .order
                    .iter()
                    .map(|t| {
                        let [a, b, c] = triangles[*t as usize].map(|i| points[i as usize].into());
                        GpuTriangle { a, part: 0, b, na: 0, c, nb: 0, nc: 0, rest: [0; 3] }
                    })
                    .collect();
                let own = [self.gpu.list(&nodes), self.gpu.list(&list)];
                self.area_pass(to, now, [how, 2.0, 0.0, NEAR_FACES], None, &[], Some(&own), None);
            }
            Piece::Lasso { clip, eye, line } => {
                let fit = ground.fit;
                let clip = *clip * Mat4::from_translation(fit.middle) * Mat4::from_scale(Vec3::splat(1.0 / fit.scale));
                let at = if eye.w > 0.5 { fit.point(eye.truncate()) } else { eye.truncate() };
                let bits: Vec<u32> = line.iter().flat_map(|p| [p.x.to_bits(), p.y.to_bits()]).collect();
                let view = (clip, at.extend(eye.w));
                self.area_pass(to, now, [how, 3.0, bits.len() as f32, NEAR], Some(view), &bits, None, None);
            }
            Piece::Mask(mask) => {
                let given = self.mask_alone(project, mask).unwrap_or_else(|| self.white.clone());
                self.area_pass(to, now, [how, 4.0, 0.0, 0.0], None, &[], None, Some(&given));
            }
        }
    }

    /// One mask as a picture, without any layer. White where it hides nothing.
    fn mask_alone(&mut self, project: &Project, mask: &Mask) -> Option<Tex> {
        if !mask.is_painted() {
            return self.mask_picture(mask, None);
        }
        // Most often it is painted somewhere already.
        let ready = self.painted.values().find(|p| p.is_of(&mask.cover)).map(|p| p.tex.clone());
        let painted = ready.or_else(|| {
            let spot = Spot::Mask(u64::MAX);
            let layer = Layer { masks: vec![Mask { id: u64::MAX, ..mask.clone() }], ..Layer::default() };
            let alone = Project { layers: vec![layer], areas: project.areas.clone(), ..Project::default() };
            let (kept, live) = (std::mem::take(&mut self.painted), self.live.take());
            while self.bring_strokes(&alone, None) {}
            let own = std::mem::replace(&mut self.painted, kept).remove(&spot);
            self.live = live;
            own.map(|p| p.tex)
        });
        self.mask_picture(mask, painted)
    }

    #[allow(clippy::too_many_arguments)]
    fn area_pass(
        &self,
        to: &Tex,
        now: &Tex,
        how: [f32; 4],
        view: Option<(Mat4, glam::Vec4)>,
        list: &[u32],
        own: Option<&[wgpu::Buffer; 2]>,
        given: Option<&Tex>,
    ) {
        let (Some(maps), Some(ground)) = (&self.maps, &self.ground) else { return };
        let mut numbers = [0.0f32; 24];
        if let Some((clip, eye)) = view {
            numbers[..16].copy_from_slice(&clip.to_cols_array());
            numbers[16..20].copy_from_slice(&eye.to_array());
        }
        numbers[20..].copy_from_slice(&how);
        let nothing = [0u32; 2];
        let list = self.gpu.list(if list.is_empty() { &nothing } else { list });
        let [nodes, triangles] = own.map_or([&ground.nodes, &ground.triangles], |[a, b]| [a, b]);
        // `now` may be one pixel large. Outside a picture nothing is read, which is what it stands for.
        let mut e = self.gpu.begin();
        let pass: &Pass = &self.p.area;
        self.gpu.run(
            &mut e,
            pass,
            &[&to.view],
            &[
                Give::Numbers(&numbers),
                Give::List(nodes),
                Give::List(triangles),
                Give::List(&list),
                Give::Picture(&maps.normal.view),
                Give::Picture(&maps.place.view),
                Give::Picture(&now.view),
                Give::Picture(&given.unwrap_or(&self.white).view),
            ],
        );
        self.gpu.end(e);
    }

    /// The outline of what he has chosen follows the project. True: it is another than before.
    pub(crate) fn bring_selection(&mut self, project: &Project) -> bool {
        let id = project.selection.filter(|id| project.areas.contains_key(id));
        if self.areas.shown.as_ref().map(|(id, _)| *id) == id {
            return false;
        }
        let new = self.area(project, id);
        self.areas.shown = id.zip(new);
        true
    }
}
