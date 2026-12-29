//! Where he looks from. It works as in Blender.

use glam::{Mat4, Vec2, Vec3, Vec4Swizzles};

const FIELD: f32 = 0.55;
/// A turn of the mouse wheel.
const WHEEL: f32 = 1.2;
/// How near he can come, as part of the model.
const CLOSEST: f32 = 2e-5;
const MOVES_FOR: f32 = 0.18;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Camera {
    pub target: Vec3,
    /// Around the model, and up. Degrees. 0, 0 is from the front.
    pub around: f32,
    pub up: f32,
    pub distance: f32,
    pub ortho: bool,
    /// He chose a view from straight on, and is taken out of it when he turns.
    pub straight: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Self { target: Vec3::ZERO, around: 32.0, up: 24.0, distance: 3.0, ortho: false, straight: false }
    }
}

/// The camera with a way to its next place.
#[derive(Clone, Copy, Debug, Default)]
pub struct Moving {
    pub now: Camera,
    to: Option<(Camera, Camera, f32)>,
    grip: Option<Vec3>,
}

impl Moving {
    pub fn at(now: Camera) -> Self {
        Self { now, to: None, grip: None }
    }

    pub fn go(&mut self, to: Camera) {
        self.to = Some((self.now, to, 0.0));
    }

    /// Whether it is still on its way.
    pub fn step(&mut self, time: f32) -> bool {
        let Some((from, to, t)) = &mut self.to else { return false };
        *t = (*t + time / MOVES_FOR).min(1.0);
        let k = 1.0 - (1.0 - *t).powi(3);
        let turn = (to.around - from.around + 180.0).rem_euclid(360.0) - 180.0;
        self.now = Camera {
            target: from.target.lerp(to.target, k),
            around: from.around + turn * k,
            up: from.up + (to.up - from.up) * k,
            distance: from.distance * (to.distance / from.distance.max(1e-9)).powf(k),
            ..*to
        };
        if *t >= 1.0 {
            self.now = *to;
            self.to = None;
        }
        self.to.is_some()
    }

    /// Where it is going, or is.
    pub fn end(&self) -> Camera {
        self.to.map_or(self.now, |(_, to, _)| to)
    }

    /// What he turns around, pans and zooms with from now: the place on the model that was under the pointer. The picture
    /// is the same as before; only how far away he looks is known again.
    pub fn grip(&mut self, at: Option<Vec3>) {
        self.to = None;
        self.grip = at;
        let Some(at) = at else { return };
        let c = &mut self.now;
        if c.ortho {
            c.target += c.back() * (at - c.target).dot(c.back());
            return;
        }
        let (eye, along) = (c.eye(), -c.back());
        let far = (at - eye).dot(along);
        if far > 0.0 {
            (c.target, c.distance) = (eye + along * far, far);
        }
    }

    /// `around`: this stays where it is on the screen.
    pub fn turn(&mut self, by: Vec2, around: Option<Vec3>) {
        self.to = None;
        let c = &mut self.now;
        let at = around.or(self.grip).unwrap_or(c.target);
        let off = c.target - at;
        let (right, up) = c.axes();
        let part = Vec3::new(off.dot(right), off.dot(up), off.dot(c.back()));
        c.around -= by.x * 0.4;
        c.up = (c.up + by.y * 0.4).clamp(-90.0, 90.0);
        let (right, up) = c.axes();
        c.target = at + right * part.x + up * part.y + c.back() * part.z;
        if c.straight {
            (c.straight, c.ortho) = (false, false);
        }
    }

    /// `by` and `tall` in points.
    pub fn pan(&mut self, by: Vec2, tall: f32) {
        self.to = None;
        let c = &mut self.now;
        let (right, up) = c.axes();
        let k = c.tall() / tall.max(1.0);
        c.target += (up * by.y - right * by.x) * k;
    }

    /// Towards `at`, which stays where it is on the screen. How far a step goes is a part of how far away that is, so it
    /// is never too long and never stops. `size`: of the model.
    pub fn zoom(&mut self, wheel: f32, at: Option<Vec3>, size: f32) {
        self.to = None;
        let c = &mut self.now;
        let at = at.or(self.grip).unwrap_or(c.target);
        let along = -c.back();
        let far = if c.ortho { c.distance } else { (at - c.eye()).dot(along) };
        if far <= 0.0 {
            return;
        }
        let to = (far * WHEEL.powf(-wheel)).clamp((size * CLOSEST).min(far), (size * 200.0).max(far));
        let times = to / far;
        if c.ortho {
            c.target = at + (c.target - at) * times;
            c.distance = to;
        } else {
            let eye = at + (c.eye() - at) * times;
            (c.target, c.distance) = (eye + along * to, to);
        }
    }

    /// From straight on: `around` and `up` in degrees.
    pub fn look_from(&mut self, around: f32, up: f32) {
        let c = self.end();
        self.go(Camera { around, up, ortho: true, straight: true, ..c });
    }

    pub fn toggle_ortho(&mut self) {
        let c = self.end();
        self.go(Camera { ortho: !c.ortho, straight: false, ..c });
        self.now.ortho = !c.ortho;
    }

    pub fn frame(&mut self, [low, high]: [Vec3; 2]) {
        let c = self.end();
        let round = (high - low).length().max(1e-6) / 2.0;
        self.go(Camera { target: (low + high) / 2.0, distance: round / (FIELD / 2.0).sin() * 1.08, ..c });
    }
}

impl Camera {
    /// From what is looked at towards the eye.
    pub fn back(&self) -> Vec3 {
        let (a, u) = (self.around.to_radians(), self.up.to_radians());
        Vec3::new(a.sin() * u.cos(), -a.cos() * u.cos(), u.sin())
    }

    pub fn axes(&self) -> (Vec3, Vec3) {
        let a = self.around.to_radians();
        let right = Vec3::new(a.cos(), a.sin(), 0.0);
        (right, self.back().cross(right).normalize())
    }

    pub fn eye(&self) -> Vec3 {
        self.target + self.back() * self.distance
    }

    /// How much of the world the window is tall, where he looks.
    pub fn tall(&self) -> f32 {
        2.0 * self.distance * (FIELD / 2.0).tan()
    }

    /// `free`: how far it is from the eye to the nearest of the model, so that nothing of it is cut away.
    pub fn clip(&self, wide: f32, size: f32, free: f32) -> Mat4 {
        let (_, up) = self.axes();
        let far = self.distance + size * 6.0;
        let see = Mat4::look_at_rh(self.eye(), self.target, up);
        let lens = if self.ortho {
            let h = self.tall() / 2.0;
            Mat4::orthographic_rh(-h * wide, h * wide, -h, h, self.distance - far, far)
        } else {
            let near = (self.distance * 0.02).max(size * 0.0005).min(free * 0.5).max(size * 1e-6);
            Mat4::perspective_rh(FIELD, wide, near, far)
        };
        lens * see
    }
}

/// The camera and the place on the screen it is shown in.
#[derive(Clone, Copy)]
pub struct Eye {
    pub camera: Camera,
    pub clip: Mat4,
    pub rect: egui::Rect,
}

impl Eye {
    pub fn new(camera: Camera, rect: egui::Rect, size: f32, free: f32) -> Self {
        let clip = camera.clip(rect.width() / rect.height().max(1.0), size, free);
        Self { camera, clip, rect }
    }

    /// From a place on the screen into the world: where it starts and which way.
    pub fn ray(&self, at: egui::Pos2) -> (Vec3, Vec3) {
        let t = (at - self.rect.center()) / (self.rect.size() / 2.0);
        let h = self.camera.tall() / 2.0;
        let (right, up) = self.camera.axes();
        let wide = self.rect.width() / self.rect.height().max(1.0);
        let on = self.camera.target + right * (t.x * h * wide) - up * (t.y * h);
        if self.camera.ortho {
            let back = self.camera.back();
            return (on + back * self.camera.distance.max(h * 50.0), -back);
        }
        let eye = self.camera.eye();
        (eye, (on - eye).normalize())
    }

    pub fn point(&self, p: Vec3) -> Option<egui::Pos2> {
        let c = self.clip * p.extend(1.0);
        if c.w <= 1e-6 {
            return None;
        }
        let p = c.xy() / c.w;
        let half = self.rect.size() / 2.0;
        Some(self.rect.center() + egui::vec2(p.x * half.x, -p.y * half.y))
    }

    /// How long one point of the screen is, out in the world at `p`.
    pub fn point_size(&self, p: Vec3) -> f32 {
        let far = if self.camera.ortho {
            self.camera.distance
        } else {
            (p - self.camera.eye()).dot(-self.camera.back()).max(1e-6)
        };
        2.0 * far * (FIELD / 2.0).tan() / self.rect.height().max(1.0)
    }

    /// Towards the eye from a place.
    pub fn towards(&self, p: Vec3) -> Vec3 {
        if self.camera.ortho { self.camera.back() } else { (self.camera.eye() - p).normalize_or_zero() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_on_the_screen_goes_out_and_comes_back() {
        let rect = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(800.0, 600.0));
        for ortho in [false, true] {
            for (around, up) in [(0.0, 0.0), (32.0, 24.0), (90.0, 90.0), (200.0, -90.0)] {
                let c = Camera { ortho, around, up, target: Vec3::new(1.0, 2.0, 3.0), ..Camera::default() };
                let eye = Eye::new(c, rect, 2.0, 1.0);
                let at = egui::pos2(300.0, 500.0);
                let (from, along) = eye.ray(at);
                let Some(back) = eye.point(from + along * c.distance * 1.1) else { unreachable!() };
                assert!(back.distance(at) < 0.5, "{ortho} {around} {up}: {back:?}");
            }
        }
    }

    #[test]
    fn zooming_goes_to_what_is_under_the_pointer_and_never_stops() {
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let wall = Vec3::new(0.3, -1.0, 0.2);
        for ortho in [false, true] {
            let mut c = Moving::at(Camera { ortho, target: Vec3::ZERO, around: 10.0, up: 5.0, ..Camera::default() });
            let place = |c: &Moving| Eye::new(c.now, rect, 2.0, 1e-3).point(wall);
            let (Some(at), before) = (place(&c), c.now.tall()) else { unreachable!() };
            for _ in 0..40 {
                c.zoom(1.0, Some(wall), 2.0);
                assert!(place(&c).is_some_and(|p| p.distance(at) < 2.0), "it stays under the pointer");
            }
            assert!(c.now.tall() < before / 1000.0, "forty steps are all as long: {}", c.now.tall());
            for _ in 0..40 {
                c.zoom(-1.0, Some(wall), 2.0);
            }
            assert!(c.now.tall() > before * 0.5, "and out again");
        }
    }

    #[test]
    fn what_he_takes_hold_of_stays_when_he_turns() {
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let wall = Vec3::new(0.3, -0.4, 0.2);
        let mut c = Moving::at(Camera::default());
        let place = |c: &Moving| Eye::new(c.now, rect, 2.0, 1.0).point(wall);
        let Some(at) = place(&c) else { unreachable!() };
        c.grip(Some(wall));
        assert!(place(&c).is_some_and(|p| p.distance(at) < 0.5), "nothing jumps");
        c.turn(Vec2::new(80.0, -30.0), None);
        assert!(place(&c).is_some_and(|p| p.distance(at) < 0.5));
    }
}
