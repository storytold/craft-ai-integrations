//! One download into a folder, and of a model, at a time, over all apps.

use std::collections::BTreeSet;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use craft_ai_core::{AiError, ErrorKind};
use sha2::{Digest, Sha256};

use crate::find::Wanted;
use crate::place::same_place_key;
use crate::store::ModelStore;

/// How often a caller looks whether another one's download has ended.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

impl ModelStore {
    /// Waits until no other caller, in this app or another, downloads into `destination`, and keeps
    /// others out until the returned file is dropped. Take it before making the folder, and look for
    /// the model again once it is held: the caller before may have finished it.
    ///
    /// `waiting` runs at every look while another has the lock; its error ends the wait. The system
    /// lets go of the lock when a program ends, so a crash leaves nobody waiting. A caller that has
    /// already canceled touches no file.
    pub fn download_lock(
        &self,
        destination: &Path,
        cancel: &AtomicBool,
        waiting: &mut dyn FnMut() -> Result<(), AiError>,
    ) -> Result<File, AiError> {
        wait_for(
            &lock_path(self.shared().path(), destination),
            cancel,
            waiting,
        )
    }

    /// Waits until no other caller gets any of these files through [`obtain_file`](Self::obtain_file)
    /// or [`obtain_set`](Self::obtain_set), into whatever folder, and keeps others out until the
    /// returned files are dropped. In one order for everybody, so two sets that share files do not
    /// wait for each other.
    pub(crate) fn model_locks(
        &self,
        wanted: &[Wanted<'_>],
        cancel: &AtomicBool,
    ) -> Result<Vec<File>, AiError> {
        let models: BTreeSet<_> = wanted
            .iter()
            .map(|file| file.sha256.to_ascii_lowercase())
            .collect();
        models
            .iter()
            // Not a path, so it is never the name of a folder's lock.
            .map(|sha256| lock_file(self.shared().path(), &format!("sha256:{sha256}")))
            .map(|lock| wait_for(&lock, cancel, &mut || Ok(())))
            .collect()
    }
}

/// The lock file for downloads into `destination`: the same one for every spelling of that folder,
/// and before and after it is made. It is beside the shared store, because a model folder may be
/// on a drive that has no locks.
fn lock_path(shared: &Path, destination: &Path) -> PathBuf {
    // A folder that is not there yet cannot be resolved, but the nearest one above it can.
    let place = destination
        .ancestors()
        .find_map(|above| {
            let rest = destination.strip_prefix(above).ok()?;
            Some(std::fs::canonicalize(above).ok()?.join(rest))
        })
        .unwrap_or_else(|| destination.to_owned());
    lock_file(shared, &same_place_key(&place))
}

/// The lock file for `what`, beside the shared store.
fn lock_file(shared: &Path, what: &str) -> PathBuf {
    let digest = Sha256::digest(what.as_bytes());
    let id: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    shared.with_file_name(format!("model-{id}.download.lock"))
}

/// Holds the lock on `path` until the returned file is dropped. The empty file stays: removing it
/// could give two callers a lock each.
fn wait_for(
    path: &Path,
    cancel: &AtomicBool,
    waiting: &mut dyn FnMut() -> Result<(), AiError>,
) -> Result<File, AiError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(AiError::cancelled());
    }
    let failed = |_| {
        AiError::new(
            ErrorKind::Internal,
            "could not lock the model download: the folder with the shared settings must be writable",
        )
    };
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(failed)?;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(TryLockError::WouldBlock) => {
                waiting()?;
                std::thread::sleep(LOOK_AGAIN);
                if cancel.load(Ordering::Relaxed) {
                    return Err(AiError::cancelled());
                }
            }
            Err(TryLockError::Error(e)) => return Err(failed(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One folder has one lock: before and after it and the folder it goes in are made, by another
    /// spelling and through a link. Another folder has another.
    #[test]
    fn one_folder_has_one_lock_however_it_is_reached() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("connections.json");
        let drive = dir.path().join("drive");
        std::fs::create_dir(&drive).unwrap();
        let folder = drive.join("models").join("sam3");
        let lock = lock_path(&shared, &folder);
        assert_eq!(lock.parent(), shared.parent());
        assert_ne!(lock, lock_path(&shared, &folder.with_file_name("sam2")));

        let spelled = drive.join("..").join("drive").join("models").join("sam3");
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut ways = vec![folder.clone(), spelled];
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&drive, &link).unwrap();
            ways.push(link.join("models").join("sam3"));
        }
        for made in [None, folder.parent(), Some(folder.as_path())] {
            if let Some(made) = made {
                std::fs::create_dir(made).unwrap();
            }
            for way in &ways {
                assert_eq!(lock, lock_path(&shared, way), "{way:?} with {made:?}");
            }
        }
    }

    /// A caller that has already canceled gets its cancel, also where the lock cannot be made.
    #[test]
    fn a_cancel_comes_before_a_lock_that_cannot_be_made() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("gone").join("connections.json");
        let folder = dir.path().join("sam3");
        let answer = |canceled| {
            let lock = lock_path(&shared, &folder);
            wait_for(&lock, &AtomicBool::new(canceled), &mut || Ok(()))
                .unwrap_err()
                .kind
        };
        assert_eq!(answer(false), ErrorKind::Internal);
        assert_eq!(answer(true), ErrorKind::Cancelled);
    }
}
