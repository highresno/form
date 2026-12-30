//! All that he has made: the model, how it is laid over with quads, its map, its baking and its layers. It changes
//! through `Store` and nowhere else, so that everything can be undone.

mod area;
mod decal;
mod file;
mod form;
mod hand;
mod layers;
mod order;
mod others;
mod own;
mod presets;
mod recipe;
mod shape;
mod store;

pub use area::{Area, How, Piece, Sides};
pub use decal::Decal;
pub use file::{FileError, open, save};
pub use form::{Form, FormMemory, FormPart, Outline, What, with_forms};
pub use hand::Hand;
pub use layers::*;
pub use order::Where;
pub use others::{Given, MapKind, Other, Others, Picture, Pixels, in_parts_of, lie_together};
pub use own::OwnRecipe;
pub use presets::{Preset, Shelf, shelf};
pub use recipe::read_recipe;
pub use shape::{Laying, Shape, Surface, file_places, lay_part, mirrors};
pub use store::Store;

use app_mesh::{QuadMesh, Source};
use app_retopo::Step;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A step with a number that stays, so that the list knows it again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepItem {
    pub id: u64,
    pub on: bool,
    pub step: Arc<Step>,
    /// Made on the mesh the model came with, not on automatic quads. It works on that one only.
    #[serde(default)]
    pub on_own: bool,
    /// Made on text or a shape that stands beside a mesh he works on by hand.
    #[serde(default, skip_serializing_if = "is_no")]
    pub on_hand: bool,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_no(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Retopo {
    pub settings: app_retopo::Settings,
    pub mirror: [bool; 3],
    pub steps: Vec<StepItem>,
    /// Finer or coarser parts, by number.
    pub finer: BTreeMap<u32, f32>,
    /// Parts that stay as they are, whatever is changed.
    pub locked: BTreeMap<u32, Arc<QuadMesh>>,
    /// The model as it came is used as it is.
    pub keep: bool,
    /// The mesh he has worked on by hand. It stays when he goes back to one of the others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hand: Option<Hand>,
    /// That one is used.
    #[serde(skip_serializing_if = "is_no")]
    pub by_hand: bool,
    /// Points he moves stay on the model. None: as it fits what he works on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snap: Option<bool>,
}

impl Retopo {
    /// The steps made on the mesh that is there now. The others wait until he goes back to theirs.
    pub fn now(&self) -> impl DoubleEndedIterator<Item = &StepItem> {
        let is_hand = self.is_by_hand();
        self.steps.iter().filter(move |s| if is_hand { s.on_hand } else { !s.on_hand && s.on_own == self.keep })
    }

    pub fn is_by_hand(&self) -> bool {
        self.by_hand && self.hand.is_some()
    }

    /// Quads are laid over the model by the program.
    pub fn is_automatic(&self) -> bool {
        !self.keep && !self.is_by_hand()
    }

    /// The mesh from the file is used just as it is.
    pub fn is_from_file(&self) -> bool {
        self.keep && !self.is_by_hand()
    }
}

impl Default for Retopo {
    fn default() -> Self {
        Self {
            settings: app_retopo::Settings { quads: 2400, ..Default::default() },
            mirror: [false; 3],
            steps: Vec::new(),
            finer: BTreeMap::new(),
            locked: BTreeMap::new(),
            keep: false,
            hand: None,
            by_hand: false,
            snap: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bake {
    /// Pixels along each side.
    pub size: u32,
    /// How far out the rays begin, in parts of the size of the model.
    pub cage: f32,
    /// A part is only baked from the same part of the source.
    pub by_part: bool,
    /// Samples along each side of a pixel.
    pub smooth: u32,
    /// How far the shade reaches, in parts of the size of the model.
    pub shade: f32,
    pub rays: u32,
    /// How wide an edge counts as an edge, in parts of the size of the model.
    pub edge: f32,
    /// Pixels around the islands.
    pub padding: u32,
    /// Maps that are not baked, but came from files.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<Given>,
}

impl Bake {
    pub fn given(&self, kind: MapKind) -> Option<&Given> {
        self.given.iter().find(|g| g.kind == kind)
    }
}

impl Default for Bake {
    fn default() -> Self {
        Self {
            size: 2048,
            cage: 0.03,
            by_part: true,
            smooth: 2,
            shade: 0.2,
            rays: 32,
            edge: 0.012,
            padding: 16,
            given: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub name: String,
    pub retopo: Retopo,
    /// Another model to bake from or onto.
    #[serde(skip_serializing_if = "Others::is_empty")]
    pub others: Others,
    /// Text and shapes, beside the model.
    pub forms: Vec<Form>,
    pub uv: app_uv::Settings,
    pub bake: Bake,
    /// The lowest first.
    pub layers: Vec<Layer>,
    /// Parts of the surface, by number: the one he has chosen, and those that strokes were held within.
    pub areas: BTreeMap<u64, Arc<Area>>,
    pub selection: Option<u64>,
    pub next_id: u64,
}

impl Project {
    pub fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn layer(&self, id: u64) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }

    pub fn layer_mut(&mut self, id: u64) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.id == id)
    }

    /// The layer that `spot` lies on, or in.
    pub fn layer_of(&self, spot: Spot) -> Option<&Layer> {
        match spot {
            Spot::Content(id) | Spot::Master(id) => self.layer(id),
            Spot::Mask(id) | Spot::Filter(id) => self.layers.iter().find(|l| l.has(id)),
        }
    }

    pub fn layer_of_mut(&mut self, spot: Spot) -> Option<&mut Layer> {
        let id = self.layer_of(spot)?.id;
        self.layer_mut(id)
    }

    pub fn cover(&self, spot: Spot) -> Option<&Cover> {
        self.layers.iter().find_map(|l| l.cover(spot))
    }

    pub fn cover_mut(&mut self, spot: Spot) -> Option<&mut Cover> {
        self.layers.iter_mut().find_map(|l| l.cover_mut(spot))
    }

    pub fn strokes_mut(&mut self, spot: Spot) -> Option<&mut Vec<Arc<Stroke>>> {
        match spot {
            Spot::Content(id) => self.layer_mut(id).map(|l| &mut l.strokes),
            _ => self.cover_mut(spot).map(|c| &mut c.strokes),
        }
    }

    /// Files from before masks and filters had numbers.
    pub(crate) fn number(&mut self) {
        let next = &mut self.next_id;
        for id in self.layers.iter_mut().flat_map(Layer::ids).filter(|id| **id == 0) {
            *next += 1;
            *id = *next;
        }
    }

    /// Something in the layers looks at edges, corners or shade.
    pub fn reads_light(&self) -> bool {
        self.layers.iter().flat_map(|l| &l.masks).any(|m| m.on && m.kind.reads_surface())
    }

    pub fn add_step(&mut self, step: Step) -> u64 {
        let id = self.new_id();
        let (on_own, on_hand) = (self.retopo.keep, self.retopo.is_by_hand());
        self.retopo.steps.push(StepItem { id, on: true, step: Arc::new(step), on_own, on_hand });
        id
    }
}

/// What the project is about, as triangles. Undo does not copy it.
#[derive(Clone, Default)]
pub struct Model {
    pub source: Arc<Source>,
    pub size: f32,
    pub middle: glam::Vec3,
}

impl Model {
    pub fn new(source: Source) -> Self {
        Self::shared(Arc::new(source))
    }

    pub fn shared(source: Arc<Source>) -> Self {
        let [a, b] = source.bounds();
        Self { size: source.size(), middle: (a + b) / 2.0, source }
    }
}
