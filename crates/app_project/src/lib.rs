//! All that he has made: the model, how it is laid over with quads, its map, its baking and its layers. It changes
//! through `Store` and nowhere else, so that everything can be undone.

mod decal;
mod file;
mod layers;
mod presets;
mod recipe;
mod shape;
mod store;

pub use decal::Decal;
pub use file::{FileError, open, save};
pub use layers::*;
pub use presets::{Preset, Shelf, shelf};
pub use recipe::read_recipe;
pub use shape::{Laying, Shape, Surface, lay_part, mirrors};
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
}

impl Default for Bake {
    fn default() -> Self {
        Self { size: 2048, cage: 0.03, by_part: true, smooth: 2, shade: 0.2, rays: 32, edge: 0.012, padding: 16 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub name: String,
    pub retopo: Retopo,
    pub uv: app_uv::Settings,
    pub bake: Bake,
    /// The lowest first.
    pub layers: Vec<Layer>,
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

    /// A place for new layers: over the one that is chosen, or on top.
    pub fn add_layers(&mut self, layers: Vec<Layer>, over: Option<u64>) -> Option<u64> {
        let mut at =
            over.and_then(|id| self.layers.iter().position(|l| l.id == id)).map_or(self.layers.len(), |i| i + 1);
        let mut last = None;
        for mut layer in layers {
            layer.id = self.new_id();
            layer.ids().for_each(|id| *id = self.new_id());
            last = Some(layer.id);
            self.layers.insert(at, layer);
            at += 1;
        }
        last
    }

    /// Files from before masks and filters had numbers.
    pub(crate) fn number(&mut self) {
        let next = &mut self.next_id;
        for id in self.layers.iter_mut().flat_map(Layer::ids).filter(|id| **id == 0) {
            *next += 1;
            *id = *next;
        }
    }

    pub fn add_step(&mut self, step: Step) -> u64 {
        let id = self.new_id();
        self.retopo.steps.push(StepItem { id, on: true, step: Arc::new(step) });
        id
    }
}

/// What the project is about. It never changes, so undo does not copy it.
#[derive(Clone, Default)]
pub struct Model {
    pub source: Arc<Source>,
    pub size: f32,
    pub middle: glam::Vec3,
}

impl Model {
    pub fn new(source: Source) -> Self {
        let [a, b] = source.bounds();
        Self { size: source.size(), middle: (a + b) / 2.0, source: Arc::new(source) }
    }
}
