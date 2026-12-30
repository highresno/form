//! The mesh he works on by hand, as part of the project.

use crate::others::to_text;
use crate::{Project, StepItem};
use app_mesh::{NONE, QuadMesh};
use app_retopo::Step;
use app_retopo::hand::HandMesh;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

/// The same one is always the same place in memory, so comparing takes no time.
#[derive(Clone, Debug)]
pub struct Hand(pub Arc<HandMesh>);

impl PartialEq for Hand {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Hand {
    pub fn new(mesh: HandMesh) -> Self {
        Self(Arc::new(mesh))
    }

    /// About how much room it takes.
    pub fn bytes(&self) -> usize {
        self.0.mesh.points.len() * 12 + self.0.mesh.faces.len() * 20 + self.0.uvs.len() * 32
    }
}

#[derive(Serialize, Deserialize)]
struct Written {
    points: usize,
    faces: usize,
    has_uv: bool,
    body: String,
}

impl Serialize for Hand {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let HandMesh { mesh, uvs } = &*self.0;
        let mut body = Vec::with_capacity(self.bytes());
        mesh.points.iter().flat_map(|p| p.to_array()).for_each(|x| body.extend(x.to_le_bytes()));
        mesh.faces.iter().flatten().chain(&mesh.part).for_each(|x| body.extend(x.to_le_bytes()));
        uvs.iter().flatten().flat_map(|p| p.to_array()).for_each(|x| body.extend(x.to_le_bytes()));
        let (points, faces, has_uv) = (mesh.points.len(), mesh.faces.len(), !uvs.is_empty());
        Written { points, faces, has_uv, body: to_text(&body) }.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Hand {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let w = Written::deserialize(d)?;
        read(&w).map(Self::new).ok_or_else(|| serde::de::Error::custom("a mesh is cut short"))
    }
}

/// None: it is cut short, or the numbers can not be.
fn read(w: &Written) -> Option<HandMesh> {
    let body = app_mesh::from_text(&w.body);
    let each = if w.has_uv { 13 } else { 5 };
    let count = w.points.checked_mul(3)?.checked_add(w.faces.checked_mul(each)?)?;
    if Some(body.len()) != count.checked_mul(4) {
        return None;
    }
    let mut words = body.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b));
    let mut word = || words.next().unwrap_or_default();
    let mut number = || f32::from_bits(word());
    let points: Vec<Vec3> = (0..w.points).map(|_| Vec3::new(number(), number(), number())).collect();
    let faces: Vec<[u32; 4]> = (0..w.faces).map(|_| [word(), word(), word(), word()]).collect();
    let part = (0..w.faces).map(|_| word()).collect();
    let is_right =
        |f: &[u32; 4]| f[..3].iter().all(|i| (*i as usize) < w.points) && (f[3] == NONE || (f[3] as usize) < w.points);
    if !faces.iter().all(is_right) {
        return None;
    }
    let mut number = || f32::from_bits(word());
    let mut v2 = || Vec2::new(number(), number());
    let uvs = if w.has_uv { (0..w.faces).map(|_| [v2(), v2(), v2(), v2()]).collect() } else { Vec::new() };
    Some(HandMesh { mesh: QuadMesh { points, faces, part }, uvs })
}

impl Project {
    /// The mesh he sees becomes one he works on by hand. `shown`: that mesh, with text and shapes on it from part
    /// `first` on; those keep their own quads. `uvs`: its places on the map of the file. Gives the new number of every
    /// point.
    pub fn take_in_hand(&mut self, shown: &QuadMesh, first: u32, uvs: Option<Vec<[Vec2; 4]>>) -> Vec<u32> {
        let mut hand = HandMesh { mesh: shown.clone(), uvs: uvs.unwrap_or_default() };
        let new = hand.keep_faces(|f| shown.part[f] < first);
        if hand.mesh.faces.len() < shown.faces.len() {
            self.steps_on_forms(shown, first);
        }
        (self.retopo.hand, self.retopo.by_hand) = (Some(Hand::new(hand)), true);
        new
    }

    /// What was done to text and shapes is done to them still. The rest is in the mesh already.
    fn steps_on_forms(&mut self, shown: &QuadMesh, first: u32) {
        let near = |at: Vec3, is_form: bool| {
            let own = shown.faces.iter().zip(&shown.part).filter(|(_, p)| (**p >= first) == is_form);
            let points = own.flat_map(|(f, _)| QuadMesh::corners(f));
            points.map(|i| shown.points[*i as usize].distance_squared(at)).fold(f32::INFINITY, f32::min)
        };
        let is_on_form = |s: &&StepItem| {
            let at = match &*s.step {
                Step::Guide { .. } | Step::Density { .. } => return false,
                Step::Move { at, by, .. } => Some(*at + *by),
                Step::Relax { path, .. } => path.first().copied(),
                Step::AddLoop { at, .. } | Step::RemoveLoop { at, .. } => Some(*at),
            };
            at.is_some_and(|at| near(at, true) < near(at, false))
        };
        let own: Vec<StepItem> = self.retopo.now().filter(is_on_form).cloned().collect();
        self.retopo.steps.retain(|s| !s.on_hand);
        for item in own {
            let id = self.new_id();
            self.retopo.steps.push(StepItem { id, on_hand: true, ..item });
        }
    }
}
