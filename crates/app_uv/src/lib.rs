//! From quads to a flat map: where to cut, laying each piece out, and packing them into a square.

mod flat;
mod pack;
mod seams;
mod tubes;

use app_mesh::{Edges, NONE, QuadMesh};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

pub use seams::{charts_of, line_or_as_far};

/// An edge he has cut or joined. It says where it is on the model, so it still fits on new quads.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub at: Vec3,
    pub along: Vec3,
    pub cut: bool,
    /// The whole line of edges, not only this one.
    pub whole: bool,
}

/// An island he has put somewhere himself, found by a place on the model.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub at: Vec3,
    pub by: Vec2,
    /// In degrees.
    pub turn: f32,
    pub scale: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Cut by itself where the surface turns more than this, in degrees.
    pub angle: f32,
    /// How much a piece may stretch before it is cut again, 0 to 1.
    pub stretch: f32,
    /// Between the islands, in parts of the square.
    pub margin: f32,
    pub marks: Vec<Mark>,
    pub places: Vec<Place>,
    /// Not the map the file came with, but a new one.
    #[serde(default)]
    pub anew: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { angle: 66.0, stretch: 0.12, margin: 0.008, marks: Vec::new(), places: Vec::new(), anew: false }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Island {
    pub faces: Vec<u32>,
    pub low: Vec2,
    pub high: Vec2,
}

#[derive(Clone, Debug, Default)]
pub struct Unwrap {
    /// Corner by corner. V goes up.
    pub at: Vec<[Vec2; 4]>,
    pub islands: Vec<Island>,
    pub island_of: Vec<u32>,
    pub is_seam: Vec<bool>,
    /// How much of the square is used, and how much the map stretches, 0 to 1.
    pub used: f32,
    pub stretch: f32,
    /// It came with the file.
    pub is_given: bool,
}

pub fn unwrap(mesh: &QuadMesh, settings: &Settings) -> Unwrap {
    unwrap_sides(mesh, settings, &[])
}

/// `side`: a number for every face, or nothing. Between two that are not the same is a cut, unless he has joined them.
pub fn unwrap_sides(mesh: &QuadMesh, settings: &Settings, side: &[u8]) -> Unwrap {
    let edges = mesh.edges();
    let (is_seam, charts, flat) = seams::cut_up(mesh, &edges, settings, side);
    let packed = pack::pack(&charts, flat, mesh, settings.margin);
    let mut out = Unwrap { is_seam, island_of: vec![NONE; mesh.faces.len()], at: packed, ..Unwrap::default() };
    for (i, faces) in charts.into_iter().enumerate() {
        faces.iter().for_each(|&f| out.island_of[f as usize] = i as u32);
        out.islands.push(Island { faces, ..Island::default() });
    }
    out.place(mesh, &settings.places);
    out
}

impl Unwrap {
    /// A map the file came with.
    pub fn given(mesh: &QuadMesh, at: Vec<[Vec2; 4]>) -> Self {
        let edges = mesh.edges();
        let corner = |f: u32, v: u32| at[f as usize][mesh.faces[f as usize].iter().position(|&x| x == v).unwrap_or(0)];
        let is_seam: Vec<bool> = edges
            .ends
            .iter()
            .zip(&edges.faces)
            .map(|(ends, &[f, g])| g == NONE || ends.iter().any(|&v| corner(f, v).distance(corner(g, v)) > 1e-5))
            .collect();
        let charts = charts_of(mesh, &edges, &is_seam);
        let mut out = Self { is_seam, island_of: vec![NONE; mesh.faces.len()], at, is_given: true, ..Self::default() };
        for (i, faces) in charts.into_iter().enumerate() {
            faces.iter().for_each(|&f| out.island_of[f as usize] = i as u32);
            out.islands.push(Island { faces, ..Island::default() });
        }
        out.measure(mesh);
        out
    }

    /// Puts the islands where he has put them.
    pub fn place(&mut self, mesh: &QuadMesh, places: &[Place]) {
        for place in places {
            self.move_island(mesh, place);
        }
        self.measure(mesh);
    }

    /// Islands that lie in another square go to the same place in the first one. True: some did.
    pub fn bring_inside(&mut self, mesh: &QuadMesh) -> bool {
        let mut any = false;
        for island in &self.islands {
            let by = -((island.low + island.high) / 2.0).floor();
            // Right at the edge of the square it is inside already.
            let is_in = island.low.min_element() > -0.01 && island.high.max_element() < 1.01;
            if is_in || by == Vec2::ZERO || !by.is_finite() {
                continue;
            }
            any = true;
            for &f in &island.faces {
                self.at[f as usize].iter_mut().for_each(|p| *p += by);
            }
        }
        if any {
            self.measure(mesh);
        }
        any
    }

    /// How much of the square the faces take together, whichever way they are turned.
    pub fn covers(&self, mesh: &QuadMesh) -> f32 {
        let area = |f: usize| {
            let n = QuadMesh::corners(&mesh.faces[f]).len();
            let c = &self.at[f][..n];
            (0..n).map(|i| c[i].perp_dot(c[(i + 1) % n])).sum::<f32>().abs() / 2.0
        };
        (0..mesh.faces.len()).map(area).sum()
    }

    /// The island at a place on the model.
    pub fn island_at(&self, mesh: &QuadMesh, at: Vec3) -> Option<u32> {
        let far = |f: &usize| mesh.center(*f).distance_squared(at);
        (0..mesh.faces.len()).min_by(|a, b| far(a).total_cmp(&far(b))).map(|f| self.island_of[f])
    }

    fn move_island(&mut self, mesh: &QuadMesh, place: &Place) {
        let Some(i) = self.island_at(mesh, place.at) else { return };
        let faces = self.islands[i as usize].faces.clone();
        let corners =
            || faces.iter().flat_map(|&f| (0..QuadMesh::corners(&mesh.faces[f as usize]).len()).map(move |k| (f, k)));
        let (mut low, mut high) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
        for (f, k) in corners() {
            let p = self.at[f as usize][k];
            (low, high) = (low.min(p), high.max(p));
        }
        let mid = (low + high) / 2.0;
        let turn = Vec2::from_angle(place.turn.to_radians());
        for (f, k) in corners() {
            let p = &mut self.at[f as usize][k];
            *p = turn.rotate(*p - mid) * place.scale + mid + place.by;
        }
    }

    fn measure(&mut self, mesh: &QuadMesh) {
        let area = |f: usize| {
            let c = &self.at[f];
            let n = QuadMesh::corners(&mesh.faces[f]).len();
            (0..n).map(|i| c[i].perp_dot(c[(i + 1) % n])).sum::<f32>() / 2.0
        };
        let flat: Vec<f32> = (0..mesh.faces.len()).map(area).collect();
        let solid: Vec<f32> = (0..mesh.faces.len()).map(|f| mesh.area_normal(f).length() / 2.0).collect();
        self.used = flat.iter().sum::<f32>().clamp(0.0, 1.0);
        let scale = solid.iter().sum::<f32>() / flat.iter().sum::<f32>().max(1e-12);
        let off: f32 = flat.iter().zip(&solid).map(|(a, b)| (a * scale / b.max(1e-12)).max(1e-6).ln().abs() * b).sum();
        self.stretch = off / solid.iter().sum::<f32>().max(1e-12);
        for island in &mut self.islands {
            (island.low, island.high) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
            for &f in &island.faces {
                let n = QuadMesh::corners(&mesh.faces[f as usize]).len();
                for p in &self.at[f as usize][..n] {
                    (island.low, island.high) = (island.low.min(*p), island.high.max(*p));
                }
            }
        }
    }

    /// Whether two islands lie over each other, roughly.
    pub fn overlaps(&self, mesh: &QuadMesh) -> bool {
        const N: usize = 512;
        let mut owner = vec![NONE; N * N];
        for f in 0..mesh.faces.len() {
            let n = QuadMesh::corners(&mesh.faces[f]).len();
            let c = &self.at[f][..n];
            let low = c.iter().fold(Vec2::INFINITY, |a, p| a.min(*p)) * N as f32;
            let high = c.iter().fold(Vec2::NEG_INFINITY, |a, p| a.max(*p)) * N as f32;
            for y in low.y.max(0.0) as usize..(high.y.max(0.0) as usize + 1).min(N) {
                for x in low.x.max(0.0) as usize..(high.x.max(0.0) as usize + 1).min(N) {
                    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / N as f32;
                    if (0..n).all(|i| (c[(i + 1) % n] - c[i]).perp_dot(p - c[i]) >= 0.0) {
                        let own = &mut owner[y * N + x];
                        if *own != NONE && *own != self.island_of[f] {
                            return true;
                        }
                        *own = self.island_of[f];
                    }
                }
            }
        }
        false
    }
}

/// The two ends of an edge as a place and a way, for a mark.
pub fn mark_of(mesh: &QuadMesh, edges: &Edges, edge: u32, cut: bool, whole: bool) -> Mark {
    let [a, b] = edges.ends[edge as usize].map(|i| mesh.points[i as usize]);
    Mark { at: (a + b) / 2.0, along: (b - a).normalize_or_zero(), cut, whole }
}
