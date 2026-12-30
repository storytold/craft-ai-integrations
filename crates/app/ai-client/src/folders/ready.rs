//! A built-in model's files on first use: found, or downloaded once however many callers ask.

use std::borrow::Cow;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use craft_ai_comfy_env::{Phase, Progress, verify_file};
use craft_ai_core::{AiError, ErrorKind};
use craft_ai_features::{ModelFile, NativeRoute};
use craft_ai_models::{Check, ModelStore, Wanted};
use craft_ai_native::shared::SharedStore;

use super::native::{common_folder, install_into, plain_names, verify_directory};
use super::{FolderDesk, NativeInstall};

impl FolderDesk {
    /// The checked weights file of `route`, for an app that calls the engine itself, with no
    /// connection. Call it on a worker, once the person has agreed to the download.
    ///
    /// A copy in any of the person's model folders is used where it is, without the network, and a
    /// model of one file also under another name.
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
            && let Some(found) = self.checked(&route, directory, cancel, progress)?
        {
            return Ok(found);
        }
        for directory in self.candidates(route)?.into_keys() {
            if chosen.as_ref() != Some(&directory)
                && let Some(route) = as_found(route, &directory)
                && let Some(found) = self.checked(&route, &directory, cancel, progress)?
            {
                return Ok(found);
            }
        }

        if let Some(found) = self.other_name(route, cancel, progress)? {
            return Ok(found);
        }

        let destination = Path::new(&self.ensure_default()?.path).join(folder);
        let _held = only_writer(self.shared.path(), route, &destination, cancel, progress)?;
        make(&destination)?;
        // The caller that held the lock before may have finished the download.
        if all_there(route, &destination)
            && let Some(found) = self.checked(route, &destination, cancel, progress)?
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

    /// The weights file when every file in `directory` passes its checksum, `None` when one does not
    /// or cannot be read. Cancel is an error.
    fn checked(
        &self,
        route: &NativeRoute,
        directory: &Path,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize, Progress),
    ) -> Result<Option<PathBuf>, AiError> {
        match verify_directory(route, directory, cancel, progress) {
            Ok(weights) => Ok(Some(weights)),
            Err(e) if e.kind == ErrorKind::Cancelled => Err(e),
            Err(_) => {
                // Damaged with its size and time kept, the file still counts as checked in the store,
                // and `other_name` would give back the one that was refused here.
                for file in &route.models {
                    self.models.forget(&directory.join(&file.filename));
                }
                Ok(None)
            }
        }
    }

    /// A model of one file, found by its bytes: ComfyUI or another app may have it under a name of
    /// its own. The engines open a model of several files by the catalogue's names, so that one is
    /// not looked for.
    fn other_name(
        &self,
        route: &NativeRoute,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize, Progress),
    ) -> Result<Option<PathBuf>, AiError> {
        let [file] = route.models.as_slice() else {
            return Ok(None);
        };
        let wanted = Wanted {
            filename: &file.filename,
            size: file.size_bytes,
            sha256: &file.sha256,
        };
        let progress = &mut |done, total| {
            let phase = Phase::Verifying;
            progress(0, Progress { phase, done, total });
        };
        self.models
            .find_file(&wanted, &mut Check::Hash { cancel, progress })
    }
}

/// The suite's download lock, beside the shared store at `shared`.
fn lock(
    shared: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    waiting: &mut dyn FnMut() -> Result<(), AiError>,
) -> Result<File, AiError> {
    ModelStore::new(SharedStore::new(shared)).download_lock(destination, cancel, waiting)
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
    lock(shared, destination, cancel, &mut || {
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
    lock(shared, destination, cancel, &mut || {
        Err(AiError::invalid(
            "this model is already being downloaded into that folder; wait for it to finish, or \
             choose a new model folder",
        ))
    })
}
