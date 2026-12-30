//! Strips of quads along a line he draws, and rings around something round that he drags across.

use crate::app::App;
use crate::camera::Eye;
use crate::tools::{Hold, Tool, between, line};
use app_engine::Line;
use app_retopo::around::{Cut, Laid, lay, twins};
use app_retopo::hand::{HandMesh, near_of};
use app_retopo::strip::Strip;
use app_retopo::under::{Ground, Under};
use app_ui_kit::tokens;
use egui::Pos2;
use glam::Vec3;
use std::sync::Arc;

/// Shorter than this is a tap.
const TAP: f32 = 4.0;

#[derive(Clone, Debug)]
pub struct StripHold {
    from: Pos2,
    to: Pos2,
    /// The mesh before it, and what is found about it once, from when he began to move.
    base: Option<(Arc<HandMesh>, Arc<Under>)>,
    line: Vec<Vec3>,
    part: u32,
    did: Did,
}

/// What it has become so far.
#[derive(Clone, Debug, PartialEq)]
enum Did {
    Nothing,
    Quads,
    /// A ring that joins nothing.
    Ring(Vec<Vec3>),
}

impl PartialEq for StripHold {
    fn eq(&self, other: &Self) -> bool {
        self.from == other.from && self.to == other.to
    }
}

impl App {
    pub fn press_strip(&mut self, at: Pos2) {
        self.picked.clear();
        self.choose_shape(None, None, None);
        if !self.is_in_step() {
            return;
        }
        let place = self.hover.at.map(|p| p.0);
        // A ring can begin beside the model, a strip can not.
        if place.is_none() && self.now_tool() == Tool::Strip {
            return;
        }
        self.topo();
        let part = place.map_or(0, |p| self.part_at(p));
        let line = place.into_iter().collect();
        self.hold = Hold::Strip(Box::new(StripHold { from: at, to: at, base: None, line, part, did: Did::Nothing }));
    }

    pub fn pull_strip(&mut self, eye: &Eye, held: &mut StripHold, from: Pos2, to: Pos2) {
        held.to = to;
        if held.base.is_none() {
            if to.distance(held.from) < TAP || self.take_in_hand().is_none() {
                return;
            }
            let (Some(hand), Some(d)) = (self.hand(), &self.doc) else { return };
            let source = &d.loaded.model.source;
            let model = self.has_under().then(|| Ground::new(d.loaded.tree.clone(), &source.points, &source.triangles));
            let under = Arc::new(Under::new(&hand, model));
            held.base = Some((hand, under));
        }
        let Some((base, under)) = held.base.clone() else { return };
        let mirrors = self.mirrors_now();
        let near = near_of(self.size());
        let mut mesh = (*base).clone();
        if self.now_tool() == Tool::Around {
            let Some((cut, place)) = self.cut_across(eye, held.from, to) else { return };
            held.part = self.part_at(place);
            let count = self.settings.around as usize;
            let line = under.model().and_then(|m| cut.around(m, place));
            let waiting: &[Vec3] = if held.part == self.waiting_part { &self.waiting } else { &[] };
            let laid =
                line.and_then(|line| lay(&mut mesh, &under, cut, line, count, waiting, held.part, &mirrors, near));
            held.did = match laid {
                Some(Laid::Joined(_)) => Did::Quads,
                Some(Laid::Alone(ring)) => Did::Ring(ring),
                None => Did::Nothing,
            };
            self.put_hand(if held.did == Did::Quads { mesh } else { (*base).clone() });
            return;
        }
        let least = self.size() * 0.002;
        let count = held.line.len();
        for p in between(from, to, 4.0) {
            if let Some((p, ..)) = self.under(eye, p)
                && held.line.last().is_none_or(|l| l.distance(p) > least)
            {
                held.line.push(p);
            }
        }
        if held.line.len() == count {
            return;
        }
        let strip = Strip { line: held.line.clone(), wide: self.quad_long() * self.size(), part: held.part };
        let did = strip.lay(&mut mesh, &under, &mirrors, near).is_some();
        held.did = if did { Did::Quads } else { Did::Nothing };
        self.put_hand(if did { mesh } else { (*base).clone() });
    }

    /// The flat cut through the line he drags, as deep as he looks, and where it meets the model nearest to the middle.
    fn cut_across(&self, eye: &Eye, from: Pos2, to: Pos2) -> Option<(Cut, Vec3)> {
        let steps = 24;
        let mut all: Vec<i32> = (0..=steps).collect();
        all.sort_by_key(|i| (i - steps / 2).abs());
        let place = all.into_iter().find_map(|i| self.under(eye, from.lerp(to, i as f32 / steps as f32)))?.0;
        let ((a, along), (b, other)) = (eye.ray(from), eye.ray(to));
        let far = (place - a).dot(along);
        let across = b + other * far - (a + along * far);
        let normal = across.cross(along + other).try_normalize()?;
        Some((Cut { at: a + along * far, normal }, place))
    }

    pub fn release_strip(&mut self, held: StripHold) {
        if held.base.is_none() {
            return;
        }
        let is_ring = self.now_tool() == Tool::Around;
        let Some(d) = &mut self.doc else { return };
        if held.did == Did::Quads {
            d.store.end_drag(if is_ring { "done.around" } else { "done.strip" });
            self.waiting.clear();
        } else {
            d.store.cancel_drag();
            match held.did {
                Did::Ring(ring) => (self.waiting, self.waiting_part) = (ring, held.part),
                _ => self.say_choose(if is_ring { "note.no_ring" } else { "note.no_strip" }),
            }
        }
        self.hover = Default::default();
    }

    pub fn strip_marks(&self, eye: &Eye, to: &mut Vec<Line>) {
        if self.now_tool() != Tool::Around {
            return;
        }
        let mirrors = self.mirrors_now();
        let mut ring = |points: &[Vec3]| {
            for own in twins(points, &mirrors) {
                let n = own.len();
                to.extend((0..n).map(|i| line(own[i], own[(i + 1) % n], 2.5, tokens::ACCENT)));
                to.extend(own.iter().map(|p| line(*p, *p, 7.0, tokens::ACCENT)));
            }
        };
        ring(&self.waiting);
        if let Hold::Strip(held) = &self.hold {
            if let Did::Ring(points) = &held.did {
                ring(points);
            }
            // What he drags, as far away as the model.
            let far = (self.camera.now.target - eye.ray(held.from).0).dot(eye.ray(held.from).1) * 0.5;
            let at = |p: Pos2| {
                let (from, along) = eye.ray(p);
                from + along * far
            };
            to.push(line(at(held.from), at(held.to), 1.5, tokens::TEXT));
        }
    }
}
