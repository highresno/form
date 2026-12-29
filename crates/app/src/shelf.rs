//! What is ready to use: whole looks, materials, wear, filters, and the library.

use crate::app::App;
use app_engine::Aim;
use app_labels::{label, of};
use app_project::{Decal, Layer, Preset, shelf};
use app_ui_kit::tokens::{self, Type};
use app_ui_kit::{icon, menu_on_right, menu_row, menu_under, name_field, segmented, text};
use egui::{
    Align2, Color32, ColorImage, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2, pos2, vec2,
};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};

/// The pictures lie in one sheet, in the order of the list. Made by `cargo run --example thumbs`.
const SHEET: &[u8] = include_bytes!("../assets/shelf.jpg");
const NAMES: &str = include_str!("../assets/shelf.txt");
const CELL: u32 = 176;
const SAMPLES: [&[u8]; 2] = [include_bytes!("../assets/fuel_can.jpg"), include_bytes!("../assets/field_case.jpg")];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Looks,
    Materials,
    Wear,
    Filters,
    Pictures,
    Decals,
    /// Those he has made himself.
    Own,
}

type Made = (String, Option<ColorImage>);

/// The pictures on the cards.
pub struct Pictures {
    sheet: Option<TextureHandle>,
    pub samples: [Option<TextureHandle>; 2],
    own: HashMap<String, Option<TextureHandle>>,
    from: Receiver<Made>,
    to: Sender<Made>,
    pub tab: Tab,
    /// He no longer wants to put down what he drags.
    let_go: bool,
    pub is_carrying: bool,
    /// The recipe that is given a name.
    pub renaming: Option<(usize, String)>,
    all: app_project::Shelf,
}

/// The small picture of a material, or the whole one when there is none.
fn small_picture(dir: &std::path::Path) -> std::path::PathBuf {
    let small = dir.join("thumb.jpg");
    if small.exists() {
        return small;
    }
    let whole = dir.join("color.jpg");
    if whole.exists() { whole } else { dir.join("color.png") }
}

/// Square, with what is not square in the middle of it.
fn fitted(p: &image::DynamicImage) -> image::RgbImage {
    if p.width() == p.height() && !p.color().has_alpha() {
        return p.thumbnail_exact(CELL, CELL).to_rgb8();
    }
    let small = p.thumbnail(CELL, CELL).to_rgba8();
    let [r, g, b, _] = tokens::SURFACE_SUNK.to_array();
    let mut out = image::RgbaImage::from_pixel(CELL, CELL, image::Rgba([r, g, b, 255]));
    let at = [small.width(), small.height()].map(|n| i64::from((CELL - n.min(CELL)) / 2));
    image::imageops::overlay(&mut out, &small, at[0], at[1]);
    image::DynamicImage::ImageRgba8(out).to_rgb8()
}

fn read(bytes: &[u8]) -> Option<ColorImage> {
    let p = image::load_from_memory(bytes).ok()?.to_rgb8();
    Some(ColorImage::from_rgb([p.width() as usize, p.height() as usize], &p))
}

impl Pictures {
    pub fn new(ctx: &egui::Context) -> Self {
        let mut options = egui::TextureOptions::LINEAR;
        options.mipmap_mode = Some(egui::TextureFilter::Linear);
        let load = |name: &str, bytes| read(bytes).map(|p| ctx.load_texture(name, p, options));
        let (to, from) = std::sync::mpsc::channel();
        Self {
            sheet: load("shelf", SHEET),
            samples: [load("can", SAMPLES[0]), load("case", SAMPLES[1])],
            own: HashMap::new(),
            from,
            to,
            tab: Tab::default(),
            let_go: false,
            is_carrying: false,
            renaming: None,
            all: shelf(),
        }
    }

    /// A picture from the library, made small on a thread of its own. None until it is there.
    fn from_file(
        &mut self,
        ctx: &egui::Context,
        file: Option<std::path::PathBuf>,
        name: &str,
    ) -> Option<TextureHandle> {
        while let Ok((name, picture)) = self.from.try_recv() {
            let t = picture.map(|p| ctx.load_texture(&name, p, egui::TextureOptions::LINEAR));
            self.own.insert(name, t);
        }
        if let Some(t) = self.own.get(name) {
            return t.clone();
        }
        self.own.insert(name.to_owned(), None);
        let (to, name, ctx) = (self.to.clone(), name.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            let small = file.and_then(|f| image::open(f).ok()).map(|p| fitted(&p));
            let small = small.map(|p| ColorImage::from_rgb([CELL as usize; 2], &p));
            if to.send((name, small)).is_ok() {
                ctx.request_repaint();
            }
        });
        None
    }

    /// More may have come: what could not be read is tried again.
    pub fn look_again(&mut self) {
        self.own.retain(|_, t| t.is_some());
    }

    fn on_sheet(&self, code: &str) -> Option<(egui::TextureId, Rect)> {
        let i = NAMES.lines().position(|l| l == code)?;
        let t = self.sheet.as_ref()?;
        let [w, h] = t.resolution();
        let cell = vec2(CELL as f32 / w as f32, CELL as f32 / h as f32);
        let across = w / CELL as usize;
        let at = pos2((i % across) as f32 * cell.x, (i / across) as f32 * cell.y);
        Some((t.id(), Rect::from_min_size(at, cell)))
    }
}

/// What is on a card.
struct Card {
    name: String,
    picture: Option<(egui::TextureId, Rect)>,
    does: Does,
}

#[derive(Clone)]
enum Does {
    /// Every layer, in place of those that are there.
    Look(Vec<Layer>),
    Layers(Vec<Layer>),
    Filters(Vec<app_project::Filter>),
    Decal(Decal),
    Own(usize),
    /// Keeps what the chosen layer has.
    Keep,
}

fn adjusting(filters: Vec<app_project::Filter>) -> Vec<Layer> {
    filters.into_iter().map(|f| Layer { filters: vec![f.clone()], ..Layer::adjust(f.kind) }).collect()
}

impl App {
    /// `head`: beside the name of the panel.
    pub fn shelf(&mut self, head: &mut Ui, ui: &mut Ui) {
        let row = head.max_rect();
        let bar = Rect::from_min_size(
            pos2(row.min.x + 4.0, row.center().y - tokens::CONTROL_SMALL / 2.0),
            vec2(row.width() - 12.0, tokens::CONTROL_SMALL),
        );
        let mut all = vec![
            (Tab::Looks, label("shelf.looks")),
            (Tab::Materials, label("shelf.materials")),
            (Tab::Wear, label("shelf.wear")),
            (Tab::Filters, label("shelf.filters")),
        ];
        if !self.engine.library.materials.is_empty() {
            all.push((Tab::Pictures, label("shelf.pictures")));
        }
        if !self.engine.library.decals.is_empty() {
            all.push((Tab::Decals, label("shelf.decals")));
        }
        all.push((Tab::Own, label("shelf.own")));
        let mut own = head.new_child(egui::UiBuilder::new().max_rect(bar));
        own.style_mut().always_scroll_the_only_direction = true;
        let hidden = egui::scroll_area::ScrollBarVisibility::AlwaysHidden;
        ScrollArea::horizontal().id_salt("tabs").scroll_bar_visibility(hidden).show(&mut own, |ui| {
            if let Some(tab) = segmented(ui, &all, self.shelf.tab) {
                self.shelf.tab = tab;
            }
        });
        if bar.width() > 640.0 {
            self.coming(head, bar);
        }
        let rest = ui.max_rect().with_min_y(ui.max_rect().min.y + tokens::SPACE_2);
        let mut own = ui.new_child(egui::UiBuilder::new().max_rect(rest));
        let (mut chosen, mut put, mut drop, mut laid, mut aim) = (None, None, None, None, None);
        if !ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
            self.shelf.let_go = false;
        }
        self.shelf.is_carrying = false;
        let cards = self.cards(ui.ctx());
        ScrollArea::vertical().id_salt(("shelf", self.shelf.tab as u8)).auto_shrink([false, false]).show(
            &mut own,
            |ui| {
                let [w, h] = tokens::CARD;
                let across = (((rest.width() - 12.0) / (w + 6.0)) as usize).max(1);
                for row in cards.chunks(across) {
                    let (place, _) = ui.allocate_exact_size(vec2(rest.width(), h + 6.0), Sense::hover());
                    if !ui.is_rect_visible(place) {
                        continue;
                    }
                    for (i, card) in row.iter().enumerate() {
                        let rect = Rect::from_min_size(place.min + vec2(8.0 + i as f32 * (w + 6.0), 0.0), vec2(w, h));
                        let r = draw(ui, rect, card);
                        let at = ui.input(|i| i.pointer.latest_pos()).filter(|at| !rest.contains(*at));
                        if (r.dragged() || r.drag_stopped())
                            && ui.input(|i| i.key_pressed(egui::Key::Escape) || i.pointer.secondary_pressed())
                        {
                            self.shelf.let_go = true;
                        }
                        let is_carried = !self.shelf.let_go;
                        self.shelf.is_carrying |= r.dragged();
                        if r.dragged()
                            && is_carried
                            && let Some(at) = at
                        {
                            if !matches!(card.does, Does::Decal(_)) {
                                aim = self.aim_at(at, ui.input(|i| i.modifiers.shift));
                            }
                            self.aim = aim;
                            self.carry_card(ui, card.picture, at);
                        }
                        let dropped = at.filter(|_| r.drag_stopped() && is_carried);
                        if let Does::Decal(decal) = &card.does {
                            let is_over = |at: &egui::Pos2| self.space_eye.is_some_and(|e| e.rect.contains(*at));
                            if let Some(at) = dropped.filter(is_over) {
                                put = Some((card.name.clone(), decal.clone(), Some(at)));
                            } else if r.clicked() {
                                put = Some((card.name.clone(), decal.clone(), None));
                            }
                            continue;
                        }
                        if let Some(at) = dropped
                            && let Some(on) = self.aim_at(at, ui.input(|i| i.modifiers.shift))
                        {
                            laid = Some((card.name.clone(), card.does.clone(), on));
                        }
                        if let Does::Own(k) = card.does {
                            menu_on_right(&r, |ui| {
                                if menu_row(ui, None, label("action.rename"), "", false, true) {
                                    self.shelf.renaming = Some((k, card.name.clone()));
                                }
                                if menu_row(ui, Some("bin"), label("action.delete"), "", false, true) {
                                    drop = Some(k);
                                }
                            });
                            self.name_card(ui, rect, k);
                        }
                        if r.clicked() {
                            chosen = Some(card.does.clone());
                        }
                    }
                }
            },
        );
        self.aim = aim;
        match laid {
            // A whole look on the whole model takes the place of what was there, as when he presses it.
            Some((_, look @ Does::Look(_), Aim::Whole)) => chosen = Some(look),
            Some((name, Does::Look(layers) | Does::Layers(layers), on)) => self.put_layers(&name, layers, on),
            Some((name, Does::Filters(filters), on)) => self.put_layers(&name, adjusting(filters), on),
            _ => {}
        }
        if let Some((name, decal, at)) = put {
            self.put_decal(&name, decal, at);
        }
        match chosen {
            Some(Does::Look(layers)) => {
                self.chosen.layer = None;
                let mut id = None;
                self.edit("done.preset", |p| {
                    p.layers.clear();
                    id = p.add_layers(layers, None);
                });
                self.choose_layer(id);
            }
            Some(Does::Layers(layers)) => self.add_layers("done.preset", layers),
            Some(Does::Filters(filters)) => {
                if !self.add_filters(filters.clone()) {
                    self.add_layers("done.filter", adjusting(filters));
                }
            }
            Some(Does::Own(k)) => self.use_recipe(k),
            Some(Does::Keep) => self.keep_recipe(),
            Some(Does::Decal(_)) | None => {}
        }
        if let Some(k) = drop {
            self.drop_recipe(k);
        }
    }

    /// The field for the name, in place of the name.
    fn name_card(&mut self, ui: &mut Ui, card: Rect, index: usize) {
        let Some((k, words)) = &mut self.shelf.renaming else { return };
        if *k != index {
            return;
        }
        let field = Rect::from_min_max(pos2(card.min.x, card.min.y + card.width() + 1.0), card.max + vec2(0.0, 2.0));
        if name_field(ui, field, words) {
            let words = words.trim().to_owned();
            self.shelf.renaming = None;
            if !words.is_empty() && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.name_recipe(index, &words);
            }
        }
    }

    /// At the right of the tabs: how much of the collection has come.
    fn coming(&self, ui: &Ui, bar: Rect) {
        let look = self.collection.look();
        let words = match (look.coming, look.fault) {
            (Some(coming), _) => {
                format!("{}   {}", label("collection.coming"), crate::updates::megabytes(coming))
            }
            (None, Some(fault)) if self.engine.library.materials.is_empty() => {
                let code = if fault == app_collection::Fault::Disk { "collection.disk" } else { "updates.offline" };
                label(code).to_owned()
            }
            _ => return,
        };
        text(ui.painter(), bar.right_center(), Align2::RIGHT_CENTER, &words, Type::Small, tokens::TEXT_MUTED, 260.0);
        if let Some((done, all)) = look.coming {
            let line = Rect::from_min_max(pos2(bar.max.x - 160.0, bar.max.y), pos2(bar.max.x, bar.max.y + 2.0));
            ui.painter().rect_filled(line, 1.0, tokens::LINE);
            let wide = line.width() * (done as f32 / all.max(1) as f32);
            ui.painter().rect_filled(Rect::from_min_size(line.min, vec2(wide, 2.0)), 1.0, tokens::ACCENT);
        }
    }

    pub fn decal_picture(&mut self, ctx: &egui::Context, path: &str) -> Option<TextureHandle> {
        let file = self.engine.library.file(path).map(|p| small_picture(&p));
        self.shelf.from_file(ctx, file, path)
    }

    /// The brush: round, or one of the pictures from the library.
    pub fn brush_menu(&mut self, ui: &mut Ui) {
        const TIP: f32 = 48.0;
        if self.engine.library.brushes.is_empty() {
            return;
        }
        let now = self.settings.tip.as_ref().map(|t| t.picture.clone());
        let (rect, r) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
        self.tip_picture(ui, rect, now.as_deref(), r.hovered());
        let r = r.on_hover_text(label("paint.brush"));
        menu_under(&r, false, |ui| {
            let all: Vec<_> = self.engine.library.brushes.clone();
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            ui.set_width((TIP + 4.0) * 8.0);
            ui.horizontal_wrapped(|ui| {
                let (rect, r) = ui.allocate_exact_size(Vec2::splat(TIP), Sense::click());
                self.tip_picture(ui, rect, None, now.is_none() || r.hovered());
                if r.on_hover_text(label("paint.round")).clicked() {
                    self.settings.tip = None;
                }
                for (e, tip, flow) in all {
                    let (rect, r) = ui.allocate_exact_size(Vec2::splat(TIP), Sense::click());
                    let is_now = now.as_deref() == Some(e.path.as_str());
                    self.tip_picture(ui, rect, Some(&e.path), is_now || r.hovered());
                    if r.on_hover_text(&e.name).clicked() {
                        self.settings.tip = Some(tip);
                        self.settings.brush[2] = flow;
                    }
                }
            });
        });
    }

    fn tip_picture(&mut self, ui: &Ui, rect: Rect, path: Option<&str>, is_lit: bool) {
        let inner = rect.shrink(rect.width() * 0.08);
        ui.painter().rect_filled(rect, tokens::RADIUS, tokens::SURFACE_SUNK);
        match path {
            None => {
                ui.painter().circle_filled(rect.center(), inner.width() * 0.38, tokens::TEXT);
            }
            Some(path) => {
                let file = self.engine.library.file(path);
                if let Some(t) = self.shelf.from_file(ui.ctx(), file, path) {
                    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    ui.painter().image(t.id(), inner, whole, Color32::WHITE);
                }
            }
        }
        let edge = if is_lit { tokens::ACCENT } else { tokens::LINE };
        ui.painter().rect_stroke(rect, tokens::RADIUS, Stroke::new(1.0, edge), StrokeKind::Inside);
    }

    fn cards(&mut self, ctx: &egui::Context) -> Vec<Card> {
        let tab = self.shelf.tab;
        let own: &[Preset] = match tab {
            Tab::Looks => &self.shelf.all.looks,
            Tab::Materials => &self.shelf.all.materials,
            Tab::Wear => &self.shelf.all.wear,
            Tab::Filters => &self.shelf.all.filters,
            Tab::Pictures | Tab::Decals | Tab::Own => &[],
        };
        let does = |layers: &[Layer]| match tab {
            Tab::Looks => Does::Look(layers.to_vec()),
            Tab::Filters => Does::Filters(layers.iter().flat_map(|l| l.filters.clone()).collect()),
            _ => Does::Layers(layers.to_vec()),
        };
        let mut out: Vec<Card> = own
            .iter()
            .map(|p| Card { name: of("preset", &p.code), picture: self.shelf.on_sheet(&p.code), does: does(&p.layers) })
            .collect();
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        if tab == Tab::Pictures {
            for e in self.engine.library.materials.clone() {
                let file = self.engine.library.file(&e.path).map(|p| small_picture(&p));
                let picture = self.shelf.from_file(ctx, file, &e.path).map(|t| (t.id(), whole));
                let layer = Layer {
                    name: e.name.clone(),
                    is_named: true,
                    color: [1.0; 3],
                    picture: Some(e.path.clone()),
                    channels: [true; 4],
                    ..Layer::default()
                };
                out.push(Card { name: e.name, picture, does: Does::Layers(vec![layer]) });
            }
            return out;
        }
        if tab == Tab::Own {
            for (k, (file, own)) in self.own.clone().into_iter().enumerate() {
                let file = file.with_extension("png");
                let name = file.to_string_lossy().into_owned();
                let picture = self.shelf.from_file(ctx, Some(file), &name).map(|t| (t.id(), whole));
                out.push(Card { name: own.name, picture, does: Does::Own(k) });
            }
            if self.can_keep() || out.is_empty() {
                out.push(Card { name: label("own.keep").to_owned(), picture: None, does: Does::Keep });
            }
            return out;
        }
        if tab == Tab::Decals {
            for (e, decal) in self.engine.library.decals.clone() {
                let picture = self.decal_picture(ctx, &e.path).map(|t| (t.id(), whole));
                out.push(Card { name: e.name, picture, does: Does::Decal(decal) });
            }
            return out;
        }
        let folder = match tab {
            Tab::Looks => "smart",
            Tab::Materials => "materials",
            Tab::Wear => "masks",
            _ => "filters",
        };
        for (_, e, preset) in self.engine.library.recipes.clone().iter().filter(|(kind, ..)| kind == folder) {
            let file = self.engine.library.file(&e.path).map(|p| p.with_extension("jpg"));
            let picture = self.shelf.from_file(ctx, file, &e.path).map(|t| (t.id(), whole));
            out.push(Card { name: e.name.clone(), picture, does: does(&preset.layers) });
        }
        out
    }
}

fn draw(ui: &Ui, rect: Rect, card: &Card) -> egui::Response {
    let sense = if matches!(card.does, Does::Own(_) | Does::Keep) { Sense::click() } else { Sense::click_and_drag() };
    let r = ui.interact(rect, ui.scope_id().with((&card.name, rect.min.x as i32)), sense);
    let picture = Rect::from_min_size(rect.min, vec2(rect.width(), rect.width()));
    ui.painter().rect_filled(picture, tokens::RADIUS, tokens::SURFACE_SUNK);
    if let Some((id, uv)) = card.picture {
        let shape = egui::epaint::RectShape::filled(picture, tokens::RADIUS, Color32::WHITE).with_texture(id, uv);
        ui.painter().add(shape);
    }
    if matches!(card.does, Does::Keep) {
        icon(ui.painter(), "plus", picture.center(), tokens::CONTROL_SMALL, tokens::TEXT_MUTED);
        r.clone().on_hover_text(label("own.about"));
    }
    let edge = if r.hovered() { tokens::ACCENT } else { tokens::LINE };
    ui.painter().rect_stroke(picture, tokens::RADIUS, Stroke::new(1.0, edge), StrokeKind::Inside);
    let ink = if r.hovered() { tokens::TEXT } else { tokens::TEXT_MUTED };
    let at = pos2(rect.center().x, picture.max.y + 11.0);
    text(ui.painter(), at, Align2::CENTER_CENTER, &card.name, Type::Small, ink, rect.width());
    r
}
