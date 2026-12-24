//! A built-in model's files on first use: found, or downloaded once however many callers ask.

use std::borrow::Cow;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use craft_ai_comfy_env::{Phase, Progress, verify_file};
use craft_ai_core::{AiError, ErrorKind};
use craft_ai_features::{ModelFile, NativeRoute};
use sha2::{Digest, Sha256};

use super::native::{common_folder, install_into, plain_names, verify_directory};
use super::{FolderDesk, NativeInstall, same_place_key};

/// How often a caller looks whether another one's download has ended.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

impl FolderDesk {
    /// The checked weights file of `route`, for an app that calls the engine itself, with no
    /// connection. Call it on a worker, once the person has agreed to the download.
    ///
    /// A copy in any of the person's model folders is used where it is, without the network.
    /// Otherwise the files are downloaded into the download folder, which is made as in
    /// [`ensure_default`](Self::ensure_default). While another caller downloads into the model's
    /// folder, in this app or another, this one waits and then uses its files; meanwhile its
    /// `progress` follows the other one's, and it may cancel. A copy in the download folder that
    /// fails its checksum is downloaded again.
    ///
    /// [`install_native`](Self::install_native) and
    /// [`NativeSetupPlan::download`](super::NativeSetupPlan::download) wait in the same way, for
    /// each other too.
    pub fn ready_native(
        &self,
        route: &NativeRoute,
        request: NativeInstall<'_>,
    ) -> Result<PathBuf, AiError> {
        plain_names(route)?;
        let folder = common_folder(route)?;
        let weights = route
            .weights()
            .ok_or_else(|| AiError::invalid("that model has no main file to open"))?;
        let NativeInstall {
            downloader,
            token,
            licences_accepted,
            cancel,
            progress,
        } = request;

        // The download folder first: with the files there, no folder has to be searched.
        let chosen = self
            .chosen_default()?
            .map(|f| Path::new(&f.path).join(folder));
        if let Some(directory) = &chosen
            && let Some(route) = as_found(route, directory)
            && let Some(found) = checked(&route, directory, cancel, progress)?
        {
            return Ok(found);
        }
        for directory in self.candidates(route)?.into_keys() {
            if chosen.as_ref() != Some(&directory)
                && let Some(route) = as_found(route, &directory)
                && let Some(found) = checked(&route, &directory, cancel, progress)?
            {
                return Ok(found);
            }
        }

        let destination = Path::new(&self.ensure_default()?.path).join(folder);
        let _held = only_writer(self.shared.path(), route, &destination, cancel, progress)?;
        make(&destination)?;
        // The caller that held the lock before may have finished the download.
        if all_there(route, &destination)
            && let Some(found) = checked(route, &destination, cancel, progress)?
        {
            return Ok(found);
        }
        // The downloader takes a file of the right size as it is, so a damaged one has to go.
        for file in &route.models {
            let path = destination.join(&file.filename);
            if has_size(&path, file) && !matches(&path, file, cancel)? {
                std::fs::remove_file(&path).map_err(|_| {
                    AiError::new(
                        ErrorKind::Internal,
                        "could not replace the damaged model file",
                    )
                })?;
            }
        }
        let request = NativeInstall {
            downloader,
            token,
            licences_accepted,
            cancel,
            progress,
        };
        install_into(route, &destination, request)?;
        Ok(destination.join(&weights.filename))
    }
}

/// Makes the model's own folder. The download folder itself is not made again when it has gone, for
/// example with the drive it was on.
fn make(destination: &Path) -> Result<(), AiError> {
    use std::io::ErrorKind as Io;
    match std::fs::create_dir(destination).map_err(|e| e.kind()) {
        Ok(()) | Err(Io::AlreadyExists) => Ok(()),
        Err(Io::NotFound) => Err(AiError::invalid(
            "the chosen model folder is missing; choose a new one",
        )),
        Err(Io::PermissionDenied) => Err(AiError::invalid(
            "cannot write to this model folder; choose another location",
        )),
        Err(_) => Err(AiError::new(
            ErrorKind::Internal,
            "could not create the model folder",
        )),
    }
}

fn has_size(path: &Path, file: &ModelFile) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == file.size_bytes)
}

/// Whether every file of `route` is in `directory` by name and size.
fn all_there(route: &NativeRoute, directory: &Path) -> bool {
    route
        .models
        .iter()
        .all(|file| has_size(&directory.join(&file.filename), file))
}

/// `route` with its files named as they are in `directory`, `None` when one is not there. A file
/// under another letter case counts only for a model of one file: the engines open a model of
/// several by the catalogue's names.
fn as_found<'a>(route: &'a NativeRoute, directory: &Path) -> Option<Cow<'a, NativeRoute>> {
    if all_there(route, directory) {
        return Some(Cow::Borrowed(route));
    }
    let [file] = route.models.as_slice() else {
        return None;
    };
    let name = std::fs::read_dir(directory).ok()?.flatten().find_map(|e| {
        let name = e.file_name().into_string().ok()?;
        (name.eq_ignore_ascii_case(&file.filename) && has_size(&e.path(), file)).then_some(name)
    })?;
    let mut route = route.clone();
    route.models.first_mut()?.filename = name;
    Some(Cow::Owned(route))
}

/// The weights file when every file in `directory` passes its checksum, `None` when one does not
/// or cannot be read. Cancel is an error.
fn checked(
    route: &NativeRoute,
    directory: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, Progress),
) -> Result<Option<PathBuf>, AiError> {
    match verify_directory(route, directory, cancel, progress) {
        Ok(weights) => Ok(Some(weights)),
        Err(e) if e.kind == ErrorKind::Cancelled => Err(e),
        Err(_) => Ok(None),
    }
}

/// Whether the file passes its checksum. Cancel is an error, and so is a file that cannot be read:
/// it may be intact.
fn matches(path: &Path, file: &ModelFile, cancel: &AtomicBool) -> Result<bool, AiError> {
    match verify_file(path, file, cancel, &mut |_| {}) {
        Ok(()) => Ok(true),
        Err(e) if e.kind == ErrorKind::Provider => Ok(false),
        Err(e) => Err(e),
    }
}

/// How far the download that holds the lock is, from the size of its unfinished file.
fn others_progress(route: &NativeRoute, directory: &Path) -> Option<(usize, Progress)> {
    let mut files = route.models.iter().enumerate();
    let (index, file) = files.find(|(_, file)| !has_size(&directory.join(&file.filename), file))?;
    let part = std::fs::metadata(directory.join(format!("{}.part", file.filename))).ok()?;
    let progress = Progress {
        phase: Phase::Downloading,
        done: part.len().min(file.size_bytes),
        total: file.size_bytes,
    };
    Some((index, progress))
}

/// Waits until no other caller, in this app or another, downloads into `destination`, and keeps
/// others out until the returned file is dropped. Every download of a built-in model takes this
/// lock before it makes the folder: two at once would write the same unfinished file. While it
/// waits, `progress` follows the other download. `shared` is the shared store's path.
pub(super) fn only_writer(
    shared: &Path,
    route: &NativeRoute,
    destination: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, Progress),
) -> Result<File, AiError> {
    wait_for(&lock_path(shared, destination), cancel, &mut || {
        if let Some((index, p)) = others_progress(route, destination) {
            progress(index, p);
        }
        Ok(())
    })
}

/// [`only_writer`] for a download that makes `destination` itself. It does not wait: the caller that
/// has the lock makes that folder, so waiting would only end in finding it there.
pub(super) fn first_writer(
    shared: &Path,
    destination: &Path,
    cancel: &AtomicBool,
) -> Result<File, AiError> {
    wait_for(&lock_path(shared, destination), cancel, &mut || {
        Err(AiError::invalid(
            "this model is already being downloaded into that folder; wait for it to finish, or \
             choose a new model folder",
        ))
    })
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
    let digest = Sha256::digest(same_place_key(&place).as_bytes());
    let id: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    shared.with_file_name(format!("model-{id}.download.lock"))
}

/// Holds the lock on `path` until the returned file is dropped. The system lets go of it when a
/// program ends, so a crash leaves nobody waiting. The empty file stays: removing it could give
/// two callers a lock each. `waiting` runs at every look while another has the lock; its error ends
/// the wait. A caller that has already canceled touches no file.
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

    /// One folder has one lock: before and after it and the folder it goes in are made, and through
    /// a link. Another folder has another.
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

        let mut ways = vec![folder.clone()];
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
            first_writer(&shared, &folder, &AtomicBool::new(canceled))
                .unwrap_err()
                .kind
        };
        assert_eq!(answer(false), ErrorKind::Internal);
        assert_eq!(answer(true), ErrorKind::Cancelled);
    }
}
