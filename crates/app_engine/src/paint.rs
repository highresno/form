//! Strokes. The project has them as lines on the surface; here they become pictures in the flat map.

use crate::gpu::{Give, target};
use crate::{Engine, Pictures, Tex};
use app_project::{Project, Stroke, StrokeTo, Tip};
use glam::Vec3;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wgpu::TextureFormat as F;

const AT_ONCE: usize = 32;

/// The strokes of one layer, as far as they have come.
pub struct Painted {
    pub content: Option<Tex>,
    pub mask: Option<Tex>,
    done: Vec<Arc<Stroke>>,
    hidden_first: bool,
    /// Counts up, so that the layers know when to look again.
    pub version: u64,
}

/// The stroke he is making now, over what the layer had.
pub struct Live {
    pub layer: u64,
    pub to: StrokeTo,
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

    fn blank(&self, to: StrokeTo, hidden_first: bool) -> Tex {
        let n = self.maps.as_ref().map_or(1, |m| m.size);
        let (format, value) = match to {
            StrokeTo::Content => (F::Rgba8Unorm, 0.0),
            StrokeTo::Mask => (F::R8Unorm, if hidden_first { 0.0 } else { 1.0 }),
        };
        let tex = self.gpu.square(n, format);
        let mut e = self.gpu.begin();
        drop(target(&mut e, &[&tex.view], Some(wgpu::Color { r: value, g: value, b: value, a: value }), None));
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

    fn put(&self, under: &Tex, cover: &Tex, to: &Tex, stroke: &Stroke) {
        let is_mask = stroke.to == StrokeTo::Mask;
        let [r, g, b] = if is_mask { [1.0; 3] } else { stroke.color };
        let numbers = [r, g, b, stroke.flow, f32::from(u8::from(stroke.erase)), 0.0, 0.0, 0.0];
        let pass = if is_mask { &self.p.put_mask } else { &self.p.put_color };
        let mut e = self.gpu.begin();
        self.gpu.run(
            &mut e,
            pass,
            &[&to.view],
            &[Give::Numbers(&numbers), Give::Picture(&under.view), Give::Picture(&cover.view)],
        );
        self.gpu.end(e);
    }

    /// True while there are strokes left to put in; they come over several pictures of the window.
    pub(crate) fn bring_strokes(&mut self, project: &Project, live: Option<(u64, &Stroke)>) -> bool {
        let Some(n) = self.maps.as_ref().map(|m| m.size) else { return false };
        let start = Instant::now();
        let mut left = false;
        self.painted.retain(|id, _| project.layer(*id).is_some());
        for layer in &project.layers {
            let same = self.painted.get(&layer.id).is_some_and(|p| {
                p.hidden_first == layer.hidden_first
                    && p.done.len() <= layer.strokes.len()
                    && p.done.iter().zip(&layer.strokes).all(|(a, b)| Arc::ptr_eq(a, b) || a == b)
            });
            if layer.strokes.is_empty() && !layer.hidden_first {
                if self.painted.remove(&layer.id).is_some() {
                    self.stack.version += 1;
                }
                continue;
            }
            let mut p = match self.painted.remove(&layer.id) {
                Some(p) if same => p,
                _ => {
                    self.stack.version += 1;
                    let mask = layer.hidden_first.then(|| self.blank(StrokeTo::Mask, true));
                    let (hidden_first, version) = (layer.hidden_first, self.stack.version);
                    Painted { content: None, mask, done: vec![], hidden_first, version }
                }
            };
            while p.done.len() < layer.strokes.len() {
                if start.elapsed() > Duration::from_millis(24) {
                    left = true;
                    break;
                }
                let stroke = layer.strokes[p.done.len()].clone();
                // The one he just made is already there.
                let ready =
                    self.live.take_if(|l| l.layer == layer.id && l.to == stroke.to && l.points == stroke.points.len());
                let next = if let Some(live) = ready {
                    live.shown
                } else {
                    let old = match stroke.to {
                        StrokeTo::Content => p.content.take(),
                        StrokeTo::Mask => p.mask.take(),
                    };
                    let old = old.unwrap_or_else(|| self.blank(stroke.to, layer.hidden_first));
                    let cover = self.gpu.square(n, F::R8Unorm);
                    let tip = self.tip(&stroke);
                    self.cover(&cover, &stroke, tip.as_deref(), 0, true);
                    let next = self.gpu.square(n, old.texture.format());
                    self.put(&old, &cover, &next, &stroke);
                    next
                };
                match stroke.to {
                    StrokeTo::Content => p.content = Some(next),
                    StrokeTo::Mask => p.mask = Some(next),
                }
                p.done.push(stroke);
                self.stack.version += 1;
                p.version = self.stack.version;
            }
            self.painted.insert(layer.id, p);
        }
        match live {
            None => {
                if self.live.take().is_some() {
                    self.stack.version += 1;
                }
            }
            Some((layer, stroke)) => self.bring_live(project, layer, stroke, n),
        }
        left
    }

    fn bring_live(&mut self, project: &Project, layer: u64, stroke: &Stroke, n: u32) {
        let hidden_first = project.layer(layer).is_some_and(|l| l.hidden_first);
        let fits = self
            .live
            .as_ref()
            .is_some_and(|l| l.layer == layer && l.to == stroke.to && l.points <= stroke.points.len() && l.points > 0);
        let mut live = match self.live.take() {
            Some(l) if fits => l,
            _ => {
                let shown = self.blank(stroke.to, hidden_first);
                Live { layer, to: stroke.to, cover: self.gpu.square(n, F::R8Unorm), points: 0, shown, version: 0 }
            }
        };
        if live.points < stroke.points.len() {
            let tip = self.tip(stroke);
            self.cover(&live.cover, stroke, tip.as_deref(), live.points, live.points == 0);
            live.points = stroke.points.len();
            let own = self.painted.get(&layer).and_then(|p| match stroke.to {
                StrokeTo::Content => p.content.as_ref(),
                StrokeTo::Mask => p.mask.as_ref(),
            });
            let blank;
            let under = match own {
                Some(t) => t,
                None => {
                    blank = self.blank(stroke.to, hidden_first);
                    &blank
                }
            };
            self.put(under, &live.cover, &live.shown, stroke);
            self.stack.version += 1;
            live.version = self.stack.version;
        }
        self.live = Some(live);
    }

    /// What is painted on a layer, with the stroke he is making.
    pub(crate) fn painted_on(&self, layer: u64, to: StrokeTo) -> Option<&Tex> {
        if let Some(live) = self.live.as_ref().filter(|l| l.layer == layer && l.to == to) {
            return Some(&live.shown);
        }
        let p = self.painted.get(&layer)?;
        match to {
            StrokeTo::Content => p.content.as_ref(),
            StrokeTo::Mask => p.mask.as_ref(),
        }
    }

    pub(crate) fn painted_version(&self, layer: u64) -> u64 {
        let live = self.live.as_ref().filter(|l| l.layer == layer).map_or(0, |l| l.version);
        self.painted.get(&layer).map_or(0, |p| p.version).max(live)
    }
}
