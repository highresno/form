//! Text and shapes: flat outlines that stand up with depth and bevel. What he wrote and chose is kept, so all of it can
//! be changed later. The outline is kept too, so that the file opens where the font is missing.

use app_mesh::{QuadMesh, Source};
use app_outline::{Base, Drawn, Dress, Flat, Sheet, Text};
use app_retopo::Step;
use glam::{Affine3A, EulerRot, Quat, Vec2, Vec3, vec2, vec3};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum What {
    Text(Text),
    Drawn(Drawn),
    /// From a file. The outline is all there is.
    Drawing {
        name: String,
    },
}

/// The flat pieces. Shared, and the same one is known again at once.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Outline(pub Arc<Vec<Sheet>>);

impl PartialEq for Outline {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl Outline {
    /// `on_ground`: the lowest point at zero. Text stands on its line instead.
    pub fn new(mut sheets: Vec<Sheet>, on_ground: bool) -> Self {
        let low = sheets.iter().map(|s| s.at.y + s.bounds()[0].y).fold(f32::INFINITY, f32::min);
        if on_ground && low.is_finite() {
            sheets.iter_mut().for_each(|s| s.at.y -= low);
        }
        Self(Arc::new(sheets))
    }
}

/// `depth`, `bevel` and `edge` are parts of `size`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    pub id: u64,
    pub on: bool,
    pub what: What,
    pub size: f32,
    pub depth: f32,
    pub bevel: f32,
    /// Rows of quads in the bevel.
    pub rounds: u32,
    /// How wide the edge loop around the outline is.
    pub edge: f32,
    /// How many quads there are along one `size`.
    pub fine: f32,
    pub at: Vec3,
    /// Around up, and leaning back, in degrees.
    pub turn: f32,
    pub lean: f32,
    pub outline: Outline,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            id: 0,
            on: true,
            what: What::Drawn(Drawn::ALL[0]),
            size: 1.0,
            depth: 0.2,
            bevel: 0.015,
            rounds: 3,
            edge: 0.02,
            fine: 25.0,
            at: Vec3::ZERO,
            turn: 0.0,
            lean: 0.0,
            outline: Outline::default(),
        }
    }
}

impl Form {
    fn dress(&self) -> Dress {
        Dress { depth: self.depth, bevel: self.bevel, rounds: self.rounds, edge: self.edge }
    }

    /// Which way its front looks.
    pub fn front(&self) -> Vec3 {
        self.turned() * Vec3::NEG_Y
    }

    fn turned(&self) -> Quat {
        Quat::from_euler(EulerRot::ZXY, self.turn.to_radians(), -self.lean.to_radians(), 0.0)
    }

    /// From one piece as it was drawn to where it stands.
    fn place(&self, at: Vec2) -> Affine3A {
        Affine3A::from_scale_rotation_translation(Vec3::splat(self.size.max(1e-6)), self.turned(), self.at)
            * Affine3A::from_translation(vec3(at.x, 0.0, at.y))
    }
}

/// One flat piece of a form. They come after the parts of the model.
#[derive(Clone)]
pub struct FormPart {
    /// Which of the forms.
    pub form: usize,
    pub name: String,
    at: Vec2,
    base: Arc<Base>,
}

/// What decides how the front of a piece is laid.
#[derive(Clone, PartialEq)]
struct FormLaying {
    rings: Arc<Base>,
    wide: f32,
    quads: u32,
    steps: Vec<Step>,
}

/// What was made before, so that the same letter is only laid once and undo is there at once.
#[derive(Default)]
pub struct FormMemory {
    bases: Vec<Arc<Base>>,
    flats: Vec<(FormLaying, Option<Arc<Flat>>)>,
}

const MOST: usize = 400;

impl FormMemory {
    fn trim(&mut self) {
        let over = self.flats.len().saturating_sub(MOST);
        self.flats.drain(..over);
        let over = self.bases.len().saturating_sub(MOST);
        self.bases.drain(..over);
    }

    /// The pieces of all forms that are on.
    pub fn parts(&mut self, forms: &[Form]) -> Vec<FormPart> {
        self.trim();
        let on = || forms.iter().enumerate().filter(|(_, f)| f.on);
        let mut new: Vec<&Sheet> = Vec::new();
        for sheet in on().flat_map(|(_, f)| f.outline.0.iter()) {
            if !self.bases.iter().any(|b| b.sheet.rings == sheet.rings) && !new.iter().any(|s| s.rings == sheet.rings) {
                new.push(sheet);
            }
        }
        let made: Vec<Arc<Base>> = new.par_iter().map(|s| Arc::new(Base::new((*s).clone()))).collect();
        self.bases.extend(made);
        let mut out: Vec<FormPart> = Vec::new();
        for (form, f) in on() {
            for sheet in f.outline.0.iter() {
                let Some(base) = self.bases.iter().find(|b| b.sheet.rings == sheet.rings) else { continue };
                let same = out.iter().filter(|p| p.name.split(' ').next() == Some(&sheet.name)).count();
                let is_one = same == 0 || sheet.name.contains(' ');
                let name = if is_one { sheet.name.clone() } else { format!("{} {}", sheet.name, same + 1) };
                out.push(FormPart { form, name, at: sheet.at, base: base.clone() });
            }
        }
        out
    }

    /// The quads of every piece. `first`: the number of the first. None: he wants something else by now.
    pub fn lay(
        &mut self,
        forms: &[Form],
        parts: &[FormPart],
        steps: &[Step],
        first: u32,
        is_old: &(dyn Fn() -> bool + Sync),
        tell: &(dyn Fn(usize, usize) + Sync),
    ) -> Option<Vec<Option<QuadMesh>>> {
        let wanted: Vec<FormLaying> = parts.iter().map(|p| laying(&forms[p.form], p, steps)).collect();
        let mut todo: Vec<&FormLaying> = Vec::new();
        for l in &wanted {
            if !self.flats.iter().any(|(k, _)| k == l) && !todo.contains(&l) {
                todo.push(l);
            }
        }
        let (done, count) = (AtomicUsize::new(0), todo.len());
        if count > 0 {
            tell(0, count);
        }
        let made: Vec<(FormLaying, Option<Arc<Flat>>)> = todo
            .par_iter()
            .with_max_len(1)
            .filter(|_| !is_old())
            .map(|l| {
                let settings = app_retopo::Settings { quads: l.quads, ..Default::default() };
                let flat = l.rings.lay(l.wide, l.quads, &settings, &l.steps).map(Arc::new);
                tell(done.fetch_add(1, Ordering::Relaxed) + 1, count);
                ((*l).clone(), flat)
            })
            .collect();
        let is_whole = made.len() == todo.len();
        self.flats.extend(made);
        if !is_whole {
            return None;
        }
        let dressed = |(i, (part, l)): (usize, (&FormPart, &FormLaying))| {
            let flat = self.flats.iter().find(|(k, _)| k == l)?.1.as_ref()?;
            let form = &forms[part.form];
            let mut mesh = app_outline::dress(&part.base, flat, &form.dress());
            let place = form.place(part.at);
            mesh.points.iter_mut().for_each(|p| *p = place.transform_point3(*p));
            mesh.part = vec![first + i as u32; mesh.faces.len()];
            Some(mesh)
        };
        Some(parts.par_iter().zip(&wanted).enumerate().map(dressed).collect())
    }
}

fn laying(form: &Form, part: &FormPart, steps: &[Step]) -> FormLaying {
    // In whole steps, so that the quads stay as they are while he changes the bevel.
    let wide = form.dress().inwards(&part.base).max(1e-4);
    let wide = 2f32.powf(wide.log2().round());
    let (area, around) = part.base.measure();
    // Something thin has little area, but its outline must still be followed.
    let quads = (area * form.fine * form.fine).max(around * form.fine * 0.35).clamp(4.0, 20_000.0) as u32;
    let back = form.place(part.at).inverse();
    let [low, high] = part.base.sheet.bounds();
    let near = vec2(0.05, 0.05);
    let (low, high) = (low - near, high + near);
    let local = |p: &Vec3| back.transform_point3(*p);
    let is_near = |line: &[Vec3]| {
        line.iter().map(local).any(|p| {
            p.y.abs() < form.depth / 2.0 + 0.1 && vec2(p.x, p.z).cmpge(low).all() && vec2(p.x, p.z).cmple(high).all()
        })
    };
    let lie = |line: &[Vec3]| line.iter().map(local).map(|p| vec3(p.x, 0.0, p.z)).collect();
    let steps = steps
        .iter()
        .filter_map(|s| match s {
            Step::Guide { line, firm } if is_near(line) => Some(Step::Guide { line: lie(line), firm: *firm }),
            Step::Density { path, radius, finer } if is_near(path) => {
                Some(Step::Density { path: lie(path), radius: radius / form.size.max(1e-6), finer: *finer })
            }
            _ => None,
        })
        .collect();
    FormLaying { rings: part.base.clone(), wide, quads, steps }
}

/// The model with the forms beside it: smooth bevels and exact normals, to bake from.
pub fn with_forms(model: &Source, forms: &[Form], parts: &[FormPart]) -> Source {
    let all: Vec<Source> = parts
        .par_iter()
        .map(|part| {
            let form = &forms[part.form];
            let mut own = app_outline::source(&part.base, &form.dress());
            let (place, turned) = (form.place(part.at), form.turned());
            own.points.iter_mut().for_each(|p| *p = place.transform_point3(*p));
            own.normals.iter_mut().flatten().for_each(|n| *n = turned * *n);
            own.parts.iter_mut().for_each(|p| p.name.clone_from(&part.name));
            own
        })
        .collect();
    let mut out = model.clone();
    all.iter().for_each(|s| out.append(s));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn star() -> Form {
        let shape = Drawn::ALL[3];
        Form {
            what: What::Drawn(shape),
            outline: Outline::new(app_outline::drawn("star", &shape), true),
            size: 2.0,
            at: vec3(5.0, 0.0, 1.0),
            ..Form::default()
        }
    }

    #[test]
    fn a_form_stands_where_it_was_put_and_keeps_its_quads_when_the_bevel_changes() {
        let mut memory = FormMemory::default();
        let mut lay = |form: &Form| {
            let forms = [form.clone()];
            let parts = memory.parts(&forms);
            let mesh = memory.lay(&forms, &parts, &[], 7, &|| false, &|_, _| {}).unwrap().remove(0).unwrap();
            (mesh, with_forms(&Source::default(), &forms, &parts))
        };
        let (mesh, source) = lay(&star());
        assert!(mesh.quad_count() == mesh.faces.len() && mesh.part.iter().all(|p| *p == 7));
        let [low, high] = source.bounds();
        assert!((low.z - 1.0).abs() < 1e-4 && (high.y - low.y - 0.4).abs() < 1e-4, "{low} {high}");
        assert!((low.x + high.x - 10.0).abs() < 1e-3);
        let (other, _) = lay(&Form { bevel: 0.018, depth: 0.5, ..star() });
        assert!(other.faces.len() >= mesh.faces.len());
        assert_eq!(memory.flats.len(), 1);
    }

    #[test]
    fn the_front_and_the_back_of_a_form_are_whole_on_the_flat_map() {
        let mut memory = FormMemory::default();
        let forms = [Form { turn: 30.0, lean: 20.0, ..star() }];
        let parts = memory.parts(&forms);
        let mesh = memory.lay(&forms, &parts, &[], 0, &|| false, &|_, _| {}).unwrap().remove(0).unwrap();
        let front = forms[0].front();
        let on = |way: f32| -> Vec<usize> {
            (0..mesh.faces.len()).filter(|&f| mesh.area_normal(f).normalize().dot(front) * way > 0.1).collect()
        };
        let sides = [on(1.0), on(-1.0)];
        let surface = crate::Surface::new(mesh, &crate::Project::default(), None, &[Some(front)]);
        for side in sides {
            let island = surface.unwrap.island_of[side[0]];
            assert!(side.len() > 100 && side.iter().all(|&f| surface.unwrap.island_of[f] == island));
        }
    }

    #[test]
    fn a_form_is_the_same_after_it_was_written_and_read() {
        let form = star();
        let text = serde_json::to_string(&form).unwrap();
        assert_eq!(serde_json::from_str::<Form>(&text).unwrap(), form);
    }
}
