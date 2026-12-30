//! What stands to the right: the list, and what is chosen in it.

mod bake;
mod covers;
mod forms;
mod groups;
mod inside;
mod layers;
mod masks;
mod retopo;
mod uv;

use crate::app::{App, Workspace};
pub use covers::INK;
use egui::{ScrollArea, Ui};
pub use inside::List;
pub use layers::name_of;

/// A panel longer than the window can be pulled.
pub fn scroll(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical().id_salt(name).auto_shrink([false, false]).show(ui, add);
}

impl App {
    /// `head`: beside the name of the panel.
    pub fn list_panel(&mut self, head: &mut Ui, ui: &mut Ui) {
        let Some(project) = self.project() else { return };
        match self.workspace {
            Workspace::Retopo => self.retopo_list(ui, &project),
            Workspace::Uv => self.island_list(ui),
            Workspace::Bake => self.map_list(ui),
            Workspace::Paint => {
                self.choose_a_layer(&project);
                self.layer_head(head, &project);
                self.layer_list(ui, &project);
            }
        }
    }

    pub fn properties_panel(&mut self, ui: &mut Ui) {
        let Some(project) = self.project() else { return };
        match self.workspace {
            Workspace::Retopo => self.retopo_values(ui, &project),
            Workspace::Uv => scroll(ui, "uv side", |ui| {
                self.island_values(ui, &project);
                self.uv_values(ui, &project);
            }),
            Workspace::Bake => self.bake_values(ui, &project),
            Workspace::Paint => {
                self.choose_a_layer(&project);
                self.layer_side(ui, &project);
            }
        }
    }
}
