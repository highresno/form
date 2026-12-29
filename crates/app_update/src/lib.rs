//! The app keeps itself new. This fetches a finished build, checks it,
//! puts it in the place of the old one, and goes back by itself when the new one does not come up. With the project beside
//! the program, Experimental is built here instead. Why it is done this way: `docs/updates.md`. The same way as in Create. No window here: `Updates::look` says what to show.

mod before;
mod builds;
pub mod disk;
mod fetch;
mod local;
mod place;
mod state;
mod updates;

/// Where the finished programs and the collection are: a folder for each, with a list of what is there.
pub const DOWNLOADS: &str = "https://github.com/highresno/form/releases/download";

pub use builds::{Build, Channel, Note};
pub use fetch::{FetchFault, file as fetch_file, quiet, sha256, text as fetch_text};
pub use place::{finish, is_up};
pub use state::Entry;
pub use updates::{Fault, Look, Step, Updates};
