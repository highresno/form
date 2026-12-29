//! What stands to the right: the list, and what is chosen in it.

mod bake;
mod layers;
mod masks;
mod retopo;
mod uv;

use egui::{ScrollArea, Ui};
pub use layers::name_of;

/// A panel longer than the window can be pulled.
pub fn scroll(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical().id_salt(name).auto_shrink([false, false]).show(ui, add);
}
