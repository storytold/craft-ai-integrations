//! Stands in for another app that is downloading a model.
use std::fs::{File, OpenOptions};
use std::path::Path;

/// Takes the one download lock beside the shared store in `dir`, which an earlier download made.
pub fn hold_download_lock(dir: &Path) -> File {
    let locks: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().ends_with(".download.lock"))
        .collect();
    let [lock] = locks.as_slice() else {
        panic!("expected one download lock: {locks:?}");
    };
    let held = OpenOptions::new().write(true).open(lock).unwrap();
    held.try_lock().unwrap();
    held
}
