//! Everything that takes time, away from the window. The window asks, goes on, and is told when it is done.

use app_engine::Line;
use app_mesh::{Bvh, Edges, NONE, QuadMesh, Source};
use app_project::{Form, FormMemory, FormPart, Laying, Model, Outline, Project, Shape, Surface, What, lay_part};
use app_retopo::Piece;
use glam::Vec3;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};

/// A model that is ready to work on.
pub struct Loaded {
    /// What was opened. It never changes, and is what is written to the file.
    pub base: Model,
    /// That with text and shapes beside it.
    pub model: Model,
    pub tree: Arc<Bvh>,
    /// Of what was opened. The parts of the forms come after them.
    pub pieces: Vec<Arc<Piece>>,
    pub sides: app_project::Sides,
    /// What the forms were when this was made, and their parts.
    pub forms: Vec<Form>,
    pub form_parts: Vec<FormPart>,
}

impl Loaded {
    /// What his settings for symmetry and quads are about: a text beside the model does not move its middle.
    pub fn main(&self) -> &Model {
        if self.base.source.points.is_empty() { &self.model } else { &self.base }
    }

    /// Which way the front of each part looks, if it is text or a shape.
    fn fronts(&self) -> Vec<Option<glam::Vec3>> {
        let forms = self.form_parts.iter().map(|p| self.forms.get(p.form).map(Form::front));
        std::iter::repeat_n(None, self.pieces.len()).chain(forms).collect()
    }

    /// The form a part belongs to.
    pub fn form_of(&self, part: u32) -> Option<u64> {
        let part = self.form_parts.get((part as usize).checked_sub(self.pieces.len())?)?;
        Some(self.forms.get(part.form)?.id)
    }
}

/// What the quads became, with what the window needs to draw and to point at them.
pub struct Shaped {
    /// What it was made from.
    pub project: Arc<Project>,
    pub loaded: Arc<Loaded>,
    pub quick: bool,
    pub surface: Surface,
    pub edges: Edges,
    pub idle: Vec<u64>,
    /// Parts that could not be laid over.
    pub failed: Vec<u32>,
    pub quads: Vec<usize>,
    pub tris: usize,
    /// The flat map, with V down: the lines inside, and those around the islands.
    pub flat_wire: Vec<Line>,
    pub flat_seams: Vec<Line>,
    pub flat_tree: Bvh,
}

pub struct Restored(pub crate::home::Kept);

pub enum News {
    Opened {
        project: Box<Project>,
        loaded: Arc<Loaded>,
        path: Option<PathBuf>,
        /// Open before an update, and how it was.
        restored: Option<Restored>,
    },
    /// The collection was looked through.
    Library(Box<app_engine::Library>),
    /// A drawing for the project that is open.
    Drawing(Box<Form>),
    Saved {
        project: Arc<Project>,
        path: PathBuf,
    },
    Shaped(Box<Shaped>),
    /// How many parts of how many.
    Laid(usize, usize),
    Exported(PathBuf),
    Failed(String),
    Picked(Want, PathBuf),
    /// He closed the window where a file is chosen.
    NotPicked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Model,
    Project,
    SaveAs,
    ExportTo,
    Drawing,
}

/// Where news goes. The window wakes when some comes.
#[derive(Clone)]
pub struct Post {
    pub to: Sender<News>,
    pub ctx: egui::Context,
}

impl Post {
    pub fn send(&self, news: News) {
        if self.to.send(news).is_ok() {
            self.ctx.request_repaint();
        }
    }

    /// Does something on a thread of its own.
    pub fn away(&self, work: impl FnOnce(&Self) + Send + 'static) {
        let post = self.clone();
        std::thread::spawn(move || work(&post));
    }
}

pub fn load(source: Source, forms: &[Form]) -> Loaded {
    let base = Model::new(source);
    let s = &base.source;
    let pieces = (0..s.parts.len()).into_par_iter().map(|i| Arc::new(Piece::new(s, i))).collect();
    beside(base, pieces, forms, &mut FormMemory::default())
}

/// The model with the forms beside it.
fn beside(base: Model, pieces: Vec<Arc<Piece>>, forms: &[Form], memory: &mut FormMemory) -> Loaded {
    let form_parts = memory.parts(forms);
    let model = if form_parts.is_empty() {
        base.clone()
    } else {
        Model::new(app_project::with_forms(&base.source, forms, &form_parts))
    };
    let s = &model.source;
    let tree = Arc::new(Bvh::new(&s.points, &s.triangles));
    let sides = app_project::Sides::of(s);
    Loaded { base, model, tree, pieces, sides, forms: forms.to_vec(), form_parts }
}

pub fn is_project(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("form"))
}

pub fn is_drawing(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

/// A drawing as a form, or what to say.
pub fn read_drawing(path: &Path) -> Result<Form, String> {
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = std::fs::read(path).map_err(|_| "error.import.read".to_owned())?;
    let sheets = app_outline::svg(&name, &bytes).map_err(|e| format!("error.{}", e.code()))?;
    Ok(Form { id: 1, what: What::Drawing { name }, outline: Outline::new(sheets, true), ..Form::default() })
}

fn form_name(form: &Form) -> String {
    match &form.what {
        What::Drawing { name } => name.clone(),
        _ => app_labels::label("project.new").to_owned(),
    }
}

pub fn open(post: &Post, path: PathBuf) {
    if is_project(&path) {
        match app_project::open(&path) {
            Ok((project, model)) => {
                let source = Arc::unwrap_or_clone(model.source);
                let loaded = Arc::new(load(source, &project.forms));
                post.send(News::Opened { project: Box::new(project), loaded, path: Some(path), restored: None });
            }
            Err(e) => post.send(News::Failed(format!("error.{}", e.code()))),
        }
        return;
    }
    if is_drawing(&path) {
        match read_drawing(&path) {
            Ok(form) => {
                let source = Source { name: form_name(&form), ..Source::default() };
                fresh(post, source, vec![form]);
            }
            Err(code) => post.send(News::Failed(code)),
        }
        return;
    }
    match app_mesh::import(&path) {
        Ok(source) => fresh(post, source, vec![]),
        Err(e) => post.send(News::Failed(format!("error.{}", e.code()))),
    }
}

pub fn sample(post: &Post, code: &str) {
    if let Some(mut source) = app_mesh::sample(code) {
        source.name = app_labels::of("sample", code);
        fresh(post, source, vec![]);
    }
}

/// Nothing in it yet.
pub fn empty(post: &Post) {
    fresh(post, Source { name: app_labels::label("project.new").to_owned(), ..Source::default() }, vec![]);
}

fn fresh(post: &Post, source: Source, forms: Vec<Form>) {
    let next_id = forms.len() as u64;
    let mut project = Project { name: source.name.clone(), forms, next_id, ..Project::default() };
    // Smaller maps where there is no graphics card, for tests.
    if let Some(size) = std::env::var("FORM_MAP").ok().and_then(|s| s.parse().ok()) {
        (project.bake.size, project.bake.rays) = (size, 16);
    }
    // What he opens stays as it is until he asks for new quads.
    project.retopo.keep = !source.parts.is_empty();
    let loaded = Arc::new(load(source, &project.forms));
    post.send(News::Opened { project: Box::new(project), loaded, path: None, restored: None });
}

struct Wish {
    loaded: Arc<Loaded>,
    project: Arc<Project>,
    quick: bool,
}

/// Lays quads on its own thread. Only the newest wish counts.
pub struct Shaper {
    wish: Arc<(Mutex<Option<Wish>>, Condvar)>,
}

impl Shaper {
    pub fn new(post: Post) -> Self {
        let wish = Arc::new((Mutex::new(None), Condvar::new()));
        let own = wish.clone();
        std::thread::spawn(move || work(&own, &post));
        Self { wish }
    }

    pub fn ask(&self, loaded: Arc<Loaded>, project: Arc<Project>, quick: bool) {
        let (slot, bell) = &*self.wish;
        if let Ok(mut slot) = slot.lock() {
            *slot = Some(Wish { loaded, project, quick });
        }
        bell.notify_one();
    }
}

/// How many ways of laying each part are remembered, so that undo is there at once.
const KEPT: usize = 6;

#[derive(Default)]
struct Memory {
    loaded: Option<Arc<Loaded>>,
    parts: Vec<Vec<(Laying, Option<Arc<QuadMesh>>)>>,
    forms: FormMemory,
    /// The mesh from the file has been shown.
    is_own_seen: bool,
}

/// More faces than this take so long to lay flat that the model is shown before it is done.
const MANY: usize = 40_000;

fn work(wish: &(Mutex<Option<Wish>>, Condvar), post: &Post) {
    let (slot, bell) = wish;
    let mut memory = Memory::default();
    loop {
        let next = {
            let Ok(mut held) = slot.lock() else { return };
            loop {
                if let Some(next) = held.take() {
                    break next;
                }
                let Ok(again) = bell.wait(held) else { return };
                held = again;
            }
        };
        let is_old = || slot.lock().is_ok_and(|s| s.is_some());
        if let Some(shaped) = shape(&mut memory, next, post, &is_old) {
            post.send(News::Shaped(Box::new(shaped)));
        }
    }
}

fn shape(memory: &mut Memory, wish: Wish, post: &Post, is_old: &(dyn Fn() -> bool + Sync)) -> Option<Shaped> {
    let Wish { loaded, project, quick } = wish;
    if memory.loaded.as_ref().is_none_or(|l| !Arc::ptr_eq(&l.base.source, &loaded.base.source)) {
        let forms = std::mem::take(&mut memory.forms);
        *memory = Memory { parts: vec![Vec::new(); loaded.pieces.len()], forms, ..Memory::default() };
    }
    // Text and shapes first: they are part of what the quads lie on.
    let known = [Some(&loaded), memory.loaded.as_ref()].into_iter().flatten().find(|l| l.forms == project.forms);
    let loaded = match known {
        Some(l) => l.clone(),
        None => Arc::new(beside(loaded.base.clone(), loaded.pieces.clone(), &project.forms, &mut memory.forms)),
    };
    memory.loaded = Some(loaded.clone());
    let mut parts: Vec<Option<Arc<QuadMesh>>> = vec![None; loaded.pieces.len()];
    let mut failed = Vec::new();
    if !project.retopo.keep {
        let all = Laying::all(&project.retopo, loaded.main(), &loaded.pieces);
        let known = |l: &Laying| memory.parts[l.part as usize].iter().any(|(k, _)| k == l);
        let mut todo: Vec<&Laying> = all.iter().filter(|l| !known(l)).collect();
        // The large ones first, so that the last to finish is a small one.
        todo.sort_by_key(|l| std::cmp::Reverse(loaded.pieces[l.part as usize].triangles.len()));
        let done = std::sync::atomic::AtomicUsize::new(0);
        let count = todo.len();
        if count > 0 {
            post.send(News::Laid(0, count));
        }
        let made: Vec<(Laying, Option<Arc<QuadMesh>>)> = todo
            .par_iter()
            .with_max_len(1)
            .filter_map(|l| {
                if is_old() {
                    return None;
                }
                let mesh = lay_part(&loaded.pieces[l.part as usize], l).map(Arc::new);
                post.send(News::Laid(done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1, count));
                Some(((*l).clone(), mesh))
            })
            .collect();
        let is_whole = made.len() == count;
        for (laying, mesh) in made {
            let kept = &mut memory.parts[laying.part as usize];
            kept.push((laying, mesh));
            if kept.len() > KEPT {
                kept.remove(0);
            }
        }
        if !is_whole {
            return None;
        }
        for l in &all {
            let i = l.part as usize;
            parts[i] = memory.parts[i].iter().find(|(k, _)| k == l).and_then(|(_, m)| m.clone());
            if parts[i].is_none() {
                failed.push(l.part);
            }
        }
    }
    let steps: Vec<app_retopo::Step> =
        project.retopo.now().filter(|s| s.on && s.step.is_before()).map(|s| (*s.step).clone()).collect();
    let first = loaded.pieces.len() as u32;
    let tell = |done, of| post.send(News::Laid(done, of));
    let laid = memory.forms.lay(&loaded.forms, &loaded.form_parts, &steps, first, is_old, &tell)?;
    failed.extend(laid.iter().enumerate().filter(|(_, m)| m.is_none()).map(|(i, _)| first + i as u32));
    let forms: Vec<QuadMesh> = laid.into_iter().flatten().collect();
    let shape = Shape::put_together(&project.retopo, loaded.main(), &parts, &forms, &loaded.tree);
    let is_first = project.retopo.keep && !std::mem::replace(&mut memory.is_own_seen, project.retopo.keep);
    if is_first && !quick && shape.mesh.faces.len() > MANY {
        let surface = Surface::quick(shape.mesh.clone(), &project);
        let (idle, failed) = (shape.idle.clone(), failed.clone());
        let soon = finish(project.clone(), loaded.clone(), true, surface, idle, failed);
        post.send(News::Shaped(Box::new(soon)));
        post.send(News::Laid(0, 1));
    }
    let surface = if quick {
        Surface::quick(shape.mesh, &project)
    } else {
        Surface::new(shape.mesh, &project, Some(&loaded.model.source), &loaded.fronts())
    };
    Some(finish(project, loaded, quick, surface, shape.idle, failed))
}

fn finish(
    project: Arc<Project>,
    loaded: Arc<Loaded>,
    quick: bool,
    surface: Surface,
    idle: Vec<u64>,
    failed: Vec<u32>,
) -> Shaped {
    let mesh = &surface.mesh;
    let edges = mesh.edges();
    let (mut flat_wire, mut flat_seams) = (Vec::new(), Vec::new());
    let flat = |f: usize, k: usize| {
        let p = surface.unwrap.at[f][k];
        [p.x, 1.0 - p.y, 0.0]
    };
    if !quick {
        for (f, face) in mesh.faces.iter().enumerate() {
            let n = QuadMesh::corners(face).len();
            for (k, &e) in edges.of_face[f].iter().enumerate().take(n) {
                if e == NONE {
                    continue;
                }
                let line = Line { a: flat(f, k), width: 1.0, b: flat(f, (k + 1) % n), color: [0; 4] };
                let [one, other] = edges.faces[e as usize];
                if other == NONE || surface.unwrap.is_seam.get(e as usize).copied().unwrap_or(false) {
                    flat_seams.push(line);
                } else if one as usize == f {
                    flat_wire.push(line);
                }
            }
        }
    }
    let points: Vec<Vec3> = surface.corners.iter().map(|c| Vec3::new(c.uv.x, 1.0 - c.uv.y, 0.0)).collect();
    let triangles: Vec<[u32; 3]> = (0..points.len() as u32 / 3).map(|t| [t * 3, t * 3 + 1, t * 3 + 2]).collect();
    let flat_tree = if quick { Bvh::default() } else { Bvh::new(&points, &triangles) };
    let mut quads = vec![0; loaded.model.source.parts.len()];
    for part in &mesh.part {
        if let Some(q) = quads.get_mut(*part as usize) {
            *q += 1;
        }
    }
    let tris = mesh.faces.iter().filter(|f| f[3] == NONE).count();
    Shaped { project, loaded, quick, edges, idle, failed, quads, tris, flat_wire, flat_seams, flat_tree, surface }
}
