//! Simple shapes made from numbers.

use crate::ring::{Path, Sheet, sheets};
use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum Drawn {
    /// `round`: how much of the shortest side the corners take, 0 to 1.
    Rectangle {
        wide: f32,
        tall: f32,
        round: f32,
    },
    Circle {
        wide: f32,
        tall: f32,
        hole: f32,
    },
    Polygon {
        sides: u32,
        round: f32,
    },
    /// `deep`: how far in the inner corners lie, 0 to 1.
    Star {
        points: u32,
        deep: f32,
        round: f32,
    },
}

impl Drawn {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Rectangle { .. } => "rectangle",
            Self::Circle { .. } => "circle",
            Self::Polygon { .. } => "polygon",
            Self::Star { .. } => "star",
        }
    }

    pub const ALL: [Self; 4] = [
        Self::Rectangle { wide: 1.0, tall: 1.0, round: 0.0 },
        Self::Circle { wide: 1.0, tall: 1.0, hole: 0.0 },
        Self::Polygon { sides: 6, round: 0.0 },
        Self::Star { points: 5, deep: 0.5, round: 0.0 },
    ];
}

/// Corners cut off by curves: `cut` is how far along each side they begin.
fn rounded(corners: &[DVec2], cut: f64) -> Path {
    let mut path = Path::default();
    let n = corners.len();
    for i in 0..n {
        let (a, b, c) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
        let (from, to) = (b + (a - b).normalize_or_zero() * cut, b + (c - b).normalize_or_zero() * cut);
        if cut < 1e-9 {
            if i == 0 {
                path.move_to(b)
            } else {
                path.line_to(b)
            }
            continue;
        }
        if i == 0 {
            path.move_to(from)
        } else {
            path.line_to(from)
        }
        // As near a circle as one curve comes.
        let half = (b - a).angle_to(c - b).abs() / 2.0;
        let k = 4.0 / 3.0 * (half / 2.0).tan() / half.tan().max(1e-9);
        path.cubic_to(from + (b - from) * k, to + (b - to) * k, to);
    }
    path.close();
    path
}

fn round_ring(half: DVec2, turned: bool) -> Vec<DVec2> {
    let n = 120;
    let one = |i: usize| {
        let a = i as f64 / f64::from(n) * TAU;
        half * DVec2::new(a.cos(), if turned { -a.sin() } else { a.sin() })
    };
    (0..n as usize).map(one).collect()
}

/// About one unit large, with its middle in the middle.
pub fn drawn(name: &str, shape: &Drawn) -> Vec<Sheet> {
    let rings = match *shape {
        Drawn::Rectangle { wide, tall, round } => {
            let half = DVec2::new(f64::from(wide), f64::from(tall)).max(DVec2::splat(1e-3)) / 2.0;
            let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| half * DVec2::new(x, y));
            rounded(&corners, half.min_element() * f64::from(round.clamp(0.0, 0.995))).rings
        }
        Drawn::Circle { wide, tall, hole } => {
            let half = DVec2::new(f64::from(wide), f64::from(tall)).max(DVec2::splat(1e-3)) / 2.0;
            let mut rings = vec![round_ring(half, false)];
            if hole > 0.01 {
                rings.push(round_ring(half * f64::from(hole.min(0.98)), true));
            }
            rings
        }
        Drawn::Polygon { sides, round } => {
            let n = sides.clamp(3, 64);
            // Standing on a side.
            let turn = -TAU / 4.0 + TAU / f64::from(n) / 2.0;
            let corners: Vec<DVec2> =
                (0..n).map(|i| DVec2::from_angle(turn + TAU * f64::from(i) / f64::from(n)) * 0.5).collect();
            let side = corners[0].distance(corners[1]);
            rounded(&corners, side / 2.0 * f64::from(round.clamp(0.0, 0.995))).rings
        }
        Drawn::Star { points, deep, round } => {
            let n = points.clamp(3, 64) * 2;
            let inner = 0.5 * f64::from(1.0 - deep.clamp(0.05, 0.9));
            let one = |i: u32| {
                let far = if i.is_multiple_of(2) { 0.5 } else { inner };
                DVec2::from_angle(TAU / 4.0 + TAU * f64::from(i) / f64::from(n)) * far
            };
            let corners: Vec<DVec2> = (0..n).map(one).collect();
            let side = corners[0].distance(corners[1]);
            rounded(&corners, side / 2.0 * f64::from(round.clamp(0.0, 0.995))).rings
        }
    };
    sheets(name, &rings, false)
}
