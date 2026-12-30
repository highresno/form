//! Everything that takes time, away from the window. The window asks, goes on, and is told when it is done.

use app_engine::Line;
use app_mesh::{Bvh, Edges, NONE, QuadMesh, Source};
use app_project::{Laying, Model, Project, Shape, Surface, lay_part};
use app_retopo::Piece;
use glam::Vec3;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};

/// A model that is ready to work on.
pub struct Loaded {
    pub model: Model,
    pub tree: Arc<Bvh>,
    pub pieces: Vec<Arc<Piece>>,
    pub sides: app_project::Sides,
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

pub fn load(source: Source) -> Loaded {
    let model = Model::new(source);
    let s = &model.source;
    let tree = Arc::new(Bvh::new(&s.points, &s.triangles));
    let pieces = (0..s.parts.len()).into_par_iter().map(|i| Arc::new(Piece::new(s, i))).collect();
    let sides = app_project::Sides::of(s);
    Loaded { model, tree, pieces, sides }
}

pub fn is_project(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("form"))
}

pub fn open(post: &Post, path: PathBuf) {
    if is_project(&path) {
        match app_project::open(&path) {
            Ok((project, model)) => {
                let source = Arc::unwrap_or_clone(model.source);
                let loaded = Arc::new(load(source));
                post.send(News::Opened { project: Box::new(project), loaded, path: Some(path), restored: None });
            }
            Err(e) => post.send(News::Failed(format!("error.{}", e.code()))),
        }
        return;
    }
    match app_mesh::import(&path) {
        Ok(source) => fresh(post, source),
        Err(e) => post.send(News::Failed(format!("error.{}", e.code()))),
    }
}

pub fn sample(post: &Post, code: &str) {
    if let Some(mut source) = app_mesh::sample(code) {
        source.name = app_labels::of("sample", code);
        fresh(post, source);
    }
}

/// Nothing in it yet.
pub fn empty(post: &Post) {
    fresh(post, Source { name: app_labels::label("project.new").to_owned(), ..Source::default() });
}

fn fresh(post: &Post, source: Source) {
    let mut project = Project { name: source.name.clone(), ..Project::default() };
    // Smaller maps where there is no graphics card, for tests.
    if let Some(size) = std::env::var("FORM_MAP").ok().and_then(|s| s.parse().ok()) {
        (project.bake.size, project.bake.rays) = (size, 16);
    }
    post.send(News::Opened { project: Box::new(project), loaded: Arc::new(load(source)), path: None, restored: None });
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
}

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
    if memory.loaded.as_ref().is_none_or(|l| !Arc::ptr_eq(l, &loaded)) {
        *memory = Memory { loaded: Some(loaded.clone()), parts: vec![Vec::new(); loaded.pieces.len()] };
    }
    let mut parts: Vec<Option<Arc<QuadMesh>>> = vec![None; loaded.pieces.len()];
    let mut failed = Vec::new();
    if !project.retopo.keep {
        let all = Laying::all(&project.retopo, &loaded.model, &loaded.pieces);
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
    let shape = Shape::put_together(&project.retopo, &loaded.model, &parts, &loaded.tree);
    let surface = if quick {
        Surface::quick(shape.mesh, &project)
    } else {
        Surface::new(shape.mesh, &project, Some(&loaded.model.source))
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
