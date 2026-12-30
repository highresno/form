//! Automatic quads as a tool. He marks where, sees what comes, and accepts it: only then is it part of his mesh.

use crate::app::{App, Workspace};
use crate::mesh::with;
use crate::tools::{Tool, line, path};
use crate::work::{Loaded, News};
use app_engine::{Fill, Line};
use app_mesh::{NONE, QuadMesh};
use app_project::Retopo;
use app_retopo::Settings;
use app_retopo::fill::{Added, Job, Mark, fill};
use app_retopo::hand::near_of;
use app_retopo::steps::Step;
use app_ui_kit::tokens;
use egui::{Key, Modifiers, Ui};
use glam::Vec3;
use rayon::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const TWICE: f64 = 0.35;

/// Where quads are wanted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Area {
    pub marks: Vec<Mark>,
    /// The whole of these parts.
    pub parts: Vec<u32>,
    pub is_all: bool,
}

impl Area {
    pub fn is_empty(&self) -> bool {
        !self.is_all && self.parts.is_empty() && self.marks.iter().all(|m| m.away)
    }
}

/// All that says what the quads become. When it is the same, so are they.
#[derive(Clone, PartialEq)]
struct Wish {
    area: Area,
    quad: f32,
    settings: Settings,
    steps: Vec<Step>,
    mirrors: Vec<(usize, f32)>,
}

/// What came of a wish, over the mesh he had then.
pub struct Offer {
    number: u64,
    mesh: Arc<QuadMesh>,
    added: Added,
}

struct Shown {
    offer: Offer,
    lines: Vec<Line>,
    fills: Vec<Fill>,
}

#[derive(Default)]
pub struct Filling {
    pub area: Area,
    /// How long the quads are, as a part of the model. None: as those he has.
    pub quad: Option<f32>,
    asked: Option<(Wish, Arc<QuadMesh>)>,
    /// The last one asked for. Work on those before it stops.
    number: Arc<AtomicU64>,
    /// One at a time, so that a long one does not slow the next.
    turn: Arc<Mutex<()>>,
    is_waiting: bool,
    shown: Option<Shown>,
    last_press: Option<(f64, Vec3)>,
}

impl Filling {
    /// Nothing is marked any more, and what was being made is not wanted.
    pub fn clear(&mut self) {
        self.number.fetch_add(1, Ordering::Relaxed);
        *self = Self { quad: self.quad, number: self.number.clone(), turn: self.turn.clone(), ..Self::default() };
    }

    /// Takes the last mark away.
    pub fn step_back(&mut self) -> bool {
        let area = &mut self.area;
        if !area.is_all && area.marks.pop().is_none() && area.parts.pop().is_none() {
            return false;
        }
        area.is_all = false;
        true
    }

    pub fn is_waiting(&self) -> bool {
        self.is_waiting
    }

    /// Something can be accepted.
    pub fn is_ready(&self) -> bool {
        !self.is_waiting && self.shown.as_ref().is_some_and(|s| !s.offer.added.faces.is_empty())
    }
}

/// The parts it is about, and lays each of them.
fn make(loaded: &Loaded, mesh: &QuadMesh, wish: &Wish, near: f32, is_wanted: &(dyn Fn() -> bool + Sync)) -> Added {
    let source = &loaded.model.source;
    let part_of = |p: Vec3| loaded.tree.nearest(p).map(|n| source.part_of(n.triangle) as u32);
    let of_mark = |m: &Mark| {
        let mut own: Vec<u32> = Vec::new();
        let step = (m.path.len() / 80).max(1);
        for p in m.path.iter().step_by(step).chain(m.path.last()) {
            let mut all = vec![*p];
            for &(axis, at) in &wish.mirrors {
                for i in 0..all.len() {
                    let mut p = all[i];
                    p[axis] = at * 2.0 - p[axis];
                    all.push(p);
                }
            }
            own.extend(all.into_iter().filter_map(part_of));
        }
        own.sort_unstable();
        own.dedup();
        own
    };
    let marked: Vec<Vec<u32>> = wish.area.marks.iter().map(of_mark).collect();
    let mut parts: Vec<u32> = if wish.area.is_all {
        (0..loaded.part_count as u32).collect()
    } else {
        let marks = wish.area.marks.iter().zip(&marked).filter(|(m, _)| !m.away);
        marks.flat_map(|(_, p)| p).chain(&wish.area.parts).copied().collect()
    };
    parts.sort_unstable();
    parts.dedup();
    parts.retain(|p| (*p as usize) < loaded.part_count);
    let made: Vec<Added> = parts
        .into_par_iter()
        .filter_map(|part| {
            if !is_wanted() {
                return None;
            }
            let piece = loaded.piece(part as usize)?;
            // What is marked on something else that lies near is not for this one.
            let of_part = |(m, on): (&Mark, &Vec<u32>)| (m.away || on.contains(&part)).then(|| m.clone());
            let marks: Vec<Mark> = wish.area.marks.iter().zip(&marked).filter_map(of_part).collect();
            let job = Job {
                part,
                is_whole: wish.area.is_all || wish.area.parts.contains(&part),
                marks: &marks,
                quad: wish.quad,
                settings: &wish.settings,
                steps: &wish.steps,
                mirrors: &wish.mirrors,
                near,
            };
            fill(&piece, mesh, &job)
        })
        .collect();
    let mut all = Added::default();
    made.into_iter().for_each(|one| all.join(one, mesh.points.len()));
    all
}

fn show(offer: Offer) -> Shown {
    let (mesh, added) = (&offer.mesh, &offer.added);
    let count = mesh.points.len();
    let at = |i: u32| {
        let i = i as usize;
        if i < count { mesh.points[i] } else { added.points.get(i - count).copied().unwrap_or_default() }
    };
    let (mut lines, mut fills) = (Vec::new(), Vec::new());
    let (face, triangle) = (with(tokens::ACCENT, 0.42), with(tokens::MESH_TRIANGLES, 0.6));
    let mut seen = std::collections::HashSet::new();
    for f in &added.faces {
        let c = QuadMesh::corners(f);
        let color = if f[3] == NONE { triangle } else { face }.to_srgba_unmultiplied();
        fills.extend((2..c.len()).map(|i| Fill { corners: [at(c[0]), at(c[i - 1]), at(c[i])], color }));
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            if seen.insert((a.min(b), a.max(b))) {
                lines.push(line(at(a), at(b), 1.2, with(tokens::TEXT, 0.8)));
            }
        }
    }
    Shown { offer, lines, fills }
}

impl App {
    fn retopo(&self) -> Option<&Retopo> {
        self.doc.as_ref().map(|d| &d.store.get().retopo)
    }

    /// As long as those he has, else as many as the automatic ones would be.
    pub fn quad_long(&self) -> f32 {
        if let Some(part) = self.filling.quad {
            return part;
        }
        let size = self.size().max(1e-9);
        let own = self.topo.as_ref().filter(|t| t.edges.ends.len() > 3).map(|t| t.mean_edge());
        let long = own.unwrap_or_else(|| {
            let (Some(d), Some(r)) = (&self.doc, self.retopo()) else { return size * 0.03 };
            let area: f64 = d.loaded.pieces.iter().map(|p| p.area()).sum();
            (area / f64::from(r.settings.quads.max(1))).sqrt() as f32
        });
        (long / size).clamp(0.001, 0.3)
    }

    /// He let go after marking along `points`.
    pub fn mark_area(&mut self, points: Vec<Vec3>, away: bool) {
        let radius = self.reach();
        let now = self.post.ctx.input(|i| i.time);
        let Some(&first) = points.first() else { return };
        let is_tap = points.iter().all(|p| p.distance(first) < radius * 0.2);
        let is_twice = is_tap
            && self.filling.last_press.is_some_and(|(t, p)| now - t < TWICE && p.distance(first) < radius.max(1e-9));
        self.filling.last_press = (is_tap && !is_twice).then_some((now, first));
        if is_twice {
            // The first of the two was only on the way here.
            self.filling.area.marks.pop();
            let part = self.doc.as_ref().and_then(|d| {
                let near = d.loaded.tree.nearest(first)?;
                Some(d.loaded.model.source.part_of(near.triangle) as u32)
            });
            let Some(part) = part.filter(|p| self.doc.as_ref().is_some_and(|d| (*p as usize) < d.loaded.part_count))
            else {
                return;
            };
            let parts = &mut self.filling.area.parts;
            parts.retain(|p| *p != part);
            if !away {
                parts.push(part);
            }
            return;
        }
        self.filling.area.marks.push(Mark { path: points, radius, away });
    }

    pub fn mark_all(&mut self) {
        self.filling.area = Area { is_all: !self.filling.area.is_all, ..Area::default() };
    }

    /// Asks for new quads when something they depend on has changed. The window does not wait.
    pub fn keep_filling(&mut self) {
        if self.filling.area.is_empty() || self.workspace != Workspace::Retopo {
            if self.filling.asked.is_some() || !self.filling.area.is_empty() {
                self.filling.clear();
            }
            return;
        }
        if !self.hold.is_none() || !self.is_in_step() {
            return;
        }
        self.topo();
        let quad = self.quad_long() * self.size();
        let (mirrors, near) = (self.mirrors_now(), near_of(self.size()));
        let (Some(d), Some(mesh)) = (&self.doc, self.work_mesh()) else { return };
        let retopo = &d.store.get().retopo;
        let steps = retopo.now().filter(|s| s.on && s.step.is_before()).map(|s| (*s.step).clone()).collect();
        let settings = retopo.settings.clone();
        let wish = Wish { area: self.filling.area.clone(), quad, settings, steps, mirrors };
        if self.filling.asked.as_ref().is_some_and(|(w, m)| *w == wish && **m == *mesh) {
            return;
        }
        let mesh = Arc::new(mesh.clone());
        self.filling.asked = Some((wish.clone(), mesh.clone()));
        self.filling.is_waiting = true;
        let number = self.filling.number.fetch_add(1, Ordering::Relaxed) + 1;
        let (last, turn, loaded) = (self.filling.number.clone(), self.filling.turn.clone(), d.loaded.clone());
        self.post.away(move |post| {
            let is_wanted = || last.load(Ordering::Relaxed) == number;
            let _turn = turn.lock().unwrap_or_else(|e| e.into_inner());
            if !is_wanted() {
                return;
            }
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                make(&loaded, &mesh, &wish, near, &is_wanted)
            }));
            if is_wanted() {
                post.send(News::Filled(Offer { number, mesh, added: made.unwrap_or_default() }));
            }
        });
    }

    pub fn take_offer(&mut self, offer: Offer) {
        if self.filling.number.load(Ordering::Relaxed) != offer.number {
            return;
        }
        self.filling.is_waiting = false;
        if offer.added.faces.is_empty() {
            self.say_choose("note.no_room");
        }
        self.filling.shown = Some(show(offer));
    }

    /// What he saw becomes part of his mesh. The guides for it have done what they were for.
    pub fn accept_fill(&mut self) {
        if !self.filling.is_ready() || !self.is_in_step() {
            return;
        }
        let Some(shown) = self.filling.shown.take() else { return };
        let is_same = self.work_mesh().is_some_and(|m| *m == *shown.offer.mesh);
        let new = self.take_in_hand().filter(|_| is_same);
        let Some(new) = new else {
            self.cancel();
            self.filling.asked = None;
            return;
        };
        let count = new.len() as u32;
        if let Some(d) = &mut self.doc {
            d.store.drag(|p| p.retopo.steps.retain(|s| !(s.on_hand && s.step.is_before())));
        }
        let mut added = shown.offer.added;
        let did = self.change_mesh("done.fill_area", |hand, picked| {
            let first = hand.mesh.points.len() as u32;
            for i in added.faces.iter_mut().flatten().filter(|i| **i != NONE) {
                *i = if *i < count { new[*i as usize] } else { *i - count + first };
            }
            if added.faces.iter().any(|f| QuadMesh::corners(f).contains(&NONE)) {
                return false;
            }
            picked.clear();
            hand.add(&added);
            true
        });
        if did {
            self.filling.clear();
        }
    }

    pub fn fill_keys(&mut self, ui: &Ui) {
        if self.workspace != Workspace::Retopo || self.filling.area.is_empty() || !self.pen.dots.is_empty() {
            return;
        }
        let hit = |k: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if hit(Key::Enter) {
            self.accept_fill();
        }
        if hit(Key::Escape) {
            self.filling.clear();
        }
    }

    pub fn fill_marks(&self, lines: &mut Vec<Line>, fills: &mut Vec<Fill>) {
        if let Some(shown) = &self.filling.shown {
            lines.extend(&shown.lines);
            fills.extend(&shown.fills);
        }
        if self.now_tool() != Tool::Fill {
            return;
        }
        for m in &self.filling.area.marks {
            let color = if m.away { tokens::DANGER } else { tokens::ACCENT };
            path(&m.path, 2.0, with(color, 0.7), lines);
            if let [p] = m.path[..] {
                lines.push(line(p, p, 6.0, with(color, 0.7)));
            }
        }
    }
}
