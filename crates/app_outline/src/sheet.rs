//! Quads over a flat piece, with every corner of its outline kept.

use crate::inset::{Inset, Line, inset, room};
use crate::ring::{Sheet, fill};
use crate::tips::Blunt;
use app_mesh::{NONE, QuadMesh, Source};
use app_retopo::{Piece, Settings, Step, remesh};
use glam::{DVec2, Vec2, Vec3, vec3};

/// A flat piece that is ready to be laid. It stands up: X to the right, Z up, seen from the front.
pub struct Base {
    pub sheet: Sheet,
    pub(crate) lines: Vec<Line>,
    /// How far inwards the whole outline can go.
    pub(crate) room: f64,
    /// The planes it is the same on both sides of.
    mirrors: Vec<(usize, f32)>,
}

impl PartialEq for Base {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other) || self.sheet.rings == other.sheet.rings
    }
}

/// The quads, before they get any depth.
#[derive(Clone, Debug, Default)]
pub struct Flat {
    pub mesh: QuadMesh,
    /// What the quads were laid within: the outline, this much further in.
    pub(crate) wide: f64,
    pub(crate) lines: Vec<Inset>,
    /// Along each ring: the point, and how far along it lies.
    pub(crate) rims: Vec<Vec<(u32, f64)>>,
}

pub(crate) fn stand(p: DVec2) -> Vec3 {
    vec3(p.x as f32, 0.0, p.y as f32)
}

pub(crate) fn lie(p: Vec3) -> DVec2 {
    DVec2::new(f64::from(p.x), f64::from(p.z))
}

impl Base {
    pub fn new(sheet: Sheet) -> Self {
        let lines: Vec<Line> =
            sheet.rings.iter().map(|r| Line::new(r.iter().map(|p| p.as_dvec2()).collect())).collect();
        let [low, high] = sheet.bounds().map(|p| p.as_dvec2());
        let (mid, size) = ((low + high) / 2.0, (high - low).max_element());
        let is_same = |axis: usize| {
            lines.iter().flat_map(|l| &l.points).all(|p| {
                let mut q = *p;
                q[axis] = 2.0 * mid[axis] - q[axis];
                lines.iter().any(|l| l.nearest(q).1 < size * 0.004)
            })
        };
        let mirrors = [0, 1].into_iter().filter(|a| is_same(*a)).map(|a| (a * 2, mid[a] as f32)).collect();
        Self { room: room(&lines), lines, mirrors, sheet }
    }

    /// The area, and how long the outline is with all its holes.
    pub fn measure(&self) -> (f32, f32) {
        (self.sheet.area(), self.lines.iter().map(|l| l.long).sum::<f64>() as f32)
    }

    /// The quads within the edge loop. `wide`: how far in that is, `quads`: how many there should be, about.
    pub fn lay(&self, wide: f32, quads: u32, settings: &Settings, steps: &[Step]) -> Option<Flat> {
        let wide = f64::from(wide).min(self.room);
        // Small corners need small quads, and a thin neck a narrow edge loop.
        let tries = [&[(1.0, 1.0), (1.0, 1.3), (1.0, 1.7)][..], &[(0.5, 1.3), (0.5, 2.0)], &[(0.2, 2.0), (0.2, 4.0)]];
        let mut best: Option<(usize, Flat)> = None;
        for tries in tries {
            for &(part, finer) in tries {
                let wanted = Settings { quads: ((quads as f32 * finer) as u32).max(4), ..settings.clone() };
                if let Some(found) = self.lay_within(wide * part, &wanted, steps)
                    && best.as_ref().is_none_or(|b| found.0 < b.0)
                {
                    best = Some(found);
                }
                if best.as_ref().is_some_and(|b| b.0 == 0) {
                    break;
                }
            }
            if best.as_ref().is_some_and(|b| b.0 < 3) {
                break;
            }
        }
        best.map(|b| b.1).or_else(|| self.lay_plain(wide * 0.2))
    }

    /// With how much is wrong with them.
    fn lay_within(&self, wide: f64, settings: &Settings, steps: &[Step]) -> Option<(usize, Flat)> {
        let lines = inset(&self.lines, wide)?;
        let blunt: Vec<Blunt> = lines.iter().map(|l| Blunt::new(&l.line)).collect();
        let (points, triangles) = fill(&rings(blunt.iter().map(|b| &b.line)));
        let points = points.iter().map(|p| vec3(p.x, 0.0, p.y)).collect();
        let piece = Piece::new(&Source::solid("", points, triangles), 0);
        let lay = |mirrors: &[(usize, f32)]| {
            let mesh = remesh(&piece, 0, settings, steps, mirrors)?;
            let (flat, missed) = rims(all_quads(mesh), &lines, &blunt, wide)?;
            let faults = missed * 3 + folds(&flat.mesh);
            log::debug!("{}: {} quads, {missed} missed, {faults} faults", self.sheet.name, flat.mesh.faces.len());
            Some((faults, flat))
        };
        // Steps of his own may say something else on each side.
        let halved = if steps.is_empty() && !self.mirrors.is_empty() && blunt.iter().all(|b| !b.is_cut) {
            lay(&self.mirrors)
        } else {
            None
        };
        match halved {
            Some(done) if done.0 == 0 => Some(done),
            Some(done) => lay(&[]).filter(|whole| whole.0 < done.0).or(Some(done)),
            None => lay(&[]),
        }
    }

    /// Not pretty, but always there.
    fn lay_plain(&self, wide: f64) -> Option<Flat> {
        log::debug!("{}: plain", self.sheet.name);
        let lines = inset(&self.lines, wide)?;
        let (points, triangles) = fill(&rings(lines.iter().map(|l| &l.line)));
        let mesh = QuadMesh {
            points: points.iter().map(|p| vec3(p.x, 0.0, p.y)).collect(),
            part: vec![0; triangles.len()],
            faces: triangles.iter().map(|t| [t[0], t[1], t[2], NONE]).collect(),
        };
        let blunt: Vec<Blunt> = lines.iter().map(|l| Blunt::none(&l.line)).collect();
        rims(all_quads(mesh), &lines, &blunt, wide).map(|f| f.0)
    }
}

fn rings<'a>(lines: impl Iterator<Item = &'a Line>) -> Vec<Vec<Vec2>> {
    lines.map(|l| l.points.iter().map(|p| p.as_vec2()).collect()).collect()
}

/// Puts the rim on the outline, corners on corners. With how many corners there was no point for.
fn rims(mut mesh: QuadMesh, lines: &[Inset], blunt: &[Blunt], wide: f64) -> Option<(Flat, usize)> {
    let edges = mesh.edges();
    let mut next = vec![NONE; mesh.points.len()];
    for (f, face) in mesh.faces.iter().enumerate() {
        let c = QuadMesh::corners(face);
        for (k, &e) in edges.of_face[f].iter().enumerate().take(c.len()) {
            if edges.faces[e as usize][1] == NONE {
                let slot = &mut next[c[k] as usize];
                if *slot != NONE {
                    return None;
                }
                *slot = c[(k + 1) % c.len()];
            }
        }
    }
    let mut seen = vec![false; next.len()];
    let mut rims: Vec<Vec<(u32, f64)>> = vec![Vec::new(); lines.len()];
    let mut missed = 0;
    for start in 0..next.len() {
        if next[start] == NONE || seen[start] {
            continue;
        }
        let mut around = Vec::new();
        let mut i = start as u32;
        while i != NONE && !seen[i as usize] {
            seen[i as usize] = true;
            around.push(i);
            i = next[i as usize];
        }
        let p = lie(mesh.points[start]);
        let far = |k: &usize| blunt[*k].line.nearest(p).1;
        let k = (0..lines.len()).min_by(|a, b| far(a).total_cmp(&far(b)))?;
        if i != start as u32 || !rims[k].is_empty() || around.len() < 3 {
            return None;
        }
        let line = &lines[k].line;
        let mut rim: Vec<(u32, f64)> =
            around.iter().map(|&i| (i, blunt[k].back(blunt[k].line.nearest(lie(mesh.points[i as usize])).0))).collect();
        missed += to_corners(&lines[k], &mut rim);
        // Once around, always forwards.
        let n = rim.len();
        let gone: f64 = (0..n).map(|j| (rim[(j + 1) % n].1 - rim[j].1).rem_euclid(line.long)).sum();
        if (gone - line.long).abs() > line.long * 0.01 {
            log::debug!("the rim goes back and forth");
            return None;
        }
        for (i, far) in &rim {
            mesh.points[*i as usize] = stand(line.at(*far));
        }
        rims[k] = rim;
    }
    if rims.iter().any(Vec::is_empty) {
        return None;
    }
    Some((Flat { mesh, wide, lines: lines.to_vec(), rims }, missed))
}

/// Every corner gets the point that is nearest along the line, if that one is free.
fn to_corners(own: &Inset, rim: &mut [(u32, f64)]) -> usize {
    let (n, line) = (rim.len(), &own.line);
    let away = |a: f64, b: f64| {
        let d = (a - b).rem_euclid(line.long);
        d.min(line.long - d)
    };
    let turned = |i: usize| line.turn(i).abs();
    // Those of the outline, and those that a small curve became.
    let mut corners: Vec<(f64, f64)> = own.marks.iter().map(|m| (m.1, 1.0)).collect();
    for i in (0..line.points.len()).filter(|i| line.is_corner(*i)) {
        if corners.iter().all(|c| away(c.0, line.far[i]) > line.long * 1e-5) {
            corners.push((line.far[i], turned(i)));
        }
    }
    corners.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut taken = vec![false; n];
    let mut lost = Vec::new();
    for (far, turn) in corners {
        let near = |k: &usize| away(rim[*k].1, far);
        let Some(k) = (0..n).filter(|k| !taken[*k]).min_by(|a, b| near(a).total_cmp(&near(b))) else { continue };
        let own = rim[k].1;
        let gap = away(rim[(k + 1) % n].1, own).max(away(rim[(k + n - 1) % n].1, own));
        if away(own, far) < gap * 0.7 {
            taken[k] = true;
            rim[k].1 = far;
        } else {
            lost.push((far, turn));
        }
    }
    // One that lies nearly on the line between two others is no loss.
    let is_far = |far: f64| {
        let p = line.at(far);
        let near = (0..n).map(|k| {
            let (a, b) = (line.at(rim[k].1), line.at(rim[(k + 1) % n].1));
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-300)).clamp(0.0, 1.0);
            p.distance(a.lerp(b, t))
        });
        near.fold(f64::INFINITY, f64::min) > line.long * 0.0015
    };
    lost.iter().filter(|(far, turn)| *turn > 0.6 && is_far(*far)).count()
}

/// Quads that are turned over at a corner.
pub(crate) fn folds(mesh: &QuadMesh) -> usize {
    let is_bad = |f: &&[u32; 4]| {
        let p = f.map(|i| mesh.points.get(i as usize).map_or(DVec2::ZERO, |p| lie(*p)));
        (0..4).any(|k| (p[(k + 1) % 4] - p[k]).perp_dot(p[(k + 3) % 4] - p[k]) <= 0.0)
    };
    mesh.faces.iter().filter(|f| f[3] != NONE).filter(is_bad).count()
}

/// A triangle becomes three quads, and then every quad four.
fn all_quads(mesh: QuadMesh) -> QuadMesh {
    if mesh.quad_count() == mesh.faces.len() {
        return mesh;
    }
    let edges = mesh.edges();
    let mut out = QuadMesh { points: mesh.points.clone(), ..QuadMesh::default() };
    let first = out.points.len() as u32;
    out.points.extend(edges.ends.iter().map(|e| (mesh.points[e[0] as usize] + mesh.points[e[1] as usize]) / 2.0));
    for (f, face) in mesh.faces.iter().enumerate() {
        let c = QuadMesh::corners(face);
        let mid = out.points.len() as u32;
        out.points.push(mesh.center(f));
        for k in 0..c.len() {
            let before = edges.of_face[f][(k + c.len() - 1) % c.len()];
            out.faces.push([c[k], first + edges.of_face[f][k], mid, first + before]);
            out.part.push(mesh.part[f]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Drawn, Dress, drawn, dress};

    #[test]
    fn simple_shapes_are_quads_with_no_holes() {
        let more = [
            Drawn::Rectangle { wide: 1.0, tall: 0.4, round: 0.5 },
            Drawn::Circle { wide: 1.0, tall: 1.0, hole: 0.6 },
            Drawn::Star { points: 7, deep: 0.7, round: 0.4 },
        ];
        for shape in Drawn::ALL.into_iter().chain(more) {
            let base = Base::new(drawn("shape", &shape).remove(0));
            let d = Dress { depth: 0.2, bevel: 0.015, rounds: 3, edge: 0.02 };
            let flat = base.lay(d.inwards(&base), 100, &Settings::default(), &[]).unwrap();
            let mesh = dress(&base, &flat, &d);
            assert_eq!(mesh.quad_count(), mesh.faces.len());
            assert!(mesh.edges().faces.iter().all(|f| f[1] != NONE));
        }
    }
}
