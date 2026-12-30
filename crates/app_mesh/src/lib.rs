//! Meshes: what he opens, what retopology gives, and what both need: finding points, reading and writing files.

mod bvh;
mod import;
mod quads;
mod samples;
mod source;
mod write;

pub use bvh::{Bvh, Hit, Near, Node};
pub use import::{ImportError, from_text, import};
pub use quads::{Edges, NONE, QuadMesh};
pub use samples::{SAMPLES, sample};
pub use source::{Part, Source, triangle_normal};
pub use write::{Material, write_glb, write_obj};
