//! What has come, on his disk. Only files that came from the collection are ever changed or taken away.

use crate::catalog::{Catalog, Pack};
use app_update::disk::write_whole;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

const FILE: &str = "collection.json";
/// Packs on their way in. The dot keeps it out of the library.
const COMING: &str = ".coming";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub version: u64,
    packs: BTreeMap<String, Have>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Have {
    sha256: String,
    files: Vec<String>,
}

pub fn on_the_way(folder: &Path, pack: &Pack) -> PathBuf {
    folder.join(COMING).join(format!("{}-{}", std::process::id(), pack.sha256.get(..16).unwrap_or_default()))
}

/// Only what the list says is in it. Gives the names.
pub fn unpack(file: &Path, to: &Path, pack: &Pack) -> io::Result<Vec<String>> {
    let mut zip = zip::ZipArchive::new(File::open(file)?)?;
    let mut inside = Vec::new();
    for name in &pack.files {
        let mut from = zip.by_name(name)?;
        let place = to.join(name);
        fs::create_dir_all(place.parent().unwrap_or(to))?;
        io::copy(&mut from, &mut File::create(&place)?)?;
        inside.push(name.clone());
    }
    Ok(inside)
}

impl Kept {
    pub fn read(folder: &Path) -> Self {
        // Left behind when the PC was shut down in the middle.
        let _ = fs::remove_dir_all(folder.join(COMING));
        let text = fs::read_to_string(folder.join(FILE)).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn write(&self, folder: &Path) -> io::Result<()> {
        write_whole(&folder.join(FILE), serde_json::to_string(self)?)
    }

    pub fn has(&self, pack: &Pack) -> bool {
        self.packs.get(&pack.id).is_some_and(|h| h.sha256 == pack.sha256)
    }

    /// Moves the files of a pack to their place.
    pub fn take_in(&mut self, folder: &Path, pack: &Pack, files: &[String]) -> io::Result<()> {
        let from = on_the_way(folder, pack).join("files");
        let ours: HashSet<&String> = self.packs.values().flat_map(|h| &h.files).collect();
        let mut own = Vec::new();
        for name in files {
            let place = folder.join(name);
            if place.exists() && !ours.contains(name) && fs::read(&place)? != fs::read(from.join(name))? {
                log::info!("{name} is his own and stays");
                continue;
            }
            fs::create_dir_all(place.parent().unwrap_or(folder))?;
            fs::rename(from.join(name), &place)?;
            own.push(name.clone());
        }
        let new = Have { sha256: pack.sha256.clone(), files: own };
        if let Some(old) = self.packs.insert(pack.id.clone(), new) {
            self.remove(folder, &old.files);
        }
        self.write(folder)
    }

    /// Away with what is not on the list any more. `true` = something was.
    pub fn keep_only(&mut self, folder: &Path, catalog: &Catalog) -> bool {
        let on_list: HashSet<&String> = catalog.packs.iter().map(|p| &p.id).collect();
        let gone: Vec<String> = self.packs.keys().filter(|id| !on_list.contains(id)).cloned().collect();
        for id in &gone {
            if let Some(old) = self.packs.remove(id) {
                self.remove(folder, &old.files);
            }
        }
        !gone.is_empty()
    }

    /// Those that no other pack has.
    fn remove(&self, folder: &Path, files: &[String]) {
        let used: HashSet<&String> = self.packs.values().flat_map(|h| &h.files).collect();
        for name in files.iter().filter(|n| !used.contains(n) && crate::catalog::is_inside(n)) {
            let place = folder.join(name);
            let _ = fs::remove_file(&place);
            // The folders as well, when nothing is left in them.
            let above = place.ancestors().skip(1).take_while(|p| *p != folder);
            for dir in above {
                if fs::remove_dir(dir).is_err() {
                    break;
                }
            }
        }
    }
}
