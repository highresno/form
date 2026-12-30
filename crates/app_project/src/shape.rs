//! From the model and his steps to the mesh that is baked on and painted: quads, normals, the flat map.

use crate::{Model, Project, Retopo};
use app_mesh::{Bvh, NONE, QuadMesh, Source};
use app_retopo::{Piece, Step};
use app_uv::Unwrap;
use glam::{Vec2, Vec3, Vec4};
use std::sync::Arc;

/// What decides how one part is laid over. When it is the same, so is the result.
#[derive(Clone, PartialEq)]
pub struct Laying {
    pub part: u32,
    settings: app_retopo::Settings,
    steps: Vec<Arc<Step>>,
    mirrors: Vec<(usize, f32)>,
    /// Another part is the mirror image of this one, or this of another.
    pub twin: Option<Twin>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Twin {
    pub of: u32,
    pub axis: usize,
    pub at: f32,
}

pub fn lay_part(piece: &Piece, laying: &Laying) -> Option<QuadMesh> {
    let steps: Vec<Step> = laying.steps.iter().map(|s| (**s).clone()).collect();
    app_retopo::remesh(piece, laying.part, &laying.settings, &steps, &laying.mirrors)
}

impl Laying {
    /// What to do for each part that is not locked.
    pub fn all(retopo: &Retopo, model: &Model, pieces: &[Arc<Piece>]) -> Vec<Self> {
        let mirrors = mirrors(retopo, model);
        let shares = shares(retopo, pieces);
        let bounds: Vec<[Vec3; 2]> = pieces.iter().map(|p| p.bounds()).collect();
        let twin = |i: usize| -> Option<Twin> {
            mirrors.iter().find_map(|&(axis, at)| {
                let [low, high] = bounds[i];
                if low[axis] > at - model.size * 0.01 || high[axis] > at + model.size * 0.01 {
                    return None;
                }
                let flip = |p: Vec3| {
                    let mut p = p;
                    p[axis] = 2.0 * at - p[axis];
                    p
                };
                let (a, b) = (flip(low), flip(high));
                let (a, b) = (a.min(b), a.max(b));
                let near = model.size * 0.01;
                let of = (0..bounds.len())
                    .find(|&j| j != i && bounds[j][0].distance(a) < near && bounds[j][1].distance(b) < near)?;
                Some(Twin { of: of as u32, axis, at })
            })
        };
        (0..pieces.len())
            .filter(|i| !retopo.locked.contains_key(&(*i as u32)))
            .map(|i| {
                let steps = retopo.now().filter(|s| s.on && s.step.is_before()).map(|s| s.step.clone()).collect();
                let settings = app_retopo::Settings { quads: shares[i], ..retopo.settings.clone() };
                Self { part: i as u32, settings, steps, mirrors: mirrors.clone(), twin: twin(i) }
            })
            .collect()
    }
}

/// The sides that are alike: which way, and where the mirror stands. Around zero when the model stands there, else
/// through its middle.
pub fn mirrors(retopo: &Retopo, model: &Model) -> Vec<(usize, f32)> {
    let at = |k: usize| if model.middle[k].abs() < model.size * 0.02 { 0.0 } else { model.middle[k] };
    (0..3).filter(|&k| retopo.mirror[k]).map(|k| (k, at(k))).collect()
}

fn shares(retopo: &Retopo, pieces: &[Arc<Piece>]) -> Vec<u32> {
    let all: Vec<&Piece> = pieces.iter().map(|p| &**p).collect();
    let mut shares = app_retopo::share(&all, retopo.settings.quads);
    for (i, finer) in &retopo.finer {
        if let Some(s) = shares.get_mut(*i as usize) {
            *s = (*s as f32 * finer * finer) as u32;
        }
    }
    shares
}

/// What is sent to the graphics card, corner by corner of every triangle.
#[derive(Clone, Copy, Default)]
pub struct Corner {
    pub point: Vec3,
    pub normal: Vec3,
    pub uv: Vec2,
    pub tangent: Vec4,
    /// Smooth over every edge: the way the rays go when baking.
    pub cage: Vec3,
    pub part: u32,
}

/// The quads with everything on them.
#[derive(Clone, Default)]
pub struct Surface {
    pub mesh: Arc<QuadMesh>,
    pub normals: Arc<Vec<[Vec3; 4]>>,
    pub unwrap: Arc<Unwrap>,
    pub corners: Arc<Vec<Corner>>,
    pub tree: Arc<Bvh>,
    /// The face each triangle came from.
    pub from: Arc<Vec<u32>>,
}

/// The parts put together, before the flat map.
#[derive(Clone, Default)]
pub struct Shape {
    pub mesh: QuadMesh,
    /// Steps that found nothing to work on.
    pub idle: Vec<u64>,
}

impl Shape {
    /// `own`: the mesh that is used when he keeps it. `parts`: what `lay_part` gave, by number. `forms`: the quads of text and shapes. `ground`: all that is there.
    pub fn put_together(
        retopo: &Retopo,
        model: &Model,
        own: &Source,
        parts: &[Option<Arc<QuadMesh>>],
        forms: &[QuadMesh],
        ground: &Bvh,
    ) -> Self {
        let mut free = if retopo.keep { as_it_is(own) } else { QuadMesh::default() };
        for (i, part) in parts.iter().enumerate() {
            if let Some(part) = part
                && !retopo.keep
                && !retopo.locked.contains_key(&(i as u32))
            {
                free.append(part);
            }
        }
        forms.iter().for_each(|f| free.append(f));
        let mut idle = Vec::new();
        let mirrors = mirrors(retopo, model);
        for item in retopo.now().filter(|s| s.on && !s.step.is_before()) {
            let mut all = vec![(*item.step).clone()];
            for &(axis, at) in &mirrors {
                let more: Vec<Step> = all.iter().map(|s| s.mirrored(axis, at)).collect();
                all.extend(more);
            }
            let is_loop = matches!(*item.step, Step::AddLoop { .. } | Step::RemoveLoop { .. });
            let mut any = false;
            for (i, step) in all.iter().enumerate() {
                if free.faces.is_empty() {
                    break;
                }
                // A loop that goes around both sides is only added once.
                if is_loop && i > 0 && any && goes_through(&free, step, &all[0]) {
                    continue;
                }
                any |= step.apply(&mut free, ground);
            }
            if !any {
                idle.push(item.id);
            }
        }
        let mut mesh = free;
        for part in retopo.locked.values().filter(|_| !retopo.keep) {
            mesh.append(part);
        }
        Self { mesh, idle }
    }
}

/// Whether the mirrored step would work on the loop the first one has made.
fn goes_through(mesh: &QuadMesh, mirrored: &Step, first: &Step) -> bool {
    let (Step::AddLoop { at, along, .. } | Step::RemoveLoop { at, along }) = mirrored else { return false };
    let (Step::AddLoop { at: old, .. } | Step::RemoveLoop { at: old, .. }) = first else { return false };
    if at.distance(*old) < 1e-4 {
        return true;
    }
    let Step::AddLoop { .. } = mirrored else { return false };
    let edges = mesh.edges();
    let Some(e) = app_retopo::steps::nearest_edge(mesh, &edges, *at, *along) else { return false };
    let [a, b] = edges.ends[e as usize].map(|i| mesh.points[i as usize]);
    // The edge was just cut in two there: one of its ends lies at the place itself.
    a.distance(*at).min(b.distance(*at)) < a.distance(b) * 0.05
}

/// The triangles of the model as faces, two that made a quad put back together.
fn as_it_is(source: &Source) -> QuadMesh {
    let mut mesh = QuadMesh { points: source.points.clone(), ..QuadMesh::default() };
    let starts = source.quad_starts();
    let mut i = 0;
    while i < source.triangles.len() {
        let [a, b, c] = source.triangles[i];
        let next = source.triangles.get(i + 1).filter(|n| starts[i] && n[0] == a && n[1] == c);
        mesh.faces.push([a, b, c, next.map_or(NONE, |n| n[2])]);
        mesh.part.push(source.part_of(i as u32) as u32);
        i += if next.is_some() { 2 } else { 1 };
    }
    mesh
}

/// The front, the back and what is between them, for every face of a text or a shape. The bevel belongs to what it
/// lies around.
fn sides_of(mesh: &QuadMesh, fronts: &[Option<Vec3>]) -> Vec<u8> {
    if fronts.iter().all(Option::is_none) {
        return Vec::new();
    }
    let side = |f: usize| {
        let Some(front) = fronts.get(mesh.part[f] as usize).copied().flatten() else { return 0 };
        match mesh.area_normal(f).normalize_or_zero().dot(front) {
            d if d > 0.03 => 1,
            d if d < -0.03 => 2,
            _ => 3,
        }
    };
    (0..mesh.faces.len()).map(side).collect()
}

impl Surface {
    /// `source`: the mesh that is used when he keeps it. `fronts`: for parts that are text or shapes, which way their front looks.
    pub fn new(mesh: QuadMesh, project: &Project, source: Option<&Source>, fronts: &[Option<Vec3>]) -> Self {
        let given = source.filter(|_| project.retopo.keep && !project.uv.anew && project.uv.marks.is_empty());
        let unwrap = match given.and_then(|s| given_map(&mesh, s)) {
            Some(mut u) => {
                u.place(&mesh, &project.uv.places);
                u
            }
            None => app_uv::unwrap_sides(&mesh, &project.uv, &sides_of(&mesh, fronts)),
        };
        // They belong to the map, and to a map for normals that was made for it.
        let own = given.filter(|_| unwrap.is_given).and_then(|s| own_normals(&mesh, s));
        let normals = own.unwrap_or_else(|| corner_normals(&mesh, project.uv.angle));
        Self::with(mesh, unwrap, normals)
    }

    /// Without a flat map: to look at while he drags.
    pub fn quick(mesh: QuadMesh, project: &Project) -> Self {
        let (faces, edges) = (mesh.faces.len(), mesh.edges().ends.len());
        let unwrap = Unwrap {
            at: vec![[Vec2::ZERO; 4]; faces],
            island_of: vec![0; faces],
            is_seam: vec![false; edges],
            ..Unwrap::default()
        };
        let normals = corner_normals(&mesh, project.uv.angle);
        Self::with(mesh, unwrap, normals)
    }

    fn with(mesh: QuadMesh, unwrap: Unwrap, normals: Vec<[Vec3; 4]>) -> Self {
        let (triangles, from) = mesh.triangles();
        let cage = mesh.point_normals();
        let mut corners: Vec<Corner> = Vec::with_capacity(triangles.len() * 3);
        for (t, &f) in triangles.iter().zip(&from) {
            for &i in t {
                let k = mesh.faces[f as usize].iter().position(|&c| c == i).unwrap_or(0);
                corners.push(Corner {
                    point: mesh.points[i as usize],
                    normal: normals[f as usize][k],
                    uv: unwrap.at[f as usize][k],
                    tangent: Vec4::X,
                    cage: cage[i as usize],
                    part: mesh.part[f as usize],
                });
            }
        }
        tangents(&mut corners);
        let tree = Bvh::new(&mesh.points, &triangles);
        Self {
            mesh: Arc::new(mesh),
            normals: Arc::new(normals),
            unwrap: Arc::new(unwrap),
            corners: Arc::new(corners),
            tree: Arc::new(tree),
            from: Arc::new(from),
        }
    }
}

/// The map the file came with.
fn given_map(mesh: &QuadMesh, source: &Source) -> Option<Unwrap> {
    let uvs = source.uvs.as_ref()?;
    // A loop he has put in, or text beside the model, has no place in the map of the file.
    if mesh.faces != as_it_is(source).faces {
        return None;
    }
    let mut at = Vec::with_capacity(mesh.faces.len());
    let mut t = 0;
    for face in &mesh.faces {
        let first = uvs.get(t)?;
        if face[3] == NONE {
            at.push([first[0], first[1], first[2], Vec2::ZERO]);
            t += 1;
        } else {
            at.push([first[0], first[1], first[2], uvs.get(t + 1)?[2]]);
            t += 2;
        }
    }
    let mut map = Unwrap::given(mesh, at);
    let was_moved = map.bring_inside(mesh);
    let is_inside = map.islands.iter().all(|i| i.low.min_element() > -0.01 && i.high.max_element() < 1.01);
    // Several squares laid on one would show what is painted in several places. And some files have only zeros.
    let is_good = is_inside && map.covers(mesh) > 0.001 && !(was_moved && map.overlaps(mesh));
    is_good.then_some(map)
}

/// The normals the file came with, as long as every point is where it was.
fn own_normals(mesh: &QuadMesh, source: &Source) -> Option<Vec<[Vec3; 4]>> {
    if mesh.points != source.points {
        return None;
    }
    let mut out = Vec::with_capacity(mesh.faces.len());
    let mut t = 0;
    for face in &mesh.faces {
        let [a, b, c] = *source.normals.get(t)?;
        t += 1;
        let mut last = Vec3::Z;
        if face[3] != NONE {
            last = source.normals.get(t)?[2];
            t += 1;
        }
        out.push([a, b, c, last]);
    }
    Some(out)
}

/// Smooth, but not over edges that turn more than `angle` degrees: the map is cut there too.
pub fn corner_normals(mesh: &QuadMesh, angle: f32) -> Vec<[Vec3; 4]> {
    let limit = angle.to_radians().cos();
    let flat: Vec<Vec3> = (0..mesh.faces.len()).map(|f| mesh.area_normal(f)).collect();
    let unit: Vec<Vec3> = flat.iter().map(|n| n.normalize_or_zero()).collect();
    let mut around: Vec<Vec<(u32, u8)>> = vec![Vec::new(); mesh.points.len()];
    for (f, face) in mesh.faces.iter().enumerate() {
        for (k, &i) in QuadMesh::corners(face).iter().enumerate() {
            around[i as usize].push((f as u32, k as u8));
        }
    }
    let mut out = vec![[Vec3::Z; 4]; mesh.faces.len()];
    let sides = |f: u32, k: u8| {
        let c = QuadMesh::corners(&mesh.faces[f as usize]);
        let (n, k) = (c.len(), k as usize);
        [c[(k + 1) % n], c[(k + n - 1) % n]]
    };
    for near in &around {
        let mut group: Vec<usize> = (0..near.len()).collect();
        for a in 0..near.len() {
            for b in 0..a {
                let (x, y) = (sides(near[a].0, near[a].1), sides(near[b].0, near[b].1));
                let beside = x.iter().any(|p| y.contains(p));
                if beside && unit[near[a].0 as usize].dot(unit[near[b].0 as usize]) >= limit {
                    let (from, to) = (group[a].max(group[b]), group[a].min(group[b]));
                    group.iter_mut().filter(|g| **g == from).for_each(|g| *g = to);
                }
            }
        }
        for (i, &(f, k)) in near.iter().enumerate() {
            let same = near.iter().zip(&group).filter(|(_, g)| **g == group[i]);
            let sum: Vec3 = same.map(|((g, _), _)| flat[*g as usize]).sum();
            out[f as usize][k as usize] = sum.try_normalize().unwrap_or(unit[f as usize]);
        }
    }
    out
}

/// As MikkTSpace has it, for corners that share point, normal, map and way around.
fn tangents(corners: &mut [Corner]) {
    use std::collections::HashMap;
    type Key = ([u32; 3], [i32; 3], [u32; 2], bool);
    let key = |c: &Corner, side: bool| -> Key {
        (
            c.point.to_array().map(f32::to_bits),
            c.normal.to_array().map(|x| (x * 1e4).round() as i32),
            c.uv.to_array().map(f32::to_bits),
            side,
        )
    };
    let mut sums: HashMap<Key, Vec3> = HashMap::with_capacity(corners.len() / 3);
    let ways: Vec<(Vec3, bool)> = corners
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| {
            let (e1, e2) = (t[1].point - t[0].point, t[2].point - t[0].point);
            let (a, b) = (t[1].uv - t[0].uv, t[2].uv - t[0].uv);
            let side = a.perp_dot(b) > 0.0;
            let way = (e1 * b.y - e2 * a.y) * if side { 1.0 } else { -1.0 };
            (way.normalize_or_zero(), side)
        })
        .collect();
    for (t, (way, side)) in corners.as_chunks::<3>().0.iter().zip(&ways) {
        for k in 0..3 {
            let (c, n) = (&t[k], t[k].normal);
            let flat = |v: Vec3| (v - n * n.dot(v)).normalize_or_zero();
            let (p, q) = (flat(t[(k + 1) % 3].point - c.point), flat(t[(k + 2) % 3].point - c.point));
            let angle = p.dot(q).clamp(-1.0, 1.0).acos();
            *sums.entry(key(c, *side)).or_default() += flat(*way) * angle;
        }
    }
    for (t, (_, side)) in corners.as_chunks_mut::<3>().0.iter_mut().zip(&ways) {
        for c in t {
            let way = sums.get(&key(c, *side)).copied().unwrap_or(Vec3::X);
            let way = way.try_normalize().unwrap_or_else(|| c.normal.any_orthonormal_vector());
            c.tangent = way.extend(if *side { 1.0 } else { -1.0 });
        }
    }
}
