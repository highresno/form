//! The master collection of materials, masks, brushes and decals. It is not part of the program: it comes by itself the
//! first time the app runs, and later only what is new or changed. The list of what there is lies beside the packs, see
//! `docs/updates.md`. No window here: `Collection::look` says what to show.

mod catalog;
mod keep;

use app_update::{FetchFault, fetch_file, fetch_text, sha256};
use catalog::{Catalog, Pack};
use keep::Kept;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Where the list and the packs lie: a branch of their own in the project, that nothing else uses.
const FROM: &str = "https://raw.githubusercontent.com/highresno/form/collection";
const LIST: &str = "catalog.json";
const EVERY: Duration = Duration::from_secs(30 * 60);
/// When the net was away, or something went wrong on the way.
const AGAIN: Duration = Duration::from_secs(60);
/// So many packs at the same time: most of them are small, and each asks the net anew.
const AT_ONCE: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Offline,
    /// It could not be written.
    Disk,
}

/// All there is to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Look {
    /// Bytes that have come and bytes in all, while something is on its way.
    pub coming: Option<(u64, u64)>,
    pub fault: Option<Fault>,
    /// Counts up when something new can be used.
    pub changes: u64,
}

type Wake = Box<dyn Fn() + Send + Sync>;

/// Everything slow happens on threads of its own. They stop when this goes away.
#[derive(Default)]
pub struct Collection {
    look: Arc<Mutex<Look>>,
    stop: Arc<AtomicBool>,
    asks: Option<Sender<()>>,
}

impl Collection {
    /// `folder` = where it is kept. `wake` = something new can be seen.
    pub fn start(folder: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Self {
        // For trying it out with another collection.
        let from = std::env::var("FORM_COLLECTION").unwrap_or_else(|_| FROM.to_owned());
        Self::start_with(from, folder, Box::new(wake))
    }

    fn start_with(from: String, folder: PathBuf, wake: Wake) -> Self {
        let (asks, asked) = channel();
        let all = Self { asks: Some(asks), look: Arc::default(), stop: Arc::default() };
        let worker = Worker { from, folder, look: all.look.clone(), stop: all.stop.clone(), wake };
        std::thread::spawn(move || worker.run(&asked));
        all
    }

    pub fn look(&self) -> Look {
        *lock(&self.look)
    }

    /// Looks for something new now.
    pub fn check(&self) {
        if let Some(asks) = &self.asks {
            let _ = asks.send(());
        }
    }
}

impl Drop for Collection {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Worker {
    from: String,
    folder: PathBuf,
    look: Arc<Mutex<Look>>,
    stop: Arc<AtomicBool>,
    wake: Wake,
}

impl Worker {
    fn run(&self, asks: &Receiver<()>) {
        loop {
            let done = self.bring();
            if let Err(why) = done {
                log::warn!("the collection: {why:?}");
            }
            self.change(|l| (l.coming, l.fault) = (None, done.err()));
            match asks.recv_timeout(if done.is_ok() { EVERY } else { AGAIN }) {
                Err(RecvTimeoutError::Disconnected) => return,
                // Pressed several times is once.
                _ => while asks.try_recv().is_ok() {},
            }
        }
    }

    fn change(&self, how: impl FnOnce(&mut Look)) {
        let mut look = lock(&self.look);
        let old = *look;
        how(&mut look);
        let is_new = *look != old;
        drop(look);
        if is_new {
            (self.wake)();
        }
    }

    /// Everything that is on the list and not here, and away with what has left the list.
    fn bring(&self) -> Result<(), Fault> {
        let text = match fetch_text(&format!("{}/{LIST}", self.from)) {
            Ok(text) => text,
            // Nothing has been put there yet.
            Err(FetchFault::NotThere) => return Ok(()),
            Err(_) => return Err(Fault::Offline),
        };
        let Some(catalog) = Catalog::read(&text) else {
            log::warn!("the list of the collection is not one this version can read");
            return Ok(());
        };
        std::fs::create_dir_all(&self.folder).map_err(|_| Fault::Disk)?;
        let kept = Mutex::new(Kept::read(&self.folder));
        if catalog.version < lock(&kept).version {
            // An old list that some server on the way still had.
            return Ok(());
        }
        let missing: Vec<&Pack> = catalog.packs.iter().filter(|p| !lock(&kept).has(p)).collect();
        let done = if missing.is_empty() { Ok(()) } else { self.fetch_all(&missing, &kept) };
        let mut kept = lock(&kept);
        // Not before the new ones are in: something may have moved from one pack to another.
        if done.is_ok() {
            let is_less = kept.keep_only(&self.folder, &catalog);
            kept.version = catalog.version;
            kept.write(&self.folder).map_err(|_| Fault::Disk)?;
            if is_less {
                self.change(|l| l.changes += 1);
            }
        }
        done
    }

    fn fetch_all(&self, missing: &[&Pack], kept: &Mutex<Kept>) -> Result<(), Fault> {
        let all: u64 = missing.iter().map(|p| p.bytes).sum();
        let (done, next) = (AtomicU64::new(0), AtomicUsize::new(0));
        let fault = Mutex::new(None);
        self.change(|l| l.coming = Some((0, all)));
        std::thread::scope(|threads| {
            for _ in 0..AT_ONCE.min(missing.len()) {
                threads.spawn(|| {
                    while let Some(pack) = missing.get(next.fetch_add(1, Ordering::Relaxed)) {
                        if self.stop.load(Ordering::Relaxed) || lock(&fault).is_some() {
                            return;
                        }
                        let came = self.fetch(pack, kept, |more| {
                            let now = done.fetch_add(more, Ordering::Relaxed) + more;
                            self.change(|l| l.coming = Some((now.min(all), all)));
                        });
                        match came {
                            Ok(()) => self.change(|l| l.changes += 1),
                            Err(why) => *lock(&fault) = Some(why),
                        }
                    }
                });
            }
        });
        let fault = *lock(&fault);
        fault.map_or(Ok(()), Err)
    }

    fn fetch(&self, pack: &Pack, kept: &Mutex<Kept>, mut more: impl FnMut(u64)) -> Result<(), Fault> {
        let part = keep::on_the_way(&self.folder, pack);
        let _away = Away(&part);
        std::fs::create_dir_all(&part).map_err(|_| Fault::Disk)?;
        let file = part.join("pack.zip");
        let mut told = 0;
        let came = fetch_file(&format!("{}/{}", self.from, pack.file), &file, |now| {
            more(now.saturating_sub(told));
            told = told.max(now);
            !self.stop.load(Ordering::Relaxed)
        });
        came.map_err(|why| if why == FetchFault::Disk { Fault::Disk } else { Fault::Offline })?;
        more(pack.bytes.saturating_sub(told));
        let sum = sha256(&file).map_err(|_| Fault::Disk)?;
        if !sum.eq_ignore_ascii_case(&pack.sha256) {
            log::warn!("{} came damaged", pack.file);
            return Err(Fault::Offline);
        }
        let inside = keep::unpack(&file, &part.join("files"), pack).map_err(|why| {
            log::error!("{} could not be unpacked: {why}", pack.file);
            Fault::Disk
        })?;
        lock(kept).take_in(&self.folder, pack, &inside).map_err(|why| {
            log::error!("{} could not be put in place: {why}", pack.file);
            Fault::Disk
        })
    }
}

struct Away<'a>(&'a Path);

impl Drop for Away<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0);
    }
}

#[cfg(test)]
mod tests;
