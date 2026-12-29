//! The menu behind the sign of a panel, and the one of the space between two.

use crate::Docking;
use crate::layouts::LayoutStep;
use crate::places::{AreaAt, DividerAt};
use app_labels::label;
use app_ui_kit::{menu_heading, menu_row, separator};
use egui::Ui;

/// What can be shown here instead.
pub(super) fn panels(docking: &mut Docking, ui: &mut Ui, at: &AreaAt) {
    let which = at.area.panel();
    menu_heading(ui, label("menu.panels"));
    for panel in docking.panels.clone() {
        let (name, icon) = docking.named(panel);
        if menu_row(ui, Some(icon), name, "", panel == which, true) {
            docking.current().change(LayoutStep::ChangePanel, |a| a.show_instead(which, panel));
        }
    }
    separator(ui);
}

pub(super) fn add_tab(docking: &mut Docking, ui: &mut Ui, at: &AreaAt) {
    let which = at.area.panel();
    for panel in docking.panels.clone().into_iter().filter(|p| !at.area.tabs.contains(p)) {
        let (name, icon) = docking.named(panel);
        if menu_row(ui, Some(icon), name, "", false, true) {
            docking.current().change(LayoutStep::AddTab, |a| a.add_tab(which, panel));
        }
    }
}

pub(super) fn rows(docking: &mut Docking, ui: &mut Ui, at: &AreaAt) {
    let which = at.area.panel();
    let full = docking.maximized.is_some();
    let free = docking.free().first().copied();
    let can_leave = !full && docking.current().now.can_leave(which, false);
    let mut row = |icon: &str, code: &str, key: &str, can: bool| menu_row(ui, Some(icon), label(code), key, false, can);
    for (icon, code, across) in [("split_across", "menu.split_across", true), ("split_down", "menu.split_down", false)]
    {
        if row(icon, code, "", !full && free.is_some())
            && let Some(new) = free
        {
            docking.current().change(LayoutStep::Split, |a| a.split(which, new, across, 0.5, false));
        }
    }
    let (icon, code) = if full { ("restore", "menu.restore") } else { ("maximize", "menu.maximize") };
    if row(icon, code, "Tab", true) {
        docking.maximize(Some(which));
    }
    if at.tree > 0 {
        if row("side_right", "menu.dock", "", !full) {
            docking.current().change(LayoutStep::DockWindow, |a| a.dock_window(which));
        }
    } else if row("float", "menu.float", "", can_leave) {
        docking.current().change(LayoutStep::Float, |a| a.float(which, false, [0.3, 0.2, 0.4, 0.5]).is_some());
    }
    let tabbed = at.area.tabbed;
    if row("tabs", if tabbed { "menu.remove_tabs" } else { "menu.make_tabs" }, "", true) {
        docking.current().change(LayoutStep::Tabs, |a| a.set_tabbed(which, !tabbed));
    }
    if row("close", "menu.close_area", "", can_leave) {
        docking.current().change(LayoutStep::Close, |a| a.close(which));
    }
}

pub(super) fn divider(docking: &mut Docking, ui: &mut Ui, divider: &DividerAt) {
    if menu_row(ui, Some("swap"), label("menu.swap_sides"), "", false, true) {
        docking.on_split(LayoutStep::SwapSides, divider, |s| {
            std::mem::swap(&mut s.first, &mut s.second);
            s.part = 1.0 - s.part;
        });
    }
    let icon = if divider.across { "split_across" } else { "split_down" };
    if menu_row(ui, Some(icon), label("menu.equal_sizes"), "", false, true) {
        docking.on_split(LayoutStep::EqualSizes, divider, |s| s.part = 0.5);
    }
}

/// Every panel there is here, for the menu of layouts: those that are seen are marked.
impl Docking {
    pub fn panel_rows(&mut self, ui: &mut Ui) {
        for panel in self.panels.clone() {
            let (name, icon) = self.named(panel);
            let is_there = self.is_shown(panel);
            let can = !is_there || self.current().now.can_leave(panel, true);
            if menu_row(ui, Some(icon), name, "", is_there, can) {
                self.toggle(panel);
            }
        }
    }
}
