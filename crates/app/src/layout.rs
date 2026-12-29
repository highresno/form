//! The panels of each workspace, and the layouts he keeps for them.

use crate::app::{App, Workspace};
use app_docking::{Docking, Inside, Layouts, Panel, Panels};
use app_labels::label;
use app_ui_kit::tokens::{self, Type};
use app_ui_kit::{icon, menu_heading, menu_row, menu_under, name_field, separator, text, width};
use egui::{Align2, Key, Rect, Sense, Ui, pos2, vec2};

pub const FILE: &str = "layouts.json";

impl Workspace {
    pub fn panels(self) -> &'static [Panel] {
        use Panel::{Assets, Canvas, List, Map, Properties};
        match self {
            Self::Retopo => &[Canvas, List, Properties],
            Self::Uv | Self::Bake => &[Canvas, Map, List, Properties],
            Self::Paint => &[Canvas, Map, List, Properties, Assets],
        }
    }

    fn layouts(self) -> Layouts {
        Layouts::of(self.panels(), self == Self::Uv)
    }
}

/// His layouts, and those from the start where he has none.
pub fn read() -> Docking {
    let text = crate::home::folder().and_then(|f| std::fs::read_to_string(f.join(FILE)).ok());
    let kept: Vec<Layouts> = text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut kept = kept.into_iter();
    let all = Workspace::ALL.map(|w| kept.next().and_then(|l| l.sound(w.panels())).unwrap_or_else(|| w.layouts()));
    Docking::new(all.to_vec())
}

impl App {
    pub fn panels(&mut self, ui: &mut Ui, room: Rect) {
        let mut docking = std::mem::take(&mut self.docking);
        docking.go_to(self.workspace as usize, self.workspace.panels());
        docking.show(ui, room, self);
        for panel in self.toggled.drain(..) {
            docking.toggle(panel);
        }
        if let Some(panel) = self.wanted.take()
            && !docking.is_shown(panel)
        {
            docking.bring(panel);
        }
        self.canvas = docking.place_of(Panel::Canvas);
        self.has_map = docking.is_shown(Panel::Map);
        if self.canvas.is_none() {
            self.space_eye = None;
        }
        if !self.has_map {
            self.flat_now = None;
        }
        self.docking = docking;
        if ui.input(|i| i.pointer.any_released() || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. }))) {
            self.keep_layouts();
        }
    }

    pub fn keep_layouts(&mut self) {
        let all: Vec<Layouts> = self.docking.sets().iter().map(Layouts::without_steps).collect();
        let Ok(text) = serde_json::to_string(&all) else { return };
        if text == self.kept_layouts {
            return;
        }
        let Some(folder) = crate::home::folder() else { return };
        let done =
            std::fs::create_dir_all(&folder).and_then(|()| app_update::disk::write_whole(&folder.join(FILE), &text));
        if let Err(e) = done {
            log::warn!("the layouts were not kept: {e}");
        }
        self.kept_layouts = text;
    }

    /// The name of the layout, with all of them behind it.
    pub fn layout_menu(&mut self, ui: &mut Ui) {
        let layouts = self.docking.layouts();
        let place = layouts.current_place();
        let is_changed = layouts.current().is_changed();
        let name = layouts.current().words().to_owned();
        if let Some(words) = &mut self.layout_name {
            let (rect, _) = ui.allocate_exact_size(vec2(130.0, tokens::CONTROL_SMALL), Sense::hover());
            if name_field(ui, rect, words) {
                let words = std::mem::take(words);
                self.layout_name = None;
                if !ui.input(|i| i.key_pressed(Key::Escape)) && words != name {
                    self.docking.layouts().rename(place, &words);
                    self.keep_layouts();
                }
            }
            return;
        }
        let wide = width(ui.painter(), &name, Type::Label).min(140.0);
        let (rect, r) = ui.allocate_exact_size(vec2(wide + 56.0, tokens::CONTROL), Sense::click());
        if r.hovered() {
            ui.painter().rect_filled(rect, tokens::RADIUS, tokens::SURFACE_HOVER);
        }
        let (mid, ink) = (rect.center().y, if r.hovered() { tokens::TEXT } else { tokens::TEXT_MUTED });
        icon(ui.painter(), "layout", pos2(rect.min.x + 14.0, mid), tokens::ICON, ink);
        let at = pos2(rect.min.x + 28.0, mid);
        text(ui.painter(), at, Align2::LEFT_CENTER, &name, Type::Label, ink, 140.0);
        if is_changed {
            ui.painter().circle_filled(at + vec2(wide + 6.0, 1.0), 2.5, tokens::TEXT_MUTED);
        }
        icon(ui.painter(), "down", pos2(rect.max.x - 9.0, mid), 10.0, tokens::TEXT_MUTED);
        menu_under(&r, false, |ui| self.layout_rows(ui, is_changed));
    }

    fn layout_rows(&mut self, ui: &mut Ui, is_changed: bool) {
        let layouts = self.docking.layouts();
        let now = layouts.current_place();
        let names: Vec<String> = layouts.all().iter().map(|l| l.words().to_owned()).collect();
        let (can_delete, can_undo) = (layouts.can_delete(), layouts.can_undo());
        let can_redo = layouts.current().can_redo();
        for (n, name) in names.iter().enumerate() {
            if menu_row(ui, Some("layout"), name, "", n == now, true) {
                self.docking.open_layout(n);
            }
        }
        separator(ui);
        let mut row = |icon: &str, code: &str, can: bool| menu_row(ui, Some(icon), label(code), "", false, can);
        if row("save", "layout.save", is_changed) {
            self.docking.layouts().save();
            self.say("save", label("note.layout_saved").to_owned());
        }
        if row("refresh", "layout.revert", is_changed) {
            self.docking.layouts().revert();
        }
        if row("plus", "layout.save_as_new", true) {
            self.docking.layouts().save_as_new();
            self.layout_name = Some(self.docking.layouts().current().words().to_owned());
        }
        if row("cursor", "layout.rename", true) {
            self.layout_name = names.get(now).cloned();
        }
        if row("bin", "layout.delete", can_delete) {
            self.docking.layouts().delete();
            self.say("bin", label("note.layout_deleted").to_owned());
        }
        if row("undo", "layout.undo", can_undo) {
            self.docking.layouts().undo();
        }
        if row("redo", "layout.redo", can_redo) {
            self.docking.layouts().current().redo();
        }
        separator(ui);
        menu_heading(ui, label("layout.panels"));
        self.docking.panel_rows(ui);
    }
}

impl Panels for App {
    fn named(&self, panel: Panel) -> (&'static str, &'static str) {
        let (code, icon) = match (panel, self.workspace) {
            (Panel::Canvas, _) => ("panel.canvas", "panel_viewer"),
            (Panel::Properties, _) => ("panel.properties", "panel_properties"),
            (Panel::Map, _) => ("panel.map", "island"),
            (Panel::Assets, _) => ("panel.assets", "panel_assets"),
            (Panel::List, Workspace::Retopo) => ("panel.steps", "layers"),
            (Panel::List, Workspace::Uv) => ("panel.islands", "layers"),
            (Panel::List, Workspace::Bake) => ("panel.maps", "bake"),
            (Panel::List, Workspace::Paint) => ("panel.layers", "layers"),
        };
        (label(code), icon)
    }

    fn draw(&mut self, ui: &mut Ui, panel: Panel, at: Inside) {
        use crate::app::inside;
        let mut body = inside(ui, at.body.expand(1.0), "body");
        match panel {
            Panel::Canvas => {
                self.view_bar(&mut inside(ui, at.head.expand2(vec2(1.0, 0.0)), "canvas bar"));
                self.canvas_panel(&mut body);
            }
            Panel::Map => {
                if self.canvas.is_none() {
                    self.view_bar(&mut inside(ui, at.head.expand2(vec2(1.0, 0.0)), "map bar"));
                }
                self.map_panel(&mut body);
            }
            Panel::List => self.list_panel(&mut inside(ui, at.head.expand(1.0), "list head"), &mut body),
            Panel::Properties => self.properties_panel(&mut body),
            Panel::Assets => self.shelf(&mut inside(ui, at.head.expand(1.0), "assets head"), &mut body),
        }
    }
}
