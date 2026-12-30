//! Text and shapes: the list, what can be added, and the values of the one that is chosen.

use super::retopo::ends;
use super::scroll;
use crate::app::{App, Workspace};
use crate::work::Want;
use app_labels::{label, of};
use app_outline::{Align, Drawn, Fonts, Text};
use app_project::{Form, Outline, Project, What};
use app_ui_kit::tokens;
use app_ui_kit::{
    Did, Pick, Row, Spec, dropdown, heading, icon_button_at, line, list_row, menu_row, menu_under, note_line,
    search_field, separator, words, words_field,
};
use egui::{Ui, vec2};
use std::path::PathBuf;

/// The same room above what is there already, in parts of the new one.
const GAP: f32 = 0.25;

fn name_of(form: &Form) -> String {
    match &form.what {
        What::Text(t) => t.words.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_owned(),
        What::Drawn(d) => of("drawn", d.code()),
        What::Drawing { name } => name.clone(),
    }
}

fn icon_of(what: &What) -> &'static str {
    match what {
        What::Text(_) => "text",
        What::Drawn(d) => d.code(),
        What::Drawing { .. } => "image",
    }
}

/// Draws the outline anew. None: the font is not on this computer, and the outline stays as it was.
fn outline_of(what: &What, fonts: Option<&Fonts>) -> Option<Outline> {
    match what {
        What::Text(t) => Some(Outline::new(fonts?.set(t)?, false)),
        What::Drawn(d) => Some(Outline::new(app_outline::drawn(&of("drawn", d.code()), d), true)),
        What::Drawing { .. } => None,
    }
}

impl App {
    /// What can be added, as rows in a menu.
    pub fn form_rows(&mut self, ui: &mut Ui) {
        if menu_row(ui, Some("text"), label("form.text"), "", false, self.fonts.get().is_some()) {
            self.add_text();
        }
        separator(ui);
        for shape in Drawn::ALL {
            if menu_row(ui, Some(shape.code()), &of("drawn", shape.code()), "", false, true) {
                self.add_drawn(shape);
            }
        }
        separator(ui);
        if menu_row(ui, Some("import"), label("form.svg"), "", false, true) {
            self.pick(Want::Drawing);
        }
    }

    pub fn add_text(&mut self) {
        let Some((family, style)) = self.fonts.get().and_then(Fonts::first) else { return };
        let text = Text {
            words: label("form.first_words").to_owned(),
            family,
            style,
            spacing: 0.0,
            leading: 1.2,
            align: Align::Center,
        };
        self.add_form(Form { what: What::Text(text), ..Form::default() });
        self.focus_words = true;
    }

    pub fn add_drawn(&mut self, shape: Drawn) {
        self.add_form(Form { what: What::Drawn(shape), ..Form::default() });
    }

    /// Puts it over what is there, as large as fits beside it.
    pub fn add_form(&mut self, mut form: Form) {
        let Some(d) = &self.doc else { return };
        if let Some(outline) = outline_of(&form.what, self.fonts.get()) {
            form.outline = outline;
        }
        let model = &d.loaded.model;
        if !model.source.points.is_empty() {
            let [_, high] = model.source.bounds();
            let last = d.store.get().forms.last().map(|f| f.size);
            form.size = last.unwrap_or(model.size * 0.4);
            form.at = glam::vec3(model.middle.x, model.middle.y, high.z + form.size * GAP);
        }
        let mut id = 0;
        self.edit("done.add_form", |p| {
            id = p.new_id();
            p.forms.push(Form { id, ..form });
        });
        self.show_new = true;
        self.choose_shape(None, None, Some(id));
        self.go_to(Workspace::Retopo);
    }

    pub fn bring_drawing(&mut self, path: PathBuf) {
        self.busy = Some("note.opening");
        self.post.away(move |post| {
            post.send(match crate::work::read_drawing(&path) {
                Ok(form) => crate::work::News::Drawing(Box::new(form)),
                Err(code) => crate::work::News::Failed(code),
            });
        });
    }

    /// A step, a part, or a text or shape: one of them, or none.
    pub fn choose_shape(&mut self, step: Option<u64>, part: Option<u32>, form: Option<u64>) {
        if step.is_some() || part.is_some() || form.is_some() {
            self.picked.clear();
        }
        (self.chosen.step, self.chosen.part, self.chosen.form) = (step, part, form);
    }

    pub fn form_list(&mut self, ui: &mut Ui, project: &Project) {
        let head = line(ui, label("form.all"));
        let [plus] = ends(head);
        let r = icon_button_at(ui, plus, "plus", label("form.add"), false, true);
        menu_under(&r, false, |ui| self.form_rows(ui));
        let failed = self.doc.as_ref().and_then(|d| d.shaped.as_ref()).map(|s| s.failed.clone()).unwrap_or_default();
        let failed: Vec<u64> =
            self.doc.iter().flat_map(|d| failed.iter().filter_map(|p| d.loaded.form_of(*p))).collect();
        for form in &project.forms {
            let words = name_of(form);
            let row = Row {
                icon: Some(icon_of(&form.what)),
                words: &words,
                on: self.chosen.form == Some(form.id),
                faded: !form.on,
                warn: failed.contains(&form.id),
                after: 48.0,
                ..Row::default()
            };
            let r = list_row(ui, ("form", form.id), &row);
            if r.clicked() {
                self.choose_shape(None, None, Some(form.id));
            }
            let [bin, eye] = ends(r.rect);
            let (icon, tip) = if form.on { ("eye", "action.hide") } else { ("eyeoff", "action.show") };
            if icon_button_at(ui, eye, icon, label(tip), false, true).clicked() {
                self.change_form(Did::Done, "done.form", form.id, |f| f.on = !f.on);
            }
            if icon_button_at(ui, bin, "bin", label("action.delete"), false, true).clicked() {
                self.delete_form(form.id);
            }
        }
    }

    pub fn delete_form(&mut self, id: u64) {
        self.edit("done.delete", |p| p.forms.retain(|f| f.id != id));
        self.chosen.form = self.chosen.form.filter(|f| *f != id);
    }

    pub fn duplicate_form(&mut self, id: u64) {
        let Some(form) = self.project().and_then(|p| p.forms.iter().find(|f| f.id == id).cloned()) else { return };
        self.add_form(form);
    }

    fn change_form(&mut self, did: Did, name: &'static str, id: u64, change: impl FnOnce(&mut Form)) {
        self.apply(did, name, |p| {
            if let Some(form) = p.forms.iter_mut().find(|f| f.id == id) {
                change(form);
            }
        });
    }

    /// Changes what it is, and draws it anew.
    fn redraw_form(&mut self, did: Did, name: &'static str, id: u64, what: What) {
        if did == Did::Nothing {
            return;
        }
        let outline = outline_of(&what, self.fonts.get());
        self.change_form(did, name, id, |f| {
            f.what = what;
            if let Some(outline) = outline {
                f.outline = outline;
            }
        });
    }

    pub fn form_values(&mut self, ui: &mut Ui, form: &Form) {
        scroll(ui, "form side", |ui| {
            let head = heading(ui, &of("drawn", if matches!(form.what, What::Text(_)) { "text" } else { "shape" }));
            let [bin, frame, copy] = ends(head);
            if icon_button_at(ui, bin, "bin", label("action.delete"), false, true).clicked() {
                self.delete_form(form.id);
            }
            if icon_button_at(ui, frame, "frame", label("action.frame"), false, true).clicked() {
                self.frame(false);
            }
            if icon_button_at(ui, copy, "copy", label("action.duplicate"), false, true).clicked() {
                self.duplicate_form(form.id);
            }
            match &form.what {
                What::Text(text) => self.text_values(ui, form.id, text),
                What::Drawn(shape) => self.drawn_values(ui, form.id, *shape),
                What::Drawing { name } => note_line(ui, label("form.drawing"), name),
            }
            self.solid_values(ui, form);
            ui.add_space(24.0);
        });
    }

    fn text_values(&mut self, ui: &mut Ui, id: u64, text: &Text) {
        let mut new = text.clone();
        let did = words_field(ui, ("words", id), &mut new.words, std::mem::take(&mut self.focus_words));
        self.follow_words |= did == Did::Drag && new.words != text.words;
        self.redraw_form(did, "done.words", id, What::Text(new.clone()));
        let fonts = self.fonts.clone();
        let Some(fonts) = fonts.get() else { return };
        let mut done = false;
        let family = fonts.family(&text.family);
        let rect = words(ui, label("form.font"));
        let shown = if family.is_some() { &text.family } else { label("form.no_font") };
        let r = app_ui_kit::dropdown_button(ui, rect, "font", shown);
        if r.clicked() {
            self.font_search.clear();
        }
        menu_under(&r, true, |ui| {
            let is_first = search_field(ui, &mut self.font_search);
            let wanted = self.font_search.to_lowercase();
            let found: Vec<&app_outline::Family> =
                fonts.families.iter().filter(|f| f.name.to_lowercase().contains(&wanted)).collect();
            for (i, f) in found.into_iter().enumerate() {
                let is_picked = menu_row(ui, None, &f.name, "", f.name == text.family, true);
                if is_picked || (is_first && i == 0) {
                    new.family.clone_from(&f.name);
                    done = true;
                    ui.close();
                }
            }
        });
        if let Some(family) = family {
            let all: Vec<Pick<String>> = family
                .styles
                .iter()
                .map(|s| Pick { value: s.name.clone(), words: s.name.clone(), icon: None })
                .collect();
            let now = fonts.style(&text.family, &text.style).unwrap_or_default();
            let rect = words(ui, label("form.style"));
            if let Some(style) = dropdown(ui, Some(rect), "font style", &all, &now) {
                (new.style, done) = (style, true);
            }
        }
        let rect = words(ui, label("form.align"));
        let all = [(Align::Left, "left"), (Align::Center, "center"), (Align::Right, "right")]
            .map(|(value, code)| Pick { value, words: of("align", code), icon: None });
        if let Some(align) = dropdown(ui, Some(rect), "align", &all, &text.align) {
            (new.align, done) = (align, true);
        }
        if done {
            self.redraw_form(Did::Done, "done.font", id, What::Text(new.clone()));
        }
        let did = app_ui_kit::value(ui, label("form.spacing"), &mut new.spacing, SPACING);
        self.redraw_form(did, "form.spacing", id, What::Text(new.clone()));
        let did = app_ui_kit::value(ui, label("form.leading"), &mut new.leading, Spec::new(0.6, 2.5, 1.2).percent());
        self.redraw_form(did, "form.leading", id, What::Text(new));
    }

    fn drawn_values(&mut self, ui: &mut Ui, id: u64, mut shape: Drawn) {
        let side = Spec::new(0.05, 4.0, 1.0).percent().curved();
        let start = Drawn::ALL;
        let mut all = Did::Nothing;
        let mut show = |code: &str, v: &mut f32, spec: Spec| {
            let did = app_ui_kit::value(ui, label(code), v, spec);
            if did != Did::Nothing {
                all = did;
            }
        };
        let mut count = |code: &str, v: &mut u32, spec: Spec| {
            let mut own = *v as f32;
            show(code, &mut own, spec);
            *v = own as u32;
        };
        match &mut shape {
            Drawn::Rectangle { wide, tall, round } => {
                show("form.wide", wide, side);
                show("form.tall", tall, side);
                show("form.round", round, Spec::part(0.0));
            }
            Drawn::Circle { wide, tall, hole } => {
                show("form.wide", wide, side);
                show("form.tall", tall, side);
                show("form.hole", hole, Spec::new(0.0, 0.95, 0.0).percent());
            }
            Drawn::Polygon { sides, round } => {
                count("form.sides", sides, Spec::whole(3.0, 24.0, 6.0));
                show("form.round", round, Spec::part(0.0));
            }
            Drawn::Star { points, deep, round } => {
                count("form.points", points, Spec::whole(3.0, 24.0, 5.0));
                show("form.deep", deep, Spec::new(0.05, 0.9, 0.5).percent());
                show("form.round", round, Spec::part(0.0));
            }
        }
        self.redraw_form(all, "done.form", id, What::Drawn(shape));
        let picks: Vec<Pick<&'static str>> = start
            .iter()
            .map(|s| Pick { value: s.code(), words: of("drawn", s.code()), icon: Some(s.code()) })
            .collect();
        let rect = words(ui, label("form.kind"));
        if let Some(code) = dropdown(ui, Some(rect), "shape kind", &picks, &shape.code())
            && let Some(new) = start.into_iter().find(|s| s.code() == code)
        {
            self.redraw_form(Did::Done, "done.form", id, What::Drawn(new));
        }
    }

    fn solid_values(&mut self, ui: &mut Ui, form: &Form) {
        let start = Form::default();
        let id = form.id;
        type Number = (&'static str, Spec, fn(&mut Form) -> &mut f32);
        let far = (form.size * 10.0).max(self.size() * 2.0);
        let place = Spec::new(-far, far, 0.0);
        let turn = Spec::whole(-180.0, 180.0, 0.0).unit("\u{b0}");
        let numbers: [(&str, &[Number]); 3] = [
            (
                "form.solid",
                &[
                    ("form.depth", Spec::new(0.0, 3.0, start.depth).percent().curved(), |f| &mut f.depth),
                    ("form.bevel", Spec::new(0.0, 0.2, start.bevel).percent().curved(), |f| &mut f.bevel),
                ],
            ),
            (
                "form.quads",
                &[
                    ("form.fine", Spec::whole(5.0, 120.0, start.fine).curved(), |f| &mut f.fine),
                    ("form.edge", Spec::new(0.0, 0.2, start.edge).percent().curved(), |f| &mut f.edge),
                ],
            ),
            (
                "form.place",
                &[
                    ("form.size", Spec::new(0.01, 100.0, 1.0).curved(), |f| &mut f.size),
                    ("form.x", place, |f| &mut f.at.x),
                    ("form.y", place, |f| &mut f.at.y),
                    ("form.z", place, |f| &mut f.at.z),
                    ("form.turn", turn, |f| &mut f.turn),
                    ("form.lean", turn, |f| &mut f.lean),
                ],
            ),
        ];
        for (head, all) in numbers {
            heading(ui, label(head));
            for (code, spec, get) in all {
                let mut own = form.clone();
                let mut v = *get(&mut own);
                let did = app_ui_kit::value(ui, label(code), &mut v, *spec);
                self.change_form(did, code, id, |f| *get(f) = v);
            }
            if head == "form.solid" {
                let mut rounds = form.rounds as f32;
                let did = app_ui_kit::value(ui, label("form.rounds"), &mut rounds, Spec::whole(1.0, 12.0, 3.0));
                self.change_form(did, "form.rounds", id, |f| f.rounds = rounds as u32);
            }
        }
    }

    /// In an empty project: what he can begin with.
    pub fn first_things(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(tokens::SPACE_2, tokens::SPACE_2);
        if app_ui_kit::button(ui, Some("text"), label("form.text"), self.fonts.get().is_some()).clicked() {
            self.add_text();
        }
        let r = app_ui_kit::button(ui, Some("polygon"), label("form.shape"), true);
        menu_under(&r, false, |ui| {
            for shape in Drawn::ALL {
                if menu_row(ui, Some(shape.code()), &of("drawn", shape.code()), "", false, true) {
                    self.add_drawn(shape);
                }
            }
        });
        if app_ui_kit::button(ui, Some("import"), label("form.svg"), true).clicked() {
            self.pick(Want::Drawing);
        }
        if app_ui_kit::button(ui, Some("cube"), label("action.open_model"), true).clicked() {
            self.ask_open(Want::Model);
        }
    }
}

const SPACING: Spec = Spec::new(-0.2, 1.0, 0.0).percent();
