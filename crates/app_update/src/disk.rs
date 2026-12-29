//! Files that are whole or not there at all, also when the power goes.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

pub fn write_whole(path: &Path, what: impl AsRef<[u8]>) -> io::Result<()> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".saving");
    let written = File::create(&beside).and_then(|mut file| {
        file.write_all(what.as_ref())?;
        file.sync_all()
    });
    let done = written.and_then(|()| fs::rename(&beside, path));
    if done.is_err() {
        // Half a file helps nobody and takes room on a disk that may be full.
        let _ = fs::remove_file(&beside);
    }
    done
}
