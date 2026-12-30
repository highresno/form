//! The mesh worked on by hand: points, edges and faces are chosen, moved, turned, scaled, drawn out, merged, filled and
//! taken away. The first change makes what he sees his own; from then on nothing else touches it.

use crate::app::{App, Workspace};
use crate::camera::Eye;
use crate::tools::{Hold, hit};
use app_engine::{Fill, Line};
use app_labels::label;
use app_mesh::{Bvh, Edges, NONE, QuadMesh};
use app_project::{Hand, mirrors};
use app_retopo::hand::{Element, Follow, HandMesh, Kind, Picked, edge_loop, ends, followers, near_of, on_both_sides};
use app_retopo::pen::{Dot, Open, open_edges};
use app_retopo::steps::{Step, apply_on_all_sides};
use app_ui_kit::tokens;
use egui::{Color32, Key, PointerButton, Pos2, Ui};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;

/// How near the pointer a point or an edge is taken.
pub const NEAR: f32 = 12.0;
/// Shorter than this is a click.
const LEAST: f32 = 4.0;
/// With more points than this only those of the face under the pointer are looked at.
const MANY: usize = 80_000;
const TWICE: f64 = 0.35;

/// How the quads look over the model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeshLook {
    #[default]
    Topology,
    Glass,
    Wire,
    Solid,
    Parts,
}

impl MeshLook {
    pub const ALL: [Self; 5] = [Self::Topology, Self::Glass, Self::Wire, Self::Solid, Self::Parts];

    pub fn code(self) -> &'static str {
        match self {
            Self::Topology => "show.topology",
            Self::Glass => "show.glass",
            Self::Wire => "show.wire",
            Self::Solid => "show.solid",
            Self::Parts => "show.parts",
        }
    }
}

/// Which of the points, edges and faces under the pointer count.
#[derive(Clone, Copy, Default)]
pub struct Only {
    /// Of the edges, those with a face on one side.
    pub open: bool,
    /// Not what is seen from behind, through a hole.
    pub front: bool,
}

/// What the edges of a mesh are, and how much of it is his to change: text and shapes have quads of their own.
pub struct Topo {
    pub faces: Vec<[u32; 4]>,
    pub edges: Edges,
    /// The edges with a face on one side only.
    pub open: Vec<Open>,
    /// Where the points were when the free sides of the edges were found.
    places: Vec<Vec3>,
    points: usize,
}

impl Topo {
    pub fn mean_edge(&self) -> f32 {
        let long = |e: &[u32; 2]| self.places[e[0] as usize].distance(self.places[e[1] as usize]);
        self.edges.ends.iter().map(long).sum::<f32>() / self.edges.ends.len().max(1) as f32
    }
}

/// How the mesh was when he began a stroke that changes it all the way.
pub struct Live {
    base: Arc<HandMesh>,
    tree: Arc<Bvh>,
    before: Picked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    Move,
    Turn,
    Size,
}

/// What he has taken hold of.
#[derive(Clone, Debug)]
pub struct Held {
    /// The mesh as it was when he took hold.
    base: Arc<HandMesh>,
    follow: Vec<Follow>,
    grab: Grab,
    from: Pos2,
    /// What it turns and grows around, or the place he took hold of.
    middle: Vec3,
    /// The one he pressed on goes where he points.
    is_one: bool,
    pub by_key: bool,
    name: &'static str,
    has_moved: bool,
    snaps: bool,
    pub before: Picked,
    /// When he lets go where he pressed: only this one is chosen.
    click: Option<Element>,
    /// The pen holds this one. It becomes one with the point he lets go over.
    pub pen: Option<u32>,
    pub weld: Option<u32>,
}

impl PartialEq for Held {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.base, &other.base) && self.from == other.from
    }
}

pub fn with(color: Color32, part: f32) -> Color32 {
    let [r, g, b, _] = color.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (part * 255.0) as u8)
}

pub fn to_line(p: Pos2, a: Pos2, b: Pos2) -> (f32, f32) {
    let d = b - a;
    let t = ((p - a).dot(d) / d.length_sq().max(1e-9)).clamp(0.0, 1.0);
    (p.distance(a + d * t), t)
}

/// Points that become one, and the same behind every mirror.
fn both_groups(mesh: &QuadMesh, own: Vec<u32>, mirrors: &[(usize, f32)], near: f32) -> Vec<Vec<u32>> {
    let mut groups = vec![own];
    for &mirror in mirrors {
        for group in std::mem::take(&mut groups) {
            let points = Picked { kind: Kind::Point, points: group.iter().copied().collect(), ..Picked::default() };
            let both = on_both_sides(mesh, &points, &[mirror], near).points;
            let twin: Vec<u32> = both.iter().copied().filter(|p| !points.points.contains(p)).collect();
            let (axis, at) = mirror;
            let crosses = group.iter().any(|p| (mesh.points[*p as usize][axis] - at).abs() < near);
            // On the mirror, or on both sides of it: all of it becomes one.
            if crosses || twin.len() < group.len() {
                groups.push(both.into_iter().collect());
            } else {
                groups.extend([group, twin]);
            }
        }
    }
    groups
}

impl App {
    /// The mesh he works on by hand is the one that is seen.
    fn is_by_hand(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.store.get().retopo.is_by_hand())
    }

    /// The mesh the choice is about. Its first faces are the first ones on the screen too.
    pub fn work_mesh(&self) -> Option<&QuadMesh> {
        let d = self.doc.as_ref()?;
        let retopo = &d.store.get().retopo;
        match retopo.hand.as_ref().filter(|_| retopo.by_hand) {
            Some(h) => Some(&h.0.mesh),
            None => d.shaped.as_ref().map(|s| &*s.surface.mesh),
        }
    }

    /// What is on the screen is what he works on, and not how it was a moment ago.
    pub fn is_in_step(&self) -> bool {
        let Some(d) = &self.doc else { return false };
        let Some(s) = &d.shaped else { return false };
        let (now, seen) = (&d.store.get().retopo, &s.project.retopo);
        now.by_hand == seen.by_hand && (!now.is_by_hand() || now.hand == seen.hand)
    }

    fn first_form_part(&self) -> u32 {
        self.doc.as_ref().map_or(u32::MAX, |d| d.loaded.part_count as u32)
    }

    pub fn topo(&mut self) -> Option<Arc<Topo>> {
        let first = self.first_form_part();
        let mesh = self.work_mesh()?;
        let count = mesh.part.iter().position(|p| *p >= first).unwrap_or(mesh.faces.len());
        let faces = &mesh.faces[..count];
        let old = self.topo.as_ref().filter(|t| t.faces == faces);
        if let Some(t) = old.filter(|t| t.places == mesh.points) {
            return Some(t.clone());
        }
        let own = QuadMesh { points: mesh.points.clone(), faces: faces.to_vec(), part: Vec::new() };
        let edges = old.map_or_else(|| own.edges(), |t| t.edges.clone());
        let points = own.faces.iter().flat_map(QuadMesh::corners).max().map_or(0, |p| *p as usize + 1);
        let open = open_edges(&own, &edges);
        let topo = Arc::new(Topo { edges, open, places: own.points, faces: own.faces, points });
        self.topo = Some(topo.clone());
        Some(topo)
    }

    pub fn mirrors_now(&self) -> Vec<(usize, f32)> {
        self.doc.as_ref().map(|d| mirrors(&d.store.get().retopo, d.loaded.main())).unwrap_or_default()
    }

    /// Whether what he moves stays on the model. On the mesh of the file itself it would never leave its own surface.
    pub fn snaps(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| {
            let retopo = &d.store.get().retopo;
            retopo.snap.unwrap_or(!retopo.keep || d.loaded.has_two())
        })
    }

    /// The model is shown under the quads: he lays them over it.
    pub fn has_under(&self) -> bool {
        self.snaps() && self.doc.as_ref().is_some_and(|d| !d.loaded.model.source.points.is_empty())
    }

    // ---- what is under the pointer ----

    /// Nothing lies in front of it.
    pub fn is_seen(&self, eye: &Eye, p: Vec3) -> bool {
        let Some(d) = &self.doc else { return false };
        let Some(at) = eye.point(p) else { return false };
        let ray = eye.ray(at);
        let far = (p - ray.0).dot(ray.1);
        let size = self.size();
        let is_free = |hit: Option<(Vec3, Vec3, u32)>, slack: f32| {
            hit.is_none_or(|(q, ..)| (q - ray.0).dot(ray.1) > far - size * slack)
        };
        let s = &d.loaded.model.source;
        d.shaped.as_ref().is_none_or(|s| is_free(s.hit(ray), 0.004))
            && (!self.has_under() || is_free(hit(&d.loaded.tree, |t| s.corners(t as usize), ray), 0.03))
    }

    /// The point, edge or face at a place on the screen.
    pub fn element_at(&mut self, eye: &Eye, at: Pos2) -> Option<Element> {
        self.near_element(eye, at, self.picked.kind, Only::default())
    }

    pub fn near_element(&mut self, eye: &Eye, at: Pos2, kind: Kind, only: Only) -> Option<Element> {
        if !self.is_in_step() {
            return None;
        }
        let topo = self.topo()?;
        let d = self.doc.as_ref()?;
        let shaped = d.shaped.as_ref()?;
        let face = shaped.hit(eye.ray(at)).filter(|(p, ..)| self.is_seen(eye, *p)).map(|(.., t)| shaped.face(t));
        let face = face.filter(|f| (*f as usize) < topo.faces.len());
        let mesh = self.work_mesh()?;
        let is_front = |f: usize| mesh.area_normal(f).dot(eye.towards(mesh.center(f))) > 0.0;
        if kind == Kind::Face {
            return face.filter(|f| !only.front || is_front(*f as usize)).map(Element::Face);
        }
        let has_front = |e: Element| {
            let own: Vec<u32> = match e {
                Element::Point(p) => vec![p],
                Element::Edge(e) => e.to_vec(),
                Element::Face(_) => Vec::new(),
            };
            topo.faces.iter().enumerate().any(|(f, face)| own.iter().all(|p| face.contains(p)) && is_front(f))
        };
        let screen = |i: u32| eye.point(mesh.points[i as usize]);
        let mut near: Vec<(f32, Element, Vec3)> = Vec::new();
        let is_many = topo.points > MANY;
        if kind == Kind::Point {
            let mut look = |i: u32| {
                if let Some(far) = screen(i).map(|p| p.distance(at)).filter(|d| *d < NEAR) {
                    near.push((far, Element::Point(i), mesh.points[i as usize]));
                }
            };
            match face {
                Some(f) if is_many => QuadMesh::corners(&topo.faces[f as usize]).iter().for_each(|i| look(*i)),
                _ if is_many => {}
                _ => (0..topo.points as u32).for_each(look),
            }
        } else {
            let mut look = |e: u32| {
                let [a, b] = topo.edges.ends[e as usize];
                if only.open && topo.edges.faces[e as usize][1] != NONE {
                    return;
                }
                let (Some(p), Some(q)) = (screen(a), screen(b)) else { return };
                let (far, t) = to_line(at, p, q);
                if far < NEAR {
                    let place = mesh.points[a as usize].lerp(mesh.points[b as usize], t);
                    near.push((far, Element::Edge(ends(a, b)), place));
                }
            };
            match face {
                Some(f) if is_many => {
                    topo.edges.of_face[f as usize].iter().filter(|e| **e != NONE).for_each(|e| look(*e));
                }
                _ if is_many => {}
                _ => (0..topo.edges.ends.len() as u32).for_each(look),
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.into_iter()
            .take(12)
            .find(|(_, e, p)| self.is_seen(eye, *p) && (!only.front || has_front(*e)))
            .map(|(_, e, _)| e)
    }

    // ---- choosing ----

    pub fn pick_kind(&mut self, kind: Kind) {
        let mut picked = std::mem::take(&mut self.picked);
        if let Some(mesh) = self.work_mesh() {
            picked.turn_to(kind, mesh);
        }
        picked.kind = kind;
        self.picked = picked;
        self.tool[Workspace::Retopo as usize] = crate::tools::Tool::Select;
        self.hover = Default::default();
    }

    /// He pressed with Select. False: there was nothing of the mesh there.
    pub fn press_element(&mut self, ui: &Ui, eye: &Eye, at: Pos2) -> bool {
        let Some(e) = self.element_at(eye, at) else { return false };
        self.choose_shape(None, None, None);
        let (now, shift) = ui.input(|i| (i.time, i.modifiers.shift));
        let is_twice = self.last_pick.is_some_and(|(t, p)| now - t < TWICE && p.distance(at) < LEAST);
        self.last_pick = (!is_twice).then_some((now, at));
        // Faces lie everywhere, so a drag over them draws a rectangle, unless he holds what is chosen.
        if self.picked.kind == Kind::Face && !is_twice && (shift || !self.picked.has(e)) {
            self.hold = Hold::Box { from: at, to: at, add: shift, click: Some(e) };
            return true;
        }
        if shift {
            let is_on = self.picked.has(e);
            self.picked.put(e, !is_on);
            return true;
        }
        let was = self.picked.clone();
        if !was.has(e) {
            self.picked.clear();
            self.picked.put(e, true);
        }
        if is_twice {
            let mut whole = self.picked.clone();
            if let Some(mesh) = self.work_mesh() {
                whole.grow_whole(mesh);
            }
            self.picked = whole;
            return true;
        }
        self.take_hold(Grab::Move, at, false, "done.move");
        if let Hold::Mesh(held) = &mut self.hold {
            held.click = Some(e);
            held.before = was;
        }
        true
    }

    /// All around, from the edge under the pointer.
    pub fn pick_loop(&mut self, eye: &Eye, at: Pos2, add: bool) {
        if self.workspace != Workspace::Retopo {
            return;
        }
        let kind = self.picked.kind;
        self.picked.kind = Kind::Edge;
        let found = self.element_at(eye, at);
        self.picked.kind = kind;
        let (Some(Element::Edge(e)), Some(topo)) = (found, self.topo()) else { return };
        let Some(start) = topo.edges.ends.iter().position(|o| ends(o[0], o[1]) == e) else { return };
        let mut new = Picked { kind, ..Picked::default() };
        if kind == Kind::Face {
            let Some(mesh) = self.work_mesh() else { return };
            let (row, _) = app_retopo::steps::ring(mesh, &topo.edges, start as u32);
            new.faces = row.iter().map(|(f, _)| *f).filter(|f| (*f as usize) < topo.faces.len()).collect();
        } else {
            for i in edge_loop(&topo.edges, start as u32) {
                let [a, b] = topo.edges.ends[i as usize];
                match kind {
                    Kind::Point => new.points.extend([a, b]),
                    _ => _ = new.edges.insert(ends(a, b)),
                }
            }
        }
        if add {
            new.points.extend(&self.picked.points);
            new.edges.extend(&self.picked.edges);
            new.faces.extend(&self.picked.faces);
        }
        self.choose_shape(None, None, None);
        self.picked = new;
        self.tool[Workspace::Retopo as usize] = crate::tools::Tool::Select;
    }

    /// What lies in the rectangle he drew and can be seen.
    pub fn end_box(&mut self, eye: &Eye, from: Pos2, to: Pos2, add: bool, click: Option<Element>) {
        if !add {
            self.picked.clear();
            self.choose_shape(None, None, None);
        }
        let rect = egui::Rect::from_two_pos(from, to);
        if rect.width().max(rect.height()) < LEAST {
            if let Some(e) = click {
                let is_on = self.picked.has(e);
                self.picked.put(e, !is_on);
            }
            return;
        }
        if !self.is_in_step() {
            return;
        }
        let (Some(topo), Some(mesh)) = (self.topo(), self.work_mesh()) else { return };
        let inside: Vec<bool> = mesh.points[..topo.points.min(mesh.points.len())]
            .iter()
            .map(|p| eye.point(*p).is_some_and(|s| rect.contains(s)))
            .collect();
        let mut new = self.picked.clone();
        // A model with very many points is only looked through where he drew.
        let is_in = |p: Vec3| eye.point(p).is_some_and(|s| rect.contains(s)) && self.is_seen(eye, p);
        match new.kind {
            Kind::Point => {
                let all = (0..inside.len()).filter(|&i| inside[i] && self.is_seen(eye, mesh.points[i]));
                new.points.extend(all.map(|i| i as u32));
            }
            Kind::Edge => {
                let all = topo.edges.ends.iter().filter(|e| e.iter().all(|p| inside[*p as usize]));
                let middle = |e: &[u32; 2]| (mesh.points[e[0] as usize] + mesh.points[e[1] as usize]) / 2.0;
                new.edges.extend(all.filter(|e| is_in(middle(e))).map(|e| ends(e[0], e[1])));
            }
            Kind::Face => {
                new.faces.extend((0..topo.faces.len()).filter(|&f| is_in(mesh.center(f))).map(|f| f as u32));
            }
        }
        self.picked = new;
    }

    /// After a step back or new quads: only what is still there is chosen.
    pub fn tidy_picked(&mut self, old: Option<&[[u32; 4]]>) {
        let mut picked = std::mem::take(&mut self.picked);
        match self.work_mesh() {
            Some(mesh) if old.is_some_and(|o| o == mesh.faces) => picked.tidy(mesh),
            _ => picked.clear(),
        }
        self.picked = picked;
        self.pen.dots.clear();
    }

    // ---- changing ----

    /// What he sees becomes his, as part of what is being done. Gives the new number of every point.
    pub fn take_in_hand(&mut self) -> Option<Vec<u32>> {
        if self.is_by_hand() {
            return Some((0..self.work_mesh()?.points.len() as u32).collect());
        }
        let d = self.doc.as_mut()?;
        let shaped = d.shaped.as_ref().filter(|s| s.project.retopo == d.store.get().retopo)?;
        let shown = shaped.surface.mesh.clone();
        let (first, low) = (d.loaded.part_count as u32, d.loaded.low.clone());
        let mut new = Vec::new();
        d.store.drag(|p| {
            let uvs = if p.retopo.keep { app_project::file_places(&shown, &low) } else { None };
            new = p.take_in_hand(&shown, first, uvs);
        });
        self.picked.renumber(&new);
        Some(new)
    }

    pub fn hand(&self) -> Option<Arc<HandMesh>> {
        self.doc.as_ref()?.store.get().retopo.hand.as_ref().map(|h| h.0.clone())
    }

    pub fn put_hand(&mut self, mesh: HandMesh) {
        if let Some(d) = &mut self.doc {
            d.store.drag(|p| p.retopo.hand = Some(Hand::new(mesh)));
        }
    }

    /// One change of the mesh. When `change` gives false nothing has happened.
    pub fn change_mesh(&mut self, name: &'static str, change: impl FnOnce(&mut HandMesh, &mut Picked) -> bool) -> bool {
        if !self.is_in_step() && !self.is_by_hand() {
            return false;
        }
        let before = self.picked.clone();
        let did = self.take_in_hand().is_some() && {
            let Some(mut mesh) = self.hand().map(Arc::unwrap_or_clone) else { return false };
            let mut picked = self.picked.clone();
            let did = change(&mut mesh, &mut picked);
            if did {
                self.put_hand(mesh);
                self.picked = picked;
            }
            did
        };
        if let Some(d) = &mut self.doc {
            if did {
                d.store.end_drag(name);
            } else {
                d.store.cancel_drag();
                self.picked = before;
            }
        }
        self.hover = Default::default();
        did
    }

    /// A loop, or smoothing, on the mesh itself. `live`: he is still at it, and `base` is how it was when he began.
    pub fn step_on_mesh(&mut self, name: &'static str, step: &Step, live: bool) {
        let before = self.picked.clone();
        if self.live.is_none() && self.take_in_hand().is_none() {
            return;
        }
        if live && self.live.is_none() {
            let tree = self.doc.as_ref().and_then(|d| d.shaped.as_ref()).map(|s| s.surface.tree.clone());
            self.live = self.hand().zip(tree).map(|(base, tree)| Live { base, tree, before });
        }
        let mirrors = self.mirrors_now();
        let snaps = self.snaps();
        let base = self.live.as_ref().map(|l| l.base.clone()).or_else(|| self.hand());
        let (Some(d), Some(hand)) = (&self.doc, base) else { return };
        // Without the model to lie on, smoothing still keeps to the shape it began with.
        let own = self.live.as_ref().map(|l| l.tree.clone());
        let ground =
            if snaps { Some(d.loaded.tree.clone()) } else { own.filter(|_| matches!(step, Step::Relax { .. })) };
        let mut mesh = Arc::unwrap_or_clone(hand);
        let count = mesh.mesh.faces.len();
        let did = apply_on_all_sides(&mut mesh, step, &mirrors, ground.as_deref());
        if did {
            if mesh.mesh.faces.len() != count {
                self.picked.clear();
            }
            self.put_hand(mesh);
        }
        if let (Some(d), false) = (&mut self.doc, live) {
            if did { d.store.end_drag(name) } else { d.store.cancel_drag() }
        }
    }

    fn middle_of_picked(&self) -> Option<Vec3> {
        let mesh = self.work_mesh()?;
        let all = self.picked.all_points(mesh);
        let sum: Vec3 = all.iter().filter_map(|p| mesh.points.get(*p as usize)).sum();
        (!all.is_empty()).then(|| sum / all.len() as f32)
    }

    /// Around what is chosen of the mesh.
    pub fn picked_points(&self) -> Vec<Vec3> {
        let Some(mesh) = self.work_mesh() else { return Vec::new() };
        self.picked.all_points(mesh).iter().filter_map(|p| mesh.points.get(*p as usize)).copied().collect()
    }

    /// What is chosen follows the pointer from now on.
    pub fn take_hold(&mut self, grab: Grab, from: Pos2, by_key: bool, name: &'static str) {
        let before = self.picked.clone();
        let Some(mesh) = self.work_mesh() else { return };
        let points = self.picked.all_points(mesh);
        let Some(middle) = self.middle_of_picked() else { return };
        let follow = followers(mesh, &points, &self.mirrors_now(), middle, near_of(self.size()));
        self.hold_points(follow, grab, from, middle, by_key, name, before);
    }

    #[allow(clippy::too_many_arguments)]
    fn hold_points(
        &mut self,
        follow: Vec<Follow>,
        grab: Grab,
        from: Pos2,
        middle: Vec3,
        by_key: bool,
        name: &'static str,
        before: Picked,
    ) {
        let Some(mesh) = self.work_mesh() else { return };
        // Only read until he moves: the mesh he sees is not made his by a click.
        let base = match self.hand().filter(|_| self.is_by_hand()) {
            Some(h) => h,
            None => Arc::new(HandMesh::from(mesh.clone())),
        };
        let is_one = !by_key && self.picked.kind == Kind::Point && self.picked.points.len() == 1;
        let snaps = self.snaps();
        self.hold = Hold::Mesh(Box::new(Held {
            base,
            follow,
            grab,
            from,
            middle,
            is_one,
            by_key,
            name,
            has_moved: false,
            snaps,
            before,
            click: None,
            pen: None,
            weld: None,
        }));
        self.hold_flat = false;
    }

    /// Moves what he holds to where the pointer is.
    pub fn pull_mesh(&mut self, eye: &Eye, to: Pos2, step: bool) {
        let Hold::Mesh(held) = &self.hold else { return };
        let mut held = held.clone();
        if !held.has_moved && !held.by_key && to.distance(held.from) < LEAST {
            return;
        }
        if !held.has_moved && !self.is_by_hand() {
            let (Some(new), Some(base)) = (self.take_in_hand(), self.hand()) else {
                self.hold = Hold::None;
                return;
            };
            // The numbers of the points can change when text and shapes are left out.
            let to = |p: u32| new.get(p as usize).copied().filter(|p| *p != NONE);
            held.follow.retain_mut(|f| {
                let found = to(f.point).zip(to(f.lead));
                (f.point, f.lead) = found.unwrap_or((f.point, f.lead));
                found.is_some()
            });
            held.base = base;
        }
        held.has_moved = true;
        if held.pen.is_some() {
            let own: Vec<u32> = held.follow.iter().map(|f| f.point).collect();
            held.weld = self.point_near(eye, to, &own);
        }
        let mirrors = self.mirrors_now();
        let mut mesh = (*held.base).clone();
        let new = self.new_places(eye, &held, to, step);
        for f in &held.follow {
            if let (Some(p), Some(slot)) = (new.get(&f.lead), mesh.mesh.points.get_mut(f.point as usize)) {
                *slot = f.place(*p, &mirrors);
            }
        }
        if held.snaps && !mirrors.is_empty() {
            // What stands on a mirror was put back there, and may have left the model.
            if let Some(d) = &self.doc {
                for f in &held.follow {
                    if let Some(slot) = mesh.mesh.points.get_mut(f.point as usize) {
                        let near = d.loaded.tree.nearest(*slot).map_or(*slot, |n| n.point);
                        *slot = f.place_on_mirror(near, &mirrors);
                    }
                }
            }
        }
        self.put_hand(mesh);
        self.hold = Hold::Mesh(held);
    }

    /// Where each leading point goes.
    fn new_places(&self, eye: &Eye, held: &Held, to: Pos2, step: bool) -> std::collections::HashMap<u32, Vec3> {
        let leads: BTreeSet<u32> = held.follow.iter().map(|f| f.lead).collect();
        let points = &held.base.mesh.points;
        let middle = eye.point(held.middle).unwrap_or(held.from);
        let back = eye.towards(held.middle);
        // On a plane through what he holds, facing him.
        let on_plane = |at: Pos2| {
            let (from, along) = eye.ray(at);
            let slope = along.dot(back);
            if slope.abs() < 1e-6 { held.middle } else { from + along * ((held.middle - from).dot(back) / slope) }
        };
        let (a, b) = (held.from - middle, to - middle);
        let by = on_plane(to) - on_plane(held.from);
        let mut turn = -(b.angle() - a.angle());
        if step {
            turn = (turn.to_degrees() / 15.0).round().to_radians() * 15.0;
        }
        let mut size = b.length() / a.length().max(8.0);
        if step {
            size = (size * 10.0).round() / 10.0;
        }
        let spin = glam::Quat::from_axis_angle(back, turn);
        let Some(d) = &self.doc else { return Default::default() };
        let source = &d.loaded.model.source;
        let ground = |ray| hit(&d.loaded.tree, |t| source.corners(t as usize), ray).map(|h| h.0);
        let size_of_all = self.size();
        let place = |i: u32| -> Option<(u32, Vec3)> {
            let p = *points.get(i as usize)?;
            let new = match held.grab {
                Grab::Move => p + by,
                Grab::Turn => held.middle + spin * (p - held.middle),
                Grab::Size => held.middle + (p - held.middle) * size,
            };
            if !held.snaps {
                return Some((i, new));
            }
            let near = d.loaded.tree.nearest(new).map_or(new, |n| n.point);
            // What he can see goes to where he points; what is behind only follows along the surface.
            let was_seen =
                eye.point(p).and_then(|s| ground(eye.ray(s))).is_some_and(|q| q.distance(p) < size_of_all * 0.02);
            let seen = if was_seen { eye.point(new).and_then(|s| ground(eye.ray(s))) } else { None };
            let is_far = |q: &Vec3| q.distance(p) > (new.distance(p) * 3.0).max(size_of_all * 0.02);
            let is_exact = held.is_one && held.grab == Grab::Move;
            Some((i, seen.filter(|q| is_exact || !is_far(q)).unwrap_or(near)))
        };
        leads.into_iter().filter_map(place).collect()
    }

    pub fn release_mesh(&mut self) {
        let Hold::Mesh(held) = std::mem::take(&mut self.hold) else { return };
        if held.has_moved && held.pen.is_some() {
            self.weld(&held);
        }
        let Some(d) = &mut self.doc else { return };
        if held.has_moved {
            d.store.end_drag(held.name);
            return;
        }
        // Nothing was moved: what was drawn out goes away again, and a click chooses one.
        d.store.cancel_drag();
        match held.click {
            Some(e) => {
                self.picked.clear();
                self.picked.put(e, true);
            }
            None => self.picked = held.before,
        }
        if let Some(p) = held.pen {
            self.put_dots(&[Dot::Point(p)]);
        }
    }

    /// The point he held becomes one with the one he let go over, and the same behind every mirror.
    fn weld(&mut self, held: &Held) {
        let (Some(to), Some(lead), Some(hand)) = (held.weld, held.follow.first().map(|f| f.lead), self.hand()) else {
            return;
        };
        let mirrors = self.mirrors_now();
        // Who belongs together is found while no two points lie in the same place.
        let groups = both_groups(&held.base.mesh, vec![to, lead], &mirrors, near_of(self.size()));
        let groups: Vec<(Vec<u32>, Vec3)> = groups
            .into_iter()
            .filter_map(|g| {
                let stays = g.iter().find(|p| !held.follow.iter().any(|f| f.point == **p)).or(g.first())?;
                let at = *held.base.mesh.points.get(*stays as usize)?;
                Some((g, at))
            })
            .collect();
        let mut mesh = Arc::unwrap_or_clone(hand);
        mesh.merge(&groups);
        self.put_hand(mesh);
        self.pen.dots.clear();
    }

    /// Everything is as it was before he took hold.
    pub fn drop_mesh(&mut self) {
        if let Some(live) = self.live.take() {
            self.picked = live.before;
        }
        if let Hold::Mesh(held) = std::mem::take(&mut self.hold) {
            self.picked = held.before;
        }
    }

    /// What follows the pointer without a button held, until he presses.
    pub fn carry_mesh(&mut self, ui: &Ui) {
        let Hold::Mesh(held) = &self.hold else { return };
        if !held.by_key {
            return;
        }
        let (at, stop, done, step, moved) = ui.input(|i| {
            let stop = i.key_pressed(Key::Escape) || i.pointer.button_pressed(PointerButton::Secondary);
            let done = i.pointer.button_pressed(PointerButton::Primary) || i.key_pressed(Key::Enter);
            (i.pointer.latest_pos(), stop, done, i.modifiers.command, i.pointer.delta() != egui::Vec2::ZERO)
        });
        if stop {
            self.cancel();
            return;
        }
        if let (Some(at), Some(eye), true) = (at, self.space_eye, moved) {
            self.pull_mesh(&eye, at, step);
        }
        if done {
            self.release_mesh();
            self.hold = Hold::Swallow;
        }
    }

    // ---- the keys ----

    /// 1 2 3, G R S, E, M and F, as in Blender.
    pub fn mesh_keys(&mut self, ui: &Ui) {
        if self.workspace != Workspace::Retopo {
            return;
        }
        let hit = |k: Key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        for (key, kind) in [(Key::Num1, Kind::Point), (Key::Num2, Kind::Edge), (Key::Num3, Kind::Face)] {
            if hit(key) {
                self.pick_kind(kind);
            }
        }
        for (key, grab) in [(Key::G, Grab::Move), (Key::R, Grab::Turn), (Key::S, Grab::Size)] {
            if hit(key) && self.hold.is_none() {
                self.grab_picked(ui, grab);
            }
        }
        if hit(Key::E) {
            self.extrude(ui);
        }
        if hit(Key::M) {
            self.merge();
        }
        // With nothing to fill between, F shows what is chosen, as everywhere else.
        if self.picked.kind != Kind::Face && !self.picked.is_empty() && hit(Key::F) {
            self.fill_between();
        }
    }

    pub fn say_choose(&mut self, code: &str) {
        self.say("cursor", label(code).to_owned());
    }

    fn grab_picked(&mut self, ui: &Ui, grab: Grab) {
        let (Some(eye), Some(from)) = (self.space_eye, ui.input(|i| i.pointer.latest_pos())) else { return };
        if self.picked.is_empty()
            && grab == Grab::Move
            && let Some(e) = self.element_at(&eye, from)
        {
            self.picked.put(e, true);
        }
        if self.picked.is_empty() {
            self.say_choose("note.choose_mesh");
            return;
        }
        let name = match grab {
            Grab::Move => "done.move",
            Grab::Turn => "done.turn",
            Grab::Size => "done.size",
        };
        self.take_hold(grab, from, true, name);
    }

    /// New faces from open edges or around faces, which follow the pointer at once.
    fn extrude(&mut self, ui: &Ui) {
        let (Some(_), Some(from)) = (self.space_eye, ui.input(|i| i.pointer.latest_pos())) else { return };
        if self.picked.is_empty() {
            self.say_choose("note.choose_open");
            return;
        }
        let before = self.picked.clone();
        if !self.is_in_step() && !self.is_by_hand() || self.take_in_hand().is_none() {
            return;
        }
        let (Some(hand), Some(middle)) = (self.hand(), self.middle_of_picked()) else { return };
        let (mirrors, near) = (self.mirrors_now(), near_of(self.size()));
        let own = self.picked.all_points(&hand.mesh);
        let both = on_both_sides(&hand.mesh, &self.picked, &mirrors, near);
        let mut mesh = (*hand).clone();
        let Some(made) = mesh.extrude(&both) else {
            if let Some(d) = &mut self.doc {
                d.store.cancel_drag();
            }
            self.picked = before;
            self.say_choose("note.choose_open");
            return;
        };
        let to = |p: u32| made.get(&p).copied().unwrap_or(p);
        // Who follows whom is found while no two points lie in the same place.
        let mut follow = followers(&hand.mesh, &own, &mirrors, middle, near);
        follow.iter_mut().for_each(|f| (f.point, f.lead) = (to(f.point), to(f.lead)));
        let mut picked = self.picked.clone();
        picked.points = picked.points.iter().filter_map(|p| made.get(p).copied()).collect();
        picked.edges = picked.edges.iter().filter_map(|[a, b]| Some(ends(*made.get(a)?, *made.get(b)?))).collect();
        follow.retain(|f| picked.kind == Kind::Face || made.values().any(|p| *p == f.point));
        self.put_hand(mesh);
        self.picked = picked;
        self.tool[Workspace::Retopo as usize] = crate::tools::Tool::Select;
        self.hold_points(follow, Grab::Move, from, middle, true, "done.extrude", before);
    }

    /// All chosen points become one in the middle of them.
    fn merge(&mut self) {
        let Some(mesh) = self.work_mesh() else { return };
        if self.picked.all_points(mesh).len() < 2 {
            self.say_choose("note.choose_two");
            return;
        }
        let (mirrors, near) = (self.mirrors_now(), near_of(self.size()));
        let ground = self.doc.as_ref().filter(|_| self.snaps()).map(|d| d.loaded.tree.clone());
        self.change_mesh("done.merge", |hand, picked| {
            let own: Vec<u32> = picked.all_points(&hand.mesh).into_iter().collect();
            let groups: Vec<(Vec<u32>, Vec3)> = both_groups(&hand.mesh, own, &mirrors, near)
                .into_iter()
                .map(|g| {
                    let middle = g.iter().map(|p| hand.mesh.points[*p as usize]).sum::<Vec3>() / g.len() as f32;
                    let at = ground.as_ref().and_then(|t| t.nearest(middle)).map_or(middle, |n| n.point);
                    (g, at)
                })
                .collect();
            let first = groups[0].0[0];
            let new = hand.merge(&groups);
            picked.clear();
            if let (Kind::Point, Some(p)) = (picked.kind, new.get(first as usize).filter(|p| **p != NONE)) {
                picked.points.insert(*p);
            }
            true
        });
    }

    /// A face between three or four points, or two edges.
    fn fill_between(&mut self) {
        let Some(mesh) = self.work_mesh() else { return };
        let points = self.picked.all_points(mesh);
        if points.len() > 4 {
            self.close_hole();
            return;
        }
        if points.len() < 3 {
            self.say_choose("note.choose_fill");
            return;
        }
        let up = self.space_eye.zip(self.middle_of_picked()).map_or(Vec3::Z, |(e, m)| e.towards(m));
        let (mirrors, near) = (self.mirrors_now(), near_of(self.size()));
        let did = self.change_mesh("done.fill", |hand, picked| {
            let own: Vec<u32> = picked.all_points(&hand.mesh).into_iter().collect();
            if !hand.fill(&own, up) {
                return false;
            }
            let mut all = vec![(own, up)];
            for &(axis, at) in &mirrors {
                for (group, up) in all.clone() {
                    let flip = |p: Vec3| {
                        let mut p = p;
                        p[axis] = 2.0 * at - p[axis];
                        p
                    };
                    let twins: Vec<u32> = group
                        .iter()
                        .filter_map(|p| {
                            let to = flip(hand.mesh.points[*p as usize]);
                            app_retopo::steps::nearest_point(&hand.mesh, to)
                                .filter(|q| hand.mesh.points[*q as usize].distance(to) < near)
                        })
                        .collect();
                    let mut up = up;
                    up[axis] = -up[axis];
                    if twins.len() == group.len() && hand.fill(&twins, up) {
                        all.push((twins, up));
                    }
                }
            }
            true
        });
        if !did {
            self.say_choose("note.no_fill");
        }
    }

    /// A whole rim is chosen, or two.
    fn close_hole(&mut self) {
        let (mirrors, near) = (self.mirrors_now(), near_of(self.size()));
        let ground = self.doc.as_ref().filter(|_| self.has_under()).map(|d| d.loaded.tree.clone());
        let did = self.change_mesh("done.fill", |hand, picked| {
            let own = picked.all_points(&hand.mesh);
            hand.close(&own, ground.as_deref(), &mirrors, near)
        });
        if !did {
            self.say_choose("note.choose_rim");
        }
    }

    pub fn delete_picked(&mut self) {
        let (mirrors, near) = (self.mirrors_now(), near_of(self.size()));
        self.change_mesh("done.delete", |hand, picked| {
            let both = on_both_sides(&hand.mesh, picked, &mirrors, near);
            picked.clear();
            hand.delete(&both)
        });
    }

    // ---- how it looks ----

    /// What is chosen and what is under the pointer.
    pub fn mesh_marks(&self, lines: &mut Vec<Line>, fills: &mut Vec<Fill>) {
        if self.workspace != Workspace::Retopo || self.show == crate::app::Show::Source {
            return;
        }
        let Some(mesh) = self.work_mesh() else { return };
        self.pen_marks(lines, fills);
        self.fill_marks(lines, fills);
        let mut face = |f: u32, color: Color32| {
            let Some(own) = mesh.faces.get(f as usize) else { return };
            let c: Vec<Vec3> = QuadMesh::corners(own).iter().map(|i| mesh.points[*i as usize]).collect();
            let color = color.to_srgba_unmultiplied();
            fills.extend((2..c.len()).map(|i| Fill { corners: [c[0], c[i - 1], c[i]], color }));
        };
        let at = |p: &u32| mesh.points.get(*p as usize).copied();
        self.picked.faces.iter().for_each(|f| face(*f, with(tokens::ACCENT, 0.45)));
        for [a, b] in &self.picked.edges {
            if let (Some(a), Some(b)) = (at(a), at(b)) {
                lines.push(crate::tools::line(a, b, 3.5, tokens::ACCENT));
            }
        }
        for p in self.picked.points.iter().filter_map(at) {
            lines.push(crate::tools::line(p, p, 9.0, tokens::ACCENT));
        }
        if !self.is_in_step() {
            return;
        }
        match self.hover.element {
            Some(Element::Face(f)) => face(f, with(tokens::TEXT, 0.16)),
            Some(Element::Edge([a, b])) => {
                if let (Some(a), Some(b)) = (at(&a), at(&b)) {
                    lines.push(crate::tools::line(a, b, 3.0, tokens::TEXT));
                }
            }
            Some(Element::Point(p)) => {
                lines.extend(at(&p).map(|p| crate::tools::line(p, p, 10.0, tokens::TEXT)));
            }
            None => {}
        }
    }

    /// The lines of the quads, in the look he has chosen.
    pub fn mesh_lines(&self, to: &mut Vec<Line>) {
        let Some(shaped) = self.doc.as_ref().and_then(|d| d.shaped.as_ref()) else { return };
        let (mesh, edges) = (&shaped.surface.mesh, &shaped.edges);
        let look = self.settings.mesh_look;
        let is_dense = edges.ends.len() > crate::view::MOST_LINES;
        let (width, color) = match look {
            MeshLook::Topology => (1.0, with(tokens::TEXT, 0.5)),
            MeshLook::Glass => (1.0, with(tokens::TEXT, 0.75)),
            MeshLook::Wire => (1.4, tokens::ACCENT),
            MeshLook::Solid | MeshLook::Parts => (1.0, with(Color32::BLACK, 0.75)),
        };
        let point = |i: u32| mesh.points[i as usize];
        let mut around = vec![(0u32, false); mesh.points.len()];
        for (own, faces) in edges.ends.iter().zip(&edges.faces) {
            let is_open = faces[1] == NONE;
            for p in own {
                around[*p as usize].0 += 1;
                around[*p as usize].1 |= is_open;
            }
            let [a, b] = own.map(point);
            if is_open && look == MeshLook::Topology {
                to.push(crate::tools::line(a, b, 3.0, tokens::MESH_OPEN));
            } else if is_open {
                to.push(crate::tools::line(a, b, width * 2.0, color));
            } else if !is_dense {
                to.push(crate::tools::line(a, b, width, color));
            }
        }
        if is_dense {
            return;
        }
        if look == MeshLook::Topology {
            for face in mesh.faces.iter().filter(|f| f[3] == NONE) {
                face[..3].iter().for_each(|p| around[*p as usize].1 = true);
            }
            for (i, (count, is_out)) in around.iter().enumerate() {
                let color = match count {
                    3 => tokens::MESH_THREE,
                    5.. => tokens::MESH_FIVE,
                    _ => continue,
                };
                if !is_out {
                    to.push(crate::tools::line(point(i as u32), point(i as u32), 7.0, color));
                }
            }
        }
        if self.picked.kind == Kind::Point && self.now_tool() == crate::tools::Tool::Select {
            let is_quiet = |c: u32| look != MeshLook::Topology || c == 4;
            for (i, (count, is_out)) in around.iter().enumerate() {
                if *count > 0 && (is_quiet(*count) || *is_out) {
                    to.push(crate::tools::line(point(i as u32), point(i as u32), 3.0, with(tokens::TEXT, 0.9)));
                }
            }
        }
    }
}
