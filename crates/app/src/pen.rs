//! The pen: a row of quads from an open edge, one quad beside it, a face between dots, and a cut through what is there.
//! The knife is the same cut, from anywhere.

use crate::app::App;
use crate::camera::Eye;
use crate::mesh::{Grab, NEAR, Only, Topo, to_line, with};
use crate::tools::{Hold, Tool, hit, line};
use app_engine::{Fill, Line};
use app_mesh::{NONE, QuadMesh};
use app_retopo::hand::{Element, HandMesh, Kind, Picked, ends, near_of};
use app_retopo::pen::{Cut, Dot, Open, as_laid, facing, open_at, open_edges, reach};
use app_ui_kit::tokens;
use egui::{Color32, Pos2, Vec2};
use glam::Vec3;
use std::sync::Arc;

/// Shorter than this is a tap.
const TAP: f32 = 4.0;
/// So many quads at the most each time the pointer is looked at.
const MOST_AT_ONCE: usize = 12;

/// What a press of the pen would do.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Aim {
    #[default]
    None,
    /// One of the dots he has put down.
    Dot(usize),
    Point(u32),
    Edge(Open),
    Quad([Dot; 4]),
    New(Vec3),
    /// Over a face: he can cut from here.
    Face,
}

/// The cut under his hand, and how it looks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slice {
    cut: Cut,
    lines: Vec<[Vec3; 2]>,
    nodes: Vec<Vec3>,
}

#[derive(Default)]
pub struct Pen {
    /// Put down, and not a face yet.
    pub dots: Vec<Dot>,
    pub aim: Aim,
    cut: Slice,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PenHold {
    /// It happens where he lets go.
    Tap,
    Dot(usize),
    Cut {
        from: Pos2,
        to: Pos2,
    },
    Row(Row),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    edge: Option<Open>,
    from: Pos2,
    /// How long each quad is: as wide as the edge he began at.
    long: f32,
    count: usize,
    next: Option<[Dot; 4]>,
    has_moved: bool,
}

impl App {
    fn land(&self) -> impl Fn(Vec3) -> Vec3 + 'static {
        let tree = self.doc.as_ref().filter(|_| self.has_under()).map(|d| d.loaded.tree.clone());
        move |p| tree.as_ref().and_then(|t| t.nearest(p)).map_or(p, |n| n.point)
    }

    /// The part of the model at a place, for quads that touch no others.
    pub fn part_at(&self, p: Vec3) -> u32 {
        let Some(d) = self.doc.as_ref().filter(|_| self.has_under()) else { return 0 };
        d.loaded.tree.nearest(p).map_or(0, |n| d.loaded.model.source.part_of(n.triangle) as u32)
    }

    /// Where the pen touches: the model, or without one to lie on, straight out from the nearest open edge.
    fn pen_place(&self, eye: &Eye, at: Pos2, beside: Option<Open>) -> Option<Vec3> {
        let d = self.doc.as_ref()?;
        let (from, along) = eye.ray(at);
        let has_under = self.has_under();
        if has_under {
            let s = &d.loaded.model.source;
            let found = hit(&d.loaded.tree, |t| s.corners(t as usize), (from, along)).map(|h| h.0);
            if found.is_some() || beside.is_none() {
                return found;
            }
        }
        let mesh = self.work_mesh()?;
        let (middle, up) = match beside {
            Some(e) => {
                let [a, b] = e.ends.map(|p| mesh.points.get(p as usize).copied().unwrap_or_default());
                let middle = (a + b) / 2.0;
                let flat = e.up;
                let back = eye.towards(middle);
                (middle, if flat.dot(back).abs() > 0.3 { flat } else { back })
            }
            None => (self.camera.now.target, eye.towards(self.camera.now.target)),
        };
        let slope = along.dot(up);
        let far = (middle - from).dot(up) / slope;
        let p = from + along * far;
        (slope.abs() > 1e-4 && far > 0.0 && far.is_finite()).then(|| if has_under { self.land()(p) } else { p })
    }

    /// The point that is nearest on the screen and can be seen.
    pub fn point_near(&self, eye: &Eye, at: Pos2, not: &[u32]) -> Option<u32> {
        let mesh = self.work_mesh()?;
        let far = |i: usize| eye.point(mesh.points[i]).map(|p| p.distance(at)).filter(|d| *d < NEAR);
        let mut all: Vec<(f32, u32)> = (0..mesh.points.len()).filter_map(|i| Some((far(i)?, i as u32))).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let all = all.into_iter().map(|p| p.1).filter(|p| !not.contains(p));
        let topo = self.topo.clone();
        let is_meant = |p: u32| topo.as_ref().is_none_or(|t| self.is_meant(eye, at, t, Element::Point(p)));
        all.take(12).find(|p| self.is_seen(eye, mesh.points[*p as usize])).filter(|p| is_meant(*p))
    }

    /// Finds what the pen would do there.
    pub fn pen_at(&mut self, eye: &Eye, at: Pos2) {
        let aim = if self.now_tool() == Tool::Pen { self.pen_aim(eye, at) } else { Some(Aim::Face) };
        // Between a change and its picture it stays as it was.
        if let Some(aim) = aim {
            self.pen.aim = aim;
        }
    }

    /// In a dense mesh there is always a point near. Then only one he points right at counts.
    fn is_meant(&self, eye: &Eye, at: Pos2, topo: &Topo, e: Element) -> bool {
        let Some(mesh) = self.work_mesh() else { return false };
        let own = match e {
            Element::Point(p) => [p, p],
            Element::Edge(e) => e,
            Element::Face(_) => return true,
        };
        let on_screen = |p: u32| eye.point(mesh.points[p as usize]);
        let beside = topo.edges.ends.iter().filter(|e| e.contains(&own[0]) || e.contains(&own[1]));
        let lengths = beside.filter_map(|e| Some(on_screen(e[0])?.distance(on_screen(e[1])?)));
        let least = lengths.filter(|l| *l > 0.5).fold(f32::INFINITY, f32::min);
        let far = on_screen(own[0]).zip(on_screen(own[1])).map(|(a, b)| to_line(at, a, b).0);
        far.is_some_and(|f| f < least * 0.4)
    }

    fn pen_aim(&mut self, eye: &Eye, at: Pos2) -> Option<Aim> {
        if !self.is_in_step() {
            return None;
        }
        let topo = self.topo()?;
        let mesh = self.work_mesh()?;
        let far = |d: &Dot| eye.point(d.at(mesh)).map_or(f32::INFINITY, |p| p.distance(at));
        let near = (0..self.pen.dots.len()).min_by(|a, b| far(&self.pen.dots[*a]).total_cmp(&far(&self.pen.dots[*b])));
        if let Some(i) = near.filter(|i| far(&self.pen.dots[*i]) < NEAR) {
            return Some(Aim::Dot(i));
        }
        let front = Only { front: true, open: false };
        if let Some(Element::Point(p)) = self.near_element(eye, at, Kind::Point, front)
            && self.is_meant(eye, at, &topo, Element::Point(p))
        {
            return Some(Aim::Point(p));
        }
        if let Some(Element::Edge(e)) = self.near_element(eye, at, Kind::Edge, Only { open: true, ..front })
            && self.is_meant(eye, at, &topo, Element::Edge(e))
            && let Some(open) = topo.open.iter().find(|o| ends(o.ends[0], o.ends[1]) == e)
        {
            return Some(Aim::Edge(*open));
        }
        if self.near_element(eye, at, Kind::Face, front).is_some() {
            return Some(Aim::Face);
        }
        let mesh = self.work_mesh()?;
        let beside = if self.has_under() {
            None
        } else {
            let far = |e: &Open| {
                let ends = e.ends.map(|p| eye.point(mesh.points[p as usize]));
                ends[0].zip(ends[1]).map_or(f32::INFINITY, |(a, b)| a.lerp(b, 0.5).distance(at))
            };
            topo.open.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)))
        };
        let Some(p) = self.pen_place(eye, at, beside) else { return Some(Aim::None) };
        if self.pen.dots.is_empty() {
            let best = facing(mesh, &topo.open, p).into_iter().take(6).find(|e| {
                let [a, b] = e.ends.map(|p| mesh.points[p as usize]);
                self.is_seen(eye, (a + b) / 2.0)
            });
            if let Some(quad) = best.and_then(|e| reach(mesh, e, p, None, &topo.open, &self.land())) {
                return Some(Aim::Quad(as_laid(mesh, quad, &self.mirrors_now(), near_of(self.size()))));
            }
        }
        Some(Aim::New(p))
    }

    pub fn press_pen(&mut self, at: Pos2) {
        self.picked.clear();
        self.choose_shape(None, None, None);
        self.hold = match self.pen.aim.clone() {
            _ if !self.is_in_step() => Hold::None,
            Aim::None => Hold::None,
            Aim::Dot(i) => Hold::Pen(PenHold::Dot(i)),
            Aim::Point(p) => {
                self.hold_pen_point(p, at);
                return;
            }
            Aim::Edge(edge) => {
                let long = self.work_mesh().map_or(0.0, |m| {
                    let [a, b] = edge.ends.map(|p| m.points[p as usize]);
                    a.distance(b)
                });
                let row = Row { edge: Some(edge), from: at, long, count: 0, next: None, has_moved: false };
                Hold::Pen(PenHold::Row(row))
            }
            Aim::Quad(_) | Aim::New(_) => Hold::Pen(PenHold::Tap),
            Aim::Face => {
                self.pen.cut = Slice::default();
                Hold::Pen(PenHold::Cut { from: at, to: at })
            }
        };
    }

    /// He moves with the pen down.
    pub fn pull_pen(&mut self, eye: &Eye, held: PenHold, to: Pos2) {
        let held = match held {
            PenHold::Tap => {
                self.pen_at(eye, to);
                PenHold::Tap
            }
            PenHold::Dot(i) => {
                let place = self.pen_place(eye, to, None);
                if let (Some(p), Some(dot)) = (place, self.pen.dots.get_mut(i))
                    && matches!(dot, Dot::New(_))
                {
                    *dot = Dot::New(p);
                }
                PenHold::Dot(i)
            }
            PenHold::Cut { from, .. } => {
                self.pen.cut = self.cut_there(eye, from, to).unwrap_or_default();
                PenHold::Cut { from, to }
            }
            PenHold::Row(row) => PenHold::Row(self.pull_row(eye, row, to)),
        };
        self.hold = Hold::Pen(held);
    }

    pub fn release_pen(&mut self, held: PenHold) {
        match held {
            PenHold::Tap => match self.pen.aim.clone() {
                Aim::Quad(quad) => self.lay_face("done.quad", &quad, false),
                Aim::New(p) => self.put_dots(&[Dot::New(p)]),
                // He let go over something else.
                Aim::Point(p) => self.put_dots(&[Dot::Point(p)]),
                _ => {}
            },
            // The first of three again: a triangle.
            PenHold::Dot(0) if self.pen.dots.len() == 3 => {
                let dots = std::mem::take(&mut self.pen.dots);
                self.lay_face("done.triangle", &dots, true);
            }
            PenHold::Dot(_) => {}
            PenHold::Cut { .. } => self.cut_now(),
            PenHold::Row(row) => self.release_row(row),
        }
        self.pen.aim = Aim::None;
    }

    /// Four make a quad.
    pub fn put_dots(&mut self, new: &[Dot]) {
        let new: Vec<Dot> = new.iter().copied().filter(|d| !self.pen.dots.contains(d)).collect();
        if self.pen.dots.len() + new.len() > 4 {
            return;
        }
        self.pen.dots.extend(new);
        if self.pen.dots.len() == 4 {
            let dots = std::mem::take(&mut self.pen.dots);
            self.lay_face("done.quad", &dots, true);
        }
    }

    /// The numbers of points can change when what he sees becomes his.
    fn own_dots(&mut self, dots: &[Dot]) -> Option<Vec<Dot>> {
        let new = self.take_in_hand()?;
        let own = |d: &Dot| match d {
            Dot::Point(p) => new.get(*p as usize).copied().filter(|p| *p != NONE).map(Dot::Point),
            new => Some(*new),
        };
        dots.iter().map(own).collect()
    }

    fn lay_face(&mut self, name: &'static str, dots: &[Dot], is_loose: bool) {
        let Some(own) = self.own_dots(dots) else { return };
        let mirrors = self.mirrors_now();
        let near = near_of(self.size());
        let Some(middle) = self.work_mesh().map(|m| own.iter().map(|d| d.at(m)).sum::<Vec3>() / own.len() as f32)
        else {
            return;
        };
        let up = self.space_eye.map_or(Vec3::Z, |e| e.towards(middle));
        let part = self.part_at(middle);
        let did = self.change_mesh(name, |hand, _| hand.lay(&own, is_loose, up, part, &mirrors, near).is_some());
        if !did {
            self.say_choose("note.no_fill");
        }
    }

    // ---- a row ----

    fn pull_row(&mut self, eye: &Eye, mut row: Row, to: Pos2) -> Row {
        if !row.has_moved {
            if to.distance(row.from) < TAP {
                return row;
            }
            let Some(edge) = row.edge else { return row };
            let Some(own) = self.own_dots(&edge.ends.map(Dot::Point)) else { return row };
            if let (Dot::Point(a), Dot::Point(b), Some(hand)) = (own[0], own[1], self.hand()) {
                row.edge = open_at(&hand.mesh, a, b);
            }
            row.has_moved = true;
        }
        row.next = None;
        let (land, mirrors, near) = (self.land(), self.mirrors_now(), near_of(self.size()));
        for _ in 0..=MOST_AT_ONCE {
            let (Some(edge), Some(hand)) = (row.edge, self.hand()) else { break };
            let Some(place) = self.pen_place(eye, to, Some(edge)) else { break };
            let [a, b] = edge.ends.map(|p| hand.mesh.points[p as usize]);
            let middle = (a + b) / 2.0;
            let rim = open_edges(&hand.mesh, &hand.mesh.edges());
            let d = place - middle;
            if d.length() < row.long * 1.25 {
                let next = reach(&hand.mesh, edge, place, Some(row.long), &rim, &land);
                row.next = next.map(|q| as_laid(&hand.mesh, q, &mirrors, near));
                break;
            }
            let step = land(middle + d.normalize_or_zero() * row.long);
            let Some(quad) = reach(&hand.mesh, edge, step, Some(row.long), &rim, &land) else { break };
            let mut mesh: HandMesh = (*hand).clone();
            let Some(own) = mesh.lay(&quad, false, eye.towards(middle), 0, &mirrors, near) else { break };
            row.count += 1;
            // Joined to what was there: the row ends.
            row.edge = open_at(&mesh.mesh, own[3], own[2]);
            self.put_hand(mesh);
        }
        row
    }

    fn release_row(&mut self, mut row: Row) {
        if !row.has_moved {
            if let Some(e) = row.edge {
                self.put_dots(&e.ends.map(Dot::Point));
            }
            return;
        }
        if let (Some(quad), Some(hand), Some(eye)) = (row.next, self.hand(), self.space_eye) {
            let at = quad.map(|d| d.at(&hand.mesh));
            let middle = (at[0] + at[1]) / 2.0;
            if ((at[2] + at[3]) / 2.0).distance(middle) > row.long * 0.5 {
                let (mirrors, near) = (self.mirrors_now(), near_of(self.size()));
                let mut mesh = Arc::unwrap_or_clone(hand);
                if mesh.lay(&quad, false, eye.towards(middle), 0, &mirrors, near).is_some() {
                    self.put_hand(mesh);
                    row.count += 1;
                }
            }
        }
        if let Some(d) = &mut self.doc {
            if row.count > 0 { d.store.end_drag("done.row") } else { d.store.cancel_drag() }
        }
    }

    // ---- a point ----

    fn hold_pen_point(&mut self, p: u32, at: Pos2) {
        let kind = self.picked.kind;
        self.picked = Picked { kind: Kind::Point, points: [p].into(), ..Picked::default() };
        self.take_hold(Grab::Move, at, false, "done.move");
        self.picked = Picked { kind, ..Picked::default() };
        if let Hold::Mesh(held) = &mut self.hold {
            held.pen = Some(p);
            held.before = self.picked.clone();
        }
    }

    // ---- a cut ----

    /// What a straight line on the screen goes through.
    fn cut_there(&mut self, eye: &Eye, from: Pos2, to: Pos2) -> Option<Slice> {
        if from.distance(to) < TAP || !self.is_in_step() {
            return None;
        }
        let topo = self.topo()?;
        let mesh = self.work_mesh()?;
        // A little further, so that it reaches an edge he stopped just short of.
        let more = (to - from).normalized() * 4.0;
        let (from, to) = (from - more, to + more);
        let d = to - from;
        let screen: Vec<Option<Pos2>> = mesh.points.iter().map(|p| eye.point(*p)).collect();
        let across = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
        let mut nodes: Vec<(usize, Option<u32>, f32, Vec3)> = Vec::new();
        for (e, own) in topo.edges.ends.iter().enumerate() {
            let (Some(a), Some(b)) = (screen[own[0] as usize], screen[own[1] as usize]) else { continue };
            let side = b - a;
            let slope = across(d, side);
            if slope.abs() < 1e-6 {
                continue;
            }
            let (s, t) = (across(a - from, side) / slope, across(a - from, d) / slope);
            if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
                continue;
            }
            let [low, high] = ends(own[0], own[1]);
            let [p, q] = [low, high].map(|i| mesh.points[i as usize]);
            let mut along = nearest_along(p, q, eye.ray(from + d * s));
            let place = p.lerp(q, along);
            if !self.is_seen(eye, place) {
                continue;
            }
            let point = match along {
                t if t < 0.1 => Some(low),
                t if t > 0.9 => Some(high),
                _ => None,
            };
            if (along - 0.5).abs() < 0.05 {
                along = 0.5;
            }
            let place = point.map_or(p.lerp(q, along), |i| mesh.points[i as usize]);
            nodes.push((e, point, along, place));
        }
        let mut out = Slice::default();
        // What each face gets.
        let mut of_face: std::collections::HashMap<u32, Vec<Vec3>> = Default::default();
        for (e, point, along, place) in nodes {
            let [a, b] = topo.edges.ends[e];
            let mut give = |f: u32| {
                let all = of_face.entry(f).or_default();
                if !all.contains(&place) {
                    all.push(place);
                }
            };
            match point {
                Some(p) => {
                    if out.cut.points.insert(p) {
                        out.nodes.push(place);
                        let own = topo.faces.iter().enumerate().filter(|(_, f)| QuadMesh::corners(f).contains(&p));
                        own.for_each(|(f, _)| give(f as u32));
                    }
                }
                None => {
                    out.cut.edges.insert(ends(a, b), along);
                    out.nodes.push(place);
                    topo.edges.faces[e].iter().filter(|f| **f != NONE).for_each(|f| give(*f));
                }
            }
        }
        for (f, all) in of_face {
            if let [a, b] = all[..] {
                // Two corners beside each other: the line goes along an edge.
                let own: Vec<u32> = QuadMesh::corners(&topo.faces[f as usize]).to_vec();
                let is_edge = (0..own.len()).any(|k| {
                    let side = [own[k], own[(k + 1) % own.len()]].map(|p| mesh.points[p as usize]);
                    side == [a, b] || side == [b, a]
                });
                if !is_edge {
                    out.cut.faces.insert(f);
                    out.lines.push([a, b]);
                }
            }
        }
        // An edge no cut face has would only get a point too many.
        let used: std::collections::HashSet<[u32; 2]> = out
            .cut
            .faces
            .iter()
            .flat_map(|f| topo.edges.of_face[*f as usize])
            .filter(|e| *e != NONE)
            .map(|e| ends(topo.edges.ends[e as usize][0], topo.edges.ends[e as usize][1]))
            .collect();
        out.cut.edges.retain(|e, _| used.contains(e));
        out.nodes.retain(|p| out.lines.iter().any(|l| l.contains(p)));
        Some(out)
    }

    fn cut_now(&mut self) {
        let Slice { cut, lines, .. } = std::mem::take(&mut self.pen.cut);
        if lines.is_empty() {
            return;
        }
        let (mirrors, near, land) = (self.mirrors_now(), near_of(self.size()), self.land());
        let Some(new) = self.take_in_hand() else { return };
        let to = |p: u32| new.get(p as usize).copied().filter(|p| *p != NONE);
        let mut own = Cut { faces: cut.faces, ..Cut::default() };
        own.points = cut.points.iter().filter_map(|p| to(*p)).collect();
        for ([a, b], t) in cut.edges {
            if let (Some(a), Some(b)) = (to(a), to(b)) {
                own.edges.insert(ends(a, b), if a < b { t } else { 1.0 - t });
            }
        }
        self.change_mesh("done.cut", |hand, _| {
            let both = own.on_both_sides(&hand.mesh, &mirrors, near);
            hand.cut(&both, &land)
        });
        self.pen.dots.clear();
    }

    // ---- how it looks ----

    pub fn pen_marks(&self, lines: &mut Vec<Line>, fills: &mut Vec<Fill>) {
        let is_pen = self.now_tool() == Tool::Pen;
        if !is_pen && self.now_tool() != Tool::Knife {
            return;
        }
        let Some(mesh) = self.work_mesh() else { return };
        let mut face = |all: &[Vec3], lines: &mut Vec<Line>| {
            let color = with(tokens::ACCENT, 0.35).to_srgba_unmultiplied();
            fills.extend((2..all.len()).map(|i| Fill { corners: [all[0], all[i - 1], all[i]], color }));
            lines.extend((0..all.len()).map(|i| line(all[i], all[(i + 1) % all.len()], 2.0, tokens::ACCENT)));
        };
        let spot = |p: Vec3, width: f32, color: Color32| line(p, p, width, color);
        let at: Vec<Vec3> = self.pen.dots.iter().map(|d| d.at(mesh)).collect();
        lines.extend(at.windows(2).map(|p| line(p[0], p[1], 2.0, with(tokens::ACCENT, 0.7))));
        lines.extend(at.iter().map(|p| spot(*p, 9.0, tokens::ACCENT)));
        match &self.hold {
            Hold::Pen(PenHold::Row(row)) => {
                if let Some(quad) = row.next {
                    face(&quad.map(|d| d.at(mesh)), lines);
                } else if let Some(e) = row.edge.filter(|_| row.count == 0) {
                    let [a, b] = e.ends.map(|p| mesh.points[p as usize]);
                    lines.push(line(a, b, 4.0, tokens::ACCENT));
                }
                return;
            }
            Hold::Pen(PenHold::Cut { .. }) => {
                lines.extend(self.pen.cut.lines.iter().map(|l| line(l[0], l[1], 2.5, tokens::ACCENT)));
                lines.extend(self.pen.cut.nodes.iter().map(|p| spot(*p, 8.0, tokens::ACCENT)));
                return;
            }
            Hold::Mesh(held) => {
                if let (Some(p), Some(_)) = (held.weld.and_then(|p| mesh.points.get(p as usize)), held.pen) {
                    lines.push(spot(*p, 12.0, tokens::ACCENT));
                }
                return;
            }
            Hold::None | Hold::Pen(_) => {}
            _ => return,
        }
        let is_out = |p: u32| p as usize >= mesh.points.len();
        match &self.pen.aim {
            _ if !is_pen => {}
            Aim::Dot(i) => {
                if let Some(p) = at.get(*i) {
                    lines.push(spot(*p, 12.0, tokens::TEXT));
                }
            }
            Aim::Point(p) if !is_out(*p) => lines.push(spot(mesh.points[*p as usize], 10.0, tokens::TEXT)),
            Aim::Edge(e) if !e.ends.iter().any(|p| is_out(*p)) => {
                let [a, b] = e.ends.map(|p| mesh.points[p as usize]);
                lines.push(line(a, b, 4.0, tokens::TEXT));
            }
            Aim::Quad(quad) => face(&quad.map(|d| d.at(mesh)), lines),
            Aim::New(p) => {
                if let Some(last) = at.last() {
                    lines.push(line(*last, *p, 1.5, with(tokens::ACCENT, 0.5)));
                }
                lines.push(spot(*p, 7.0, tokens::ACCENT));
            }
            _ => {}
        }
    }
}

/// How far from `a` to `b` a ray passes closest.
fn nearest_along(a: Vec3, b: Vec3, (from, along): (Vec3, Vec3)) -> f32 {
    let (side, off) = (b - a, a - from);
    let (aa, bb, ab) = (side.dot(side), along.dot(along), side.dot(along));
    let all = aa * bb - ab * ab;
    if all.abs() < 1e-20 {
        return 0.5;
    }
    ((ab * off.dot(along) - bb * off.dot(side)) / all).clamp(0.0, 1.0)
}
