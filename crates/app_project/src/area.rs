//! A part of the surface that he has chosen. It is kept as places on the model, so that it stays when the quads or the
//! map change.

use crate::{Mask, Project, Stroke};
use app_mesh::{Source, triangle_normal};
use glam::{Mat4, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Piece {
    All,
    /// Triangles of the model as it came: the first, and how many follow it.
    Surface(Vec<[u32; 2]>),
    /// Quads or islands, as triangles in the world.
    Faces(Vec<[Vec3; 3]>),
    /// Drawn around on the screen: what he saw it through, where he looked from (w 0: which way), and the line.
    Lasso {
        clip: Mat4,
        eye: Vec4,
        line: Vec<Vec2>,
    },
    /// Where a mask is white.
    Mask(Box<Mask>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    Add,
    Take,
}

/// One after the other. `None` turns all that came before around.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub steps: Vec<Option<(How, Piece)>>,
}

impl Area {
    pub fn of(piece: Piece) -> Self {
        Self { steps: vec![Some((How::Add, piece))] }
    }
}

/// Numbers in a row become one entry.
pub fn rows(all: &BTreeSet<u32>) -> Vec<[u32; 2]> {
    let mut out: Vec<[u32; 2]> = Vec::new();
    for &i in all {
        match out.last_mut() {
            Some([first, count]) if *first + *count == i => *count += 1,
            _ => out.push([i, 1]),
        }
    }
    out
}

/// Which triangles of the model lie side by side.
#[derive(Clone, Default)]
pub struct Sides {
    next: Vec<[u32; 3]>,
}

const NONE: u32 = u32::MAX;

impl Sides {
    pub fn of(source: &Source) -> Self {
        let mut next = vec![[NONE; 3]; source.triangles.len()];
        let mut open: HashMap<[u32; 2], (u32, usize)> = HashMap::with_capacity(source.triangles.len() * 3 / 2);
        for (t, triangle) in source.triangles.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (triangle[k], triangle[(k + 1) % 3]);
                if let Some((other, side)) = open.remove(&[a.min(b), a.max(b)]) {
                    next[t][k] = other;
                    next[other as usize][side] = t as u32;
                } else {
                    open.insert([a.min(b), a.max(b)], (t as u32, k));
                }
            }
        }
        Self { next }
    }

    /// All that can be reached from a triangle without going over an edge sharper than `sharp` degrees.
    pub fn surface(&self, source: &Source, from: u32, sharp: f32) -> Vec<[u32; 2]> {
        let least = sharp.to_radians().cos();
        let normal = |t: u32| triangle_normal(source.corners(t as usize));
        let mut all = BTreeSet::from([from]);
        let mut todo = vec![(from, normal(from))];
        while let Some((t, n)) = todo.pop() {
            for &other in self.next.get(t as usize).into_iter().flatten().filter(|o| **o != NONE) {
                if all.contains(&other) {
                    continue;
                }
                let m = normal(other);
                // One without area has no way it faces, and must not be a wall.
                if m == Vec3::ZERO || n == Vec3::ZERO || n.dot(m) >= least {
                    all.insert(other);
                    todo.push((other, if m == Vec3::ZERO { n } else { m }));
                }
            }
        }
        rows(&all)
    }
}

impl Project {
    pub fn selected(&self) -> Option<&Arc<Area>> {
        self.areas.get(&self.selection?)
    }

    /// Chooses a part of the surface, and lets go of what nothing uses any more.
    pub fn select(&mut self, area: Option<Area>) {
        self.selection = area.map(|a| {
            let id = self.new_id();
            self.areas.insert(id, Arc::new(a));
            id
        });
        let mut used: BTreeSet<u64> = self.selection.into_iter().collect();
        let strokes = self.layers.iter().flat_map(|l| l.paintings()).flat_map(|(_, strokes, _)| strokes);
        used.extend(strokes.filter_map(|s| s.within));
        // One can be made of a mask that was painted within another.
        let mut todo: Vec<u64> = used.iter().copied().collect();
        while let Some(area) = todo.pop().and_then(|id| self.areas.get(&id)) {
            for (_, piece) in area.steps.iter().flatten() {
                if let Piece::Mask(m) = piece {
                    todo.extend(m.cover.strokes.iter().filter_map(|s| s.within).filter(|id| used.insert(*id)));
                }
            }
        }
        self.areas.retain(|id, _| used.contains(id));
    }

    /// Adds to what is chosen or takes away from it.
    pub fn select_more(&mut self, how: How, piece: Piece) {
        let mut area = self.selected().map(|a| (**a).clone()).unwrap_or_default();
        area.steps.push(Some((how, piece)));
        self.select(Some(area));
    }
}

impl Stroke {
    /// All of the area at once, in one colour.
    pub fn fill(color: [f32; 3], within: Option<u64>) -> Self {
        Self { fill: true, flow: 1.0, color, within, ..Self::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Layer, Spot};

    #[test]
    fn a_surface_ends_at_sharp_edges() {
        let source = app_mesh::sample(app_mesh::SAMPLES[0]).unwrap();
        let sides = Sides::of(&source);
        let count = |rows: &[[u32; 2]]| rows.iter().map(|r| r[1]).sum::<u32>();
        let few = count(&sides.surface(&source, 0, 1.0));
        let some = count(&sides.surface(&source, 0, 30.0));
        let whole = sides.surface(&source, 0, 180.0);
        assert!(few <= some && some <= count(&whole), "{few} {some}");
        let part = &source.parts[source.part_of(0)];
        assert!(count(&whole) <= part.count, "never out of its part");
    }

    #[test]
    fn areas_go_when_nothing_uses_them() {
        let mut p = Project::default();
        let id = p.add_layers(vec![Layer::default()], None).unwrap();
        p.select(Some(Area::of(Piece::All)));
        let first = p.selection;
        p.cover_mut(Spot::Master(id)).unwrap().strokes.push(Arc::new(Stroke::fill([1.0; 3], first)));
        p.select_more(How::Take, Piece::Surface(vec![[0, 3]]));
        assert_eq!(p.areas.len(), 2);
        p.select(None);
        assert_eq!(p.areas.keys().copied().collect::<Vec<_>>(), [first.unwrap()]);
        p.layers.clear();
        p.select(None);
        assert!(p.areas.is_empty());
        assert_eq!(rows(&BTreeSet::from([1, 2, 3, 7])), [[1, 3], [7, 1]]);
    }
}
