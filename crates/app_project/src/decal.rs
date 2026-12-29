//! A picture laid on one place of the model, like a sticker. Where it lies is kept, so it can always be moved.

use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Decal {
    /// Where it lies in the library.
    pub picture: String,
    /// The middle of it, on the model.
    pub at: Vec3,
    /// Away from the surface there.
    pub normal: Vec3,
    /// Up along the picture before it is turned.
    pub up: Vec3,
    /// In degrees, against the clock.
    pub turn: f32,
    /// How long the longest side of the picture is, in the size of the model.
    pub size: f32,
    /// Width by height.
    pub aspect: f32,
    /// Which way it can go on and on, such as a tape.
    pub repeats: [bool; 2],
    /// How many times it is repeated that way.
    pub long: f32,
    /// How far in and out from the middle it reaches, as part of the size.
    pub reach: f32,
}

impl Default for Decal {
    fn default() -> Self {
        Self {
            picture: String::new(),
            at: Vec3::ZERO,
            normal: Vec3::NEG_Y,
            up: Vec3::Z,
            turn: 0.0,
            size: 1.0,
            aspect: 1.0,
            repeats: [false; 2],
            long: 1.0,
            reach: 0.5,
        }
    }
}

impl Decal {
    /// To the right, up, and out of the picture.
    pub fn axes(&self) -> [Vec3; 3] {
        let out = self.normal.try_normalize().unwrap_or(Vec3::Z);
        let flat = (self.up - out * self.up.dot(out)).try_normalize();
        let up = flat.unwrap_or_else(|| out.any_orthonormal_vector());
        let up = Quat::from_axis_angle(out, self.turn.to_radians()) * up;
        [up.cross(out), up, out]
    }

    /// How often the picture is there, each way.
    pub fn times(&self) -> Vec2 {
        let of = |is: bool| if is { self.long.max(0.05) } else { 1.0 };
        Vec2::new(of(self.repeats[0]), of(self.repeats[1]))
    }

    /// The whole of it, wide and tall.
    pub fn sides(&self) -> Vec2 {
        let a = self.aspect.clamp(0.01, 100.0);
        let one = if a >= 1.0 { Vec2::new(1.0, 1.0 / a) } else { Vec2::new(a, 1.0) };
        one * self.size.max(1e-9) * self.times()
    }

    /// Another width or height, with the middle where it is.
    pub fn with_sides(&self, wide: f32, tall: f32) -> Self {
        let (wide, tall) = (wide.max(1e-6), tall.max(1e-6));
        Self { size: wide.max(tall), aspect: (wide / tall).clamp(0.01, 100.0), ..self.clone() }
    }

    /// From one place to another: the first is the top.
    pub fn between(&self, top: Vec3, bottom: Vec3) -> Self {
        let up = top - bottom;
        let way = up.normalize_or(Vec3::Z);
        let normal = (self.normal - way * self.normal.dot(way)).normalize_or(way.any_orthonormal_vector());
        Self { at: (top + bottom) / 2.0, normal, up: way, turn: 0.0, size: up.length().max(1e-6), ..self.clone() }
    }

    /// A place on it: from -1 to 1 each way.
    pub fn point(&self, x: f32, y: f32) -> Vec3 {
        let ([right, up, _], half) = (self.axes(), self.sides() / 2.0);
        self.at + right * x * half.x + up * y * half.y
    }

    /// Whether a place on the model is under it.
    pub fn covers(&self, p: Vec3, normal: Vec3) -> bool {
        let ([right, up, out], half, d) = (self.axes(), self.sides() / 2.0, p - self.at);
        d.dot(right).abs() < half.x
            && d.dot(up).abs() < half.y
            && d.dot(out).abs() < self.depth()
            && normal.dot(out) > 0.1
    }

    pub fn depth(&self) -> f32 {
        (self.reach * self.size).max(1e-9)
    }

    /// Slides it to another place. What was up stays up, as well as the surface lets it.
    pub fn moved(&self, at: Vec3, normal: Vec3) -> Self {
        let from = self.normal.normalize_or(Vec3::Z);
        let turn = Quat::from_rotation_arc(from, normal.normalize_or(from));
        Self { at, normal, up: turn * self.up, ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_lies_flat_whichever_way_it_is_moved() {
        let d = Decal { aspect: 4.0, size: 2.0, turn: 30.0, ..Decal::default() };
        for normal in [Vec3::X, Vec3::Z, Vec3::NEG_Z, Vec3::Y, Vec3::new(1.0, -2.0, 0.5)] {
            let d = d.moved(Vec3::ONE, normal);
            let [r, u, o] = d.axes();
            assert!((r.cross(u) - o).length() < 1e-4 && o.dot(normal.normalize()) > 0.999, "{normal}");
            assert!(d.covers(d.point(0.9, -0.9), normal) && !d.covers(d.point(0.9, -1.1), normal));
            assert!(!d.covers(d.at, -normal));
        }
        assert_eq!(d.sides(), Vec2::new(2.0, 0.5));
        let tape = Decal { aspect: 0.125, repeats: [false, true], long: 3.0, ..Decal::default() };
        assert_eq!(tape.sides(), Vec2::new(0.125, 3.0));
        // Around a post it stays upright.
        let d = Decal::default().moved(Vec3::ZERO, Vec3::X).moved(Vec3::ZERO, Vec3::Y);
        assert!((d.axes()[1] - Vec3::Z).length() < 1e-4);
    }
}
