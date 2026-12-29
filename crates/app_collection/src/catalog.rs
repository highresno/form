//! The list of what the collection holds. `tools/make_catalog.py` beside the collection writes it.

use serde::Deserialize;

const FORMAT: u32 = 1;

#[derive(Debug, Clone, Deserialize)]
pub struct Catalog {
    pub format: u32,
    /// Only goes up.
    pub version: u64,
    /// In the order they are wanted.
    pub packs: Vec<Pack>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Pack {
    /// What it is, the same for every version of it.
    pub id: String,
    pub file: String,
    pub sha256: String,
    pub bytes: u64,
    /// From the folder of the collection.
    pub files: Vec<String>,
}

impl Catalog {
    /// Read from the net: only plain names are taken. `None` = not ours, or made for a later version.
    pub fn read(text: &str) -> Option<Self> {
        let all: Self = serde_json::from_str(text).ok()?;
        let is_good = |p: &Pack| {
            is_plain(&p.file)
                && p.sha256.len() == 64
                && p.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                && p.files.iter().all(|f| is_inside(f))
        };
        (all.format == FORMAT && all.packs.iter().all(is_good)).then_some(all)
    }
}

/// The name of a file or a folder, that leads nowhere else on any system.
fn is_plain(name: &str) -> bool {
    !name.starts_with('.')
        && !name.ends_with('.')
        && !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

pub fn is_inside(path: &str) -> bool {
    path.split('/').all(is_plain)
}
