//! Strokes. The project has them as lines on the surface; here they become pictures in the flat map.

use crate::gpu::{Give, target};
use crate::{Engine, Tex};
use app_project::{Project, Stroke, StrokeTo};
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

impl Engine {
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
    fn cover(&self, cover: &Tex, stroke: &Stroke, from: usize, clear: bool) {
        let (Some(maps), Some(ground)) = (&self.maps, &self.ground) else { return };
        let fit = ground.fit;
        let points: Vec<[f32; 4]> =
            stroke.points.iter().map(|p| fit.point(glam::Vec3::new(p[0], p[1], p[2])).extend(p[3]).into()).collect();
        let mut e = self.gpu.begin();
        if clear {
            drop(target(&mut e, &[&cover.view], Some(wgpu::Color::TRANSPARENT), None));
        }
        let mut at = from.saturating_sub(1);
        while at < points.len() && (at == 0 || at + 1 < points.len()) {
            let some = &points[at..(at + AT_ONCE + 1).min(points.len())];
            let list = self.gpu.list(some);
            for flip in mirrors(stroke) {
                let mut n = [0.0f32; 16];
                n[..4].copy_from_slice(&[
                    stroke.radius * fit.scale,
                    stroke.hardness.min(0.98),
                    stroke.grain,
                    stroke.seed as f32,
                ]);
                n[4..7].copy_from_slice(&stroke.side.to_array());
                n[8..12].copy_from_slice(&flip);
                n[13] = some.len() as f32;
                let pass = &self.p.cover;
                let group = self.gpu.give(
                    pass,
                    &[
                        Give::Numbers(&n),
                        Give::List(&list),
                        Give::Picture(&maps.normal.view),
                        Give::Picture(&maps.place.view),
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
                    self.cover(&cover, &stroke, 0, true);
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
            self.cover(&live.cover, stroke, live.points, live.points == 0);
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
