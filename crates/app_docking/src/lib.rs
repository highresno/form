//! Moving the panels around: edges, corners, heads, windows that float, tabs and layouts, all by dragging. It is the
//! docking of Create: what is learned there works here.

mod drag;
mod keys;
mod layouts;
mod menus;
mod places;
mod tree;

pub use layouts::{Layout, LayoutStep, Layouts, Told};

use app_ui_kit::panel::{self, TabAsk};
use app_ui_kit::{landing, tokens};
use drag::Drag;
use egui::{Area, Context, CursorIcon, Id, LayerId, Order, PointerButton, Pos2, Rect, Response, Sense, Ui, pos2, vec2};
use places::{AreaAt, DividerAt, Places};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Panel {
    /// The model.
    Canvas,
    /// Layers, steps, islands or maps.
    List,
    /// The values of what is chosen in the list.
    Properties,
    /// The flat map.
    Map,
    /// What is ready to be used.
    Assets,
}

impl Panel {
    pub const ALL: [Self; 5] = [Self::Canvas, Self::List, Self::Properties, Self::Map, Self::Assets];
}

/// What is left for the panel to draw in.
#[derive(Debug, Clone, Copy)]
pub struct Inside {
    /// The head, right of the sign.
    pub head: Rect,
    pub body: Rect,
}

/// Who the panels belong to.
pub trait Panels {
    /// Its name and its icon.
    fn named(&self, panel: Panel) -> (&'static str, &'static str);
    fn draw(&mut self, ui: &mut Ui, panel: Panel, inside: Inside);
}

#[derive(Default)]
pub struct Docking {
    /// The layouts of each place in the app.
    sets: Vec<Layouts>,
    at: usize,
    /// The panels there are in that place.
    panels: Vec<Panel>,
    names: Vec<(Panel, (&'static str, &'static str))>,
    /// This one covers all the others for now.
    maximized: Option<Panel>,
    drag: Option<Drag>,
    /// The panel under the pointer. Keys go to it.
    hot: Option<Panel>,
    shown: Vec<(Panel, Rect)>,
}

impl Docking {
    pub fn hot(&self) -> Option<Panel> {
        self.hot
    }

    pub fn shown(&self) -> &[(Panel, Rect)] {
        &self.shown
    }

    pub fn new(sets: Vec<Layouts>) -> Self {
        Self { sets, ..Self::default() }
    }

    pub fn sets(&self) -> &[Layouts] {
        &self.sets
    }

    pub fn is_shown(&self, panel: Panel) -> bool {
        self.shown.iter().any(|(p, _)| *p == panel)
    }

    pub fn place_of(&self, panel: Panel) -> Option<Rect> {
        self.shown.iter().find(|(p, _)| *p == panel).map(|(_, rect)| *rect)
    }

    /// Goes to another place in the app, with its own panels and layouts.
    pub fn go_to(&mut self, at: usize, panels: &[Panel]) {
        if self.at != at || self.panels.is_empty() {
            (self.at, self.panels) = (at, panels.to_vec());
            (self.maximized, self.drag) = (None, None);
        }
    }

    pub fn layouts(&mut self) -> &mut Layouts {
        while self.sets.len() <= self.at {
            self.sets.push(Layouts::default());
        }
        &mut self.sets[self.at]
    }

    fn current(&mut self) -> &mut Layout {
        self.layouts().current()
    }

    fn named(&self, panel: Panel) -> (&'static str, &'static str) {
        self.names.iter().find(|(p, _)| *p == panel).map_or(("", ""), |(_, n)| *n)
    }

    /// The panels he can not see anywhere.
    fn free(&mut self) -> Vec<Panel> {
        let all = self.panels.clone();
        self.current().now.free(&all)
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn show(&mut self, ui: &mut Ui, room: Rect, desk: &mut dyn Panels) {
        self.names = self.panels.iter().map(|p| (*p, desk.named(*p))).collect();
        self.current().room = [room.width(), room.height()];
        let places = self.places(room);
        self.shown = places.areas.iter().map(|a| (a.area.panel(), a.rect)).collect();
        let ctx = ui.ctx().clone();
        // While something is dragged it stays the panel where that began.
        if !ctx.input(|i| i.pointer.any_down()) {
            let under = ctx.pointer_latest_pos().and_then(|p| self.area_under(&ctx, &places, p, None));
            self.hot = under.map(|a| a.area.panel()).or(self.hot);
        }
        // What the lists change is seen in the pictures at once.
        let is_picture = |a: &&AreaAt| matches!(a.area.panel(), Panel::Canvas | Panel::Map);
        let ground = || places.areas.iter().filter(|a| a.tree == 0);
        for at in ground().filter(|a| !is_picture(a)).chain(ground().filter(is_picture)) {
            self.area(ui, desk, at);
        }
        self.dividers(ui, &places, 0);
        for (n, rect) in places.windows.iter().enumerate() {
            let Some(window) = self.current().now.floating.get(n).map(|f| f.id) else { continue };
            let area = Area::new(window_id(window)).order(Order::Middle).fixed_pos(rect.min).constrain(false);
            area.show(&ctx, |ui| {
                ui.set_clip_rect(rect.expand(tokens::SPACE_1));
                ui.allocate_rect(*rect, Sense::hover());
                panel::window(ui, *rect);
                for at in places.areas.iter().filter(|a| a.tree == n + 1) {
                    self.area(ui, desk, at);
                }
                self.dividers(ui, &places, n + 1);
                self.window_edges(ui, *rect, window);
            });
        }
        drag::go_on(self, &ctx, &places, room);
    }

    fn places(&mut self, room: Rect) -> Places {
        let mut places = Places::of(&self.current().shown(), room);
        let Some(panel) = self.maximized else { return places };
        let Some(at) = places.area(panel).cloned() else {
            self.maximized = None;
            return places;
        };
        places.dividers.clear();
        places.windows.clear();
        places.areas = vec![AreaAt { tree: 0, rect: room, area: at.area }];
        places
    }

    /// The area seen at this point, but none of the tree that is left out.
    fn area_under<'a>(
        &mut self,
        ctx: &Context,
        places: &'a Places,
        at: Pos2,
        but: Option<usize>,
    ) -> Option<&'a AreaAt> {
        let layer = ctx.layer_id_at(at)?;
        let windows = &self.current().now.floating;
        let tree = windows.iter().position(|w| LayerId::new(Order::Middle, window_id(w.id)) == layer);
        // A board in a window has a layer of its own.
        let on_a_board = || {
            let over = places.areas.iter().rev().find(|a| a.tree > 0 && a.rect.contains(at));
            over.filter(|_| layer.order == Order::Middle).map(|a| a.tree - 1)
        };
        let tree = tree.or_else(on_a_board);
        let on_the_ground = layer.order == Order::Background;
        let tree = tree.map(|n| n + 1).or(on_the_ground.then_some(0));
        // A window that is being carried is not what it is carried over.
        let tree = match but {
            Some(_) => places.areas.iter().rev().filter(|a| Some(a.tree) != but).find(|a| a.rect.contains(at))?.tree,
            None => tree?,
        };
        places.areas.iter().find(|a| a.tree == tree && a.rect.contains(at))
    }

    fn area(&mut self, ui: &mut Ui, desk: &mut dyn Panels, at: &AreaAt) {
        let (which, rect) = (at.area.panel(), at.rect);
        let id = Id::unique(("area", which));
        let parts = panel::area(ui, rect, self.hot == Some(which), at.area.tabbed);
        // The head lies under what is in it, so that buttons come first.
        let head = ui.interact(parts.head, id.with("head"), Sense::click_and_drag());
        if head.drag_started_by(PointerButton::Primary) {
            self.take_hold(at, false, &head);
        }
        if head.double_clicked() {
            self.maximize(Some(which));
        }
        app_ui_kit::menu_on_right(&head, |ui| menus::rows(self, ui, at));
        if let Some(row) = parts.tabs {
            self.tab_row(ui, at, row, id);
        }
        let (name, icon) = self.named(which);
        let (sign, rest) = panel::sign(ui, id.with("sign"), parts.head, icon, name);
        app_ui_kit::menu_under(&sign, false, |ui| {
            menus::panels(self, ui, at);
            menus::rows(self, ui, at);
        });
        desk.draw(ui, which, Inside { head: rest, body: parts.body });
        if self.maximized.is_none() {
            self.corners(ui, at, id);
        }
    }

    fn tab_row(&mut self, ui: &mut Ui, at: &AreaAt, row: Rect, id: Id) {
        let tabs: Vec<_> = at.area.tabs.iter().map(|p| self.named(*p)).collect();
        let shown = at.area.tabs.iter().position(|p| *p == at.area.panel()).unwrap_or(0);
        let (ask, plus) = panel::tab_row(ui, id.with("tabs"), row, &tabs, shown);
        app_ui_kit::menu_under(&plus, false, |ui| menus::add_tab(self, ui, at));
        let of = |n: usize| at.area.tabs.get(n).copied();
        match ask {
            Some(TabAsk::Show(n)) => {
                if let Some(panel) = of(n) {
                    self.current().now.show(panel);
                }
            }
            Some(TabAsk::Close(n)) => {
                if let Some(panel) = of(n) {
                    self.current().change(LayoutStep::CloseTab, |a| a.close_tab(panel));
                }
            }
            Some(TabAsk::Drag(n)) => {
                if let Some(panel) = of(n) {
                    self.drag = Some(Drag::Panel { panel, only_tab: true });
                }
            }
            None => {}
        }
    }

    /// The head: a window with only this in it moves, else the area is carried to a new place.
    fn take_hold(&mut self, at: &AreaAt, only_tab: bool, head: &Response) {
        let panel = at.area.panel();
        if self.maximized.is_some() {
            return;
        }
        let layout = self.current();
        let before = layout.now.clone();
        layout.settle();
        let now = &layout.now;
        let window = at.tree.checked_sub(1).and_then(|n| now.floating.get(n)).filter(|w| w.root.areas().len() == 1);
        self.drag = Some(match (window, keys::pressed_at(&head.ctx)) {
            (Some(window), Some(pointer)) => {
                let grab = pointer - at.rect.min + vec2(tokens::AREA_GAP, tokens::AREA_GAP);
                Drag::Window { panel, id: window.id, grab, before }
            }
            _ => Drag::Panel { panel, only_tab },
        });
    }

    fn corners(&mut self, ui: &Ui, at: &AreaAt, id: Id) {
        for (corner, left, top) in places::corners(at.rect) {
            let size = tokens::AREA_CORNER;
            let to = |on: bool| if on { size } else { -size };
            let zone = Rect::from_two_pos(corner, corner + vec2(to(left), to(top)));
            let response = ui.interact(zone, id.with(("corner", left, top)), Sense::drag());
            let response = response.on_hover_and_drag_cursor(CursorIcon::Crosshair);
            if response.hovered() || response.dragged() {
                landing::corner(ui.painter(), corner, left, top);
            }
            if response.drag_started_by(PointerButton::Primary)
                && let Some(start) = keys::pressed_at(ui.ctx())
            {
                let panel = at.area.panel();
                self.drag = Some(Drag::corner(self.current(), ui.ctx(), at, panel, start, (left, top)));
            }
        }
    }

    fn dividers(&mut self, ui: &Ui, places: &Places, tree: usize) {
        for divider in places.dividers.iter().filter(|d| d.tree == tree) {
            let id = Id::unique(("divider", divider.tree, divider.split));
            let held = matches!(&self.drag, Some(Drag::Edge { line, .. }) if line.iter().any(|d| same(d, divider)));
            let response = panel::divider(ui, id, divider.rect, held);
            if let (true, Some(pointer)) =
                (response.drag_started_by(PointerButton::Primary), keys::pressed_at(ui.ctx()))
            {
                let from = if divider.across { pointer.x } else { pointer.y };
                let layout = self.current();
                let before = layout.now.clone();
                layout.settle();
                self.drag = Some(Drag::Edge { line: places.in_line(divider), off: from - divider.at(), before });
            }
            if response.double_clicked() {
                self.on_split(LayoutStep::EqualSizes, divider, |s| s.part = 0.5);
            }
            app_ui_kit::menu_on_right(&response, |ui| menus::divider(self, ui, divider));
        }
    }

    fn on_split(&mut self, step: LayoutStep, divider: &DividerAt, how: impl FnOnce(&mut tree::Split)) {
        self.current()
            .change(step, |a| a.tree(divider.tree).and_then(|t| t.nth_split(divider.split)).map(how).is_some());
    }

    /// The edges and corners of a window that floats.
    fn window_edges(&mut self, ui: &Ui, rect: Rect, id: u32) {
        let near = tokens::SPACE_1;
        let zone = |x: i8, y: i8| {
            let along = |n: i8, from: f32, to: f32| match n {
                -1 => (from - near, from + near),
                1 => (to - near, to + near),
                _ => (from + near, to - near),
            };
            let ((left, right), (top, bottom)) =
                (along(x, rect.left(), rect.right()), along(y, rect.top(), rect.bottom()));
            Rect::from_min_max(pos2(left, top), pos2(right, bottom))
        };
        for (x, y) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (1, -1), (-1, 1)] {
            let cursor = match (x, y) {
                (_, 0) => CursorIcon::ResizeHorizontal,
                (0, _) => CursorIcon::ResizeVertical,
                (x, y) if x == y => CursorIcon::ResizeNwSe,
                _ => CursorIcon::ResizeNeSw,
            };
            let response = ui.interact(zone(x, y), window_id(id).with(("edge", x, y)), Sense::drag());
            if response.on_hover_and_drag_cursor(cursor).drag_started_by(PointerButton::Primary)
                && let Some(start) = keys::pressed_at(ui.ctx())
            {
                let layout = self.current();
                let before = layout.now.clone();
                layout.settle();
                self.drag = Some(Drag::Size { id, side: [x, y], from: rect, start, before });
            }
        }
    }

    /// One panel over all the others, or back.
    fn maximize(&mut self, panel: Option<Panel>) {
        self.maximized = if self.maximized.is_some() { None } else { panel };
    }

    /// The one he points at.
    pub fn maximize_hot(&mut self) {
        self.maximize(self.hot);
    }

    pub fn open_layout(&mut self, n: usize) {
        self.maximized = None;
        self.layouts().open(n);
    }

    /// Puts it where he can see it.
    pub fn bring(&mut self, panel: Panel) {
        if self.maximized.is_some_and(|m| m != panel) {
            self.maximized = None;
        }
        self.current().change(LayoutStep::AddTab, |now| now.bring(panel));
    }

    /// Shows it, or takes it away when it is seen.
    pub fn toggle(&mut self, panel: Panel) {
        if self.is_shown(panel) && self.maximized.is_none() {
            self.current().change(LayoutStep::Close, |now| now.close_tab(panel));
        } else {
            self.bring(panel);
        }
    }
}

fn window_id(id: u32) -> Id {
    Id::unique(("window", id))
}

fn same(a: &DividerAt, b: &DividerAt) -> bool {
    (a.tree, a.split) == (b.tree, b.split)
}
