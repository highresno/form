//! The window: what is open, what is chosen, and the order things happen in.

use crate::camera::Moving;
use crate::picture::Picture;
use crate::settings::Settings;
use crate::tools::{Hold, Hover, Tool};
use crate::work::{self, Loaded, News, Post, Shaped, Shaper, Want};
use app_engine::{Around, Channel, Engine, Gpu, Line, Seen};
use app_labels::label;
use app_project::{MapKind, Project, Spot, Store};
use app_ui_kit::tokens::{self, Type};
use app_ui_kit::{Did, button, plate, text};
use egui::{Align2, Rect, Ui, pos2, vec2};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Workspace {
    Retopo,
    Uv,
    Bake,
    Paint,
}

impl Workspace {
    pub const ALL: [Self; 4] = [Self::Retopo, Self::Uv, Self::Bake, Self::Paint];

    pub fn of(number: usize) -> Self {
        Self::ALL.get(number).copied().unwrap_or(Self::Retopo)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Retopo => "workspace.retopo",
            Self::Uv => "workspace.uv",
            Self::Bake => "workspace.bake",
            Self::Paint => "workspace.paint",
        }
    }
}

/// What the retopo view shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Show {
    Source,
    Quads,
}

/// How long he must rest before the flat map of what he works on by hand is made. With more faces than `HEAVY` it
/// takes so long that it would be in his way.
const RESTS: Duration = Duration::from_millis(1500);
const RESTS_LONG: Duration = Duration::from_secs(20);
const HEAVY: usize = 20_000;

/// What is open.
pub struct Doc {
    pub store: Store,
    pub loaded: Arc<Loaded>,
    pub path: Option<PathBuf>,
    pub shaped: Option<Box<Shaped>>,
    /// What was last asked for.
    asked: Option<(Arc<Project>, bool)>,
    /// When that was.
    asked_at: Instant,
    /// Counts new surfaces.
    pub surface_number: u64,
    /// The settings the maps were baked with, or are being baked with, and whether shade and edges are among them.
    baked: Option<(app_project::Bake, bool)>,
}

impl Doc {
    /// What the title shows: the file it is saved in, or what it was opened from.
    pub fn name(&self) -> String {
        let file = self.path.as_ref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned());
        file.unwrap_or_else(|| self.store.get().name.clone())
    }
}

pub struct Toast {
    pub icon: &'static str,
    pub words: String,
    pub is_error: bool,
    pub until: f64,
}

/// What is chosen in the lists.
#[derive(Default)]
pub struct Chosen {
    pub step: Option<u64>,
    pub part: Option<u32>,
    /// Text or a shape.
    pub form: Option<u64>,
    pub layer: Option<u64>,
    /// Others that are chosen with it.
    pub more: Vec<u64>,
    /// The mask he works on. None: what the layer is made of.
    pub mask: Option<Spot>,
    /// A place on the island.
    pub island: Option<glam::Vec3>,
    /// The mask or the filter in the layer that shows its values.
    pub item: Option<u64>,
    pub renaming: Option<(u64, String)>,
}

pub struct App {
    pub engine: Engine,
    pub render: eframe::egui_wgpu::RenderState,
    news: Receiver<News>,
    pub post: Post,
    shaper: Shaper,
    pub settings: Settings,
    pub doc: Option<Doc>,
    pub workspace: Workspace,
    pub tool: [Tool; 4],
    pub chosen: Chosen,
    pub show: Show,
    /// What is chosen of the mesh in Retopo.
    pub picked: app_retopo::hand::Picked,
    pub pen: crate::pen::Pen,
    /// A ring around something that joins nothing yet. The next one on the same part is joined to it.
    pub waiting: Vec<glam::Vec3>,
    pub waiting_part: u32,
    pub filling: crate::fill::Filling,
    pub topo: Option<Arc<crate::mesh::Topo>>,
    pub live: Option<crate::mesh::Live>,
    /// Where he pressed to turn the view with the first button.
    pub turned_from: Option<egui::Pos2>,
    /// Keys to the right on the keyboard that were pressed, where they are for the camera.
    pub pad: Vec<(egui::Key, egui::Modifiers)>,
    pub docking: app_docking::Docking,
    /// Panels he wants to see, or not any more.
    pub toggled: Vec<app_docking::Panel>,
    pub wanted: Option<app_docking::Panel>,
    /// Where the canvas is, when it is seen, and whether the flat map is.
    pub canvas: Option<Rect>,
    pub has_map: bool,
    /// As it lies on the disk.
    pub kept_layouts: String,
    /// The layout is getting a name.
    pub layout_name: Option<String>,
    /// How much room the two sides of the bar over the canvas took.
    pub bar_wide: [f32; 2],
    pub checker: bool,
    pub wire: bool,
    /// What is seen when painting, None is the finished material.
    pub channel: Option<Channel>,
    pub map: Channel,
    pub camera: Moving,
    /// The middle of the flat view, and how many points one whole map is wide.
    pub flat: Option<(egui::Vec2, f32)>,
    /// Set while the flat view has its turn.
    /// How the model was last seen.
    pub space_eye: Option<crate::camera::Eye>,
    pub flat_now: Option<crate::view::FlatEye>,
    /// Which of the two pictures what he holds, or points at, belongs to.
    pub hold_flat: bool,
    pub hover_flat: bool,
    /// The pointer is over the flat view, or was so last.
    pub over_flat: bool,
    /// Nothing lies over the picture.
    pub clean: bool,
    /// When he last asked to see what is chosen.
    pub last_focus: f64,
    pub pictures: [Picture; 2],
    pub hold: Hold,
    pub hover: Hover,
    pub mirror: [bool; 3],
    pub last_painted: Option<egui::Pos2>,
    /// The two greys for masks: what the brush lays on, and what the eraser does.
    pub ink: [f32; 2],
    /// The mask he works on is seen alone.
    pub is_alone: bool,
    /// A mask on its way to another layer.
    pub mask_drag: Option<Spot>,
    /// A mask or filter on its way to another place: its layer, its list and its number.
    pub item_drag: Option<(u64, crate::panels::List, u64)>,
    /// When and where he last chose something on the model.
    pub last_pick: Option<(f64, egui::Pos2)>,
    /// A mask he took a copy of: where it lies, and what it was.
    pub copied_mask: Option<(Spot, app_project::Mask)>,
    /// The layers that show what is in them.
    pub open_layers: std::collections::HashSet<u64>,
    /// Where what he drags from the asset browser would lie.
    pub aim: Option<app_engine::Aim>,
    pub shelf: crate::shelf::Pictures,
    /// His own recipes, with the files they lie in.
    pub own: Vec<(PathBuf, app_project::OwnRecipe)>,
    pub thumbs: crate::picture::Thumbs,
    /// Every font on the computer, when they have been looked through.
    pub fonts: Arc<std::sync::OnceLock<app_outline::Fonts>>,
    /// The words of the text he has chosen are to be written in at once.
    pub focus_words: bool,
    /// He has just written: the camera makes room for it.
    pub follow_words: bool,
    /// Something was added: show it when it is there.
    pub show_new: bool,
    /// What he looks for among the fonts.
    pub font_search: String,
    pub toast: Option<Toast>,
    /// How far the quads have come, 0 to 1, when they are being laid.
    pub laying: Option<f32>,
    pub baking: Option<f32>,
    pub busy: Option<&'static str>,
    /// Waits for an answer about changes that are not saved.
    leaving: Option<Leaving>,
    pub is_leaving: bool,
    painted_changes: (u64, u64, Option<Seen>, bool),
    pub lines: [Lines; 2],
    pub line_keys: u64,
    pub updates: app_update::Updates,
    pub collection: app_collection::Collection,
    pub update_button: crate::updates::UpdateButton,
    pub library_root: Option<PathBuf>,
    /// The light he has chosen has not come yet.
    pub missing_light: bool,
    /// Counts finished bakes.
    pub bakes: u64,
    /// Whether the two models lie on each other, and for which it was asked.
    pub near: (usize, bool),
}

/// The lines that stay from picture to picture.
#[derive(Default)]
pub struct Lines {
    pub key: u64,
    pub made_for: Option<(u64, u64, u64)>,
    pub all: Vec<Line>,
}

#[derive(Clone)]
enum Leaving {
    Quit,
    Start,
    Open(PathBuf),
    OpenTwo([PathBuf; 2]),
    Sample(String),
    Pick(Want),
    New,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let render = cc.wgpu_render_state.clone().ok_or_else(crate::no_card)?;
        let engine = Engine::new(Gpu { device: render.device.clone(), queue: render.queue.clone() });
        let (to, news) = std::sync::mpsc::channel();
        let post = Post { to, ctx: cc.egui_ctx.clone() };
        let settings = Settings::read();
        let library_root = library_folder();
        let (updates, collection) = crate::updates::begin(&post, library_root.as_deref());
        let mut app = Self {
            shaper: Shaper::new(post.clone()),
            engine,
            render,
            news,
            post,
            doc: None,
            workspace: Workspace::of(settings.workspace),
            tool: [Tool::Select, Tool::Seam, Tool::Select, Tool::Brush],
            chosen: Chosen::default(),
            show: Show::Quads,
            pen: Default::default(),
            waiting: Vec::new(),
            waiting_part: 0,
            filling: Default::default(),
            picked: app_retopo::hand::Picked { kind: app_retopo::hand::Kind::Point, ..Default::default() },
            topo: None,
            live: None,
            turned_from: None,
            pad: Vec::new(),
            docking: crate::layout::read(),
            toggled: Vec::new(),
            wanted: None,
            canvas: None,
            has_map: false,
            kept_layouts: String::new(),
            layout_name: None,
            bar_wide: [0.0; 2],
            checker: true,
            wire: false,
            channel: None,
            map: Channel::BakedNormal,
            camera: Moving::default(),
            flat: None,
            flat_now: None,
            space_eye: None,
            hold_flat: false,
            hover_flat: false,
            over_flat: false,
            clean: false,
            last_focus: -1.0,
            pictures: Default::default(),
            hold: Hold::None,
            hover: Hover::default(),
            mirror: [false; 3],
            last_painted: None,
            ink: crate::panels::INK,
            is_alone: false,
            mask_drag: None,
            item_drag: None,
            copied_mask: None,
            last_pick: None,
            open_layers: Default::default(),
            aim: None,
            shelf: crate::shelf::Pictures::new(&cc.egui_ctx),
            own: crate::own::read(),
            thumbs: Default::default(),
            fonts: Default::default(),
            focus_words: false,
            follow_words: false,
            show_new: false,
            font_search: String::new(),
            toast: None,
            laying: None,
            baking: None,
            busy: None,
            leaving: None,
            is_leaving: false,
            painted_changes: (0, 0, None, false),
            lines: Default::default(),
            line_keys: 0,
            bakes: 0,
            near: (0, true),
            updates,
            collection,
            update_button: Default::default(),
            library_root,
            missing_light: false,
            settings,
        };
        app.set_light();
        app.scan_library();
        let fonts = app.fonts.clone();
        app.post.away(move |post| {
            let _ = fonts.set(app_outline::Fonts::system());
            post.ctx.request_repaint();
        });
        if app.take_up() {
            return Ok(app);
        }
        let given: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        if let Ok(two) = <[PathBuf; 2]>::try_from(given) {
            app.leave(Leaving::OpenTwo(two));
            return Ok(app);
        }
        if let Some(path) = std::env::args_os().nth(1) {
            let path = PathBuf::from(path);
            let name = path.to_string_lossy().into_owned();
            if app_mesh::SAMPLES.contains(&name.as_str()) { app.open_sample(&name) } else { app.open(path) }
        }
        Ok(app)
    }

    pub fn set_light(&mut self) {
        let around = match self.settings.light.as_str() {
            "studio" => Around::Studio,
            "overcast" => Around::Overcast,
            "sunset" => Around::Sunset,
            "night" => Around::Night,
            path => Around::Library(path.to_owned()),
        };
        self.missing_light =
            matches!(&around, Around::Library(p) if !self.engine.library.around.iter().any(|e| e.path == *p));
        self.engine.set_around(&around);
        self.pictures.iter_mut().for_each(Picture::forget);
    }

    pub fn project(&self) -> Option<Arc<Project>> {
        self.doc.as_ref().map(|d| d.store.get().clone())
    }

    pub fn edit(&mut self, name: &'static str, change: impl FnOnce(&mut Project)) {
        if let Some(d) = &mut self.doc {
            d.store.edit(name, change);
        }
    }

    /// What he did with a value becomes a change, or part of one.
    pub fn apply(&mut self, did: Did, name: &'static str, change: impl FnOnce(&mut Project)) {
        let Some(d) = &mut self.doc else { return };
        match did {
            Did::Nothing => {}
            Did::Drag => d.store.drag(change),
            Did::Done => {
                d.store.drag(change);
                d.store.end_drag(name);
            }
            Did::Cancel => d.store.cancel_drag(),
        }
    }

    pub fn undo(&mut self, back: bool) {
        // Dots that are no face yet, and marks for quads he has not accepted, are not in the project: they go one by one.
        if back && self.pen.dots.pop().is_some() {
            self.hold = Hold::None;
            return;
        }
        if back && !self.waiting.is_empty() {
            self.waiting.clear();
            self.hold = Hold::None;
            return;
        }
        if back && self.filling.step_back() {
            self.hold = Hold::None;
            return;
        }
        let Some(d) = &mut self.doc else { return };
        self.hold = Hold::None;
        self.live = None;
        let faces = |d: &Doc| d.store.get().retopo.hand.as_ref().map(|h| h.0.mesh.faces.clone());
        let old = faces(d);
        let name = if back { d.store.undo() } else { d.store.redo() };
        if let Some(name) = name {
            self.tidy_picked(old.as_deref());
            let words = label(if back { "note.undone" } else { "note.redone" });
            self.say(if back { "undo" } else { "redo" }, format!("{words}: {}", label(name)));
        }
    }

    pub fn say(&mut self, icon: &'static str, words: String) {
        let until = self.post.ctx.input(|i| i.time) + 1.8;
        self.toast = Some(Toast { icon, words, is_error: false, until });
    }

    pub fn say_wrong(&mut self, words: String) {
        let until = self.post.ctx.input(|i| i.time) + 6.0;
        self.toast = Some(Toast { icon: "warn", words, is_error: true, until });
    }

    pub fn go_to(&mut self, workspace: Workspace) {
        self.cancel();
        self.hover = Hover::default();
        self.workspace = workspace;
        let is_empty = |d: &Doc| {
            let project = d.store.get();
            project.retopo.is_by_hand()
                && project.forms.is_empty()
                && d.shaped.as_ref().is_some_and(|s| s.surface.mesh.faces.is_empty())
        };
        if workspace != Workspace::Retopo && self.doc.as_ref().is_some_and(is_empty) {
            self.say("grid", label("note.no_quads").to_owned());
        }
        if self.settings.workspace != workspace as usize {
            self.settings.workspace = workspace as usize;
            self.settings.write();
        }
    }

    // ---- files ----

    fn is_safe(&self) -> bool {
        self.doc.as_ref().is_none_or(|d| d.store.is_saved() || d.store.changes < 3)
    }

    fn leave(&mut self, to: Leaving) {
        if self.is_safe() { self.go(to) } else { self.leaving = Some(to) }
    }

    fn go(&mut self, to: Leaving) {
        match to {
            Leaving::Quit => {
                self.is_leaving = true;
                self.post.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Leaving::Start => self.doc = None,
            Leaving::Open(path) => {
                self.busy = Some("note.opening");
                self.post.away(move |post| work::open(post, path));
            }
            Leaving::OpenTwo(paths) => {
                self.busy = Some("note.opening");
                self.post.away(move |post| work::open_two(post, paths));
            }
            Leaving::Sample(code) => {
                self.busy = Some("note.opening");
                self.post.away(move |post| work::sample(post, &code));
            }
            Leaving::Pick(want) => self.pick(want),
            Leaving::New => {
                self.busy = Some("note.opening");
                self.post.away(work::empty);
            }
        }
    }

    pub fn open(&mut self, path: PathBuf) {
        self.leave(Leaving::Open(path));
    }

    pub fn open_sample(&mut self, code: &str) {
        self.leave(Leaving::Sample(code.to_owned()));
    }

    /// A project with nothing in it yet.
    pub fn new_file(&mut self) {
        self.leave(Leaving::New);
    }

    pub fn ask_open(&mut self, want: Want) {
        self.leave(Leaving::Pick(want));
    }

    pub fn pick(&mut self, want: Want) {
        let name = self.doc.as_ref().map(Doc::name).unwrap_or_default();
        self.post.away(move |post| {
            // For trying the program out where no one can press in a dialog.
            if let Some(folder) = std::env::var_os("FORM_ANSWER").map(PathBuf::from) {
                let path = if want == Want::ExportTo {
                    folder
                } else {
                    folder.join(match want {
                        Want::Drawing => "test.svg",
                        Want::High => "high.obj",
                        Want::Low => "low.obj",
                        Want::Map(MapKind::Normal) => "normal.png",
                        Want::Map(_) => "grey.png",
                        _ => "test.form",
                    })
                };
                post.send(News::Picked(want, path));
                return;
            }
            let dialog = rfd::FileDialog::new();
            let models = ["glb", "gltf", "obj", "stl", "svg"];
            let path = match want {
                Want::Model => {
                    let mut all = dialog.add_filter("GLB, OBJ, STL, SVG", &models).pick_files().unwrap_or_default();
                    if let Ok(two) = <[PathBuf; 2]>::try_from(all.clone()) {
                        post.send(News::PickedTwo(two));
                        return;
                    }
                    all.truncate(1);
                    all.pop()
                }
                Want::High | Want::Low => dialog.add_filter("GLB, OBJ, STL", &models[..4]).pick_file(),
                Want::Map(_) => dialog.add_filter("PNG, JPG", &["png", "jpg", "jpeg"]).pick_file(),
                Want::Drawing => dialog.add_filter("SVG", &["svg"]).pick_file(),
                Want::Project => dialog.add_filter(label("app.name"), &["form"]).pick_file(),
                Want::SaveAs => {
                    dialog.add_filter(label("app.name"), &["form"]).set_file_name(format!("{name}.form")).save_file()
                }
                Want::ExportTo => dialog.pick_folder(),
            };
            post.send(path.map_or(News::NotPicked, |p| News::Picked(want, p)));
        });
    }

    pub fn save(&mut self, as_new: bool) {
        let Some(d) = &self.doc else { return };
        match (&d.path, as_new) {
            (Some(path), false) => self.save_to(path.clone()),
            _ => self.pick(Want::SaveAs),
        }
    }

    fn save_to(&mut self, path: PathBuf) {
        let Some(d) = &self.doc else { return };
        let (project, loaded) = (d.store.get().clone(), d.loaded.clone());
        self.post.away(move |post| {
            post.send(match app_project::save(&path, &project, &loaded.base) {
                Ok(()) => News::Saved { project, path },
                Err(e) => News::Failed(format!("error.{}", e.code())),
            });
        });
    }

    fn hear(&mut self, news: News) {
        match news {
            News::Library(library) => self.take_library(*library),
            News::Opened { project, loaded, path, restored } => {
                self.busy = None;
                if let Some(path) = &path {
                    self.settings.used(path);
                    self.settings.write();
                }
                self.engine.set_model(&loaded.model, &loaded.tree);
                self.camera.now.around = 32.0;
                self.camera.now.up = 22.0;
                self.camera.now.ortho = false;
                self.camera.frame(loaded.model.source.bounds());
                self.camera.now = self.camera.end();
                self.chosen = Chosen { layer: project.layers.last().map(|l| l.id), ..Chosen::default() };
                self.doc = Some(Doc {
                    store: Store::new(*project),
                    loaded,
                    path,
                    shaped: None,
                    asked: None,
                    asked_at: Instant::now(),
                    surface_number: 0,
                    baked: None,
                });
                self.picked.clear();
                self.pen = Default::default();
                self.filling.clear();
                self.filling.quad = None;
                self.flat = None;
                self.pictures.iter_mut().for_each(Picture::forget);
                if let Some(crate::work::Restored(kept)) = restored {
                    if !kept.is_saved
                        && let Some(d) = &mut self.doc
                    {
                        d.store.mark_unsaved();
                    }
                    self.go_on(&kept);
                }
            }
            News::Brought { others, keep, by_part, is_near } => {
                self.busy = None;
                self.edit("done.model", |p| {
                    // What he has made by hand lies over the old one. It is still there to go back to.
                    p.retopo.by_hand &= p.others.low == others.low;
                    (p.others, p.retopo.keep, p.bake.by_part) = (others, keep, by_part);
                });
                if !is_near {
                    self.say_wrong(label("note.apart").to_owned());
                }
            }
            News::Map(given) => {
                self.busy = None;
                let wide = given.picture.pixels.get().and_then(Option::as_ref).map_or(0, |p| p.size[0].max(p.size[1]));
                self.edit("done.map", |p| {
                    // As fine as what he brings, unless it has been made to fit another one already.
                    if p.bake.given.is_empty() && wide > 0 {
                        p.bake.size = wide.next_power_of_two().clamp(512, 4096);
                    }
                    p.bake.given.retain(|g| g.kind != given.kind);
                    p.bake.given.push(given);
                });
            }
            News::PickedTwo(paths) => self.go(Leaving::OpenTwo(paths)),
            News::Drawing(form) => {
                self.busy = None;
                self.add_form(*form);
            }
            News::Saved { project, path } => {
                if let Some(d) = &mut self.doc {
                    d.store.mark_saved(&project);
                    d.path = Some(path.clone());
                }
                self.settings.used(&path);
                self.settings.write();
                self.say("save", label("note.saved").to_owned());
                if let Some(to) = self.leaving.take() {
                    self.go(to);
                }
            }
            News::Shaped(shaped) => {
                let Some(d) = &mut self.doc else { return };
                if !Arc::ptr_eq(&shaped.loaded.base.source, &d.loaded.base.source) {
                    return;
                }
                // The flat map of a mesh he has changed since.
                if !shaped.quick && d.store.get().retopo.is_by_hand() && !is_same_shape(&shaped.project, d.store.get())
                {
                    return;
                }
                // Text or shapes have changed: what the quads lie on is another.
                if !Arc::ptr_eq(&shaped.loaded, &d.loaded) {
                    let was_empty = d.loaded.model.source.points.is_empty();
                    d.loaded = shaped.loaded.clone();
                    self.engine.set_model(&d.loaded.model, &d.loaded.tree);
                    // What he writes stays in sight.
                    let is_written = self.follow_words && d.loaded.pieces.is_empty();
                    if self.show_new || was_empty || is_written {
                        self.camera.frame(d.loaded.model.source.bounds());
                    }
                }
                // He may have written more since this was asked for.
                if shaped.project.forms == d.store.get().forms {
                    (self.show_new, self.follow_words) = (false, false);
                }
                self.engine.set_surface(&shaped.surface);
                let old = d.shaped.replace(shaped);
                d.surface_number += 1;
                d.baked = None;
                self.baking = None;
                self.laying = None;
                self.hover = Hover::default();
                if !self.doc.as_ref().is_some_and(|d| d.store.get().retopo.is_by_hand()) {
                    self.tidy_picked(old.as_ref().map(|s| &*s.surface.mesh.faces));
                }
            }
            News::Filled(offer) => self.take_offer(offer),
            News::Laid(done, of) => self.laying = Some(done as f32 / of.max(1) as f32),
            News::Exported(folder) => {
                self.busy = None;
                self.say("check", format!("{}: {}", label("export.done"), folder.display()));
            }
            News::Failed(code) => {
                self.busy = None;
                self.leaving = None;
                self.say_wrong(label(&code).to_owned());
            }
            News::NotPicked => self.leaving = None,
            News::Picked(want, path) => match want {
                Want::Model | Want::Project => self.go(Leaving::Open(path)),
                Want::SaveAs => {
                    let path = if work::is_project(&path) { path } else { path.with_extension("form") };
                    self.save_to(path);
                }
                Want::ExportTo => self.export(path),
                Want::Drawing => self.bring_drawing(path),
                Want::High | Want::Low => {
                    let Some(d) = &self.doc else { return };
                    let (loaded, project) = (d.loaded.clone(), d.store.get().clone());
                    self.busy = Some("note.opening");
                    self.post.away(move |post| work::bring(post, &path, want == Want::High, &loaded, &project));
                }
                Want::Map(kind) => {
                    self.busy = Some("note.opening");
                    self.post.away(move |post| work::bring_map(post, &path, kind));
                }
            },
        }
    }

    // ---- what is up to date ----

    /// Whether the quads and the flat map are those the project asks for.
    pub fn is_shaped(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| {
            let now = d.store.get();
            d.shaped.as_ref().is_some_and(|s| !s.quick && is_same_shape(&s.project, now))
        })
    }

    /// What to bake with: his settings, but a model that is baked onto itself is hit right where it is.
    pub fn bake_settings(doc: &Doc) -> app_project::Bake {
        let project = doc.store.get();
        let mut bake = project.bake.clone();
        if project.retopo.is_from_file() && project.forms.is_empty() && !doc.loaded.has_two() {
            bake.cage = bake.cage.min(0.001);
        }
        bake
    }

    pub fn is_baked(&self) -> bool {
        self.is_shaped()
            && self.engine.has_maps()
            && self.baking.is_none()
            && self.doc.as_ref().is_some_and(|d| d.baked.as_ref() == Some(&(Self::bake_settings(d), true)))
    }

    /// Which maps what he sees needs: none, only the shape, or shade and edges too. The rest waits until it is needed.
    fn wants_maps(&self, project: &Project) -> Option<bool> {
        match self.workspace {
            Workspace::Bake => Some(true),
            Workspace::Paint => {
                let sees_light = matches!(self.channel, Some(Channel::Shade | Channel::Edges | Channel::Thickness));
                // Shade and edges from files are there at once.
                let has_both = [MapKind::Shade, MapKind::Edges].iter().all(|k| project.bake.given(*k).is_some());
                Some(sees_light || project.reads_light() && !has_both)
            }
            _ => None,
        }
    }

    fn keep_up(&mut self) {
        let is_moving_island = matches!(self.hold, Hold::Island(_));
        let Some(d) = &mut self.doc else { return };
        let now = d.store.get().clone();
        let is_dragging = d.store.is_dragging();
        // While he works on the mesh by hand its flat map waits until he rests, or goes where it is needed.
        let rests = if now.retopo.hand.as_ref().is_some_and(|h| h.0.mesh.faces.len() > HEAVY && h.0.uvs.is_empty()) {
            RESTS_LONG
        } else {
            RESTS
        };
        let is_busy = now.retopo.is_by_hand() && !self.has_map && d.asked_at.elapsed() < rests;
        let quick = self.workspace == Workspace::Retopo && (is_dragging || is_busy);
        if quick && !is_dragging {
            self.post.ctx.request_repaint_after(rests.saturating_sub(d.asked_at.elapsed()) + Duration::from_millis(5));
        }
        let is_asked = d.asked.as_ref().is_some_and(|(p, q)| *q == quick && is_same_shape(p, &now))
            // What is there already needs no quick look.
            || quick && d.asked.as_ref().is_some_and(|(p, _)| is_same_shape(p, &now));
        if !is_asked && !is_moving_island {
            // A change begins a new rest.
            let is_new = d.asked.as_ref().is_none_or(|(p, _)| !is_same_shape(p, &now));
            let quick =
                quick || is_new && now.retopo.is_by_hand() && self.workspace == Workspace::Retopo && !self.has_map;
            if is_new {
                d.asked_at = Instant::now();
                self.post.ctx.request_repaint_after(rests);
            }
            d.asked = Some((now.clone(), quick));
            self.shaper.ask(d.loaded.clone(), now.clone(), quick);
        }
        let wants = self.wants_maps(&now);
        let is_shaped = self.is_shaped();
        let Some(d) = &mut self.doc else { return };
        let bake = Self::bake_settings(d);
        // More than he needs is as good.
        let has = |full: bool| d.baked.as_ref().is_some_and(|(b, is_full)| *b == bake && *is_full >= full);
        if let Some(full) = wants.filter(|full| is_shaped && !d.store.is_dragging() && !has(*full)) {
            self.engine.start_baking(&bake, full);
            d.baked = Some((bake, full));
            self.baking = Some(0.0);
        }
        if self.baking.is_some() {
            match self.engine.bake_more(Duration::from_millis(12)) {
                Some(done) if done < 1.0 => self.baking = Some(done),
                _ => {
                    self.baking = None;
                    self.bakes += 1;
                }
            }
            self.post.ctx.request_repaint();
        }
        self.bring_layers();
        self.keep_filling();
    }

    pub fn is_asking(&self) -> bool {
        self.leaving.is_some()
    }

    /// Something the layers are made of has changed.
    pub fn layers_again(&mut self) {
        self.painted_changes = Default::default();
    }

    pub fn bake_again(&mut self) {
        if let Some(d) = &mut self.doc {
            d.baked = None;
        }
    }

    pub fn go_start(&mut self) {
        self.leave(Leaving::Start);
    }

    fn bring_layers(&mut self) {
        let Some(d) = &self.doc else { return };
        if !self.engine.has_maps() || !matches!(self.workspace, Workspace::Paint | Workspace::Bake) {
            return;
        }
        let solo = self.seen_mask();
        let live = match &self.hold {
            Hold::Paint { spot, stroke } => Some((*spot, stroke)),
            _ => None,
        };
        let state = (d.store.changes, self.engine.made(), solo, live.is_some());
        if live.is_none() && state == self.painted_changes {
            return;
        }
        let project = d.store.get().clone();
        let is_more = self.engine.update(&project, live, solo);
        self.painted_changes = (state.0, self.engine.made(), state.2, state.3);
        if is_more {
            self.painted_changes.0 = 0;
            self.post.ctx.request_repaint();
        }
    }

    // ---- the window ----

    fn note(&mut self, ui: &Ui, view: Rect) {
        let now = ui.input(|i| i.time);
        let at = pos2(view.center().x, view.max.y - 16.0);
        if let Some(toast) = &self.toast {
            if now < toast.until {
                let ink = if toast.is_error { tokens::DANGER } else { tokens::TEXT };
                plate(ui, at, Align2::CENTER_BOTTOM, Some(toast.icon), &toast.words, ink);
                ui.request_repaint_after(Duration::from_secs_f64((toast.until - now).max(0.02)));
                return;
            }
            self.toast = None;
        }
        let words = self.busy.map(|b| (label(b).to_owned(), None));
        let laying = self.laying.map(|p| (label("note.working").to_owned(), Some(p)));
        let filling = self.filling.is_waiting().then(|| (label("note.working").to_owned(), None));
        let is_full = self.doc.as_ref().and_then(|d| d.baked.as_ref()).is_some_and(|b| b.1);
        let baking =
            self.baking.map(|p| (label(if is_full { "bake.working" } else { "note.preparing" }).to_owned(), Some(p)));
        if let Some((words, part)) = words.or(laying).or(filling).or(baking) {
            let words = part.map_or(words.clone(), |p| format!("{words} {:.0} %", p * 100.0));
            let rect = plate(ui, at, Align2::CENTER_BOTTOM, None, &words, tokens::TEXT_MUTED);
            let painter =
                ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("plate")));
            let line =
                Rect::from_min_max(pos2(rect.min.x + 6.0, rect.max.y - 4.0), pos2(rect.max.x - 6.0, rect.max.y - 2.0));
            painter.rect_filled(line, 1.0, tokens::LINE);
            if let Some(p) = part {
                let done = Rect::from_min_size(line.min, vec2(line.width() * p, line.height()));
                painter.rect_filled(done, 1.0, tokens::ACCENT);
            }
            ui.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn ask_about_changes(&mut self, ui: &Ui) {
        if self.leaving.is_none() {
            return;
        }
        let frame = egui::Frame::new()
            .fill(tokens::FLOATING)
            .corner_radius(tokens::RADIUS_FLOATING)
            .stroke(egui::Stroke::new(1.0, tokens::EDGE))
            .inner_margin(16.0);
        let mut answer = None;
        let shown = egui::Modal::new(egui::Id::unique("leaving")).frame(frame).backdrop_color(tokens::SCRIM).show(
            ui.ctx(),
            |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(330.0, 34.0), egui::Sense::hover());
                text(
                    ui.painter(),
                    rect.left_top(),
                    Align2::LEFT_TOP,
                    label("note.unsaved"),
                    Type::Large,
                    tokens::TEXT,
                    330.0,
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
                    for code in ["action.save", "action.discard", "action.cancel"] {
                        if button(ui, None, label(code), true).clicked() {
                            answer = Some(code);
                        }
                    }
                });
            },
        );
        if shown.should_close() {
            answer = Some("action.cancel");
        }
        match answer {
            Some("action.save") => self.save(false),
            Some("action.discard") => {
                if let Some(to) = self.leaving.take() {
                    self.go(to);
                }
            }
            Some(_) => self.leaving = None,
            None => {}
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        let is_wanted = self.workspace == Workspace::Retopo && self.doc.is_some();
        self.pad.extend(crate::pad::take(input, is_wanted));
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        while let Ok(news) = self.news.try_recv() {
            self.hear(news);
        }
        if ui.input(|i| i.viewport().close_requested()) && !self.is_leaving && !self.is_safe() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.leaving = Some(Leaving::Quit);
        }
        let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        let is_model = |p: &PathBuf| !work::is_drawing(p) && !work::is_project(p);
        if let Ok(two) = <[PathBuf; 2]>::try_from(dropped.clone())
            && two.iter().all(is_model)
        {
            self.leave(Leaving::OpenTwo(two));
        } else if let Some(path) = dropped.into_iter().next() {
            if work::is_drawing(&path) && self.doc.is_some() { self.bring_drawing(path) } else { self.open(path) }
        }
        self.keys(ui);
        self.look_after_updates(ui);
        self.keep_up();
        if self.camera.step(ui.input(|i| i.stable_dt).min(0.05)) {
            ui.request_repaint();
        }
        let whole = ui.max_rect();
        ui.painter().rect_filled(whole, 0.0, tokens::BG);
        let gap = tokens::AREA_GAP;
        let top = Rect::from_min_size(whole.min, vec2(whole.width(), tokens::TOP_BAR));
        let rest = Rect::from_min_max(pos2(whole.min.x + gap, top.max.y), whole.max - vec2(gap, gap));
        self.top_bar(ui, top);
        if self.doc.is_none() {
            self.start(ui, rest);
            self.note(ui, rest);
            self.ask_about_changes(ui);
            return;
        }
        self.panels(ui, rest);
        self.note(ui, self.canvas.unwrap_or(rest));
        self.ask_about_changes(ui);
    }

    fn on_exit(&mut self) {
        self.updates.close();
        self.settings.write();
        self.keep_layouts();
    }
}

/// Whether both give the same quads and the same flat map.
fn is_same_shape(a: &Project, b: &Project) -> bool {
    let is_by_hand = a.retopo.is_by_hand();
    let is_same_mesh = if is_by_hand != b.retopo.is_by_hand() || a.retopo.keep != b.retopo.keep {
        false
    } else if a.retopo.keep || is_by_hand {
        // What automatic quads would be like does not count while there are none.
        let is_same_hand = !is_by_hand || a.retopo.hand == b.retopo.hand;
        let has_steps = a.retopo.now().next().is_some();
        is_same_hand && a.retopo.now().eq(b.retopo.now()) && (!has_steps || a.retopo.mirror == b.retopo.mirror)
    } else {
        a.retopo == b.retopo
    };
    is_same_mesh && a.forms == b.forms && a.uv == b.uv && a.others == b.others
}

/// A part of the window that draws nothing outside itself.
pub fn inside(ui: &mut Ui, rect: Rect, name: &str) -> Ui {
    let rect = rect.shrink(1.0);
    let mut own = ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(rect));
    own.set_clip_rect(rect);
    own
}

/// Where the app keeps the collection, or a folder of his own.
fn library_folder() -> Option<PathBuf> {
    std::env::var_os("FORM_LIBRARY").map(PathBuf::from).or_else(crate::home::library)
}
