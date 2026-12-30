//! What he has brought in beside the model he opened: another model to bake from or onto, and maps that are finished.

use crate::file::{Packed, pack, unpack};
use app_mesh::{Bvh, Part, Source};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::{Arc, OnceLock};

/// Another model. The same one is always the same place in memory, so comparing takes no time.
#[derive(Clone, Debug)]
pub struct Other(pub Arc<Source>);

impl PartialEq for Other {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Where a model is missing here, the one that was opened takes its place.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Others {
    /// Baked from, and what new quads are laid over.
    pub high: Option<Other>,
    /// Baked onto: the mesh that is unwrapped and painted.
    pub low: Option<Other>,
}

impl Others {
    pub fn is_empty(&self) -> bool {
        self.high.is_none() && self.low.is_none()
    }

    pub fn high<'a>(&'a self, opened: &'a Arc<Source>) -> &'a Arc<Source> {
        self.high.as_ref().map_or(opened, |o| &o.0)
    }

    pub fn low<'a>(&'a self, opened: &'a Arc<Source>) -> &'a Arc<Source> {
        self.low.as_ref().map_or(opened, |o| &o.0)
    }
}

/// Whether two models are about as large and stand in about the same place. If not, nothing is hit when baking.
pub fn lie_together(a: &Source, b: &Source) -> bool {
    let (x, y) = (a.bounds(), b.bounds());
    let ratio = a.size() / b.size();
    let far = ((x[0] + x[1]) / 2.0).distance((y[0] + y[1]) / 2.0);
    (0.75..1.34).contains(&ratio) && far < a.size().max(b.size()) * 0.12
}

/// The heavy model with the parts of the light one: each of its pieces goes to the part it lies on, so that a screw is
/// baked onto the plate it sits in. False: some part of the light one got nothing, as when the heavy one is all in one.
pub fn in_parts_of(high: &Source, low: &Source) -> (Source, bool) {
    const TRIES: u32 = 48;
    let tree = Bvh::new(&low.points, &low.triangles);
    let place = |part: &Part| {
        let mut votes = vec![0u32; low.parts.len()];
        for i in 0..part.count.min(TRIES) {
            let t = part.first + (u64::from(i) * u64::from(part.count) / u64::from(part.count.min(TRIES))) as u32;
            let [a, b, c] = high.corners(t as usize);
            if let Some(hit) = tree.nearest((a + b + c) / 3.0)
                && let Some(v) = votes.get_mut(low.part_of(hit.triangle))
            {
                *v += 1;
            }
        }
        (0..votes.len()).max_by_key(|&i| (votes[i], std::cmp::Reverse(i))).unwrap_or(0)
    };
    let to: Vec<usize> = high.parts.iter().map(place).collect();
    let mut order: Vec<usize> = Vec::with_capacity(high.triangles.len());
    let mut parts = Vec::with_capacity(low.parts.len());
    for (i, part) in low.parts.iter().enumerate() {
        let first = order.len();
        for (own, _) in high.parts.iter().zip(&to).filter(|(_, t)| **t == i) {
            order.extend(own.first as usize..(own.first + own.count) as usize);
        }
        parts.push(Part { name: part.name.clone(), first: first as u32, count: (order.len() - first) as u32 });
    }
    let is_whole = parts.iter().all(|p| p.count > 0);
    let source = Source {
        name: high.name.clone(),
        points: high.points.clone(),
        triangles: order.iter().map(|&i| high.triangles[i]).collect(),
        normals: order.iter().map(|&i| high.normals[i]).collect(),
        uvs: None,
        parts,
        quads: Vec::new(),
    };
    (source, is_whole)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapKind {
    Normal,
    Shade,
    Edges,
    Thickness,
}

/// A map that was made elsewhere and is used in place of a baked one. It lies in the flat map of the light model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Given {
    pub kind: MapKind,
    pub name: String,
    /// Green points down in it, as DirectX has it.
    pub flip: bool,
    pub picture: Picture,
}

/// The pixels of a picture, four numbers each: bytes, or halves where the file has more than bytes.
#[derive(Debug)]
pub struct Pixels {
    pub size: [u32; 2],
    pub is_fine: bool,
    pub bytes: Vec<u8>,
}

/// A picture as it was in its file. The pixels are there when someone has asked for them.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub file: Arc<Vec<u8>>,
    pub pixels: Arc<OnceLock<Option<Pixels>>>,
}

impl Picture {
    pub fn new(file: Vec<u8>) -> Self {
        Self { file: Arc::new(file), pixels: Arc::default() }
    }
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.file, &other.file) || self.file == other.file
    }
}

impl Serialize for Picture {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&to_text(&self.file))
    }
}

impl<'de> Deserialize<'de> for Picture {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self::new(app_mesh::from_text(&String::deserialize(d)?)))
    }
}

#[derive(Serialize, Deserialize)]
struct Written {
    #[serde(flatten)]
    about: Packed,
    body: String,
}

impl Serialize for Other {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut body = Vec::new();
        let about = pack(&self.0, &mut body);
        Written { about, body: to_text(&body) }.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Other {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let w = Written::deserialize(d)?;
        let source = unpack(w.about, &app_mesh::from_text(&w.body));
        source.map(|s| Self(Arc::new(s))).ok_or_else(|| serde::de::Error::custom("a model is cut short"))
    }
}

/// Bytes as letters, six bits in each.
pub(crate) fn to_text(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let n = three.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - i * 8));
        for i in 0..=three.len() {
            out.push(char::from(LETTERS[(n >> (18 - i * 6) & 63) as usize]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_come_back_from_letters() {
        for n in 0..9u8 {
            let bytes: Vec<u8> = (0..n).map(|i| i.wrapping_mul(97).wrapping_add(200)).collect();
            assert_eq!(app_mesh::from_text(&to_text(&bytes)), bytes);
        }
    }
}
