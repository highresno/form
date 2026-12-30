//! What new quads are laid on and beside: the model, and the mesh that is there.

use crate::fill::{Added, rims};
use crate::hand::{HandMesh, Mirror, Near, flipped};
use crate::pen::{Open, open_edges};
use app_mesh::{Bvh, NONE, QuadMesh};
use glam::Vec3;
use std::collections::HashSet;
use std::sync::Arc;

/// Triangles to land on.
pub struct Ground {
    tree: Arc<Bvh>,
    points: Arc<[Vec3]>,
    triangles: Arc<[[u32; 3]]>,
}

impl std::fmt::Debug for Ground {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} triangles", self.triangles.len())
    }
}

impl Ground {
    pub fn new(tree: Arc<Bvh>, points: &[Vec3], triangles: &[[u32; 3]]) -> Self {
        Self { tree, points: points.into(), triangles: triangles.into() }
    }

    fn of(mesh: &QuadMesh) -> Self {
        let triangles = mesh.triangles().0;
        Self::new(Arc::new(Bvh::new(&mesh.points, &triangles)), &mesh.points, &triangles)
    }

    /// The nearest place, and which way it faces.
    pub fn on(&self, p: Vec3) -> Option<(Vec3, Vec3)> {
        let near = self.tree.nearest(p)?;
        let [a, b, c] = self.corners(near.triangle as usize)?;
        Some((near.point, (b - a).cross(c - a).normalize_or_zero()))
    }

    fn corners(&self, triangle: usize) -> Option<[Vec3; 3]> {
        let t = self.triangles.get(triangle)?;
        Some([*self.points.get(t[0] as usize)?, *self.points.get(t[1] as usize)?, *self.points.get(t[2] as usize)?])
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        (0..self.triangles.len()).filter_map(|t| self.corners(t))
    }
}

/// Found once, when he presses. It holds for as long as he drags.
#[derive(Debug)]
pub struct Under {
    /// The model. None: only the mesh itself is there.
    model: Option<Ground>,
    own: Option<Ground>,
    pub(crate) rim: Vec<Open>,
    pub(crate) rims: Vec<Vec<u32>>,
}

impl Under {
    pub fn new(hand: &HandMesh, model: Option<Ground>) -> Self {
        let mesh = &hand.mesh;
        Self {
            model,
            own: (!mesh.faces.is_empty()).then(|| Ground::of(mesh)),
            rim: open_edges(mesh, &mesh.edges()),
            rims: rims(&mesh.faces),
        }
    }

    pub fn model(&self) -> Option<&Ground> {
        self.model.as_ref()
    }

    /// On the model, or without one on the mesh, and which way it faces there.
    pub(crate) fn land(&self, p: Vec3) -> (Vec3, Vec3) {
        if let Some(model) = &self.model {
            return model.on(p).unwrap_or((p, Vec3::Z));
        }
        // Beside the mesh there is nothing to land on.
        (p, self.own.as_ref().and_then(|o| o.on(p)).map_or(Vec3::Z, |n| n.1))
    }

    /// The mesh lies there already. `wide`: how long the quads are.
    pub(crate) fn is_covered(&self, p: Vec3, normal: Vec3, wide: f32) -> bool {
        let Some((at, up)) = self.own.as_ref().and_then(|o| o.on(p)) else { return false };
        let d = p - at;
        let high = d.dot(up);
        up.dot(normal) > 0.0 && high.abs() < wide * 0.8 && (d - up * high).length() < wide * 0.04
    }
}

/// The same behind every mirror, sewn together where it stands on one.
pub(crate) fn on_all_sides(mut added: Added, mesh: &QuadMesh, mirrors: &[Mirror], near: f32) -> Added {
    let count = mesh.points.len();
    let key = |f: &[u32]| {
        let mut own: Vec<u32> = f.iter().copied().filter(|i| *i != NONE).collect();
        own.sort_unstable();
        own
    };
    for &mirror in mirrors {
        let mut all = QuadMesh { points: mesh.points.clone(), ..QuadMesh::default() };
        all.points.extend(&added.points);
        let find = Near::new(&all, near);
        let mut there: HashSet<Vec<u32>> = mesh.faces.iter().chain(&added.faces).map(|f| key(f)).collect();
        let mut twin = std::collections::HashMap::new();
        for f in added.faces.clone().iter().zip(added.part.clone()) {
            let mut own: Vec<u32> = Vec::with_capacity(4);
            for &i in QuadMesh::corners(f.0).iter().rev() {
                own.push(*twin.entry(i).or_insert_with(|| {
                    let p = flipped(all.points[i as usize], mirror);
                    find.at(p).unwrap_or_else(|| {
                        added.points.push(p);
                        (count + added.points.len() - 1) as u32
                    })
                }));
            }
            if there.insert(key(&own)) {
                own.resize(4, NONE);
                added.faces.push([own[0], own[1], own[2], own[3]]);
                added.part.push(f.1);
            }
        }
    }
    added
}

/// A line that is walked along.
#[derive(Clone, Debug)]
pub(crate) struct Curve {
    points: Vec<Vec3>,
    /// How far along each point is, and at last the whole length.
    far: Vec<f32>,
    pub is_round: bool,
}

impl Curve {
    pub fn new(points: Vec<Vec3>, is_round: bool) -> Self {
        let n = points.len();
        let mut far = vec![0.0];
        let count = if is_round { n } else { n.saturating_sub(1) };
        for i in 0..count {
            far.push(far[i] + points[i].distance(points[(i + 1) % n]));
        }
        Self { points, far, is_round }
    }

    pub fn long(&self) -> f32 {
        self.far.last().copied().unwrap_or(0.0)
    }

    pub fn far_of(&self, point: usize) -> f32 {
        self.far.get(point).copied().unwrap_or(0.0)
    }

    pub fn at(&self, far: f32) -> Vec3 {
        let long = self.long();
        let far = if self.is_round { far.rem_euclid(long.max(1e-12)) } else { far.clamp(0.0, long) };
        let n = self.points.len();
        let i = self.far.partition_point(|f| *f <= far).clamp(1, self.far.len().max(2) - 1);
        let (Some(a), Some(b)) = (self.far.get(i - 1), self.far.get(i)) else {
            return self.points.first().copied().unwrap_or_default();
        };
        self.points[i - 1].lerp(self.points[i % n], ((far - a) / (b - a).max(1e-12)).clamp(0.0, 1.0))
    }

    /// With places as far from each other as `step`, or a little less.
    pub fn even(&self, step: f32) -> Self {
        let n = ((self.long() / step.max(1e-9)).ceil() as usize).clamp(2, 4000);
        let last = if self.is_round { n } else { n + 1 };
        Self::new((0..last).map(|i| self.at(self.long() * i as f32 / n as f32)).collect(), self.is_round)
    }

    /// Without the shaking of his hand. The ends stay.
    pub fn calm(self, rounds: usize) -> Self {
        let mut points = self.points;
        let n = points.len();
        for _ in 0..rounds {
            let old = points.clone();
            for i in 0..n {
                if self.is_round || i > 0 && i + 1 < n {
                    points[i] = old[i] * 0.5 + (old[(i + n - 1) % n] + old[(i + 1) % n]) * 0.25;
                }
            }
        }
        Self::new(points, self.is_round)
    }

    pub fn points(&self) -> &[Vec3] {
        &self.points
    }
}
