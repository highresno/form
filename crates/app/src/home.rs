//! Which build this is, where it keeps things, and what it puts aside so that an update does not disturb him.

use crate::app::{App, Workspace};
use crate::camera::Camera;
use crate::work::{self, News, Restored};
use app_update::Channel;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The channel and commit this program was built from. None: not built to be handed out. Read here and not in the crate
/// for updates: every change is another commit, and only this crate is then built again for it.
pub fn own_build() -> Option<(Channel, &'static str)> {
    Some((Channel::from_code(option_env!("APP_CHANNEL")?)?, option_env!("APP_COMMIT")?))
}

fn dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|d| !d.is_empty()).map(PathBuf::from)
}

fn root() -> Option<PathBuf> {
    let dir =
        if cfg!(windows) { dir("APPDATA") } else { dir("XDG_CONFIG_HOME").or(Some(dir("HOME")?.join(".config"))) };
    Some(dir?.join("Form"))
}

/// Settings and the like. Each channel has its own, so that a try can not harm what works.
pub fn folder() -> Option<PathBuf> {
    let root = root()?;
    Some(match own_build() {
        Some((channel, _)) => root.join(channel.code()),
        None => root,
    })
}

/// The first time a channel runs it begins with what the other one had.
pub fn settle_in() {
    let (Some(root), Some(own)) = (root(), folder()) else { return };
    let file = own.join(SETTINGS);
    if file.exists() {
        return;
    }
    let before = [root.join(Channel::Stable.code()).join(SETTINGS), root.join(SETTINGS)];
    if let Some(from) = before.iter().find(|f| f.exists() && **f != file)
        && let Err(e) = std::fs::create_dir_all(&own).and_then(|()| std::fs::copy(from, &file))
    {
        log::warn!("the settings could not be taken over: {e}");
    }
    let layouts = before.iter().filter_map(|f| f.parent()).map(|d| d.join(crate::layout::FILE)).find(|f| f.exists());
    if let Some(from) = layouts {
        let _ = std::fs::copy(from, own.join(crate::layout::FILE));
    }
}

pub const SETTINGS: &str = "settings.json";
/// The project that was open when the app closed for an update, whether it was saved or not.
const WORK: &str = "restart.form";
const ABOUT: &str = "restart.json";

/// His own recipes, the same for all channels.
pub fn recipes() -> Option<PathBuf> {
    Some(root()?.join("recipes"))
}

/// The master collection: one place for all channels, as it is large and never changed by the app itself.
pub fn library() -> Option<PathBuf> {
    let dir = if cfg!(windows) {
        dir("LOCALAPPDATA")
    } else {
        dir("XDG_DATA_HOME").or(Some(dir("HOME")?.join(".local/share")))
    };
    Some(dir?.join("Form").join("library"))
}

/// How it was when the app closed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Kept {
    pub path: Option<PathBuf>,
    pub is_saved: bool,
    pub workspace: usize,
    pub layer: Option<u64>,
    pub camera: Camera,
}

impl App {
    /// Puts aside what is open. The next one that starts goes on from there. False: it could not be written.
    pub fn put_aside(&self) -> bool {
        let Some(folder) = folder() else { return self.doc.is_none() };
        let _ = std::fs::remove_file(folder.join(ABOUT));
        self.settings.write();
        let Some(d) = &self.doc else { return true };
        let kept = Kept {
            path: d.path.clone(),
            is_saved: d.store.is_saved(),
            workspace: self.workspace as usize,
            layer: self.chosen.layer,
            camera: self.camera.end(),
        };
        let done = std::fs::create_dir_all(&folder)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                app_project::save(&folder.join(WORK), d.store.get(), &d.loaded.base).map_err(|e| e.code().to_owned())
            })
            .and_then(|()| serde_json::to_string(&kept).map_err(|e| e.to_string()))
            .and_then(|text| app_update::disk::write_whole(&folder.join(ABOUT), &text).map_err(|e| e.to_string()));
        if let Err(why) = &done {
            log::error!("what is open could not be put aside: {why}");
        }
        done.is_ok()
    }

    /// What was open before an update. False: nothing was.
    pub fn take_up(&mut self) -> bool {
        let Some(folder) = folder() else { return false };
        let Ok(text) = std::fs::read_to_string(folder.join(ABOUT)) else { return false };
        let Ok(kept) = serde_json::from_str::<Kept>(&text) else { return false };
        self.busy = Some("note.opening");
        self.post.away(move |post| match app_project::open(&folder.join(WORK)) {
            Ok((project, model)) => {
                let loaded = work::load(std::sync::Arc::unwrap_or_clone(model.source), &project.forms);
                let path = kept.path.clone();
                let restored = Some(Restored(kept));
                post.send(News::Opened { project: Box::new(project), loaded: loaded.into(), path, restored });
            }
            Err(e) => post.send(News::Failed(format!("error.{}", e.code()))),
        });
        true
    }

    /// It is open again and the version works: it need not be kept any more.
    pub fn forget_aside(&self) {
        if let Some(folder) = folder() {
            let _ = std::fs::remove_file(folder.join(ABOUT));
            let _ = std::fs::remove_file(folder.join(WORK));
        }
    }

    pub fn go_on(&mut self, kept: &Kept) {
        self.camera = crate::camera::Moving::at(kept.camera);
        self.chosen.layer = kept.layer;
        self.workspace = Workspace::ALL.get(kept.workspace).copied().unwrap_or(Workspace::Retopo);
    }

    /// What a new version may write to in another way than this one.
    pub fn his_work(&self) -> Vec<PathBuf> {
        let own = folder().map(|f| [SETTINGS, crate::layout::FILE, WORK, ABOUT].map(|n| f.join(n)));
        let open = self.doc.as_ref().and_then(|d| d.path.clone());
        own.into_iter().flatten().chain(open).collect()
    }
}
