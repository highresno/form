//! Strokes. The project has them as lines on the surface; here they become pictures in the flat map.

use crate::gpu::{Give, target};
use crate::{Engine, Pictures, Tex};
use app_project::{Base, Cover, Layer, Project, Spot, Stroke, Tip};
use glam::Vec3;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wgpu::TextureFormat as F;

const AT_ONCE: usize = 32;

/// The strokes on one spot, as far as they have come.
pub struct Painted {
    pub(crate) tex: Tex,
    done: Vec<Arc<Stroke>>,
    base: Base,
    /// Counts up, so that the layers know when to look again.
    pub version: u64,
}

impl Painted {
    /// All of it is there, and nothing else.
    pub fn is_of(&self, c: &Cover) -> bool {
        self.base == c.base()
            && self.done.len() == c.strokes.len()
            && self.done.iter().zip(&c.strokes).all(|(a, b)| a == b)
    }
}

/// The stroke he is making now, over what the layer had.
pub struct Live {
    pub spot: Spot,
    /// How much of it lies where, and how many of its points are in.
    cover: Tex,
    points: usize,
    pub shown: Tex,
    pub version: u64,
}

fn mirrors(stroke: &Stroke) -> Vec<[f32; 4]> {
    let mut all = vec![[1.0f32; 4]];
    for k in 0..3 {
        if stroke.mirror[k] {
            let more: Vec<_> = all
                .iter()
                .map(|m| {
                    let mut m = *m;
                    m[k] = -m[k];
                    m
                })
                .collect();
            all.extend(more);
        }
    }
    all
}

fn random(seed: u32, i: usize) -> f32 {
    let mut x = seed.wrapping_mul(0x9e37_79b9) ^ (i as u32).wrapping_mul(0x85eb_ca6b);
    x = (x ^ x >> 15).wrapping_mul(0x2c1b_3c6d);
    x = (x ^ x >> 12).wrapping_mul(0x297a_2d39);
    ((x ^ x >> 15) & 0xff_ffff) as f32 / 16_777_216.0
}

/// Where the picture of the brush is put along the stroke: place and size, then what is up and how far it is turned.
/// More points only add stamps at the end, once there are two.
fn stamps(points: &[[f32; 4]], radius: f32, tip: &Tip, side: Vec3, seed: u32) -> Vec<[f32; 4]> {
    let mut out: Vec<[f32; 4]> = Vec::new();
    let at = |p: &[f32; 4]| Vec3::new(p[0], p[1], p[2]);
    let up = if side.z.abs() > 0.9 { Vec3::Y } else { Vec3::Z };
    let mut put = |place: Vec3, press: f32, way: Vec3| {
        let n = out.len() * 2;
        let chance = |k: usize| random(seed, n + k * 7919) * 2.0 - 1.0;
        let [size, turn, off] = tip.jitter;
        // The picture lies along the stroke, so what is up in it points across.
        let across = if side == Vec3::ZERO { up } else { side.cross(way) };
        let up = if tip.follow && way != Vec3::ZERO && across.length() > 1e-6 { across.normalize() } else { up };
        let other = up.cross(side).normalize_or(Vec3::X);
        let place = place + (up * chance(3) + other * chance(4)) * off * radius;
        let radius = radius * press.max(0.05) * (1.0 - size.min(0.95) * chance(1).abs());
        out.push(place.extend(radius).into());
        out.push(up.extend(chance(2) * turn * std::f32::consts::PI).into());
    };
    let Some(first) = points.first() else { return out };
    let way = |i: usize| points.get(i + 1).map_or(Vec3::ZERO, |b| (at(b) - at(&points[i])).normalize_or_zero());
    put(at(first), first[3].abs(), way(0));
    let step = tip.spacing.max(0.02) * radius;
    let mut left = step;
    let mut last = at(first);
    for (i, two) in points.windows(2).enumerate() {
        let (a, b) = (at(&two[0]), at(&two[1]));
        if two[1][3] < 0.0 {
            put(b, -two[1][3], way(i + 1).normalize_or(b - last));
            (left, last) = (step, b);
            continue;
        }
        let long = a.distance(b);
        let mut along = left;
        while along <= long {
            let t = along / long;
            let place = a.lerp(b, t);
            put(place, two[0][3].abs() + (two[1][3] - two[0][3].abs()) * t, (place - last).normalize_or_zero());
            last = place;
            along += step;
        }
        left = along - long;
    }
    out
}

impl Engine {
    /// The picture of the brush, if it has one that can be read.
    fn tip(&mut self, stroke: &Stroke) -> Option<Arc<Pictures>> {
        let path = &stroke.tip.as_ref()?.picture;
        self.library.pictures(&self.gpu, &self.p.smaller, &self.smooth, path)
    }

    /// Masks in the list of a layer know where they are painted, as the content does. The others are one grey.
    fn blank(&self, spot: Spot, base: Base) -> Tex {
        let n = self.maps.as_ref().map_or(1, |m| m.size);
        let format = if matches!(spot, Spot::Content(_) | Spot::Mask(_)) { F::Rgba8Unorm } else { F::R8Unorm };
        let value = f64::from(u8::from(base == Base::White));
        let a = f64::from(u8::from(base != Base::Clear));
        let tex = self.gpu.square(n, format);
        let mut e = self.gpu.begin();
        drop(target(&mut e, &[&tex.view], Some(wgpu::Color { r: value, g: value, b: value, a }), None));
        self.gpu.end(e);
        tex
    }

    /// Adds the points from `from` on to how much the stroke covers.
    fn cover(&self, cover: &Tex, stroke: &Stroke, tip: Option<&Pictures>, from: usize, clear: bool) {
        let (Some(maps), Some(ground)) = (&self.maps, &self.ground) else { return };
        let fit = ground.fit;
        let fitted = |points: &[[f32; 4]]| -> Vec<[f32; 4]> {
            points.iter().map(|p| fit.point(glam::Vec3::new(p[0], p[1], p[2])).extend(p[3]).into()).collect()
        };
        let mut points = fitted(&stroke.points);
        let radius = stroke.radius * fit.scale;
        // The first stamp turns when the second point comes, so a short stroke is done all over.
        let (mut from, clear) = if tip.is_some() && from <= 2 { (0, true) } else { (from, clear) };
        if let (Some(kind), Some(_)) = (&stroke.tip, tip) {
            from = if from == 0 { 0 } else { stamps(&points[..from], radius, kind, stroke.side, stroke.seed).len() };
            points = stamps(&points, radius, kind, stroke.side, stroke.seed);
        }
        let level = tip.map_or(0.0, |t| (t.color.size()[0] as f32 * maps.pixel / (2.0 * radius)).max(1.0).log2());
        let mut e = self.gpu.begin();
        if clear {
            drop(target(&mut e, &[&cover.view], Some(wgpu::Color::TRANSPARENT), None));
        }
        // A line needs the point before, stamps stand alone.
        let shared = usize::from(tip.is_none());
        let mut at = from.saturating_sub(shared);
        while at < points.len() && (at == 0 || at + shared < points.len()) {
            let some = &points[at..(at + AT_ONCE + shared).min(points.len())];
            let list = self.gpu.list(some);
            for flip in mirrors(stroke) {
                let mut n = [0.0f32; 16];
                n[..4].copy_from_slice(&[radius, stroke.hardness.min(0.98), stroke.grain, stroke.seed as f32]);
                n[4..7].copy_from_slice(&stroke.side.to_array());
                n[8..12].copy_from_slice(&flip);
                n[13..16].copy_from_slice(&[some.len() as f32, 1.0 - shared as f32, level]);
                let pass = &self.p.cover;
                let group = self.gpu.give(
                    pass,
                    &[
                        Give::Numbers(&n),
                        Give::List(&list),
                        Give::Picture(&maps.normal.view),
                        Give::Picture(&maps.place.view),
                        Give::Picture(tip.map_or(&self.white.view, |t| &t.color.view)),
                        Give::Sampler(&self.smooth),
                    ],
                );
                let mut p = target(&mut e, &[&cover.view], None, None);
                p.set_pipeline(&pass.pipeline);
                p.set_bind_group(0, &group, &[]);
                p.draw(0..3, 0..1);
            }
            at += AT_ONCE;
        }
        self.gpu.end(e);
    }

    fn put(&self, under: &Tex, cover: &Tex, to: &Tex, stroke: &Stroke, area: Option<&Tex>) {
        let is_mask = to.texture.format() == F::R8Unorm;
        let [r, g, b] = stroke.color;
        let numbers =
            [r, g, b, stroke.flow, f32::from(u8::from(stroke.erase)), f32::from(u8::from(stroke.fill)), 0.0, 0.0];
        let pass = if is_mask { &self.p.put_mask } else { &self.p.put_color };
        let mut e = self.gpu.begin();
        self.gpu.run(
            &mut e,
            pass,
            &[&to.view],
            &[
                Give::Numbers(&numbers),
                Give::Picture(&under.view),
                Give::Picture(&cover.view),
                Give::Picture(&area.unwrap_or(&self.white).view),
            ],
        );
        self.gpu.end(e);
    }

    /// True while there are strokes left to put in; they come over several pictures of the window.
    pub(crate) fn bring_strokes(&mut self, project: &Project, live: Option<(Spot, &Stroke)>) -> bool {
        let Some(n) = self.maps.as_ref().map(|m| m.size) else { return false };
        let start = Instant::now();
        let mut left = false;
        let mut old = std::mem::take(&mut self.painted);
        for (spot, strokes, base) in project.layers.iter().flat_map(|l| l.paintings()) {
            let before = old.remove(&spot);
            if strokes.is_empty() && base == Base::Clear {
                if before.is_some() {
                    self.stack.version += 1;
                }
                continue;
            }
            let same = before.filter(|p| {
                p.base == base
                    && p.done.len() <= strokes.len()
                    && p.done.iter().zip(strokes).all(|(a, b)| Arc::ptr_eq(a, b) || a == b)
            });
            let mut p = same.unwrap_or_else(|| {
                self.stack.version += 1;
                Painted { tex: self.blank(spot, base), done: vec![], base, version: self.stack.version }
            });
            while let Some(stroke) = strokes.get(p.done.len()) {
                if start.elapsed() > Duration::from_millis(24) {
                    left = true;
                    break;
                }
                // The one he just made is already there.
                let ready = self.live.take_if(|l| l.spot == spot && l.points == stroke.points.len() && !stroke.fill);
                p.tex = if let Some(live) = ready {
                    live.shown
                } else {
                    let area = self.area(project, stroke.within);
                    let cover = if stroke.fill {
                        self.white.clone()
                    } else {
                        let cover = self.gpu.square(n, F::R8Unorm);
                        let tip = self.tip(stroke);
                        self.cover(&cover, stroke, tip.as_deref(), 0, true);
                        cover
                    };
                    let next = self.gpu.square(n, p.tex.texture.format());
                    self.put(&p.tex, &cover, &next, stroke, area.as_ref());
                    next
                };
                p.done.push(stroke.clone());
                self.stack.version += 1;
                p.version = self.stack.version;
            }
            self.painted.insert(spot, p);
        }
        match live {
            None => {
                if self.live.take().is_some() {
                    self.stack.version += 1;
                }
            }
            Some((spot, stroke)) => self.bring_live(project, spot, stroke, n),
        }
        left
    }

    fn bring_live(&mut self, project: &Project, spot: Spot, stroke: &Stroke, n: u32) {
        let base = project.cover(spot).map_or(Base::Clear, Cover::base);
        let fits =
            self.live.as_ref().is_some_and(|l| l.spot == spot && l.points <= stroke.points.len() && l.points > 0);
        let mut live = match self.live.take() {
            Some(l) if fits => l,
            _ => {
                let shown = self.blank(spot, base);
                Live { spot, cover: self.gpu.square(n, F::R8Unorm), points: 0, shown, version: 0 }
            }
        };
        if live.points < stroke.points.len() {
            let tip = self.tip(stroke);
            self.cover(&live.cover, stroke, tip.as_deref(), live.points, live.points == 0);
            live.points = stroke.points.len();
            let area = self.area(project, stroke.within);
            let blank;
            let under = match self.painted.get(&spot) {
                Some(p) => &p.tex,
                None => {
                    blank = self.blank(spot, base);
                    &blank
                }
            };
            self.put(under, &live.cover, &live.shown, stroke, area.as_ref());
            self.stack.version += 1;
            live.version = self.stack.version;
        }
        self.live = Some(live);
    }

    /// What is painted on a spot, with the stroke he is making.
    pub(crate) fn painted_on(&self, spot: Spot) -> Option<&Tex> {
        if let Some(live) = self.live.as_ref().filter(|l| l.spot == spot) {
            return Some(&live.shown);
        }
        self.painted.get(&spot).map(|p| &p.tex)
    }

    /// Changes with everything that is painted on the layer.
    pub(crate) fn painted_version(&self, layer: &Layer) -> u64 {
        let of = |spot: Spot| {
            let live = self.live.as_ref().filter(|l| l.spot == spot).map_or(0, |l| l.version);
            self.painted.get(&spot).map_or(0, |p| p.version).max(live)
        };
        layer.covers().map(|(spot, _)| of(spot)).fold(of(Spot::Content(layer.id)), u64::max)
    }
}
